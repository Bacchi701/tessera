//! Lee los procesos y los servicios en un hilo aparte, una vez por segundo y solo mientras se
//! ven.

use crate::more::Extras;
use crate::owners::Owners;
use crate::performance::{Meters, Moment};
use crate::services::Manager;
use crate::sessions;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tessera_app::frame::Waker;
use tessera_app::index::{Index, Pictures};
use tessera_app::programs::{description, plain};
use tessera_app::surface::Pixels;
use tessera_app::win::{self, hwnd, wide};
use tessera_app::{icons, log, paths, programs, recovery};
use tessera_core::columns::Columns;
use tessera_core::cpu::{Past, SETTLES_MS};
use tessera_core::labels::{Labels, Stamp};
use tessera_core::services::Service;
use tessera_core::tasks::{Id, Load, More, Named, Owner, Process, Reading, Session, Win, loads};
use tessera_core::usage::dos_path;
use windows::Wdk::System::SystemInformation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsHungAppWindow};
use windows::core::{PCWSTR, PWSTR};

/// Lo que se está viendo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum What {
    #[default]
    Nothing,
    Processes,
    Users,
    Details,
    Services,
    Meters,
}

pub struct Snapshot {
    pub reading: Arc<Reading>,
    pub loads: Arc<HashMap<Id, Load>>,
    pub wins: Vec<Win>,
    pub names: HashMap<Id, Named>,
    /// Lo de las columnas que se ven.
    pub more: More,
    /// Solo para Detalles.
    pub owners: Option<HashMap<Id, Owner>>,
    /// Solo para Usuarios.
    pub sessions: Option<Vec<Session>>,
}

pub enum News {
    Processes(Box<Snapshot>),
    Meters(Moment),
    /// Solo cuando cambia alguno.
    Services(Vec<Service>),
}

#[derive(Default)]
struct Order {
    what: What,
    /// Las que se ven en Procesos y en Usuarios.
    columns: Columns,
    now: bool,
    quit: bool,
    /// Programas cuyos iconos hacen falta, y de qué lado.
    wanted: Vec<String>,
    side: u32,
}

#[derive(Default)]
struct Shared {
    order: Mutex<Order>,
    bell: Condvar,
    news: Mutex<Option<Result<News, String>>>,
    pictures: Mutex<Vec<(String, Pixels)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Reader(Arc<Shared>);

const EVERY: Duration = Duration::from_secs(1);
/// Lo que se espera cuando no hay con qué comparar: la primera cifra, cuanto antes.
const FIRST: Duration = Duration::from_millis(500);
/// Lo que se lee mientras se abre el programa no vale para comparar: contaría lo que cuesta abrirlo.
const OPENS: Duration = Duration::from_millis(SETTLES_MS);
/// De hace cuánto puede ser lo que se compara con lo de ahora: entre dos lecturas seguidas casi todo es azar, y
/// tras un rato sin leer lo de antes no dice nada.
pub const NEAR: std::ops::RangeInclusive<u64> = 400..=5000;
/// Que alguien abra o cierre su sesión no pasa cada segundo.
const SESSIONS: Duration = Duration::from_secs(5);
/// Donde se recuerdan los nombres de los programas, y lo que se espera para volver a guardar los nuevos.
const LABELS: &str = "nombres.json";
const SAVES: Duration = Duration::from_secs(60);

impl Reader {
    pub fn new(wake: Waker, window: isize, cores: u32, columns: Columns) -> Reader {
        let order = Mutex::new(Order { columns, ..Order::default() });
        let shared = Arc::new(Shared { order, ..Shared::default() });
        let own = shared.clone();
        std::thread::Builder::new()
            .name("lector".into())
            .stack_size(512 * 1024)
            .spawn(move || read_for(&own, wake, window, cores))
            .expect("no se pudo crear el hilo de lectura");
        Reader(shared)
    }

    fn tell(&self, f: impl FnOnce(&mut Order)) {
        f(&mut lock(&self.0.order));
        self.0.bell.notify_one();
    }

