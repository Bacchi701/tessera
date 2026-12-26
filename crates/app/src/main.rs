#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use tessera_app::{app, guard, helper, index, log, music, programs, win};
    win::system_libraries_only();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |s: &str| s.parse::<u32>().unwrap_or(0);
    match args.as_slice() {
        // Trabajos auxiliares: hacen una cosa y terminan.
        ["--indice", side] => {
            if let Err(e) = index::build(number(side)) {
                log::line(&format!("lista de programas: {}", e.message()));
            }
        }
        ["--musica"] => music::print(),
        [how, target] if let Some(how) = programs::How::parse(how) => {
            if let Err(e) = programs::open_here(how, target) {
                log::line(&format!("no se pudo abrir {target}: {}", e.message()));
            }
        }
        [guard::TIDY] => guard::tidy(),
        ["--guardia", pid] => guard::detach(number(pid)),
        ["--vigila", pid] => guard::run(number(pid)),
        ["--ayudante"] => helper::run(),
        [what @ (helper::INSTALL | helper::REMOVE)] => {
            let r = if *what == helper::INSTALL { helper::install() } else { helper::remove() };
            // Lo apunta quien lo pidió, que no tiene permisos de administrador.
            if let Err(e) = r {
                std::process::exit(e.raw_os_error().unwrap_or(1));
            }
        }
        // Sin órdenes lo abre el usuario, o Windows al iniciar la sesión.
        [] if guard::hand_over() => helper::offer(),
        _ => std::process::exit(app::run()),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Tessera solo funciona en Windows 11.");
    std::process::exit(1);
}
