//! Los tipos de archivo que se pueden crear con «Nuevo»: los que apuntan en el registro los programas instalados. No se
//! llama a ninguno.

use crate::here;
use crate::names::{indirect, value};
use crate::reader::is_near;
use std::path::Path;
use tessera_app::win;
use tessera_core::browse_menu::Fresh;
use tessera_core::deeds::Seed;
use tessera_core::folder::Kind;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{FOLDERID_CommonTemplates, FOLDERID_Templates};
use windows::core::{HSTRING, PCWSTR, PWSTR, s, w};

/// Los que enseña Windows, en el mismo orden, menos los que ejecutan algo para crearlos.
pub fn all() -> Vec<Fresh> {
    let own = [&FOLDERID_Templates, &FOLDERID_CommonTemplates].into_iter().filter_map(here::place);
    let windows = win::windows_dir().join("ShellNew").to_string_lossy().into_owned();
    within(HKEY_CLASSES_ROOT, &own.chain([windows]).collect::<Vec<_>>())
}

/// `models`, las carpetas en las que se buscan los modelos que se dan solo por su nombre.
fn within(root: HKEY, models: &[String]) -> Vec<Fresh> {
    let mut all = vec![];
    for i in 0.. {
        let (mut name, mut long) = ([0u16; 256], 256);
        let to = Some(PWSTR(name.as_mut_ptr()));
        if unsafe { RegEnumKeyExW(root, i, to, &mut long, None, None, None, None) } != ERROR_SUCCESS {
            break;
        }
        all.extend(one(root, &String::from_utf16_lossy(&name[..long as usize]), models));
    }
    all.sort_by(|a, b| a.kind.ext.cmp(&b.kind.ext));
    all
}

/// Uno, si su programa ha apuntado cómo se crea y Windows sabe cómo se llama.
fn one(root: HKEY, dotted: &str, models: &[String]) -> Option<Fresh> {
    let ext = dotted.strip_prefix('.').filter(|e| !e.is_empty() && !e.contains(['.', ' ']))?;
    let class = value(root, dotted, PCWSTR::null())?;
    let keys = [format!(r"{dotted}\{class}\ShellNew"), format!(r"{dotted}\ShellNew")];
    let (key, seed) = keys.iter().find_map(|key| Some((key, seed(root, key, models)?)))?;
    let name = value(root, &class, w!("FriendlyTypeName")).and_then(|name| indirect(&name));
    let name = name.or_else(|| value(root, &class, PCWSTR::null()))?;
    // Los que no están en otro archivo tampoco los usa Windows.
    let called = value(root, key, w!("ItemName")).filter(|name| name.starts_with('@'));
    let called = called.and_then(|name| indirect(&name));
    Some(Fresh::new(Kind::of(&ext.to_lowercase(), &name), called.as_deref(), seed))
}

/// Lo que lleva dentro uno nuevo.
fn seed(root: HKEY, key: &str, models: &[String]) -> Option<Seed> {
    let has = |key: &str, name: PCWSTR| {
        unsafe { RegGetValueW(root, &HSTRING::from(key), name, RRF_RT_ANY, None, None, None) }.is_ok()
    };
    let is_other = has(key, w!("Command")) || has(key, w!("Handler"));
    if is_other || has(&format!(r"{key}\Config"), w!("NoExtension")) {
        return None;
    }
    if has(key, w!("FileName")) {
        // Si el modelo no está, Windows lo crea vacío.
        return value(root, key, w!("FileName")).map_or(Some(Seed::Empty), |name| model(&name, models));
    }
    match data(root, key) {
        Some(bytes) if !bytes.is_empty() => Some(Seed::Bytes(bytes)),
        Some(_) => Some(Seed::Empty),
        None => has(key, w!("NullFile")).then_some(Seed::Empty),
    }
}

/// Los de la red no se usan: solo con mirar si están ya se saldría a ella.
fn model(name: &str, folders: &[String]) -> Option<Seed> {
    let is_there = |path: &String| Path::new(path).is_file();
    let found = if Path::new(name).has_root() || name.contains(':') {
        if !is_near(name) {
            return None;
        }
        Some(name.to_string()).filter(is_there)
    } else {
        folders.iter().map(|folder| format!(r"{folder}\{name}")).find(is_there)
    };
    Some(found.map_or(Seed::Empty, Seed::Like))
}

