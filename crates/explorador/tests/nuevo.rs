//! «Nuevo», con los tipos de archivo que apuntan en el registro los programas instalados: cuáles salen, con qué dibujo
//! y qué se crea.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::path::Path;
use std::time::Instant;
use tessera_core::browse_menu::{Act, Menu};
use tessera_core::config::DEFAULT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

/// Los tipos de la prueba y cómo se llaman. El último se instala con la ventana abierta.
const KINDS: [(&str, &str); 3] =
    [("tessera1", "Con sus datos"), ("tessera2", "Como un modelo"), ("tessera3", "Recién llegado")];
/// Lo primero del menú, y debajo de la línea los dos nuestros entre los que trae Windows.
const FIRST: [&str; 4] = ["Carpeta", "Documento de texto", "Acceso directo…", ""];
const THEN: [&str; 4] = ["Bitmap image", KINDS[0].1, KINDS[1].1, "Compressed (zipped) Folder"];

#[test]
fn se_crea_lo_que_apuntan_los_programas() {
    let dir = Place::new("explorador-nuevo");
    let own = Place(dir.folder("cosas"));
    own.file("a.txt", "a");
    let like: Vec<_> = dir.file("modelo.dat", "el modelo").to_str().unwrap().encode_utf16().collect();
    let like: Vec<_> = like.into_iter().chain([0]).flat_map(u16::to_le_bytes).collect();
    let _one = Kind::new(KINDS[0], "Data", REG_BINARY, b"dato\0s");
    let _two = Kind::new(KINDS[1], "FileName", REG_SZ, &like);
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ["a.txt"]);
    e.when("delante", |v| v["front"] == true);

    en_la_carpeta(&e, &own);
    con_su_boton(&e, &own);
    un_acceso_directo(&e, &own);

    dir.is_silent(&["cosas", "a.txt", "tessera1", "Con sus", "modelo", "explorador-nuevo"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Un tipo de archivo, como lo apunta un programa al instalarse. Se borra al acabar.
struct Kind(&'static str);

impl Kind {
    fn new((ext, called): (&'static str, &str), name: &str, what: REG_VALUE_TYPE, with: &[u8]) -> Self {
        let own = Self(ext);
        let text = |t: &str| t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        own.set(&format!(r".{ext}\ShellNew"), name, what, with);
        own.set(&format!("Prueba.{ext}"), "", REG_SZ, &text(called));
        own.set(&format!(".{ext}"), "", REG_SZ, &text(&format!("Prueba.{ext}")));
        own
    }

    fn set(&self, key: &str, name: &str, what: REG_VALUE_TYPE, with: &[u8]) {
        let (key, name) = (HSTRING::from(format!(r"Software\Classes\{key}")), HSTRING::from(name));
        let (from, long) = (Some(with.as_ptr().cast()), with.len() as u32);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, what.0, from, long) }.ok().unwrap();
    }
}

impl Drop for Kind {
    fn drop(&mut self) {
        for key in [format!(".{}", self.0), format!("Prueba.{}", self.0)] {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"Software\Classes\{key}"))) };
        }
    }
}

/// Lo que se puede crear, según el menú abierto.
fn offers(v: &Value) -> Vec<&str> {
    let all = items(v);
    all.iter().position(|t| *t == FIRST[0]).map_or(vec![], |i| all[i..].to_vec())
}

/// Están todos los que tienen que estar, en orden. Entre ellos puede haber otros que traiga la máquina.
fn has_all(v: &Value) -> bool {
    let all = offers(v);
    all.starts_with(&FIRST) && all.into_iter().filter(|t| THEN.contains(t)).eq(THEN)
}

/// Cada uno con su dibujo.
fn is_drawn(v: &Value) -> bool {
    let is_there = |i: &&Value| offers(v).contains(&i["text"].as_str().unwrap()) && i["text"] != "";
    has_all(v) && v["menu"].as_array().unwrap().iter().filter(is_there).all(|i| i["image"] == true)
}

/// Se está escribiendo el nombre de uno nuevo. Windows puede no enseñar su extensión.
fn is_named(v: &Value, name: &str, ext: &str) -> bool {
    let own = v["field"].as_str().map(|f| f.trim_end_matches(&format!(".{ext}")));
    v["focus"] == "Field(Name)" && own == Some(name)
}

/// Con el botón derecho, en un hueco. Es lo primero que se hace: aún no se sabe qué hay, ni se tienen los dibujos.
fn en_la_carpeta(e: &Aparte, own: &Place) {
    let r = e.place(&act(Act::List)).unwrap();
    right_click(r.center().0, r.bottom() - 60);
    e.choose("Nuevo");
    let v = e.when("desplegado", |v| !offers(v).is_empty());
    println!("al desplegarlo: {:?}, y con los dibujos: {}", offers(&v), is_drawn(&v));
    let v = e.when("todos, con su dibujo", is_drawn);
    let all: Vec<_> = items(&v).into_iter().map(String::from).collect();
    wait(300);
    capture("n-carpeta");
    // Sigue desplegado aunque lleguen otras imágenes, como la de un archivo que no estaba.
    own.file("b.raro", "b");
    let v = e.when("el otro archivo", |v| names(v) == ["a.txt", "b.raro"] && v["missing"] == 0);
    assert_eq!(items(&v), all);
    std::fs::remove_file(own.at("b.raro")).unwrap();
    e.when("sin él", |v| names(v) == ["a.txt"]);
    assert_eq!(items(&e.view()), all);

    let (ext, name) = KINDS[1];
    e.choose(name);
    e.when("con el nombre por escribir", |v| is_named(v, name, ext));
    tap(VK_ESCAPE);
    let file = format!("{name}.{ext}");
    let v = are(e, own, "", &["a.txt", &file]);
    assert_eq!((list(&v, "picked"), own.read(&file).as_deref()), (vec![&*file], Some("el modelo")));
    back(e, VK_Z, &format!("Deshecho: crear «{file}»"));
    are(e, own, "", &["a.txt"]);
}

