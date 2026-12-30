//! Ajustes de Windows del usuario actual. Lista cerrada: la configuración no
//! puede escribir en claves arbitrarias del registro.

use crate::win::wide;
use crate::{autostart, folders, guard, log, openers, recovery};
use tessera_core::config::{System, TaskbarAlign};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const THEMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
pub const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const WALLPAPER: &str = "wallpaper";

const VALUES: [(&str, &str); 7] = [
    (THEMES, "AppsUseLightTheme"),
    (THEMES, "SystemUsesLightTheme"),
    (THEMES, "EnableTransparency"),
    (ADVANCED, "TaskbarAl"),
    (ADVANCED, "HideFileExt"),
    (ADVANCED, "Hidden"),
    (ADVANCED, "ShowSecondsInSystemClock"),
];

fn desired(s: &System, name: &str) -> Option<u32> {
    match name {
        "AppsUseLightTheme" | "SystemUsesLightTheme" => s.dark_mode.map(|d| !d as u32),
        "EnableTransparency" => s.transparency.map(u32::from),
        "TaskbarAl" => s.taskbar_align.map(|a| (a == TaskbarAlign::Center) as u32),
        "HideFileExt" => s.show_extensions.map(|v| !v as u32),
        "Hidden" => s.show_hidden_files.map(|v| if v { 1 } else { 2 }),
        "ShowSecondsInSystemClock" => s.clock_seconds.map(u32::from),
        _ => None,
    }
}

pub fn read(key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(wide(key).as_ptr()),
            PCWSTR(wide(name).as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        )
    };
    (r == ERROR_SUCCESS).then_some(v)
}

fn write(key: &str, name: &str, v: Option<u32>) -> Result<(), String> {
    let (k, n) = (wide(key), wide(name));
    let r = unsafe {
        match v {
            Some(v) => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                PCWSTR(n.as_ptr()),
                REG_DWORD.0,
                Some(&v as *const u32 as _),
                4,
            ),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())),
        }
    };
    if r == ERROR_SUCCESS || (v.is_none() && r == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("{name}: {}", r.to_hresult().message()))
    }
}

pub fn is_dark() -> bool {
    read(THEMES, "AppsUseLightTheme") == Some(0)
}

/// Windows deja que las ventanas sean translúcidas («Efectos de transparencia»).
pub fn is_transparent() -> bool {
    read(THEMES, "EnableTransparency") != Some(0)
}

/// Cambio pedido con un clic. Como en la Configuración de Windows, es definitivo:
/// no se anota para deshacerlo.
pub fn set_dark(on: bool) -> Result<(), String> {
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        write(THEMES, name, Some(!on as u32))?;
    }
    broadcast();
    Ok(())
}

/// Lo mismo con los efectos de transparencia.
pub fn set_transparent(on: bool) -> Result<(), String> {
    write(THEMES, "EnableTransparency", Some(on as u32))?;
    broadcast();
    Ok(())
}

/// Aplica lo pedido y devuelve a su valor original lo que ya no se pide.
pub fn apply(s: &System) -> Result<(), String> {
    // Dos recargas seguidas no deben mezclarse.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock();
    let mut changed = false;
    let mut errors = vec![];
    for (key, name) in VALUES {
        let saved = recovery::get(|st| st.tweaks.get(name).cloned());
        let current = read(key, name);
        let target = match (desired(s, name), &saved) {
            (Some(v), _) => Some(v),
            (None, Some(old)) => old.as_ref().and_then(|v| v.parse().ok()),
            (None, None) => continue,
        };
        if desired(s, name).is_some() && saved.is_none() {
            // Primero se guarda el original; sin copia no se toca nada.
            let old = current.map(|v| v.to_string());
            if let Err(e) = recovery::update(|st| st.tweaks.insert(name.into(), old)) {
                errors.push(format!("{name}: {e}"));
                continue;
            }
        }
        if current != target {
            match write(key, name, target) {
                Ok(()) => changed = true,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            }
        }
        if desired(s, name).is_none() {
            let _ = recovery::update(|st| st.tweaks.remove(name));
        }
    }
    if changed {
        broadcast();
    }
    if let Err(e) = wallpaper(s.wallpaper.as_deref()) {
        errors.push(e);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

/// Quita todo lo que Tessera dejó en Windows: sus ajustes, el inicio con la sesión, su sitio
/// entre los programas que abren archivos y la tarea programada.
pub fn revert_all() -> Result<(), String> {
    let all =
        [apply(&System::default()), autostart::set(false), openers::leave(), folders::leave(), guard::remove_task()];
    let errors: Vec<String> = all.into_iter().filter_map(Result::err).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

fn current_wallpaper() -> String {
    let mut buf = [0u16; 1024];
    let r = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    if r.is_ok() { String::from_utf16_lossy(&buf[..n]) } else { String::new() }
}

fn wallpaper(wanted: Option<&str>) -> Result<(), String> {
    let saved = recovery::get(|s| s.tweaks.get(WALLPAPER).cloned());
    let target = match (wanted, &saved) {
        (Some(w), _) => {
            if !std::path::Path::new(w).is_file() {
                return Err(format!("wallpaper: no existe {w}"));
            }
            w.to_string()
        }
        (None, Some(old)) => old.clone().unwrap_or_default(),
        (None, None) => return Ok(()),
    };
    let current = current_wallpaper();
    if wanted.is_some() && saved.is_none() {
        recovery::update(|s| s.tweaks.insert(WALLPAPER.into(), Some(current.clone()))).map_err(|e| e.to_string())?;
    }
    if !current.eq_ignore_ascii_case(&target) {
        let mut path = wide(&target);
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(path.as_mut_ptr() as _),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        }
        .map_err(|e| format!("wallpaper: {}", e.message()))?;
    }
    if wanted.is_none() {
        let _ = recovery::update(|s| s.tweaks.remove(WALLPAPER));
    }
    Ok(())
}

fn broadcast() {
    unsafe {
        for area in [w!("ImmersiveColorSet"), w!("TraySettings")] {
            // Con límite de tiempo: una ventana colgada no debe bloquear Tessera.
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(area.0 as isize),
                SMTO_ABORTIFHUNG,
                100,
                None,
            );
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    log::line("ajustes de Windows aplicados");
}
