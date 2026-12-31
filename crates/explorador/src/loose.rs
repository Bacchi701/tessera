//! Lo que trae otro programa y aún no es ningún archivo. Lo que Windows no sabe sacar de donde está se lee aquí y se
//! deja en una carpeta aparte, y de ella va a su sitio como cualquier otro archivo.
//!
//! Todo esto pasa en el proceso que hace los encargos: quien lo trae puede tardar lo que quiera en darlo.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tessera_app::clipboard;
use tessera_app::drag::{self, block, has, kind, number, shape};
use tessera_core::loose::{Given, LONGEST, is_plain_link, places, says};
use tessera_core::route;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, SetFileTime};
use windows::Win32::System::Com::Marshal::CoUnmarshalInterface;
use windows::Win32::System::Com::StructuredStorage::{IStorage, StgCreateDocfile};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{CF_HDROP, OleGetClipboard, ReleaseStgMedium};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, IUnknown, w};

/// Lo que se espera a que un navegador empiece a descargar lo que se ha soltado, y cada cuánto se mira.
const BEGINS: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(50);
/// Lo que se tarda en pedirle a Windows que enseñe cómo va, que aún espera otro segundo, y cada cuánto se le dice.
const QUIET: Duration = Duration::from_millis(200);
const EACH: Duration = Duration::from_millis(100);
/// Lo que se lee de una vez.
const BITE: usize = 1 << 16;
/// Lo que ocupa como mucho un acceso directo a una página.
const LINK: u64 = 1 << 16;
/// De internet, para Windows.
const WEB: u32 = 3;

/// Lo que se ha soltado o, si es para pegarlo, lo que hay en el portapapeles si no ha cambiado desde entonces.
pub fn open(gift: Option<&[u8]>, clip: Option<u32>) -> windows::core::Result<IDataObject> {
    let Some(number) = clip else {
        let own = unsafe { SHCreateMemStream(gift) }.ok_or(E_OUTOFMEMORY)?;
        return unsafe { CoUnmarshalInterface(&own) };
    };
    let data = unsafe { OleGetClipboard() }?;
    if clipboard::number() == number { Ok(data) } else { Err(E_ABORT.into()) }
}

/// Las cosas que Windows sabe sacar de donde están: de un archivo comprimido, de un móvil o de la Papelera.
pub fn items(data: &IDataObject) -> Vec<IShellItem> {
    let all = || -> windows::core::Result<Vec<_>> {
        unsafe {
            let all: IShellItemArray = SHCreateShellItemArrayFromDataObject(data)?;
            (0..all.GetCount()?).map(|i| all.GetItemAt(i)).collect()
        }
    };
    if has(data, kind(CFSTR_SHELLIDLIST)) { all().unwrap_or_default() } else { vec![] }
}

/// Los archivos que un navegador descarga cuando ya se han soltado. Hasta entonces no los da, y desde entonces no
/// contesta hasta que los tiene. `to` es la carpeta a la que van.
pub fn files(data: &IDataObject, to: &str, spanish: bool) -> Haul {
    let (pace, end) = (Pace::new(&[], None, to, spanish), Instant::now() + BEGINS);
    let mut all = vec![];
    while all.is_empty() && has(data, CF_HDROP.0) && Instant::now() < end && !pace.is_stopped() {
        all = drag::files(data);
        if all.is_empty() {
            std::thread::sleep(PAUSE);
        }
    }
    Haul::of(all, vec![], &pace)
}

/// Una carpeta en la que ir dejando lo que se lee, que se borra al acabar. Se llama como el programa, que es lo que
/// dice Windows si pregunta algo al sacarlo de ella.
pub struct Nest(PathBuf);

impl Nest {
    pub fn new() -> Result<Self> {
        let own = |n: u32| std::env::temp_dir().join(format!("tessera-{}-{n}", std::process::id()));
        let root = (0..100).map(own).find(|p| fs::create_dir(p).is_ok()).ok_or(ErrorKind::PermissionDenied)?;
        let nest = Self(root);
        fs::create_dir(nest.path()).map(|()| nest)
    }

