//! El proceso que hace los iconos y las miniaturas, y pregunta a Windows lo que sabe de un archivo. Para algunos Windows
//! usa código de otros programas: así entra aquí y no en la ventana, y si se cae no se lleva nada. Vive mientras hace
//! falta y unos segundos más.

use crate::{facts, links, pdf};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tessera_app::programs::LISTED;
use tessera_app::{icons, side, win};
use tessera_core::album::{Disk, Got, Want, What};
use tessera_core::browse_facts::Fact;
use tessera_core::browse_prefs::Known;
use tessera_core::link::{self, Lead};
use tessera_core::paint::Pixels;
use tessera_core::route;
use windows::Win32::Foundation::{E_FAIL, MAX_PATH, S_OK, SIZE};
use windows::Win32::Graphics::Gdi::{BITMAP, GetObjectW};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, GetDriveTypeW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
use windows::Win32::System::WindowsProgramming::{DRIVE_NO_ROOT_DIR, DRIVE_REMOTE, DRIVE_UNKNOWN};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, Owned, PWSTR, implement};

/// Lo que se le dice al programa para que solo haga esto.
pub const ORDER: &str = "--retratos";
/// Las que se hacen a la vez.
const HANDS: usize = 2;
/// Lo más que miden de lado, en píxeles: las que van en un cuadro y las que se ven en grande. Una página puede ser más
/// alta o más ancha, si no ocupa más.
const MOST: u32 = 1024;
const LARGE: u32 = 4096;
const LONG: u32 = 16_384;
/// Hasta qué lado se le piden a Windows las que él guarda.
const KEPT: u32 = 256;
/// Lo más que puede ocupar lo que se sabe de un archivo, en bytes.
const TOLD: u32 = 256 << 10;
/// Lo más que puede ocupar este proceso: lo que pida de más, falla. A un documento de un par de KB le caben millones de
/// páginas, y leerlas todas llenaría la memoria del equipo.
const FULL: usize = 1 << 30;
/// Lo que se espera al cerrarse la ventana a que acabe lo que está a medias, que puede estar guardándose.
const ENDING: Duration = Duration::from_secs(2);

/// Cuáles son los de Windows, dentro de su biblioteca de imágenes.
const FOLDER: i32 = -3;
const ARROW: i32 = -163;

/// Los iconos pequeños que guarda Windows, en píxeles de lado. Los de en medio salen de encoger el siguiente, aunque el
/// archivo lleve uno de esa medida.
const SIZES: [u32; 3] = [16, 32, 48];

/// Con qué hacen los programas la miniatura de un tipo: lo de ahora y lo de antes.
const MAKERS: [&str; 2] = ["{e357fccd-a995-4576-b01f-234630154e96}", "{BB2E617C-0920-11d1-9A0B-00C04FC2D6C1}"];

/// Lo que se contesta a [`Want`].
pub struct Reply {
    pub id: u64,
    pub made: Made,
}

pub enum Made {
    /// Una foto dice también lo que ocupa a lo ancho y a lo alto, en píxeles.
    Picture(Pixels, Option<(u32, u32)>),
    /// Una de las grandes. No va en un cuadro: mide lo que ocupa.
    Large(Pixels),
    /// Lo que mide cada página de un documento, en puntos.
    Pages(Vec<(f32, f32)>),
    /// Está protegido, y Windows no lo puede abrir.
    Locked,
    /// Lo que sabe Windows de un archivo.
    Facts(Vec<Fact>),
    Nothing,
}

impl Made {
    pub fn got(&self) -> Got {
        match self {
            Made::Picture(p, photo) => {
                Got::Picture(photo.map(|(w, h)| (w as f32 / p.side as f32, h as f32 / p.side as f32)))
            }
            Made::Large(p) => Got::Large(p.side, p.high()),
            Made::Pages(all) => Got::Pages(all.clone()),
            Made::Locked => Got::Locked,
            Made::Facts(all) => Got::Facts(all.clone()),
            Made::Nothing => Got::Nothing,
        }
    }
}

