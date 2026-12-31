//! Leer carpetas sin que la ventana espere. Cada una se lee en un hilo, que luego se queda a ver qué cambia en
//! ella hasta que se le pide otra.

use crate::drives::Drives;
use crate::fresh;
use crate::names::{self, Names};
use crate::peek;
use crate::recents::{self, Files};
use crate::search;
use crate::shell;
use crate::watch::{State, Watch};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tessera_app::trash;
use tessera_app::win::Signal;
use tessera_core::browse::Drive;
use tessera_core::browse_menu::{App, Fresh};
use tessera_core::browse_peek::{Glance, Inside};
use tessera_core::browse_seek::Search;
use tessera_core::folder::{Draft, Listing, Raw};
use tessera_core::route::{self, Wrong};
use tessera_core::tab::{Contents, Stage, Trouble};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{
    GetCurrentThread, INFINITE, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, WaitForMultipleObjects,
};
use windows::Win32::System::WindowsProgramming::{DRIVE_NO_ROOT_DIR, DRIVE_REMOTE, DRIVE_UNKNOWN};
use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
use windows::core::{Error, HSTRING};

/// Lo que se espera desde que algo cambia: lo normal es que cambien varias cosas seguidas.
const SOON: Duration = Duration::from_millis(30);
/// Entre una lectura y otra se descansa muchas veces lo que se tardó, para no gastar más del 2 % del tiempo.
const REST: u32 = 50;
const LEAST: Duration = Duration::from_millis(250);
const MOST: Duration = Duration::from_secs(10);
/// Lo que se deja a Windows para quitar un disco, y las veces que se vuelve a mirar si sigue ahí.
const GONE: Duration = Duration::from_secs(1);
const TRIES: u32 = 5;
/// Cada cuántos elementos se mira si hay que dejarlo.
pub const PART: u32 = 256;
/// Las carpetas que se miran para completar lo que se escribe.
const FOUND: usize = 1000;

/// Lo que cuenta quien lee.
pub enum News {
    /// Lo que hay en la carpeta que se pidió con ese número: la primera vez, y cada vez que cambia.
    Read(u64, Result<Contents, Trouble>),
    /// Las carpetas que empiezan como lo que se está escribiendo, con su ruta entera.
    Found(u64, Vec<String>),
    /// Lo que se va encontrando en las carpetas de dentro, con el número con el que se pidió buscarlo.
    Deep(u64, Listing, Stage),
    /// Las unidades del equipo, si no son las que ya se habían contado.
    Drives(Vec<Drive>),
    /// Los archivos del inicio.
    Files(Files),
    /// Los tipos de archivo que se pueden crear.
    Fresh(Vec<Fresh>),
    /// Con qué se pueden abrir los que acaban así.
    Apps(String, Vec<App>),
    /// Lo que hay dentro de lo que se ve en la vista rápida, con el número con el que se pidió mirarlo.
    Peek(u64, Inside),
    /// Cuántas cosas hay en la Papelera, y lo que ocupan.
    Bin(u64, u64),
}

pub struct Reader {
    shared: Arc<Shared>,
    heard: Receiver<(u64, News)>,
    /// La última carpeta pedida, con su número.
    now: Option<(u64, Arc<Call>)>,
    /// Para dejar lo que se esté buscando, y lo que se esté mirando.
    hunt: Option<Arc<AtomicBool>>,
    peek: Option<Arc<AtomicBool>>,
    finder: Arc<Errand<(u64, String, String)>>,
    drives: Arc<Drives>,
    files: Arc<Errand<()>>,
    fresh: Arc<Errand<()>>,
    apps: Arc<Errand<String>>,
    bin: Arc<Errand<()>>,
}

struct Shared {
    to: Sender<(u64, News)>,
    /// Los cambios que ha hecho la propia ventana. Lo leído antes del último ya no vale.
    changes: AtomicU64,
    names: Names,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Shared {
    fn say(&self, changes: u64, news: News) {
        let _ = self.to.send((changes, news));
        if let Some(wake) = self.wake.get() {
            wake();
        }
    }
}

impl Reader {
    pub fn new() -> Self {
        let (to, heard) = channel();
        let shared = Shared { to, changes: AtomicU64::new(0), names: Names::default(), wake: OnceLock::new() };
        let (finder, drives, files, fresh, apps, bin) = Default::default();
        let (now, hunt, peek) = (None, None, None);
        Self { shared: Arc::new(shared), heard, now, hunt, peek, finder, drives, files, fresh, apps, bin }
    }

    /// A quién se despierta cuando llega algo. Hasta entonces no se pierde nada.
    pub fn tell(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.shared.wake.set(Box::new(wake));
        if let Some(wake) = self.shared.wake.get() {
            wake();
        }
    }

    /// Lee una carpeta, y desde entonces cuenta lo que cambie en ella y no en la de antes. Con `fresh` se
    /// vuelve a preguntar también cómo se llaman las cosas.
    pub fn look(&mut self, turn: u64, path: &str, fresh: bool, spanish: bool) {
        self.leave();
        if fresh {
            self.shared.names.forget();
        }
        let (call, shared) = (Arc::new(Call::default()), self.shared.clone());
        self.now = Some((turn, call.clone()));
        let path = path.to_string();
        let work = move || work(&Look::new(turn, path, spanish), &call, &shared);
        if let Err(e) = std::thread::Builder::new().spawn(work) {
            let changes = self.shared.changes.load(SeqCst);
            self.shared.say(changes, News::Read(turn, Err(Trouble::Other(e.to_string()))));
        }
    }

    /// Deja la carpeta que se estaba mirando.
    pub fn leave(&mut self) {
        if let Some((_, call)) = self.now.take() {
            call.over.store(true, SeqCst);
            call.bell.raise();
        }
    }

