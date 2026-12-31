//! Las listas de Windows de los programas con los que se abren las fotos y los textos: apuntar en ellas
//! los de Tessera y borrarlos.
//!
//! Con cuál se abren lo elige el usuario en la Configuración de Windows. A un programa no le deja,
//! y Tessera no busca la vuelta. Todo queda en su cuenta, sin permisos de administrador.

use crate::win::{self, wide};
use crate::{frame, log, paths, programs};
use std::path::PathBuf;
use std::sync::Mutex;
use tessera_core::config::Tools;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO};
use windows::core::{PCWSTR, PWSTR};

/// Lo que se escribe en una clave: cuál, qué valor y su texto.
type Entry = (String, String, String);

/// Unos archivos que abre un programa de Tessera.
struct Kind {
    /// No puede cambiar: es lo que apunta Windows al elegirlo.
    id: &'static str,
    /// Cómo se llaman en el Explorador, si no es por su extensión.
    name: &'static str,
    /// Su dibujo de siempre, de los de Windows, para los que no enseñan su miniatura.
    icon: i32,
    /// En la pantalla de Windows salen todos en fila, y cada uno se elige por separado.
    types: &'static [&'static str],
}

/// Un programa de Tessera con el que Windows puede abrir archivos.
pub struct Opener {
    /// Con este nombre lo conoce Windows, y aquí dice qué abre. Tampoco pueden cambiar.
    id: &'static str,
    about: &'static str,
    exe: &'static str,
    /// Cómo se llama donde salen también los de otros, en español y en inglés.
    pub name: (&'static str, &'static str),
    kinds: &'static [Kind],
    /// Con él se puede abrir cualquier otro archivo, si se busca en la lista entera.
    any: bool,
    pub enabled: fn(&Tools) -> bool,
    /// Lo que se ofrece una vez: qué, algunos de sus tipos y dónde se apunta que ya está dicho.
    offer: (&'static str, &'static str, &'static str),
}

pub const PHOTOS: Opener = Opener {
    id: "Tessera",
    about: r"Tessera\Capabilities",
    exe: "tessera-fotos.exe",
    name: ("Fotos de Tessera", "Tessera Photos"),
    // Los que Windows sabe leer, solo o con las extensiones de su Tienda, y de verdad se usan.
    kinds: &[Kind {
        id: "Tessera.Foto",
        name: "",
        icon: -72,
        types: &[
            "jpg", "jpeg", "jfif", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl", "jxr",
            "dng", "arw", "cr2", "cr3", "nef", "orf", "raf", "rw2",
        ],
    }],
    any: false,
    enabled: |t| t.photos,
    offer: ("tus fotos con el visor de Tessera", ".jpg, .png…", "elegir-fotos.json"),
};

pub const NOTES: Opener = Opener {
    id: "TesseraNotas",
    about: r"Tessera\Notas\Capabilities",
    exe: "tessera-notas.exe",
    name: ("Bloc de notas de Tessera", "Tessera Notepad"),
    // Ninguno de los que hacen algo al abrirlos, como los .bat: dejarían de hacerlo.
    kinds: &[
        Kind { id: "Tessera.Texto", name: "Documento de texto", icon: -102, types: &["txt", "log"] },
        Kind {
            id: "Tessera.Datos",
            name: "",
            icon: -102,
            types: &[
                "md", "ini", "cfg", "conf", "inf", "json", "xml", "yaml", "yml", "toml", "csv", "tsv", "srt", "nfo",
            ],
        },
    ],
    any: true,
    enabled: |t| t.notepad,
    offer: ("tus archivos de texto con el bloc de notas de Tessera", ".txt, .log…", "elegir-textos.json"),
};

pub const ALL: [Opener; 2] = [PHOTOS, NOTES];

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

pub(crate) fn write(key: &str, name: &str, text: &str) -> Result<(), String> {
    let (k, name, text) = (wide(key), wide(name), wide(text));
    let r = unsafe {
        let (k, name) = (PCWSTR(k.as_ptr()), PCWSTR(name.as_ptr()));
        let (from, n) = (Some(text.as_ptr() as _), size_of_val(&text[..]) as u32);
        RegSetKeyValueW(HKEY_CURRENT_USER, k, name, REG_SZ.0, from, n)
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("{key}: {}", r.to_hresult().message())) }
}

/// Está todo eso.
pub(crate) fn written(list: &[Entry]) -> bool {
    list.iter().all(|(key, name, text)| read(key, name).as_ref() == Some(text))
}

pub(crate) fn put(list: &[Entry]) -> Result<(), String> {
    list.iter().try_for_each(|(key, name, text)| write(key, name, text))
}

