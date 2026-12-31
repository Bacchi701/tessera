//! El inicio: las carpetas ancladas, las unidades, y los archivos favoritos y los recientes de Windows.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::jumps::{self, Jump};
use tessera_core::tab;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, Result, w};

/// Las listas de Windows: la de archivos y la de carpetas.
const FILES: &str = "5f7b5f1e01b83767";
const FOLDERS: &str = "f01b4d95cf55d32a";
const HOME: PCWSTR = w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}");
/// Los que se usan, y cómo se ven después: lo último, delante.
const USED: [&str; 5] = ["informe.txt", "Ñandú 日本.txt", r"viajes\roma.txt", r"viajes\informe.txt", "notas.md"];
const SEEN: [&str; 5] = [USED[4], USED[3], USED[2], USED[1], USED[0]];
/// Otro, que se usa con el explorador abierto.
const LATER: &str = "factura.txt";

#[test]
fn el_inicio() {
    unsafe { OleInitialize(None) }.unwrap();
    let dir = Place::new("explorador-inicio");
    let own = Place(dir.folder("cosas"));
    let pinned = Pinned(dir.folder("proyecto"));
    for name in USED {
        used(&own.file(name, name));
    }
    until("lo ha apuntado Windows", || remembered(&own) == (vec![], SEEN.map(String::from).to_vec()));

    let start = Instant::now();
    let e = Aparte::explorador(DEFAULT, None);
    let v = shows(&e, &own, &[], &SEEN);
    println!("se abre en {:?} y tiene {:.1} MB: {:#?}", start.elapsed(), memory(e.child.id()), names(&v));
    assert_eq!(list(&v, "groups"), ["Ancladas", "Unidades", "Recientes"]);
    e.when("delante", |v| v["front"] == true);
    painted(&e);
    wait(300);
    capture("i-inicio");

    ir_y_volver(&e, &own);
    usar(&e, &own);
    quitar(&e, &own);
    favoritos(&e, &own);
    ancladas(&e, &pinned.0);
    sin_recientes(&e, &own);
    quieto(&e);
    dir.is_silent(&["cosas", "informe", "notas", "roma", "factura", "proyecto", "explorador-inicio"]);
    drop((e, pinned));
    until("no queda nada anclado", || {
        !jumps::pinned(list_of(FOLDERS)).iter().any(|p| Path::new(p).starts_with(&dir.0))
    });
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Como si se hubiera abierto.
fn used(path: &Path) {
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(HSTRING::from(path).as_ptr().cast())) };
    wait(30);
}

/// Los de la carpeta de la prueba.
fn mine<'a>(all: impl IntoIterator<Item = &'a str>, own: &Place) -> Vec<&'a str> {
    let root = format!(r"{}\", own.0.display());
    all.into_iter().filter_map(|path| path.strip_prefix(&root)).collect()
}

/// Lo que tiene apuntado Windows en una de sus listas.
fn list_of(name: &str) -> Vec<Jump> {
    let folder = PathBuf::from(std::env::var("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent");
    let file = folder.join(format!(r"AutomaticDestinations\{name}.automaticDestinations-ms"));
    jumps::read(&std::fs::read(file).unwrap_or_default()).unwrap_or_default()
}

/// Los favoritos y los recientes que tiene apuntados Windows.
fn remembered(own: &Place) -> (Vec<String>, Vec<String>) {
    let all = list_of(FILES);
    let of = |all: Vec<String>| mine(all.iter().map(String::as_str), own).into_iter().map(String::from).collect();
    (of(jumps::pinned(all.clone())), of(jumps::latest(all, 20)))
}

/// Espera a que se vean esos archivos en el inicio: los favoritos, y detrás los recientes.
fn shows(e: &Aparte, own: &Place, stars: &[&str], recent: &[&str]) -> Value {
    let want = [stars, recent].concat();
    let v = e.when(&format!("{stars:?} y {recent:?}"), |v| {
        v["path"].is_null() && v["reading"] == false && mine(names(v), own) == want
    });
    let has = |title: &str| list(&v, "groups").contains(&title);
    assert_eq!((has("Favoritos"), has("Recientes")), (!stars.is_empty(), !recent.is_empty()));
    v
}

fn index(v: &Value, path: &Path) -> usize {
    names(v).iter().position(|n| Path::new(n) == path).unwrap_or_else(|| panic!("no está «{}»", path.display()))
}

/// Abre el menú de uno.
fn menu_of(e: &Aparte, path: &Path) -> Value {
    let r = e.place(&act(Act::Item(index(&e.view(), path)))).unwrap();
    right_click(r.x + 40, r.center().1);
    e.when("su menú", |v| !items(v).is_empty())
}

/// Se va a otra ventana y se vuelve.
fn away(e: &Aparte) {
    win::to_front(unsafe { GetShellWindow() });
    e.when("detrás", |v| v["front"] == false);
    win::to_front(hwnd(e.hwnd));
    e.when("delante", |v| v["front"] == true);
}

/// Le pide a Windows algo del menú de un archivo o de una carpeta.
fn tell(path: &Path, verb: &str) -> Result<()> {
    ask(unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }?, verb)
}

