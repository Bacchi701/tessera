//! Iconos de notificación de los demás programas.
//!
//! Los programas buscan la ventana `Shell_TrayWnd` y le mandan ahí sus iconos.
//! Tessera pone delante de la del Explorador una suya, oculta y con el mismo
//! nombre: apunta cada icono y pasa el mensaje al Explorador tal cual. Los dos
//! tienen siempre los mismos, así que no falta ninguno si Tessera termina, del
//! modo que sea, o si se vuelve a la barra de Windows. No se toca ningún otro
//! proceso.

use crate::surface::Pixels;
use crate::{icons, log, win};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tessera_core::geom::Rect;
use tessera_core::notify::{self, Action, Gesture, Icons, Key, Question, Request};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

const CLASS: PCWSTR = w!("Shell_TrayWnd");
const INNER: PCWSTR = w!("TrayNotifyWnd");
/// Con esta propiedad encuentran los programas la lista de botones de la barra,
/// donde piden su progreso o quitan el suyo.
const BUTTONS: PCWSTR = w!("TaskbandHWND");
const STOP: u32 = WM_APP + 1;
/// Lo que se espera al Explorador antes de dejar de esperarlo.
const PATIENCE: u32 = 300;
/// Lo que se vigila si se pone delante, cada segundo, desde que aparece su barra.
const SETTLING: Duration = Duration::from_secs(30);

/// Copia propia del dibujo de un icono: el original es de otro programa, que lo
/// puede destruir en cualquier momento.
#[derive(Debug)]
struct Picture(HICON);

// SAFETY: un icono se puede usar y destruir desde cualquier hilo del proceso.
unsafe impl Send for Picture {}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Dónde se ven los iconos ahora, para los programas que lo preguntan.
#[derive(Default)]
pub struct Spots {
    /// La barra de Tessera y el botón que enseña los iconos, que es donde están los
    /// que no se ven.
    pub bar: Option<Rect>,
    pub arrow: Option<Rect>,
    pub icons: Vec<(Key, Rect)>,
}

static ICONS: Mutex<Icons<Picture>> = Mutex::new(Icons(vec![]));
static SPOTS: Mutex<Spots> = Mutex::new(Spots { bar: None, arrow: None, icons: vec![] });
/// La ventana propia y la del Explorador; cero si no están.
static OWN: AtomicIsize = AtomicIsize::new(0);
static REAL: AtomicIsize = AtomicIsize::new(0);
/// Alguien está viendo los iconos y quiere saber si cambian.
static WATCHED: AtomicBool = AtomicBool::new(false);
/// Durante un rato los programas encontraron antes la ventana del Explorador.
static MISSED: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// La ventana que registró un icono.
pub fn window(k: &Key) -> isize {
    k.window as i32 as isize
}

fn owner(window: u32) -> u32 {
    win::pid(win::hwnd(window as i32 as isize))
}

/// Hilo que atiende a los programas. Es aparte para contestarles en el acto aunque
/// Tessera esté dibujando.
pub struct Host {
    thread: Option<std::thread::JoinHandle<()>>,
    id: u32,
}

impl Host {
    /// `changed` es el mensaje que recibe `main` cuando cambia algo a la vista.
    pub fn start(main: isize, changed: u32) -> std::io::Result<Host> {
        let (tx, rx) = channel();
        let body = move || unsafe { serve(main, changed, |id| tx.send(id).unwrap_or_default()) };
        let thread = std::thread::Builder::new().name("iconos".into()).stack_size(128 * 1024).spawn(body)?;
        let id = rx.recv().map_err(std::io::Error::other)?;
        Ok(Host { thread: Some(thread), id })
    }

    /// Los programas ya mandan aquí sus iconos.
    pub fn ready(&self) -> bool {
        OWN.load(Relaxed) != 0
    }

    /// El Explorador se pone delante de vez en cuando; se comprueba en cada cambio
    /// de ventana, sin vigilarlo.
    pub fn keep_first(&self) {
        keep_first();
    }

    /// Pregunta a los programas que pudieron haber hablado solo con el Explorador.
    pub fn catch_up(&self) {
        catch_up();
    }

