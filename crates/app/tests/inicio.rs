//! El inicio: qué enseña y en qué orden, y cómo se recorre y se cambia con el ratón y
//! el teclado.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tessera_app::win::{self, id};
use tessera_core::catalog::Group;
use tessera_core::config::DEFAULT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Un Steam de mentira con sus juegos en dos discos.
struct Steam {
    dir: PathBuf,
    before: Option<Vec<u16>>,
}

const KEY: windows::core::PCWSTR = w!(r"Software\Valve\Steam");
const PATH: windows::core::PCWSTR = w!("SteamPath");

fn point_steam(to: &[u16]) {
    let data = Some(to.as_ptr() as _);
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, PATH, REG_SZ.0, data, to.len() as u32 * 2) };
    assert!(r.is_ok());
}

fn manifest(dir: &Path, app: u32, name: &str, state: u32) {
    std::fs::create_dir_all(dir).unwrap();
    let text = format!(
        "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{state}\"\n}}\n"
    );
    std::fs::write(dir.join(format!("appmanifest_{app}.acf")), text).unwrap();
}

/// Un cuadro de un color, que para Windows es una imagen aunque se llame de otro modo.
fn picture(path: &Path, color: [u8; 3]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let (side, size) = (32u32, 32 * 32 * 3u32);
    let mut out = b"BM".to_vec();
    for v in [size + 54, 0, 54, 40, side, side, 24 << 16 | 1, 0, size, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(color.repeat((side * side) as usize));
    std::fs::write(path, out).unwrap();
}

impl Steam {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("tessera-steam-{}", std::process::id()));
        let other = dir.join("otro disco");
        manifest(&dir.join("steamapps"), 10, "Juego de prueba", 4);
        manifest(&dir.join("steamapps"), 228980, "Steamworks Common Redistributables", 4);
        manifest(&dir.join("steamapps"), 30, "Juego a medio bajar", 1026);
        manifest(&other.join("steamapps"), 20, "Ábaco & \\\"Compañía\\\"", 6);
        let cache = dir.join(r"appcache\librarycache");
        picture(&cache.join(r"10\0123456789abcdef0123456789abcdef01234567.jpg"), [0x20, 0x80, 0xF0]);
        picture(&cache.join(r"10\header.jpg"), [0, 0, 0xFF]);
        picture(&cache.join("20_icon.jpg"), [0x40, 0xC0, 0x40]);
        let path = |p: &Path| p.display().to_string().replace('\\', "\\\\");
        let list = format!(
            "\"libraryfolders\"\n{{\n\"0\" {{ \"path\" \"{}\" }}\n\"1\" {{ \"path\" \"{}\" }}\n\"2\" {{ \"path\" \"\\\\\\\\servidor\\\\red\" }}\n}}",
            path(&dir),
            path(&other)
        );
        std::fs::write(dir.join(r"steamapps\libraryfolders.vdf"), list).unwrap();

        let (mut buf, mut n) = ([0u16; 512], 1024u32);
        let to = Some(buf.as_mut_ptr() as _);
        let old = unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, PATH, RRF_RT_REG_SZ, None, to, Some(&mut n)) };
        let before = old.is_ok().then(|| buf[..n as usize / 2].to_vec());
        // Steam lo guarda con barras normales.
        point_steam(&win::wide(&dir.display().to_string().replace('\\', "/")));
        Self { dir, before }
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        match &self.before {
            Some(old) => point_steam(old),
            None => drop(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, PATH) }),
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wheel(turns: f32) {
    let mi = MOUSEINPUT { dwFlags: MOUSEEVENTF_WHEEL, mouseData: (turns * -120.0) as i32 as u32, ..Default::default() };
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
}

struct Section {
    title: String,
    items: Vec<String>,
    /// Cuántos hay y si está plegada.
    fold: Option<(u64, bool)>,
}

fn sections(shows: &Value) -> Vec<Section> {
    let one = |s: &Value| Section {
        title: s["title"].as_str().unwrap().into(),
        items: s["items"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().into()).collect(),
        fold: s["fold"].as_array().map(|f| (f[0].as_u64().unwrap(), f[1].as_bool().unwrap())),
    };
    shows["sections"].as_array().unwrap().iter().map(one).collect()
}

