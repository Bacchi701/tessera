//! Calculadora de Tessera. Un programa aparte que solo gasta mientras está abierto, y quieto no gasta.
//! Lo que se calcula no se guarda en ningún sitio.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    use tessera_app::{frame, win};
    use tessera_core::calc_view::{MIN, SIZE};
    use windows::core::w;

    win::system_libraries_only();
    win::nothing_of_others();
    let options = frame::Options {
        class: w!("TesseraCalculadora"),
        title: ("Calculadora", "Calculator"),
        size: SIZE,
        min: MIN,
        memory: "calculadora.json",
        ask: 0,
        board: false,
        live: true,
        many: true,
        drops: false,
    };
    std::process::exit(frame::run(options, |_, kept| Box::new(window::Desk::new(kept))));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