impl Reply {
    /// Su número, cómo ha ido, lo que mide de lado y lo que ocupa si es una foto. Detrás, sus puntos. De un documento,
    /// cuántas páginas son y lo que miden. De lo que se sabe de un archivo, los bytes que ocupa y todo ello.
    fn write(&self, to: &mut impl Write) -> Result<()> {
        let bytes: Vec<u8>;
        let (how, side, (w, h), rest) = match &self.made {
            Made::Nothing => (0, 0, (0, 0), &[][..]),
            Made::Picture(p, photo) => (1, p.side, photo.unwrap_or_default(), &p.data[..]),
            Made::Large(p) => (2, 0, (p.side, p.high()), &p.data[..]),
            Made::Pages(all) => {
                bytes = all.iter().flat_map(|(w, h)| [*w, *h]).flat_map(f32::to_le_bytes).collect();
                (3, all.len() as u32, (0, 0), &bytes[..])
            }
            Made::Locked => (4, 0, (0, 0), &[][..]),
            Made::Facts(all) => {
                bytes = serde_json::to_vec(all)?;
                (5, bytes.len() as u32, (0, 0), &bytes[..])
            }
        };
        let mut head = self.id.to_le_bytes().to_vec();
        head.push(how);
        head.extend([side, w, h].iter().flat_map(|n: &u32| n.to_le_bytes()));
        to.write_all(&head)?;
        to.write_all(rest)?;
        to.flush()
    }

    pub fn read(from: &mut impl Read) -> Result<Self> {
        let mut head = [0; 21];
        from.read_exact(&mut head)?;
        let (id, own) = head.split_first_chunk().expect("mide más");
        let [side, w, h] = [1, 5, 9].map(|at| u32::from_le_bytes(*own[at..].first_chunk().expect("mide más")));
        let mut rest = |long: u32| {
            let mut data = vec![0; long as usize];
            from.read_exact(&mut data).map(|_| data)
        };
        let fits = |long: &u32| (1..=LONG).contains(long);
        let made = match own[0] {
            0 => Made::Nothing,
            1 if (1..=MOST).contains(&side) && w <= side && h <= side => {
                Made::Picture(Pixels { side, data: rest(side * side * 4)? }, (w > 0 && h > 0).then_some((w, h)))
            }
            2 if [w, h].iter().all(fits) && w * h <= LARGE * LARGE => {
                Made::Large(Pixels { side: w, data: rest(w * h * 4)? })
            }
            3 if (1..=pdf::MANY).contains(&side) => {
                let all: Vec<_> = rest(side * 8)?.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
                Made::Pages(all.as_chunks().0.iter().map(|[w, h]| (*w, *h)).collect())
            }
            4 => Made::Locked,
            5 if side <= TOLD => Made::Facts(serde_json::from_slice(&rest(side)?)?),
            _ => return Err(Error::from(ErrorKind::InvalidData)),
        };
        Ok(Self { id: u64::from_le_bytes(*id), made })
    }
}

// ------------------------------------------------------------------ el proceso

#[derive(Default)]
struct State {
    all: VecDeque<Want>,
    /// Las que se están haciendo.
    busy: usize,
    over: bool,
}

#[derive(Default)]
struct Work {
    state: Mutex<State>,
    changed: Condvar,
}

/// Hace las que le pidan hasta que cierren su entrada.
pub fn serve() {
    // Si algo de otro programa se cae, se acaba el proceso y la ventana lo sabe. Sin esto Windows sacaría un aviso, y
    // por un lector vacío pediría que se meta un disco.
    std::panic::set_hook(Box::new(|_| side::leave()));
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    let _ = limit();
    let work = Arc::new(Work::default());
    for _ in 0..HANDS {
        let work = work.clone();
        std::thread::spawn(move || work.serve());
    }
    side::listen(|w: Want| {
        let mut s = work.lock();
        // Las grandes son lo que se está mirando: van delante de las demás.
        let at = s.all.iter().take_while(|all| all.what.is_large() || !w.what.is_large()).count();
        s.all.insert(at, w);
        work.changed.notify_one();
    });
    let mut s = work.lock();
    s.over = true;
    let _ = work.changed.wait_timeout_while(s, ENDING, |s| s.busy > 0);
    side::leave();
}