/// Lo mismo, del menú que tiene en el inicio del explorador de Windows.
fn tell_home(path: &Path, verb: &str) -> Result<()> {
    unsafe {
        let home: IShellItem = SHCreateItemFromParsingName(HOME, None)?;
        let all: IEnumShellItems = home.BindToHandler(None, &BHID_EnumItems)?;
        let mut one = [None::<IShellItem>];
        while all.Next(&mut one, None).is_ok()
            && let Some(item) = one[0].take()
        {
            if Path::new(&win::taken(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?)) == path {
                return ask(item, verb);
            }
        }
        Err(ERROR_NOT_FOUND.into())
    }
}

fn ask(item: IShellItem, verb: &str) -> Result<()> {
    let verb = CString::new(verb).unwrap();
    unsafe {
        let menu: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
        menu.QueryContextMenu(CreatePopupMenu()?, 0, 1, 0x7FFF, CMF_NORMAL).ok()?;
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI,
            lpVerb: PCSTR(verb.as_ptr().cast()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        menu.InvokeCommand(&info)
    }
}

/// Lo que la prueba deja anclado en el explorador de Windows, que se quita al acabar.
struct Pinned(PathBuf);

impl Drop for Pinned {
    fn drop(&mut self) {
        println!("deja de estar anclada: {:?}", tell_home(&self.0, "unpinfromhome"));
    }
}

/// A la carpeta de uno, con él elegido, y otra vez al inicio.
fn ir_y_volver(e: &Aparte, own: &Place) {
    menu_of(e, &own.at(USED[2]));
    e.choose("Ver en su carpeta");
    assert_eq!(list(&at(e, &own.at("viajes")), "picked"), ["roma.txt"]);
    let start = Instant::now();
    chord(&[VK_MENU, VK_HOME]);
    shows(e, own, &[], &SEEN);
    println!("al inicio, en {:?}", start.elapsed());
    tap(VK_BACK);
    at(e, &own.at("viajes"));
    tap(VK_BACK);
    let v = shows(e, own, &[], &SEEN);
    assert_eq!(list(&v, "picked"), [own.at(USED[2]).to_str().unwrap()]);
}

/// Lo que se usa en otros programas sale al volver a la ventana, y lo que se borra deja de salir.
fn usar(e: &Aparte, own: &Place) {
    used(&own.file(LATER, LATER));
    until("lo ha apuntado", || remembered(own).1[0] == LATER);
    away(e);
    shows(e, own, &[], &[LATER, SEEN[0], SEEN[1], SEEN[2], SEEN[3], SEEN[4]]);
    std::fs::remove_file(own.at(USED[1])).unwrap();
    tap(VK_F5);
    shows(e, own, &[], &[LATER, SEEN[0], SEEN[1], SEEN[2], SEEN[4]]);
}

/// Quitarlos de la lista no los borra.
fn quitar(e: &Aparte, own: &Place) {
    let v = menu_of(e, &own.at(SEEN[0]));
    println!("el menú de uno: {:?}", items(&v));
    assert!(["Cortar", "Cambiar el nombre", "Borrar"].iter().all(|no| !items(&v).contains(no)));
    wait(300);
    capture("i-menu");
    let start = Instant::now();
    e.choose("Quitar de los recientes");
    shows(e, own, &[], &[LATER, SEEN[1], SEEN[2], SEEN[4]]);
    println!("se deja de ver en {:?}", start.elapsed());
    // Otro enseguida, sin esperar a que Windows haya quitado el primero. Ninguno vuelve a salir.
    menu_of(e, &own.at(SEEN[2]));
    e.choose("Quitar de los recientes");
    let want = [LATER, SEEN[1], SEEN[4]];
    shows(e, own, &[], &want);
    let start = Instant::now();
    until("quitados", || {
        assert_eq!(mine(names(&e.view()), own), want);
        remembered(own).1.iter().filter(|name| *name != USED[1]).eq(&want)
    });
    println!("Windows los ha quitado en {:?}", start.elapsed());
    for _ in 0..20 {
        assert_eq!(mine(names(&e.view()), own), want);
        wait(50);
    }
    assert!(own.at(SEEN[0]).exists() && own.at(SEEN[2]).exists());
    assert_eq!(e.view()["note"], Value::Null);
}

/// Los que se ponen en el explorador de Windows salen en su grupo, y se pueden quitar desde aquí.
fn favoritos(e: &Aparte, own: &Place) {
    tell(&own.at(USED[0]), "pintohomefile").unwrap();
    tell(&own.at(USED[4]), "pintohomefile").unwrap();
    until("favoritos", || remembered(own).0.len() == 2);
    away(e);
    let stars = remembered(own).0;
    let stars: Vec<_> = stars.iter().map(String::as_str).collect();
    let v = shows(e, own, &stars, &[LATER, SEEN[1]]);
    assert_eq!(list(&v, "groups"), ["Ancladas", "Unidades", "Favoritos", "Recientes"]);
    println!("favoritos: {stars:?}");
    painted(e);
    menu_of(e, &own.at(USED[4]));
    wait(300);
    capture("i-favoritos");
    // Antes se ha quitado de los recientes: no vuelve a ellos.
    e.choose("Quitar de los favoritos");
    shows(e, own, &[USED[0]], &[LATER, SEEN[1]]);
    until("quitado", || remembered(own).0 == [USED[0]]);
    assert!(own.at(USED[4]).exists());
}

/// La carpeta que se ancla en el explorador de Windows sale aquí, la última.
fn ancladas(e: &Aparte, place: &Path) {
    let has = |v: &Value| names(v).iter().position(|n| Path::new(n) == place);
    assert_eq!(has(&e.view()), None);
    tell(place, "pintohome").unwrap();
    let start = Instant::now();
    loop {
        tap(VK_F5);
        wait(100);
        if let Some(i) = has(&e.view()) {
            println!("anclada, en el puesto {i} a los {:?}", start.elapsed());
            assert_eq!(i, 6);
            break;
        }
        assert!(start.elapsed().as_secs() < 10, "no sale");
    }
    assert!(e.place(&act(Act::To(tab::Place::Folder(place.to_str().unwrap().into())))).is_some());
    wait(300);
    capture("i-ancladas");
}

/// Se puede hacer que no salgan, y se recuerda.
fn sin_recientes(e: &Aparte, own: &Place) {
    let turn = || {
        e.press(&act(Act::Menu(tessera_core::browse_menu::Menu::View)));
        let v = e.when("el menú", |v| items(v).contains(&"Archivos recientes"));
        assert!(!items(&v).contains(&"Detalles"), "{:?}", items(&v));
        capture("i-ver");
        e.choose("Archivos recientes");
    };
    turn();
    let v = shows(e, own, &[USED[0]], &[]);
    assert_eq!(list(&v, "groups"), ["Ancladas", "Unidades", "Favoritos"]);
    turn();
    shows(e, own, &[USED[0]], &[LATER, SEEN[1]]);
}

fn quieto(e: &Aparte) {
    let pid = e.child.id();
    wait(1000);
    let before = cpu_ms(pid);
    wait(3000);
    let spent = cpu_ms(pid) - before;
    println!("quieto en el inicio, en 3 s gasta {spent} ms y tiene {:.1} MB", memory(pid));
    assert!(spent < 30.0, "{spent}");
}
