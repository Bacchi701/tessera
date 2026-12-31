//! Las unidades del equipo: cómo se llaman y cuánto tienen ocupado.
//!
//! A cada una se le pregunta en su hilo: un disco dormido o una carpeta de la red pueden tardar mucho en
//! contestar, y las demás no tienen por qué esperar.

use crate::names::lock;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tessera_app::win;
use tessera_core::album::Disk;
use tessera_core::browse::Drive;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::WindowsProgramming::*;
use windows::core::{HSTRING, Owned};

/// Lo que se espera a que contesten todas antes de contar las que haya.
const FIRST: Duration = Duration::from_millis(150);

/// Una unidad, con lo que se sabe de ella.
struct Known {
    kind: u32,
    /// Nada si es un lector sin tarjeta.
    drive: Option<Drive>,
    /// Se le ha preguntado y aún no ha contestado.
    busy: bool,
}

#[derive(Default)]
struct State {
    all: BTreeMap<char, Known>,
    /// Ya se han contado: lo que llegue después se cuenta aparte.
    late: bool,
    told: Option<Vec<Drive>>,
}

#[derive(Default)]
pub struct Drives {
    state: Mutex<State>,
    done: Condvar,
}

impl Drives {
    /// Vuelve a mirar cuáles hay, y las cuenta si ha cambiado algo. Las que tarden se cuentan al contestar.
    pub fn look(self: &Arc<Self>, spanish: bool, say: impl Fn(Vec<Drive>) + Clone + Send + 'static) {
        let own = self.clone();
        std::thread::spawn(move || {
            let there = letters();
            let mut s = lock(&own.state);
            s.late = false;
            s.all.retain(|letter, k| there.contains(&(*letter, k.kind)));
            for (letter, kind) in there {
                let known = s.all.entry(letter).or_insert_with(|| {
                    // Un lector vacío no se enseña, y hasta que conteste no se sabe.
                    let drive = (kind != DRIVE_REMOVABLE).then(|| plain(letter, kind, spanish));
                    Known { kind, drive, busy: false }
                });
                if !std::mem::replace(&mut known.busy, true) {
                    let (own, say) = (own.clone(), say.clone());
                    std::thread::spawn(move || own.ask(letter, kind, spanish, say));
                }
            }
            let is_busy = |s: &mut State| s.all.values().any(|k| k.busy);
            let (mut s, _) = own.done.wait_timeout_while(s, FIRST, is_busy).unwrap_or_else(|e| e.into_inner());
            s.late = true;
            own.tell(&mut s, &say);
        });
    }

    fn ask(&self, letter: char, kind: u32, spanish: bool, say: impl Fn(Vec<Drive>)) {
        let drive = one(letter, kind, spanish);
        let mut s = lock(&self.state);
        if let Some(k) = s.all.get_mut(&letter) {
            (k.drive, k.busy) = (drive, false);
        }
        self.done.notify_all();
        if s.late {
            self.tell(&mut s, &say);
        }
    }

    fn tell(&self, s: &mut State, say: &impl Fn(Vec<Drive>)) {
        let all: Vec<_> = s.all.values().filter_map(|k| k.drive.clone()).collect();
        if s.told.as_ref() != Some(&all) {
            s.told = Some(all.clone());
            say(all);
        }
    }
}