fn hollow(key: &str) -> bool {
    win::is_hollow(HKEY_CURRENT_USER, PCWSTR(wide(key).as_ptr()))
}

/// Quita lo suyo y las claves que por eso se quedan vacías.
pub(crate) fn remove(base: &str, list: &[Entry]) -> Result<(), String> {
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

/// Cómo llama Windows a los archivos de un tipo según el programa que los abre. Nada, si pregunta con cuál.
fn owner(t: &str) -> Option<String> {
    let (ext, mut id) = (wide(&format!(".{t}")), [0; 300]);
    let (mut long, how) = (id.len() as u32, ASSOCF_INIT_IGNOREUNKNOWN);
    let to = Some(PWSTR(id.as_mut_ptr()));
    unsafe { AssocQueryStringW(how, ASSOCSTR_PROGID, PCWSTR(ext.as_ptr()), None, to, &mut long) }.ok().ok()?;
    Some(String::from_utf16_lossy(id.get(..long.checked_sub(1)? as usize)?))
}

impl Opener {
    /// El que va con esta copia de Tessera, si no está en una carpeta que Windows va a borrar.
    pub fn path(&self) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?.with_file_name(self.exe);
        (exe.is_file() && !paths::is_temporary(&exe)).then_some(exe)
    }

    /// La pantalla de Windows en la que se elige qué abre.
    pub fn screen(&self) -> String {
        format!("ms-settings:defaultapps?registeredAppUser={}", self.id)
    }

    /// Lo que se escribe siempre. `base` es `Software` salvo en las pruebas.
    fn entries(&self, base: &str, exe: &str) -> Vec<Entry> {
        let classes = format!(r"{base}\Classes");
        let about = format!(r"{base}\{}", self.about);
        let icons = win::windows_dir().join(r"System32\imageres.dll").display().to_string();
        // Entre comillas: sin ellas una ruta con espacios podría lanzar otro programa.
        let command = format!("\"{exe}\" \"%1\"");
        let mut all = vec![];
        let mut one = |key: String, name: &str, text: &str| all.push((key, name.to_string(), text.to_string()));
        one(about.clone(), "ApplicationName", self.name.0);
        one(about.clone(), "ApplicationDescription", self.name.0);
        one(about.clone(), "ApplicationIcon", &format!("{exe},0"));
        one(format!(r"{base}\RegisteredApplications"), self.id, &about);
        for kind in self.kinds {
            let class = format!(r"{classes}\{}", kind.id);
            if !kind.name.is_empty() {
                one(class.clone(), "", kind.name);
            }
            one(format!(r"{class}\DefaultIcon"), "", &format!("{icons},{}", kind.icon));
            one(format!(r"{class}\shell\open\command"), "", &command);
            one(format!(r"{class}\Application"), "ApplicationName", self.name.0);
            one(format!(r"{class}\Application"), "ApplicationIcon", &format!("{exe},0"));
            for t in kind.types {
                one(format!(r"{about}\FileAssociations"), &format!(".{t}"), kind.id);
            }
        }
        if self.any {
            let class = format!(r"{classes}\Applications\{}", self.exe);
            one(class.clone(), "FriendlyAppName", self.name.0);
            one(format!(r"{class}\shell\open\command"), "", &command);
        }
        // Otro número si se apunta algo de otra manera: así lo hace también quien ya tenía una versión anterior.
        one(about, "Formato", "2");
        all
    }

    /// Lo que dice de cada tipo que es suyo, y cómo llama a esos archivos.
    fn claims(&self, base: &str) -> impl Iterator<Item = (&'static str, &'static str, Entry)> {
        let base = base.to_string();
        self.kinds.iter().flat_map(|k| k.types.iter().map(|t| (*t, k.id))).map(move |(t, id)| {
            let key = format!(r"{base}\Classes\.{t}\OpenWithProgids");
            (t, id, (key, id.into(), String::new()))
        })
    }

    /// Dice que son suyos los que no abre nadie más, para que se abran con él sin preguntar. Los que ya tienen con qué
    /// abrirse los ofrece Windows igual en «Abrir con». Si los dos dijeran que son suyos no sabría con cuál, y se
    /// quedarían sin programa y sin su dibujo hasta que se eligiera uno.
    fn claim(&self, base: &str, owner: impl Fn(&str) -> Option<String>) -> Result<(), String> {
        // Sin lo que ya hubiera dicho: antes lo decía de todos.
        remove(base, &self.claims(base).map(|c| c.2).collect::<Vec<_>>())?;
        let is_own = |t: &str, id: &str| owner(t).is_none_or(|now| now == id);
        put(&self.claims(base).filter(|(t, id, _)| is_own(t, id)).map(|c| c.2).collect::<Vec<_>>())
    }

    /// Lo deja en las listas, o fuera de ellas. Si ya está como se pide, no escribe nada.
    fn apply(&self, on: bool) -> Result<(), String> {
        // Dos cambios seguidos no deben mezclarse.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock();
        // Una copia que no lo tiene no cambia lo que haya.
        let Some(exe) = self.path().or((!on).then(PathBuf::new)) else { return Ok(()) };
        let list = self.entries("Software", &exe.display().to_string());
        if on {
            if written(&list) {
                return Ok(());
            }
            self.claim("Software", owner)?;
            put(&list)?;
        } else {
            let list: Vec<_> = list.into_iter().chain(self.claims("Software").map(|c| c.2)).collect();
            if !list.iter().any(|(key, name, _)| read(key, name).is_some()) {
                return Ok(());
            }
            remove("Software", &list)?;
        }
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        let now = if on { "está" } else { "ya no está" };
        log::line(&format!("«{}» {now} en las listas de Windows", self.name.0));
        Ok(())
    }

    fn offer(&self) -> bool {
        let (what, like, asked) = self.offer;
        let was = || paths::load::<bool>(asked).is_some();
        // Si no se puede apuntar, tampoco se pregunta: se repetiría cada vez.
        if !(self.enabled)(&frame::settings().tools)
            || self.path().is_none()
            || was()
            || paths::save(asked, &true).is_err()
        {
            return false;
        }
        let text = format!(
            "¿Quieres abrir {what}?\n\nWindows no deja que un programa lo cambie por ti. Si dices que sí se abrirá su pantalla: elige «{}» en cada tipo que quieras ({like}). También puedes hacerlo más tarde en el menú de Tessera: Personalizar, «Herramientas de Tessera».",
            self.name.0
        );
        if win::say(&text, MB_YESNO | MB_ICONQUESTION) == IDYES
            && let Err(e) = programs::open(&self.screen())
        {
            log::line(&e);
        }
        true
    }
}

