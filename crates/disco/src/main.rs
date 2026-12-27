//! Mapa del disco de Tessera: qué ocupa cada carpeta. Un programa aparte que solo gasta mientras
//! está abierto. Solo mira: lo único que puede borrar es lo que se le pida, y a la Papelera.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod act;
#[cfg(windows)]
mod map;
#[cfg(windows)]
mod walk;

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