    pub fn path(&self) -> String {
        self.0.join("Tessera").to_string_lossy().into_owned()
    }
}

impl Drop for Nest {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(route::long(&self.0.to_string_lossy()));
    }
}

/// Dice qué trae, y lo da si se le pide.
pub fn has_notes(data: &IDataObject) -> bool {
    has(data, kind(CFSTR_FILEDESCRIPTORW))
}

/// Lo que cuenta de cada cosa quien las trae.
struct Note {
    given: Given,
    size: Option<u64>,
    when: Option<FILETIME>,
}

fn notes(data: &IDataObject) -> Vec<Note> {
    const ONE: usize = size_of::<FILEDESCRIPTORW>();
    let all = block(data, kind(CFSTR_FILEDESCRIPTORW)).unwrap_or_default();
    let Some((many, all)) = all.split_first_chunk() else { return vec![] };
    let one = |raw: &[u8; ONE]| {
        // SAFETY: son números y letras, y vale cualquiera.
        let d: FILEDESCRIPTORW = unsafe { raw.as_ptr().cast::<FILEDESCRIPTORW>().read_unaligned() };
        let (name, says) = (d.cFileName, |f: FD_FLAGS| d.dwFlags & f.0 as u32 != 0);
        let name = String::from_utf16_lossy(name.split(|u| *u == 0).next().unwrap_or_default());
        let is_folder = says(FD_ATTRIBUTES) && d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        Note {
            given: Given { name, is_folder },
            size: says(FD_FILESIZE).then_some(u64::from(d.nFileSizeHigh) << 32 | u64::from(d.nFileSizeLow)),
            when: says(FD_WRITESTIME).then_some(d.ftLastWriteTime),
        }
    };
    all.as_chunks::<ONE>().0.iter().take(u32::from_le_bytes(*many) as usize).map(one).collect()
}

/// De dónde viene, con los números de Windows, si no es de este equipo.
fn zone(data: &IDataObject) -> Option<u32> {
    if let Some(n) = number(data, kind(CFSTR_ZONEIDENTIFIER)) {
        return (n != 0).then_some(n);
    }
    // Un navegador no lo dice.
    let web = [CFSTR_INETURLW, w!("text/x-moz-url"), w!("HTML Format"), CFSTR_UNTRUSTEDDRAGDROP];
    web.into_iter().any(|name| has(data, kind(name))).then_some(WEB)
}

/// Enseña cómo va lo que tarda, y deja pararlo. Lo hace otro hilo: quien lo trae puede no contestar en mucho rato.
struct Pace {
    own: Arc<Own>,
    /// Al soltarlo, la ventana se va.
    goes_on: Option<Sender<()>>,
    watch: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Own {
    /// Lo que se ha leído, en bytes.
    read: AtomicU64,
    /// La persona no quiere seguir.
    is_stopped: AtomicBool,
}

impl Pace {
    /// `names` es lo que se copia y `all`, cuántos bytes son, si se sabe.
    fn new(names: &[String], all: Option<u64>, to: &str, spanish: bool) -> Self {
        let (own, says, reader) = (Arc::<Own>::default(), says(names, to, spanish), unsafe { GetCurrentThreadId() });
        let _ = unsafe { CoEnableCallCancellation(None) };
        let (goes_on, over) = channel();
        let shared = own.clone();
        let watch = std::thread::spawn(move || watch(&shared, all, says.map(HSTRING::from), &over, reader));
        Self { own, goes_on: Some(goes_on), watch: Some(watch) }
    }

    fn is_stopped(&self) -> bool {
        self.own.is_stopped.load(Relaxed)
    }

