//! Control de Tessera desde la terminal.

#[cfg(not(windows))]
fn main() {
    eprintln!("Tessera solo funciona en Windows 11.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    std::process::exit(cli::run());
}

#[cfg(windows)]
mod cli {
    use tessera_app::{autostart, ipc, paths, recovery, tweaks};
    use tessera_core::config::Settings;

    const HELP: &str = "\
Uso: tesserac <orden>

  <comando>            Cualquier comando de atajo: focus left, workspace 3, layout next…
  query state          Ventanas, escritorios y monitores en JSON
  query stats          Consumo y actividad en JSON
  check [archivo]      Valida la configuración sin aplicarla
  config               Muestra la ruta de la configuración
  autostart on|off     Iniciar con Windows
  restore              Cierra Tessera y deja Windows como estaba
";

    pub fn run() -> i32 {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let result = match words.as_slice() {
            [] | ["help" | "-h" | "--help"] => {
                print!("{HELP}");
                Ok(())
            }
            ["--version" | "-V"] => {
                println!("tessera {}", env!("CARGO_PKG_VERSION"));
                Ok(())
            }
            ["config"] => {
                println!("{}", paths::config().display());
                Ok(())
            }
            ["check", rest @ ..] => {
                let path = rest.first().map_or_else(paths::config, std::path::PathBuf::from);
                paths::read_config(&path)
                    .and_then(|t| Settings::parse(&t))
                    .map(|_| println!("La configuración es válida."))
            }
            ["autostart", v @ ("on" | "off")] => autostart::set(*v == "on"),
            ["restore"] => restore(),
            _ => send(&args.join(" ")),
        };
        match result {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    }

    fn send(line: &str) -> Result<(), String> {
        let reply = ipc::request(line)?;
        if let Some(e) = reply.get("error").and_then(|e| e.as_str()) {
            return Err(e.to_string());
        }
        if let Some(d) = reply.get("data") {
            println!("{}", serde_json::to_string_pretty(d).unwrap_or_default());
        }
        Ok(())
    }

    fn restore() -> Result<(), String> {
        if ipc::request("quit").is_ok() {
            // Se espera a que devuelva las ventanas por sí mismo.
            for _ in 0..50 {
                if !ipc::available() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        recovery::rescue_from_disk();
        tweaks::revert_all()?;
        autostart::set(false)?;
        println!("Listo. Windows quedó como estaba antes de Tessera.");
        Ok(())
    }
}