#[test]
fn inicio() {
    let _steam = Steam::new();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = window("una ventana", false);
    until("mosaico", || settled(&t, a));
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    let toggle = |open: bool| {
        tap(VK_LWIN);
        until("inicio", || if open { panel().is_some_and(|p| p == front()) } else { panel().is_none() });
        wait(350);
    };
    let still = || {
        // La pregunta puede adelantarse a la tecla o a la rueda que lo pone en marcha.
        wait(60);
        until("quieto", || state()["moving"] == false);
    };
    let place = |does: &str| {
        let s = state();
        s["buttons"].as_array().unwrap().iter().find(|b| b["does"] == does).map(|b| rect(&b["rect"]))
    };
    // Número con el que se elige un programa: el primero que se llame así.
    let number = |name: &str| {
        let all: Vec<String> = sections(&state()["shows"]).into_iter().flat_map(|s| s.items).collect();
        all.iter().position(|n| n == name)
    };
    let now = || sections(&state()["shows"]);

    toggle(true);
    capture("inicio");
    let first = now();
    for s in &first {
        println!("{} {:?}: {}", s.title, s.fold, s.items.join(", "));
    }

    // Fijados y más usados arriba; debajo, los grupos en su orden y con sus programas
    // en orden alfabético; las herramientas de Windows, aparte y plegadas.
    assert_eq!(first[0].title, "Fijados");
    let titles = Group::ALL.map(|g| g.title(true));
    let groups: Vec<&Section> = first.iter().filter(|s| s.fold.is_some()).collect();
    let order: Vec<usize> = groups.iter().map(|s| titles.iter().position(|t| *t == s.title).unwrap()).collect();
    assert!(order.is_sorted(), "{order:?}");
    assert!(first.iter().rev().take(groups.len()).all(|s| s.fold.is_some()), "los grupos van al final");
    let tools = groups.last().unwrap();
    assert_eq!(tools.title, "Herramientas de Windows");
    assert!(tools.items.is_empty() && tools.fold.unwrap().0 > 5 && tools.fold.unwrap().1, "plegadas");
    let total: u64 = groups.iter().map(|s| s.fold.unwrap().0).sum();
    assert_eq!(total, state()["installed"].as_u64().unwrap(), "cada programa, en un grupo y solo en uno");
    for s in &groups[..groups.len() - 1] {
        assert_eq!(s.items.len() as u64, s.fold.unwrap().0);
        let names: Vec<String> = s.items.iter().map(|n| tessera_core::search::fold(n)).collect();
        assert!(names.is_sorted(), "{names:?}");
    }
    let games = groups.iter().find(|s| s.title == "Juegos").expect("los juegos de Steam");
    assert_eq!(games.items, ["Ábaco & \"Compañía\"", "Juego de prueba"]);

    // La rueda mueve la lista poco a poco y llega hasta el final.
    let bar = win::screens()[0].full;
    let list = place("Pick(0)").or_else(|| place("Fold(Games)")).unwrap();
    let _ = unsafe { SetCursorPos(list.x + 40, list.y + 20) };
    let scroll = || state()["shows"]["scroll"].as_f64().unwrap();
    let most = state()["shows"]["most"].as_f64().unwrap();
    println!("la lista puede subir {most} en una pantalla de {bar:?}");
    if most > 0.0 {
        wheel(1.0);
        until("empieza a moverse", || scroll() > 0.0);
        still();
        let one = scroll();
        assert!((one - most.min(102.0)).abs() < 1.0, "{one}");
        for _ in 0..12 {
            wheel(4.0);
        }
        still();
        assert_eq!(scroll(), most, "llega al final y no pasa de él");
        wait(300);
        capture("final");
        for _ in 0..12 {
            wheel(-4.0);
        }
        still();
        assert_eq!(scroll(), 0.0);
    }

    // Pulsar un título despliega el grupo, y lo que asoma se ve.
    tap(VK_END);
    tap(VK_END);
    for _ in 0..3 {
        wheel(2.0);
    }
    still();
    let (x, y) = place("Fold(Windows)").expect("el título está a la vista").center();
    click(x, y);
    until("desplegado", || !now().last().unwrap().fold.unwrap().1);
    still();
    wait(300);
    capture("herramientas");
    let open = now();
    let last = open.last().unwrap();
    assert_eq!(last.items.len() as u64, last.fold.unwrap().0);
    let at = open.iter().map(|s| s.items.len()).sum::<usize>() - last.items.len();
    assert!(place(&format!("Pick({at})")).is_some(), "se ve el primero");

    // Con el teclado se llega a todos y lo elegido siempre se ve.
    let selected = || state()["shows"]["selected"].as_u64();
    tap(VK_HOME);
    tap(VK_HOME);
    until("el primero", || selected() == Some(0));
    for _ in 0..12 {
        tap(VK_DOWN);
        let i = selected().unwrap();
        still();
        assert!(place(&format!("Pick({i})")).is_some_and(|r| r.h > 20), "{i}");
    }
    tap(VK_END);
    still();
    assert_eq!(selected(), Some(at as u64 + last.items.len() as u64 - 1));
    capture("teclado");

    // Clic derecho en un juego: se fija arriba.
    tap(VK_HOME);
    still();
    let game = || number("Juego de prueba").unwrap();
    if place(&format!("Pick({})", game())).is_none() {
        wheel(2.0);
        still();
    }
    let options = |name: &str, keys: &[VIRTUAL_KEY], picture: &str| {
        let r = place(&format!("Pick({})", number(name).unwrap())).unwrap();
        click_with([MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP], r.x + 20, r.y + r.h / 2);
        let menu = || unsafe { FindWindowW(w!("#32768"), None) }.is_ok_and(|h| visible(id(h)));
        until("menú", menu);
        for (i, k) in keys.iter().enumerate() {
            tap(*k);
            if i + 2 == keys.len() {
                wait(300);
                capture(picture);
            }
        }
        until("menú cerrado", || !menu());
    };
    options("Juego de prueba", &[VK_DOWN, VK_DOWN, VK_RETURN], "menu");
    until("fijado", || now()[0].items.contains(&"Juego de prueba".to_string()));
    assert!(panel().is_some(), "el inicio sigue abierto");
    // Y se lleva a otro grupo: el último renglón, y dentro el tercero.
    options("Juego de prueba", &[VK_UP, VK_RIGHT, VK_DOWN, VK_DOWN, VK_RETURN], "mover");
    let inside = |title: &str, name: &str| {
        now().iter().any(|s| s.fold.is_some() && s.title == title && s.items.iter().any(|n| n == name))
    };
    until("en otro grupo", || inside(Group::Media.title(true), "Juego de prueba"));
    assert!(!inside("Juegos", "Juego de prueba"));
    toggle(false);

    // Todo se recuerda, y lo que se usa sube.
    toggle(true);
    assert!(inside(Group::Media.title(true), "Juego de prueba"));
    assert!(now()[0].items.contains(&"Juego de prueba".to_string()));
    assert!(!now().last().unwrap().fold.unwrap().1, "sigue desplegado");
    write("character map");
    wait(200);
    let found = now();
    assert_eq!((found.len(), found[0].items[0].as_str()), (1, "Character Map"));
    assert_eq!(selected(), Some(0));
    capture("buscar");
    tap(VK_RETURN);
    let map = || unsafe { FindWindowW(None, w!("Character Map")) }.map(id).unwrap_or(0);
    until("programa abierto", || map() != 0 && front() == map());
    close(map());
    until("cerrado", || map() == 0);
    toggle(true);
    let used = now();
    let used = used.iter().find(|s| s.title == "Más usados").expect("hay algo usado");
    assert!(used.items.iter().any(|n| n == "Character Map"), "{:?}", used.items);
    capture("usados");
    println!("{}", t.ask("query stats"));
    toggle(false);
    close(a);
}