    /// Qué leer a partir de ahora. Con nada, el hilo duerme sin reloj.
    pub fn watch(&self, what: What) {
        self.tell(|o| (o.what, o.now) = (what, true));
    }

    /// Las columnas que se ven a partir de ahora: solo se lee lo que llevan.
    pub fn show(&self, columns: Columns) {
        self.tell(|o| (o.columns, o.now) = (columns, true));
    }

    /// Una lectura fuera de turno.
    pub fn now(&self) {
        self.tell(|o| o.now = true);
    }

    pub fn wanted(&self, paths: Vec<String>, side: u32) {
        self.tell(|o| {
            o.wanted.extend(paths);
            o.side = side;
        });
    }

    pub fn take(&self) -> Option<Result<News, String>> {
        lock(&self.0.news).take()
    }

    pub fn pictures(&self) -> Vec<(String, Pixels)> {
        std::mem::take(&mut lock(&self.0.pictures))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.tell(|o| o.quit = true);
    }
}

fn read_for(s: &Shared, wake: Waker, window: isize, cores: u32) {
    let began = Instant::now();
    let (mut due, mut before) = (began, What::Nothing);
    let (mut names, mut owners) = (Names::default(), Owners::default());
    // Lo que solo hace falta en una página se suelta al salir de ella.
    let (mut meters, mut services, mut asked) = (None, None, None);
    let (mut own, mut extras) = (Columns::default(), Extras::default());
    // Los procesos como estaban las últimas veces, y lo que gastaban.
    let mut past = Past::new(SETTLES_MS, NEAR);
    let mut spent = Arc::new(HashMap::new());
    let mut checked = false;
    loop {
        let (what, columns, now, wanted, side) = {
            let mut o = lock(&s.order);
            loop {
                if o.quit {
                    return;
                }
                if !o.wanted.is_empty() {
                    break;
                }
                let left = due.saturating_duration_since(Instant::now());
                if o.what == What::Nothing {
                    o = s.bell.wait(o).unwrap_or_else(|e| e.into_inner());
                } else if o.now || left.is_zero() {
                    break;
                } else {
                    o = s.bell.wait_timeout(o, left).unwrap_or_else(|e| e.into_inner()).0;
                }
            }
            if !o.wanted.is_empty() {
                (What::Nothing, Columns::default(), false, std::mem::take(&mut o.wanted), o.side)
            } else {
                (o.what, o.columns.clone(), std::mem::take(&mut o.now), vec![], 0)
            }
        };
        if !wanted.is_empty() {
            let mut index = None;
            let made = wanted.into_iter().filter_map(|p| picture(&p, side, &mut index).map(|i| (p, i)));
            let made: Vec<_> = made.collect();
            if !made.is_empty() {
                lock(&s.pictures).extend(made);
                wake.wake();
            }
            continue;
        }
        if what != before {
            before = what;
            (meters, services, asked) = (None, None, None);
        }
        // Para las demás páginas no hay que leer nada más.
        let columns = if matches!(what, What::Processes | What::Users) { columns } else { Columns::default() };
        if columns != own {
            // Lo de una recién puesta no se puede comparar con lo de antes, que no lo llevaba.
            past = Past::new(SETTLES_MS, NEAR);
            if columns.is_usual() {
                extras = Extras::default();
            }
            own = columns;
        }
        let start = Instant::now();
        due = start + EVERY;
        if resting(window) {
            continue;
        }
        let at = (start - began).as_millis() as u64;
        let soon = if start < began + OPENS { began + OPENS } else { start + FIRST };
        let mut unknown = HashSet::new();
        let news = match what {
            What::Meters => {
                let is_new = meters.is_none();
                let (meters, past) = meters.get_or_insert_with(|| (Meters::new(), Past::new(SETTLES_MS, NEAR)));
                let moment = meters.read(&mut names, past.base(at).is_some());
                past.note(at, ());
                if !moment.is_ready {
                    due = soon;
                    if !is_new {
                        continue;
                    }
                }
                Ok(News::Meters(moment))
            }
            What::Services => match read_services(&mut services) {
                Some(news) => news.map(News::Services),
                None => continue,
            },
            _ => match read_checked(&mut checked) {
                Ok(mut reading) => {
                    let base = past.base(at).map(|r: &Arc<Reading>| &**r);
                    let is_ready = base.is_some();
                    let more = extras.read(&own, &mut reading, base, at);
                    let reading = Arc::new(reading);
                    spent = Arc::new(loads(base, &spent, &reading, cores));
                    past.note(at, reading.clone());
                    if !is_ready {
                        due = soon;
                        // La lista ya está puesta: esta solo es para comparar con la siguiente.
                        if !now {
                            continue;
                        }
                    }
                    let found: HashMap<Id, Named> = reading.all.iter().map(|p| (p.id, names.of(p))).collect();
                    names.keep(&reading);
                    unknown = extras.unknown(&own, &found);
                    let ask = what == What::Users && asked.is_none_or(|t: Instant| t.elapsed() >= SESSIONS);
                    if ask {
                        asked = Some(start);
                    }
                    Ok(News::Processes(Box::new(Snapshot {
                        loads: spent.clone(),
                        wins: windows(window),
                        owners: (what == What::Details).then(|| owners.of(&reading, &found)),
                        sessions: ask.then(sessions::all),
                        names: found,
                        more,
                        reading,
                    })))
                }
                Err(e) => Err(e),
            },
        };
        *lock(&s.news) = Some(news);
        wake.wake();
        names.save();
        // Se verán en la siguiente.
        extras.find_makers(unknown);
    }
}

/// Los servicios, si no son como la última vez.
fn read_services(open: &mut Option<(Manager, Vec<Service>)>) -> Option<Result<Vec<Service>, String>> {
    let (manager, last) = match open {
        Some(o) => o,
        None => match Manager::open() {
            Ok(m) => open.insert((m, vec![])),
            Err(e) => return Some(Err(e)),
        },
    };
    match manager.all() {
        Ok(all) if all == *last => None,
        Ok(all) => {
            last.clone_from(&all);
            Some(Ok(all))
        }
        Err(e) => Some(Err(e)),
    }
}

/// El icono de un programa, por su ruta o por cómo está en la lista de instalados.
fn picture(path: &str, side: u32, index: &mut Option<Option<(Index, Pictures)>>) -> Option<Pixels> {
    let Some(id) = path.strip_prefix(programs::LISTED) else { return icons::of_file(path, side) };
    let load = || {
        let index = Index::load()?;
        let pictures = index.pictures()?;
        Some((index, pictures))
    };
    let (index, pictures) = index.get_or_insert_with(load).as_mut()?;
    pictures.get(index.by_id(id)?)
}

/// Windows no avisa cuando algo deja de tapar la ventana, así que se mira cada segundo.
fn resting(window: isize) -> bool {
    let front = unsafe { GetForegroundWindow() };
    let own = hwnd(window);
    win::is_cloaked(own) || (win::is_fullscreen(front) && win::monitor_of(front) == win::monitor_of(own))
}

fn read_checked(checked: &mut bool) -> Result<Reading, String> {
    let reading = read_once()?;
    if !*checked {
        check(&reading)?;
        *checked = true;
    }
    Ok(reading)
}

fn windows(own: isize) -> Vec<Win> {
    let hidden = recovery::hidden_on_disk();
    let all = win::top_level().into_iter();
    all.filter(|h| win::id(*h) == own || win::in_taskbar(*h, hidden.contains(&win::id(*h))))
        .map(|h| Win {
            id: win::id(h),
            // `app_pid` calla con el Explorador.
            pid: win::app_pid(h).unwrap_or_else(|| win::pid(h)),
            title: win::title(h),
            hung: unsafe { IsHungAppWindow(h) }.as_bool(),
        })
        .collect()
}

/// Cada proceso tal como lo escribe Windows. Microsoft solo documenta una parte.
#[repr(C)]
#[derive(Clone, Copy)]
struct Raw {
    next: u32,
    threads: u32,
    private: i64,
    faults: u32,
    most_threads: u32,
    cycles: u64,
    born: i64,
    user: i64,
    kernel: i64,
    name_len: u16,
    name_max: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
    parent: usize,
    handles: u32,
    session: u32,
    key: usize,
    memory: [usize; 12],
    operations: [i64; 3],
    read: i64,
    written: i64,
    other: i64,
}

/// Detrás de cada proceso van sus hilos.
const THREADS: usize = size_of::<Raw>();
const THREAD: usize = 80;
const _: () = assert!(THREADS == 256);

pub fn read_once() -> Result<Reading, String> {
    read_with(512 * 1024)
}

fn read_with(size: usize) -> Result<Reading, String> {
    let mut size = size;
    // Entre preguntar cuánto ocupa y pedirlo pueden nacer más.
    for _ in 0..10 {
        let mut buf = vec![0u64; size.div_ceil(8)];
        let room = (buf.len() * 8) as u32;
        let mut need = 0u32;
        let to = buf.as_mut_ptr() as *mut c_void;
        let r = unsafe { NtQuerySystemInformation(SystemProcessInformation, to, room, &mut need) };
        if r == STATUS_INFO_LENGTH_MISMATCH {
            size = size.max(need as usize) + 64 * 1024;
            continue;
        }
        if r.is_err() {
            return Err(format!("Windows no da la lista de procesos ({:#x})", r.0));
        }
        let at_ms = unsafe { GetTickCount64() };
        return Ok(Reading { at_ms, all: parse(&buf, (need as usize).min(buf.len() * 8)), net: None });
    }
    Err("la lista de procesos no deja de crecer".into())
}

fn parse(buf: &[u64], len: usize) -> Vec<Process> {
    let start = buf.as_ptr() as usize;
    let mut out = Vec::with_capacity(512);
    let mut at = 0usize;
    while at + size_of::<Raw>() <= len {
        // SAFETY: cabe entero en el búfer, y todos sus campos valen con cualquier contenido.
        let r = unsafe { std::ptr::read_unaligned((start + at) as *const Raw) };
        let (from, bytes) = (r.name as usize, r.name_len as usize);
        let inside = from >= start && from + bytes <= start + len && from.is_multiple_of(2);
        let file = if inside && bytes > 0 {
            // SAFETY: el nombre está dentro del mismo búfer y alineado.
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(r.name, bytes / 2) })
        } else {
            "System Idle Process".into()
        };
        let n = |v: i64| v.max(0) as u64;
        out.push(Process {
            id: Id { pid: r.pid as u32, born: n(r.born) },
            parent: r.parent as u32,
            file,
            cpu: n(r.user) + n(r.kernel),
            memory: n(r.private),
            io: n(r.read) + n(r.written),
            net: None,
            session: r.session,
            asleep: is_asleep(buf, at + THREADS, len, r.threads as usize),
        });
        if r.next == 0 {
            break;
        }
        at += r.next as usize;
    }
    out
}

