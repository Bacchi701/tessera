//! Una carpeta de pruebas, que se borra al acabar.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::core::HSTRING;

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

impl Com {
    pub fn new() -> Self {
        unsafe { OleInitialize(None) }.unwrap();
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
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