fn limit() -> windows::core::Result<()> {
    let mut how = JOBOBJECT_EXTENDED_LIMIT_INFORMATION { ProcessMemoryLimit: FULL, ..Default::default() };
    how.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    unsafe {
        let job = Owned::new(CreateJobObjectW(None, None)?);
        let long = size_of_val(&how) as u32;
        SetInformationJobObject(*job, JobObjectExtendedLimitInformation, (&raw const how).cast(), long)?;
        // Aunque se cierre, vale mientras dure el proceso.
        AssignProcessToJobObject(*job, GetCurrentProcess())
    }
}

/// Si le falta poco para llegar al tope.
pub fn is_full() -> bool {
    let mut now = PROCESS_MEMORY_COUNTERS::default();
    let long = size_of_val(&now) as u32;
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut now, long) }.as_bool()
        && now.PagefileUsage > FULL / 4 * 3
}

impl Work {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn next(&self) -> Want {
        let mut s = self.lock();
        loop {
            if let Some(w) = s.all.pop_front().filter(|_| !s.over) {
                s.busy += 1;
                return w;
            }
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn serve(&self) {
        loop {
            let w = self.next();
            let reply = Reply { id: w.id, made: make(&w) };
            let is_heard = reply.write(&mut std::io::stdout().lock()).is_ok();
            self.lock().busy -= 1;
            self.changed.notify_all();
            if !is_heard {
                side::leave();
            }
        }
    }
}

// ------------------------------------------------------------------ hacerlas

/// Prepara este hilo para hablar con Windows. No siempre hace falta.
fn prepare() {
    thread_local!(static IS_DONE: Cell<bool> = const { Cell::new(false) });
    if !IS_DONE.replace(true) {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    }
}

fn make(w: &Want) -> Made {
    let side = w.side.clamp(1, MOST);
    let icon = match w.what {
        What::Folder => of_windows(FOLDER, side),
        What::Arrow => of_windows(ARROW, side),
        What::Known(known) => of_windows(folder_of(known), side),
        What::Disk(disk) => of_windows(icon_of(disk), side),
        What::Kind => of_kind(&w.of, side),
        What::Own => own(&w.of, side),
        What::App => of_app(&w.of, side),
        What::Inside => {
            let photo = image(&w.of, side, SIIGBF_THUMBNAILONLY);
            return photo.map_or(Made::Nothing, |(p, size)| Made::Picture(p, Some(size)));
        }
        What::Look(wide, high) => {
            let room = (wide.clamp(1, LARGE), high.clamp(1, LARGE));
            return look(&w.of, room).map_or(Made::Nothing, Made::Large);
        }
        What::Pages => {
            return match pdf::pages(&w.of) {
                Ok(all) if !all.is_empty() => Made::Pages(all),
                Err(e) if pdf::is_locked(&e) => Made::Locked,
                _ => Made::Nothing,
            };
        }
        What::Page(n, wide, high) => {
            return pdf::page(&w.of, n, (wide, high)).map_or(Made::Nothing, Made::Large);
        }
        What::Facts => {
            prepare();
            return Made::Facts(facts::of(&w.of));
        }
    };
    icon.map_or(Made::Nothing, |p| Made::Picture(p, None))
}

fn folder_of(known: Known) -> i32 {
    match known {
        Known::Desktop => -183,
        Known::Documents => -112,
        Known::Downloads => -184,
        Known::Music => -108,
        Known::Pictures => -113,
        Known::Videos => -189,
    }
}

fn icon_of(disk: Disk) -> i32 {
    match disk {
        Disk::Windows => -36,
        Disk::Fixed => -32,
        Disk::Removable => -35,
        Disk::Net => -33,
        Disk::Disc => -30,
        Disk::Memory => -34,
    }
}

fn of_windows(which: i32, side: u32) -> Option<Pixels> {
    from_file(&win::windows_dir().join(r"System32\imageres.dll").to_string_lossy(), which, side)
}

/// Uno de los iconos que lleva dentro un archivo.
fn from_file(path: &str, which: i32, side: u32) -> Option<Pixels> {
    prepare();
    let mut icon = HICON::default();
    let done = unsafe { SHDefExtractIconW(&HSTRING::from(path), which, 0, Some(&mut icon), None, side) };
    if done != S_OK || icon.is_invalid() {
        return None;
    }
    let p = icons::natural(icon, side);
    let _ = unsafe { DestroyIcon(icon) };
    p.map(|p| icons::framed(p, side))
}

/// El de un tipo. Windows lo da por cómo acaba el nombre de un archivo, y no hace falta que esté.
fn of_kind(ext: &str, side: u32) -> Option<Pixels> {
    prepare();
    let path = if ext.is_empty() { r"C:\x".into() } else { format!(r"C:\x.{ext}") };
    let item = || unsafe {
        let ctx = CreateBindCtx(0)?;
        let data = WIN32_FIND_DATAW { dwFileAttributes: FILE_ATTRIBUTE_NORMAL.0, ..Default::default() };
        ctx.RegisterObjectParam(STR_FILE_SYS_BIND_DATA, &IFileSystemBindData::from(Pretend(data)))?;
        SHCreateItemFromParsingName(&HSTRING::from(path), &ctx)
    };
    bitmap(&item().ok()?, side, SIIGBF_ICONONLY).map(|(p, _)| p)
}

/// El que enseña Windows de un archivo. El de un programa se lee de él: sale el mismo, y solo cargar lo que hace falta
/// para preguntárselo a Windows cuesta más que todo lo demás.
fn icon(path: &str, side: u32) -> Option<Pixels> {
    let is_plain = ["exe", "scr", "ico"].contains(&route::ext(route::name(path)).as_str());
    let is_short = path.encode_utf16().count() < MAX_PATH as usize;
    if let Some(from) = SIZES.into_iter().find(|s| side <= *s).filter(|_| is_plain && is_short) {
        if let Some(p) = icons::of_file(path, from) {
            return Some(icons::framed(p, side));
        }
        // No lleva ninguno, y Windows daría el de su tipo. Los que deja la tienda están vacíos y llevan a otro sitio.
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return None;
        }
    }
    image(path, side, SIIGBF_ICONONLY).map(|(p, _)| p)
}

/// El que lleva dentro un archivo o, si es un acceso directo, el que le toca.
fn own(path: &str, side: u32) -> Option<Pixels> {
    match route::ext(route::name(path)).as_str() {
        // A Windows no se le pide el del propio acceso: iría a buscarlo a donde diga, que puede ser otro equipo.
        "lnk" => of_lead(&link::read(&links::read(path)?, links::old)?, side),
        "url" => {
            let (file, which) = link::page(&links::read(path)?, links::old)?;
            from_file(&here(&file)?, which, side)
        }
        _ => icon(path, side),
    }
}

/// El que diga o, si no, el de a dónde lleva. Solo si es de este equipo.
fn of_lead(l: &Lead, side: u32) -> Option<Pixels> {
    let said = || {
        let (file, which) = l.icon.as_ref()?;
        from_file(&here(file)?, *which, side)
    };
    let there = || {
        let path = here(l.path.as_ref()?)?;
        let ext = route::ext(route::name(&path));
        match ext.as_str() {
            _ if l.is_folder => of_windows(FOLDER, side),
            "lnk" | "url" => None,
            _ => icon(&path, side).or_else(|| Path::new(&path).exists().then(|| of_kind(&ext, side))?),
        }
    };
    let app = || image(&format!(r"shell:AppsFolder\{}", l.app.as_ref()?), side, SIIGBF_ICONONLY).map(|(p, _)| p);
    said().or_else(there).or_else(app)
}

/// El de un programa con el que se abre algo: el de uno de la lista de instalados, o el que haga ese número en un archivo.
fn of_app(of: &str, side: u32) -> Option<Pixels> {
    if of.starts_with(LISTED) {
        // Algunos son de un solo color, y Windows da el del tema de su barra.
        return image(of, side, SIIGBF_ICONONLY).map(|(p, _)| p.on_any());
    }
    let (file, which) = of.rsplit_once(',')?;
    // Los del propio Windows pueden venir sin carpeta.
    let own = || win::windows_dir().join("System32").join(file).to_string_lossy().into_owned();
    let file = if file.contains('\\') { here(file)? } else { own() };
    from_file(&file, which.parse().ok()?, side)
}

/// Una ruta que puede llevar variables, si es de este equipo y no de una carpeta de la red puesta en una letra.
fn here(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    let mut to = vec![0; unsafe { ExpandEnvironmentStringsW(&path, None) } as usize];
    let long = unsafe { ExpandEnvironmentStringsW(&path, Some(&mut to)) } as usize;
    let path = String::from_utf16(to.get(..long.checked_sub(1)?)?).ok()?;
    let is_far = |root: &str| {
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(root)) };
        [DRIVE_REMOTE, DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR].contains(&kind)
    };
    (link::is_here(&path) && !is_far(&path[..3])).then_some(path)
}