/// Windows ha parado todos sus hilos, como hace con las aplicaciones de la Tienda que no se ven.
fn is_asleep(buf: &[u64], from: usize, len: usize, threads: usize) -> bool {
    /// Espera, y lo que espera es que alguien lo reanude.
    const STOPPED: [Option<u32>; 2] = [Some(5); 2];
    let number = |at: usize| buf.get(at / 8).map(|v| (v >> (8 * (at % 8))) as u32);
    let stopped = |i: usize| [68, 72].map(|n| number(from + i * THREAD + n)) == STOPPED;
    threads > 0 && from + threads * THREAD <= len && (0..threads).all(stopped)
}

/// El formato no está garantizado: lo que dice de este proceso tiene que coincidir con lo
/// que contestan las funciones documentadas.
fn check(r: &Reading) -> Result<(), String> {
    let me = r.all.iter().find(|p| p.id.pid == std::process::id());
    let near = |a: u64, b: u64| a > b / 3 && a / 3 < b;
    let ok = me.is_some_and(|p| {
        Some(p.id.born) == born(unsafe { GetCurrentProcess() }) && private_set().is_none_or(|m| near(p.memory, m))
    });
    if ok { Ok(()) } else { Err("esta edición de Windows cuenta los procesos de otra forma".into()) }
}

