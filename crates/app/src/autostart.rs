use crate::win::wide;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;
use windows::core::w;

const RUN: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Registra el inicio con la sesión, solo para el usuario actual.
pub fn set(on: bool) -> Result<(), String> {
    let r = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("tessera.exe");
        if !exe.exists() {
            return Err(format!("no se encontró {}", exe.display()));
        }
        // Abierto desde el zip, Windows lo deja en una carpeta que después borra.
        let real = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
        if real(exe.clone()).starts_with(real(std::env::temp_dir())) {
            return Err("extrae antes Tessera en una carpeta fija".into());
        }
        // Entre comillas: sin ellas una ruta con espacios podría lanzar otro programa.
        let v = wide(&format!("\"{}\"", exe.display()));
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Tessera"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2)
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Tessera")) }
    };
    if r == ERROR_SUCCESS || (!on && r == ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err(r.to_hresult().message()) }
}

/// Si Tessera ya arranca con Windows, que lo haga esta copia: es la última que se abrió.
pub fn follow() -> Result<(), String> {
    if enabled() { set(true) } else { Ok(()) }
}

pub fn enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Tessera"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}
