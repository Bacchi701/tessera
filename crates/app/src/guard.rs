//! Proceso guardián. Si Tessera se cierra a la fuerza, sus ventanas ocultas y la
//! barra de Windows quedarían perdidas; este proceso espera dormido a que termine
//! y lo devuelve todo.

use crate::{log, recovery};
use std::os::windows::process::CommandExt;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::core::w;

fn launch(what: &str, pid: u32) -> std::io::Result<()> {
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.args([what, &pid.to_string()]).creation_flags(0x0800_0000).spawn().map(drop)
}

/// Pide el guardián a un proceso intermedio que termina enseguida. Así no es hijo de
/// Tessera, y cerrarla con todo su árbol de procesos no se lo lleva por delante.
pub fn start() -> std::io::Result<()> {
    launch("--guardia", std::process::id())
}

/// Trabajo del intermedio.
pub fn detach(pid: u32) {
    if let Err(e) = launch("--vigila", pid) {
        log::line(&format!("sin proceso guardián: {e}"));
    }
}

/// Trabajo del guardián.
pub fn run(pid: u32) {
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(p) => {
                // Va a dormir mucho tiempo: devuelve la memoria usada al arrancar.
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                WaitForSingleObject(p, INFINITE);
                let _ = CloseHandle(p);
            }
            // Terminó mientras arrancaba este.
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
            Err(_) => return,
        }
        // Otro Tessera ya en marcha se ocupa de los restos por su cuenta.
        let Ok(m) = CreateMutexW(None, false, w!(r"Local\Tessera")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let pending = recovery::get(|s| s.pending());
        if pending {
            log::line("Tessera terminó sin despedirse; se devuelve todo a su sitio");
            recovery::rescue_from_disk();
        }
        let _ = CloseHandle(m);
    }
}
