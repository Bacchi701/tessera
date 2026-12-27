//! El puente a las herramientas de Windows. Con el reemplazo puesto ([`crate::replace`]),
//! Windows no abre la suya: abre una copia de este ejecutable con `--puente`. Pregunta a la
//! Tessera que haya en marcha y, si no contesta que sí, abre la de Windows. No se queda.
//!
//! Windows también lo abre como administrador. Ahí abre siempre la suya, sin preguntar ni
//! leer nada que otro programa pueda cambiar: ni la configuración, ni el registro del
//! usuario, ni sus variables o carpetas. Tampoco apunta nada en `tessera.log`.

use crate::programs::{self, OWN, Own};
use crate::win::{self, wide};
use crate::{helper, log};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Once, OnceLock};
pub use tessera_core::bridge::ORDER;
use tessera_core::bridge::{DIRECT, Want, after, plain, want};
use tessera_core::config::Tools;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::{DebugActiveProcessStop, DebugSetProcessKillOnExit};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

/// Con `--probar`: el puente está y se abre.
pub const PROBED: i32 = 77;
/// Lo mismo, como administrador.
pub const PROBED_ADMIN: i32 = 78;

/// Lo que se espera a que Tessera conteste, en milisegundos.
const PATIENCE: u32 = 800;

/// La ventana de Tessera que contesta. Solo recibe mensajes.
const CLASS: PCWSTR = w!("TesseraPuente");

// ---------------------------------------------------------------- el puente

/// `tessera.exe --puente <clave> <programa> [argumentos]`. Devuelve el código de salida.
///
/// El programa es el nombre con que lo pidió otro, y no se usa: la ruta sale de la clave.
pub fn run(key: &str) -> i32 {
    windows_core::link!("kernel32.dll" "system" fn GetCommandLineW() -> PCWSTR);
    let Some(own) = OWN.iter().find(|o| o.key == key) else { return 1 };
    let elevated = win::elevated();
    let line = unsafe { String::from_utf16_lossy(GetCommandLineW().as_wide()) };
    let args = after(&line, 4);
    let what = want(args, elevated);
    if what == Want::Probe {
        return if elevated { PROBED_ADMIN } else { PROBED };
    }
    // Hace falta sobre todo cuando otro programa se está comiendo el procesador.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS) };
    if let Want::Own { startup } = what
        && ask(own, startup)
    {
        return 0;
    }
    match original(own, plain(args), what != Want::Direct) {
        Ok(()) => 0,
        // Lo canceló el usuario.
        Err(e) if e == ERROR_CANCELLED => 0,
        Err(e) => {
            let why = std::io::Error::from_raw_os_error(e.0 as i32);
            let text = wide(&format!("No se pudo abrir {}.\n\n{why}", own.original()));
            let how = MB_OK | MB_ICONERROR | MB_SETFOREGROUND;
            unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Tessera"), how) };
            1
        }
    }
}

fn message(own: &Own) -> u32 {
    let name = wide(&format!("Tessera.Abrir.{}", own.key));
    unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) }
}

/// Le pide a Tessera que abra el suyo.
fn ask(own: &Own, startup: bool) -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None) else { return false };
        // Quien recibió el clic es este proceso: que lo suyo pueda ponerse delante.
        let _ = AllowSetForegroundWindow(win::pid(h));
        let (now, mut answer) = (LPARAM(GetTickCount() as isize), 0);
        let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK;
        SendMessageTimeoutW(h, message(own), WPARAM(startup as usize), now, flags, PATIENCE, Some(&mut answer));
        answer == 1
    }
}

/// Abre el de Windows. Si exige permisos de administrador, los pide una vez.
fn original(own: &Own, args: &str, may_ask: bool) -> Result<(), WIN32_ERROR> {
    let exe = own.original();
    match open_past(Path::new(&exe), args) {
        Ok(process) => {
            let _ = unsafe { CloseHandle(process) };
            Ok(())
        }
        Err(e) if e == ERROR_ELEVATION_REQUIRED && may_ask => {
            let owner = programs::owner().unwrap_or_default();
            // Windows vuelve a pasar por aquí, ya como administrador.
            helper::as_admin(&exe, &format!("{DIRECT} {args}"), owner).map(drop).map_err(WIN32_ERROR)
        }
        Err(e) => Err(e),
    }
}