    /// Busca en las carpetas que hay dentro de otra. Lo que se estuviera buscando se deja.
    pub fn search(&mut self, what: Option<Search>, spanish: bool) {
        let over = renew(&mut self.hunt, what.is_some());
        let (Some(what), Some(over)) = (what, over) else { return };
        let (shared, turn) = (self.shared.clone(), what.turn);
        let work = move || {
            aside();
            let say = |got, stage| shared.say(0, News::Deep(turn, got, stage));
            search::run(&what, &shared.names, spanish, || over.load(SeqCst), say);
        };
        if std::thread::Builder::new().spawn(work).is_err() {
            self.shared.say(0, News::Deep(turn, Listing::default(), Stage::Done));
        }
    }

    /// Mira dentro de algo para la vista rápida. Lo que se estuviera mirando se deja.
    pub fn peek(&mut self, what: Option<Glance>) {
        let over = renew(&mut self.peek, what.is_some());
        let (Some(what), Some(over)) = (what, over) else { return };
        let (shared, turn) = (self.shared.clone(), what.turn);
        let work = move || {
            if what.is_folder {
                aside();
            }
            peek::run(&what, || over.load(SeqCst), |got| shared.say(0, News::Peek(turn, got)));
        };
        if std::thread::Builder::new().spawn(work).is_err() {
            self.shared.say(0, News::Peek(turn, Inside::Nothing));
        }
    }

    /// La propia ventana ha cambiado algo en la carpeta: se lee ya, y se cuenta aunque parezca lo mismo.
    pub fn changed(&self) {
        self.shared.changes.fetch_add(1, SeqCst);
        self.ask(CHANGED);
    }

    /// Mientras no se vea la ventana no hay nada que mirar.
    pub fn rest(&self) {
        self.turn(true, 0);
    }

    /// Se vuelve a la ventana. Si la carpeta se está vigilando no hace falta nada.
    pub fn front(&self) {
        self.turn(false, FRONT);
    }

    fn turn(&self, rests: bool, what: u32) {
        if let Some((_, call)) = &self.now {
            call.rests.store(rests, SeqCst);
        }
        self.ask(what);
    }

    fn ask(&self, what: u32) {
        if let Some((_, call)) = &self.now {
            call.asks.fetch_or(what, SeqCst);
            call.bell.raise();
        }
    }

    /// Las carpetas de una que empiezan por algo. Solo se contesta a lo último que se pide.
    pub fn complete(&self, turn: u64, folder: &str, start: &str) {
        let shared = self.shared.clone();
        let ask = (turn, folder.to_string(), start.to_string());
        self.finder.ask(ask, move |(turn, folder, start)| shared.say(0, News::Found(turn, starting(&folder, &start))));
    }

    /// Cómo llama Windows a las cosas.
    pub fn names(&self) -> &Names {
        &self.shared.names
    }

    /// Pregunta qué unidades hay ahora, y las cuenta si no son las de antes.
    pub fn drives(&self, spanish: bool) {
        let shared = self.shared.clone();
        self.drives.look(spanish, move |all| shared.say(0, News::Drives(all)));
    }

    /// Vuelve a mirar los archivos del inicio, y los cuenta.
    pub fn files(&self, spanish: bool) {
        let shared = self.shared.clone();
        self.files.ask((), move |()| {
            let changes = shared.changes.load(SeqCst);
            let all = recents::files();
            // De qué son se pregunta aquí, y luego la ventana ya lo sabe.
            for (path, _) in all.stars.iter().chain(&all.recent) {
                shared.names.kind(&route::ext(route::name(path)), spanish);
            }
            shared.say(changes, News::Files(all));
        });
    }

    /// Mira qué tipos de archivo se pueden crear, y los cuenta.
    pub fn fresh(&self) {
        let shared = self.shared.clone();
        self.fresh.ask((), move |()| shared.say(0, News::Fresh(fresh::all())));
    }

    /// Pregunta con qué se pueden abrir los que acaban así, y lo cuenta. Si no se puede saber, no dice nada.
    pub fn apps(&self, ext: String) {
        let shared = self.shared.clone();
        self.apps.ask(ext, move |ext| {
            if let Some(all) = shell::apps(ext.clone()) {
                shared.say(0, News::Apps(ext, all));
            }
        });
    }

    /// Pregunta cuánto hay en la Papelera, y lo cuenta.
    pub fn bin(&self) {
        let shared = self.shared.clone();
        self.bin.ask((), move |()| {
            let mut all = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
            if unsafe { SHQueryRecycleBinW(None, &mut all) }.is_ok() {
                shared.say(0, News::Bin(all.i64NumItems as u64, all.i64Size as u64));
            }
        });
    }

