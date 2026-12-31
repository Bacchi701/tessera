//! Lee y escribe los archivos. Lo que había en uno no se quita hasta que lo nuevo está entero en el
//! disco, salvo que no haya otra manera.

use std::borrow::Cow;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tessera_app::pages::Windows;
use tessera_core::codec::{self, Code, Contents, Kind};
use tessera_core::docs::{Mark, Trouble, Was};
use tessera_core::text::Text;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::core::HSTRING;

/// Lo más que puede medir un archivo para abrirlo.
const MOST: u64 = 1 << 30;
/// Lo que se espera cada vez a que otro programa suelte un archivo, en milisegundos. Un antivirus, o
/// quien los copia a otra parte, los coge un momento en cuanto se escriben.
const WAITS: [u64; 5] = [10, 20, 40, 80, 150];
/// Lo que dice Windows cuando lo tiene otro.
const HELD: &[WIN32_ERROR] =
    &[ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_USER_MAPPED_FILE, ERROR_UNABLE_TO_REMOVE_REPLACED];
/// Y cuando lo que se intenta es poner uno encima. También lo dice si no hay permiso.
const HELD_OR_DENIED: &[WIN32_ERROR] = &[ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_ACCESS_DENIED];

fn say(e: WIN32_ERROR) -> Trouble {
    Trouble::Other(e.to_hresult().message())
}

fn code_of(e: &io::Error) -> WIN32_ERROR {
    WIN32_ERROR(e.raw_os_error().unwrap_or_default() as u32)
}

fn trouble(e: io::Error) -> Trouble {
    match code_of(&e) {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Trouble::Missing,
        NO_ERROR => Trouble::Other(e.to_string()),
        e => say(e),
    }
}