/// Cuándo nació un proceso.
pub fn born(p: HANDLE) -> Option<u64> {
    let (mut born, mut a, mut b, mut c) = Default::default();
    unsafe { GetProcessTimes(p, &mut born, &mut a, &mut b, &mut c) }.ok()?;
    Some((born.dwHighDateTime as u64) << 32 | born.dwLowDateTime as u64)
}

fn private_set() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::*;
    let mut m =
        PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    let to = &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), to, m.cb) }.ok()?;
    Some(m.PrivateWorkingSetSize as u64)
}

/// La ruta completa de un proceso abierto.
pub fn path_of(p: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// La de cualquiera sin tener que abrirlo. Windows la dice, pero con la unidad como la llama por dentro.
fn path_from_outside(pid: u32) -> Option<String> {
    /// `SystemProcessIdInformation`.
    const PATH: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
    #[repr(C)]
    struct Ask {
        pid: usize,
        len: u16,
        max: u16,
        text: *mut u16,
    }
    let mut buf = [0u16; 1024];
    let mut ask = Ask { pid: pid as usize, len: 0, max: size_of_val(&buf) as u16, text: buf.as_mut_ptr() };
    let mut need = 0;
    let to = (&raw mut ask).cast();
    unsafe { NtQuerySystemInformation(PATH, to, size_of::<Ask>() as u32, &mut need) }.is_ok().then_some(())?;
    Some(String::from_utf16_lossy(&buf[..(ask.len as usize / 2).min(buf.len())]))
}

/// Las unidades: cómo las llama Windows por dentro, y su letra.
pub fn drives() -> Vec<(String, String)> {
    let all = unsafe { GetLogicalDrives() };
    let drive = |i: u8| {
        let letter = format!("{}:", (b'A' + i) as char);
        let (name, mut inside) = (wide(&letter), [0u16; 512]);
        let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut inside)) } as usize;
        let inside = String::from_utf16_lossy(inside[..n.min(inside.len())].split(|c| *c == 0).next()?);
        (!inside.is_empty()).then_some((inside, letter))
    };
    (0..26).filter(|i| all & (1 << i) != 0).filter_map(drive).collect()
}

