//! Bloc de notas de Tessera. Un programa aparte que solo gasta mientras está abierto. Lo que se escribe
//! no sale del equipo ni queda en el registro.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod clerk;
#[cfg(windows)]
mod dialogs;
#[cfg(windows)]
mod disk;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod nest;
#[cfg(windows)]
mod pages;
#[cfg(windows)]
mod print;
#[cfg(windows)]
mod spell;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    use tessera_app::{copies, frame, log, programs, win};
    use tessera_core::notes_view::{MIN, SIZE};

    win::system_libraries_only();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Para lo que hace Windows se llama a sí mismo: ese trabajo carga mucho y así termina enseguida.
    if let [order, target] = args.as_slice() {
        let (order, target) = (order.to_string_lossy(), target.to_string_lossy());
        if order == dialogs::ORDER {
            return dialogs::run(&target);
        }
        if let Some(how) = programs::How::parse(&order) {
            if let Err(e) = programs::open_here(how, &target) {
                log::line(&format!("bloc de notas: no se pudo abrir una carpeta o un ajuste: {}", e.message()));
            }
            return;
        }
    }
    // Un archivo puede venir de cualquiera.
    win::nothing_of_others();
    let fresh = args.first().is_some_and(|a| a == copies::NEW);
    let files = copies::files_of(&args[usize::from(fresh)..]);
    // Mientras fuera la carpeta de trabajo, Windows no dejaría borrarla ni sacar el USB en el que está.
    let _ = std::env::set_current_dir(win::windows_dir());
    let Some(desk) = window::Desk::new(files, fresh) else { return };
    let options = frame::Options {
        class: window::CLASS,
        title: ("Bloc de notas", "Notepad"),
        size: SIZE,
        min: MIN,
        memory: "notas.json",
        ask: 0,
        board: false,
        live: true,
        many: true,
        drops: true,
    };
    std::process::exit(frame::run(options, |waker, _| Box::new(desk.begin(waker))));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