    pub fn watch(&self, on: bool) {
        WATCHED.store(on, Relaxed);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.id, STOP, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        *lock(&ICONS) = Icons::default();
        *lock(&SPOTS) = Spots::default();
    }
}

pub fn spots(f: impl FnOnce(&mut Spots)) {
    f(&mut lock(&SPOTS));
}

/// Algunos programas ponen su menú junto a la barra de Windows, así que la ventana
/// que encuentran está donde la de Tessera.
pub fn place(bar: Rect) {
    if lock(&SPOTS).bar.replace(bar) == Some(bar) {
        return;
    }
    let own = OWN.load(Relaxed);
    if own != 0 {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        let _ = unsafe { SetWindowPos(win::hwnd(own), None, bar.x, bar.y, bar.w, bar.h, flags) };
    }
}

/// Un icono listo para dibujarlo.
pub struct Shown {
    pub key: Key,
    pub name: String,
    pub picture: Option<Pixels>,
}

/// Los iconos que quieren verse, por orden alfabético de su programa. `side` es el
/// tamaño máximo del dibujo; sin él no se lee ninguno.
pub fn list(side: Option<u32>) -> Vec<Shown> {
    let mut icons = lock(&ICONS);
    // Un programa que se cerró a la fuerza no quita el suyo.
    icons.0.retain(|i| owner(i.key.window) != 0);
    let mut out: Vec<(String, Shown)> = icons
        .0
        .iter()
        .filter(|i| !i.hidden)
        .map(|i| {
            let path = win::exe_path(win::hwnd(window(&i.key)));
            let exe = path.rsplit('\\').next().unwrap_or_default();
            let exe = exe.strip_suffix(".exe").unwrap_or(exe).to_string();
            let tip = i.tip.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
            let name = if tip.is_empty() { exe.clone() } else { tip };
            let picture = i.picture.as_ref().and_then(|p| icons::natural(p.0, side?));
            (exe.to_lowercase(), Shown { key: i.key, name, picture })
        })
        .collect();
    out.sort_by(|a, b| (&a.0, a.1.key.id).cmp(&(&b.0, b.1.key.id)));
    out.into_iter().map(|s| s.1).collect()
}

/// Cuenta a un programa lo que se hizo sobre su icono.
pub fn tell(key: &Key, what: Gesture, at: (i32, i32)) {
    let icons = lock(&ICONS);
    let Some(i) = icons.find(key).map(|i| &icons.0[i]) else { return };
    unsafe {
        if matches!(what, Gesture::Left { .. } | Gesture::Right | Gesture::Middle) {
            // Para que su menú o su ventana puedan ponerse delante.
            let _ = AllowSetForegroundWindow(i.owner);
        }
        for (wp, lp) in i.tell(what, at) {
            let _ = PostMessageW(Some(win::hwnd(window(&i.key))), i.callback, WPARAM(wp), LPARAM(lp));
        }
    }
}

