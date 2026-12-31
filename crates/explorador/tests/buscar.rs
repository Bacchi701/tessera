//! Buscar por el nombre en la carpeta que se ve y en todas las que tiene dentro, y lo que se hace con lo encontrado.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::time::{Duration, Instant};
use tessera_app::win::{self, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que hay en la carpeta de la prueba.
const ALL: [&str; 4] = ["trabajo", "viajes", "nota suelta.txt", "otro.txt"];
/// Lo que lleva «nota»: lo suyo, y detrás lo de dentro, de más cerca a más lejos.
const NOTES: [&str; 4] = ["nota suelta.txt", r"trabajo\notas", r"viajes\nota.txt", r"viajes\roma\nota del viaje.txt"];
/// Lo mismo, con otro nombre para uno.
const AFTER: [&str; 4] = [NOTES[0], NOTES[1], r"viajes\nota de mayo.txt", NOTES[3]];

#[test]
fn se_busca_en_las_carpetas_de_dentro() {
    let dir = Place::new("explorador-buscar");
    let own = Place(dir.folder("cosas"));
    for name in ["otro.txt", r"trabajo\informe.txt", r"trabajo\notas\enero.txt", r"viajes\roma\foto.txt"] {
        own.file(name, name);
    }
    [NOTES[0], NOTES[2], NOTES[3]].iter().for_each(|name| _ = own.file(name, name));
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ALL);
    e.when("delante", |v| v["front"] == true);

    escribir(&e);
    ir_y_volver(&e, &own);
    cambiar(&e, &own);
    de_varias_carpetas(&e);
    copiar(&e, &own);
    enorme(&e);

    dir.is_silent(&["cosas", "nota", "viaje", "trabajo", "dll", "explorador-buscar"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

fn seek(e: &Aparte, text: &str) {
    chord(&[VK_CONTROL, VK_F]);
    e.when("el campo", |v| v["focus"] == "Field(Seek)");
    write(text);
}

/// Espera a que se vea eso y no quede ninguna carpeta por mirar.
fn finds(e: &Aparte, want: &[&str]) -> Value {
    e.when(&format!("{want:?}"), |v| names(v) == want && v["seeking"] == "Done")
}

fn escribir(e: &Aparte) {
    let start = Instant::now();
    seek(e, "nota");
    // Lo de la carpeta que se ve no espera a nada.
    e.when("lo suyo", |v| names(v).first() == Some(&NOTES[0]) && !names(v).contains(&"otro.txt"));
    println!("lo suyo, en {:?}", start.elapsed());
    let v = finds(e, &NOTES);
    println!("y lo de dentro, en {:?}", start.elapsed());
    assert_eq!(list(&v, "groups"), ["En esta carpeta", "En las carpetas de dentro"]);
    painted(e);
    wait(300);
    capture("b-nota");
    chord(&[VK_CONTROL, VK_SHIFT, VK_2]);
    painted(e);
    wait(300);
    capture("b-nota-iconos");
    chord(&[VK_CONTROL, VK_SHIFT, VK_6]);
    seek(e, "zzz");
    finds(e, &[]);
    wait(600);
    capture("b-nada");
    tap(VK_ESCAPE);
    e.when("todo otra vez", |v| names(v) == ALL);
}

/// Pulsa el menú de uno de los que se ven.
fn menu_of(e: &Aparte, name: &str, what: &str) {
    let i = names(&e.view()).iter().position(|n| *n == name).unwrap_or_else(|| panic!("no está «{name}»"));
    let r = e.place(&act(Act::Item(i))).unwrap();
    right_click(r.x + 40, r.center().1);
    e.when("su menú", |v| items(v).contains(&what));
    capture("b-menu");
    e.choose(what);
}

/// Entrar en lo que se ha encontrado y, al volver, que siga como estaba.
fn ir_y_volver(e: &Aparte, own: &Place) {
    seek(e, "nota");
    finds(e, &NOTES);
    pick(e, NOTES[1]);
    tap(VK_RETURN);
    assert_eq!(names(&at(e, &own.at(NOTES[1]))), ["enero.txt"]);
    tap(VK_BACK);
    assert_eq!(list(&finds(e, &NOTES), "picked"), [NOTES[1]]);
    // En su carpeta, con él elegido.
    menu_of(e, NOTES[3], "Ver en su carpeta");
    let v = at(e, &own.at(r"viajes\roma"));
    assert_eq!((names(&v), list(&v, "picked")), (vec!["foto.txt", "nota del viaje.txt"], vec!["nota del viaje.txt"]));
    tap(VK_BACK);
    finds(e, &NOTES);
}

/// Cambiar nombres y borrar sin ir a donde están.
fn cambiar(e: &Aparte, own: &Place) {
    let rename = |name: &str, to: &str| {
        pick(e, name);
        tap(VK_F2);
        e.when("escribiendo", |v| v["focus"] == "Field(Name)");
        write(to);
        tap(VK_RETURN);
    };
    rename(NOTES[2], "nota de mayo");
    assert_eq!(list(&finds(e, &AFTER), "picked"), [AFTER[2]]);
    assert_eq!(own.read(AFTER[2]).as_deref(), Some(NOTES[2]));
    // Si ya no lleva lo que se busca, se va. Al deshacerlo vuelve a su sitio.
    rename(NOTES[1], "apuntes");
    finds(e, &[AFTER[0], AFTER[2], AFTER[3]]);
    assert!(own.at(r"trabajo\apuntes\enero.txt").exists());
    back(e, VK_Z, "Deshecho: cambiar el nombre de «notas»");
    assert_eq!(list(&finds(e, &AFTER), "picked"), [AFTER[1]]);

    // Lo que vuelve de la Papelera hay que encontrarlo, y va al final. Lo demás no se mueve de su sitio.
    pick(e, AFTER[2]);
    tap(VK_DELETE);
    finds(e, &[AFTER[0], AFTER[1], AFTER[3]]);
    until("en la Papelera", || !own.at(AFTER[2]).exists());
    says(e, "«nota de mayo.txt» está en la Papelera");
    back(e, VK_Z, "Deshecho: borrar «nota de mayo.txt»");
    let v = finds(e, &[AFTER[0], AFTER[1], AFTER[3], AFTER[2]]);
    assert_eq!((list(&v, "picked"), own.at(AFTER[2]).exists()), (vec![AFTER[2]], true));
    // Lo que cambian otros programas se ve al volver a mirar.
    own.file(r"trabajo\nota nueva.txt", "");
    std::fs::remove_file(own.at(AFTER[2])).unwrap();
    tap(VK_F5);
    finds(e, &[AFTER[0], AFTER[1], AFTER[3], r"trabajo\nota nueva.txt"]);
    std::fs::remove_file(own.at(r"trabajo\nota nueva.txt")).unwrap();
    own.file(AFTER[2], "");
    seek(e, "");
    tap(VK_ESCAPE);
    e.when("todo otra vez", |v| names(v) == ALL);
    seek(e, "nota");
    finds(e, &AFTER);
}

/// El proceso que enseña lo de Windows, si lo hay.
fn helper() -> Option<u32> {
    win::top_level().into_iter().find(|h| win::class(*h) == "TesseraAbrir").map(win::pid)
}

fn is_over(e: &Aparte) {
    until("delante otra vez", || front() == e.hwnd);
    until("no queda nada", || helper().is_none());
}

/// Espera a una ventana de Windows que sea así.
fn sheet(what: &str, is_it: impl Fn(isize) -> bool) -> isize {
    let mut found = None;
    until_ms(20_000, what, || {
        found = win::top_level().into_iter().map(id).find(|h| visible(*h) && is_it(*h));
        found.is_some()
    });
    found.unwrap()
}

/// Lo que enseña Windows, con dos archivos que no están en la misma carpeta.
fn de_varias_carpetas(e: &Aparte) {
    pick(e, AFTER[2]);
    key(VK_CONTROL, true);
    let i = names(&e.view()).iter().position(|n| *n == AFTER[3]).unwrap();
    e.press(&act(Act::Item(i)));
    key(VK_CONTROL, false);
    e.when("dos", |v| list(v, "picked") == AFTER[2..]);

    // Con el título entero: puede haber abierta otra de las de Windows, como la de «System Properties».
    let is_it = |h: isize| win::title(win::hwnd(h)) == "nota de mayo, ... Properties";
    let shows = |shot: &str| {
        let h = sheet("las propiedades", is_it);
        until("delante", || front() == h);
        wait(500);
        capture(shot);
        println!("{shot}: {:?}", Question::of(h).reads());
        close(h);
        is_over(e);
    };
    chord(&[VK_MENU, VK_RETURN]);
    shows("b-propiedades");
    // Si se cierran nada más salir, nadie se queda esperándolas.
    chord(&[VK_MENU, VK_RETURN]);
    let start = Instant::now();
    let mut all = std::iter::from_fn(|| (start.elapsed().as_secs() < 20).then(win::top_level)).flatten().map(id);
    close(all.find(|h| visible(*h) && is_it(*h)).expect("las propiedades"));
    is_over(e);
    assert_eq!(e.view()["note"], Value::Null);

    menu_of(e, AFTER[2], "Compartir…");
    let h = sheet("compartir", |h| win::class(win::hwnd(h)) == "ApplicationFrameWindow");
    let q = Question::of(h);
    until("los dos", || q.reads().iter().any(|t| t == "You are sharing 2 archivos"));
    wait(1000);
    capture("b-compartir");
    println!("compartir dos: {:?}", q.reads());
    q.press("Close");
    q.is_gone();
    is_over(e);

    menu_of(e, AFTER[2], "Más opciones");
    let menu = sheet("el menú de Windows", |h| win::class(win::hwnd(h)) == "#32768");
    wait(500);
    capture("b-mas-opciones");
    // Con el ratón: sale debajo del puntero, y las flechas partirían de lo que hubiera ahí.
    Question::of(menu).press("Properties");
    shows("b-propiedades-suyas");
    e.when("los dos elegidos", |v| list(v, "picked") == AFTER[2..]);
}

fn copiar(e: &Aparte, own: &Place) {
    chord(&[VK_CONTROL, VK_C]);
    e.when("se puede pegar", |v| v["focus"] == "List");
    seek(e, "");
    tap(VK_ESCAPE);
    e.when("todo otra vez", |v| names(v) == ALL);
    enter(e, own, "trabajo");
    chord(&[VK_CONTROL, VK_V]);
    are(e, own, "trabajo", &["notas", "informe.txt", "nota de mayo.txt", "nota del viaje.txt"]);
    // Al buscar desde fuera salen también esos.
    leave(e, own);
    seek(e, "viaje");
    let want = ["viajes", r"trabajo\nota del viaje.txt", AFTER[3]];
    finds(e, &want);
    tap(VK_TAB);
    // Y al deshacer se van.
    back(e, VK_Z, "Deshecho: copiar 2 elementos");
    finds(e, &["viajes", AFTER[3]]);
    seek(e, "");
    tap(VK_ESCAPE);
    e.when("todo otra vez", |v| names(v) == ALL);
}

/// En la carpeta de Windows, que tiene decenas de miles de carpetas dentro.
fn enorme(e: &Aparte) {
    let windows = win::windows_dir();
    chord(&[VK_CONTROL, VK_L]);
    e.when("la dirección", |v| v["focus"] == "Field(Address)");
    write(windows.to_str().unwrap());
    tap(VK_RETURN);
    at(e, &windows);
    let pid = e.child.id();
    let (cpu, ram, start) = (cpu_ms(pid), memory(pid), Instant::now());
    seek(e, ".dll");
    let (mut first, mut slowest, mut most) = (None, Duration::ZERO, 0.0f64);
    until_ms(120_000, "todo", || {
        let ask = Instant::now();
        let v = e.view();
        slowest = slowest.max(ask.elapsed());
        most = most.max(memory(pid));
        if first.is_none() && names(&v).iter().any(|n| n.contains('\\')) {
            first = Some(start.elapsed());
        }
        v["seeking"] == "Full" || v["seeking"] == "Done"
    });
    let v = e.view();
    println!(
        "en la de Windows, {} en {:?}: lo primero a los {first:?}, contesta en {slowest:?} como mucho, {:.0} ms de \
         procesador, {ram:.1} MB antes, {most:.1} como mucho y {:.1} al acabar",
        v["many"],
        start.elapsed(),
        cpu_ms(pid) - cpu,
        memory(pid)
    );
    assert_eq!(v["seeking"], "Full");
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
    painted(e);
    tap(VK_DOWN);
    tap(VK_END);
    painted(e);
    wait(300);
    capture("b-enorme");

    // Al quitar lo que se busca se deja, aunque quede mucho por mirar.
    seek(e, "zzqqxx");
    e.when("buscando", |v| v["seeking"] == "Going");
    wait(300);
    capture("b-buscando");
    tap(VK_ESCAPE);
    e.when("sin buscar", |v| v["seeking"] == "Done" && !names(v).is_empty());
    wait(500);
    let before = cpu_ms(pid);
    wait(3000);
    let spent = cpu_ms(pid) - before;
    println!("quieto después de todo, en 3 s gasta {spent} ms y tiene {:.1} MB", memory(pid));
    assert!(spent < 30.0, "{spent}");
}