/// Windows sabe hacer miniaturas de los de un tipo. Con preguntarlo no entra ningún programa.
pub fn has_inside(ext: &str) -> bool {
    let ext = HSTRING::from(format!(".{ext}"));
    MAKERS.iter().any(|id| unsafe {
        let (mut to, mut long) = ([0; 100], 100);
        let to = Some(PWSTR(to.as_mut_ptr()));
        let (how, what) = (ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_SHELLEXTENSION);
        AssocQueryStringW(how, what, &ext, &HSTRING::from(*id), to, &mut long) == S_OK
    })
}

/// La de algo que está, y lo que ocupa.
fn image(path: &str, side: u32, how: SIIGBF) -> Option<(Pixels, (u32, u32))> {
    prepare();
    let item = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) };
    bitmap(&item.ok()?, side, how)
}

fn bitmap(of: &IShellItemImageFactory, side: u32, how: SIIGBF) -> Option<(Pixels, (u32, u32))> {
    let long = side as i32;
    let (own, mut b) = (unsafe { of.GetImage(SIZE { cx: long, cy: long }, how) }.ok()?, BITMAP::default());
    unsafe { GetObjectW(own.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast())) };
    let size = (b.bmWidth.clamp(1, long) as u32, b.bmHeight.abs().clamp(1, long) as u32);
    Some((icons::from_bitmap(own, side)?, size))
}

