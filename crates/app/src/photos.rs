//! La lista de Windows de los programas con los que se abren las fotos: apuntar en ella el visor de
//! Tessera y borrarlo.
//!
//! Con cuál se abren lo elige el usuario en la Configuración de Windows. A un programa no le deja,
//! y Tessera no busca la vuelta. Todo queda en su cuenta, sin permisos de administrador.

use crate::win::{self, wide};
use crate::{frame, log, paths, programs, replace};
use std::path::PathBuf;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO};
use windows::core::PCWSTR;

/// La pantalla de Windows en la que se elige qué abre Tessera.
pub const CHOOSE: &str = "ms-settings:defaultapps?registeredAppUser=Tessera";

/// Cómo se llama el visor donde salen también los de otros, en español y en inglés.
pub const NAME: (&str, &str) = ("Fotos de Tessera", "Tessera Photos");

/// Cómo se llama lo que abre el visor. No puede cambiar: es lo que apunta Windows al elegirlo.
const KIND: &str = "Tessera.Foto";

/// Los tipos que se ofrecen: los que Windows sabe leer, solo o con las extensiones de su Tienda, y de
/// verdad se usan. En su pantalla salen todos en fila, y cada uno se elige por separado.
const TYPES: [&str; 22] = [
    "jpg", "jpeg", "jfif", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl", "jxr", "dng",
    "arw", "cr2", "cr3", "nef", "orf", "raf", "rw2",
];

/// Lo que se escribe: clave, valor y texto. `base` es `Software` salvo en las pruebas.
fn entries(base: &str, exe: &str) -> Vec<(String, String, String)> {
    let class = format!(r"{base}\Classes\{KIND}");
    let about = format!(r"{base}\Tessera\Capabilities");
    let icon = win::windows_dir().join(r"System32\imageres.dll").display().to_string();
    let one = |key: &str, name: &str, text: &str| (key.to_string(), name.to_string(), text.to_string());
    let mut all = vec![
        // El dibujo de siempre de las fotos, para las que no enseñan su miniatura.
        one(&format!(r"{class}\DefaultIcon"), "", &format!("{icon},-72")),
        // Entre comillas: sin ellas una ruta con espacios podría lanzar otro programa.
        one(&format!(r"{class}\shell\open\command"), "", &format!("\"{exe}\" \"%1\"")),
        one(&format!(r"{class}\Application"), "ApplicationName", NAME.0),
        one(&format!(r"{class}\Application"), "ApplicationIcon", &format!("{exe},0")),
        one(&about, "ApplicationName", "Tessera"),
        one(&about, "ApplicationDescription", "Visor de fotos"),
        one(&about, "ApplicationIcon", &format!("{exe},0")),
        one(&format!(r"{base}\RegisteredApplications"), "Tessera", &about),
    ];
    for kind in TYPES {
        all.push(one(&format!(r"{about}\FileAssociations"), &format!(".{kind}"), KIND));
        all.push(one(&format!(r"{base}\Classes\.{kind}\OpenWithProgids"), KIND, ""));
    }
    all
}

fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut buf = [0u16; 1024];
    let mut n = size_of_val(&buf) as u32;
    let r = unsafe {
        let to = Some(buf.as_mut_ptr() as _);
        let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, to, Some(&mut n))
    };
    let text = String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]);
    (r == ERROR_SUCCESS).then(|| text.trim_end_matches('\0').into())
}

fn write(key: &str, name: &str, text: &str) -> Result<(), String> {
    let (k, name, text) = (wide(key), wide(name), wide(text));
    let r = unsafe {
        let (k, name) = (PCWSTR(k.as_ptr()), PCWSTR(name.as_ptr()));
        let (from, n) = (Some(text.as_ptr() as _), size_of_val(&text[..]) as u32);
        RegSetKeyValueW(HKEY_CURRENT_USER, k, name, REG_SZ.0, from, n)
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("{key}: {}", r.to_hresult().message())) }
}

fn written(list: &[(String, String, String)]) -> bool {
    list.iter().all(|(key, name, text)| read(key, name).as_ref() == Some(text))
}

fn put(list: &[(String, String, String)]) -> Result<(), String> {
    list.iter().try_for_each(|(key, name, text)| write(key, name, text))
}

fn hollow(key: &str) -> bool {
    win::is_hollow(HKEY_CURRENT_USER, PCWSTR(wide(key).as_ptr()))
}

/// Quita lo suyo y las claves que por eso se quedan vacías.
fn remove(base: &str, list: &[(String, String, String)]) -> Result<(), String> {
    let mut failed = vec![];
    for (key, name, _) in list {
        let (k, name) = (wide(key), wide(name));
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(name.as_ptr())) };
        if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
            failed.push(format!("{key}: {}", r.to_hresult().message()));
        }
        // Las que ya estaban antes que Tessera se quedan.
        let keep = [format!(r"{base}\Classes"), format!(r"{base}\RegisteredApplications"), base.to_string()];
        let mut key = key.as_str();
        while !keep.iter().any(|k| k == key) && hollow(key) {
            let k = wide(key);
            let _ = unsafe { RegDeleteKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), 0, None) };
            key = key.rsplit_once('\\').map_or(base, |(parent, _)| parent);
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
}

