//! Los programas que se abren con la sesión. Se apagan con el mismo interruptor que
//! Configuración y el Administrador de tareas de Windows.

use crate::history;
use std::path::PathBuf;
use std::time::SystemTime;
use tessera_app::index::Index;
use tessera_app::win::wide;
use tessera_core::startup::{Approved, approve, approved, declares, maker, set_task, task};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, PCWSTR, PWSTR, w};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
/// Lo de las aplicaciones de la Tienda: una clave por aplicación y, dentro, una por cada tarea.
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

/// De dónde sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    User,
    UserFolder,
    Store,
    Machine,
    Machine32,
    MachineFolder,
}

impl Place {
    /// Solo los del usuario: los demás los cambia un administrador.
    pub fn is_own(self) -> bool {
        matches!(self, Place::User | Place::UserFolder | Place::Store)
    }
    fn root(self) -> HKEY {
        if self.is_own() { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE }
    }
    /// Dónde está su interruptor. Las de la Tienda llevan el suyo en su propia clave.
    fn approved(self) -> Option<String> {
        let last = match self {
            Place::User | Place::Machine => "Run",
            Place::Machine32 => "Run32",
            Place::UserFolder | Place::MachineFolder => "StartupFolder",
            Place::Store => return None,
        };
        Some(format!(r"{APPROVED}\{last}"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub place: Place,
    pub name: String,
    /// Dónde está su interruptor: el nombre de su valor o, si es de la Tienda, su clave en `STORE`.
    key: String,
    /// Lo que ejecuta. De una aplicación de la Tienda, quién la hace.
    pub command: String,
    pub state: Approved,
}

pub fn all() -> Vec<Entry> {
    let mut out = vec![];
    for (place, key) in [(Place::User, RUN), (Place::Machine, RUN), (Place::Machine32, RUN32)] {
        for (name, command) in texts(place.root(), key) {
            out.push(Entry { state: state(place, &name), place, key: name.clone(), name, command });
        }
    }
    for (place, id) in [(Place::UserFolder, &FOLDERID_Startup), (Place::MachineFolder, &FOLDERID_CommonStartup)] {
        for f in folder(id).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("desktop.ini") {
                let command = f.path().display().to_string();
                out.push(Entry { state: state(place, &name), place, key: name.clone(), name, command });
            }
        }
    }
    out.extend(store());
    out.sort_by_key(|e| (!e.place.is_own(), e.name.to_lowercase()));
    out
}

/// Las aplicaciones de la Tienda que se pueden abrir con la sesión.
fn store() -> Vec<Entry> {
    let mut out = vec![];
    let mut index = None;
    for family in keys(HKEY_CURRENT_USER, STORE) {
        let of = |t: String| Some((number(&format!(r"{STORE}\{family}\{t}"), w!("State"))?, t));
        let mut all: Vec<_> =
            keys(HKEY_CURRENT_USER, &format!(r"{STORE}\{family}")).into_iter().filter_map(of).collect();
        if all.is_empty() {
            continue;
        }
        let manifests = manifests(&family);
        all.retain(|(_, t)| manifests.iter().any(|m| m.as_ref().is_none_or(|m| declares(m, t))));
        if all.is_empty() {
            continue;
        }
        // El de la aplicación entre quienes la programan, por si no dice otro.
        let own = || family.split('_').next().unwrap_or(&family).to_string();
        let command = manifests.iter().flatten().find_map(|m| maker(m)).unwrap_or_else(own);
        let index = index.get_or_insert_with(Index::load).as_ref();
        let name = Some(history::package(&family, index).0).filter(|n| !n.is_empty()).unwrap_or_else(own);
        for (state, t) in all {
            let (name, command, key) = (name.clone(), command.clone(), format!(r"{family}\{t}"));
            out.push(Entry { place: Place::Store, name, key, command, state: task(state) });
        }
    }
    out
}

/// Los manifiestos de lo que hay instalado de una aplicación, o nada en el sitio de los que no se
/// puedan leer.
fn manifests(family: &str) -> Vec<Option<String>> {
    let family = wide(family);
    let family = PCWSTR(family.as_ptr());
    let (mut n, mut size) = (0, 0);
    unsafe {
        let _ = GetPackagesByPackageFamily(family, &mut n, None, &mut size, None);
        let (mut names, mut text) = (vec![PWSTR::null(); n as usize], vec![0u16; size as usize]);
        let (to, letters) = (Some(names.as_mut_ptr()), Some(PWSTR(text.as_mut_ptr())));
        if n == 0 || GetPackagesByPackageFamily(family, &mut n, to, &mut size, letters) != ERROR_SUCCESS {
            return vec![];
        }
        let read = |full: &PWSTR| {
            let mut path = vec![0u16; 32768];
            let mut len = path.len() as u32;
            let r = GetPackagePathByFullName(PCWSTR(full.0), &mut len, Some(PWSTR(path.as_mut_ptr())));
            let path =
                (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&path[..len.saturating_sub(1) as usize]))?;
            std::fs::read_to_string(PathBuf::from(path).join("AppxManifest.xml")).ok()
        };
        names.iter().take(n as usize).map(read).collect()
    }
}

pub fn switch(e: &Entry, on: bool) -> Result<(), String> {
    if !e.place.is_own() || e.state.fixed {
        return Err("ese no se puede cambiar desde aquí".into());
    }
    let Some(key) = e.place.approved() else { return switch_task(&e.key, on) };
    let now = unsafe { GetSystemTimeAsFileTime() };
    let v = approve(on, (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64);
    let (key, name) = (wide(&key), wide(&e.key));
    let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
    let r = unsafe { RegSetKeyValueW(e.place.root(), key, name, REG_BINARY.0, Some(v.as_ptr() as _), v.len() as u32) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(r.to_hresult().message()) }
}

/// Deja lo mismo que Configuración: cuándo se apagó, o que alguien la encendió, y sin el aviso que
/// Windows guarda para la primera vez.
fn switch_task(which: &str, on: bool) -> Result<(), String> {
    let key = format!(r"{STORE}\{which}");
    // La lista puede tener un rato: escribir crearía la clave de una que ya no está.
    match number(&key, w!("State")).map(task) {
        None => return Err("esa aplicación ya no está".into()),
        Some(s) if s.fixed => return Err("ese no se puede cambiar desde aquí".into()),
        _ => {}
    }
    let key = wide(&key);
    let key = PCWSTR(key.as_ptr());
    let set = |name: PCWSTR, kind: REG_VALUE_TYPE, v: &[u8]| unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, name, kind.0, Some(v.as_ptr() as _), v.len() as u32)
    };
    let _ = if on {
        set(w!("UserEnabledStartupOnce"), REG_DWORD, &1u32.to_le_bytes())
    } else {
        let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
        set(w!("LastDisabledTime"), REG_QWORD, &now.to_le_bytes())
    };
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("ShowNotification")) };
    let r = set(w!("State"), REG_DWORD, &set_task(on).to_le_bytes());
    if r == ERROR_SUCCESS { Ok(()) } else { Err(r.to_hresult().message()) }
}