    /// Se han leído otros tantos bytes. Dice si hay que seguir.
    fn goes_on(&self, more: usize) -> bool {
        self.own.read.fetch_add(more as u64, Relaxed);
        !self.is_stopped()
    }
}

impl Drop for Pace {
    fn drop(&mut self) {
        self.goes_on = None;
        let _ = self.watch.take().map(JoinHandle::join);
        let _ = unsafe { CoDisableCallCancellation(None) };
    }
}

/// Hasta que se acabe de leer. `reader` es el hilo que lee.
fn watch(own: &Own, all: Option<u64>, [title, what, to]: [HSTRING; 3], over: &Receiver<()>, reader: u32) {
    let is_over = |long| over.recv_timeout(long) != Err(RecvTimeoutError::Timeout);
    if is_over(QUIET) {
        return;
    }
    let show = || -> windows::core::Result<IProgressDialog> {
        let how = if all.is_some() { PROGDLG_AUTOTIME } else { PROGDLG_MARQUEEPROGRESS | PROGDLG_NOTIME };
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let w: IProgressDialog = CoCreateInstance(&CLSID_ProgressDialog, None, CLSCTX_ALL)?;
            w.SetTitle(&title)?;
            w.SetLine(1, &what, false, None)?;
            w.SetLine(2, &to, false, None)?;
            w.StartProgressDialog(None, None::<&IUnknown>, how, None)?;
            Ok(w)
        }
    };
    let Ok(w) = show() else { return };
    while !is_over(EACH) {
        unsafe {
            let _ = all.map(|all| w.SetProgress64(own.read.load(Relaxed).min(all), all));
            if w.HasUserCancelled().as_bool() {
                own.is_stopped.store(true, Relaxed);
                // Tampoco se espera a que dé lo último que se le ha pedido.
                let _ = CoCancelCall(reader, 0);
            }
        }
    }
    let _ = unsafe { w.StopProgressDialog() };
}

/// Lo que se ha leído.
#[derive(Debug, Default, PartialEq)]
pub struct Haul {
    /// Dónde está cada cosa.
    pub all: Vec<String>,
    /// Cómo se llaman las que no se han podido leer, o a las que les falta algo.
    pub left: Vec<String>,
    /// La persona no ha querido seguir.
    pub stopped: bool,
}

impl Haul {
    /// Si se ha parado, como si no hubiera traído nada.
    fn of(all: Vec<String>, left: Vec<String>, pace: &Pace) -> Self {
        if pace.is_stopped() { Self { stopped: true, ..Self::default() } } else { Self { all, left, stopped: false } }
    }
}

/// Lee todo lo que trae y lo deja en una carpeta vacía. `to` es a la que irá después.
pub fn read(data: &IDataObject, folder: &str, to: &str, spanish: bool) -> Haul {
    let (notes, zone) = (notes(data), zone(data));
    let mut files = notes.iter().filter(|n| !n.given.is_folder);
    let size = files.try_fold(0u64, |all, n| Some(all.saturating_add(n.size?)));
    let given: Vec<_> = notes.iter().map(|n| n.given.clone()).collect();
    // Windows no lleva a ninguna parte las rutas de más de 260, y dos con el mismo nombre se distinguen con « (2)».
    let room = (MAX_PATH as usize).saturating_sub(folder.encode_utf16().count() + 8);
    let places = places(&given, room.clamp(64, LONGEST));
    // De lo que va dentro de una carpeta se cuenta ella.
    let whole = |i: usize| {
        let name = places[i].as_ref().unwrap_or(&given[i].name);
        name.split('\\').next().unwrap_or_default().to_string()
    };
    let once = |all: &[usize]| {
        let mut seen = HashSet::new();
        all.iter().map(|i| whole(*i)).filter(|name| seen.insert(route::key(name))).collect::<Vec<_>>()
    };
    let every: Vec<usize> = (0..notes.len()).collect();
    let pace = Pace::new(&once(&every), size, to, spanish);
    let is_read = |i: &usize| {
        let (note, Some(place)) = (&notes[*i], &places[*i]) else { return false };
        let path = route::long(&route::join(folder, place));
        let made =
            || if note.given.is_folder { fs::create_dir_all(&path) } else { save(data, *i, note, &path, zone, &pace) };
        !pace.is_stopped() && made().is_ok()
    };
    let (done, left): (Vec<_>, Vec<_>) = every.into_iter().partition(is_read);
    Haul::of(once(&done).iter().map(|name| route::join(folder, name)).collect(), once(&left), &pace)
}