    /// Lo que ha llegado, esperando como mucho `most` a que haya algo.
    pub fn news(&self, most: Duration) -> Vec<News> {
        let first = if most.is_zero() { None } else { self.heard.recv_timeout(most).ok() };
        let all: Vec<_> = first.into_iter().chain(self.heard.try_iter()).collect();
        let (changes, turn) = (self.shared.changes.load(SeqCst), self.now.as_ref().map(|(turn, _)| *turn));
        // De una carpeta solo vale lo último, y si se ha leído después de lo último que ha hecho la ventana.
        let good = |(own, n): &(u64, News)| match n {
            News::Read(t, _) => *own == changes && Some(*t) == turn,
            News::Files(_) => *own == changes,
            News::Found(..) | News::Deep(..) | News::Drives(_) => true,
            News::Fresh(_) | News::Apps(..) | News::Peek(..) | News::Bin(..) => true,
        };
        let last = all.iter().rposition(|n| good(n) && matches!(n.1, News::Read(..)));
        let all = all.into_iter().enumerate();
        all.filter(|(i, n)| good(n) && (!matches!(n.1, News::Read(..)) || Some(*i) == last)).map(|(_, n)| n.1).collect()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.leave();
        self.search(None, false);
        self.peek(None);
    }
}

/// Dice que se deje lo de antes. Si hay algo nuevo, con qué se le dirá a él.
fn renew(over: &mut Option<Arc<AtomicBool>>, is_on: bool) -> Option<Arc<AtomicBool>> {
    if let Some(over) = over.take() {
        over.store(true, SeqCst);
    }
    *over = is_on.then(Arc::default);
    over.clone()
}

/// Deja que lo demás vaya delante de este hilo.
fn aside() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// Un hilo que hace lo último que se le ha pedido, y se va cuando no le queda nada.
struct Errand<T>(Mutex<(Option<T>, bool)>);

impl<T> Default for Errand<T> {
    fn default() -> Self {
        Self(Mutex::new((None, false)))
    }
}

impl<T: Send + 'static> Errand<T> {
    fn ask(self: &Arc<Self>, what: T, run: impl Fn(T) + Send + 'static) {
        let mut own = names::lock(&self.0);
        own.0 = Some(what);
        if std::mem::replace(&mut own.1, true) {
            return;
        }
        drop(own);
        let all = self.clone();
        let work = move || {
            loop {
                let mut own = names::lock(&all.0);
                let Some(what) = own.0.take() else {
                    own.1 = false;
                    return;
                };
                drop(own);
                run(what);
            }
        };
        if std::thread::Builder::new().spawn(work).is_err() {
            names::lock(&self.0).1 = false;
        }
    }
}

const CHANGED: u32 = 1;
const FRONT: u32 = 2;

/// Lo que se le dice al hilo de una carpeta.
#[derive(Default)]
struct Call {
    bell: Signal,
    over: AtomicBool,
    /// La ventana no se ve.
    rests: AtomicBool,
    asks: AtomicU32,
}

impl Call {
    fn is_over(&self) -> bool {
        self.over.load(SeqCst)
    }

    /// Se le ha pedido, y ya no.
    fn takes(&self, what: u32) -> bool {
        self.asks.fetch_and(!what, SeqCst) & what != 0
    }
}

/// La carpeta que se lee.
struct Look {
    turn: u64,
    path: String,
    spanish: bool,
    /// Con el principio que la deja ser larga.
    long: HSTRING,
    /// No está en la red.
    is_near: bool,
}

impl Look {
    fn new(turn: u64, path: String, spanish: bool) -> Self {
        let (long, is_near) = (HSTRING::from(route::long(&path)), is_near(&path));
        Self { turn, path, spanish, long, is_near }
    }
}

/// Está en una unidad de este equipo, y no en la red.
pub fn is_near(path: &str) -> bool {
    !path.starts_with(r"\\") && {
        let root = HSTRING::from(route::crumbs(path).swap_remove(0).path);
        ![DRIVE_REMOTE, DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR].contains(&unsafe { GetDriveTypeW(&root) })
    }
}

fn work(look: &Look, call: &Call, shared: &Shared) {
    // Lo último que se ha contado, para no contar dos veces lo mismo.
    let mut told = None;
    let mut tries = 0;
    loop {
        let changes = shared.changes.load(SeqCst);
        call.takes(FRONT);
        if call.takes(CHANGED) {
            told = None;
        }
        // Primero se vigila y luego se lee: así no se escapa nada.
        let watch = Watch::new(&look.long);
        let wanted = || watch.as_ref().is_some_and(|w| matches!(w.state(), State::Wanted | State::Leaving));
        let start = Instant::now();
        let got = read(look, &shared.names, || call.is_over() || wanted());
        let end = Instant::now();
        if call.is_over() {
            return;
        }
        let mut next = None;
        match got {
            // La ventana ha cambiado algo mientras tanto: se vuelve a leer en cuanto lo diga.
            _ if changes != shared.changes.load(SeqCst) => {}
            Some((Err(e), _)) if tries > 0 && e != Trouble::Missing => {
                tries -= 1;
                next = Some(end + GONE);
            }
            Some((got, mark)) => {
                tries = 0;
                if told.replace(mark) != Some(mark) {
                    shared.say(changes, News::Read(look.turn, got));
                }
            }
            None => {}
        }
        let pause = ((end - start) * REST).clamp(LEAST, MOST);
        if !wait(call, watch, next, end + pause, &mut tries) {
            return;
        }
    }
}