fn root(letter: char) -> String {
    format!(r"{letter}:\")
}

/// Las letras que hay, y de qué es cada una.
fn letters() -> Vec<(char, u32)> {
    let there = unsafe { GetLogicalDrives() };
    let all = ('A'..='Z').enumerate().filter(|(i, _)| there >> i & 1 != 0);
    let kind = |letter| unsafe { GetDriveTypeW(&HSTRING::from(root(letter))) };
    all.map(|(_, l)| (l, kind(l))).filter(|(_, k)| ![DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR].contains(k)).collect()
}

/// Lo que se puede decir de una sin preguntarle nada.
fn plain(letter: char, kind: u32, spanish: bool) -> Drive {
    let name = match (kind, spanish) {
        (DRIVE_REMOTE, _) => far(letter),
        (DRIVE_REMOVABLE, true) => Some("Disco extraíble".into()),
        (DRIVE_REMOVABLE, false) => Some("Removable Disk".into()),
        (DRIVE_CDROM, true) => Some("Unidad de CD".into()),
        (DRIVE_CDROM, false) => Some("CD Drive".into()),
        _ => None,
    };
    let name = name.unwrap_or_else(|| (if spanish { "Disco local" } else { "Local Disk" }).into());
    let is_windows = || win::windows_dir().to_string_lossy().starts_with(letter);
    let disk = match kind {
        DRIVE_REMOTE => Disk::Net,
        DRIVE_REMOVABLE => Disk::Removable,
        DRIVE_CDROM => Disk::Disc,
        DRIVE_RAMDISK => Disk::Memory,
        _ if is_windows() => Disk::Windows,
        _ => Disk::Fixed,
    };
    let ejects = [DRIVE_REMOVABLE, DRIVE_CDROM].contains(&kind);
    Drive { path: root(letter), name: format!("{name} ({letter}:)"), disk, used: 0, total: 0, ejects }
}

/// Un disco de los que no se cambian, pero que se puede quitar con el equipo encendido: el que va en su caja, por USB, o
/// el que es un archivo.
fn is_loose(letter: char) -> bool {
    let name = HSTRING::from(format!(r"\\.\{letter}:"));
    let (share, how) = (FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAGS_AND_ATTRIBUTES(0));
    // Sin pedir que se pueda leer no hacen falta permisos.
    let Ok(disk) = (unsafe { CreateFileW(&name, 0, share, None, OPEN_EXISTING, how, None) }) else { return false };
    let disk = unsafe { Owned::new(disk) };
    let ask = |code, from: &[STORAGE_PROPERTY_QUERY], to: *mut c_void, room: usize| {
        let (from, long, mut got) = (Some(from.as_ptr().cast()), size_of_val(from) as u32, 0);
        unsafe { DeviceIoControl(*disk, code, from, long, Some(to), room as u32, Some(&mut got), None) }.is_ok()
    };
    let mut own = STORAGE_HOTPLUG_INFO::default();
    if ask(IOCTL_STORAGE_GET_HOTPLUG_INFO, &[], (&raw mut own).cast(), size_of_val(&own)) && own.DeviceHotplug != 0 {
        return true;
    }
    // De uno por USB lo niega si se ha elegido que vaya más deprisa, y se expulsa igual. Detrás de lo que se mira viene
    // lo que cada disco dice de sí mismo.
    let what = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, ..Default::default() };
    let mut own = [STORAGE_DEVICE_DESCRIPTOR::default(); 16];
    ask(IOCTL_STORAGE_QUERY_PROPERTY, &[what], own.as_mut_ptr().cast(), size_of_val(&own))
        && [BusTypeUsb, BusType1394, BusTypeFileBackedVirtual].contains(&own[0].BusType)
}

/// De una carpeta de la red puesta en una letra: «fotos (\\servidor)». Se le pregunta a Windows de qué está
/// hecha la letra, y no a los programas que saben de redes, que habría que meterlos aquí.
fn far(letter: char) -> Option<String> {
    let mut what = [0u16; 1024];
    let n = unsafe { QueryDosDeviceW(&HSTRING::from(format!("{letter}:")), Some(&mut what)) } as usize;
    let end = what[..n].iter().position(|u| *u == 0).unwrap_or(n);
    share(&String::from_utf16_lossy(&what[..end]))
}

