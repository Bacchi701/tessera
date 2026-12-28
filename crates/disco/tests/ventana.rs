//! El mapa del disco de principio a fin, con el programa de verdad y una carpeta de la que se sabe
//! todo.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use tessera_app::clipboard;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

const MB: u64 = 1 << 20;
/// Los colores del mapa en oscuro, como los da la pantalla.
const MEDIA: u32 = 0x338CED;
const PACKED: u32 = 0xE76624;

/// Una carpeta que se borra al terminar, con su nombre entero.
struct Place(PathBuf);

impl Place {
    fn new() -> Place {
        let dir = std::env::temp_dir().join(format!("disco-prueba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // La carpeta temporal puede venir abreviada, y sin `\\?\` es como se enseña.
        let long = dir.canonicalize().unwrap().display().to_string();
        Place(long.trim_start_matches(r"\\?\").into())
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn put(&self, name: &str, long: u64) -> PathBuf {
        let path = self.at(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![7; long as usize]).unwrap();
        path
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fill(dir: &Place) {
    dir.put(r"vídeos\viaje.mp4", 8 * MB);
    dir.put(r"vídeos\boda.mkv", 5 * MB);
    dir.put(r"vídeos\antiguos\playa.avi", 3 * MB);
    dir.put(r"copias\todo.zip", 6 * MB);
    dir.put(r"notas\carta.docx", MB);
    dir.put(r"notas\apuntes.pdf", MB / 2);
    dir.put("suelto.bin", 2 * MB);
    std::fs::create_dir(dir.at("vacía")).unwrap();
}

struct Mapa(Aparte);

impl Mapa {
    fn view(&self) -> Value {
        self.0.view()
    }
    fn when(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        until(what, || {
            last = self.view();
            f(&last)
        });
        last
    }
    /// Espera a que esté leído y quieto en la carpeta que se llama así.
    fn at(&self, name: &str) -> Value {
        let is_there = |v: &Value| v["chain"].as_array().and_then(|c| c.last()).is_some_and(|n| n == name);
        self.when(name, |v| is_there(v) && v["stage"] == "Done" && v["moves"] == false && v["waiting"] == false)
    }
    /// La caja del mapa que se llama así.
    fn cell(&self, name: &str) -> Value {
        let v = self.view();
        let found = v["cells"].as_array().unwrap().iter().find(|c| c["name"] == name);
        found.unwrap_or_else(|| panic!("no está {name} en el mapa: {v:#}")).clone()
    }
    /// Un punto del mapa que solo es de esa caja: si está abierta, el de su nombre.
    fn on(&self, name: &str) -> (i32, i32) {
        let c = self.cell(name);
        let r = rect(&c["rect"]);
        if c["open"] == true { (r.x + r.w / 2, r.y + 8) } else { (r.x + r.w / 2, r.bottom() - 9) }
    }
    fn row(&self, name: &str) -> Value {
        let v = self.view();
        let found = v["rows"].as_array().unwrap().iter().find(|c| c["name"] == name);
        found.unwrap_or_else(|| panic!("no está {name} en la lista: {v:#}")).clone()
    }
    fn button(&self, act: &str) -> (i32, i32) {
        let v = self.view();
        let b = v["buttons"].as_array().unwrap().iter().find(|b| b["act"] == act);
        rect(&b.unwrap_or_else(|| panic!("no está {act}: {v:#}"))["rect"]).center()
    }
}

fn names(v: &Value) -> Vec<String> {
    v["rows"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().into()).collect()
}

/// En la pantalla, una caja es de ese color.
fn is_painted(m: &Mapa, what: &str, name: &str, color: u32) {
    // Lo que hay bajo el puntero se aclara.
    glide((2, 2));
    let mut last = 0;
    until(what, || {
        let seen = pixels(&[m.on(name)])[0];
        if seen != last {
            println!("{name}, {seen:06x} de {color:06x}");
            last = seen;
        }
        (0..3).all(|i| ((seen >> (8 * i)) as u8).abs_diff((color >> (8 * i)) as u8) <= 8)
    });
}

/// En el menú abierto se puede mandar a la Papelera.
fn can_delete(v: &Value) -> bool {
    v["menu"].as_array().unwrap().iter().any(|i| i["text"].as_str().unwrap().contains("Papelera"))
}

fn binned() -> i64 {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut info) }.unwrap();
    info.i64NumItems
}

#[test]
fn ventana() {
    let dir = Place::new();
    fill(&dir);
    let start = Instant::now();
    let mut m = Mapa(Aparte::disco(DEFAULT, Some(&dir.0)));
    println!("la ventana sale en {:?}", start.elapsed());
    let root = dir.0.display().to_string();
    let v = m.at(&root);
    println!("y el mapa, en {:?}", start.elapsed());
    assert_eq!(names(&v), ["vídeos", "copias", "suelto.bin", "notas", "vacía"]);
    assert_eq!((&v["size"], &v["files"], &v["letter"]), (&json!(25 * MB + MB / 2), &json!(7), &Value::Null));
    assert!(v["disks"].as_array().unwrap().iter().any(|d| *d == "C"), "{v:#}");
    is_painted(&m, "el vídeo, de su color", "viaje.mp4", MEDIA);
    is_painted(&m, "el comprimido, del suyo", "todo.zip", PACKED);
    wait(300);
    capture("d-carpeta");

    mirar(&m, &root);
    con_el_teclado(&m, &root);
    los_mas_grandes(&m, &root);
    de_otro_tamano(&m, &root);
    leer_otra_vez(&m, &dir, &root);
    borrar(&m, &dir, &root);

    // Escape no la cierra: quita lo elegido. Al cerrarla no queda nada.
    tap(VK_ESCAPE);
    wait(300);
    assert!(m.0.child.try_wait().unwrap().is_none());
    close(m.0.hwnd);
    until_ms(1500, "proceso fuera", || m.0.child.try_wait().unwrap().is_some());
    drop(m);

    el_disco_entero();
}

/// Con el ratón: qué es cada caja, entrar, y volver por el camino de arriba.
fn mirar(m: &Mapa, root: &str) {
    glide(m.on("viaje.mp4"));
    m.when("lo que hay debajo", |v| v["under"] == "viaje.mp4");
    wait(200);
    capture("d-debajo");
    // Pulsar el nombre de una carpeta entra en ella, y se ve cómo se amplía.
    let (x, y) = m.on("vídeos");
    glide((x, y));
    m.when("su carpeta", |v| v["under"] == "vídeos");
    click(x, y);
    let v = m.at("vídeos");
    assert_eq!(names(&v), ["viaje.mp4", "boda.mkv", "antiguos"]);
    assert_eq!((&v["size"], &v["files"]), (&json!(16 * MB), &json!(3)));
    is_painted(m, "ampliada", "viaje.mp4", MEDIA);
    capture("d-dentro");
    // Un archivo de otra que está dentro lleva a la suya, con él elegido.
    let (x, y) = m.on("playa.avi");
    glide((x, y));
    click(x, y);
    let v = m.at("antiguos");
    assert_eq!((names(&v), &v["chosen"]), (vec!["playa.avi".into()], &json!("playa.avi")));
    assert!(!v["marked"].is_null(), "también se marca en el mapa");
    // Por el camino de arriba.
    let ids = |v: &Value| v["ids"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap()).collect::<Vec<_>>();
    let (x, y) = m.button(&format!("Go({})", ids(&v)[1]));
    glide((x, y));
    click(x, y);
    let v = m.at("vídeos");
    assert_eq!(v["chosen"], "antiguos", "se sabe de dónde se viene");
    // Desde la lista. Dos clics seguidos son uno: el segundo caería en lo de dentro.
    let (x, y) = rect(&m.row("antiguos")["rect"]).center();
    glide((x, y));
    click(x, y);
    click(x, y);
    let v = m.at("antiguos");
    assert_eq!(v["chosen"], Value::Null, "{v:#}");
    let (x, y) = m.button("Go(0)");
    glide((x, y));
    click(x, y);
    m.at(root);
}

fn con_el_teclado(m: &Mapa, root: &str) {
    let chosen = |name: &str| m.when(name, |v| v["chosen"] == name);
    tap(VK_ESCAPE);
    m.when("nada elegido", |v| v["chosen"].is_null());
    tap(VK_DOWN);
    chosen("vídeos");
    tap(VK_END);
    chosen("vacía");
    tap(VK_UP);
    chosen("notas");
    tap(VK_RETURN);
    let v = m.at("notas");
    assert_eq!(names(&v), ["carta.docx", "apuntes.pdf"]);
    tap(VK_BACK);
    let v = m.at(root);
    assert_eq!(v["chosen"], "notas");
    tap(VK_HOME);
    chosen("vídeos");
    tap(VK_RETURN);
    m.at("vídeos");
    chord(&[VK_MENU, VK_LEFT]);
    m.at(root);
    // Una carpeta vacía no tiene nada, y también se sale.
    tap(VK_END);
    chosen("vacía");
    tap(VK_RETURN);
    let v = m.at("vacía");
    assert!(names(&v).is_empty() && v["cells"].as_array().unwrap().is_empty(), "{v:#}");
    capture("d-vacia");
    tap(VK_BACK);
    m.at(root);
}

/// La lista de los archivos más grandes de todo lo leído.
fn los_mas_grandes(m: &Mapa, root: &str) {
    chord(&[VK_CONTROL, VK_TAB]);
    let v = m.when("los más grandes", |v| v["tab"] == "Largest" && v["rows"].as_array().unwrap().len() == 7);
    assert_eq!(names(&v)[..4], ["viaje.mp4", "todo.zip", "boda.mkv", "playa.avi"]);
    assert_eq!(v["rows"][3]["note"], format!(r"{root}\vídeos\antiguos"));
    wait(300);
    capture("d-grandes");
    let (x, y) = rect(&m.row("playa.avi")["rect"]).center();
    glide((x, y));
    click(x, y);
    m.when("elegido", |v| v["chosen"] == "playa.avi" && !v["marked"].is_null());
    wait(700);
    // Con doble clic se va a donde está.
    click(x, y);
    click(x, y);
    let v = m.at("antiguos");
    assert_eq!((&v["tab"], &v["chosen"]), (&json!("Here"), &json!("playa.avi")));
    // Atrás dos veces seguidas son dos.
    click_back();
    click_back();
    m.at(root);
}

/// El mapa se rehace con el tamaño nuevo, y no se queda estirado.
fn de_otro_tamano(m: &Mapa, root: &str) {
    let h = hwnd(m.0.hwnd);
    let before = win::window_rect(h).unwrap();
    let size = |w: i32, h: i32| {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(hwnd(m.0.hwnd), None, before.x, before.y, w, h, flags) }.unwrap();
        let v = m.when("a su medida", |v| v["waiting"] == false && v["moves"] == false && v["map"] == v["image"]);
        assert_eq!(v["chain"][0], root);
        v
    };
    // Sin sitio para la lista.
    let v = size(560, 460);
    assert!(v["rows"][0]["rect"].is_null(), "{v:#}");
    is_painted(m, "en su sitio", "viaje.mp4", MEDIA);
    wait(300);
    capture("d-estrecha");
    let v = size(before.w, before.h);
    assert!(!v["rows"][0]["rect"].is_null());
    is_painted(m, "como antes", "todo.zip", PACKED);
}

/// Con F5 se ve lo que haya cambiado, sin salir de donde se está.
fn leer_otra_vez(m: &Mapa, dir: &Place, root: &str) {
    let (x, y) = m.on("vídeos");
    glide((x, y));
    click(x, y);
    m.at("vídeos");
    dir.put(r"vídeos\nuevo.mp4", 20 * MB);
    tap(VK_F5);
    let v = m.when("lo nuevo", |v| v["rows"][0]["name"] == "nuevo.mp4" && v["stage"] == "Done");
    assert_eq!(v["chain"], json!([root, "vídeos"]));
    let v = m.at("vídeos");
    assert_eq!((names(&v).len(), &v["size"]), (4, &json!(36 * MB)));
    tap(VK_BROWSER_BACK);
    m.at(root);
}

/// Con el menú y con la tecla, y siempre con una pregunta de por medio.
fn borrar(m: &Mapa, dir: &Place, root: &str) {
    let (x, y) = m.on("todo.zip");
    glide((x, y));
    right_click(x, y);
    m.when("el menú", |v| !v["menu"].is_null());
    tap(VK_ESCAPE);
    m.when("sin menú", |v| v["menu"].is_null());
    // Otro enseguida y en el mismo sitio.
    right_click(x, y);
    let v = m.when("el menú otra vez", |v| !v["menu"].is_null());
    assert!(can_delete(&v), "{v:#}");
    wait(300);
    capture("d-menu");
    m.0.choose("Copiar la ruta");
    let zip = dir.at(r"copias\todo.zip");
    until("la ruta", || clipboard::paste(HWND::default(), clipboard::LINE) == zip.display().to_string());

    // La pregunta sale en otro proceso y delante.
    let asks = || win::class(hwnd(front())) == "#32770";
    let before = binned();
    let ask = |path: &Path| {
        let (x, y) = m.on("todo.zip");
        glide((x, y));
        right_click(x, y);
        m.0.choose("Mandar a la Papelera");
        until("la pregunta", asks);
        wait(300);
        assert!(path.exists());
    };
    ask(&zip);
    capture("d-pregunta");
    // De serie, que no.
    tap(VK_RETURN);
    until("sin pregunta", || front() == m.0.hwnd);
    wait(300);
    assert!(zip.exists() && binned() == before);
    ask(&zip);
    tap(VK_LEFT);
    tap(VK_RETURN);
    until("fuera", || !zip.exists());
    let v = m.when("ya no cuenta", |v| v["size"] == json!(39 * MB + MB / 2) && v["waiting"] == false);
    assert_eq!((binned(), &v["files"]), (before + 1, &json!(7)));
    println!("aviso: {}", v["note"]);
    assert!(v["note"].as_str().unwrap().contains("todo.zip"), "{v:#}");
    m.at(root);
    // El puntero se quedó donde estaba el menú, y puede ser encima de la lista.
    glide(rect(&m.view()["map"]).center());
    m.when("de más a menos", |v| names(v) == ["vídeos", "suelto.bin", "notas", "copias", "vacía"]);
    wait(300);
    capture("d-borrado");

    // Lo del sistema ni se ofrece.
    let own = dir.at("suelto.bin");
    let mark = |what| unsafe { SetFileAttributesW(&HSTRING::from(own.as_path()), what) }.unwrap();
    mark(FILE_ATTRIBUTE_SYSTEM);
    let (x, y) = rect(&m.row("suelto.bin")["rect"]).center();
    glide((x, y));
    right_click(x, y);
    let v = m.when("el menú", |v| !v["menu"].is_null());
    assert!(!can_delete(&v), "{v:#}");
    tap(VK_ESCAPE);
    mark(FILE_ATTRIBUTE_NORMAL);
    m.when("sin menú", |v| v["menu"].is_null());

    // Ni un nombre que Windows cambiaría por su cuenta: quitaría el punto y se borraría otra cosa.
    let odd = |name: &str| PathBuf::from(format!(r"\\?\{}", dir.at(name).display()));
    for (name, long) in [("raro", MB), ("raro.", 3 * MB)] {
        std::fs::write(odd(name), vec![7; long as usize]).unwrap();
    }
    tap(VK_F5);
    let is_there = |v: &Value| names(v).iter().any(|n| n == "raro.") && v["stage"] == "Done" && v["waiting"] == false;
    m.when("los raros", is_there);
    for (name, can) in [("raro.", false), ("raro", true)] {
        let (x, y) = rect(&m.row(name)["rect"]).center();
        glide((x, y));
        right_click(x, y);
        let v = m.when("el menú", |v| !v["menu"].is_null());
        assert_eq!(can_delete(&v), can, "{name}: {v:#}");
        tap(VK_ESCAPE);
        m.when("sin menú", |v| v["menu"].is_null());
    }
    // Tampoco pidiéndoselo directamente.
    let mut direct = Command::new(exe("tessera-disco.exe"));
    direct.args(["--papelera", "5", "-"]).arg(dir.at("raro."));
    assert_eq!(direct.status().unwrap().code(), Some(1));
    for name in ["raro", "raro."] {
        std::fs::remove_file(odd(name)).unwrap();
    }
}

/// Sin decirle nada, el disco de Windows. Mientras lo lee ya se puede mirar, y cerrarla no espera.
fn el_disco_entero() {
    let start = Instant::now();
    let mut m = Mapa(Aparte::disco(DEFAULT, None));
    let v = m.when("el primer mapa", |v| !v["cells"].as_array().unwrap().is_empty());
    println!("el primer mapa del disco entero, en {:?}: {} de {}", start.elapsed(), v["read"], v["used"]);
    assert_eq!((&v["letter"], &v["chain"][0]), (&json!("C"), &json!("C:")));
    assert!(v["used"].as_u64().unwrap() > 1 << 30);
    m.when("la carpeta de Windows", |v| names(v).iter().any(|n| n == "Windows"));
    // Con el puntero encima, las filas no cambian de sitio mientras se lee: se pulsa lo que se ve.
    let on = |name| rect(&m.row(name)["rect"]).center();
    glide(on("Windows"));
    let shown = m.when("el puntero en la lista", |v| v["steady"] == true);
    if shown["stage"] == "Reading" {
        assert!(shown["folders"].as_u64().unwrap() > 1);
        let was = names(&m.view());
        wait(1500);
        capture("d-leyendo");
        assert_eq!(names(&m.view())[..was.len()], was);
    }
    // Y al apartarlo van de más a menos.
    glide(rect(&m.view()["map"]).center());
    m.when("en su orden", |v| {
        v["steady"] == false && v["rows"].as_array().unwrap().is_sorted_by_key(|r| !r["size"].as_u64().unwrap())
    });
    glide(on("Windows"));
    m.when("otra vez en la lista", |v| v["steady"] == true);
    let (x, y) = on("Windows");
    glide((x, y));
    click(x, y);
    m.when("dentro de Windows", |v| v["chain"] == json!(["C:", "Windows"]));
    wait(1000);
    capture("d-windows");
    // Ni con todo leído se ofrece borrar nada de ahí.
    let r = rect(&m.view()["rows"][0]["rect"]);
    right_click(r.center().0, r.center().1);
    let v = m.when("el menú", |v| !v["menu"].is_null());
    assert!(!can_delete(&v), "{v:#}");
    tap(VK_ESCAPE);
    // La ventana se va enseguida. Al proceso puede quedarle algo a medias con el disco, y Windows no lo
    // quita hasta que el disco contesta.
    close(m.0.hwnd);
    until_ms(1500, "ventana fuera", || !visible(m.0.hwnd));
    until_ms(10_000, "proceso fuera", || m.0.child.try_wait().unwrap().is_some());
}
