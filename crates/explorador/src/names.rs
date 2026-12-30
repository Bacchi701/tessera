//! Cómo llama Windows a las cosas: en qué orden van los nombres, qué es cada tipo de archivo y qué carpetas
//! tienen otro nombre.

use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use tessera_app::win;
use tessera_core::{folder, route};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

/// Las letras de un nombre que cuentan para ordenarlo. En Windows no pueden tener más de 255.
const LETTERS: usize = 512;
/// Los bytes que pueden salir de ellas.
const KEY: usize = 8192;

/// Pone en `to` lo que ordena un nombre. Comparando esos bytes sale el orden del explorador de Windows, que
/// no mira las mayúsculas y pone el 2 antes que el 10.
pub fn key(name: &str, to: &mut Vec<u8>) {
    let (mut letters, mut long) = ([0; LETTERS], 0);
    for (place, unit) in letters.iter_mut().zip(name.encode_utf16()) {
        (*place, long) = (unit, long + 1);
    }
    let mut key = [0; KEY / 2];
    let how = LCMAP_SORTKEY | LINGUISTIC_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;
    // Aquí lo que cabe se cuenta en bytes, aunque sean letras.
    let n = unsafe { LCMapStringEx(PCWSTR::null(), how, &letters[..long], Some(&mut key), None, None, LPARAM(0)) };
    to.extend(key.iter().flat_map(|u: &u16| u.to_le_bytes()).take(n.max(0) as usize));
}

/// Lo que se ha preguntado ya, para no preguntarlo dos veces.
#[derive(Default)]
pub struct Names {
    /// Cómo se llama el tipo de cada extensión, y si Windows la esconde. Con «/», el de las carpetas.
    kinds: Mutex<HashMap<String, (Option<String>, bool)>>,
    /// Los otros nombres de las carpetas, por su ruta.
    others: Mutex<HashMap<String, Option<String>>>,
}

/// Si un hilo se cae con esto en la mano, lo que dejó sigue valiendo.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn text(units: &[u16]) -> String {
    let long = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..long])
}

/// Lo que dice Windows de un tipo, que es una extensión con su punto o «Directory»: cómo se llama y cuál es
/// su clase, donde está apuntado lo demás.
fn asked(what: &str) -> [Option<String>; 2] {
    let about = || -> Result<IQueryAssociations> {
        unsafe {
            let q: IQueryAssociations = AssocCreate(CLSID_QueryAssociations)?;
            q.Init(ASSOCF_INIT_IGNOREUNKNOWN, &HSTRING::from(what), None, None)?;
            Ok(q)
        }
    };
    let about = about().ok();
    [ASSOCSTR_FRIENDLYDOCNAME, ASSOCSTR_PROGID].map(|what| {
        let (mut said, mut long) = ([0; 260], 260);
        let to = Some(PWSTR(said.as_mut_ptr()));
        unsafe { about.as_ref()?.GetString(ASSOCF(0), what, None, to, &mut long) }.ok()?;
        Some(text(&said)).filter(|t| !t.is_empty())
    })
}

/// Un texto del registro, con lo que valen sus variables si es de los que las llevan.
pub fn value(root: HKEY, key: &str, name: PCWSTR) -> Option<String> {
    let mut said = [0u16; 1024];
    let (to, mut long) = (Some(said.as_mut_ptr().cast()), size_of_val(&said) as u32);
    let got = unsafe { RegGetValueW(root, &HSTRING::from(key), name, RRF_RT_REG_SZ, None, to, Some(&mut long)) };
    Some(text(&said)).filter(|t| got.is_ok() && !t.is_empty())
}

/// Un texto que puede estar en otro archivo, en la lengua de Windows: «@archivo.dll,-número».
pub fn indirect(from: &str) -> Option<String> {
    let mut said = [0; 260];
    unsafe { SHLoadIndirectString(&HSTRING::from(from), &mut said, None) }.ok()?;
    Some(text(&said)).filter(|t| !t.is_empty())
}

fn is_there(key: &str) -> bool {
    let mut k = HKEY::default();
    let there = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, &HSTRING::from(key), None, KEY_QUERY_VALUE, &mut k) }.is_ok();
    if there {
        let _ = unsafe { RegCloseKey(k) };
    }
    there
}