/// Una de ellas, con todo lo que se sabe de ella.
fn save(data: &IDataObject, i: usize, note: &Note, path: &str, zone: Option<u32>, pace: &Pace) -> Result<()> {
    fs::create_dir_all(route::parent(path).unwrap_or_default())?;
    let any = (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0 | TYMED_ISTORAGE.0) as u32;
    let mut m =
        unsafe { data.GetData(&FORMATETC { lindex: i as i32, tymed: any, ..shape(kind(CFSTR_FILECONTENTS)) }) }?;
    // SAFETY: lo que hay es lo que dice que hay.
    let done = unsafe {
        match TYMED(m.tymed as i32) {
            TYMED_HGLOBAL => {
                let all = clipboard::bytes_in(m.u.hGlobal);
                // El trozo de memoria puede ser más grande.
                let many = note.size.map_or(all.len(), |n| all.len().min(n as usize));
                fs::write(path, &all[..many]).inspect(|()| _ = pace.goes_on(many))
            }
            TYMED_ISTREAM => {
                m.u.pstm.as_ref().map_or(Err(ErrorKind::InvalidData.into()), |from| parts(from, path, pace))
            }
            TYMED_ISTORAGE => m.u.pstg.as_ref().map_or(Err(ErrorKind::InvalidData.into()), |from| storage(from, path)),
            _ => Err(Error::from(ErrorKind::Unsupported)),
        }
    };
    unsafe { ReleaseStgMedium(&mut m) };
    done.and_then(|()| label(path, note, zone)).inspect_err(|_| _ = fs::remove_file(path))
}

fn parts(from: &IStream, path: &str, pace: &Pace) -> Result<()> {
    let (mut to, mut some) = (File::create(path)?, vec![0; BITE]);
    // Hay quien lo da después de escribirlo, sin volver al principio.
    let _ = unsafe { from.Seek(0, STREAM_SEEK_SET, None) };
    loop {
        let mut many = 0;
        unsafe { from.Read(some.as_mut_ptr().cast(), BITE as u32, Some(&mut many)) }.ok()?;
        if many == 0 {
            return Ok(());
        }
        to.write_all(&some[..many as usize])?;
        if !pace.goes_on(many as usize) {
            return Err(ErrorKind::Interrupted.into());
        }
    }
}

/// Un archivo con otros dentro, como los correos de Outlook.
fn storage(from: &IStorage, path: &str) -> Result<()> {
    let how = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE | STGM_TRANSACTED;
    unsafe {
        let to = StgCreateDocfile(&HSTRING::from(path), how, None)?;
        from.CopyTo(None, None, &to)?;
        to.Commit(STGC_DEFAULT.0 as u32)?;
    }
    Ok(())
}

