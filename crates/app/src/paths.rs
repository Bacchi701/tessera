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

pub fn ensure() -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir())?;
    std::fs::create_dir_all(state_dir())?;
    let file = config();
    if !file.exists() {
        std::fs::write(file, DEFAULT)?;
    }
    Ok(())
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