/// Espera a que haya que volver a leer, que nunca es antes de `free`. Si dice que no, es que no hay que seguir.
fn wait(call: &Call, mut watch: Option<Watch>, mut next: Option<Instant>, free: Instant, tries: &mut u32) -> bool {
    loop {
        let mut bells = vec![call.bell.0];
        bells.extend(watch.iter().flat_map(Watch::bells));
        let most = next.map_or(INFINITE, |n| n.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        unsafe { WaitForMultipleObjects(&bells, false, most) };
        if call.is_over() {
            return false;
        }
        // En este orden: quien vuelve dice primero que ya no se descansa, y después que ha vuelto.
        let is_back = call.takes(FRONT);
        let rests = call.rests.load(SeqCst);
        if rests {
            (watch, next) = (None, None);
        }
        let is_needed = is_back && !rests && watch.is_none() && next.is_none();
        if is_needed || call.asks.load(SeqCst) & CHANGED != 0 {
            return true;
        }
        let state = watch.as_ref().map_or(State::Still, Watch::state);
        if state != State::Still {
            // Al soltarla sigue quien estuviera esperando.
            watch = None;
            let soon = if state == State::Leaving { GONE } else { SOON };
            next = Some((Instant::now() + soon).max(free));
            if state == State::Leaving {
                *tries = TRIES;
            }
        }
        if next.is_some_and(|n| n <= Instant::now()) {
            return true;
        }
    }
}

/// Lee una carpeta entera, y saca de lo que ha visto un número que cambia si cambia algo. Nada si `stop` dice
/// que se deje.
fn read(look: &Look, names: &Names, stop: impl Fn() -> bool) -> Option<(Result<Contents, Trouble>, u64)> {
    let (mut all, mut mark) = (Draft::new(&names.folder(look.spanish)), DefaultHasher::new());
    let mut n = 0;
    let done = each(&within(&look.path, "*"), FindExSearchNameMatch, |f, name| {
        as_raw(&look.path, f, name, look.is_near.then_some(names), |r| {
            (name, r.bits, r.size, r.changed, r.made).hash(&mut mark);
            all.add(r);
        });
        n += 1;
        n % PART != 0 || !stop()
    });
    match done {
        Ok(true) => {}
        Ok(false) => return None,
        Err(e) => {
            let e = trouble(&e, look);
            format!("{e:?}").hash(&mut mark);
            return Some((Err(e), mark.finish()));
        }
    }
    let list = all.finish(|ext| names.kind(ext, look.spanish), names::key);
    let given = if look.is_near { names.along(&look.path) } else { vec![] };
    Some((Ok(Contents { list, given, ..Contents::default() }), mark.finish()))
}

/// Lo que se mira de cada elemento. Lo demás puede cambiar sin que se note en la ventana.
const SEEN: u32 = FILE_ATTRIBUTE_DIRECTORY.0
    | FILE_ATTRIBUTE_HIDDEN.0
    | FILE_ATTRIBUTE_SYSTEM.0
    | FILE_ATTRIBUTE_READONLY.0
    | FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_PINNED.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;

/// Un elemento de una carpeta, como lo quiere el núcleo. Con `names` se mira si Windows le da otro nombre, que en la red
/// sería ir a por ello.
pub fn as_raw<T>(
    folder: &str,
    f: &WIN32_FIND_DATAW,
    name: &[u16],
    names: Option<&Names>,
    go: impl FnOnce(Raw) -> T,
) -> T {
    let bits = f.dwFileAttributes & SEEN;
    let size = (u64::from(f.nFileSizeHigh) << 32) | u64::from(f.nFileSizeLow);
    let [changed, made] =
        [f.ftLastWriteTime, f.ftCreationTime].map(|t| (i64::from(t.dwHighDateTime) << 32) | i64::from(t.dwLowDateTime));
    let is_folder = bits & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let (name, whole) =
        String::from_utf16(name).map_or_else(|_| (String::from_utf16_lossy(name), false), |n| (n, true));
    let path = route::join(folder, &name);
    let given = names.filter(|_| is_folder).and_then(|names| names.other(&path, bits));
    let odd = !whole || is_odd(&name, &path);
    go(Raw { name: &name, given: given.as_deref(), odd, folder: is_folder, bits, size, changed, made })
}

/// Con ese nombre Windows no encontraría el archivo, o encontraría otro.
fn is_odd(name: &str, path: &str) -> bool {
    match route::wrong(name) {
        // Los que se quedaba para sí, como `aux.txt`. En los Windows de ahora valen casi todos.
        Some(Wrong::Taken) => !trash::is_exact(Path::new(path)),
        Some(_) => true,
        None => name.ends_with(['.', ' ']),
    }
}

pub fn within(folder: &str, what: &str) -> HSTRING {
    HSTRING::from(route::long(&route::join(folder, what)))
}

/// Pasa por lo que hay en una carpeta, con sus nombres, hasta que se le diga que no. Dice si ha llegado al final.
pub fn each(
    what: &HSTRING,
    how: FINDEX_SEARCH_OPS,
    mut go: impl FnMut(&WIN32_FIND_DATAW, &[u16]) -> bool,
) -> Result<bool, Error> {
    struct Open(HANDLE);
    impl Drop for Open {
        fn drop(&mut self) {
            let _ = unsafe { FindClose(self.0) };
        }
    }
    let mut f = WIN32_FIND_DATAW::default();
    let to = (&raw mut f).cast();
    let all = match unsafe { FindFirstFileExW(what, FindExInfoBasic, to, how, None, FIND_FIRST_EX_LARGE_FETCH) } {
        Ok(h) => Open(h),
        // No hay nada. Si no estuviera la carpeta, diría que no encuentra el camino.
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(true),
        Err(e) => return Err(e),
    };
    loop {
        let long = f.cFileName.iter().position(|u| *u == 0).unwrap_or(f.cFileName.len());
        let name = &f.cFileName[..long];
        let is_own = name.iter().all(|u| *u == u16::from(b'.')) && long <= 2;
        if !is_own && !go(&f, name) {
            return Ok(false);
        }
        if let Err(e) = unsafe { FindNextFileW(all.0, &mut f) } {
            return if e.code() == ERROR_NO_MORE_FILES.to_hresult() { Ok(true) } else { Err(e) };
        }
    }
}

/// Por qué no se puede leer.
fn trouble(e: &Error, look: &Look) -> Trouble {
    let is = |all: &[WIN32_ERROR]| all.iter().any(|c| c.to_hresult() == e.code());
    let away = [
        ERROR_REM_NOT_LIST,
        ERROR_BAD_NETPATH,
        ERROR_NETWORK_BUSY,
        ERROR_DEV_NOT_EXIST,
        ERROR_UNEXP_NET_ERR,
        ERROR_NETNAME_DELETED,
        ERROR_SEM_TIMEOUT,
        ERROR_CONNECTION_UNAVAIL,
        ERROR_NO_NET_OR_BAD_PATH,
        ERROR_NO_NETWORK,
        ERROR_NETWORK_UNREACHABLE,
        ERROR_HOST_UNREACHABLE,
    ];
    if is(&away) {
        return Trouble::Away;
    }
    let bits = unsafe { GetFileAttributesW(&look.long) };
    if bits != INVALID_FILE_ATTRIBUTES && bits & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
        Trouble::File
    } else if is(&[ERROR_ACCESS_DENIED, ERROR_LOGON_FAILURE, ERROR_NETWORK_ACCESS_DENIED]) {
        Trouble::Denied
    } else if is(&[ERROR_PATH_NOT_FOUND, ERROR_INVALID_NAME, ERROR_BAD_PATHNAME, ERROR_INVALID_DRIVE])
        || is(&[ERROR_NOT_READY]) && !route::is_root(&look.path)
    {
        Trouble::Missing
    } else {
        Trouble::Other(e.message())
    }
}

