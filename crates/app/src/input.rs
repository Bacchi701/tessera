//! Tecla Windows, sus combinaciones, Alt+Tab, Ctrl+Mayús+Esc y la tecla de la calculadora. Windows no
//! deja registrarlas como atajos, así que hace falta un gancho de teclado. Se limita a ellas: las demás teclas
//! pasan sin mirarse, no se guarda nada y vive en un hilo propio para no retrasar a
//! nadie. Se puede desactivar en `[keyboard]` y se retira durante los juegos.

use crate::app::WM_KEYS;
use crate::programs::{self, CALCULATOR, EXPLORER, Own, TASKS};
use crate::win;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use tessera_core::keys::{self, Chord};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const LAUNCHER: usize = 1;
pub const NEXT: usize = 2;
pub const PREVIOUS: usize = 3;
pub const ACCEPT: usize = 4;
pub const CANCEL: usize = 5;
/// La tecla Windows lleva un rato pulsada, y se soltó o se usó con otra.
pub const HELP: usize = 6;
pub const HELPED: usize = 7;
/// Desde aquí, el atajo que ocupa esa posición en [`Watch::shortcuts`].
pub const SHORTCUT: usize = 16;

/// Lo que hay que mantener la tecla Windows para que salga la hoja de atajos, en
/// milisegundos.
const HOLD: u32 = 900;

/// Código sin asignar. Al llegar entre medias, Windows no abre su menú Inicio al
/// soltar la tecla ni la aplicación activa el suyo al soltar Alt.
const NEUTRAL: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Un atajo con la tecla Windows.
#[derive(Clone, Copy)]
pub struct Shortcut {
    pub chord: Chord,
    /// Solo con la ventana activa en el mosaico; si no, es cosa de Windows.
    pub tiled: bool,
}

/// Qué teclas se vigilan.
#[derive(Clone, Default)]
pub struct Watch {
    pub win: bool,
    pub alt_tab: bool,
    pub help: bool,
    /// Ctrl+Mayús+Esc abre el Administrador de tareas de Tessera.
    pub tasks: bool,
    /// La tecla de la calculadora abre la de Tessera.
    pub calculator: bool,
    /// Windows+E abre el explorador de Tessera, si no es un atajo de los suyos.
    pub explorer: bool,
    pub shortcuts: Vec<Shortcut>,
}

static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static WATCH: RwLock<Watch> = RwLock::new(Watch {
    win: false,
    alt_tab: false,
    help: false,
    tasks: false,
    calculator: false,
    explorer: false,
    shortcuts: Vec::new(),
});
/// La ventana activa está en el mosaico.
pub static TILED: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_SINCE: AtomicU32 = AtomicU32::new(0);
/// Se pulsó otra tecla con la de Windows: es un atajo.
static WIN_USED: AtomicBool = AtomicBool::new(false);
/// Windows ya sabe que esta vez no tiene que abrir su menú Inicio.
static HUSHED: AtomicBool = AtomicBool::new(false);
static HELPING: AtomicBool = AtomicBool::new(false);
/// Tecla de un atajo que sigue pulsada.
static HELD: AtomicU32 = AtomicU32::new(0);
static SWITCHING: AtomicBool = AtomicBool::new(false);

pub struct Keys {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Keys {
    pub fn new(notify: isize, watch: Watch) -> Option<Keys> {
        NOTIFY.store(notify, Relaxed);
        *WATCH.write().ok()? = watch;
        for flag in [&WIN_DOWN, &WIN_USED, &HUSHED, &HELPING, &SWITCHING] {
            flag.store(false, Relaxed);
        }
        HELD.store(0, Relaxed);
        let (tx, rx) = channel();
        let body = move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(win::instance()), 0);
            let _ = tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        };
        let thread = std::thread::Builder::new().name("teclas".into()).stack_size(64 * 1024).spawn(body).ok()?;
        let id = rx.recv().ok()??;
        Some(Keys { thread: Some(thread), id })
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        // Si el hilo aún no tuviera cola de mensajes, se reintenta.
        while unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_err() {
            if self.thread.as_ref().is_none_or(|t| t.is_finished()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn tell(what: usize) {
    let _ = unsafe { PostMessageW(Some(win::hwnd(NOTIFY.load(Relaxed))), WM_KEYS, WPARAM(what), LPARAM(0)) };
}

pub fn tap(key: VIRTUAL_KEY) {
    press(&[key]);
}

/// Pulsa varias teclas a la vez y las suelta en el orden contrario.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let input = |key: &VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *key, dwFlags: flags, ..Default::default() } },
    };
    let down = keys.iter().map(|k| input(k, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|k| input(k, KEYEVENTF_KEYUP));
    unsafe { SendInput(&down.chain(up).collect::<Vec<_>>(), size_of::<INPUT>() as i32) };
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(key.0 as i32) }) < 0
}

/// Entre medias, para que al soltar la tecla Windows no se abra su menú Inicio.
fn hush() {
    if !HUSHED.swap(true, Relaxed) {
        tap(NEUTRAL);
    }
}

