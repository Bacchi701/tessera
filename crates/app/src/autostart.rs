use crate::paths;
use crate::win::wide;
use tessera_core::startup;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;
use windows::core::w;

const RUN: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Donde Windows guarda lo que se apaga en su Administrador de tareas o en Configuración.
const APPROVED: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

/// Registra el inicio con la sesión, solo para el usuario actual.
pub fn set(on: bool) -> Result<(), String> {
    let r = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("tessera.exe");
        if !exe.exists() {
            return Err(format!("no se encontró {}", exe.display()));
        }
        if paths::is_temporary(&exe) {
            return Err("extrae antes Tessera en una carpeta fija".into());
        }
        // Entre comillas: sin ellas una ruta con espacios podría lanzar otro programa.
        let v = wide(&format!("\"{}\"", exe.display()));
        unsafe {
            // Si se había apagado desde Windows, no arrancaría aunque estuviera apuntado.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, w!("Tessera"));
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
    let (mut v, mut n) = ([0u8; 16], 16u32);
    unsafe {
        let here = RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Tessera"), RRF_RT_REG_SZ, None, None, None);
        let to = Some(v.as_mut_ptr() as _);
        let kept = RegGetValueW(HKEY_CURRENT_USER, APPROVED, w!("Tessera"), RRF_RT_REG_BINARY, None, to, Some(&mut n));
        let kept = (kept == ERROR_SUCCESS).then(|| &v[..(n as usize).min(v.len())]);
        here == ERROR_SUCCESS && startup::approved(kept).on
    }
}
