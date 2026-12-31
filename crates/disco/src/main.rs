//! Mapa del disco de Tessera: qué ocupa cada carpeta. Un programa aparte que solo gasta mientras
//! está abierto. Solo mira: lo único que puede borrar es lo que se le pida, y a la Papelera.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod drives;
#[cfg(windows)]
mod map;
#[cfg(windows)]
mod walk;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    use tessera_app::{frame, log, programs, win};
    use windows::core::w;

    win::system_libraries_only();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Para lo que hace Windows se llama a sí mismo: ese trabajo carga mucho y así termina enseguida.
    if let Some(target) = act::Target::parse(&args) {
        std::process::exit(act::run(&target));
    }
    if let [order, target] = args.as_slice()
        && let Some(how) = programs::How::parse(&order.to_string_lossy())
    {
        if let Err(e) = programs::open_here(how, &target.to_string_lossy()) {
            log::line(&format!("no se pudo abrir: {}", e.message()));
        }
        return;
    }
    win::nothing_of_others();
    let own = args.first().and_then(|p| window::whole(p.into()));
    let many = own.is_some();
    // Sin decirle nada, el disco de Windows.
    let root = own.unwrap_or_else(|| win::windows_dir().ancestors().last().unwrap_or(r"C:\".as_ref()).into());
    // Mientras fuera la carpeta de trabajo, Windows no dejaría borrarla ni sacar el USB en el que está.
    let _ = std::env::set_current_dir(win::windows_dir());
    let options = frame::Options {
        class: w!("TesseraDisco"),
        title: ("Mapa del disco", "Disk map"),
        size: (1080.0, 700.0),
        min: (420.0, 320.0),
        memory: "disco.json",
        ask: 0,
        board: true,
        live: true,
        many,
        drops: true,
    };
    std::process::exit(frame::run(options, |waker, own| Box::new(window::Browser::new(root, &own, waker))));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