/// El visor que va con esta copia de Tessera, si no está en una carpeta que Windows va a borrar.
pub fn viewer() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.with_file_name("tessera-fotos.exe");
    (exe.is_file() && !paths::is_temporary(&exe)).then_some(exe)
}

/// Deja el visor en la lista, o fuera de ella. Si ya está como se pide, no escribe nada.
pub fn apply(on: bool) -> Result<(), String> {
    // Dos cambios seguidos no deben mezclarse.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock();
    // Una copia que no lo tiene no cambia lo que haya.
    let Some(exe) = viewer().or((!on).then(PathBuf::new)) else { return Ok(()) };
    let list = entries("Software", &exe.display().to_string());
    if on {
        if written(&list) {
            return Ok(());
        }
        put(&list)?;
    } else {
        if !list.iter().any(|(key, name, _)| read(key, name).is_some()) {
            return Ok(());
        }
        remove("Software", &list)?;
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    log::line(if on {
        "fotos: Tessera está en la lista de Windows"
    } else {
        "fotos: Tessera ya no está en la lista de Windows"
    });
    Ok(())
}

/// Lo ofrece una vez, al abrir la primera versión que lo trae. Con un sí abre la pantalla de Windows:
/// el resto es cosa del usuario.
pub fn offer() {
    const ASKED: &str = "elegir-fotos.json";
    let asked = || paths::load::<bool>(ASKED).is_some();
    // Si no se puede apuntar, tampoco se pregunta: se repetiría cada vez.
    if !frame::settings().tools.photos || viewer().is_none() || asked() || paths::save(ASKED, &true).is_err() {
        return;
    }
    let text = "¿Quieres abrir tus fotos con el visor de Tessera?\n\nWindows no deja que un programa lo cambie por ti. Si dices que sí se abrirá su pantalla: elige Tessera en cada tipo de foto que quieras (.jpg, .png…). También puedes hacerlo más tarde en el menú de Tessera, en Personalizar.";
    if replace::say(text, MB_YESNO | MB_ICONQUESTION) == IDYES
        && let Err(e) = programs::open(CHOOSE)
    {
        log::line(&e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Mis programas\Tessera\tessera-fotos.exe";

    /// Una rama de prueba: la lista de verdad no se toca.
    struct Branch(String);
    impl Branch {
        fn read(&self, key: &str, name: &str) -> Option<String> {
            read(&format!(r"{}\{key}", self.0), name)
        }
        fn has(&self, key: &str) -> bool {
            let (key, mut k) = (wide(&format!(r"{}\{key}", self.0)), HKEY::default());
            let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), None, KEY_READ, &mut k) };
            let _ = unsafe { RegCloseKey(k) };
            r == ERROR_SUCCESS
        }
    }
    impl Drop for Branch {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(&self.0).as_ptr())) };
        }
    }

    #[test]
    fn se_apunta_y_se_borra_sin_dejar_nada() {
        let b = Branch(format!(r"Software\Tessera-prueba-{}", std::process::id()));
        // Lo de otro programa, que ha de seguir ahí.
        let other = r"Classes\.jpg\OpenWithProgids";
        write(&format!(r"{}\{other}", b.0), "Otro.Foto", "").unwrap();
        write(&format!(r"{}\RegisteredApplications", b.0), "Otro", "x").unwrap();

        let list = entries(&b.0, EXE);
        assert!(!written(&list));
        put(&list).unwrap();
        assert!(written(&list));
        let open = r"Classes\Tessera.Foto\shell\open\command";
        assert_eq!(b.read(open, "").unwrap(), format!("\"{EXE}\" \"%1\""));
        assert_eq!(b.read(other, KIND).as_deref(), Some(""));
        // De la lista sale lo que sabe abrir.
        let about = b.read("RegisteredApplications", "Tessera").unwrap();
        assert_eq!(read(&format!(r"{about}\FileAssociations"), ".heic").as_deref(), Some(KIND));

        // Desde otra carpeta hay que apuntarla de nuevo.
        let moved = entries(&b.0, r"D:\Tessera\tessera-fotos.exe");
        assert!(!written(&moved));
        put(&moved).unwrap();
        assert!(b.read(open, "").unwrap().starts_with("\"D:"));

        remove(&b.0, &moved).unwrap();
        for key in [r"Classes\Tessera.Foto", "Tessera", r"Classes\.png"] {
            assert!(!b.has(key), "queda {key}");
        }
        assert_eq!(b.read("RegisteredApplications", "Tessera"), None);
        assert_eq!(b.read(other, KIND), None);
        assert_eq!(b.read(other, "Otro.Foto").as_deref(), Some(""));
        assert_eq!(b.read("RegisteredApplications", "Otro").as_deref(), Some("x"));
        // Y si ya no está, no pasa nada.
        remove(&b.0, &moved).unwrap();
    }
}
