//! Una carpeta de pruebas, que se borra al acabar.

use crate::names::lock;
use crate::recents;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tessera_core::route;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Self {
        // La de Windows puede venir con su nombre corto.
        let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap().to_string_lossy().replacen(r"\\?\", "", 1);
        let root = Path::new(&temp).join(format!("tessera {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// La ruta de algo de dentro, que puede no estar.
    pub fn at(&self, name: &str) -> String {
        if name.is_empty() { self.0.clone() } else { self.0.join(name) }.to_string_lossy().into_owned()
    }

    pub fn all(&self, names: &[&str]) -> Vec<String> {
        names.iter().map(|n| self.at(n)).collect()
    }

    /// Cada cosa, de dónde a dónde. Lo que está vacío sigue vacío.
    pub fn pairs(&self, all: &[(&str, &str)]) -> Vec<(String, String)> {
        let at = |n: &str| if n.is_empty() { String::new() } else { self.at(n) };
        all.iter().map(|(a, b)| (at(a), at(b))).collect()
    }

    /// Hace una carpeta, con las que le falten de en medio.
    pub fn folder(&self, name: &str) -> String {
        std::fs::create_dir_all(self.at(name)).unwrap();
        self.at(name)
    }

    /// Escribe un archivo, y hace su carpeta si falta.
    pub fn file(&self, name: &str, what: impl AsRef<[u8]>) -> String {
        std::fs::create_dir_all(Path::new(&self.at(name)).parent().unwrap()).unwrap();
        std::fs::write(self.at(name), what).unwrap();
        self.at(name)
    }

    /// Todo lo que hay, y lo que lleva dentro cada archivo.
    pub fn tree(&self) -> String {
        fn walk(folder: &Path, start: usize, out: &mut Vec<String>) {
            for e in std::fs::read_dir(folder).unwrap() {
                let path = e.unwrap().path();
                let name = &path.to_str().unwrap()[start..];
                match path.is_dir() {
                    true => {
                        out.push(format!("{name}\\"));
                        walk(&path, start, out);
                    }
                    false => out.push(format!("{name}={}", String::from_utf8_lossy(&std::fs::read(&path).unwrap()))),
                }
            }
        }
        let (root, mut out) = (route::long(&self.at("")), vec![]);
        walk(Path::new(&root), root.len() + 1, &mut out);
        out.sort_by_key(|name| name.to_lowercase());
        out.join(" | ")
    }

    /// Espera a que Windows recuerde esos de esta carpeta y no otros: los favoritos, y los que se han usado.
    pub fn remembers(&self, stars: &[&str], recent: &[&str]) -> recents::Files {
        let start = Instant::now();
        loop {
            let mut all = recents::files();
            for list in [&mut all.stars, &mut all.recent] {
                list.retain(|(path, _)| route::is_in(path, &self.at("")));
            }
            let got = [&all.stars, &all.recent].map(|l| l.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>());
            if got == [self.all(stars), self.all(recent)] {
                return all;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{got:?}, y no {stars:?} y {recent:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Lo que enseña el explorador de Windows se guarda en un solo sitio: de una en una, las que lo cambian o se comparan
/// con él.
pub static OPTIONS: Mutex<()> = Mutex::new(());

/// Mientras está, este hilo puede llamar a lo de Windows que lo necesita. Tienen que decirlo todos los que lo hacen:
/// cuando acaba el último, Windows suelta sus bibliotecas aunque las esté usando otro.
pub struct Com;

/// Windows no deja que empiece uno mientras acaba el último: el que empieza puede quedarse sin su ventana.
static TURN: Mutex<()> = Mutex::new(());

impl Com {
    pub fn new() -> Self {
        let _turn = lock(&TURN);
        unsafe { OleInitialize(None) }.unwrap();
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        let _turn = lock(&TURN);
        unsafe { OleUninitialize() };
    }
}

/// Un acceso directo hecho por Windows.
pub fn link(at: &str, to: &str) {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.SetPath(&HSTRING::from(to)).unwrap();
        l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(at), true).unwrap();
    }
}

/// Le dice a Windows que se ha usado un archivo, como cuando se abre.
pub fn used(path: &str) {
    recents::add(path);
    // Que no caigan dos en el mismo instante.
    std::thread::sleep(Duration::from_millis(30));
}

pub fn mark(path: &str, bits: FILE_FLAGS_AND_ATTRIBUTES) {
    unsafe { SetFileAttributesW(&HSTRING::from(path), bits) }.unwrap();
}

/// Quien hace copias de seguridad lo lee todo aunque no le dejen, y las pruebas pueden nacer con ese permiso
/// puesto.
pub fn without_backup() {
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token).unwrap();
        let mut off = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        LookupPrivilegeValueW(None, SE_BACKUP_NAME, &mut off.Privileges[0].Luid).unwrap();
        AdjustTokenPrivileges(token, false, Some(&off), 0, None, None).unwrap();
        let _ = CloseHandle(token);
    }
}