/// Si Windows esconde la extensión de un tipo. Tiene que saber qué es, y no haber apuntado que se vea: así son
/// los `.dll` y los `.sys`.
fn hides(ext: &str, class: Option<String>) -> bool {
    let shows = |key: &str| {
        let how = w!("AlwaysShowExt");
        unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &HSTRING::from(key), how, RRF_RT_ANY, None, None, None) }.is_ok()
    };
    let of = |name| value(HKEY_CLASSES_ROOT, ext, name);
    let alike = || of(w!("PerceivedType")).or_else(|| of(w!("Generic")));
    class.or_else(|| of(PCWSTR::null())).is_some_and(|c| is_there(&c) && !shows(&c))
        && !alike().is_some_and(|k| shows(&format!(r"SystemFileAssociations\{k}")))
}

impl Names {
    /// El tipo de las carpetas.
    pub fn folder(&self, spanish: bool) -> String {
        let (name, _) = self.known("/", || (asked("Directory")[0].take(), false));
        name.unwrap_or_else(|| (if spanish { "Carpeta" } else { "Folder" }).into())
    }

    /// El de los archivos con una extensión, y si Windows no la enseña porque la conoce.
    pub fn kind(&self, ext: &str, spanish: bool) -> (String, bool) {
        let (name, hidden) = self.known(ext, || {
            if ext.is_empty() {
                return (None, false);
            }
            let dotted = format!(".{ext}");
            let [name, class] = asked(&dotted);
            (name, hides(&dotted, class))
        });
        let own = || match (ext, spanish) {
            ("", true) => "Archivo".into(),
            ("", false) => "File".into(),
            (_, true) => format!("Archivo {}", ext.to_uppercase()),
            (_, false) => format!("{} File", ext.to_uppercase()),
        };
        (name.unwrap_or_else(own), hidden)
    }

    fn known(&self, ext: &str, ask: impl FnOnce() -> (Option<String>, bool)) -> (Option<String>, bool) {
        if let Some(k) = lock(&self.kinds).get(ext) {
            return k.clone();
        }
        // Mientras se pregunta, quien lea otra carpeta no espera.
        let kind = ask();
        lock(&self.kinds).insert(ext.into(), kind.clone());
        kind
    }

    /// El otro nombre de una carpeta, si se lo ha puesto Windows. `bits`, lo que apunta de ella: a las que
    /// lo tienen las marca.
    pub fn other(&self, path: &str, bits: u32) -> Option<String> {
        if bits & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_SYSTEM).0 == 0 {
            return None;
        }
        let known = route::key(path);
        if let Some(name) = lock(&self.others).get(&known) {
            return name.clone();
        }
        let name = other(Path::new(path)).filter(|n| n != route::name(path));
        lock(&self.others).insert(known, name.clone());
        name
    }

    /// Las carpetas del camino hasta una, con ella, que tienen otro nombre: su ruta y cómo se llaman.
    pub fn along(&self, path: &str) -> Vec<(String, String)> {
        let bits = |path: &str| std::fs::symlink_metadata(path).map_or(0, |m| m.file_attributes());
        let all = route::crumbs(path).into_iter().skip(1);
        all.filter_map(|c| self.other(&c.path, bits(&c.path)).map(|name| (c.path, name))).collect()
    }

    /// Lo que hay que volver a preguntar.
    pub fn forget(&self) {
        lock(&self.kinds).clear();
        lock(&self.others).clear();
    }
}

/// Lo más que se lee de un `desktop.ini`.
const INI: u64 = 64 * 1024;
/// Lo que está solo en la nube, y mirarlo lo bajaría.
const AWAY: u32 = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;

