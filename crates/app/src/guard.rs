//! Proceso guardián. Si Tessera se cierra a la fuerza, sus ventanas ocultas y la
//! barra de Windows quedarían perdidas; este proceso espera dormido a que termine
//! y lo devuelve todo.

use crate::{log, recovery};
use std::os::windows::process::CommandExt;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::core::w;

pub fn start() -> std::io::Result<()> {
    let me = std::process::id().to_string();
    std::process::Command::new(std::env::current_exe()?)
        .args(["--guardia", &me])
        .creation_flags(0x0800_0000)
        .spawn()
        .map(drop)
}

pub fn run(pid: u32) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        // Va a dormir mucho tiempo: devuelve la memoria usada al arrancar.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        WaitForSingleObject(p, INFINITE);
        let _ = CloseHandle(p);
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
