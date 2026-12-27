//! Recorre una carpeta, o un disco entero, en varios hilos. Solo mira: ni abre los archivos ni sigue
//! los enlaces a otras carpetas, que se contarían dos veces, y no hace bajar nada de la nube.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use tessera_core::disk::{Id, Large, Largest, ROOT, Tree, join};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::core::PCWSTR;

/// Los archivos más grandes que se recuerdan.
const LARGEST: usize = 200;
/// Lo que se le pide a Windows de cada vez, en palabras de 8 bytes.
const BLOCK: usize = 64 * 1024 / 8;
/// Desde este tamaño se mira si el archivo se ha contado ya con otro nombre. Mirarlos todos serían
/// decenas de megas en la memoria.
const BIG: u64 = 1 << 20;
/// La marca de los enlaces que llevan a otro sitio, como `IsReparseTagNameSurrogate`.
const ELSEWHERE: u32 = 0x2000_0000;

/// Lo que se va sabiendo.
pub struct State {
    pub tree: Tree,
    pub largest: Largest,
    /// Las carpetas que Windows no deja leer.
    pub denied: u32,
    pub done: bool,
    /// La que se pidió ya no está, o el disco no contesta.
    pub missing: bool,
    /// De las carpetas que llevan a la que se quiere ver, la última que se ha encontrado, y los
    /// nombres de las que faltan.
    pub here: Id,
    toward: VecDeque<Box<[u8]>>,
    /// Las que faltan por leer, y las que se dejan para cuando no quede ninguna otra.
    todo: Vec<Id>,
    last: Vec<Id>,
    /// Lo que se ha contado de cada archivo grande y de todos los de la carpeta de Windows, por su
    /// número. Casi todos los de Windows tienen dos nombres o más, y solo ocupan una vez.
    seen: HashMap<i64, u64>,
    /// Los hilos que están con una.
    busy: u32,
    stop: bool,
}

impl State {
    fn new(root: &[u8], toward: Vec<Box<[u8]>>) -> State {
        State {
            tree: Tree::new(root),
            largest: Largest::new(LARGEST),
            denied: 0,
            done: false,
            missing: false,
            here: ROOT,
            toward: toward.into(),
            todo: vec![ROOT],
            last: vec![],
            seen: HashMap::new(),
            busy: 0,
            stop: false,
        }
    }

    /// Lo que falte por leer de esa carpeta es lo siguiente.
    pub fn hurry(&mut self, id: Id) {
        let tree = &self.tree;
        // Se empieza por el final.
        self.todo.sort_by_cached_key(|t| tree.is_in(*t, id));
    }

    /// Ya se sabe cuál es la que se quiere ver, o que no está.
    pub fn is_settled(&self) -> bool {
        self.toward.is_empty()
    }

    pub fn path(&self, id: Id) -> PathBuf {
        exact(self.tree.path(id))
    }

    /// Dónde está uno de los más grandes.
    pub fn file(&self, l: &Large) -> PathBuf {
        let mut path = self.tree.path(l.at);
        join(&mut path, &l.name);
        exact(path)
    }
}

/// Los nombres salieron de `as_encoded_bytes`, y entre ellos solo va una barra: se pueden juntar.
fn exact(path: Vec<u8>) -> PathBuf {
    unsafe { OsString::from_encoded_bytes_unchecked(path) }.into()
}

struct Shared {
    state: Mutex<State>,
    more: Condvar,
    /// La carpeta de Windows.
    windows: PathBuf,
    /// Avisa de que ya está.
    ready: Box<dyn Fn() + Send + Sync>,
}

pub struct Walk {
    shared: Arc<Shared>,
}

