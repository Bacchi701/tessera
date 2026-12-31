//! Los programas que pueden tener varias ventanas, cada una en su proceso: cuál se encarga de lo que se abre
//! y cómo se abre otra.

use crate::{log, paths, programs, win};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows::core::{HSTRING, Owned, PCWSTR};

/// Con esta orden se abre otra ventana, sin nada de lo que haya en las demás.
pub const NEW: &str = "--ventana";
/// Lo que se espera a quien tenga la puerta, en milisegundos. Abrir una ventana tarda mucho menos.
const PATIENCE: u32 = 10_000;
/// Lo más larga que puede ser una ruta en Windows.
const LONGEST: usize = 0x8000;

/// Un nombre que comparten todas las copias de un programa que usen esa carpeta.
pub fn shared(program: &str, dir: &Path, name: &str) -> HSTRING {
    let mark = paths::fingerprint(&dir.to_string_lossy().to_lowercase());
    format!(r"Local\Tessera.{program}.{mark:x}.{name}").into()
}

/// La puerta: quien la tiene decide a solas qué ventana se abre. Hay que tenerla hasta que se vea.
pub struct Door(Owned<HANDLE>);

impl Door {
    /// La de las copias de un programa que usen esa carpeta. Espera a que nadie la tenga. Si pasa demasiado, nada.
    pub fn take(program: &str, dir: &Path) -> Option<Self> {
        let door = unsafe { Owned::new(CreateMutexW(None, false, &shared(program, dir, "puerta")).ok()?) };
        let got = unsafe { WaitForSingleObject(*door, PATIENCE) };
        matches!(got, WAIT_OBJECT_0 | WAIT_ABANDONED).then_some(Self(door))
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(*self.0) };
    }
}

/// La ventana de esa clase a la que pasarle lo que se quiere abrir: la última que se ha usado, si está a la
/// vista en este escritorio. Lo que se abre como administrador es para tener esos permisos, y va siempre aparte.
pub fn other(class: PCWSTR) -> Option<HWND> {
    let class = unsafe { class.to_string() }.unwrap_or_default();
    let is_one = |h: &HWND| win::class(*h) == class && unsafe { IsWindowVisible(*h) }.as_bool() && !win::is_cloaked(*h);
    win::top_level().into_iter().find(is_one).filter(|_| !win::elevated())
}

/// Se abre a sí mismo otra vez.
pub fn again(args: impl IntoIterator<Item = String>) {
    let own = std::env::current_exe().map(|p| p.to_string_lossy().into_owned());
    let done = own.map_err(|e| e.to_string()).and_then(|own| {
        let argv: Vec<_> = std::iter::once(own).chain(args).collect();
        programs::launch(&argv)
    });
    if let Err(e) = done {
        log::line(&format!("otra ventana: {e}"));
    }
}

/// Los archivos de una orden, con su ruta entera.
pub fn files_of(args: &[impl AsRef<OsStr>]) -> Vec<PathBuf> {
    args.iter().filter_map(|a| std::path::absolute(a.as_ref()).ok()).map(long).collect()
}

/// Con los nombres de verdad y no con los cortos de Windows, como «ARCHIV~1.TXT», que por ellos el mismo
/// archivo parecería otro. Así llega la carpeta temporal de quien tiene un nombre largo.
pub fn long(path: PathBuf) -> PathBuf {
    if !path.to_string_lossy().contains('~') {
        return path;
    }
    let ask = |path: &Path| {
        let (from, mut to) = (HSTRING::from(path), vec![0; LONGEST]);
        let n = unsafe { GetLongPathNameW(&from, Some(&mut to)) } as usize;
        (0 < n && n < to.len()).then(|| PathBuf::from(OsString::from_wide(&to[..n])))
    };
    // El que aún no está no tiene otro nombre, pero su carpeta sí.
    let in_folder = || Some(ask(path.parent()?)?.join(path.file_name()?));
    ask(&path).or_else(in_folder).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;

    /// Por el nombre corto que le da Windows se llega al mismo archivo, y no ha de salir dos veces.
    #[test]
    fn con_el_nombre_corto_es_el_mismo_archivo() {
        let dir = std::env::temp_dir().join(format!("copias con un nombre largo {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = std::fs::canonicalize(&dir).unwrap();
        let real = PathBuf::from(real.to_string_lossy().trim_start_matches(r"\\?\"));
        let own = real.join("Un archivo cualquiera.txt");
        std::fs::write(&own, "hola").unwrap();
        let mut short = [0; 500];
        let n = unsafe { GetShortPathNameW(&HSTRING::from(own.as_path()), Some(&mut short)) } as usize;
        let short = PathBuf::from(OsString::from_wide(&short[..n]));
        println!("{} es {}", short.display(), own.display());
        // El que aún no está se quedaría en la misma carpeta. Y hay nombres que llevan ese signo.
        let (new, odd) = (short.with_file_name("nuevo~1.txt"), real.join("copia.txt~"));
        std::fs::write(&odd, "").unwrap();
        let got = files_of(&[&short, &own, &new, &odd]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got, [own.clone(), own, real.join("nuevo~1.txt"), odd]);
        // Lo que no hay se deja como está.
        let none = PathBuf::from(r"C:\no~1\esta~2.txt");
        assert_eq!(files_of(&[&none]), [none]);
    }
}
