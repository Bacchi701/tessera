//! Cuánto se usa cada programa, según lo que Windows apunta para su propio inicio
//! (UserAssist). Se lee del registro del usuario; no se guarda ni sale de aquí.

use crate::win::wide;
use std::collections::HashMap;
use tessera_core::catalog::{rot13, usage};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::core::{PCWSTR, PWSTR};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
/// Programas abiertos y accesos directos usados.
const LISTS: [&str; 2] = ["{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}", "{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}"];

#[derive(Default)]
pub struct Usage {
    ids: HashMap<String, f32>,
    /// Por el nombre del acceso directo.
    links: HashMap<String, f32>,
}

impl Usage {
    pub fn read() -> Self {
        let now = unsafe { GetSystemTimeAsFileTime() };
        let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
        let mut all = Self::default();
        for list in LISTS {
            each(&format!(r"{KEY}\{list}\Count"), |name, data| {
                let Some(n) = usage(data, now) else { return };
                let name = rot13(name).to_lowercase();
                match name.strip_suffix(".lnk") {
                    Some(link) => all.links.insert(link.rsplit('\\').next().unwrap_or_default().into(), n),
                    None => all.ids.insert(name, n),
                };
            });
        }
        all
    }

    /// Lo mismo puede estar apuntado por su identificador y por su acceso directo.
    pub fn of(&self, id: &str, name: &str) -> f32 {
        let n = |list: &HashMap<String, f32>, key: &str| list.get(&key.to_lowercase()).copied().unwrap_or(0.0);
        n(&self.ids, id).max(n(&self.links, name))
    }
}

/// Recorre los valores de una clave del usuario.
fn each(key: &str, mut see: impl FnMut(&str, &[u8])) {
    let mut open = HKEY::default();
    let path = wide(key);
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), None, KEY_READ, &mut open) } != ERROR_SUCCESS {
        return;
    }
    let (mut name, mut data) = ([0u16; 1024], [0u8; 256]);
    for i in 0..8192 {
        let (mut n, mut m) = (name.len() as u32, data.len() as u32);
        let (to, into) = (Some(PWSTR(name.as_mut_ptr())), Some(data.as_mut_ptr()));
        match unsafe { RegEnumValueW(open, i, to, &mut n, None, None, into, Some(&mut m)) } {
            ERROR_SUCCESS => see(&String::from_utf16_lossy(&name[..n as usize]), &data[..m as usize]),
            // Un nombre o un dato fuera de lo normal: se salta.
            ERROR_MORE_DATA => {}
            _ => break,
        }
    }
    let _ = unsafe { RegCloseKey(open) };
}