/// Las carpetas de una que empiezan por algo, en su orden. Las escondidas no se dicen.
fn starting(folder: &str, start: &str) -> Vec<String> {
    if start.contains(route::is_sign) {
        return vec![];
    }
    let mut all = vec![];
    let _ = each(&within(folder, &format!("{start}*")), FindExSearchLimitToDirectories, |f, name| {
        let bits = f.dwFileAttributes;
        let is_folder = bits & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && bits & FILE_ATTRIBUTE_HIDDEN.0 == 0;
        // Windows encuentra también las que empiezan así en su nombre corto, el de ocho letras.
        if let Some(name) = String::from_utf16(name).ok().filter(|n| is_folder && route::begins(n, start)) {
            let mut key = vec![];
            names::key(&name, &mut key);
            all.push((key, route::join(folder, &name)));
        }
        all.len() < FOUND
    });
    all.sort();
    all.into_iter().map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Place, mark, without_backup};
    use std::ffi::OsString;
    use std::fs;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::process::Command;
    use tessera_app::win;
    use tessera_core::folder::{HIDDEN, Show, Wanted};
    use tessera_core::tab::Sought;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::FSCTL_LOCK_VOLUME;

    /// Cuentan lo que se tarda: de una en una.
    static ALONE: Mutex<()> = Mutex::new(());

    struct Eyes {
        reader: Reader,
        turn: u64,
    }

    impl Eyes {
        fn new() -> Self {
            Self { reader: Reader::new(), turn: 0 }
        }

        /// Pide una carpeta y espera a tenerla.
        fn look(&mut self, path: &str) -> Result<Contents, Trouble> {
            self.turn += 1;
            self.reader.look(self.turn, path, false, true);
            self.next(30_000).unwrap_or_else(|| panic!("no contesta: {path}"))
        }

        /// Lo siguiente que se cuente de ella, o nada en ese tiempo.
        fn next(&self, ms: u64) -> Option<Result<Contents, Trouble>> {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                let left = end - Instant::now();
                for n in self.reader.news(left.max(Duration::from_millis(1))) {
                    if let News::Read(turn, got) = n {
                        assert_eq!(turn, self.turn);
                        return Some(got);
                    }
                }
            }
            None
        }

        /// Espera a que se vea algo.
        fn until(&self, what: &str, good: impl Fn(&Listing) -> bool) -> Contents {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(5) {
                if let Some(Ok(c)) = self.next(5000)
                    && good(&c.list)
                {
                    println!("{what}: a los {:?}", start.elapsed());
                    return c;
                }
            }
            panic!("no se ha visto: {what}");
        }
    }

    fn names(l: &Listing) -> Vec<&str> {
        (0..l.len() as u32).map(|i| l.name(i)).collect()
    }

    #[test]
    fn lee_lo_que_hay() {
        let _alone = ALONE.lock();
        let p = Place::new("leer");
        p.folder("Carpeta 10");
        p.folder("Carpeta 9");
        p.file("b.txt", "hola");
        mark(&p.file("a.zzqq", ""), FILE_ATTRIBUTE_HIDDEN);
        // Los que Windows no sabe abrir por su nombre.
        for odd in ["punto.", "espacio "] {
            fs::write(format!(r"\\?\{}", p.at(odd)), "x").unwrap();
        }
        let broken = OsString::from_wide(&[0xD800, u16::from(b'x')]);
        fs::write(p.0.join(broken), "x").unwrap();
        fs::write(format!(r"\\?\{}", p.at("aux")), "x").unwrap();
        let mut eyes = Eyes::new();
        let c = eyes.look(&p.at("")).unwrap();
        let l = &c.list;
        println!("{:?}", names(l));
        assert_eq!(l.len(), 8);
        let of = |name: &str| *l.at(l.find(name).unwrap());
        assert!(l.is_folder(l.find("Carpeta 9").unwrap()) && !l.is_folder(l.find("b.txt").unwrap()));
        assert_eq!((of("b.txt").size, of("b.txt").odd), (4, false));
        assert_eq!((of("a.zzqq").bits & HIDDEN, of("a.zzqq").size), (HIDDEN, 0));
        for name in ["punto.", "espacio ", "\u{FFFD}x"] {
            assert!(of(name).odd, "{name:?}");
        }
        // Los Windows de antes se lo quedaban para sí; los de ahora, no.
        assert_eq!(of("aux").odd, fs::read(p.at("aux")).ok().as_deref() != Some(b"x"));
        // De ahora, contado como lo cuenta Windows: desde 1601 en trozos de cien nanosegundos.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert!((of("b.txt").changed / 10_000_000 - 11_644_473_600 - now).abs() < 60);
        assert!((of("b.txt").made / 10_000_000 - 11_644_473_600 - now).abs() < 60);
        // Por su nombre, como Windows.
        let at = |name| l.find(name).unwrap();
        assert!(at("Carpeta 9") < at("Carpeta 10") && at("a.zzqq") < at("b.txt"));
        assert!(!l.kind(at("a.zzqq")).known && l.kind(at("b.txt")).known);
        for odd in ["punto.", "espacio ", "aux"] {
            fs::remove_file(format!(r"\\?\{}", p.at(odd))).unwrap();
        }
        // Una vacía también está.
        assert_eq!(eyes.look(&p.at("Carpeta 9")).unwrap().list.len(), 0);
        // El camino, con los nombres que enseña Windows.
        let c = eyes.look(r"C:\Users\Public").unwrap();
        let docs = c.list.find("Documents").unwrap();
        assert_ne!(c.list.label(docs, Show { hidden: false, guarded: false, exts: true }), "Documents");
        assert_eq!(eyes.look(r"C:\Users\Public\Documents").unwrap().given.len(), 1);
    }

    #[test]
    fn cada_fallo_con_su_nombre() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("fallos"), Eyes::new());
        let file = p.file("f.txt", "x");
        let mut of = |path: &str| {
            let t = Instant::now();
            let e = eyes.look(path).err();
            println!("{path}: {e:?} en {:?}", t.elapsed());
            e.unwrap_or_else(|| panic!("se lee: {path}"))
        };
        assert_eq!(of(&p.at("no está")), Trouble::Missing);
        assert_eq!(of(&p.at(r"no\está")), Trouble::Missing);
        assert_eq!(of(&p.at("no|vale")), Trouble::Missing);
        assert_eq!(of(r"Q:\"), Trouble::Missing);
        assert_eq!(of(&file), Trouble::File);
        assert_eq!(of(&format!(r"{file}\dentro")), Trouble::Missing);
        // Una que no se deja mirar.
        without_backup();
        let (shut, who) = (p.folder("cerrada"), std::env::var("USERNAME").unwrap());
        let acl = |how: [&str; 2]| Command::new("icacls").arg(&shut).args(how).output().unwrap().status.success();
        assert!(acl(["/deny", &format!("{who}:(RD)")]));
        assert_eq!(of(&shut), Trouble::Denied);
        assert!(acl(["/remove:d", &who]));
        assert_eq!(of(r"\\no-existe-tessera\x"), Trouble::Away);
        assert!(matches!(of(r"\\localhost\no-existe-tessera"), Trouble::Other(why) if why.len() > 5));
    }

    #[test]
    fn cuenta_lo_que_cambia_y_una_sola_vez() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("cambios"), Eyes::new());
        p.folder("a");
        assert_eq!(eyes.look(&p.at("a")).unwrap().list.len(), 0);
        assert!(eyes.next(400).is_none());
        let file = p.file(r"a\uno.txt", "hola");
        eyes.until("crear", |l| l.find("uno.txt").is_some_and(|i| l.at(i).size == 4));
        assert!(eyes.next(700).is_none());
        // Escribir en él, esconderlo, cambiarle el nombre y borrarlo.
        fs::write(&file, "hola a todos").unwrap();
        eyes.until("escribir", |l| l.at(0).size == 12);
        mark(&file, FILE_ATTRIBUTE_HIDDEN);
        eyes.until("esconder", |l| l.is_hidden(0));
        fs::rename(&file, p.at(r"a\dos.txt")).unwrap();
        eyes.until("cambiar el nombre", |l| names(l) == ["dos.txt"]);
        fs::remove_file(p.at(r"a\dos.txt")).unwrap();
        eyes.until("borrar", |l| l.is_empty());
        // Muchos seguidos no son muchas lecturas.
        for i in 0..300 {
            p.file(&format!(r"a\{i}"), "");
        }
        let (start, mut reads) = (Instant::now(), 0);
        while let Some(got) = eyes.next(1000) {
            reads += 1;
            if got.unwrap().list.len() == 300 {
                break;
            }
        }
        println!("trescientos: {reads} lecturas en {:?}", start.elapsed());
        assert!((1..=4).contains(&reads), "{reads}");
        // Lo que no se ve no se cuenta.
        mark(&p.at(r"a\7"), FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
        assert!(eyes.next(800).is_none());
    }

    #[test]
    fn descansa_entre_lectura_y_lectura() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("descanso"), Eyes::new());
        p.folder("a");
        eyes.look(&p.at("a")).unwrap();
        let (start, mut n, mut seen, mut reads) = (Instant::now(), 0, 0, 0);
        while start.elapsed() < Duration::from_secs(3) {
            n += 1;
            p.file(&format!(r"a\{n}"), "");
            if let Some(got) = eyes.next(1) {
                (seen, reads) = (got.unwrap().list.len(), reads + 1);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("{n} archivos en 3 s: {reads} lecturas");
        assert!((5..=13).contains(&reads), "{reads}");
        // El último, si no se ha visto ya.
        if seen < n {
            eyes.until("el último", |l| l.len() == n);
        }
    }

    #[test]
    fn se_aparta_si_alguien_la_quiere() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("apartarse"), Eyes::new());
        p.folder(r"a\b");
        for i in 0..5000 {
            p.file(&format!(r"a\b\{i}"), "");
        }
        let (mut names, mut worst) = (["a", "a2"], Duration::ZERO);
        for i in 0..40 {
            // Mientras se está leyendo, y no solo mientras se vigila.
            eyes.turn += 1;
            eyes.reader.look(eyes.turn, &p.at(&format!(r"{}\b", names[0])), false, true);
            std::thread::sleep(Duration::from_micros(i * 400));
            let start = Instant::now();
            fs::rename(p.at(names[0]), p.at(names[1])).unwrap_or_else(|e| panic!("{i}: {e}"));
            worst = worst.max(start.elapsed());
            names.swap(0, 1);
        }
        println!("lo que más ha esperado: {worst:?}");
        assert!(worst < Duration::from_millis(500), "{worst:?}");
        // La que ya no está se dice.
        let path = p.at(&format!(r"{}\b", names[0]));
        assert_eq!(eyes.look(&path).unwrap().list.len(), 5000);
        fs::rename(p.at(names[0]), p.at(names[1])).unwrap();
        assert_eq!(eyes.next(3000).unwrap().err(), Some(Trouble::Missing));
    }

    #[test]
    fn lo_leido_antes_de_un_cambio_de_la_ventana_no_vale() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("propio"), Eyes::new());
        p.folder("a");
        p.folder("b");
        eyes.look(&p.at("a")).unwrap();
        for _ in 0..50 {
            // Aunque no haya cambiado nada se vuelve a contar, y una vez.
            eyes.reader.changed();
            assert_eq!(eyes.next(1000).unwrap().unwrap().list.len(), 0);
        }
        assert!(eyes.next(300).is_none());
        // Lo que había leído ya, y aún no se ha recogido.
        p.file(r"a\uno", "");
        std::thread::sleep(Duration::from_millis(600));
        fs::rename(p.at(r"a\uno"), p.at(r"a\dos")).unwrap();
        eyes.reader.changed();
        assert_eq!(names(&eyes.next(1000).unwrap().unwrap().list), ["dos"]);
        // Al pasar a otra carpeta, lo de la de antes tampoco.
        p.file(r"a\tres", "");
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(eyes.look(&p.at("b")).unwrap().list.len(), 0);
        p.file(r"a\cuatro", "");
        assert!(eyes.next(600).is_none());
    }

    #[test]
    fn al_irse_no_queda_nada_y_descansa_cuando_no_se_ve() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("irse"), Eyes::new());
        p.folder("a");
        p.folder("b");
        eyes.look(&p.at("a")).unwrap();
        let first = Arc::downgrade(&eyes.reader.now.as_ref().unwrap().1);
        eyes.look(&p.at("b")).unwrap();
        let second = Arc::downgrade(&eyes.reader.now.as_ref().unwrap().1);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!((first.strong_count(), second.strong_count()), (0, 2));
        // Con la ventana escondida no se entera de nada, y al volver sí.
        eyes.reader.rest();
        std::thread::sleep(Duration::from_millis(100));
        p.file(r"b\uno", "");
        assert!(eyes.next(600).is_none());
        eyes.reader.front();
        eyes.until("al volver", |l| l.len() == 1);
        // Volver sin que haya cambiado nada no cuenta nada, y se sigue enterando.
        eyes.reader.rest();
        eyes.reader.front();
        eyes.reader.front();
        assert!(eyes.next(500).is_none());
        p.file(r"b\dos", "");
        eyes.until("después", |l| l.len() == 2);
        // Aunque se vaya y se vuelva antes de haber empezado.
        eyes.turn += 1;
        eyes.reader.look(eyes.turn, &p.at("b"), false, true);
        eyes.reader.rest();
        eyes.reader.front();
        eyes.until("la misma", |l| l.len() == 2);
        std::thread::sleep(Duration::from_millis(300));
        p.file(r"b\tres", "");
        eyes.until("y otra vez", |l| l.len() == 3);
        let second = Arc::downgrade(&eyes.reader.now.as_ref().unwrap().1);
        eyes.reader.leave();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(second.strong_count(), 0);
    }

    /// Un disco de mentira, que se puede quitar como los de verdad.
    struct Disk<'a>(&'a Place);

    impl<'a> Disk<'a> {
        fn new(p: &'a Place) -> Self {
            let me = Self(p);
            me.run(
                "create vdisk file=\"{}\" maximum=64 type=expandable\nattach vdisk\ncreate partition primary\n\
                 format fs=ntfs quick label=Prueba\nassign letter=X\n",
            );
            let end = Instant::now() + Duration::from_secs(10);
            while fs::create_dir_all(r"X:\a").is_err() {
                assert!(Instant::now() < end, "no hay disco");
                std::thread::sleep(Duration::from_millis(100));
            }
            me
        }

        fn run(&self, what: &str) {
            let orders = self.0.file("ordenes.txt", what.replace("{}", &self.0.at("disco.vhdx")));
            let done = Command::new("diskpart").args(["/s", &orders]).output().unwrap();
            println!("{}", String::from_utf8_lossy(&done.stdout).lines().last().unwrap_or_default());
        }

        /// Lo que hace Windows antes de quitar uno: cerrarlo para él solo.
        fn lock(&self) -> bool {
            let disk = fs::OpenOptions::new().read(true).write(true).open(r"\\.\X:").unwrap();
            let disk = HANDLE(disk.as_raw_handle());
            unsafe { DeviceIoControl(disk, FSCTL_LOCK_VOLUME, None, 0, None, 0, None, None) }.is_ok()
        }
    }

    impl Drop for Disk<'_> {
        fn drop(&mut self) {
            self.run("select vdisk file=\"{}\"\ndetach vdisk\n");
        }
    }

    #[test]
    fn deja_quitar_un_disco() {
        let _alone = ALONE.lock();
        // Hacer uno de mentira es cosa de administradores.
        if !win::elevated() {
            return;
        }
        let (p, mut eyes) = (Place::new("disco"), Eyes::new());
        let name = |eyes: &Eyes| {
            eyes.reader.drives(true);
            let all = eyes.reader.news(Duration::from_secs(5));
            let drives = all.into_iter().find_map(|n| if let News::Drives(all) = n { Some(all) } else { None });
            let one = drives.expect("no han cambiado").into_iter().find(|d| d.path == r"X:\");
            one.map(|d| d.name)
        };
        let d = Disk::new(&p);
        assert_eq!(name(&eyes).as_deref(), Some("Prueba (X:)"));
        eyes.look(r"X:\a").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        // Windows lo intenta dos veces, y entre medias avisa.
        let start = Instant::now();
        assert!(d.lock() || d.lock());
        println!("se deja cerrar: {:?}", start.elapsed());
        // Al final no se quita: no se cuenta nada, y se sigue mirando.
        assert!(eyes.next(1800).is_none());
        fs::write(r"X:\a\uno", "").unwrap();
        eyes.until("después", |l| l.len() == 1);
        let start = Instant::now();
        drop(d);
        assert_eq!(eyes.next(10_000).unwrap().err(), Some(Trouble::Missing));
        println!("ya no está: {:?}", start.elapsed());
        assert_eq!(name(&eyes), None);
    }

    #[test]
    fn completa_lo_que_se_escribe() {
        let _alone = ALONE.lock();
        let (p, eyes) = (Place::new("completar"), Eyes::new());
        for name in ["Fotos 10", "fotos 9", "Facturas", "Otra carpeta larga"] {
            p.folder(name);
        }
        p.file("Fotos.txt", "");
        mark(&p.folder("Fotos escondidas"), FILE_ATTRIBUTE_HIDDEN);
        let ask = |start: &str| {
            eyes.reader.complete(7, &p.at(""), start);
            let end = Instant::now() + Duration::from_secs(3);
            while Instant::now() < end {
                for n in eyes.reader.news(Duration::from_millis(100)) {
                    if let News::Found(7, all) = n {
                        return all.iter().map(|path| route::name(path).to_string()).collect::<Vec<_>>();
                    }
                }
            }
            panic!("no contesta a {start:?}");
        };
        assert_eq!(ask("FOT"), ["fotos 9", "Fotos 10"]);
        assert_eq!(ask("f"), ["Facturas", "fotos 9", "Fotos 10"]);
        assert_eq!(ask("").len(), 4);
        // Ni por su nombre corto, ni con signos que valgan por otros.
        for start in ["OTRACA", "OTRA~1", "x", "*", "f*", "fotos?", "a|b"] {
            assert_eq!(ask(start), [] as [&str; 0], "{start}");
        }
        // Pedir muchas veces no deja muchas a medias.
        (0..200).for_each(|_| eyes.reader.complete(8, &p.at(""), "f"));
        eyes.reader.complete(9, &p.at(""), "fa");
        let (mut all, end) = (vec![], Instant::now() + Duration::from_secs(3));
        while all.last() != Some(&9) && Instant::now() < end {
            all.extend(eyes.reader.news(Duration::from_millis(100)).iter().filter_map(|n| match n {
                News::Found(turn, _) => Some(*turn),
                _ => None,
            }));
        }
        println!("{} contestadas", all.len());
        assert_eq!(all.last(), Some(&9));
    }

    #[test]
    fn busca_y_deja_lo_de_antes() {
        let (p, mut eyes) = (Place::new("buscar dos veces"), Eyes::new());
        p.file(r"a\uno.txt", "");
        p.file(r"a\dos.txt", "");
        let ask = |turn, text: &str| {
            let what = Sought { text: Wanted::new(text), hidden: false, guarded: false };
            Some(Search { turn, folder: p.at(""), what })
        };
        // Lo que se cuenta de una, hasta que acaba.
        let hears = |eyes: &Eyes, own: u64| {
            let end = Instant::now() + Duration::from_secs(10);
            let mut all = vec![];
            while Instant::now() < end {
                for n in eyes.reader.news(Duration::from_millis(100)) {
                    if let News::Deep(turn, got, stage) = n {
                        all.extend(names(&got).iter().map(|name| (turn, name.to_string())));
                        if turn == own && stage == Stage::Done {
                            return all;
                        }
                    }
                }
            }
            panic!("no acaba");
        };
        eyes.reader.search(ask(3, "uno"), true);
        assert_eq!(hears(&eyes, 3), [(3, r"a\uno.txt".to_string())]);
        // En una enorme, y a la vez en otra: de la primera ya no se cuenta nada.
        let windows = win::windows_dir().to_string_lossy().into_owned();
        let huge = |turn, text: &str| ask(turn, text).map(|s| Search { folder: windows.clone(), ..s });
        eyes.reader.search(huge(4, "a"), true);
        eyes.reader.search(ask(5, "dos"), true);
        assert_eq!(hears(&eyes, 5), [(5, r"a\dos.txt".to_string())]);
        assert!(eyes.reader.news(Duration::from_millis(500)).is_empty());
        // Y se deja del todo.
        eyes.reader.search(huge(6, "a"), true);
        eyes.reader.search(None, true);
        assert!(eyes.reader.news(Duration::from_millis(500)).is_empty());
        // Lo que haga la propia ventana en su carpeta no quita lo que se vaya encontrando.
        eyes.reader.search(ask(7, "uno"), true);
        eyes.reader.changed();
        assert_eq!(hears(&eyes, 7), [(7, r"a\uno.txt".to_string())]);
        // Al cerrar no se queda nadie buscando.
        eyes.reader.search(huge(8, "nada se llama así"), true);
        let shared = eyes.reader.shared.clone();
        assert!(Arc::strong_count(&shared) > 2);
        drop(eyes);
        let end = Instant::now() + Duration::from_secs(1);
        while Arc::strong_count(&shared) > 1 {
            assert!(Instant::now() < end, "sigue buscando");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn diez_mil_archivos() {
        let _alone = ALONE.lock();
        let (p, mut eyes) = (Place::new("muchos"), Eyes::new());
        for i in 0..10_000 {
            p.file(&format!("Foto {i} de las vacaciones.{}", ["jpg", "png", "txt", "zzqq"][i % 4]), "");
        }
        let mut all: Vec<Duration> = (0..7)
            .map(|_| {
                let start = Instant::now();
                assert_eq!(eyes.look(&p.at("")).unwrap().list.len(), 10_000);
                start.elapsed()
            })
            .collect();
        println!("diez mil: {all:?}");
        all.sort();
        assert!(all[3] < Duration::from_millis(150), "{all:?}");
        let start = Instant::now();
        let n = eyes.look(r"C:\Windows\System32").unwrap().list.len();
        println!("System32, {n}: {:?}", start.elapsed());
    }
}
