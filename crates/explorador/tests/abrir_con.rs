//! «Abrir con»: qué programas salen en el menú, con qué dibujo, y que abren lo que se ha elegido.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tessera_app::programs;
use tessera_app::win::{self, hwnd};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
use windows::core::HSTRING;

/// Cómo acaban los archivos de la prueba, y las ramas del registro en las que se apuntan los programas: los que se
/// instalan y los que se eligen a mano.
const EXT: &str = ".tessera9";
const CLASSES: &str = r"Software\Classes";
const CHOSEN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";
/// Lo último del menú, si se ha elegido uno solo.
const OTHER: &str = "Elegir otra aplicación…";

#[test]
fn se_abre_con_el_que_se_elige() {
    let dir = Place::new("explorador-abrir-con");
    let own = Place(dir.folder("cosas"));
    let (a, b) = (format!("a{EXT}"), format!("b c{EXT}"));
    [&a, &b, "otro.raro"].iter().for_each(|name| _ = own.file(name, "hola"));
    let mut all = Programs(vec![]);
    all.writes(&dir, "uno");
    all.writes(&dir, "dos");
    all.add("tres", r#"C:\Windows\System32\notepad.exe "%1""#);
    // Uno que ya no está, que no sale.
    all.add("cuatro", r#"C:\no\existe.exe "%1""#);
    set(&format!(r"{CLASSES}\{EXT}"), "", "Prueba.dos");
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), [&a, &b, "otro.raro"]);
    e.when("delante", |v| v["front"] == true);

    uno(&e, &own, &a);
    varios(&e, &own, [&a, &b]);
    otro_programa(&e, &own, &dir, &a, &mut all);
    a_mano(&e, &own, &dir, &a, &mut all);

    dir.is_silent(&["cosas", "tessera9", "otro.raro", "Programa", "uno.exe", "seis.exe", "abrir-con"]);
    drop(e);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Los que se han apuntado para abrir los de la prueba, por dónde. Se borran al acabar.
struct Programs(Vec<String>);

impl Programs {
    /// Como hacen al instalarse.
    fn add(&mut self, name: &str, command: &str) {
        let id = format!("Prueba.{name}");
        let own = format!(r"{CLASSES}\{id}");
        set(&format!(r"{own}\shell\open"), "FriendlyAppName", &format!("Programa {name}"));
        set(&format!(r"{own}\shell\open\command"), "", command);
        set(&format!(r"{CLASSES}\{EXT}\OpenWithProgids"), &id, "");
        self.0.push(own);
        tell();
    }

    /// Uno que escribe su nombre junto a cada archivo que abre.
    fn writes(&mut self, dir: &Place, name: &str) {
        self.add(name, &writer(dir, name).1);
    }

    /// Como hace Windows con uno que se elige en su ventana.
    fn choose(&mut self, dir: &Place, name: &str) -> PathBuf {
        let (exe, command) = writer(dir, name);
        let own = format!(r"{CLASSES}\Applications\{name}.exe");
        set(&format!(r"{own}\shell\open\command"), "", &command);
        let list = format!(r"{CHOSEN}\{EXT}\OpenWithList");
        set(&list, "a", &format!("{name}.exe"));
        set(&list, "MRUList", "a");
        self.0.push(own);
        tell();
        exe
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        let types = [CLASSES, CHOSEN].map(|own| format!(r"{own}\{EXT}"));
        for key in self.0.iter().chain(&types) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
        }
        tell();
    }
}

/// Un programa que escribe su nombre junto al archivo que abre, y cómo se le llama. Windows junta los que son el mismo.
fn writer(dir: &Place, name: &str) -> (PathBuf, String) {
    let exe = dir.at(&format!("{name}.exe"));
    std::fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();
    let command = format!(r#""{}" /c echo hola>"%1.{name}""#, exe.display());
    (exe, command)
}

fn set(key: &str, name: &str, value: &str) {
    let with: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let (from, long) = (Some(with.as_ptr().cast()), with.len() as u32 * 2);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, from, long) }.ok().unwrap();
}