/// Con el botón «Nuevo», y con uno más desde que se miró.
fn con_su_boton(e: &Aparte, own: &Place) {
    let _three = Kind::new(KINDS[2], "NullFile", REG_SZ, &[0, 0]);
    let start = Instant::now();
    e.press(&act(Act::Menu(Menu::New)));
    let v = e.when("el menú", |v| !offers(v).is_empty());
    println!("en {:?}: {:?}", start.elapsed(), offers(&v));
    assert!(is_drawn(&v), "lo que ya se sabía sale desde el principio: {:#}", v["menu"]);
    let v = e.when("el recién llegado", |v| offers(v).contains(&KINDS[2].1));
    println!("y en {:?}: {:?}", start.elapsed(), offers(&v));
    e.when("con su dibujo", is_drawn);
    wait(300);
    capture("n-boton");

    let (ext, name) = KINDS[0];
    e.choose(name);
    e.when("con el nombre por escribir", |v| is_named(v, name, ext));
    write("uno");
    tap(VK_RETURN);
    let file = format!("uno.{ext}");
    let v = are(e, own, "", &["a.txt", &file]);
    assert_eq!((list(&v, "picked"), own.read(&file).as_deref()), (vec![&*file], Some("dato\0s")));
    back(e, VK_Z, &format!("Deshecho: cambiar el nombre de «{name}.{ext}»"));
    back(e, VK_Z, &format!("Deshecho: crear «{name}.{ext}»"));
    are(e, own, "", &["a.txt"]);
}

/// Lo hace el asistente de Windows en otra parte, y al acabar llega a la carpeta.
fn un_acceso_directo(e: &Aparte, own: &Place) {
    const TO: &str = r"C:\Windows\notepad.exe";
    let ask = || {
        e.press(&act(Act::Menu(Menu::New)));
        e.choose(FIRST[2]);
        let start = Instant::now();
        let q = Question::new("Create Shortcut");
        println!("el asistente, en {:?}: {:?}", start.elapsed(), q.reads());
        wait(300);
        q
    };
    let next = |q: &Question| {
        write(TO);
        q.press("Next");
        until("el nombre", || q.reads().iter().any(|t| t == "Finish"));
        wait(300);
    };
    let end = |q: &Question, button: &str| {
        q.press(button);
        let start = Instant::now();
        q.is_gone();
        e.when("delante otra vez", |v| v["front"] == true);
        start
    };
    // Con el nombre que propone, y después con el del archivo que se le da para que lo escriba.
    for (name, file) in [(None, "notepad.lnk"), (Some("Nuevo"), "Nuevo.lnk")] {
        let q = ask();
        next(&q);
        if let Some(name) = name {
            chord(&[VK_CONTROL, VK_A]);
            write(name);
        }
        are(e, own, "", &["a.txt"]);
        capture("n-asistente");
        let start = end(&q, "Finish");
        let v = e.when(file, |v| list(v, "picked") == [file]);
        println!("en su carpeta a los {:?}: {:?}", start.elapsed(), names(&v));
        let v = are(e, own, "", if name.is_some() { &["a.txt", "Nuevo.lnk"] } else { &["a.txt", "notepad.lnk"] });
        assert_eq!(v["focus"], "List", "ya tiene nombre");
        assert_eq!(leads(&own.at(file)), TO);
        back(e, VK_Z, &format!("Deshecho: crear «{file}»"));
        are(e, own, "", &["a.txt"]);
    }
    // Si se deja a medias, no queda nada.
    for is_late in [false, true] {
        let q = ask();
        if is_late {
            next(&q);
        }
        end(&q, "Cancel");
        wait(500);
        let v = are(e, own, "", &["a.txt"]);
        // Puede leerse aún lo último que se ha deshecho.
        let told = v["note"].as_str().unwrap_or_default();
        assert!(told.is_empty() || told.starts_with("Deshecho: "), "{told}");
    }
    no_nests();
}

/// A dónde lleva un acceso directo.
fn leads(path: &Path) -> String {
    let mut to = [0u16; 300];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.cast::<IPersistFile>().unwrap().Load(&HSTRING::from(path), STGM_READ).unwrap();
        l.GetPath(&mut to, std::ptr::null_mut(), 0).unwrap();
    }
    String::from_utf16_lossy(to.split(|u| *u == 0).next().unwrap())
}
