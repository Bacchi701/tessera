use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use tessera_core::config::{DEFAULT, MAX_BYTES};

fn base(var: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(std::env::temp_dir, PathBuf::from).join("Tessera")
}

/// Carpeta de configuración. `TESSERA_CONFIG_DIR` permite usar otra en pruebas.
pub fn config_dir() -> PathBuf {
    std::env::var_os("TESSERA_CONFIG_DIR").map_or_else(|| base("APPDATA"), PathBuf::from)
}

pub fn config() -> PathBuf {
    config_dir().join("tessera.toml")
}

pub fn state_dir() -> PathBuf {
    std::env::var_os("TESSERA_STATE_DIR").map_or_else(|| base("LOCALAPPDATA"), PathBuf::from)
}

/// Abierto desde el zip, Windows lo deja en una carpeta que después borra.
pub fn is_temporary(exe: &Path) -> bool {
    let real = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
    real(exe.to_path_buf()).starts_with(real(std::env::temp_dir()))
}

/// Huellas de las configuraciones de serie anteriores. Quien nunca tocó la suya
/// recibe la nueva; una modificada se respeta tal cual.
const OLD_DEFAULTS: &[(&str, u64)] =
    &[("0.1", 0xd162_d6bc_9653_49d6), ("0.2", 0x0c58_3feb_2a5d_2917), ("0.3", 0xde25_6359_fb7a_940a)];

/// El botón de los iconos ocultos de la 0.2, que devolvía la barra de Windows.
const ARROW: &str = r#"icon = "up", size = 12, color = "$tenue", width = 28, on_click = "toggle taskbar""#;

pub fn fingerprint(text: &str) -> u64 {
    let bytes = text.bytes().filter(|b| *b != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn renew(file: &Path) -> std::io::Result<()> {
    let Ok(text) = read_config(file) else { return Ok(()) };
    let mark = fingerprint(&text);
    let copy = |version: &str| file.with_file_name(format!("tessera-{version}.toml"));
    if let Some((version, _)) = OLD_DEFAULTS.iter().find(|(_, h)| *h == mark) {
        std::fs::copy(file, copy(version))?;
        write_atomic(file, DEFAULT.as_bytes())?;
        crate::log::line(&format!("configuración de serie {version} renovada"));
    } else if text.contains(ARROW) && !copy("0.2").exists() {
        // Una sola vez: con la copia hecha, lo que haya es lo que el usuario quiere.
        std::fs::copy(file, copy("0.2"))?;
        write_atomic(file, text.replace(ARROW, &ARROW.replace("taskbar", "tray")).as_bytes())?;
        crate::log::line("la flecha de la barra abre ahora el panel de iconos");
    }
    Ok(())
}

pub fn ensure() -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir())?;
    std::fs::create_dir_all(state_dir())?;
    let file = config();
    if !file.exists() {
        return std::fs::write(file, DEFAULT);
    }
    renew(&file)
}

pub fn read_config(path: &Path) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("no se pudo leer {}: {e}", path.display());
    if std::fs::metadata(path).map_err(fail)?.len() > MAX_BYTES {
        return Err(format!("{} es demasiado grande", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(fail)?;
    // El Bloc de notas puede guardar con marca de orden de bytes.
    Ok(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))
}

/// Escribe en un temporal y lo renombra, para no dejar nunca un archivo a medias.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Algo guardado en la carpeta de estado, si está y se entiende.
pub fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(state_dir().join(name)).ok()?).ok()
}

pub fn save(name: &str, value: &impl Serialize) -> Result<(), String> {
    let data = serde_json::to_vec(value).map_err(std::io::Error::from);
    let done = data.and_then(|b| write_atomic(&state_dir().join(name), &b));
    done.map_err(|e| format!("no se pudo guardar {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renueva_solo_lo_que_nadie_toco() {
        let dir = std::env::temp_dir().join(format!("tessera-rutas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tessera.toml");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let v2 = include_str!("../tests/datos/tessera-0.2.toml").replace('\r', "");
        let v1 = include_str!("../tests/datos/tessera-0.1.toml");
        let v3 = include_str!("../tests/datos/tessera-0.3.toml");
        for (version, old) in [("0.1", v1), ("0.2", &v2), ("0.3", v3)] {
            let old = old.replace('\r', "").replace('\n', "\r\n");
            std::fs::write(&file, &old).unwrap();
            renew(&file).unwrap();
            assert_eq!(read("tessera.toml"), DEFAULT);
            assert_eq!(read(&format!("tessera-{version}.toml")), old);
        }
        std::fs::remove_file(dir.join("tessera-0.2.toml")).unwrap();

        // De una retocada solo cambia la flecha, y solo la primera vez.
        let mine = format!("{v2}\n# mío");
        let new = mine.replace("width = 28, on_click = \"toggle taskbar\"", "width = 28, on_click = \"toggle tray\"");
        assert_ne!(mine, new);
        std::fs::write(&file, &mine).unwrap();
        renew(&file).unwrap();
        assert_eq!((read("tessera.toml"), read("tessera-0.2.toml")), (new, mine.clone()));
        std::fs::write(&file, &mine).unwrap();
        renew(&file).unwrap();
        assert_eq!(read("tessera.toml"), mine);
        let _ = std::fs::remove_dir_all(dir);
    }
}