/// Lo que mide un archivo y cuándo se escribió, sin abrirlo.
fn stamp(path: &str) -> Option<Stamp> {
    let (name, mut d) = (wide(path), WIN32_FILE_ATTRIBUTE_DATA::default());
    unsafe { GetFileAttributesExW(PCWSTR(name.as_ptr()), GetFileExInfoStandard, (&raw mut d).cast()) }.ok()?;
    let both = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    let written = d.ftLastWriteTime;
    Some((both(d.nFileSizeHigh, d.nFileSizeLow), both(written.dwHighDateTime, written.dwLowDateTime)))
}

/// Cómo se llama cada programa. Se pregunta una vez por proceso y otra por archivo.
#[derive(Default)]
pub struct Names {
    known: HashMap<Id, Named>,
    files: HashMap<String, String>,
    drives: Option<Vec<(String, String)>>,
    /// Los que se saben de otras veces.
    labels: Option<Labels>,
    saved: Option<Instant>,
}

impl Names {
    pub fn of(&mut self, p: &Process) -> Named {
        if let Some(n) = self.known.get(&p.id) {
            return n.clone();
        }
        let n = self.look(p.id.pid, &p.file);
        self.known.insert(p.id, n.clone());
        n
    }

    /// El de un número de proceso, si aún existe.
    pub fn of_pid(&mut self, pid: u32) -> Option<Named> {
        let n = self.look(pid, "");
        (!n.name.is_empty()).then_some(n)
    }