fn keep_first() {
    let own = OWN.load(Relaxed);
    if own == 0 || unsafe { FindWindowW(CLASS, None) }.is_ok_and(|h| win::id(h) == own) {
        return;
    }
    MISSED.store(true, Relaxed);
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
    let _ = unsafe { SetWindowPos(win::hwnd(own), Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
}

fn catch_up() {
    keep_first();
    if MISSED.swap(false, Relaxed) {
        unsafe { announce(false, false) };
    }
}

// ------------------------------------------------------------------- el hilo

thread_local! {
    static MAIN: std::cell::Cell<(isize, u32)> = const { std::cell::Cell::new((0, 0)) };
}

/// El Explorador tiene ya su barra completa.
fn shell_ready() -> Option<HWND> {
    let h = win::taskbar()?;
    let whole = unsafe { !GetShellWindow().is_invalid() && !GetPropW(h, BUTTONS).is_invalid() };
    whole.then_some(h)
}

unsafe fn serve(main: isize, changed: u32, started: impl FnOnce(u32)) {
    unsafe {
        let mut m = MSG::default();
        // Hasta que no se pide algo, el hilo no tiene cola en la que dejarle nada.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        MAIN.set((main, changed));
        for (name, call) in [(CLASS, answer as unsafe extern "system" fn(_, _, _, _) -> _), (INNER, quiet)] {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(call),
                hInstance: win::instance(),
                lpszClassName: name,
                ..Default::default()
            });
        }
        started(GetCurrentThreadId());

        // Mientras vive el Explorador se espera su final sin gastar nada, salvo al principio:
        // al arrancar se pone delante varias veces, y puede que nadie cambie de ventana entonces.
        let mut shell: Option<HANDLE> = None;
        let mut since = Instant::now();
        let (mut seen, mut looks) = (u32::from(shell_ready().is_some()), 0u32);
        let (mut again, mut told) = (false, false);
        loop {
            let waited: Vec<HANDLE> = shell.into_iter().collect();
            // Sin Explorador se le espera; si tarda mucho, con menos prisa.
            let pause = if looks < 60 { 500 } else { 5000 };
            let settling = shell.is_some() && since.elapsed() < SETTLING;
            let wait = if settling { 1000 } else { pause };
            let wait = if shell.is_some() && !settling { INFINITE } else { wait };
            let some = (!waited.is_empty()).then_some(waited.as_slice());
            let r = MsgWaitForMultipleObjectsEx(some, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if r == WAIT_OBJECT_0
                && let Some(ended) = shell.take()
            {
                // Terminó. Si el nuevo encuentra esta ventana, solo arranca a medias.
                close();
                let _ = CloseHandle(ended);
                (seen, looks) = (0, 0);
                continue;
            }
            if settling {
                catch_up();
            }
            if shell.is_none() && r == WAIT_TIMEOUT {
                looks = looks.saturating_add(1);
                let real = shell_ready();
                // Dos veces seguidas: cuando aparece su barra aún está arrancando.
                seen = if real.is_some() { seen + 1 } else { 0 };
                if let Some(real) = real.filter(|_| seen >= 2) {
                    match open(real) {
                        Ok(process) => {
                            (shell, since) = (Some(process), Instant::now());
                            // Tras un reinicio, el Explorador ya preguntó a las demás.
                            announce(!std::mem::replace(&mut again, true), true);
                        }
                        Err(e) => {
                            if !std::mem::replace(&mut told, true) {
                                log::line(&format!("iconos de notificación: {}", e.message()));
                            }
                            (seen, looks) = (0, u32::MAX);
                        }
                    }
                }
            }
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                match m.message {
                    STOP if m.hwnd.is_invalid() => {
                        close();
                        shell.into_iter().for_each(|h| drop(CloseHandle(h)));
                        return;
                    }
                    // Hay instaladores que cierran así el Explorador.
                    WM_QUIT => drop(PostMessageW(real(), WM_QUIT, m.wParam, m.lParam)),
                    _ => {
                        DispatchMessageW(&m);
                    }
                }
            }
        }
    }
}

/// Crea la ventana delante de la del Explorador. Devuelve el proceso de este.
unsafe fn open(real: HWND) -> windows::core::Result<HANDLE> {
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(real))?;
        let style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let r = lock(&SPOTS).bar.or(win::window_rect(real)).unwrap_or_default();
        let made =
            CreateWindowExW(style, CLASS, None, WS_POPUP, r.x, r.y, r.w, r.h, None, None, Some(win::instance()), None);
        let own = match made {
            Ok(h) => h,
            Err(e) => {
                let _ = CloseHandle(process);
                return Err(e);
            }
        };
        let hold = Some(win::instance());
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), INNER, None, WS_CHILD, 0, 0, r.w, r.h, Some(own), None, hold, None);
        // También la usan programas con menos permisos, como los de la Tienda.
        let _ = ChangeWindowMessageFilterEx(own, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = SetPropW(own, BUTTONS, Some(GetPropW(real, BUTTONS)));
        REAL.store(win::id(real), Relaxed);
        OWN.store(win::id(own), Relaxed);
        let _ = SetWindowPos(own, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        Ok(process)
    }
}

unsafe fn close() {
    REAL.store(0, Relaxed);
    let own = OWN.swap(0, Relaxed);
    if own != 0 {
        unsafe {
            let _ = RemovePropW(win::hwnd(own), BUTTONS);
            let _ = DestroyWindow(win::hwnd(own));
        }
    }
}