/// Lo vuelve a intentar un rato si falla por algo de eso.
fn patient<T>(codes: &[WIN32_ERROR], mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in WAITS {
        match f() {
            Err(e) if codes.contains(&code_of(&e)) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    f()
}

fn mark(m: &Metadata) -> Mark {
    Mark { time: m.last_write_time(), size: m.file_size() }
}

pub fn read(path: &str, kind: Option<Kind>) -> Result<(Contents, Mark), Trouble> {
    let file = patient(HELD, || OpenOptions::new().read(true).custom_flags(FILE_FLAG_SEQUENTIAL_SCAN.0).open(path));
    let is_folder = || fs::metadata(path).is_ok_and(|m| m.is_dir());
    let file = file.map_err(|e| if is_folder() { Trouble::Folder } else { trouble(e) })?;
    // «CON» o una tubería se abren como si lo fueran, y leer de ahí no acabaría nunca.
    if unsafe { GetFileType(HANDLE(file.as_raw_handle())) } != FILE_TYPE_DISK {
        return Err(say(ERROR_INVALID_NAME));
    }
    // De antes de leerlo: si alguien escribe mientras, luego se nota.
    let now = mark(&file.metadata().map_err(trouble)?);
    if now.size > MOST {
        return Err(Trouble::Big);
    }
    let mut all = vec![];
    all.try_reserve_exact(now.size as usize + 1).map_err(|_| say(ERROR_NOT_ENOUGH_MEMORY))?;
    file.take(MOST + 1).read_to_end(&mut all).map_err(trouble)?;
    if all.len() as u64 > MOST {
        return Err(Trouble::Big);
    }
    let contents = match kind {
        Some(kind) => codec::read_as(all, kind, &Windows),
        None => codec::read(all, &Windows),
    };
    Ok((contents, now))
}

/// Cómo está ahora un archivo, o nada si ya no está.
pub fn look(path: &str) -> Result<Option<Mark>, Trouble> {
    match fs::metadata(path) {
        Ok(m) => Ok(m.is_file().then(|| mark(&m))),
        Err(e) => match trouble(e) {
            Trouble::Missing => Ok(None),
            t => Err(t),
        },
    }
}

type Part<'a> = Option<Cow<'a, [u8]>>;

pub fn write(path: &str, code: Code, text: &Text, was: Was) -> Result<Mark, Trouble> {
    let parts = || codec::write(text, code, &Windows);
    // Antes de tocar nada, que existan todas las letras.
    let size = parts().map(|p| p.map(|p| p.len() as u64)).sum::<Option<u64>>().ok_or(Trouble::Letters)?;
    // Un enlace sigue siendo un enlace: se escribe en el archivo al que lleva.
    let own = Path::new(path);
    let is_link = fs::symlink_metadata(own).is_ok_and(|m| m.is_symlink());
    let to = if is_link { fs::canonicalize(own).unwrap_or(own.into()) } else { own.into() };
    let done = match fs::metadata(&to) {
        Ok(m) if m.is_dir() => return Err(Trouble::Folder),
        Ok(m) if !(was == Was::Any || was == Was::Same(mark(&m))) => return Err(Trouble::Changed),
        Ok(m) if m.permissions().readonly() => return Err(Trouble::Locked),
        Ok(_) => replace(&to, &parts, size),
        Err(_) => create(&to, parts()),
    };
    done.map_err(|e| if code_of(&e) == ERROR_FILE_EXISTS { Trouble::Changed } else { trouble(e) })?;
    // Escrito está. Si no se puede saber cómo ha quedado, la próxima vez que se mire se vuelve a leer.
    Ok(look(path).ok().flatten().unwrap_or(Mark { time: 0, size }))
}

/// Lo deja todo en el disco, no solo de camino.
fn fill<'a>(file: &File, parts: impl Iterator<Item = Part<'a>>) -> io::Result<()> {
    let mut out = BufWriter::with_capacity(1 << 18, file);
    for p in parts.flatten() {
        out.write_all(&p)?;
    }
    out.flush()?;
    match file.sync_all() {
        // Hay discos que no son de verdad y no saben hacerlo.
        Err(e) if matches!(code_of(&e), ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED) => Ok(()),
        done => done,
    }
}

/// Uno nuevo. Si no se puede entero, ninguno.
fn create<'a>(to: &Path, parts: impl Iterator<Item = Part<'a>>) -> io::Result<()> {
    let file = OpenOptions::new().write(true).create_new(true).open(to)?;
    let done = fill(&file, parts);
    if done.is_err() {
        drop(file);
        let _ = fs::remove_file(to);
    }
    done
}

/// Un archivo que solo usa este programa: al cambiarlo por otro no se pierde nada más.
pub fn swap<'a>(to: &Path, parts: impl Iterator<Item = Part<'a>>) -> io::Result<()> {
    let aside = to.with_extension("tmp");
    let _ = fs::remove_file(&aside);
    create(&aside, parts)?;
    patient(HELD_OR_DENIED, || fs::rename(&aside, to))
}

/// Lo nuevo se escribe entero al lado y se cambia de una vez por lo de antes, del que quedan los
/// permisos y lo demás. Si no puede ser así, en el mismo archivo.
fn replace<'a, P: Iterator<Item = Part<'a>>>(to: &Path, parts: &impl Fn() -> P, size: u64) -> io::Result<()> {
    let Some(aside) = beside(to).filter(|_| links(to) < 2) else { return in_place(to, parts(), size) };
    if create(&aside, parts()).is_err() {
        return in_place(to, parts(), size);
    }
    // Si no se dice dónde dejar mientras el de antes, Windows le pone un nombre y a veces lo olvida ahí.
    let old = aside.with_extension("old");
    let [now, new, was] = [to, &aside, &old].map(HSTRING::from);
    let done = patient(HELD, || unsafe {
        ReplaceFileW(&now, &new, &was, REPLACE_FILE_FLAGS(0), None, None).map_err(|_| io::Error::last_os_error())
    });
    // Se puede quedar a medias: el de antes ya no está, y el nuevo aún no se llama como él.
    if done.is_ok() || !to.exists() && fs::rename(&aside, to).is_ok() {
        let _ = fs::remove_file(old);
        return Ok(());
    }
    let done = in_place(to, parts(), size);
    if done.is_ok() || to.exists() {
        let _ = fs::remove_file(&aside);
    }
    done
}

