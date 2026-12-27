//! Los discos del equipo: cómo se llaman y cuánto tienen ocupado.

use std::path::{Component, Path, Prefix};
use tessera_core::disk_view::Disk;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::core::HSTRING;

/// Los de dentro y los que se quitan y se ponen. Uno dormido puede tardar segundos en contestar.
pub fn all() -> Vec<Disk> {
    // Sin esto, por un lector de tarjetas vacío Windows podría pedir que se meta una.
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
    let there = unsafe { GetLogicalDrives() };
    ('A'..='Z').enumerate().filter(|(i, _)| there >> i & 1 != 0).filter_map(|(_, letter)| one(letter)).collect()
}

/// Sin nombre si no se le ha puesto ninguno.
pub fn one(letter: char) -> Option<Disk> {
    let root = HSTRING::from(format!(r"{letter}:\"));
    let (mut total, mut free, mut name) = (0, 0, [0; 261]);
    unsafe {
        if !matches!(GetDriveTypeW(&root), DRIVE_FIXED | DRIVE_REMOVABLE) {
            return None;
        }
        GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)).ok()?;
        let _ = GetVolumeInformationW(&root, Some(&mut name), None, None, None, None);
    }
    let long = name.iter().position(|c| *c == 0).unwrap_or(0);
    let name = String::from_utf16_lossy(&name[..long]);
    Some(Disk { letter, name, used: total.saturating_sub(free), total })
}

/// Qué disco es, si la ruta es la de uno entero.
pub fn letter(root: &Path) -> Option<char> {
    let mut parts = root.components();
    let (Some(Component::Prefix(p)), Some(Component::RootDir), None) = (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    match p.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => Some(l.to_ascii_uppercase() as char),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_de_windows_esta_entre_los_del_equipo() {
        let own = tessera_app::win::windows_dir().to_string_lossy().chars().next().unwrap();
        let all = all();
        let d = all.iter().find(|d| d.letter == own).unwrap();
        assert!(d.used > 0 && d.used <= d.total, "{all:?}");
        assert_eq!(one(own).unwrap().total, d.total);
        assert!(all.is_sorted_by_key(|d| d.letter));
    }

    #[test]
    fn se_sabe_cuando_es_uno_entero() {
        for (path, letter) in [
            (r"C:\", Some('C')),
            (r"d:\", Some('D')),
            (r"\\?\E:\", Some('E')),
            (r"C:\Windows", None),
            ("C:", None),
            (r"\\equipo\fotos", None),
            (r"fotos", None),
        ] {
            assert_eq!(super::letter(Path::new(path)), letter, "{path}");
        }
    }
}
