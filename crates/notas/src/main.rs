//! Bloc de notas de Tessera. Un programa aparte que solo gasta mientras está abierto. Lo que se escribe
//! no sale del equipo ni queda en el registro.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod clerk;
#[cfg(windows)]
mod disk;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod nest;
#[cfg(windows)]
mod pages;

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
fn main() {
    eprintln!("Solo funciona en Windows 11.");
    std::process::exit(1);
}