/// Lo que hay en un archivo, sin salirse de ese hueco. Para uno pequeño vale la que guarda Windows, que es también la de
/// la lista. De las grandes no guarda ninguna: una ocupa en el disco más que mil iconos.
fn look(path: &str, room: (u32, u32)) -> Option<Pixels> {
    prepare();
    let (side, how) = match room.0.max(room.1) {
        ..=KEPT => (KEPT, WTS_EXTRACT),
        side => (side, WTS_FLAGS(WTS_EXTRACTDONOTCACHE.0 | WTS_SCALETOREQUESTEDSIZE.0)),
    };
    let make = || unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let maker: IThumbnailCache = CoCreateInstance(&LocalThumbnailCache, None, CLSCTX_ALL)?;
        let mut made = None;
        maker.GetThumbnail(&item, side, how, Some(&mut made), None, None)?;
        // El mapa de bits es suyo: al soltarla deja de valer.
        let made: ISharedBitmap = made.ok_or(E_FAIL)?;
        windows::core::Result::Ok(icons::dots(made.GetSharedBitmap()?, LARGE as i32))
    };
    let (dots, size) = make().ok()??;
    Some(Pixels::fitted(dots, size, room))
}

/// Un archivo que no está, para que Windows no lo busque.
#[implement(IFileSystemBindData)]
struct Pretend(WIN32_FIND_DATAW);