fn other(folder: &Path) -> Option<String> {
    let ini = folder.join("desktop.ini");
    let about = std::fs::symlink_metadata(&ini).ok()?;
    if !about.is_file() || about.file_attributes() & AWAY != 0 || about.len() > INI {
        return None;
    }
    let bytes = std::fs::read(ini).ok()?;
    let ini = match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(wide) => {
            String::from_utf16_lossy(&wide.as_chunks().0.iter().map(|u| u16::from_le_bytes(*u)).collect::<Vec<_>>())
        }
        // Lo que hace falta no lleva tildes.
        None => String::from_utf8_lossy(&bytes).into_owned(),
    };
    indirect(&folder::other_name(&ini, &win::windows_dir().to_string_lossy())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Com, OPTIONS, Place, mark};
    use tessera_core::folder::{Draft, Raw, Show};

    /// Números que parecen al azar, siempre los mismos.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % n
        }

        fn name(&mut self) -> String {
            const BITS: [&str; 38] = [
                "a", "b", "A", "B", "Z", "z", "ñ", "Ñ", "á", "Á", "é", "ü", "ç", "ß", "0", "1", "2", "9", "10", "007",
                "00", " ", "-", "_", ".", "(", ")", "'", ",", "+", "&", "foto", "Foto", "IMG", "copia", "中", "я",
                "😀",
            ];
            (0..1 + self.below(6)).map(|_| BITS[self.below(BITS.len())]).collect()
        }
    }

    /// Lo que enseña Windows de algo que está en el disco, o de un tipo si solo se le da el nombre.
    fn theirs(path: &str, what: SHGFI_FLAGS) -> SHFILEINFOW {
        let (mut f, long) = (SHFILEINFOW::default(), size_of::<SHFILEINFOW>() as u32);
        unsafe { SHGetFileInfoW(&HSTRING::from(path), FILE_ATTRIBUTE_NORMAL, Some(&mut f), long, what) };
        f
    }

    #[test]
    fn en_el_mismo_orden_que_en_windows() {
        let mut dice = Dice(7);
        let of = |name: &str| {
            let mut to = vec![];
            key(name, &mut to);
            assert!(!to.is_empty(), "{name:?}");
            to
        };
        for _ in 0..40_000 {
            let (a, b) = (dice.name(), dice.name());
            let theirs = unsafe { StrCmpLogicalW(&HSTRING::from(&a), &HSTRING::from(&b)) };
            assert_eq!(of(&a).cmp(&of(&b)), theirs.cmp(&0), "{a:?} {b:?}");
        }
        // Lo más largo que puede ser un nombre.
        let long = "ñ".repeat(254);
        assert!(of(&format!("{long}a")) < of(&format!("{long}b")));
        // Detrás de lo que ya hubiera.
        let mut to = vec![7];
        key("a", &mut to);
        assert_eq!((to[0], &to[1..]), (7, &of("a")[..]));
    }

    #[test]
    fn los_tipos_se_llaman_y_se_esconden_como_en_windows() {
        let (_com, _alone) = (Com::new(), OPTIONS.lock());
        let (n, mut all, mut wrong) = (Names::default(), 0, vec![]);
        for i in 0.. {
            let (mut name, mut long) = ([0u16; 256], 256);
            let to = Some(PWSTR(name.as_mut_ptr()));
            if unsafe { RegEnumKeyExW(HKEY_CLASSES_ROOT, i, to, &mut long, None, None, None, None) }.is_err() {
                break;
            }
            let name = text(&name);
            // Lo que hay detrás del último punto es la extensión, y las de dos no cuentan.
            let Some(ext) = name.strip_prefix('.').filter(|e| !e.is_empty() && !e.contains(['.', ' '])) else {
                continue;
            };
            let ext = ext.to_lowercase();
            let of = theirs(&format!(r"C:\x\foto.{ext}"), SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME | SHGFI_DISPLAYNAME);
            assert_eq!(n.kind(&ext, false).0, text(&of.szTypeName), ".{ext}");
            all += 1;
            let mut one = Draft::new("");
            one.add(Raw { name: &format!("foto.{ext}"), ..Raw::default() });
            let list = one.finish(|e| n.kind(e, false), key);
            let ours = list.label(0, Show { hidden: false, guarded: false, exts: false });
            if ours != text(&of.szDisplayName) {
                wrong.push(ext);
            }
        }
        println!("de {all} tipos no se esconden igual {}: {wrong:?}", wrong.len());
        assert!(all > 300 && wrong.len() * 40 < all);
        for ext in ["txt", "jpg", "zip", "exe", "bat", "cmd", "ps1", "reg", "msi", "mp4", "png", "pdf", "html"] {
            assert!(n.kind(ext, false).1 && !wrong.iter().any(|w| w == ext), ".{ext}");
        }
        for ext in ["sys", "dll", "cpl", "ocx", "docx", "zzqq", "copia", "7", ""] {
            assert!(!n.kind(ext, false).1 && !wrong.iter().any(|w| w == ext), ".{ext}");
        }
        // Los que Windows no conoce se llaman por su extensión.
        assert_eq!((n.kind("zzqq", false).0.as_str(), n.kind("", true).0.as_str()), ("ZZQQ File", "Archivo"));
        assert_eq!(n.folder(false), text(&theirs(r"C:\Windows", SHGFI_TYPENAME).szTypeName));
    }

    #[test]
    fn las_carpetas_con_otro_nombre() {
        let _com = Com::new();
        let (n, place) = (Names::default(), Place::new("otros nombres"));
        // Una carpeta de dentro con su `desktop.ini`.
        let with = |name: &str, ini: &[u8]| {
            let folder = place.folder(name);
            place.file(&format!(r"{name}\desktop.ini"), ini);
            folder
        };
        let ini = |of: &str| format!("[.ShellClassInfo]\r\nLocalizedResourceName={of}\r\n");
        let desktop = ini(r"@%SystemRoot%\system32\shell32.dll,-21769");
        let one = with("Una", desktop.as_bytes());
        let read = FILE_ATTRIBUTE_READONLY;
        mark(&one, read);
        let theirs = text(&theirs(&one, SHGFI_DISPLAYNAME).szDisplayName);
        assert_ne!(theirs, "Una");
        assert_eq!(n.other(&one, read.0), Some(theirs.clone()));
        // Como lo guarda Windows: con dos bytes por letra.
        let wide: Vec<u8> =
            "\u{feff}".encode_utf16().chain(desktop.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let two = with("Dos", &wide);
        assert_eq!(n.other(&two, FILE_ATTRIBUTE_SYSTEM.0), Some(theirs));
        // Las que no llevan la marca no se miran, y las demás se miran una vez.
        assert_eq!(n.other(&two, FILE_ATTRIBUTE_HIDDEN.0), None);
        std::fs::remove_file(place.at(r"Una\desktop.ini")).unwrap();
        assert!(n.other(&one, read.0).is_some());
        n.forget();
        assert_eq!(n.other(&one, read.0), None);
        // Un nombre puesto por otro no vale, ni uno que no exista.
        for (i, of) in
            ["Documentos", r"@C:\x\malo.dll,-1", r"@%SystemRoot%\system32\shell32.dll,-64999", ""].iter().enumerate()
        {
            assert_eq!(n.other(&with(&i.to_string(), ini(of).as_bytes()), read.0), None, "{of}");
        }
        // Tampoco uno enorme, ni lo que está solo en la nube, ni lo que lleva a otro sitio.
        let big = format!("{desktop};{}", "x".repeat(INI as usize));
        assert_eq!(n.other(&with("Grande", big.as_bytes()), read.0), None);
        let away = with("Fuera", desktop.as_bytes());
        mark(&format!(r"{away}\desktop.ini"), FILE_ATTRIBUTE_OFFLINE);
        assert_eq!(n.other(&away, read.0), None);
        let link = place.folder("Enlace");
        std::os::windows::fs::symlink_file(place.at(r"Dos\desktop.ini"), place.at(r"Enlace\desktop.ini")).unwrap();
        assert_eq!(n.other(&link, read.0), None);
        mark(&one, FILE_ATTRIBUTE_NORMAL);
    }

    #[test]
    fn el_camino_con_los_nombres_de_windows() {
        let _com = Com::new();
        let n = Names::default();
        let docs = r"C:\Users\Public\Documents";
        let name = text(&theirs(docs, SHGFI_DISPLAYNAME).szDisplayName);
        assert_ne!(name, "Documents");
        let given = n.along(docs);
        assert_eq!(given.last(), Some(&(docs.to_string(), name)));
        // Las que se llaman igual no salen.
        assert!(given.iter().all(|(path, name)| !path.ends_with(&format!(r"\{name}"))));
        assert_eq!(n.along(r"C:\Windows\System32"), []);
        assert_eq!(n.along(r"C:\no está\nada"), []);
    }
}
