//! Las pestañas que se van a una ventana nueva y las que pasan de una ventana a otra.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::path::Path;
use std::time::Instant;
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use tessera_core::strip::NARROW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Dónde se cogen las pestañas, contando desde su esquina.
const HOLD: (i32, i32) = (40, 10);
/// Dónde está la primera ventana, y un sitio fuera de ella en el que cabe otra igual.
const FIRST: Rect = Rect { x: 0, y: 0, w: 500, h: 420 };
const OUT: (i32, i32) = (560, 250);

#[test]
fn las_pestanas_cambian_de_ventana() {
    let dir = Place::new("explorador-apartar");
    let own = Place(dir.folder("cosas"));
    for name in [r"dos\c\x.txt", r"dos\c\y.txt", r"dos\otro.txt", r"tres\z.txt"] {
        own.file(name, name);
    }
    let _rest = Rest;
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    at(&e, &own.0);
    e.when("delante", |v| v["front"] == true);
    set(e.hwnd, FIRST);
    let one = Window { h: e.hwnd, dir: &dir.0 };

    // Tres pestañas, y la del medio con historia y con algo elegido.
    for i in [0, 1] {
        let (x, y) = e.button(&act(Act::Item(i)));
        click_with([MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], x, y);
    }
    one.has("[cosas] dos tres");
    one.press("dos");
    at(&e, &own.at("dos"));
    pick(&e, "c");
    tap(VK_RETURN);
    at(&e, &own.at(r"dos\c"));
    pick(&e, "y.txt");
    one.has("cosas [c] tres");
    println!("con tres pestañas, {:.1} MB", memory(e.child.id()));

    let two = fuera(&one, &own);
    a_otra(&one, two, &own);
    dejarlo(&one);
    en_su_tira(&one);
    de_un_tiron(&one);
    desde_el_menu(&one, &own);
    en_un_rincon(&one);
    maximizada(&one);

    println!("al final, {:.1} MB", memory(e.child.id()));
    wait(1500);
    let before = cpu_ms(e.child.id());
    wait(3000);
    let spent = cpu_ms(e.child.id()) - before;
    println!("quieta después de todo, en 3 s gasta {spent} ms");
    assert!(spent < 60.0, "{spent}");
    drop(e);
    dir.is_silent(&["cosas", "dos", "tres", ".txt", "explorador-apartar"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Las ventanas que queden abiertas si la prueba falla.
struct Rest;

impl Drop for Rest {
    fn drop(&mut self) {
        all().into_iter().for_each(close);
    }
}

/// Lo último que ha dicho una de ellas: si no llega a estar como se espera, se enseña.
struct Last(Value);

impl Drop for Last {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let of = ["tabs", "at", "path", "reading", "front", "over"].map(|k| format!("{k}: {}", self.0[k]));
            println!("estaba así: {}", of.join(", "));
        }
    }
}

/// Las del explorador que se ven.
fn all() -> Vec<isize> {
    win::top_level().into_iter().filter(|h| win::class(*h) == EXPLORADOR).map(id).filter(|h| visible(*h)).collect()
}

/// Una de ellas, la haya abierto quien la haya abierto.
struct Window<'a> {
    h: isize,
    dir: &'a Path,
}