/// Abre un programa sin que Windows mire si hay otro puesto en su lugar: no lo hace con los
/// que se abren para depurarlos. Está parado hasta que se suelta, y así no se entera.
pub fn open_past(exe: &Path, args: &str) -> Result<HANDLE, WIN32_ERROR> {
    let file = wide(&exe.display().to_string());
    let mut line = wide(format!("\"{}\" {args}", exe.display()).trim_end());
    let mut asked = STARTUPINFOW::default();
    unsafe { GetStartupInfoW(&mut asked) };
    let info = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: asked.dwFlags & STARTF_USESHOWWINDOW,
        wShowWindow: asked.wShowWindow,
        ..Default::default()
    };
    let mut made = PROCESS_INFORMATION::default();
    unsafe {
        let line = Some(PWSTR(line.as_mut_ptr()));
        let how = DEBUG_ONLY_THIS_PROCESS | CREATE_SUSPENDED;
        CreateProcessW(PCWSTR(file.as_ptr()), line, None, None, false, how, None, None, &info, &mut made)
            .map_err(|e| WIN32_ERROR::from_error(&e).unwrap_or(ERROR_GEN_FAILURE))?;
        let _ = DebugSetProcessKillOnExit(false);
        let _ = DebugActiveProcessStop(made.dwProcessId);
        let _ = AllowSetForegroundWindow(made.dwProcessId);
        ResumeThread(made.hThread);
        let _ = CloseHandle(made.hThread);
    }
    Ok(made.hProcess)
}

// ------------------------------------------------------- lo que contesta Tessera

/// Las encendidas, un bit por cada una de [`OWN`].
static ALLOWED: AtomicU32 = AtomicU32::new(0);

pub fn enabled(own: &Own, tools: &Tools) -> bool {
    match own.key {
        "taskmgr" => tools.task_manager,
        _ => false,
    }
}

/// Apunta qué herramientas están encendidas. Al arrancar y al aplicar la configuración.
pub fn allow(tools: &Tools) {
    let bits = OWN.iter().enumerate().filter(|(_, o)| enabled(o, tools)).fold(0, |b, (i, _)| b | 1 << i);
    ALLOWED.store(bits, Relaxed);
    static LISTENING: Once = Once::new();
    if bits != 0 {
        LISTENING.call_once(|| {
            let thread = std::thread::Builder::new().name("puente".into()).stack_size(64 * 1024);
            let _ = thread.spawn(|| listen().inspect_err(|e| log::line(&format!("puente: {}", e.message()))));
        });
    }
}

/// Espera a que pregunte el puente. Tiene un hilo para ella sola: si el resto de Tessera
/// estuviera ocupado y tardase en contestar, saldría el de Windows.
fn listen() -> windows::core::Result<()> {
    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        answer(msg, wp.0, lp.0).unwrap_or_else(|| unsafe { DefWindowProcW(h, msg, wp, lp) })
    }
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let me = win::instance();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: me,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let (ex, style, parent) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(HWND_MESSAGE));
        CreateWindowExW(ex, CLASS, None, style, 0, 0, 0, 0, parent, None, Some(me), None)?;
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

/// Lo que Tessera contesta al puente, sin esperar a nada. `None` si el mensaje no es suyo.
fn answer(msg: u32, wp: usize, lp: isize) -> Option<LRESULT> {
    // Los que tienen nombre empiezan ahí.
    if msg < 0xC000 {
        return None;
    }
    static MESSAGES: OnceLock<Vec<u32>> = OnceLock::new();
    let i = MESSAGES.get_or_init(|| OWN.iter().map(message).collect()).iter().position(|m| *m == msg)?;
    // Si se tardó en llegar a esto, el puente ya abrió el de Windows.
    let late = unsafe { GetTickCount() }.wrapping_sub(lp as u32) >= PATIENCE;
    let own = (!late && ALLOWED.load(Relaxed) & 1 << i != 0).then(|| programs::stand_in(&OWN[i].original())).flatten();
    let found = own.is_some();
    if let Some(exe) = own {
        programs::open_own(exe, if wp == 1 { &["--inicio"] } else { &[] }, OWN[i].original());
    }
    Some(LRESULT(found as isize))
}