/// Apunta de dónde viene y de cuándo es.
fn label(path: &str, note: &Note, zone: Option<u32>) -> Result<()> {
    let name = route::name(path);
    let is_link = || {
        let mut all = vec![];
        let read = File::open(path).and_then(|f| f.take(LINK + 1).read_to_end(&mut all));
        read.is_ok() && is_plain_link(name, &all)
    };
    if let Some(zone) = zone
        && !(route::ext(name) == "url" && is_link())
    {
        // Hay discos que no lo admiten, y entonces Windows tampoco lo apunta.
        let _ = fs::write(format!("{path}:Zone.Identifier"), format!("[ZoneTransfer]\r\nZoneId={zone}\r\n"));
    }
    if let Some(when) = &note.when {
        // Lo último, que apuntar lo de antes la cambia.
        let own = File::options().write(true).open(path)?;
        let _ = unsafe { SetFileTime(HANDLE(own.as_raw_handle()), None, None, Some(when)) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bag::{Bag, How, Thing};
    use crate::place::{Com, Place};
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::System::Com::StructuredStorage::StgOpenStorage;

    /// Lo lee en la carpeta de la prueba.
    fn haul(p: &Place, bag: Bag) -> Haul {
        read(&bag.into(), &p.at(""), "", true)
    }

    /// Lo que hay apuntado de dónde viene un archivo.
    fn mark(path: &str) -> Option<String> {
        fs::read_to_string(format!("{path}:Zone.Identifier")).ok()
    }

    #[test]
    fn se_lee_como_venga() {
        let _com = Com::new();
        let p = Place::new("leer");
        let long: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
        // El 2 de enero de 2020, en lo que cuenta Windows.
        let when = 132_224_256_000_000_000u64;
        let filetime = FILETIME { dwLowDateTime: when as u32, dwHighDateTime: (when >> 32) as u32 };
        let mut all = vec![
            Thing::new("sub", "", How::Folder),
            Thing::new(r"sub\a.txt", "a", How::Block(5)),
            Thing::new("vacío.txt", "", How::Block(1)),
            Thing::new("largo.bin", &long, How::Parts(1000, Duration::ZERO)),
            Thing::new("correo.msg", "hola", How::Storage),
            Thing::new("¿qué?.txt", "?", How::Block(0)),
            // Aunque su carpeta no venga.
            Thing::new(r"otra\más\b.txt", "b", How::Parts(1, Duration::ZERO)),
        ];
        all[5].is_sized = false;
        all[5].when = Some(filetime);
        let own = haul(&p, Bag::of(&all).with(CFSTR_ZONEIDENTIFIER, &[4, 0, 0, 0]));
        assert_eq!(own.all, p.all(&["sub", "vacío.txt", "largo.bin", "correo.msg", "¿qué_.txt", "otra"]));
        assert_eq!((own.left, own.stopped), (vec![], false));
        assert_eq!(fs::read(p.at("largo.bin")).unwrap(), long);
        unsafe {
            let how = STGM_READ | STGM_SHARE_DENY_WRITE;
            let mail = StgOpenStorage(&HSTRING::from(p.at("correo.msg")), None, how, None, 0).unwrap();
            let inside = mail.OpenStream(w!("dentro"), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0).unwrap();
            let (mut text, mut many) = ([0u8; 9], 0);
            inside.Read(text.as_mut_ptr().cast(), 9, Some(&mut many)).unwrap();
            assert_eq!((&text[..4], many), (&b"hola"[..], 4));
        }
        ["largo.bin", "correo.msg"].iter().for_each(|n| fs::remove_file(p.at(n)).unwrap());
        assert_eq!(p.tree(), r"otra\ | otra\más\ | otra\más\b.txt=b | sub\ | sub\a.txt=a | vacío.txt= | ¿qué_.txt=?");
        for name in [r"sub\a.txt", "vacío.txt", "¿qué_.txt", r"otra\más\b.txt"] {
            assert_eq!(mark(&p.at(name)).as_deref(), Some("[ZoneTransfer]\r\nZoneId=4\r\n"), "{name}");
        }
        assert_eq!(fs::metadata(p.at("¿qué_.txt")).unwrap().last_write_time(), when);
    }

    /// Lo que no da se cuenta, y de lo que se queda a medias no queda nada.
    #[test]
    fn lo_que_no_da() {
        let _com = Com::new();
        let p = Place::new("no da");
        let all = [
            Thing::new("a.txt", "a", How::Never),
            Thing::new("b.bin", [7; 200_000], How::Breaks(100_000)),
            Thing::new("c.txt", "c", How::Block(0)),
            Thing::new(r"sub\uno.txt", "1", How::Block(0)),
            Thing::new(r"sub\dos.txt", "2", How::Never),
            Thing::new(r"SUB\tres.txt", "3", How::Never),
            Thing::new("..", "4", How::Block(0)),
        ];
        let own = haul(&p, Bag::of(&all));
        assert_eq!(own.all, p.all(&["c.txt", "sub"]));
        assert_eq!(own.left, ["a.txt", "b.bin", "sub", ".."]);
        assert_eq!((p.tree().as_str(), own.stopped), (r"c.txt=c | sub\ | sub\uno.txt=1", false));
        // No viene de ningún sitio que se sepa.
        assert_eq!(mark(&p.at("c.txt")), None);
    }

    #[test]
    fn de_donde_viene() {
        let _com = Com::new();
        let link = "[InternetShortcut]\r\nURL=https://ejemplo.es/\r\n";
        for (kind, bytes, is) in [
            (CFSTR_ZONEIDENTIFIER, &[0, 0, 0, 0][..], None),
            (CFSTR_ZONEIDENTIFIER, &[1, 0, 0, 0], Some(1)),
            (CFSTR_INETURLW, b"h\0", Some(3)),
            (w!("text/x-moz-url"), b"h\0", Some(3)),
            (w!("HTML Format"), b"Version:0.9", Some(3)),
            (CFSTR_UNTRUSTEDDRAGDROP, &[1, 0, 0, 0], Some(3)),
            (CFSTR_FILENAMEW, b"a\0", None),
        ] {
            let p = Place::new("de dónde");
            let one = |name, what: &str| Thing::new(name, what, How::Block(0));
            let long = format!("{link}{}", "\r\n".repeat(1 << 16));
            let all = [
                one("a.txt", link),
                one("página.url", link),
                one("otra.url", "URL=file:///C:/x.exe"),
                one("larga.url", &long),
            ];
            haul(&p, Bag::of(&all).with(kind, bytes));
            let is = is.map(|n| format!("[ZoneTransfer]\r\nZoneId={n}\r\n"));
            // Un enlace de los de siempre se abre sin que Windows pregunte.
            let marks = ["a.txt", "otra.url", "larga.url", "página.url"].map(|n| mark(&p.at(n)));
            assert_eq!(marks, [is.clone(), is.clone(), is, None]);
        }
    }

    /// Los navegadores no dicen qué han descargado hasta que lo tienen.
    #[test]
    fn se_espera_a_lo_que_se_descarga() {
        let _com = Com::new();
        let start = Instant::now();
        let mut bag = Bag::default();
        bag.later = Some((start + Duration::from_millis(300), vec![r"C:\a.pdf".into()]));
        let is = Haul { all: vec![r"C:\a.pdf".into()], ..Haul::default() };
        assert_eq!(files(&bag.into(), "", true), is);
        assert!((300..2000).contains(&start.elapsed().as_millis()), "{:?}", start.elapsed());
        // A quien no lo dice no se le espera.
        let start = Instant::now();
        assert_eq!(files(&Bag::default().into(), "", true), Haul::default());
        assert!(start.elapsed() < BEGINS / 2);
    }

    #[test]
    fn la_carpeta_se_borra() {
        let (a, b) = (Nest::new().unwrap(), Nest::new().unwrap());
        assert!(a.path() != b.path() && a.path().ends_with(r"\Tessera"));
        fs::write(route::long(&route::join(&a.path(), &"a".repeat(240))), "a").unwrap();
        let (own, other) = (a.path(), b.path());
        drop(a);
        assert_eq!((fs::exists(route::parent(&own).unwrap()).unwrap(), fs::exists(&other).unwrap()), (false, true));
    }
}
