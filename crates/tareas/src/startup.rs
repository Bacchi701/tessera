//! Los programas que se abren con la sesión. Se apagan con el mismo interruptor que
//! Configuración y el Administrador de tareas de Windows.

use std::path::PathBuf;
use tessera_app::win::wide;
use tessera_core::startup::{Approved, approve, approved};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, PCWSTR, PWSTR};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// De dónde sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    User,
    UserFolder,
    Machine,
    Machine32,
    MachineFolder,
}

impl Place {
    /// Solo los del usuario: los demás los cambia un administrador.
    pub fn is_own(self) -> bool {
        matches!(self, Place::User | Place::UserFolder)
    }
    fn root(self) -> HKEY {
        if self.is_own() { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE }
    }
    fn approved(self) -> String {
        let last = match self {
            Place::User | Place::Machine => "Run",
            Place::Machine32 => "Run32",
            Place::UserFolder | Place::MachineFolder => "StartupFolder",
        };
        format!(r"{APPROVED}\{last}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub place: Place,
    pub name: String,
    pub command: String,
    pub state: Approved,
}

pub fn all() -> Vec<Entry> {
    let mut out = vec![];
    for (place, key) in [(Place::User, RUN), (Place::Machine, RUN), (Place::Machine32, RUN32)] {
        for (name, command) in texts(place.root(), key) {
            out.push(Entry { state: state(place, &name), place, name, command });
        }
    }
    for (place, id) in [(Place::UserFolder, &FOLDERID_Startup), (Place::MachineFolder, &FOLDERID_CommonStartup)] {
        for f in folder(id).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("desktop.ini") {
                let command = f.path().display().to_string();
                out.push(Entry { state: state(place, &name), place, name, command });
            }
        }
    }
    out.sort_by_key(|e| (!e.place.is_own(), e.name.to_lowercase()));
    out
}

pub fn switch(e: &Entry, on: bool) -> Result<(), String> {
    if !e.place.is_own() || e.state.fixed {
        return Err("ese no se puede cambiar desde aquí".into());
    }
    let now = unsafe { GetSystemTimeAsFileTime() };
    let v = approve(on, (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64);
    let (key, name) = (wide(&e.place.approved()), wide(&e.name));
    let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
    let r = unsafe { RegSetKeyValueW(e.place.root(), key, name, REG_BINARY.0, Some(v.as_ptr() as _), v.len() as u32) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(r.to_hresult().message()) }
}

fn state(place: Place, name: &str) -> Approved {
    let (key, name) = (wide(&place.approved()), wide(name));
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
        let approved = wide(&Place::User.approved());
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
