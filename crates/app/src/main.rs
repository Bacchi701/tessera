#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use tessera_app::{app, bridge, center, files, guard, helper, index, log, music, openers, programs, replace, win};
    win::system_libraries_only();
    // La primera, y sin exigir que lo que sigue sea texto válido: lo escribe cualquiera.
    let mut order = std::env::args_os().skip(1);
    if order.next().is_some_and(|a| a == bridge::ORDER) {
        let key = order.next().unwrap_or_default();
        std::process::exit(bridge::run(&key.to_string_lossy()));
    }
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
        [files::ORDER] => files::serve(),
        [center::ORDER] => center::serve(),
        [how, target] if let Some(how) = programs::How::parse(how) => {
            if let Err(e) = programs::open_here(how, target) {
                log::line(&format!("no se pudo abrir {}: {}", tessera_core::files::discreet(target), e.message()));
            }
        }
        [guard::TIDY] => guard::tidy(),
        ["--guardia", pid] => guard::detach(number(pid)),
        ["--vigila", pid] => guard::run(number(pid)),
        ["--ayudante"] => helper::run(),
        [what @ (helper::INSTALL | helper::REMOVE | replace::PUT | replace::BACK | replace::LEAVE)] => {
            let r = match *what {
                helper::INSTALL => helper::install(),
                helper::REMOVE => helper::remove(),
                replace::PUT => replace::put(),
                replace::BACK => replace::back(),
                _ => replace::leave(),
            };
            // Lo apunta quien lo pidió, que no tiene permisos de administrador.
            if let Err(e) = r {
                std::process::exit(e.raw_os_error().unwrap_or(1));
            }
        }
        // Sin órdenes lo abre el usuario, o Windows al iniciar la sesión.
        [] if guard::hand_over() => {
            // Una sola pregunta cada vez.
            let _ = helper::offer() || replace::offer() || openers::offer();
        }
        _ => std::process::exit(app::run()),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Tessera solo funciona en Windows 11.");
    std::process::exit(1);
}