impl IFileSystemBindData_Impl for Pretend_Impl {
    fn SetFindData(&self, _: *const WIN32_FIND_DATAW) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetFindData(&self, to: *mut WIN32_FIND_DATAW) -> windows::core::Result<()> {
        unsafe { *to = self.0 };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Com;

    #[test]
    fn lo_que_se_contesta_se_entiende() {
        let dots = |w: u32, h: u32| Pixels { side: w, data: (0..w * h * 4).map(|i| i as u8).collect() };
        let fact = |text: &str| Fact { key: "System.Title".into(), name: "Título".into(), text: text.into() };
        // Lo más que puede haber.
        let most = Fact { key: "日".repeat(300), name: "\"".repeat(300), text: "\\".repeat(300) };
        let all = || {
            [
                (1, Made::Picture(dots(3, 3), None)),
                (u64::MAX, Made::Nothing),
                (7, Made::Picture(dots(16, 16), Some((16, 9)))),
                (8, Made::Large(dots(7, 5))),
                (9, Made::Large(dots(2, 3000))),
                (10, Made::Pages(vec![(816.0, 1056.0), (0.5, 1e9), (400.0, 266.67)])),
                (11, Made::Locked),
                (12, Made::Large(dots(3, LONG))),
                (13, Made::Facts(vec![fact("«Mar» \"y\" 日本 🌊"), fact("")])),
                (14, Made::Facts(vec![])),
                (15, Made::Facts(vec![most.clone(); 40])),
            ]
        };
        let mut said = vec![];
        all().into_iter().for_each(|(id, made)| Reply { id, made }.write(&mut said).unwrap());
        let mut from = &said[..];
        for (id, made) in all() {
            let read = Reply::read(&mut from).unwrap();
            assert_eq!((read.id, read.made.got()), (id, made.got()));
            let data = |made: Made| match made {
                Made::Picture(p, _) | Made::Large(p) => Some((p.side, p.data)),
                Made::Pages(_) | Made::Locked | Made::Facts(_) | Made::Nothing => None,
            };
            assert!(data(read.made) == data(made), "{id}");
        }
        assert!(Reply::read(&mut from).is_err());
        let wide = Made::Picture(Pixels { side: 16, data: vec![] }, Some((16, 9)));
        assert_eq!(wide.got(), Got::Picture(Some((1.0, 0.5625))));
        assert_eq!(Made::Large(dots(7, 5)).got(), Got::Large(7, 5));
        // A medias, o si se ha colado otra cosa.
        assert!(Reply::read(&mut &said[..200][..]).is_ok_and(|r| r.id == 1));
        assert!(Reply::read(&mut &said[..40]).is_err());
        assert!(Reply::read(&mut &[b"hola, soy otro programa".as_slice(), &[0; 100]].concat()[..]).is_err());
        let odd = |how: u8, sizes: [u32; 3]| {
            let head = [&[0; 8][..], &[how], &sizes.map(u32::to_le_bytes).concat(), &[0; 100]].concat();
            Reply::read(&mut &head[..]).is_err()
        };
        assert!(!odd(2, [0, 2, 3]) && !odd(1, [2, 2, 2]) && !odd(3, [2, 0, 0]));
        for (how, sizes) in [
            (1, [2, 3, 1]),
            (2, [0, 0, 3]),
            (2, [0, 3, 0]),
            (2, [0, 1, LONG + 1]),
            (2, [0, LARGE, LARGE + 1]),
            (3, [0, 0, 0]),
            (3, [pdf::MANY + 1, 0, 0]),
            (5, [0, 0, 0]),
            (5, [4, 0, 0]),
            (5, [TOLD + 1, 0, 0]),
            (6, [0, 0, 0]),
        ] {
            assert!(odd(how, sizes), "{how} {sizes:?}");
        }
    }

    #[test]
    fn solo_lo_de_este_equipo() {
        let windows = win::windows_dir().to_string_lossy().into_owned();
        assert_eq!(here(r"%SystemRoot%\System32\x.dll"), Some(format!(r"{windows}\System32\x.dll")));
        assert_eq!(here(r"C:\ñandú 日本.ico").as_deref(), Some(r"C:\ñandú 日本.ico"));
        for other in [r"\\otro\cosas\x.ico", "http://otro/x.ico", r"%nada%\x.ico", r"\\?\UNC\otro\x.ico", "x.ico", ""] {
            assert_eq!(here(other), None, "{other}");
        }
        // Una letra que no está, y luego puesta sobre una carpeta de la red.
        let path = r"Q:\Windows\regedit.exe";
        assert_eq!(here(path), None);
        let net = |args: &[&str]| std::process::Command::new("net").arg("use").args(args).output().unwrap();
        if !net(&["Q:", r"\\localhost\c$"]).status.success() {
            return println!("aquí no se puede");
        }
        assert!(std::path::Path::new(path).exists());
        assert_eq!(here(path), None);
        assert!(net(&["Q:", "/delete", "/y"]).status.success());
    }

    #[test]
    fn el_de_una_aplicacion() {
        let _com = Com::new();
        let app = |id: &str| {
            let lead = Lead { path: None, is_folder: false, icon: None, app: Some(id.into()) };
            of_lead(&lead, 32).map(|p| p.data)
        };
        let settings = app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel");
        assert!(settings.is_some_and(|dots| dots != of_windows(FOLDER, 32).unwrap().data));
        assert!(app("no.existe!nada").is_none());
    }

    #[test]
    fn el_de_cada_uno_de_abrir_con() {
        let _com = Com::new();
        let draw = |of: &str, side| {
            let made = make(&Want { id: 1, what: What::App, of: of.into(), side });
            if let Made::Picture(p, None) = made { Some(p) } else { None }
        };
        let blank = of_kind("zzqq", 20).unwrap().data;
        for ext in ["txt", "html", "jpg", "msix"] {
            for a in crate::apps::all(ext).unwrap() {
                for side in [16, 20, 32] {
                    let p = draw(&a.icon, side).unwrap_or_else(|| panic!("{a:?} a {side}"));
                    assert!(p.side == side && p.data.iter().any(|v| *v > 0) && p.data != blank, "{a:?} a {side}");
                }
            }
        }
        // Por su número o por su nombre, y sin decir la carpeta.
        assert!(draw("imageres.dll,-3", 16).is_some_and(|p| p.data == of_windows(FOLDER, 16).unwrap().data));
        assert!(draw(r"%SystemRoot%\System32\imageres.dll,2", 16).is_some());
        for none in ["", "x", ",0", "imageres.dll", "imageres.dll,x", r"C:\no está.exe,0", r"\\otro\x.exe,0"] {
            assert!(draw(none, 16).is_none(), "{none}");
        }
    }

    /// El de un programa se lee de su archivo. Tiene que ser el que enseña Windows, también cuando no lleva ninguno.
    #[test]
    fn el_de_un_programa_es_el_de_windows() {
        let _com = Com::new();
        /// Lo que se diferencian, de media, de 0 a 255.
        fn gap(a: &Pixels, b: &Pixels) -> f64 {
            let sum: u64 = a.data.iter().zip(&b.data).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            sum as f64 / a.data.len() as f64
        }
        let (windows, mut all) = (win::windows_dir(), vec![]);
        for dir in [windows.clone(), windows.join("System32")] {
            let files = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
            all.extend(files.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))));
        }
        for side in [16, 20, 24, 32, 40, 48] {
            let (kind, mut with, mut most) = (of_kind("exe", side).unwrap(), 0, 0.0_f64);
            for path in all.iter().step_by(4).map(|p| p.to_str().unwrap()) {
                let theirs = image(path, side, SIIGBF_ICONONLY).unwrap().0;
                match own(path, side) {
                    Some(ours) => {
                        (with, most) = (with + 1, most.max(gap(&ours, &theirs)));
                        assert!(gap(&ours, &theirs) < 15.0, "{path} a {side}: {}", gap(&ours, &theirs));
                    }
                    None => assert!(gap(&kind, &theirs) < 1.0, "{path} a {side} no es el de su tipo"),
                }
            }
            println!("a {side}: {with} de {} con el suyo; lo más distinto, {most:.1}", all.len().div_ceil(4));
            assert!(with > 10 && with < all.len() / 4);
        }
    }

    #[test]
    fn de_que_tipos_hay_miniaturas() {
        let _com = Com::new();
        let got = ["jpg", "png", "bmp", "gif", "txt", "exe", "zzqq"].map(has_inside);
        assert_eq!(got, [true, true, true, true, false, false, false]);
    }
}