fn state(place: Place, name: &str) -> Approved {
    let (key, name) = (wide(&place.approved().unwrap_or_default()), wide(name));
    let (mut v, mut n) = ([0u8; 32], 32u32);
    let r = unsafe {
        let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
        RegGetValueW(place.root(), key, name, RRF_RT_REG_BINARY, None, Some(v.as_mut_ptr() as _), Some(&mut n))
    };
    match r {
        ERROR_SUCCESS => approved(Some(&v[..(n as usize).min(v.len())])),
        ERROR_FILE_NOT_FOUND => approved(None),
        // Hay algo que no se entiende.
        _ => Approved { on: true, fixed: true },
    }
}

fn number(key: &str, name: PCWSTR) -> Option<u32> {
    let (key, mut v, mut n) = (wide(key), 0u32, 4u32);
    let to = Some((&raw mut v).cast());
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), name, RRF_RT_REG_DWORD, None, to, Some(&mut n))
    };
    (r == ERROR_SUCCESS).then_some(v)
}

/// Las claves que hay dentro de una.
fn keys(root: HKEY, key: &str) -> Vec<String> {
    let mut out = vec![];
    let key = wide(key);
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(key.as_ptr()), None, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            // Una clave no se puede llamar con más letras.
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            let to = Some(PWSTR(name.as_mut_ptr()));
            if RegEnumKeyExW(h, i, to, &mut n, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(h);
    }
    out
}

/// Los valores de texto de una clave.
fn texts(root: HKEY, key: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let key = wide(key);
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(key.as_ptr()), None, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        for i in 0..1024 {
            let mut name = [0u16; 512];
            let (mut n, mut kind) = (name.len() as u32, 0u32);
            let mut data = vec![0u16; 4096];
            let mut size = (data.len() * 2) as u32;
            let to = Some(data.as_mut_ptr() as *mut u8);
            let r =
                RegEnumValueW(h, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, Some(&mut kind), to, Some(&mut size));
            if r == ERROR_NO_MORE_ITEMS {
                break;
            }
            if r != ERROR_SUCCESS || ![REG_SZ.0, REG_EXPAND_SZ.0].contains(&kind) {
                continue;
            }
            let text = &data[..(size as usize / 2).min(data.len())];
            let text = String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default());
            if !text.trim().is_empty() {
                out.push((String::from_utf16_lossy(&name[..n as usize]), text));
            }
        }
        let _ = RegCloseKey(h);
    }
    out
}

fn folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let out = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as _));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_apaga_y_se_enciende() {
        let name = format!("TesseraPrueba-{}", std::process::id());
        let (run, key) = (wide(RUN), wide(&name));
        let (run, key) = (PCWSTR(run.as_ptr()), PCWSTR(key.as_ptr()));
        let v = wide(r"C:\no\existe.exe");
        let r = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, run, key, REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2)
        };
        assert_eq!(r, ERROR_SUCCESS);
        let find = || all().into_iter().find(|e| e.name == name).unwrap();
        let first = find();
        switch(&first, false).unwrap();
        let off = find();
        switch(&off, true).unwrap();
        let on = find();
        let approved = wide(&Place::User.approved().unwrap());
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, run, key);
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(approved.as_ptr()), key);
        }
        assert_eq!((first.state.on, off.state.on, on.state.on), (true, false, true));
        assert_eq!(first.command, r"C:\no\existe.exe");
        let machine = Entry { place: Place::Machine, ..first };
        assert!(switch(&machine, false).is_err());
    }
}