/// El atajo que hace esta tecla con la de Windows.
fn shortcut(key: VIRTUAL_KEY) -> Option<usize> {
    let held = |k, m| if is_down(k) { m } else { 0 };
    let mods = held(VK_SHIFT, keys::MOD_SHIFT) | held(VK_CONTROL, keys::MOD_CTRL) | held(VK_MENU, keys::MOD_ALT);
    let chord = Chord { mods: keys::MOD_WIN | mods, vk: key.0 as u32 };
    let watch = WATCH.read().ok()?;
    let useful = |s: &Shortcut| s.chord == chord && (!s.tiled || TILED.load(Relaxed));
    watch.shortcuts.iter().position(useful)
}

/// Abre uno de los de Tessera desde aquí mismo: así responde aunque el resto de Tessera estuviera parado.
fn open(own: Own) -> bool {
    let Some(exe) = own.path() else { return false };
    programs::open_own(exe, vec![], move || programs::open_windows(&own.original()));
    true
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let next = || unsafe { CallNextHookEx(None, code, wp, lp) };
    if code != HC_ACTION as i32 {
        return next();
    }
    let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
    let key = VIRTUAL_KEY(k.vkCode as u16);
    let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    if key == NEUTRAL {
        return next();
    }
    // Hasta que no se vuelve de aquí, Windows no da por pulsada la tecla que llega.
    let win = || is_down(VK_LWIN) || is_down(VK_RWIN);
    let wanted = |what: fn(&Watch) -> bool| WATCH.read().is_ok_and(|w| what(&w));
    if key == VK_LWIN || key == VK_RWIN {
        if down && !(WIN_DOWN.swap(true, Relaxed) && win()) {
            WIN_SINCE.store(k.time, Relaxed);
            for flag in [&WIN_USED, &HUSHED, &HELPING] {
                flag.store(false, Relaxed);
            }
        } else if down {
            // Mientras sigue pulsada se repite sola: no hace falta ningún reloj. Pero cada vez
            // que se repite, Windows vuelve a estar dispuesto a abrir su menú.
            HUSHED.store(false, Relaxed);
            let long = k.time.wrapping_sub(WIN_SINCE.load(Relaxed)) >= HOLD;
            if long && !WIN_USED.load(Relaxed) && wanted(|w| w.help) {
                WIN_USED.store(true, Relaxed);
                HELPING.store(true, Relaxed);
                tell(HELP);
            }
        } else if WIN_DOWN.swap(false, Relaxed) {
            let helped = HELPING.swap(false, Relaxed);
            if helped || !WIN_USED.load(Relaxed) && wanted(|w| w.win) {
                // Llega antes de que se suelte la de Windows, que sigue en espera.
                hush();
                tell(if helped { HELPED } else { LAUNCHER });
            }
        }
        return next();
    }
    if HELD.load(Relaxed) == k.vkCode {
        if !down {
            HELD.store(0, Relaxed);
        }
        return LRESULT(1);
    }
    if down && WIN_DOWN.load(Relaxed) {
        if win() {
            WIN_USED.store(true, Relaxed);
            if HELPING.swap(false, Relaxed) {
                tell(HELPED);
            }
            let alone = || ![VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(is_down);
            let known = shortcut(key);
            if known.is_none() && !(key == VK_E && alone() && wanted(|w| w.explorer)) {
                return next();
            }
            HELD.store(k.vkCode, Relaxed);
            hush();
            match known {
                Some(i) => tell(SHORTCUT + i),
                None => drop(open(EXPLORER)),
            }
            return LRESULT(1);
        }
        // Se soltó sin que llegara el aviso, por ejemplo al bloquear el equipo.
        WIN_DOWN.store(false, Relaxed);
    }
    let alt = k.flags.contains(LLKHF_ALTDOWN);
    let tasks = || key == VK_ESCAPE && !alt && is_down(VK_CONTROL) && is_down(VK_SHIFT) && wanted(|w| w.tasks);
    let own = match down {
        true if tasks() => Some(TASKS),
        true if key == VK_LAUNCH_APP2 && wanted(|w| w.calculator) => Some(CALCULATOR),
        _ => None,
    };
    if own.is_some_and(open) {
        HELD.store(k.vkCode, Relaxed);
        return LRESULT(1);
    }
    if SWITCHING.load(Relaxed) && down && !alt {
        // Alt se soltó sin que llegara el aviso, por ejemplo con Ctrl+Alt+Supr.
        SWITCHING.store(false, Relaxed);
        tell(CANCEL);
    }
    if SWITCHING.load(Relaxed) {
        if !down && matches!(key, VK_LMENU | VK_RMENU | VK_MENU) {
            SWITCHING.store(false, Relaxed);
            tell(ACCEPT);
            return next();
        }
        let what = match key {
            VK_RIGHT | VK_DOWN => NEXT,
            VK_LEFT | VK_UP => PREVIOUS,
            VK_ESCAPE => CANCEL,
            _ => 0,
        };
        if what != 0 {
            if down {
                tell(what);
                if what == CANCEL {
                    SWITCHING.store(false, Relaxed);
                }
            }
            return LRESULT(1);
        }
    }
    if key == VK_TAB && down && alt && !is_down(VK_CONTROL) && wanted(|w| w.alt_tab) {
        if !SWITCHING.swap(true, Relaxed) {
            tap(NEUTRAL);
        }
        tell(if is_down(VK_SHIFT) { PREVIOUS } else { NEXT });
        return LRESULT(1);
    }
    next()
}
