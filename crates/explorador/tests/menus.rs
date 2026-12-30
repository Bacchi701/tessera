//! Lo que enseña Windows sobre los archivos: su menú, las propiedades y con qué abrirlos.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use std::time::Instant;
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ALL: [&str; 6] = ["alfa", "beta", "a.txt", "b.txt", "c.txt", "d.raro"];

#[test]
fn lo_que_ensena_windows() {
    let dir = Place::new("explorador-menus");
    let own = Place(dir.folder("cosas"));
    ["alfa", "beta"].iter().for_each(|name| _ = own.folder(name));
    ALL[2..].iter().for_each(|name| _ = own.file(name, name));
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ALL);
    e.when("delante", |v| v["front"] == true);

    propiedades(&e, &own);
    abrir_con(&e, &own);
    compartir(&e, &own);
    el_menu(&e, &own);
    lo_nuestro(&e, &own);
    lo_de_windows(&e, &own);
    el_de_la_carpeta(&e, &own);
    dir.is_silent(&["cosas", "alfa", "beta", "a.txt", "raro", "explorador-menus"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// El proceso que enseña lo de Windows, si lo hay.
fn helper() -> Option<u32> {
    win::top_level().into_iter().find(|h| win::class(*h) == "TesseraAbrir").map(win::pid)
}

/// Espera a que haya acabado y la ventana vuelva a tener el teclado.
fn is_over(e: &Aparte, pid: u32) {
    let start = Instant::now();
    until("delante otra vez", || front() == e.hwnd);
    let first = start.elapsed();
    until("no queda nada", || !alive(pid));
    println!("vuelve en {first:?} y acaba en {:?}", start.elapsed());
}

fn row(e: &Aparte, name: &str) -> Rect {
    let i = names(&e.view()).iter().position(|n| *n == name).unwrap_or_else(|| panic!("no está «{name}»"));
    e.place(&act(Act::Item(i))).unwrap()
}

/// Dónde se pulsa uno con el botón derecho.
fn over(e: &Aparte, name: &str) -> (i32, i32) {
    let r = row(e, name);
    (r.x + 40, r.center().1)
}

/// Una ventana de Windows, por su título.
fn sheet(title: &str) -> isize {
    let mut found = None;
    until_ms(20_000, title, || {
        found = win::top_level().into_iter().find(|h| win::title(*h) == title && visible(id(*h))).map(id);
        found.is_some()
    });
    found.unwrap()
}

/// Mientras Windows enseña lo suyo, la ventana sigue contestando.
fn still(e: &Aparte, own: &Place) {
    assert_eq!(e.view()["path"], own.0.to_str().unwrap());
}

fn propiedades(e: &Aparte, own: &Place) {
    let show = |title: &str, shot: &str| {
        let start = Instant::now();
        chord(&[VK_MENU, VK_RETURN]);
        let h = sheet(title);
        println!("«{title}» en {:?}", start.elapsed());
        until("delante", || front() == h);
        wait(400);
        capture(shot);
        let pid = win::pid(hwnd(h));
        println!("    gasta {:?} MB", memory(pid));
        assert_eq!(helper(), Some(pid), "las enseña el otro proceso");
        still(e, own);
        close(h);
        is_over(e, pid);
    };
    // De la carpeta que se ve, de uno, de una carpeta y de varios.
    show("cosas Properties", "m-propiedades-carpeta");
    pick(e, "a.txt");
    show("a Properties", "m-propiedades");
    pick(e, "alfa");
    show("alfa Properties", "m-propiedades-alfa");
    tap(VK_HOME);
    chord(&[VK_SHIFT, VK_END]);
    e.when("todos", |v| list(v, "picked").len() == ALL.len());
    show("alfa, ... Properties", "m-propiedades-todos");
    tap(VK_HOME);
}

/// La ventana de Windows que pregunta con qué abrir algo. Va por encima de las demás y no sale en ninguna lista.
fn asks_with(e: &Aparte, own: &Place, name: &str, open: impl FnOnce()) -> isize {
    let start = Instant::now();
    open();
    let is_it = || win::class(hwnd(front())) == "Open With";
    until_ms(20_000, "con qué abrirlo", is_it);
    let h = front();
    println!("con qué abrir «{name}», en {:?}", start.elapsed());
    still(e, own);
    // Se puede elegir para siempre, y no solo para esta vez.
    let q = Question::of(h);
    let both = || ["Always", "Just once"].iter().all(|t| q.reads().iter().any(|r| r == t));
    until("para siempre y para esta vez", both);
    h
}

fn abrir_con(e: &Aparte, own: &Place) {
    for (name, shot) in [("a.txt", "m-abrir-con"), ("d.raro", "m-abrir-con-raro")] {
        let (x, y) = over(e, name);
        right_click(x, y);
        // Lo que puede tardar en saberse si hay programas donde elegir. Si los hay, la pregunta va detrás de ellos.
        wait(1000);
        let all = e.view();
        println!("de «{name}»: {:?}", items(&all));
        let h = asks_with(e, own, name, || {
            if items(&all).contains(&"Abrir con") {
                e.choose("Abrir con");
                e.choose("Elegir otra aplicación…");
            } else {
                e.choose("Abrir con…");
            }
        });
        capture(shot);
        // Otro de los que ofrece.
        tap(VK_DOWN);
        tap(VK_DOWN);
        wait(500);
        capture(&format!("{shot}-otro"));
        tap(VK_ESCAPE);
        until("se ha ido", || front() != h);
        until("delante otra vez", || front() == e.hwnd);
        until("no queda nada", || helper().is_none());
    }
    // El suyo, para comparar.
    let (p, pid) = windows_menu(e, over(e, "a.txt"));
    let h = asks_with(e, own, "a.txt", || p.open_with());
    capture("m-abrir-con-suyo");
    tap(VK_DOWN);
    tap(VK_DOWN);
    wait(500);
    capture("m-abrir-con-suyo-otro");
    tap(VK_ESCAPE);
    until("se ha ido", || front() != h);
    is_over(e, pid);
    are(e, own, "", &ALL);
}

/// La ventana en la que Windows enseña con quién se comparte, que es de otro programa suyo. Se abre, se mira que diga
/// qué se comparte y se cierra.
fn shares(e: &Aparte, own: &Place, title: &str, shot: &str, open: impl FnOnce()) {
    let start = Instant::now();
    open();
    let mut found = None;
    until_ms(20_000, "la ventana de compartir", || {
        let mut all = win::top_level().into_iter().filter(|h| visible(id(*h)));
        found = all.find(|h| win::class(*h) == "ApplicationFrameWindow").map(id);
        found.is_some()
    });
    let q = Question::of(found.unwrap());
    let title = format!("You are sharing {title}");
    until(&title, || q.reads().contains(&title));
    println!("«{title}», en {:?}", start.elapsed());
    still(e, own);
    wait(1000);
    capture(shot);
    println!("    se lee {:?}", q.reads());
    let pid = helper().unwrap();
    q.press("Close");
    q.is_gone();
    is_over(e, pid);
}

fn compartir(e: &Aparte, own: &Place) {
    let ours = |name: &str| {
        let (x, y) = over(e, name);
        right_click(x, y);
        e.choose("Compartir…");
    };
    shares(e, own, "a.txt", "m-compartir", || ours("a.txt"));
    pick(e, "a.txt");
    chord(&[VK_SHIFT, VK_DOWN]);
    e.when("dos", |v| list(v, "picked") == ["a.txt", "b.txt"]);
    shares(e, own, "2 archivos", "m-compartir-dos", || ours("b.txt"));
    // El de su menú es el mismo.
    let (p, _) = windows_menu(e, over(e, "c.txt"));
    shares(e, own, "c.txt", "m-compartir-suyo", || p.press("Share"));
    are(e, own, "", &ALL);
}

/// El menú de Windows, que lo enseña otro proceso.
struct Popup {
    window: isize,
    menu: HMENU,
}

/// Las ventanas de los menús de Windows que se ven: la de cada menú y la de cada submenú.
fn popups() -> Vec<isize> {
    win::top_level().into_iter().filter(|h| win::class(*h) == "#32768" && visible(id(*h))).map(id).collect()
}

/// El menú que hay en esa ventana, si quien lo enseña contesta.
fn menu_of(h: isize) -> Option<HMENU> {
    const MN_GETHMENU: u32 = 0x1E1;
    let (mut menu, none) = (0, (WPARAM(0), LPARAM(0)));
    unsafe { SendMessageTimeoutW(hwnd(h), MN_GETHMENU, none.0, none.1, SMTO_ABORTIFHUNG, 2000, Some(&mut menu)) };
    (menu != 0).then_some(HMENU(menu as _))
}

impl Popup {
    fn new() -> Self {
        let mut found = None;
        until_ms(20_000, "el menú de Windows", || {
            found = popups().first().and_then(|h| Some(Self { window: *h, menu: menu_of(*h)? }));
            found.is_some()
        });
        found.unwrap()
    }

    /// Lo que se lee en él, sin las rayas, y dónde.
    fn parts(&self) -> Vec<(String, Rect)> {
        let one = |i: u32| unsafe {
            let (mut text, mut r) = ([0; 200], RECT::default());
            let n = GetMenuStringW(self.menu, i, Some(&mut text), MF_BYPOSITION);
            let _ = GetMenuItemRect(None, self.menu, i, &mut r);
            let text = String::from_utf16_lossy(&text[..n as usize]).replace('&', "");
            let text = text.split('\t').next().unwrap().to_string();
            (text, Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
        };
        let many = unsafe { GetMenuItemCount(Some(self.menu)) };
        (0..many as u32).map(one).filter(|p| !p.0.is_empty()).collect()
    }

    fn reads(&self) -> Vec<String> {
        self.parts().into_iter().map(|p| p.0).collect()
    }

    /// Tiene todo eso y nada de lo otro. «Open with» acaba en puntos si no hay varios programas donde elegir.
    fn offers(&self, all: &[&str], none: &[&str]) {
        let reads = self.reads();
        let has = |t: &&str| reads.iter().any(|r| r.trim_end_matches("...") == *t);
        assert!(all.iter().all(has) && !none.iter().any(has), "{reads:?}");
    }

    fn press(&self, text: &str) {
        let all = self.parts();
        let r = all.iter().find(|p| p.0 == text).unwrap_or_else(|| panic!("no está «{text}» en {all:?}")).1;
        let (x, y) = r.center();
        click(x, y);
    }

    /// «Open with...». Si hay varios programas donde elegir es un submenú, y lo que abre la ventana es lo último de él.
    fn open_with(&self) {
        let alone = "Open with...";
        if self.reads().iter().any(|t| t == alone) {
            return self.press(alone);
        }
        self.press("Open with");
        until("el submenú", || popups().len() == 2);
        tap(VK_UP);
        tap(VK_RETURN);
    }

    fn is_gone(&self) {
        until("sin menú", || !visible(self.window));
    }
}

/// El menú de Windows de lo que haya en ese sitio, y lo que ha tardado.
fn windows_menu(e: &Aparte, (x, y): (i32, i32)) -> (Popup, u32) {
    right_click(x, y);
    e.when("nuestro menú", |v| items(v).contains(&"Más opciones"));
    let start = Instant::now();
    e.choose("Más opciones");
    let p = Popup::new();
    let pid = helper().unwrap();
    println!("el menú de Windows, en {:?}, con {:?} MB", start.elapsed(), memory(pid));
    (p, pid)
}

fn el_menu(e: &Aparte, own: &Place) {
    let at = over(e, "a.txt");
    let (p, pid) = windows_menu(e, at);
    wait(300);
    capture("m-menu");
    p.offers(&["Open", "Open with", "Share", "Send to", "Cut", "Copy", "Delete", "Rename", "Properties"], &[]);
    // Sale donde estaba el nuestro.
    let corner = |p: &Popup| win::window_rect(hwnd(p.window)).map(|r| (r.x, r.y));
    assert_eq!(corner(&p), Some(at));
    still(e, own);
    tap(VK_ESCAPE);
    p.is_gone();
    is_over(e, pid);
    assert_eq!(list(&e.view(), "picked"), ["a.txt"]);

    // Pulsando fuera, en la propia ventana.
    let (p, pid) = windows_menu(e, over(e, "b.txt"));
    let (x, y) = over(e, "alfa");
    click(x + 300, y);
    p.is_gone();
    is_over(e, pid);
    assert_eq!(list(&e.view(), "picked"), ["alfa"], "además, lo que se pulsa se elige");

    // Con Mayús sale el de Windows directamente, con más cosas.
    let (x, y) = over(e, "a.txt");
    key(VK_SHIFT, true);
    right_click(x, y);
    let p = Popup::new();
    key(VK_SHIFT, false);
    let pid = helper().unwrap();
    p.offers(&["Open", "Properties"], &[]);
    assert_eq!(corner(&p), Some((x, y)));
    capture("m-menu-mayus");
    tap(VK_ESCAPE);
    p.is_gone();
    is_over(e, pid);

    // Con el teclado, junto a lo elegido.
    chord(&[VK_SHIFT, VK_F10]);
    let p = Popup::new();
    let pid = helper().unwrap();
    let r = row(e, "a.txt");
    assert_eq!(corner(&p), Some((r.x, r.bottom())));
    capture("m-menu-teclado");
    tap(VK_ESCAPE);
    p.is_gone();
    is_over(e, pid);

    // Si mientras llega se hace otra cosa, ya no sale.
    let ((x, y), other) = (over(e, "a.txt"), over(e, "c.txt"));
    right_click(x, y);
    e.choose("Más opciones");
    until("está llegando", || front() != e.hwnd);
    let pid = helper().unwrap();
    // Donde no lo taparía.
    click(other.0 + 400, other.1);
    e.when("se ha pulsado", |v| list(v, "picked") == ["c.txt"]);
    until("no queda nada", || !alive(pid));
    assert!(front() == e.hwnd && !win::top_level().into_iter().any(|h| win::class(h) == "#32768" && visible(id(h))));

    // De una carpeta, y de varios.
    let (p, pid) = windows_menu(e, over(e, "alfa"));
    p.offers(&["Open", "Send to", "Cut", "Copy", "Delete", "Rename", "Properties"], &["Open with", "Share"]);
    tap(VK_ESCAPE);
    p.is_gone();
    is_over(e, pid);
    tap(VK_HOME);
    chord(&[VK_SHIFT, VK_END]);
    e.when("todos", |v| list(v, "picked").len() == ALL.len());
    let (p, pid) = windows_menu(e, over(e, "b.txt"));
    p.offers(&["Open", "Send to", "Cut", "Copy", "Delete", "Rename", "Properties"], &["Open with", "Share"]);
    tap(VK_ESCAPE);
    p.is_gone();
    is_over(e, pid);
    tap(VK_HOME);
    are(e, own, "", &ALL);
}

/// Lo que hay también en el explorador lo hace él, y se puede deshacer.
fn lo_nuestro(e: &Aparte, own: &Place) {
    let choose = |name: &str, what: &str| {
        let (p, pid) = windows_menu(e, over(e, name));
        p.press(what);
        p.is_gone();
        pid
    };
    let pid = choose("a.txt", "Cut");
    e.when("cortado", |v| list(v, "faded") == ["a.txt"]);
    is_over(e, pid);
    let pid = choose("beta", "Paste");
    says(e, "Se ha movido «a.txt» a «beta»");
    is_over(e, pid);
    back(e, VK_Z, "Deshecho: mover «a.txt»");
    let pid = choose("b.txt", "Delete");
    says(e, "«b.txt» está en la Papelera");
    is_over(e, pid);
    back(e, VK_Z, "Deshecho: borrar «b.txt»");
    let pid = choose("c.txt", "Rename");
    // Windows esconde aquí las extensiones.
    e.when("el nombre", |v| v["field"] == "c");
    is_over(e, pid);
    tap(VK_ESCAPE);
    let pid = choose("alfa", "Open");
    at(e, &own.at("alfa"));
    is_over(e, pid);
    leave(e, own);
    are(e, own, "", &ALL);
}

/// Y lo demás, Windows.
fn lo_de_windows(e: &Aparte, own: &Place) {
    let (p, pid) = windows_menu(e, over(e, "a.txt"));
    p.press("Create shortcut");
    let start = Instant::now();
    e.when("el acceso directo", |v| names(v).iter().any(|n| n.ends_with(".lnk") || n.contains("Shortcut")));
    println!("acceso directo en {:?}: {:?}", start.elapsed(), names(&e.view()));
    is_over(e, pid);
    for f in std::fs::read_dir(&own.0).unwrap().flatten() {
        if f.path().extension().is_some_and(|x| x == "lnk") {
            std::fs::remove_file(f.path()).unwrap();
        }
    }
    are(e, own, "", &ALL);

    let (p, pid) = windows_menu(e, over(e, "a.txt"));
    p.press("Properties");
    let h = sheet("a Properties");
    until("delante", || front() == h);
    assert_eq!(win::pid(hwnd(h)), pid);
    // Más de lo que se queda por si acaso.
    wait(5000);
    assert!(visible(h));
    close(h);
    is_over(e, pid);

    // Un submenú que se llena al abrirlo.
    let (p, pid) = windows_menu(e, over(e, "a.txt"));
    p.press("Send to");
    wait(1500);
    capture("m-enviar-a");
    // «Carpeta comprimida»: lo hace en otro hilo.
    let r = p.parts().into_iter().find(|p| p.0 == "Send to").unwrap().1;
    click(r.right() + 60, r.y + 32);
    p.is_gone();
    let start = Instant::now();
    e.when("comprimida", |v| names(v).contains(&"a.zip"));
    println!("comprimida en {:?}: {:?}", start.elapsed(), names(&e.view()));
    capture("m-comprimida");
    is_over(e, pid);
    std::fs::remove_file(own.at("a.zip")).unwrap();
    are(e, own, "", &ALL);
}

fn el_de_la_carpeta(e: &Aparte, own: &Place) {
    let list = e.place(&act(Act::List)).unwrap();
    let empty = (list.x + list.w / 2, list.y + list.h - 60);
    let (p, pid) = windows_menu(e, empty);
    p.offers(&["New", "Properties"], &["Open", "Paste", "Delete", "Rename"]);
    capture("m-menu-carpeta");
    p.press("New");
    wait(1000);
    capture("m-nuevo");
    // «Text Document», que es el cuarto.
    ["f", "s", "b", "t"].iter().for_each(|_| tap(VK_DOWN));
    tap(VK_RETURN);
    p.is_gone();
    e.when("creado", |v| names(v).len() == ALL.len() + 1);
    println!("tras crearlo: {:?}", names(&e.view()));
    is_over(e, pid);
    for f in std::fs::read_dir(&own.0).unwrap().flatten() {
        if f.file_name().to_string_lossy().starts_with("New ") {
            std::fs::remove_file(f.path()).unwrap();
        }
    }
    are(e, own, "", &ALL);
}
