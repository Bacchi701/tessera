//! Tecla Windows y Alt+Tab. Windows no deja registrarlas como atajos, así que hace
//! falta un gancho de teclado. Se limita a esas teclas: las demás pasan sin
//! mirarse, no se guarda nada y vive en un hilo propio para no retrasar a nadie.
//! Se puede desactivar en `[keyboard]` y se retira durante los juegos.

use crate::app::WM_KEYS;
use crate::win;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const LAUNCHER: usize = 1;
pub const NEXT: usize = 2;
pub const PREVIOUS: usize = 3;
pub const ACCEPT: usize = 4;
pub const CANCEL: usize = 5;

/// Código sin asignar. Al llegar entre medias, Windows no abre su menú Inicio al
/// soltar la tecla ni la aplicación activa el suyo al soltar Alt.
const NEUTRAL: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static WIN: AtomicBool = AtomicBool::new(false);
static ALT_TAB: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
/// Se pulsó otra tecla con la de Windows: es un atajo del sistema.
static WIN_USED: AtomicBool = AtomicBool::new(false);
static SWITCHING: AtomicBool = AtomicBool::new(false);

pub struct Keys {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Keys {
    pub fn new(notify: isize, win_key: bool, alt_tab: bool) -> Option<Keys> {
        NOTIFY.store(notify, Relaxed);
        WIN.store(win_key, Relaxed);
        ALT_TAB.store(alt_tab, Relaxed);
        for flag in [&WIN_DOWN, &WIN_USED, &SWITCHING] {
            flag.store(false, Relaxed);
        }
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
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    unsafe { SendInput(&[input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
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
    if key == VK_LWIN || key == VK_RWIN {
        if WIN.load(Relaxed) {
            if down && !WIN_DOWN.swap(true, Relaxed) {
                WIN_USED.store(false, Relaxed);
            } else if !down && WIN_DOWN.swap(false, Relaxed) && !WIN_USED.load(Relaxed) {
                // Llega antes de que se suelte la de Windows, que sigue en espera.
                tap(NEUTRAL);
                tell(LAUNCHER);
            }
        }
        return next();
    }
    if down && WIN_DOWN.load(Relaxed) {
        WIN_USED.store(true, Relaxed);
        return next();
    }
    let alt = k.flags.contains(LLKHF_ALTDOWN);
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
    let ctrl = || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
    if key == VK_TAB && down && alt && ALT_TAB.load(Relaxed) && !ctrl() {
        if !SWITCHING.swap(true, Relaxed) {
            tap(NEUTRAL);
        }
        let back = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
        tell(if back { PREVIOUS } else { NEXT });
        return LRESULT(1);
    }
    next()
}