impl Walk {
    /// `toward` lleva, desde la raíz, a la carpeta que se quiere ver: se leen antes que las demás.
    pub fn new(root: &Path, toward: Vec<Box<[u8]>>, ready: impl Fn() + Send + Sync + 'static) -> Walk {
        Walk::from(root, PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()), toward, ready)
    }

    fn from(root: &Path, windows: PathBuf, toward: Vec<Box<[u8]>>, ready: impl Fn() + Send + Sync + 'static) -> Walk {
        let state = State::new(root.as_os_str().as_encoded_bytes(), toward);
        let (state, more) = (Mutex::new(state), Condvar::new());
        let shared = Arc::new(Shared { state, more, windows, ready: Box::new(ready) });
        // Casi todo el tiempo es esperar al disco, y los que no tienen aguja atienden a muchos a la vez.
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let hands = if seeks(root) { 2 } else { (2 * cores).clamp(4, 16) };
        for _ in 0..hands {
            let shared = shared.clone();
            let _ = std::thread::Builder::new().name("disco".into()).spawn(move || shared.work());
        }
        Walk { shared }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state()
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.state().stop = true;
        self.shared.more.notify_all();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work(&self) {
        // Lo que se esté usando va primero.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        let (mut block, mut found) = (vec![0u64; BLOCK], Found::default());
        while let Some((id, path)) = self.next() {
            found.shared = within(&path, &self.windows);
            let read = found.read(&path, id == ROOT, &mut block);
            found.least = self.hand_in(id, read, &found);
        }
    }

    /// La siguiente carpeta por leer. Nada cuando ya no quedan.
    fn next(&self) -> Option<(Id, PathBuf)> {
        let mut s = self.state();
        loop {
            if s.stop {
                return None;
            }
            if let Some(id) = s.todo.pop() {
                s.busy += 1;
                return Some((id, s.path(id)));
            }
            if s.busy == 0 {
                return None;
            }
            s = self.more.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Devuelve lo que tiene que ocupar un archivo para estar entre los más grandes.
    fn hand_in(&self, id: Id, read: Result<(), WIN32_ERROR>, found: &Found) -> u64 {
        let mut s = self.state();
        s.busy -= 1;
        if read.is_err() {
            // La que se ha borrado mientras tanto no se cuenta como cerrada.
            s.denied += (read == Err(ERROR_ACCESS_DENIED)) as u32;
            s.missing |= id == ROOT;
        }
        for l in &found.large {
            if !s.seen.contains_key(&l.id) {
                s.largest.add(l.size, id, l.name.as_encoded_bytes());
            }
        }
        let mut size = found.size;
        for (file, of) in &found.each {
            // Lo que dice cada nombre puede ser de antes de que cambiara por otro: vale lo mayor.
            let known = s.seen.entry(*file).or_default();
            size += of.saturating_sub(*known);
            *known = (*known).max(*of);
        }
        let mut new: Vec<Id> = s.tree.read(id, &found.folders, found.files, size).collect();
        if id == s.here
            && let Some(name) = s.toward.pop_front()
        {
            match new.iter().position(|c| s.tree.name(*c).eq_ignore_ascii_case(&name)) {
                // La última es la primera que se lee.
                Some(n) => {
                    let next = new.remove(n);
                    s.here = next;
                    new.push(next);
                }
                None => s.toward.clear(),
            }
        }
        for new in new {
            // Guarda otro nombre de casi todo lo de Windows: al final, lo que ya se ha contado
            // donde se usa no se le cuenta a ella.
            let store = found.shared && s.tree.name(new).eq_ignore_ascii_case(b"WinSxS");
            if store { s.last.push(new) } else { s.todo.push(new) }
        }
        if s.busy == 0 && s.todo.is_empty() {
            s.todo = std::mem::take(&mut s.last);
        }
        let done = s.busy == 0 && s.todo.is_empty();
        if done {
            (s.done, s.seen) = (true, HashMap::new());
        }
        let least = s.largest.least();
        drop(s);
        if done {
            (self.ready)();
        }
        self.more.notify_all();
        least
    }
}

/// Lo que hay en una carpeta, sin entrar en las de dentro.
#[derive(Default)]
struct Found {
    folders: Vec<Name>,
    files: u32,
    size: u64,
    /// Está en la carpeta de Windows, donde casi todos pueden haberse contado ya con otro nombre.
    shared: bool,
    /// Lo que ocupan los que hay que mirar si se han contado ya, que no va en `size`.
    each: Vec<(i64, u64)>,
    /// Los que podrían estar entre los más grandes.
    large: Vec<File>,
    /// Lo que hay que ocupar para eso.
    least: u64,
    /// Los que dicen que no ocupan nada y tienen algo.
    empty: Vec<File>,
}

struct File {
    size: u64,
    /// Su número en el disco, el mismo con cualquiera de sus nombres.
    id: i64,
    name: OsString,
}

struct Name(OsString);

impl AsRef<[u8]> for Name {
    fn as_ref(&self) -> &[u8] {
        self.0.as_encoded_bytes()
    }
}

impl Found {
    fn read(&mut self, path: &Path, root: bool, block: &mut [u64]) -> Result<(), WIN32_ERROR> {
        (self.files, self.size) = (0, 0);
        self.folders.clear();
        self.each.clear();
        self.large.clear();
        let read = self.list(path, root, block);
        for f in std::mem::take(&mut self.empty) {
            self.count(File { size: packed(&path.join(&f.name)), ..f });
        }
        read
    }

    fn list(&mut self, path: &Path, root: bool, block: &mut [u64]) -> Result<(), WIN32_ERROR> {
        let dir = open(path, root)?;
        let mut which = FileIdBothDirectoryRestartInfo;
        loop {
            let size = size_of_val(block) as u32;
            // Lo que falla a medias se queda con lo leído.
            if let Err(e) = unsafe { GetFileInformationByHandleEx(dir.0, which, block.as_mut_ptr().cast(), size) } {
                let e = WIN32_ERROR(e.code().0 as u32 & 0xFFFF);
                return if matches!(e, ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err(e) };
            }
            which = FileIdBothDirectoryInfo;
            let mut at = block.as_ptr().cast::<u8>();
            loop {
                // Windows deja cada uno alineado a 8 bytes y con el nombre detrás.
                let (one, name) = unsafe {
                    let one = &*at.cast::<FILE_ID_BOTH_DIR_INFO>();
                    let from = (&raw const (*at.cast::<FILE_ID_BOTH_DIR_INFO>()).FileName).cast::<u16>();
                    (one, std::slice::from_raw_parts(from, one.FileNameLength as usize / 2))
                };
                self.note(one, name);
                if one.NextEntryOffset == 0 {
                    break;
                }
                at = unsafe { at.add(one.NextEntryOffset as usize) };
            }
        }
    }

    fn note(&mut self, one: &FILE_ID_BOTH_DIR_INFO, name: &[u16]) {
        let is = |what: FILE_FLAGS_AND_ATTRIBUTES| one.FileAttributes & what.0 != 0;
        // En los que llevan marca, viene donde el tamaño de los atributos.
        let elsewhere = is(FILE_ATTRIBUTE_REPARSE_POINT) && one.EaSize & ELSEWHERE != 0;
        if is(FILE_ATTRIBUTE_DIRECTORY) {
            // Las que solo están en la nube se bajarían al abrirlas, y aquí no ocupan nada.
            if name != [DOT] && name != [DOT, DOT] && !elsewhere && !is(FILE_ATTRIBUTE_RECALL_ON_OPEN) {
                self.folders.push(Name(OsString::from_wide(name)));
            }
            return;
        }
        self.files += 1;
        let (size, id) = (one.AllocationSize.max(0) as u64, one.FileId);
        // De los que comprime Windows para ahorrar sitio, y de los que están en la nube, dice que no
        // ocupan nada. Solo de los segundos es verdad.
        let away = is(FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS);
        if size == 0 && one.EndOfFile > 0 && !away {
            self.empty.push(File { size, id, name: OsString::from_wide(name) });
        } else if size >= self.least {
            self.count(File { size, id, name: OsString::from_wide(name) });
        } else {
            self.add(size, id);
        }
    }

    fn count(&mut self, f: File) {
        self.add(f.size, f.id);
        if f.size >= self.least {
            self.large.push(f);
        }
    }

    fn add(&mut self, size: u64, id: i64) {
        if self.shared || size >= BIG { self.each.push((id, size)) } else { self.size += size }
    }
}

/// Los archivos de una carpeta y lo que ocupa cada uno. Nada si no se deja leer.
pub fn files(path: &Path) -> Vec<(OsString, u64)> {
    let mut found = Found::default();
    let _ = found.read(path, true, &mut vec![0; BLOCK]);
    found.large.into_iter().map(|f| (f.name, f.size)).collect()
}

/// Lo que ocupa de verdad un archivo. No lo abre para leerlo.
fn packed(path: &Path) -> u64 {
    let (name, mut high) = (long(path), 0);
    let low = unsafe { GetCompressedFileSizeW(PCWSTR(name.as_ptr()), Some(&mut high)) };
    // Ese mismo número puede ser un tamaño o un fallo, y con él no merece la pena distinguirlos.
    if low == INVALID_FILE_SIZE { 0 } else { (high as u64) << 32 | low as u64 }
}

/// Si una ruta es esa carpeta o está dentro.
fn within(path: &Path, dir: &Path) -> bool {
    let (path, dir) = (path.as_os_str().as_encoded_bytes(), dir.as_os_str().as_encoded_bytes());
    !dir.is_empty()
        && path.get(..dir.len()).is_some_and(|p| p.eq_ignore_ascii_case(dir))
        && path.get(dir.len()).is_none_or(|c| *c == b'\\')
}

/// Si el disco lee con una aguja que tiene que ir de un sitio a otro: pedirle mucho a la vez lo
/// tendría ocupado para todo lo demás.
fn seeks(root: &Path) -> bool {
    let Some(Component::Prefix(p)) = root.components().next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = p.kind() else { return false };
    let name: Vec<u16> = format!(r"\\.\{}:", letter as char).encode_utf16().chain([0]).collect();
    let ask = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut says = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    unsafe {
        // Sin pedir permiso ni para leer: basta para preguntarle cómo es.
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let Ok(disk) =
            CreateFileW(PCWSTR(name.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
                .map(Handle)
        else {
            return false;
        };
        let (long, room) = (size_of_val(&ask) as u32, size_of_val(&says) as u32);
        let (ask, answer) = ((&raw const ask).cast(), (&raw mut says).cast());
        let told =
            DeviceIoControl(disk.0, IOCTL_STORAGE_QUERY_PROPERTY, Some(ask), long, Some(answer), room, None, None);
        told.is_ok() && says.IncursSeekPenalty != 0
    }
}

const DOT: u16 = b'.' as u16;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Con este principio las rutas pueden ser tan largas como haga falta.
fn long(path: &Path) -> Vec<u16> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let start = |s: &str| wide.iter().copied().take(s.len()).eq(s.encode_utf16());
    let (with, skip) = if start(r"\\?\") {
        ("", 0)
    } else if start(r"\\") {
        (r"\\?\UNC", 1)
    } else {
        (r"\\?\", 0)
    };
    with.encode_utf16().chain(wide[skip..].iter().copied()).chain([0]).collect()
}

/// Abre una carpeta para ver qué hay en ella, y nada más.
fn open(path: &Path, root: bool) -> Result<Handle, WIN32_ERROR> {
    let wide = long(path);
    // La que se pide puede ser un enlace; si lo es otra, ha cambiado desde que se miró.
    let own = if root { FILE_FLAGS_AND_ATTRIBUTES(0) } else { FILE_FLAG_OPEN_REPARSE_POINT };
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | own,
            None,
        )
    }
    .map(Handle)
    .map_err(|e| WIN32_ERROR(e.code().0 as u32 & 0xFFFF))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};
    use tessera_core::disk::{ROOT, Tree};

    /// Una carpeta que se borra al terminar.
    pub struct Place(pub PathBuf);

    impl Place {
        pub fn new(name: &str) -> Place {
            let dir = std::env::temp_dir().join(format!("tessera-disco-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        pub fn dir(&self, name: &str) -> PathBuf {
            std::fs::create_dir_all(self.0.join(name)).unwrap();
            self.0.join(name)
        }
        pub fn put(&self, name: &str, long: usize) -> PathBuf {
            std::fs::write(self.0.join(name), vec![7; long]).unwrap();
            self.0.join(name)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// La recorre entera.
    fn walked(root: &Path) -> Walk {
        done(Walk::new(root, vec![], || {}))
    }

    fn done(walk: Walk) -> Walk {
        let start = Instant::now();
        while !walk.state().done {
            assert!(start.elapsed() < Duration::from_secs(20), "no termina");
            std::thread::sleep(Duration::from_millis(5));
        }
        walk
    }

    /// Quien hace copias de seguridad lo lee todo aunque no le dejen, y en la CI las pruebas pueden
    /// nacer con ese permiso puesto.
    fn without_backup() {
        use windows::Win32::Security::*;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token).unwrap();
            let mut off = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_BACKUP_NAME, &mut off.Privileges[0].Luid).unwrap();
            AdjustTokenPrivileges(token, false, Some(&off), 0, None, None).unwrap();
            let _ = CloseHandle(token);
        }
    }

    fn sizes(t: &Tree) -> Vec<(String, u32, u64)> {
        let mut all: Vec<_> =
            t.children(ROOT).map(|c| (String::from_utf8_lossy(t.name(c)).into(), t.files(c), t.size(c))).collect();
        all.sort();
        all
    }

    /// Ocupa lo que mide y poco más: va por trozos enteros.
    fn about(size: u64, long: u64) -> bool {
        (long..=long + 0x10000).contains(&size)
    }

    #[test]
    fn suma_lo_que_hay_dentro() {
        let p = Place::new("suma");
        p.dir(r"uno\dentro\más adentro");
        p.dir("vacía");
        for (name, long) in [
            (r"uno\a.bin", 300_000),
            (r"uno\dentro\b.mp4", 900_000),
            (r"uno\dentro\más adentro\c.zip", 500_000),
            ("d", 100_000),
        ] {
            p.put(name, long);
        }
        let walk = walked(&p.0);
        let s = walk.state();
        let all = sizes(&s.tree);
        assert_eq!(all.iter().map(|x| (x.0.as_str(), x.1)).collect::<Vec<_>>(), [("uno", 3), ("vacía", 0)]);
        assert!(about(all[0].2, 1_700_000) && all[1].2 == 0, "{all:?}");
        assert!(about(s.tree.size(ROOT), 1_800_000) && s.tree.files(ROOT) == 4 && s.denied == 0);
        // Los más grandes, con su sitio.
        let large: Vec<_> = s.largest.sorted().iter().map(|l| s.file(l)).collect();
        assert_eq!(large[0], p.0.join(r"uno\dentro\b.mp4"));
        assert_eq!(large.len(), 4);
    }

    #[test]
    fn no_sigue_los_enlaces() {
        let (p, other) = (Place::new("enlaces"), Place::new("otra"));
        other.put("fuera", 400_000);
        p.put("dentro", 50_000);
        // Uno a otra carpeta, y otro que da vueltas.
        for (link, to) in [("cruce", &other.0), ("vuelta", &p.0)] {
            let out = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(p.0.join(link)).arg(to).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
        let walk = walked(&p.0);
        let s = walk.state();
        assert!(s.tree.files(ROOT) == 1 && about(s.tree.size(ROOT), 50_000), "{:?}", sizes(&s.tree));
        assert!(other.0.join("fuera").exists());
    }

    #[test]
    fn llega_a_las_rutas_largas_y_a_los_nombres_raros() {
        let p = Place::new("largas");
        let long = format!(r"\\?\{}\{}", p.0.display(), [&*"a".repeat(120); 4].join(r"\"));
        std::fs::create_dir_all(&long).unwrap();
        std::fs::write(format!(r"{long}\hondo"), vec![1; 70_000]).unwrap();
        // Con media letra suelta: no es texto correcto, pero Windows lo admite.
        let odd = p.0.join(std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x62]));
        std::fs::create_dir(&odd).unwrap();
        std::fs::write(odd.join("raro"), vec![1; 80_000]).unwrap();
        let walk = walked(&p.0);
        let s = walk.state();
        assert!(s.tree.files(ROOT) == 2 && about(s.tree.size(ROOT), 150_000) && s.denied == 0, "{:?}", sizes(&s.tree));
    }

    #[test]
    fn cuenta_las_que_no_se_dejan() {
        let p = Place::new("permiso");
        p.dir("cerrada");
        p.put(r"cerrada\secreto", 200_000);
        p.put("a la vista", 60_000);
        without_backup();
        let who = std::env::var("USERNAME").unwrap();
        let shut = |how: &[&str]| {
            assert!(Command::new("icacls").arg(p.0.join("cerrada")).args(how).output().unwrap().status.success());
        };
        shut(&["/deny", &format!("{who}:(RD)")]);
        let walk = walked(&p.0);
        shut(&["/remove:d", &who]);
        let s = walk.state();
        assert_eq!((s.denied, s.tree.files(ROOT)), (1, 1), "{:?}", sizes(&s.tree));
    }

    #[test]
    fn lo_que_windows_comprime_cuenta_lo_que_ocupa() {
        let p = Place::new("compacto");
        let file = p.put("texto.txt", 4_000_000);
        let out = Command::new("compact").args(["/c", "/exe:xpress4k"]).arg(&file).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let walk = walked(&p.0);
        let s = walk.state();
        let size = s.tree.size(ROOT);
        assert!(size > 0 && size < 1_000_000 && s.tree.files(ROOT) == 1, "{size}");
        assert_eq!(s.largest.sorted().len(), 1);
    }

    #[test]
    fn en_la_carpeta_de_windows_cada_archivo_cuenta_una_vez() {
        let p = Place::new("windows");
        p.dir(r"Windows\WinSxS");
        p.dir(r"Windows\System32");
        let twice = |name: &str, long: usize| {
            let one = p.put(&format!(r"Windows\WinSxS\{name}"), long);
            std::fs::hard_link(&one, p.0.join(r"Windows\System32").join(name)).unwrap();
            one
        };
        twice("a.dll", 300_000);
        let measure = || {
            let walk = done(Walk::from(&p.0, p.0.join("WINDOWS"), vec![], || {}));
            let s = walk.state();
            let inside = s.tree.children(s.tree.children(ROOT).next().unwrap());
            let mut all: Vec<_> = inside.map(|c| (s.tree.name(c).to_vec(), s.tree.files(c), s.tree.size(c))).collect();
            all.sort();
            (all[0].1, all[0].2, all[1].1, all[1].2, s.largest.sorted().len())
        };
        // Se le cuenta a la carpeta donde se usa, y no a la que guarda los otros nombres.
        let (files, system, others, store, large) = measure();
        assert!(files == 1 && about(system, 300_000) && others == 1 && store == 0 && large == 1, "{:?}", measure());
        // Si crece por uno de sus nombres, el otro puede seguir diciendo lo que medía.
        use std::io::Write;
        let one = twice("b.dll", 100_000);
        std::fs::OpenOptions::new().append(true).open(one).unwrap().write_all(&[7; 800_000]).unwrap();
        let (_, system, _, store, _) = measure();
        assert!(about(system + store, 1_200_000), "{system} {store}");
    }

    #[test]
    fn da_los_archivos_de_una_carpeta() {
        let p = Place::new("archivos");
        p.dir("otra");
        p.put(r"otra\no.bin", 5000);
        p.put("a.mp4", 300_000);
        p.put("vacío", 0);
        let mut all = files(&p.0);
        all.sort();
        let names: Vec<_> =
            all.iter().map(|(n, _)| String::from_utf8_lossy(n.as_encoded_bytes()).into_owned()).collect();
        assert_eq!(names, ["a.mp4", "vacío"]);
        assert!(about(all[0].1, 300_000) && all[1].1 == 0, "{all:?}");
        assert!(files(&p.0.join("no está")).is_empty());
    }

    #[test]
    fn uno_grande_con_dos_nombres_cuenta_una_vez() {
        let p = Place::new("nombres");
        p.dir("uno");
        p.dir("dos");
        let one = p.put(r"uno\juego.pak", 3_000_000);
        std::fs::hard_link(&one, p.0.join(r"dos\el mismo.pak")).unwrap();
        p.put(r"dos\otro.pak", 2_000_000);
        let walk = walked(&p.0);
        let s = walk.state();
        assert!(about(s.tree.size(ROOT), 5_000_000) && s.tree.files(ROOT) == 3, "{:?}", sizes(&s.tree));
        assert_eq!(s.largest.sorted().len(), 2);
    }

    #[test]
    fn sabe_donde_esta_la_que_se_quiere_ver() {
        let p = Place::new("hacia");
        p.dir(r"uno\Dentro\hondo");
        p.dir(r"dos\dentro");
        p.put(r"uno\Dentro\a.bin", 90_000);
        let toward = |names: &[&str]| names.iter().map(|n| n.as_bytes().into()).collect::<Vec<Box<[u8]>>>();
        for (names, found) in [
            (&[][..], &p.0.clone()),
            (&["uno", "dentro"], &p.0.join(r"uno\Dentro")),
            // Lo que ya no está se queda en la que lo tenía.
            (&["uno", "no está", "hondo"], &p.0.join("uno")),
        ] {
            let walk = done(Walk::new(&p.0, toward(names), || {}));
            let s = walk.state();
            assert!(s.is_settled());
            assert_eq!(&s.path(s.here), found);
        }
    }

    #[test]
    fn la_que_se_mira_se_lee_antes() {
        let mut s = State::new(b"C:\\", vec![]);
        let top: Vec<Id> = s.tree.read(ROOT, &["a", "b", "c"].map(|n| n.as_bytes()), 0, 0).collect();
        let deep: Vec<Id> = s.tree.read(top[0], &["x", "y"].map(|n| n.as_bytes()), 0, 0).collect();
        // La última es la primera que se lee.
        s.todo = vec![top[1], deep[0], top[2], deep[1]];
        s.hurry(top[0]);
        assert_eq!(s.todo, [top[1], top[2], deep[0], deep[1]]);
        s.hurry(top[1]);
        assert_eq!(s.todo, [top[2], deep[0], deep[1], top[1]]);
    }

    #[test]
    fn las_rutas_largas_van_con_su_principio() {
        for (path, to) in [
            (r"C:\", r"\\?\C:\"),
            (r"D:\Juegos", r"\\?\D:\Juegos"),
            (r"\\servidor\compartida\x", r"\\?\UNC\servidor\compartida\x"),
            (r"\\?\D:\ya", r"\\?\D:\ya"),
        ] {
            let long = long(Path::new(path));
            assert_eq!(String::from_utf16_lossy(&long[..long.len() - 1]), to);
        }
    }

    #[test]
    fn se_para_al_soltarlo() {
        let walk = Walk::new(Path::new(r"C:\"), vec![], || {});
        std::thread::sleep(Duration::from_millis(50));
        let shared = std::sync::Arc::downgrade(&walk.shared);
        drop(walk);
        let start = Instant::now();
        while shared.upgrade().is_some() {
            assert!(start.elapsed() < Duration::from_secs(5), "sigue");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn lo_que_no_esta_se_dice() {
        let walk = walked(Path::new(r"C:\no hay ninguna carpeta que se llame así"));
        assert!(walk.state().missing);
    }
}