impl<'a> Window<'a> {
    /// La que acaba de salir, ya delante.
    fn other(&self) -> Window<'a> {
        let mut h = None;
        until("otra ventana", || {
            h = all().into_iter().find(|h| *h != self.h).filter(|h| front() == *h);
            h.is_some()
        });
        Window { h: h.unwrap(), dir: self.dir }
    }

    fn view(&self) -> Value {
        view_of(self.h, self.dir, "explorador")
    }

    fn when(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let mut last = Last(Value::Null);
        until(what, || {
            last.0 = self.view();
            f(&last.0)
        });
        last.0.take()
    }

    /// Espera a que tenga esas pestañas, y a que esté leído lo de la que se ve, que va entre corchetes.
    fn has(&self, want: &str) -> Value {
        self.when(want, |v| tabs(v) == want && v["reading"] == false)
    }

    /// Dónde está una, por su nombre.
    fn tab(&self, name: &str) -> Rect {
        tab(&self.view(), name)
    }

    fn press(&self, name: &str) {
        let (x, y) = self.tab(name).center();
        click(x, y);
    }

    /// Coge una con el ratón.
    fn take(&self, name: &str) -> Drag {
        let r = self.tab(name);
        Drag::new(LEFT, (r.x + HOLD.0, r.y + HOLD.1))
    }

    /// La tarjeta que va con el puntero, si la hay.
    fn card(&self) -> Option<Rect> {
        let own = win::pid(hwnd(self.h));
        let is_it = |h: &windows::Win32::Foundation::HWND| win::pid(*h) == own && win::class(*h) == "Static";
        win::top_level().into_iter().filter(is_it).find(|h| visible(id(*h))).and_then(win::window_rect)
    }

    /// Espera a que la tarjeta esté en ese sitio, cogida por donde se ha cogido la pestaña.
    fn carries(&self, at: (i32, i32)) {
        let start = Instant::now();
        let mut last = None;
        until("la tarjeta", || {
            last = self.card();
            last.is_some_and(|r| (r.x, r.y) == (at.0 - HOLD.0, at.1 - HOLD.1))
        });
        let r = last.unwrap();
        println!("  la tarjeta, de {}×{}, en su sitio a los {:?}", r.w, r.h, start.elapsed());
    }

    /// Lleva una hasta un sitio de esta ventana, que le hace sitio.
    fn opens(&self, two: &Window, name: &str, to: (i32, i32)) -> Drag {
        let end = |v: &Value| button(v, Act::New).x;
        let was = end(&self.view());
        let d = two.take(name).to(to);
        self.when("le hace sitio", |v| end(v) == was + NARROW as i32);
        d
    }

    /// Ya no se lleva nada.
    fn is_done(&self) {
        until("sin tarjeta", || self.card().is_none());
        self.when("nada por encima", |v| v["over"].is_null());
    }

    fn is_gone(&self) {
        until("cerrada", || !unsafe { IsWindow(Some(hwnd(self.h))) }.as_bool());
    }

    fn size(&self) -> (i32, i32) {
        let r = win::window_rect(hwnd(self.h)).unwrap();
        (r.w, r.h)
    }
}

/// Los nombres de las pestañas, con la que se ve entre corchetes.
fn tabs(v: &Value) -> String {
    let name = |(i, t): (usize, &Value)| {
        let name = t["name"].as_str().unwrap();
        if v["at"] == i { format!("[{name}]") } else { name.into() }
    };
    v["tabs"].as_array().unwrap().iter().enumerate().map(name).collect::<Vec<_>>().join(" ")
}

/// Dónde está un botón.
fn button(v: &Value, a: Act) -> Rect {
    let all = v["buttons"].as_array().unwrap();
    rect(&all.iter().find(|b| b["act"] == act(a.clone())).unwrap_or_else(|| panic!("no está {a:?}"))["rect"])
}

