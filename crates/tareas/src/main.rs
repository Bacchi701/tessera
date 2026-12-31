//! Administrador de tareas de Tessera. Un programa aparte que solo gasta mientras está
//! abierto: ni servicio, ni tarea programada, ni permisos de administrador.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod engines;
#[cfg(windows)]
mod history;
#[cfg(windows)]
mod more;
#[cfg(windows)]
mod owners;
#[cfg(windows)]
mod pages;
#[cfg(windows)]
mod performance;
#[cfg(windows)]
mod processes;
#[cfg(windows)]
mod services;
#[cfg(windows)]
mod sessions;
#[cfg(windows)]
mod startup;

#[cfg(windows)]
fn main() {
    use tessera_app::{frame, log, programs, win};
    use windows::Win32::System::Threading::{GetCurrentProcess, HIGH_PRIORITY_CLASS, SetPriorityClass};
    use windows::core::w;

    win::system_libraries_only();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Para abrir algo se llama a sí mismo: ese trabajo carga mucho y así termina enseguida.
    if let [how, target] = args.as_slice()
        && let Some(how) = programs::How::parse(how)
    {
        if let Err(e) = programs::open_here(how, target) {
            log::line(&format!("no se pudo abrir {target}: {}", e.message()));
        }
        return;
    }
    if args == [history::ORDER] {
        std::process::exit(history::serve());
    }
    // Hace falta sobre todo cuando otro programa se está comiendo el procesador.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS) };
    let options = frame::Options {
        class: w!("TesseraTareas"),
        title: ("Administrador de tareas", "Task Manager"),
        size: (980.0, 680.0),
        min: (360.0, 280.0),
        memory: "tareas.json",
        ask: if args.iter().any(|a| a == "--inicio") { pages::STARTUP } else { 0 },
        board: false,
        live: false,
        many: false,
        drops: false,
    };
    let code = frame::run(options, |waker, kept| Box::new(pages::Tasks::new(waker, kept)));
    if code == frame::STUCK {
        // El que hay abierto no contesta: que al menos salga uno. Quien lo pidió ya no tiene
        // que hacer nada.
        let done = programs::open_windows(&programs::TASKS.original());
        std::process::exit(done.is_err() as i32);
    }
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