/// Si es un texto, con un byte por letra.
fn data(root: HKEY, key: &str) -> Option<Vec<u8>> {
    let mut k = HKEY::default();
    unsafe { RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_QUERY_VALUE, &mut k) }.ok().ok()?;
    let read = |to: Option<&mut Vec<u8>>, long: &mut u32| {
        let (mut what, how) = (REG_NONE, RRF_RT_REG_BINARY | RRF_RT_REG_SZ);
        let to = to.map(|to| to.as_mut_ptr().cast());
        let got = unsafe { RegGetValueA(k, None, s!("Data"), how, Some(&mut what), to, Some(long)) };
        got.is_ok().then_some(what)
    };
    let (mut bytes, mut long) = (vec![], 0);
    let what = read(None, &mut long).and_then(|_| {
        bytes.resize(long as usize, 0);
        read(Some(&mut bytes), &mut long)
    });
    let _ = unsafe { RegCloseKey(k) };
    bytes.truncate(long as usize);
    if what? != REG_BINARY {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        bytes.truncate(end);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Place;
    use std::time::Instant;

    /// Una rama de prueba: los tipos de verdad no se tocan.
    struct Branch {
        path: HSTRING,
        key: HKEY,
    }

    impl Branch {
        fn new(name: &str) -> Self {
            let path = HSTRING::from(format!(r"Software\Tessera-prueba-{name}-{}", std::process::id()));
            let mut key = HKEY::default();
            unsafe { RegCreateKeyW(HKEY_CURRENT_USER, &path, &mut key) }.ok().unwrap();
            Self { path, key }
        }

        fn bytes(&self, key: &str, name: &str, what: REG_VALUE_TYPE, bytes: &[u8]) {
            let (key, name, from) = (HSTRING::from(key), HSTRING::from(name), Some(bytes.as_ptr().cast()));
            unsafe { RegSetKeyValueW(self.key, &key, &name, what.0, from, bytes.len() as u32) }.ok().unwrap();
        }

        fn set(&self, key: &str, name: &str, what: REG_VALUE_TYPE, text: &str) {
            let wide: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            self.bytes(key, name, what, &wide);
        }

        /// Un tipo con su clase, y cómo se llama.
        fn kind(&self, ext: &str) {
            self.set(&format!(".{ext}"), "", REG_SZ, &format!("Clase.{ext}"));
            self.set(&format!("Clase.{ext}"), "", REG_SZ, &format!("Tipo {ext}"));
        }
    }

    impl Drop for Branch {
        fn drop(&mut self) {
            let _ = unsafe { (RegCloseKey(self.key), RegDeleteTreeW(HKEY_CURRENT_USER, &self.path)) };
        }
    }

    /// Lo mismo que crea Windows con lo mismo apuntado.
    #[test]
    fn con_que_empieza_uno_nuevo() {
        let (b, p) = (Branch::new("crear"), Place::new("modelos"));
        let folders = p.all(&["una", "otra"]);
        for name in [r"una\los dos.dat", r"otra\los dos.dat", r"otra\el otro.dat"] {
            p.file(name, "x");
        }
        let apart = p.file("aparte.dat", "x");
        let (like, bytes) = (|name| Some(Seed::Like(p.at(name))), |b: &[u8]| Some(Seed::Bytes(b.to_vec())));
        let (empty, none, windows) = (Some(Seed::Empty), None, win::windows_dir().join("win.ini"));
        let (far, lost) = (format!(r"\\localhost\{}", apart.replacen(':', "$", 1)), p.at("no está.dat"));
        // Dónde se apunta, qué, cómo y con qué.
        type Value<'a> = (&'a str, &'a str, REG_VALUE_TYPE, &'a str);
        let null = ("ShellNew", "NullFile", REG_SZ, "");
        fn file(name: &str) -> Value<'_> {
            ("ShellNew", "FileName", REG_SZ, name)
        }
        fn data(text: &str) -> Value<'_> {
            ("ShellNew", "Data", REG_BINARY, text)
        }
        let cases: &[(&[Value], Option<Seed>)] = &[
            (&[null], empty.clone()),
            (&[data("abc")], bytes(b"abc")),
            (&[("ShellNew", "Data", REG_SZ, r"{\rtf1 ñ}")], bytes(b"{\\rtf1 \xF1}")),
            (&[data("")], empty.clone()),
            (&[file(&apart)], like("aparte.dat")),
            (&[("ShellNew", "FileName", REG_EXPAND_SZ, r"%SystemRoot%\win.ini")], like(windows.to_str().unwrap())),
            // Si solo es un nombre, en la primera carpeta que lo tenga.
            (&[file("los dos.dat")], like(r"una\los dos.dat")),
            (&[file("el otro.dat")], like(r"otra\el otro.dat")),
            (&[file("no está.dat")], empty.clone()),
            (&[file(&lost), null], empty.clone()),
            (&[file("")], empty.clone()),
            (&[file(&far)], none.clone()),
            // Con más de una cosa.
            (&[file(&apart), data("abc"), null], like("aparte.dat")),
            (&[data("abc"), null], bytes(b"abc")),
            // Los que ejecutan algo o hacen algo que no es un archivo con esa extensión.
            (&[null, ("ShellNew", "Command", REG_SZ, "cmd.exe")], none.clone()),
            (&[null, ("ShellNew", "Handler", REG_SZ, "{…}")], none.clone()),
            (&[null, (r"ShellNew\Config", "NoExtension", REG_SZ, "")], none.clone()),
            (&[("ShellNew", "Otra cosa", REG_SZ, "")], none.clone()),
            // En su clase, que vale antes, y en otra.
            (&[data("fuera"), (r"Clase.{ext}\ShellNew", "Data", REG_BINARY, "dentro")], bytes(b"dentro")),
            (&[("ShellNew", "Otra cosa", REG_SZ, ""), (r"Clase.{ext}\ShellNew", "NullFile", REG_SZ, "")], empty),
            (&[(r"Otra.Clase\ShellNew", "NullFile", REG_SZ, "")], none),
        ];
        for (n, (values, _)) in cases.iter().enumerate() {
            let ext = format!("t{n}");
            b.kind(&ext);
            for (key, name, what, text) in *values {
                let key = format!(r".{ext}\{}", key.replace("{ext}", &ext));
                match *what == REG_BINARY {
                    true => b.bytes(&key, name, *what, text.as_bytes()),
                    false => b.set(&key, name, *what, text),
                }
            }
        }
        let all = within(b.key, &folders);
        for (n, (values, want)) in cases.iter().enumerate() {
            let got = all.iter().find(|f| f.kind.ext == format!("t{n}"));
            assert_eq!(got.map(|f| &f.seed), want.as_ref(), "{values:?}");
        }
    }

    #[test]
    fn cuales_salen_y_como_se_llaman() {
        let b = Branch::new("nombres");
        let blank = |ext: &str| b.set(&format!(r".{ext}\ShellNew"), "NullFile", REG_SZ, "");
        for ext in ["b", "A", "c", "d", "e", "f"] {
            b.kind(ext);
            blank(ext);
        }
        // Lo que se lee en la lista, si no es lo mismo.
        b.set("Clase.b", "FriendlyTypeName", REG_SZ, "El bonito");
        b.set("Clase.c", "FriendlyTypeName", REG_SZ, r"@C:\no está.dll,-1");
        // Cómo se llama uno nuevo.
        let text = r"@%SystemRoot%\system32\notepad.exe,-470";
        b.set(r".d\ShellNew", "ItemName", REG_EXPAND_SZ, text);
        b.set(r".e\ShellNew", "ItemName", REG_SZ, "Uno nuevo");
        b.set(r".f\ShellNew", "ItemName", REG_SZ, r"@C:\no está.dll,-1");
        // Windows no enseña los que no sabe qué son: sin clase, con una que no está y con una sin nombre.
        for ext in ["g", "h", "i"] {
            blank(ext);
        }
        b.set(".h", "", REG_SZ, "No está");
        b.set(".i", "", REG_SZ, "Clase.i");
        b.set("Clase.i", "Algo", REG_SZ, "x");
        // Y esto no son extensiones.
        for key in ["j", ".", ".tar.gz", ".con espacio"] {
            b.set(key, "", REG_SZ, "Clase.b");
            b.set(&format!(r"{key}\ShellNew"), "NullFile", REG_SZ, "");
        }
        let all = within(b.key, &[]);
        let got: Vec<_> = all.iter().map(|f| [&*f.kind.ext, &f.kind.name, &f.name]).collect();
        let want = [
            ["a", "Tipo A", "Tipo A.a"],
            ["b", "El bonito", "El bonito.b"],
            ["c", "Tipo c", "Tipo c.c"],
            ["d", "Tipo d", "New Text Document.d"],
            ["e", "Tipo e", "Tipo e.e"],
            ["f", "Tipo f", "Tipo f.f"],
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn los_de_verdad() {
        let start = Instant::now();
        let all = all();
        println!("{} tipos en {:?}: {all:#?}", all.len(), start.elapsed());
        let zip = [&b"PK\x05\x06"[..], &[0; 18]].concat();
        for (ext, name, called, seed) in [
            ("bmp", "Bitmap image", "New Bitmap Image.bmp", Seed::Empty),
            ("txt", "Text Document", "New Text Document.txt", Seed::Empty),
            ("zip", "Compressed (zipped) Folder", "New Compressed (zipped) Folder.zip", Seed::Bytes(zip)),
        ] {
            let own = all.iter().find(|f| f.kind.ext == ext).unwrap();
            assert_eq!((&*own.kind.name, &*own.name, &own.seed), (name, called, &seed));
        }
        // Los que hace Windows con un asistente o con otro programa.
        assert!(!all.iter().any(|f| ["lnk", "library-ms", "contact"].contains(&&*f.kind.ext)));
    }
}