/// Como avisa un instalador al acabar.
fn tell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Windows recuerda que se ha usado: ha dejado un acceso directo a él en su carpeta.
fn is_recent(name: &str) -> bool {
    let own: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let all = Path::new(&std::env::var_os("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent");
    let mut all = std::fs::read_dir(all).unwrap().flatten().filter_map(|f| std::fs::read(f.path()).ok());
    all.any(|link| link.windows(own.len()).any(|w| w == own))
}

/// Aprieta y suelta el botón derecho encima de uno. Devuelve lo primero que se ve del menú, y lo que se ha tardado en
/// saber con qué se abre.
fn menu(e: &Aparte, name: &str) -> Value {
    let i = names(&e.view()).iter().position(|n| *n == name).unwrap();
    let (x, y) = e.button(&act(Act::Item(i)));
    let start = Instant::now();
    right_click(x, y);
    let first = e.when("el menú", |v| !items(v).is_empty());
    println!("el menú, a los {:?}: {:?}", start.elapsed(), items(&first));
    e.when("los programas", |v| items(v).contains(&"Abrir con"));
    println!("con los programas, a los {:?}", start.elapsed());
    first
}

/// Lo que hay en el submenú.
fn offers(v: &Value) -> Vec<&Value> {
    v["menu"].as_array().map_or(vec![], |m| m.iter().filter(|i| i["level"] == 1).collect())
}

fn texts(v: &Value) -> Vec<&str> {
    offers(v).iter().map(|i| i["text"].as_str().unwrap()).collect()
}

/// Lo despliega y espera a que estén todos, cada uno con su dibujo.
fn unfold(e: &Aparte, name: &str) -> Vec<String> {
    e.choose("Abrir con");
    let is_drawn = |v: &Value| {
        let all: Vec<_> =
            offers(v).into_iter().filter(|i| i["text"].as_str().unwrap().starts_with("Programa")).collect();
        !all.is_empty() && all.iter().all(|i| i["image"] == true)
    };
    let v = e.when("con su dibujo", is_drawn);
    wait(300);
    capture(name);
    texts(&v).into_iter().map(String::from).collect()
}

/// Espera a que estén esos archivos, los borra y espera a que se vuelva a ver lo de antes.
fn written(e: &Aparte, own: &Place, by: &str, files: &[&str]) {
    let was: Vec<_> = files.iter().map(|f| own.at(&format!("{f}.{by}"))).collect();
    until(by, || was.iter().all(|f| f.exists()));
    e.when("delante", |v| v["front"] == true);
    was.iter().for_each(|f| std::fs::remove_file(f).unwrap());
    e.when("como antes", |v| names(v).len() == 3 && v["reading"] == false);
}

fn uno(e: &Aparte, own: &Place, a: &str) {
    assert!(!is_recent(a));
    menu(e, a);
    // El primero, el que los abre siempre.
    let all = unfold(e, "c-uno");
    assert_eq!(all, ["Programa dos", "Programa uno", "Programa tres", "", OTHER]);
    e.choose("Programa uno");
    written(e, own, "uno", &[a]);
    until("en los recientes", || is_recent(a));

    // Uno que enseña una ventana, que se queda delante.
    let first = menu(e, a);
    assert!(items(&first).contains(&"Abrir con"), "lo que ya se sabía sale desde el principio: {:?}", items(&first));
    e.choose("Abrir con");
    e.choose("Programa tres");
    until("su ventana", || win::title(hwnd(front())).starts_with(a));
    let h = front();
    capture("c-ventana");
    wait(1000);
    assert_eq!(front(), h);
    close(h);
    until("cerrada", || !visible(h));
    win::to_front(hwnd(e.hwnd));
    e.when("delante", |v| v["front"] == true);
}

fn varios(e: &Aparte, own: &Place, [a, b]: [&str; 2]) {
    assert!(!is_recent(b));
    pick(e, a);
    key(VK_CONTROL, true);
    let i = names(&e.view()).iter().position(|n| *n == b).unwrap();
    e.press(&act(Act::Item(i)));
    key(VK_CONTROL, false);
    e.when("los dos", |v| list(v, "picked") == [a, b]);
    menu(e, b);
    let all = unfold(e, "c-varios");
    assert_eq!(all, ["Programa dos", "Programa uno", "Programa tres"]);
    e.choose("Programa dos");
    written(e, own, "dos", &[a, b]);
    until("en los recientes", || is_recent(b));

    // Con otro que se abre con otras cosas no se ofrece.
    pick(e, a);
    key(VK_CONTROL, true);
    e.press(&act(Act::Item(2)));
    key(VK_CONTROL, false);
    let v = e.when("los dos", |v| list(v, "picked") == [a, "otro.raro"]);
    let (x, y) = e.button(&act(Act::Item(2)));
    right_click(x, y);
    let v = e.when("el menú", |now| !items(now).is_empty() && *now != v);
    assert!(!items(&v).iter().any(|t| t.starts_with("Abrir con")), "{:?}", items(&v));
    tap(VK_ESCAPE);
    e.when("sin menú", |v| items(v).is_empty());
}

/// Se instala uno mientras se está en otra ventana.
fn otro_programa(e: &Aparte, own: &Place, dir: &Place, a: &str, all: &mut Programs) {
    win::to_front(unsafe { GetShellWindow() });
    e.when("detrás", |v| v["front"] == false);
    all.writes(dir, "cinco");
    win::to_front(hwnd(e.hwnd));
    e.when("delante", |v| v["front"] == true);
    pick(e, a);
    menu(e, a);
    e.choose("Abrir con");
    // Con el submenú ya desplegado.
    e.when("el recién llegado", |v| texts(v).contains(&"Programa cinco"));
    e.choose("Programa cinco");
    written(e, own, "cinco", &[a]);
}

/// Uno que no se ha apuntado al instalarse: alguien lo eligió a mano. Como no se ha abierto nunca, Windows todavía no
/// sabe cómo se llama.
fn a_mano(e: &Aparte, own: &Place, dir: &Place, a: &str, all: &mut Programs) {
    win::to_front(unsafe { GetShellWindow() });
    e.when("detrás", |v| v["front"] == false);
    let exe = all.choose(dir, "seis");
    win::to_front(hwnd(e.hwnd));
    e.when("delante", |v| v["front"] == true);
    let name = programs::description(exe.to_str().unwrap()).unwrap();
    for _ in 0..2 {
        menu(e, a);
        e.choose("Abrir con");
        e.when("el elegido a mano", |v| texts(v).contains(&name.as_str()));
        capture("c-a-mano");
        e.choose(&name);
        written(e, own, "seis", &[a]);
    }
}