/// Un nombre que no tenga nadie en su misma carpeta.
fn beside(to: &Path) -> Option<PathBuf> {
    // Con dos puntos no es un archivo, sino algo que va pegado a otro.
    to.file_name()?.to_str().filter(|n| !n.contains(':'))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u64);
    Some(to.with_file_name(format!("~tessera-{now:x}.tmp")))
}

/// Cuántos nombres tiene un archivo. Con más de uno, cambiarlo por otro los separaría.
fn links(to: &Path) -> u32 {
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    if let Ok(file) = OpenOptions::new().access_mode(0).open(to) {
        let _ = unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut about) };
    }
    about.nNumberOfLinks
}

/// Encima de lo que había, después de asegurarse de que cabe.
fn in_place<'a>(to: &Path, parts: impl Iterator<Item = Part<'a>>, size: u64) -> io::Result<()> {
    let file = patient(HELD, || OpenOptions::new().write(true).create(true).truncate(false).open(to))?;
    let was = file.metadata()?.len();
    if size > was
        && let Err(e) = file.set_len(size)
    {
        let _ = file.set_len(was);
        return Err(e);
    }
    fill(&file, parts)?;
    if size < was {
        file.set_len(size)?;
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use tessera_core::codec::WESTERN;

    /// Una carpeta para una prueba, que se borra al terminar.
    pub struct Dir(pub PathBuf);

    impl Dir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("tessera-notas-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            // La carpeta temporal de las pruebas viene abreviada.
            Self(fs::canonicalize(&dir).map_or(dir, |d| d.to_string_lossy().trim_start_matches(r"\\?\").into()))
        }

        pub fn path(&self, name: &str) -> String {
            self.0.join(name).display().to_string()
        }

        /// Deja un archivo con eso dentro.
        pub fn put(&self, name: &str, bytes: &[u8]) -> String {
            fs::write(self.0.join(name), bytes).unwrap();
            self.path(name)
        }

        /// Lo que hay en ella.
        pub fn names(&self) -> Vec<String> {
            let mut all: Vec<_> =
                fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().display().to_string()).collect();
            all.sort();
            all
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn is_wine() -> bool {
        std::env::var_os("WINEPREFIX").is_some()
    }

    fn text(t: &str) -> Text {
        Text::new(t.into())
    }

    fn put(path: &str, t: &str, was: Was) -> Result<Mark, Trouble> {
        write(path, Code::default(), &text(t), was)
    }

    fn is_other<T: std::fmt::Debug>(r: Result<T, Trouble>) {
        let Err(Trouble::Other(why)) = r else { panic!("{r:?}") };
        // Lo dice Windows, sin el número.
        assert!(why.len() > 5 && !why.contains("os error"), "{why}");
    }

    #[test]
    fn lo_que_se_lee_se_escribe_igual() {
        let d = Dir::new("igual");
        let long = "Renglón largo, con eñes y 😀.\r\nOtro\nY otro\r".repeat(4000);
        let utf16: Vec<u8> = [0xFEFF].into_iter().chain(long.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        for bytes in [&b""[..], b"hola", b"\xEF\xBB\xBFhola", b"a\xF1o \x80\x81\x00", long.as_bytes(), &utf16] {
            let path = d.put("a.txt", bytes);
            let (c, mark) = read(&path, None).unwrap();
            assert_eq!(mark.size, bytes.len() as u64);
            assert_eq!(look(&path), Ok(Some(mark)));
            let done = write(&path, c.code, &Text::new(c.text), Was::Same(mark)).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes, "{:?}", c.code);
            assert_eq!(look(&path), Ok(Some(done)));
            assert_eq!(d.names(), ["a.txt"]);
        }
        // Y diciendo cómo está escrito.
        let path = d.put("b.txt", "ñ".as_bytes());
        assert_eq!(read(&path, Some(Kind::Ansi(WESTERN))).unwrap().0.text, "Ã±");
    }

    #[test]
    fn se_crea_el_que_no_esta() {
        let d = Dir::new("crear");
        let mark = Mark { time: 1, size: 1 };
        for (i, was) in [Was::Any, Was::Missing, Was::Same(mark)].into_iter().enumerate() {
            let path = d.path(&format!("{i} ñ 日.txt"));
            let done = put(&path, "nuevo", was).unwrap();
            assert_eq!((fs::read_to_string(&path).unwrap(), done.size), ("nuevo".into(), 5));
            assert_eq!(look(&path), Ok(Some(done)));
        }
        assert_eq!(d.names().len(), 3);
        assert_eq!(put(&d.path(r"no está\a.txt"), "x", Was::Any), Err(Trouble::Missing));
    }

    #[test]
    fn lo_que_ha_cambiado_otro_no_se_toca() {
        let d = Dir::new("cambiado");
        let path = d.put("a.txt", b"antes");
        let mark = look(&path).unwrap().unwrap();
        // Lo mismo de largo, pero después.
        std::thread::sleep(std::time::Duration::from_millis(50));
        d.put("a.txt", b"luego");
        assert_eq!(put(&path, "x", Was::Same(mark)), Err(Trouble::Changed));
        assert_eq!(put(&path, "x", Was::Missing), Err(Trouble::Changed));
        assert_eq!((fs::read(&path).unwrap(), d.names()), (b"luego".to_vec(), vec!["a.txt".to_string()]));
        // Salvo que se diga que sí.
        assert_eq!(put(&path, "mío", Was::Any).map(|m| m.size), Ok(4));
        assert_eq!(fs::read_to_string(&path).unwrap(), "mío");
        // Si ya no está no hay nada que perder.
        fs::remove_file(&path).unwrap();
        assert_eq!(look(&path), Ok(None));
        assert!(put(&path, "x", Was::Same(mark)).is_ok());
    }

    #[test]
    fn se_dice_por_que_no_se_abre() {
        let d = Dir::new("abrir");
        assert_eq!(read(&d.path("no está.txt"), None), Err(Trouble::Missing));
        assert_eq!(read(&d.path(r"no está\a.txt"), None), Err(Trouble::Missing));
        assert_eq!(read(&d.0.display().to_string(), None), Err(Trouble::Folder));
        let path = d.put("a.txt", b"hola");
        let only = fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        is_other(read(&path, None));
        // No se sabe cómo está, que no es lo mismo que saber que ya no está.
        assert_ne!(look(&path), Ok(None));
        drop(only);
        assert!(read(&path, None).is_ok());
        // Lo que no es un archivo no se abre: leer de ahí no acabaría nunca.
        for name in [r"\\.\NUL", r"\\.\CON", r"\\.\pipe\tessera-no-hay"] {
            assert!(read(name, None).is_err(), "{name}");
        }
        fs::File::create(d.0.join("b.txt")).unwrap().set_len((1 << 30) + 1).unwrap();
        assert_eq!(read(&d.path("b.txt"), None), Err(Trouble::Big));
    }

    #[test]
    fn se_dice_por_que_no_se_guarda() {
        let d = Dir::new("guardar");
        assert_eq!(put(&d.0.display().to_string(), "x", Was::Any), Err(Trouble::Folder));
        let path = d.put("a.txt", b"antes");
        let ansi = Code { kind: Kind::Ansi(WESTERN), mark: false };
        assert_eq!(write(&path, ansi, &text("bien 日"), Was::Any), Err(Trouble::Letters));
        assert_eq!(write(&d.path("b.txt"), ansi, &text("bien 日"), Was::Any), Err(Trouble::Letters));

        let lock = |on| {
            let mut how = fs::metadata(&path).unwrap().permissions();
            how.set_readonly(on);
            fs::set_permissions(&path, how).unwrap();
        };
        lock(true);
        assert_eq!(put(&path, "x", Was::Any), Err(Trouble::Locked));
        lock(false);

        // Otro programa lo está leyendo y no deja que nadie escriba.
        let only = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        is_other(put(&path, "x", Was::Any));
        drop(only);
        assert_eq!((fs::read(&path).unwrap(), d.names()), (b"antes".to_vec(), vec!["a.txt".to_string()]));
    }

    /// Un antivirus, o quien copia los archivos a otra parte: lo cogen un momento, y justo después de
    /// que se escriba.
    #[test]
    fn se_espera_a_quien_lo_tiene_un_momento() {
        let d = Dir::new("momento");
        let path = d.put("a.txt", b"antes");
        // Sin compartirlo con nadie, y dejando solo que se lea y se escriba.
        for share in [0, 3] {
            let hold = || {
                let held = fs::OpenOptions::new().read(true).share_mode(share).open(&path).unwrap();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(120));
                    drop(held);
                })
            };
            let held = hold();
            assert_eq!(read(&path, None).unwrap().0.text, "antes");
            held.join().unwrap();
            let held = hold();
            put(&path, "ahora", Was::Any).unwrap();
            held.join().unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"ahora");
            let held = hold();
            swap(Path::new(&path), [Some(b"antes"[..].into())].into_iter()).unwrap();
            held.join().unwrap();
            assert_eq!((fs::read(&path).unwrap(), d.names()), (b"antes".to_vec(), vec!["a.txt".to_string()]));
        }
    }

    /// Lo tiene abierto otro que deja escribir, pero no que se cambie por uno nuevo.
    #[test]
    fn si_no_se_puede_cambiar_por_otro_se_escribe_en_el() {
        let d = Dir::new("sitio");
        let path = d.put("a.txt", "largo ".repeat(9000).as_bytes());
        let other = fs::OpenOptions::new().read(true).share_mode(3).open(&path).unwrap();
        for t in ["corto", &"más largo ".repeat(9000)] {
            let mark = put(&path, t, Was::Any).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), t);
            assert_eq!((look(&path), d.names()), (Ok(Some(mark)), vec!["a.txt".to_string()]));
        }
        drop(other);
        // O la carpeta no deja crear nada.
        if !is_wine() {
            let dir = d.0.display().to_string();
            let access = |what: &[&str]| {
                let done = Command::new("icacls").arg(&dir).args(what).creation_flags(0x0800_0000).output().unwrap();
                assert!(done.status.success(), "{done:?}");
            };
            access(&["/deny", "*S-1-1-0:(WD)"]);
            assert!(fs::write(d.0.join("b.txt"), "x").is_err());
            put(&path, "sin sitio al lado", Was::Any).unwrap();
            access(&["/remove:d", "*S-1-1-0"]);
            assert_eq!(fs::read_to_string(&path).unwrap(), "sin sitio al lado");
            assert_eq!(d.names(), ["a.txt"]);
        }
    }

    #[test]
    fn lo_demas_del_archivo_sigue_como_estaba() {
        let d = Dir::new("resto");
        let path = d.put("a.txt", b"antes");
        let born = fs::metadata(&path).unwrap().creation_time();
        const HIDDEN: u32 = 2;
        let run = |what: &str, args: &[&str]| {
            let done = Command::new(what).args(args).creation_flags(0x0800_0000).output().unwrap();
            assert!(done.status.success(), "{done:?}");
            String::from_utf8_lossy(&done.stdout).to_string()
        };
        if !is_wine() {
            run("icacls", &[&path, "/grant", "*S-1-5-7:(R)"]);
            fs::write(format!("{path}:zona"), "de internet").unwrap();
            run("attrib", &["+h", &path]);
        }
        let access = |path: &str| if is_wine() { String::new() } else { run("icacls", &[path]) };
        let was = access(&path);
        std::thread::sleep(std::time::Duration::from_millis(50));
        put(&path, "después", Was::Any).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "después");
        let now = fs::metadata(&path).unwrap();
        if !is_wine() {
            assert_eq!((now.creation_time(), now.file_attributes() & HIDDEN), (born, HIDDEN));
            assert_eq!(fs::read_to_string(format!("{path}:zona")).unwrap(), "de internet");
            assert_eq!(access(&path), was);
        }

        // Un archivo con dos nombres sigue siendo uno.
        let one = d.put("uno.txt", b"antes");
        if fs::hard_link(&one, d.0.join("dos.txt")).is_ok() {
            put(&one, "los dos", Was::Any).unwrap();
            assert_eq!(fs::read_to_string(d.0.join("dos.txt")).unwrap(), "los dos");
        }
        // Y un enlace, un enlace.
        let link = d.0.join("enlace.txt");
        let is_link = || fs::symlink_metadata(&link).is_ok_and(|m| m.is_symlink());
        if std::os::windows::fs::symlink_file(&one, &link).is_ok() && is_link() {
            let mark = put(&link.display().to_string(), "por el enlace", Was::Any).unwrap();
            assert!(is_link());
            assert_eq!(fs::read_to_string(&one).unwrap(), "por el enlace");
            assert_eq!(look(&link.display().to_string()), Ok(Some(mark)));
        }
        assert!(d.names().iter().all(|n| n.ends_with(".txt")), "{:?}", d.names());
    }

    /// En un disco sin sitio no se pierde lo que había.
    #[test]
    fn si_no_cabe_se_queda_lo_de_antes() {
        let d = Dir::new("lleno");
        let (disk, room) = (d.path("disco.vhd"), Path::new(r"Q:\"));
        // Hay que ser administrador y hacer un disco nuevo: solo en la máquina de pruebas.
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return println!("sin disco de prueba");
        }
        assert!(!room.exists());
        let run = |orders: &str| {
            let script = d.put("ordenes.txt", orders.as_bytes());
            let done = Command::new("diskpart").args(["/s", &script]).creation_flags(0x0800_0000).output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
        };
        run(&format!(
            "create vdisk file=\"{disk}\" maximum=16 type=fixed\r\nselect vdisk file=\"{disk}\"\r\nattach vdisk\r\n\
             create partition primary\r\nformat fs=ntfs quick\r\nassign letter=Q\r\n"
        ));
        let body = std::panic::catch_unwind(|| {
            let (path, was) = (r"Q:\a.txt", "antes ".repeat(50_000));
            fs::write(path, &was).unwrap();
            // Lo que cabe si se quita lo de antes, pero no al lado.
            let mut rest = 1 << 24;
            let mut n = 0;
            while rest > 1 << 12 {
                n += 1;
                let more = fs::File::create(format!(r"Q:\{n}.bin")).unwrap();
                if more.set_len(rest).is_err() {
                    rest /= 2;
                }
            }
            is_other(put(path, &"no cabe ".repeat(100_000), Was::Any));
            assert!(fs::read_to_string(path).unwrap() == was);
            let less = "cabe ".repeat(50_000);
            put(path, &less, Was::Any).unwrap();
            assert!(fs::read_to_string(path).unwrap() == less);
            is_other(put(r"Q:\nuevo.txt", &"no cabe ".repeat(100_000), Was::Any));
            let left = fs::read_dir(r"Q:\").unwrap().map(|f| f.unwrap().file_name().display().to_string());
            let left: Vec<_> = left.filter(|f| !f.ends_with(".bin") && !f.contains("System Volume")).collect();
            assert_eq!(left, ["a.txt"]);
        });
        run(&format!("select vdisk file=\"{disk}\"\r\ndetach vdisk\r\n"));
        body.unwrap();
    }
}