    fn look(&mut self, pid: u32, file: &str) -> Named {
        // Los del sistema dan nombres que no son de un archivo.
        let is_file = |p: &String| p.contains('\\');
        // Preguntar la ruta desde fuera cuesta la quinta parte: Windows no busca cada vez la letra de la unidad.
        let inside = path_from_outside(pid).filter(|_| pid != 0);
        let mut path = inside.and_then(|p| dos_path(&p, self.drives.get_or_insert_with(drives)));
        let mut name = path.as_ref().and_then(|p| self.name(p));
        if name.is_none() {
            // Lo han movido mientras estaba en marcha, o su unidad no tiene letra.
            let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) };
            let now = open.ok().and_then(|h| {
                let path = path_of(h);
                let _ = unsafe { CloseHandle(h) };
                path.filter(is_file)
            });
            path = now.or(path);
            name = path.as_ref().and_then(|p| self.name(p));
        }
        let path = path.unwrap_or_default();
        Named { name: name.unwrap_or_else(|| plain(if path.is_empty() { file } else { &path })), path }
    }

    /// El del programa de un archivo, si está ahí.
    fn name(&mut self, path: &str) -> Option<String> {
        if let Some(name) = self.files.get(path) {
            return Some(name.clone());
        }
        let stamp = stamp(path)?;
        let language = || unsafe { GetUserDefaultUILanguage() }.into();
        let labels = self.labels.get_or_insert_with(|| Labels::new(paths::load(LABELS), language()));
        let name = labels.of(path, stamp, || description(path)).unwrap_or_else(|| plain(path));
        self.files.insert(path.into(), name.clone());
        Some(name)
    }

    /// Guarda los que se han averiguado, si hay alguno.
    fn save(&mut self) {
        if self.saved.is_some_and(|t| t.elapsed() < SAVES) {
            return;
        }
        if let Some(l) = self.labels.as_mut().and_then(Labels::unsaved) {
            paths::save(LABELS, l).unwrap_or_else(|e| log::line(&e));
            self.saved = Some(Instant::now());
        }
    }

    fn keep(&mut self, r: &Reading) {
        if self.known.len() > r.all.len() + 200 {
            let alive: HashSet<Id> = r.all.iter().map(|p| p.id).collect();
            self.known.retain(|id, _| alive.contains(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_y_el_propio_proceso_dicen_lo_mismo() {
        let r = read_once().unwrap();
        check(&r).unwrap();
        let me = r.all.iter().find(|p| p.id.pid == std::process::id()).unwrap();
        assert!(me.file.ends_with(".exe"), "{me:?}");
        // El tiempo de procesador también, con lo que se gaste entre las dos preguntas.
        let (mut a, mut b, mut kernel, mut user) = Default::default();
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) }.unwrap();
        let ticks = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        assert!((ticks(kernel) + ticks(user)).abs_diff(me.cpu) < 5_000_000);
    }

    #[test]
    fn se_sabe_la_ruta_del_que_no_se_deja_abrir() {
        let inside = path_from_outside(std::process::id()).unwrap();
        let path = dos_path(&inside, &drives()).unwrap_or_else(|| panic!("{inside} con {:?}", drives()));
        assert!(path.eq_ignore_ascii_case(&std::env::current_exe().unwrap().display().to_string()), "{path}");
        assert_eq!(path_from_outside(3), None);
        // Uno que ni un administrador puede abrir del todo, y uno que no tiene archivo.
        let r = read_once().unwrap();
        let mut names = Names::default();
        let mut of = |file: &str| names.of(r.all.iter().find(|p| p.file.eq_ignore_ascii_case(file)).unwrap());
        assert!(of("csrss.exe").path.to_lowercase().ends_with(r"\system32\csrss.exe"));
        assert_eq!(of("System"), Named { name: "System".into(), path: String::new() });
    }

    /// Es lo que más gastaba al abrirse: la segunda vez no se abre el archivo de ningún programa.
    #[test]
    fn el_nombre_de_un_programa_se_recuerda() {
        let me = std::env::current_exe().unwrap().display().to_string();
        let now = stamp(&me).unwrap();
        let name = |stamp: Stamp| {
            let mut labels = Labels::new(None, 0);
            labels.of(&me, stamp, || Some("El de la otra vez".into()));
            let mut names = Names { labels: Some(labels), ..Default::default() };
            names.of_pid(std::process::id()).unwrap()
        };
        assert_eq!(name(now), Named { name: "El de la otra vez".into(), path: me.clone() });
        // Con el archivo cambiado, se vuelve a mirar.
        assert_eq!(name((now.0, now.1 - 1)).name, description(&me).unwrap_or_else(|| plain(&me)));
    }

    #[test]
    fn la_ruta_es_la_misma_sin_abrir_el_proceso() {
        let (mut names, mut seen) = (Names::default(), 0);
        for p in read_once().unwrap().all {
            let found = names.look(p.id.pid, "");
            assert!(found.path.is_empty() || found.path.contains('\\'), "no es de un archivo: {p:?} {found:?}");
            let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.id.pid) };
            let Ok(h) = open else { continue };
            let path = path_of(h).filter(|p| p.contains('\\'));
            let _ = unsafe { CloseHandle(h) };
            if let Some(path) = path {
                assert!(found.path.eq_ignore_ascii_case(&path), "{path} y {found:?}");
                seen += 1;
            }
        }
        assert!(seen > 20, "{seen}");
    }

    /// Como hacen los que se ponen al día solos: el de antes queda en marcha con otro nombre.
    #[test]
    fn se_sigue_al_archivo_que_cambia_de_nombre() {
        let dir = std::env::temp_dir().join(format!("tessera-nombres-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (one, two) = (dir.join("uno.exe"), dir.join("dos.exe"));
        std::fs::copy(win::windows_dir().join(r"System32\PING.EXE"), &one).unwrap();
        let mut run = std::process::Command::new(&one);
        let mut ping = run.args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::fs::rename(&one, &two).unwrap();
        let found = Names::default().of_pid(ping.id());
        ping.kill().unwrap();
        let _ = ping.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found.as_ref().is_some_and(|n| n.path.to_lowercase().ends_with(r"\dos.exe")), "{found:?}");
    }

    #[test]
    fn se_nota_el_que_esta_parado() {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("ping.exe");
        let quiet = c.args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(0x0800_0000);
        let mut ping = quiet.spawn().unwrap();
        let find = || read_once().unwrap().all.into_iter().find(|p| p.id.pid == ping.id()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let before = find();
        let threads = crate::processes::tests::threads_of(ping.id());
        let each = |f: unsafe fn(HANDLE) -> u32| {
            for t in &threads {
                let h = unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, *t) }.unwrap();
                unsafe { f(h) };
                let _ = unsafe { CloseHandle(h) };
            }
        };
        each(SuspendThread);
        std::thread::sleep(Duration::from_millis(100));
        let stopped = find();
        each(ResumeThread);
        std::thread::sleep(Duration::from_millis(100));
        let after = find();
        ping.kill().unwrap();
        let _ = ping.wait();
        assert_eq!([before.asleep, stopped.asleep, after.asleep], [false, true, false]);
        assert_eq!(before.session, sessions::own());
    }

    fn threads_of(pid: u32) -> Vec<u32> {
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        let mut out = vec![];
        unsafe {
            let all = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap();
            let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
            let mut more = Thread32First(all, &mut t).is_ok();
            while more {
                if t.th32OwnerProcessID == pid {
                    out.push(t.th32ThreadID);
                }
                more = Thread32Next(all, &mut t).is_ok();
            }
            let _ = CloseHandle(all);
        }
        out
    }

    #[test]
    fn aguanta_un_hueco_pequeno() {
        assert!(read_with(1024).unwrap().all.len() > 20);
    }

    #[test]
    fn cada_programa_tiene_su_nombre() {
        let explorer = win::windows_dir().join("explorer.exe").display().to_string();
        assert!(description(&explorer).is_some_and(|d| d.len() > 3));
        assert_eq!(description(r"C:\no\existe.exe"), None);
    }
}
