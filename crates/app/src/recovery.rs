//! Todo lo que Tessera altera fuera de sí mismo queda anotado antes de hacerlo,
//! de modo que siempre pueda deshacerse, incluso tras un cierre forzado.

use crate::{paths, win};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub hwnd: isize,
    /// Los identificadores de ventana se reutilizan; el proceso confirma que
    /// sigue siendo la misma.
    pub pid: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub hidden: Vec<Mark>,
    /// Ventanas a las que se añadió transparencia.
    pub faded: Vec<Mark>,
    /// Ventanas con borde o esquinas cambiados.
    pub styled: Vec<Mark>,
    /// Estado de la barra de tareas antes de ocultarla.
    pub taskbar: Option<u32>,
    /// Valores originales de los ajustes de Windows. `None` = no existía.
    pub tweaks: BTreeMap<String, Option<String>>,
}

impl State {
    /// Queda algo a medias, sin contar los ajustes de Windows.
    pub fn pending(&self) -> bool {
        self.taskbar.is_some() || [&self.hidden, &self.faded, &self.styled].iter().any(|l| !l.is_empty())
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    paths::state_dir().join("estado.json")
}

fn load() -> State {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Las ventanas que Tessera tiene ocultas ahora, para otro proceso.
pub fn hidden_on_disk() -> Vec<isize> {
    load().hidden.iter().filter_map(alive).map(win::id).collect()
}

/// Consulta el estado actual.
pub fn get<T>(f: impl FnOnce(&State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(load))
}

/// Modifica el estado y lo guarda en disco si cambió. Si no se puede guardar
/// devuelve el error y quien llama no debe seguir.
pub fn update<T>(f: impl FnOnce(&mut State) -> T) -> std::io::Result<T> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(load);
    let before = s.clone();
    let out = f(s);
    if *s != before {
        let data = serde_json::to_vec(s)?;
        if let Err(e) = paths::write_atomic(&file(), &data) {
            *s = before;
            return Err(e);
        }
    }
    Ok(out)
}

fn alive(m: &Mark) -> Option<HWND> {
    let h = win::hwnd(m.hwnd);
    (unsafe { IsWindow(Some(h)) }.as_bool() && win::pid(h) == m.pid).then_some(h)
}

fn undo(s: &State) {
    for h in s.hidden.iter().filter_map(alive) {
        crate::helper::show(win::id(h), SW_SHOWNA);
    }
    for h in s.faded.iter().filter_map(alive) {
        unfade(h);
    }
    for h in s.styled.iter().filter_map(alive) {
        win::set_dwm(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
        win::set_dwm(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
    }
    if let Some(state) = s.taskbar {
        show_taskbar(state);
    }
}

pub fn unfade(h: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
    }
}

/// Deshace los cambios sobre ventanas y barra de tareas. Los ajustes de Windows
/// se conservan porque son una preferencia, no un estado temporal.
pub fn rescue() {
    // Fuera del cerrojo: cambiar ventanas ajenas puede hacer que Windows entregue
    // mensajes a este hilo, y uno de ellos vuelve a llamar aquí al cerrar sesión.
    undo(&get(State::clone));
    let _ = update(|s| *s = State { tweaks: std::mem::take(&mut s.tweaks), ..Default::default() });
}

/// Igual, pero releyendo el disco: para otro proceso o tras un cierre forzado.
pub fn rescue_from_disk() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    rescue();
}

/// Versión para fallos graves: no espera por el cerrojo ni toca el disco.
pub fn rescue_emergency() {
    if let Ok(g) = STATE.try_lock()
        && let Some(s) = g.as_ref()
    {
        undo(s);
    }
}

fn taskbars() -> Vec<HWND> {
    let mut out: Vec<HWND> = win::taskbar().into_iter().collect();
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) } {
        if h.is_invalid() {
            break;
        }
        out.push(h);
        after = Some(h);
    }
    out.retain(|h| !h.is_invalid());
    out
}

fn appbar_state(msg: u32, state: u32) -> u32 {
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: taskbars().first().copied().unwrap_or_default(),
        lParam: LPARAM(state as isize),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(msg, &mut d) as u32 }
}

pub fn hide_taskbar() {
    if taskbars().is_empty() {
        return;
    }
    let current = appbar_state(ABM_GETSTATE, 0);
    if update(|s| s.taskbar = s.taskbar.or(Some(current))).is_err() {
        return;
    }
    // En modo automático deja de reservar espacio en la pantalla.
    appbar_state(ABM_SETSTATE, ABS_AUTOHIDE);
    keep_taskbar_hidden();
}

/// El Explorador vuelve a mostrarla al cambiar su modo o el área de trabajo.
pub fn keep_taskbar_hidden() {
    for h in taskbars() {
        if unsafe { IsWindowVisible(h) }.as_bool() {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
    }
}

/// La deja a la vista un momento, sin que vuelva a reservar espacio.
pub fn peek_taskbar() {
    for h in taskbars() {
        let _ = unsafe { ShowWindow(h, SW_SHOWNA) };
    }
    if let Some(h) = taskbars().first() {
        // En modo automático solo sale del todo mientras tiene el foco.
        let _ = unsafe { SetForegroundWindow(*h) };
    }
}

fn show_taskbar(state: u32) {
    appbar_state(ABM_SETSTATE, state);
    for h in taskbars() {
        let _ = unsafe { ShowWindow(h, SW_SHOWNA) };
    }
}

pub fn restore_taskbar() {
    if let Ok(Some(state)) = update(|s| s.taskbar.take()) {
        show_taskbar(state);
    }
}
