//! Lee los procesos en un hilo aparte, una vez por segundo y solo mientras se ven.

use crate::performance::{Meters, Moment};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tessera_app::frame::Waker;
use tessera_app::surface::Pixels;
use tessera_app::win::{self, hwnd, wide};
use tessera_app::{icons, recovery};
use tessera_core::tasks::{Id, Named, Process, Reading, Win};
use windows::Wdk::System::SystemInformation::*;
use windows::Win32::Foundation::*;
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
    Meters,
}

pub struct Snapshot {
    pub reading: Reading,
    pub wins: Vec<Win>,
    pub names: HashMap<Id, Named>,
}

pub enum News {
    Processes(Snapshot),
    Meters(Moment),
}

#[derive(Default)]
struct Order {
    what: What,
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
/// Entre las dos primeras lecturas: la primera cifra de procesador sale enseguida.
const FIRST: Duration = Duration::from_millis(250);

impl Reader {
    pub fn new(wake: Waker, window: isize) -> Reader {
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        std::thread::Builder::new()
            .name("lector".into())
            .stack_size(512 * 1024)
            .spawn(move || read_for(&own, wake, window))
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

fn read_for(s: &Shared, wake: Waker, window: isize) {
    let (mut due, mut before) = (Instant::now(), What::Nothing);
    let mut names = Names::default();
    let mut meters = None;
    let mut checked = false;
    let mut quick = false;
    loop {
        let (what, wanted, side) = {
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
                (What::Nothing, std::mem::take(&mut o.wanted), o.side)
            } else {
                o.now = false;
                (o.what, vec![], 0)
            }
        };
        if !wanted.is_empty() {
            let made = wanted.into_iter().filter_map(|p| icons::of_file(&p, side).map(|i| (p, i)));
            let made: Vec<_> = made.collect();
            if !made.is_empty() {
                lock(&s.pictures).extend(made);
                wake.wake();
            }
            continue;
        }
        if what != before {
            before = what;
            quick = true;
            meters = None;
        }
        due = Instant::now() + if std::mem::take(&mut quick) { FIRST } else { EVERY };
        if resting(window) {
            continue;
        }
        let news = match what {
            What::Processes => read(&mut names, window, &mut checked).map(News::Processes),
            _ => Ok(News::Meters(meters.get_or_insert_with(Meters::new).read(&mut names))),
        };
        *lock(&s.news) = Some(news);
        wake.wake();
    }
}

/// Windows no avisa cuando algo deja de tapar la ventana, así que se mira cada segundo.
fn resting(window: isize) -> bool {
    let front = unsafe { GetForegroundWindow() };
    let own = hwnd(window);
    win::is_cloaked(own) || (win::is_fullscreen(front) && win::monitor_of(front) == win::monitor_of(own))
}

fn read(names: &mut Names, window: isize, checked: &mut bool) -> Result<Snapshot, String> {
    let reading = read_once()?;
    if !*checked {
        check(&reading)?;
        *checked = true;
    }
    let found = reading.all.iter().map(|p| (p.id, names.of(p))).collect();
    names.keep(&reading);
    Ok(Snapshot { wins: windows(window), names: found, reading })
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
        return Ok(Reading { at_ms, all: parse(&buf, (need as usize).min(buf.len() * 8)) });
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
        });
        if r.next == 0 {
            break;
        }
        at += r.next as usize;
    }
    out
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

/// Cómo se llama cada programa. Se pregunta una vez por proceso y otra por archivo.
#[derive(Default)]
pub struct Names {
    known: HashMap<Id, Named>,
    files: HashMap<String, String>,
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
        let path = unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|h| {
                let path = path_of(h);
                let _ = CloseHandle(h);
                path
            })
        };
        // Los del sistema dan nombres que no son de un archivo.
        let path = path.filter(|p| p.contains('\\')).unwrap_or_default();
        let plain = |f: &str| f.strip_suffix(".exe").unwrap_or(f).to_string();
        if path.is_empty() {
            return Named { name: plain(file), path };
        }
        let name = self
            .files
            .entry(path.clone())
            .or_insert_with(|| description(&path).unwrap_or_else(|| plain(path.rsplit('\\').next().unwrap_or(file))));
        Named { name: name.clone(), path }
    }

    fn keep(&mut self, r: &Reading) {
        if self.known.len() > r.all.len() + 200 {
            let alive: std::collections::HashSet<Id> = r.all.iter().map(|p| p.id).collect();
            self.known.retain(|id, _| alive.contains(id));
        }
    }
}

/// La descripción que lleva dentro un ejecutable.
fn description(path: &str) -> Option<String> {
    let file = wide(path);
    let file = PCWSTR(file.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut data = vec![0u64; (size as usize).div_ceil(8)];
        GetFileVersionInfoW(file, None, size, data.as_mut_ptr() as _).ok()?;
        let ask = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            let what = wide(what);
            let ok = VerQueryValueW(data.as_ptr() as _, PCWSTR(what.as_ptr()), &mut at, &mut len);
            (ok.as_bool() && !at.is_null() && len > 0).then_some((at, len as usize))
        };
        let (at, len) = ask(r"\VarFileInfo\Translation")?;
        if len < 4 {
            return None;
        }
        let [language, page] = std::ptr::read_unaligned(at as *const [u16; 2]);
        let (at, len) = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
        let units = std::slice::from_raw_parts(at as *const u16, len);
        let text = String::from_utf16_lossy(units.split(|c| *c == 0).next()?);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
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