/// Dónde está una pestaña.
fn tab(v: &Value, name: &str) -> Rect {
    let t =
        v["tabs"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no está {name}"));
    button(v, Act::Tab(t["id"].as_u64().unwrap()))
}

fn is_at(v: &Value, path: &Path) -> bool {
    v["path"] == path.to_str().unwrap() && v["reading"] == false
}

/// Sigue como estaba, y no se ha abierto ninguna otra.
fn is_same(one: &Window, want: &str, many: usize) {
    wait(700);
    assert_eq!((tabs(&one.view()).as_str(), all().len()), (want, many));
}

/// Se suelta donde no hay nada: sale ahí, con el puntero encima de ella por donde se tenía cogida.
fn fuera<'a>(one: &Window<'a>, own: &Place) -> Window<'a> {
    println!("fuera");
    let d = one.take("c").to(OUT);
    one.carries(OUT);
    // Mientras tanto, sigue en su sitio.
    assert_eq!(tabs(&one.view()), "cosas [c] tres");
    wait(200);
    capture("p-fuera");
    let start = Instant::now();
    d.let_go();
    let two = one.other();
    println!("  su ventana, delante a los {:?}", start.elapsed());
    let v = two.has("[c]");
    println!("  y con lo suyo a los {:?}, con {:.1} MB", start.elapsed(), memory(win::pid(hwnd(two.h))));
    assert!(is_at(&v, &own.at(r"dos\c")), "{v:#}");
    assert_eq!(list(&v, "picked"), ["y.txt"]);
    one.has("cosas [tres]");
    one.is_done();
    let r = two.tab("c");
    assert_eq!(((OUT.0 - r.x, OUT.1 - r.y), two.size()), (HOLD, one.size()));
    wait(300);
    capture("p-ventana");
    // Con su historia.
    chord(&[VK_MENU, VK_LEFT]);
    two.when("atrás", |v| is_at(v, &own.at("dos")));
    chord(&[VK_MENU, VK_RIGHT]);
    let v = two.when("adelante", |v| is_at(v, &own.at(r"dos\c")));
    assert_eq!(list(&v, "picked"), ["y.txt"]);
    two
}

/// En la tira de otra ventana: pasa a ella, en el sitio que se le ha hecho. La suya se cierra si se queda sin ninguna.
fn a_otra(one: &Window, two: Window, own: &Place) {
    println!("a otra");
    let r = one.tab("tres");
    let there = (r.x + 10, r.y + 12);
    let d = one.opens(&two, "c", there);
    two.carries(there);
    assert_eq!(one.tab("tres").x, r.x + NARROW as i32);
    capture("p-sitio");
    let start = Instant::now();
    d.let_go();
    let v = one.has("cosas [c] tres");
    println!("  en la otra a los {:?}", start.elapsed());
    assert!(is_at(&v, &own.at(r"dos\c")), "{v:#}");
    two.is_gone();
    println!("  y la suya, cerrada a los {:?}", start.elapsed());
    until("delante", || front() == one.h);
    one.is_done();
    chord(&[VK_MENU, VK_LEFT]);
    one.when("atrás", |v| is_at(v, &own.at("dos")));
    chord(&[VK_MENU, VK_RIGHT]);
    one.when("adelante", |v| is_at(v, &own.at(r"dos\c")));
}

/// Con Escape no pasa nada, ni al soltar después el botón.
fn dejarlo(one: &Window) {
    println!("dejarlo");
    let d = one.take("c").to(OUT);
    one.carries(OUT);
    tap(VK_ESCAPE);
    one.is_done();
    d.let_go();
    is_same(one, "cosas [c] tres", 1);
}

/// De vuelta en su propia tira, solo cambia de puesto.
fn en_su_tira(one: &Window) {
    println!("en su tira");
    let d = one.take("cosas").to(OUT);
    one.carries(OUT);
    let r = one.tab("tres");
    let there = (r.right() + 20, r.y + 12);
    let d = d.to(there);
    one.when("va ya por su sitio", |v| tab(v, "cosas").x == r.x);
    capture("p-vuelta");
    d.let_go();
    one.has("c tres [cosas]");
    one.is_done();
    is_same(one, "c tres [cosas]", 1);
}

/// Si el botón se suelta antes de que se pueda llevar, sale donde se haya soltado.
fn de_un_tiron(one: &Window) {
    println!("de un tirón");
    let r = one.tab("tres");
    glide((r.x + HOLD.0, r.y + HOLD.1));
    wait(60);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(40);
    let _ = unsafe { SetCursorPos(OUT.0, OUT.1) };
    press(MOUSEEVENTF_LEFTUP);
    let two = one.other();
    two.has("[tres]");
    let r = two.tab("tres");
    assert_eq!((OUT.0 - r.x, OUT.1 - r.y), HOLD);
    one.has("c [cosas]");
    one.is_done();
    // Con el ratón todo sigue igual que siempre.
    one.press("c");
    one.has("[c] cosas");
    close(two.h);
    two.is_gone();
}

