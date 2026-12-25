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

/// Huellas de las configuraciones de serie anteriores. Quien nunca tocó la suya
/// recibe la nueva; una modificada se respeta tal cual.
const OLD_DEFAULTS: &[(&str, u64)] = &[("0.1", 0xd162_d6bc_9653_49d6)];

fn fingerprint(text: &str) -> u64 {
    let bytes = text.bytes().filter(|b| *b != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn renew(file: &Path) -> std::io::Result<()> {
    let Ok(text) = read_config(file) else { return Ok(()) };
    let mark = fingerprint(&text);
    if let Some((version, _)) = OLD_DEFAULTS.iter().find(|(_, h)| *h == mark) {
        std::fs::copy(file, file.with_file_name(format!("tessera-{version}.toml")))?;
        write_atomic(file, DEFAULT.as_bytes())?;
        crate::log::line(&format!("configuración de serie {version} renovada"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renueva_solo_lo_que_nadie_toco() {
        let dir = std::env::temp_dir().join(format!("tessera-rutas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tessera.toml");
        let old = include_str!("../tests/datos/tessera-0.1.toml");
        std::fs::write(&file, old.replace('\n', "\r\n")).unwrap();
        renew(&file).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), DEFAULT);
        assert!(dir.join("tessera-0.1.toml").is_file());
        std::fs::write(&file, format!("{old}\n# mío")).unwrap();
        renew(&file).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().ends_with("# mío"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