fn real() -> Option<HWND> {
    let h = REAL.load(Relaxed);
    (h != 0).then(|| win::hwnd(h))
}

/// Pide a los programas que registren sus iconos, como cuando arranca el Explorador:
/// a todas las ventanas (`all`) y a todas las que solo reciben mensajes (`silent`), o
/// nada más que a las que no tienen ninguno apuntado, porque hay programas que
/// estrenan número cada vez que se les pide.
unsafe fn announce(all: bool, silent: bool) {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
        TRUE
    }
    let known: Vec<u32> = lock(&ICONS).0.iter().map(|i| i.key.window).collect();
    let missing = |h: &HWND| !known.contains(&(win::id(*h) as u32));
    unsafe {
        let mut to: Vec<HWND> = vec![];
        if all {
            to.push(HWND_BROADCAST);
        } else {
            let _ = EnumWindows(Some(each), LPARAM(&mut to as *mut _ as isize));
            to.retain(missing);
        }
        // A las de solo mensajes no les llega lo que se manda a todas.
        let mut after = None;
        while let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), after, None, None) {
            to.extend(Some(h).filter(|h| silent || missing(h)));
            after = Some(h);
        }
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        for h in to {
            let _ = PostMessageW(Some(h), created, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn quiet(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

unsafe extern "system" fn answer(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA if lp.0 != 0 => {
            // SAFETY: Windows copia aquí el mensaje y sus datos mientras se atiende.
            let c = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            let data = if c.lpData.is_null() {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) }
            };
            match c.dwData {
                1 => {
                    if let Some(r) = Request::read(data).filter(|r| !notify::is_system(&r.key)) {
                        return LRESULT(note(&r, msg, wp, lp) as isize);
                    }
                }
                3 => {
                    if let Some(r) = whereabouts(data) {
                        return LRESULT(r as isize);
                    }
                }
                _ => {}
            }
            unsafe { pass(msg, wp, lp) }
        }
        // Lo que se le dice solo a la barra. Lo que se manda a todas las ventanas le
        // llega también al Explorador por su cuenta.
        WM_COMMAND | WM_HOTKEY | WM_USER..=0xBFFF => unsafe { pass(msg, wp, lp) },
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Entrega un mensaje al Explorador y devuelve lo que conteste.
unsafe fn pass(msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(to) = real() else { return LRESULT(0) };
    let mut out = 0usize;
    unsafe {
        if msg == WM_COPYDATA || InSendMessage().as_bool() {
            SendMessageTimeoutW(to, msg, wp, lp, SMTO_ABORTIFHUNG, PATIENCE, Some(&mut out));
        } else {
            let _ = PostMessageW(Some(to), msg, wp, lp);
        }
    }
    LRESULT(out as isize)
}

/// Apunta lo que pide un programa y lo repite al Explorador.
fn note(r: &Request, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if r.action == Action::Focus {
        // El Explorador daría el teclado a su barra, que está oculta.
        return true;
    }
    let copy = |h: u32| unsafe { CopyIcon(HICON(h as i32 as isize as _)) }.ok().map(Picture);
    let out = lock(&ICONS).apply(r, owner, copy);
    unsafe { pass(msg, wp, lp) };
    if out.changed && WATCHED.load(Relaxed) {
        let (main, changed) = MAIN.get();
        let _ = unsafe { PostMessageW(Some(win::hwnd(main)), changed, WPARAM(0), LPARAM(0)) };
    }
    // Vale la respuesta de aquí: a un programa que toca un icono desconocido hay que
    // decirle que no, para que lo registre.
    out.done
}

fn whereabouts(data: &[u8]) -> Option<i32> {
    let q = Question::read(data)?;
    lock(&ICONS).find(&q.key)?;
    let spots = lock(&SPOTS);
    let same = |k: &Key| if q.key.guid.is_some() { k.guid == q.key.guid } else { *k == q.key };
    let r = spots.icons.iter().find(|(k, _)| same(k)).map(|s| s.1).or(spots.arrow)?;
    Some(if q.size { notify::pack(r.w, r.h) } else { notify::pack(r.x, r.y) })
}