/// Desde el menú. Y la única de su ventana solo se puede llevar a otra.
fn desde_el_menu(one: &Window, own: &Place) {
    println!("desde el menú");
    let (x, y) = one.tab("c").center();
    right_click(x, y);
    one.when("su menú", |v| items(v).contains(&"Mover a una ventana nueva"));
    wait(200);
    capture("p-menu");
    choose_in(|| one.view(), "Mover a una ventana nueva");
    let two = one.other();
    let v = two.has("[c]");
    assert!(is_at(&v, &own.at(r"dos\c")), "{v:#}");
    one.has("[cosas]");

    set(two.h, Rect { x: 512, ..FIRST });
    let there = (700, 600);
    let d = two.take("c").to(there);
    two.carries(there);
    wait(200);
    capture("p-unica");
    d.let_go();
    two.is_done();
    is_same(&two, "[c]", 2);
    let (x, y) = two.tab("c").center();
    right_click(x, y);
    let v = two.when("su menú", |v| items(v).contains(&"Mover a una ventana nueva"));
    let own = v["menu"].as_array().unwrap().iter().find(|i| i["text"] == "Mover a una ventana nueva").unwrap();
    assert_eq!(own["active"], false);
    tap(VK_ESCAPE);
    two.when("sin menú", |v| v["menu"].is_null());
    // La lista de otra ventana no es su tira.
    let (x, y) = one.tab("cosas").center();
    let d = two.take("c").to((x, y + 200));
    two.carries((x, y + 200));
    d.let_go();
    is_same(&two, "[c]", 2);
    one.opens(&two, "c", (x + 200, y)).let_go();
    one.has("cosas [c]");
    two.is_gone();
}

/// La ventana nueva sale siempre entera.
fn en_un_rincon(one: &Window) {
    println!("en un rincón");
    let work = win::screens()[0].work;
    let there = (work.right() - 4, work.bottom() - 4);
    let d = one.take("c").to(there);
    one.carries(there);
    d.let_go();
    let two = one.other();
    two.has("[c]");
    let r = win::visible_rect(hwnd(two.h)).unwrap();
    println!("  en {r:?}, dentro de {work:?}");
    // Su borde mide un punto y puede quedar fuera.
    let all = Rect::new(work.x - 1, work.y - 1, work.w + 2, work.h + 2);
    assert_eq!(all.overlap(&r), Some(r));
    // Al llegar a la tira de otra se puede soltar sin esperar a que le haga sitio.
    let r = one.tab("cosas");
    two.take("c").to((r.right() + 60, r.y + 12)).let_go();
    one.has("cosas [c]");
    two.is_gone();
}

/// De una que ocupa toda la pantalla sale otra que mide lo de siempre, y encima.
fn maximizada(one: &Window) {
    println!("maximizada");
    let size = one.size();
    let _ = unsafe { ShowWindow(hwnd(one.h), SW_MAXIMIZE) };
    until("maximizada", || unsafe { IsZoomed(hwnd(one.h)) }.as_bool());
    wait(500);
    let d = one.take("c").to(OUT);
    one.carries(OUT);
    wait(200);
    capture("p-encima");
    d.let_go();
    let two = one.other();
    two.has("[c]");
    assert_eq!((unsafe { IsZoomed(hwnd(two.h)) }.as_bool(), two.size()), (false, size));
    let r = two.tab("c");
    assert_eq!((OUT.0 - r.x, OUT.1 - r.y), HOLD);
    close(two.h);
    two.is_gone();
    let _ = unsafe { ShowWindow(hwnd(one.h), SW_RESTORE) };
}
