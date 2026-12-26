//! Qué está sonando. Windows lo cuenta a través de un componente pesado, así que
//! lo pregunta un proceso aparte que contesta y termina.

use std::os::windows::process::CommandExt;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;

/// Pregunta sin bloquear y entrega título y autor.
pub fn ask(done: impl FnOnce(Option<(String, String)>) + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let read = || {
            let me = std::env::current_exe().ok()?;
            let out = std::process::Command::new(me).arg("--musica").creation_flags(0x0800_0000).output().ok()?;
            serde_json::from_slice(&out.stdout).ok()
        };
        done(read());
    });
}

/// Trabajo del proceso auxiliar.
pub fn print() {
    let read = || -> windows::core::Result<(String, String)> {
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok()?
        };
        let p = Manager::RequestAsync()?.join()?.GetCurrentSession()?.TryGetMediaPropertiesAsync()?.join()?;
        Ok((p.Title()?.to_string_lossy(), p.Artist()?.to_string_lossy()))
    };
    let found = read().ok().filter(|(title, _)| !title.is_empty());
    println!("{}", serde_json::json!(found));
}