/// `\Device\LanmanRedirector\;Z:000000000003e7a1\servidor\fotos` es «fotos (\\servidor)».
fn share(device: &str) -> Option<String> {
    let mut parts = device.split_once(r"\;")?.1.split('\\').skip(1);
    let (server, rest) = (parts.next()?, parts.collect::<Vec<_>>());
    let name = rest.last().filter(|n| !n.is_empty())?;
    Some(format!(r"{name} (\\{})", [&[server], &rest[..rest.len() - 1]].concat().join(r"\")))
}

/// Lo que contesta una.
fn one(letter: char, kind: u32, spanish: bool) -> Option<Drive> {
    let mut drive = plain(letter, kind, spanish);
    let root = HSTRING::from(root(letter));
    let mut name = [0; 261];
    unsafe {
        // Sin esto, por un lector vacío Windows podría pedir que se meta un disco.
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let (mut total, mut free) = (0, 0);
        match GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)) {
            Ok(()) => (drive.used, drive.total) = (total.saturating_sub(free), total),
            Err(e) if kind == DRIVE_REMOVABLE => {
                let empty = [ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE, ERROR_PATH_NOT_FOUND];
                if empty.iter().any(|c| c.to_hresult() == e.code()) {
                    return None;
                }
            }
            Err(_) => {}
        }
        if kind != DRIVE_REMOTE {
            let _ = GetVolumeInformationW(&root, Some(&mut name), None, None, None, None);
        }
    }
    drive.ejects |= drive.disk == Disk::Fixed && is_loose(letter);
    let long = name.iter().position(|c| *c == 0).unwrap_or(0);
    if long > 0 {
        drive.name = format!("{} ({letter}:)", String::from_utf16_lossy(&name[..long]));
    }
    // Un disco de los que solo se leen siempre está lleno: no hay nada que enseñar.
    if kind == DRIVE_CDROM {
        (drive.used, drive.total) = (0, 0);
    }
    Some(drive)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Com;
    use std::sync::mpsc::channel;
    use std::time::Instant;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW};

    #[test]
    fn las_del_equipo_con_el_nombre_que_les_da_windows() {
        let _com = Com::new();
        let (drives, (to, heard)) = (Arc::new(Drives::default()), channel());
        let say = move |all| to.send(all).unwrap();
        let start = Instant::now();
        drives.look(false, say.clone());
        let all = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        println!("{all:?} en {:?}", start.elapsed());
        let own = win::windows_dir().to_string_lossy()[..3].to_string();
        let d = all.iter().find(|d| d.path == own).unwrap();
        assert!(d.used > 0 && d.used < d.total && d.disk == Disk::Windows);
        assert_eq!(all.iter().filter(|d| d.disk == Disk::Windows).count(), 1);
        assert!(all.is_sorted_by_key(|d| &d.path));
        for d in &all {
            let (mut f, long) = (SHFILEINFOW::default(), size_of::<SHFILEINFOW>() as u32);
            let path = HSTRING::from(&d.path);
            unsafe { SHGetFileInfoW(&path, Default::default(), Some(&mut f), long, SHGFI_DISPLAYNAME) };
            let long = f.szDisplayName.iter().position(|c| *c == 0).unwrap();
            assert_eq!(String::from_utf16_lossy(&f.szDisplayName[..long]), d.name);
        }
        // Si no ha cambiado nada no se cuenta. Lo ocupado sí puede cambiar.
        drives.look(false, say);
        if let Ok(again) = heard.recv_timeout(Duration::from_millis(600)) {
            assert_ne!(again, all);
        }
    }

    #[test]
    fn el_nombre_de_las_de_la_red() {
        for (device, name) in [
            (r"\Device\LanmanRedirector\;Z:000000000003e7a1\servidor\fotos", Some(r"fotos (\\servidor)")),
            (
                r"\Device\WebDavRedirector\;Y:0001\nube.com@SSL\DavWWWRoot\casa",
                Some(r"casa (\\nube.com@SSL\DavWWWRoot)"),
            ),
            (r"\Device\RdpDr\;X:1\tsclient\C", Some(r"C (\\tsclient)")),
            (r"\Device\LanmanRedirector\;Z:0\servidor", None),
            (r"\Device\LanmanRedirector\;Z:0", None),
            (r"\Device\HarddiskVolume3", None),
            ("", None),
        ] {
            assert_eq!(share(device).as_deref(), name, "{device}");
        }
    }

    /// Una letra puesta sobre una carpeta de la red, que en la CI es del propio equipo.
    #[test]
    fn una_de_la_red_y_su_ida() {
        let net = |args: &[&str]| std::process::Command::new("net").arg("use").args(args).output().unwrap();
        if !net(&["R:", r"\\localhost\c$"]).status.success() {
            return println!("aquí no se puede");
        }
        let (drives, (to, heard)) = (Arc::new(Drives::default()), channel());
        let say = move |all| to.send(all).unwrap();
        let next = || heard.recv_timeout(Duration::from_secs(20)).unwrap();
        drives.look(true, say.clone());
        let end = Instant::now() + Duration::from_secs(20);
        // Puede que al principio salga sin lo que ocupa.
        let mut all: Vec<Drive> = next();
        while all.iter().any(|d| d.path == r"R:\" && d.total == 0) && Instant::now() < end {
            all = next();
        }
        println!("{all:?}");
        let d = all.iter().find(|d| d.path == r"R:\").unwrap();
        assert_eq!(d.name, r"c$ (\\localhost) (R:)");
        assert!(d.total > 0 && d.disk == Disk::Net);
        assert!(net(&["R:", "/delete", "/y"]).status.success());
        drives.look(true, say);
        assert!(next().iter().all(|d| d.path != r"R:\"));
    }
}