/// Deja en las listas los que estén encendidos, y fuera los demás.
pub fn apply(tools: &Tools) -> Result<(), String> {
    all(|o| o.apply((o.enabled)(tools)))
}

/// Los quita todos.
pub fn leave() -> Result<(), String> {
    all(|o| o.apply(false))
}

fn all(f: impl Fn(&Opener) -> Result<(), String>) -> Result<(), String> {
    let failed: Vec<_> = ALL.iter().filter_map(|o| f(o).err()).collect();
    if failed.is_empty() { Ok(()) } else { Err(failed.join("; ")) }
}

/// Ofrece cada uno una vez, al abrir la primera versión que lo trae, y no más de uno cada vez. Con un sí abre
/// la pantalla de Windows: el resto es cosa del usuario. Dice si preguntó algo.
pub fn offer() -> bool {
    ALL.iter().any(Opener::offer)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const EXE: &str = r"C:\Mis programas\Tessera\tessera-fotos.exe";

    /// Una rama de prueba: la lista de verdad no se toca.
    pub(crate) struct Branch(pub String);
    impl Branch {
        pub fn new(name: &str) -> Self {
            Self(format!(r"Software\Tessera-prueba-{name}-{}", std::process::id()))
        }
        pub fn read(&self, key: &str, name: &str) -> Option<String> {
            read(&format!(r"{}\{key}", self.0), name)
        }
        pub fn has(&self, key: &str) -> bool {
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
        let b = Branch::new("fotos");
        // Lo de otro programa, que ha de seguir ahí.
        let other = r"Classes\.jpg\OpenWithProgids";
        write(&format!(r"{}\{other}", b.0), "Otro.Foto", "").unwrap();
        write(&format!(r"{}\RegisteredApplications", b.0), "Otro", "x").unwrap();

        let list = PHOTOS.entries(&b.0, EXE);
        assert!(!written(&list));
        put(&list).unwrap();
        assert!(written(&list));
        let open = r"Classes\Tessera.Foto\shell\open\command";
        assert_eq!(b.read(open, "").unwrap(), format!("\"{EXE}\" \"%1\""));
        // De la lista sale lo que sabe abrir.
        let about = b.read("RegisteredApplications", "Tessera").unwrap();
        assert_eq!(read(&format!(r"{about}\FileAssociations"), ".heic").as_deref(), Some("Tessera.Foto"));

        // Desde otra carpeta hay que apuntarla de nuevo.
        let moved = PHOTOS.entries(&b.0, r"D:\Tessera\tessera-fotos.exe");
        assert!(!written(&moved));
        put(&moved).unwrap();
        assert!(b.read(open, "").unwrap().starts_with("\"D:"));

        remove(&b.0, &moved).unwrap();
        for key in [r"Classes\Tessera.Foto", "Tessera"] {
            assert!(!b.has(key), "queda {key}");
        }
        assert_eq!(b.read("RegisteredApplications", "Tessera"), None);
        assert_eq!(b.read(other, "Otro.Foto").as_deref(), Some(""));
        assert_eq!(b.read("RegisteredApplications", "Otro").as_deref(), Some("x"));
        // Y si ya no está, no pasa nada.
        remove(&b.0, &moved).unwrap();
    }

    #[test]
    fn solo_dice_que_son_suyos_los_que_no_abre_otro() {
        let b = Branch::new("suyos");
        let claims = |t: &str, id: &str| b.read(&format!(r"Classes\.{t}\OpenWithProgids"), id).is_some();
        // Una versión anterior lo decía de todos. Lo de otro programa se queda.
        put(&NOTES.claims(&b.0).map(|c| c.2).collect::<Vec<_>>()).unwrap();
        write(&format!(r"{}\Classes\.json\OpenWithProgids", b.0), "Otro.Datos", "").unwrap();
        assert!(claims("txt", "Tessera.Texto") && claims("ini", "Tessera.Datos"));
        // Los .log los ha elegido el usuario, y los demás no los abre nadie.
        let owner = |t: &str| match t {
            "txt" => Some("txtfile".to_string()),
            "ini" | "json" => Some("Otro.Datos".to_string()),
            "log" => Some("Tessera.Texto".to_string()),
            _ => None,
        };
        // Una y otra vez es lo mismo.
        for _ in 0..2 {
            NOTES.claim(&b.0, owner).unwrap();
            assert!(!claims("txt", "Tessera.Texto") && !["ini", "json"].iter().any(|t| claims(t, "Tessera.Datos")));
            assert!(claims("log", "Tessera.Texto") && claims("md", "Tessera.Datos") && claims("nfo", "Tessera.Datos"));
            assert!(claims("json", "Otro.Datos") && !b.has(r"Classes\.txt") && !b.has(r"Classes\.ini"));
        }
    }

    /// Lo que contesta Windows de verdad.
    #[test]
    fn con_que_se_abren() {
        assert_eq!((owner("exe").as_deref(), owner("tessera-que-no-hay")), (Some("exefile"), None));
    }

    #[test]
    fn cada_uno_en_lo_suyo() {
        let b = Branch::new("textos");
        let (photos, notes) = (PHOTOS.entries(&b.0, EXE), NOTES.entries(&b.0, r"C:\Tessera\tessera-notas.exe"));
        put(&photos).unwrap();
        put(&notes).unwrap();
        assert!(written(&photos) && written(&notes));
        // Las que son un texto y nada más se siguen llamando así, también en «Nuevo».
        assert_eq!(b.read(r"Classes\Tessera.Texto", "").as_deref(), Some("Documento de texto"));
        assert_eq!(b.read(r"Classes\Tessera.Datos", ""), None);
        let about = b.read("RegisteredApplications", "TesseraNotas").unwrap();
        let kind = |t: &str| read(&format!(r"{about}\FileAssociations"), t);
        assert_eq!([kind(".txt"), kind(".ini")].map(Option::unwrap), ["Tessera.Texto", "Tessera.Datos"]);
        // Abrir uno de estos hace algo, y lo seguirá haciendo.
        assert!([".bat", ".cmd", ".reg", ".vbs", ".ps1", ".jpg"].iter().all(|t| kind(t).is_none()));
        let any = r"Classes\Applications\tessera-notas.exe\shell\open\command";
        assert_eq!(b.read(any, "").as_deref(), Some(r#""C:\Tessera\tessera-notas.exe" "%1""#));
        assert!(!b.has(r"Classes\Applications\tessera-fotos.exe"));

        // Quitar uno deja el otro.
        remove(&b.0, &photos).unwrap();
        assert!(written(&notes) && !b.has(r"Classes\Tessera.Foto"));
        put(&photos).unwrap();
        remove(&b.0, &notes).unwrap();
        assert!(written(&photos));
        for key in [r"Classes\Tessera.Texto", r"Classes\Tessera.Datos", r"Classes\Applications"] {
            assert!(!b.has(key), "queda {key}");
        }
        assert!(!b.has(r"Tessera\Notas") && b.has(r"Tessera\Capabilities"));
    }

    /// Ningún tipo es de los dos, ni sale dos veces: solo se podría elegir uno.
    #[test]
    fn cada_tipo_es_de_uno() {
        let mut all: Vec<&str> = ALL.iter().flat_map(|o| o.kinds).flat_map(|k| k.types).copied().collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
        assert_eq!(NOTES.screen(), "ms-settings:defaultapps?registeredAppUser=TesseraNotas");
    }
}
