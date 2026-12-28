//! El explorador de archivos de principio a fin, con el programa de verdad, el ratón y el teclado.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_app::copies;
use tessera_app::win::{self, hwnd, id};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::folder::By;
use tessera_core::tab;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que hay en la carpeta de la prueba, por orden de nombre. Las carpetas, delante.
const ALL: [&str; 8] =
    ["alfa", "Beta", "a otra.lnk", "aquí.cmd", "archivo 2.txt", "archivo 10.txt", "factura.pdf.exe", "Zeta.md"];

fn list<'a>(v: &'a Value, what: &str) -> Vec<&'a str> {
    v[what].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect()
}

fn names(v: &Value) -> Vec<&str> {
    list(v, "names")
}

/// Los elementos del menú abierto, si lo hay.
fn items(v: &Value) -> Vec<&str> {
    v["menu"].as_array().map_or(vec![], |m| m.iter().map(|i| i["text"].as_str().unwrap()).collect())
}

/// Como sale en lo que enseña la ventana.
fn act(a: Act) -> String {
    format!("{a:?}")
}

fn to(path: &Path) -> tab::Place {
    tab::Place::Folder(path.to_string_lossy().into_owned())
}

/// Espera a que se vea una carpeta, ya leída.
fn at(e: &Aparte, path: &Path) -> Value {
    let own = path.to_str().unwrap();
    e.when(&format!("en «{own}»"), |v| v["path"] == own && v["reading"] == false)
}

fn double(e: &Aparte, i: usize) {
    let (x, y) = e.button(&act(Act::Item(i)));
    click(x, y);
    click(x, y);
}

struct Place(PathBuf);

impl Place {
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        std::fs::write(self.at(name), text).unwrap();
        self.at(name)
    }
    fn folder(&self, name: &str) -> PathBuf {
        std::fs::create_dir_all(self.at(name)).unwrap();
        self.at(name)
    }
}

#[test]
fn se_recorren_las_carpetas() {
    // La carpeta temporal puede venir con un nombre corto.
    let dir = std::env::temp_dir().join(format!("explorador-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (short, dir) = (dir.join("cosas"), Place(copies::long(dir)));
    dir.file("tessera.toml", DEFAULT);
    // SAFETY: es la única prueba de este ejecutable y aún no hay más hilos.
    unsafe {
        std::env::set_var("TESSERA_CONFIG_DIR", &dir.0);
        std::env::set_var("TESSERA_STATE_DIR", &dir.0);
    }
    let own = Place(dir.folder("cosas"));
    fill(&own);

    let start = Instant::now();
    let e = Aparte::explorador(DEFAULT, Some(&short));
    let seen = start.elapsed();
    let v = at(&e, &own.0);
    println!("a la vista en {seen:?} y leída en {:?}, con {:.1} MB", start.elapsed(), memory(e.child.id()));
    assert_eq!(names(&v), ALL);
    e.when("delante", |v| v["front"] == true);
    assert_eq!((front(), &v["title"]), (e.hwnd, &Value::from("cosas - Explorador de archivos")));
    wait(300);
    capture("e-detalles");
    teclado(&e, &own);
    raton(&e, &own);
    escribir(&e, &own);
    cambios(&e, &own);
    pestanas(&e, &own);
    copias(&e, &own);
    programas(&e, &own);
    vistas(&e, &own);
    fallos(&e, &own);
    let e = recordar(e, &own);
    muchos(&e, &own);
    drop(e);

    // Los nombres no quedan en el registro.
    let log = std::fs::read_to_string(dir.at("tessera.log")).unwrap_or_default();
    println!("--- registro\n{log}");
    for word in ["cosas", "archivo", "alfa", "Zeta", "explorador-prueba"] {
        assert!(!log.contains(word), "{log}");
    }
    std::fs::remove_dir_all(&dir.0).unwrap();
}

fn fill(own: &Place) {
    own.folder("alfa/más adentro");
    own.folder("Beta");
    own.file("alfa/dentro.txt", "uno");
    own.file("archivo 2.txt", &"dos ".repeat(500));
    own.file("archivo 10.txt", "diez");
    own.file("Zeta.md", "# Título");
    // Solo lo parece: no se abre nunca.
    own.file("factura.pdf.exe", "nada");
    own.file("aquí.cmd", "@cd> \"%~dp0donde.txt\"\r\n");
    let hidden = own.file("oculto.txt", "x");
    let attrib =
        |args: &[&str], path: &Path| assert!(Command::new("attrib").args(args).arg(path).status().unwrap().success());
    attrib(&["+h"], &hidden);
    let (link, target) = (own.at("a otra.lnk"), own.at("Beta"));
    let script =
        "$l=(New-Object -ComObject WScript.Shell).CreateShortcut($env:DESDE); $l.TargetPath=$env:HASTA; $l.Save()";
    let mut made = Command::new("powershell");
    made.args(["-NoProfile", "-Command", script]).env("DESDE", link).env("HASTA", target);
    assert!(made.status().unwrap().success());
}

/// Elegir, entrar y volver sin tocar el ratón.
fn teclado(e: &Aparte, own: &Place) {
    tap(VK_DOWN);
    e.when("la primera", |v| list(v, "picked") == ["alfa"]);
    let start = Instant::now();
    tap(VK_RETURN);
    let v = at(e, &own.at("alfa"));
    println!("de una a otra, con la tecla, en {:?}", start.elapsed());
    assert_eq!(names(&v), ["más adentro", "dentro.txt"]);
    tap(VK_BACK);
    assert_eq!(list(&at(e, &own.0), "picked"), ["alfa"]);
    write("ar");
    e.when("el que empieza así", |v| list(v, "picked") == ["archivo 2.txt"]);
    key(VK_SHIFT, true);
    tap(VK_DOWN);
    tap(VK_DOWN);
    key(VK_SHIFT, false);
    e.when("tres", |v| list(v, "picked") == ["archivo 2.txt", "archivo 10.txt", "factura.pdf.exe"]);
    chord(&[VK_CONTROL, VK_E]);
    e.when("todos", |v| list(v, "picked") == ALL);
    // Arriba, atrás y adelante.
    chord(&[VK_MENU, VK_UP]);
    let v = at(e, own.0.parent().unwrap());
    assert_eq!(list(&v, "picked"), ["cosas"]);
    chord(&[VK_MENU, VK_LEFT]);
    at(e, &own.0);
    chord(&[VK_MENU, VK_RIGHT]);
    at(e, own.0.parent().unwrap());
    chord(&[VK_MENU, VK_LEFT]);
    at(e, &own.0);
    // Los ocultos, y otra vez como estaba.
    chord(&[VK_CONTROL, VK_H]);
    e.when("los ocultos", |v| names(v).contains(&"oculto.txt"));
    chord(&[VK_CONTROL, VK_H]);
    e.when("sin ellos", |v| names(v) == ALL);
}

fn raton(e: &Aparte, own: &Place) {
    let start = Instant::now();
    double(e, 1);
    let v = at(e, &own.at("Beta"));
    println!("con dos clics, en {:?}", start.elapsed());
    assert_eq!(names(&v), [""; 0]);
    wait(300);
    capture("e-vacia");
    click_back();
    at(e, &own.0);
    // Por el camino.
    e.press(&act(Act::To(to(own.0.parent().unwrap()))));
    at(e, own.0.parent().unwrap());
    click_back();
    at(e, &own.0);
    // Con Ctrl y con Mayús.
    let spot = |i: usize| e.button(&act(Act::Item(i)));
    click(spot(2).0, spot(2).1);
    key(VK_CONTROL, true);
    click(spot(4).0, spot(4).1);
    key(VK_CONTROL, false);
    e.when("dos sueltos", |v| list(v, "picked") == ["a otra.lnk", "archivo 2.txt"]);
    key(VK_SHIFT, true);
    click(spot(6).0, spot(6).1);
    key(VK_SHIFT, false);
    e.when("tres seguidos", |v| list(v, "picked") == ["archivo 2.txt", "archivo 10.txt", "factura.pdf.exe"]);
    // Un recuadro, desde debajo del último.
    let last = e.place(&act(Act::Item(7))).unwrap();
    let from = (last.right() - 20, last.bottom() + 60);
    glide(from);
    press(MOUSEEVENTF_LEFTDOWN);
    glide((last.x + 40, last.y - 10));
    wait(100);
    capture("e-recuadro");
    press(MOUSEEVENTF_LEFTUP);
    e.when("los del recuadro", |v| list(v, "picked") == ["factura.pdf.exe", "Zeta.md"]);
    // Los menús del botón derecho: el de uno y el de la carpeta.
    right_click(spot(4).0, spot(4).1);
    let v = e.when("el de uno", |v| v["menu"].is_array());
    assert_eq!((items(&v)[0], list(&v, "picked")), ("Abrir", vec!["archivo 2.txt"]));
    wait(300);
    capture("e-menu-archivo");
    tap(VK_ESCAPE);
    e.when("sin menú", |v| v["menu"].is_null());
    right_click(from.0, from.1);
    let v = e.when("el de la carpeta", |v| v["menu"].is_array());
    assert_eq!((items(&v)[0], list(&v, "picked").len()), ("Ver", 0));
    wait(300);
    capture("e-menu-carpeta");
    tap(VK_ESCAPE);
    e.when("sin menú", |v| v["menu"].is_null());
    // El borde de una columna.
    let wide = |v: &Value| v["columns"][0].as_f64().unwrap();
    let was = wide(&e.view());
    let edge = e.button(&act(Act::Edge(By::Changed)));
    drag(edge, (edge.0 - 40, edge.1));
    e.when("más ancha", |v| (wide(v) - was - 40.0).abs() <= 1.5);
}

/// Los campos: a dónde se va y lo que se busca.
fn escribir(e: &Aparte, own: &Place) {
    chord(&[VK_CONTROL, VK_B]);
    e.when("en el de buscar", |v| v["focus"] == "Field(Seek)" && v["caret"].is_object());
    write("arch 1");
    e.when("uno", |v| names(v) == ["archivo 10.txt"]);
    wait(200);
    capture("e-buscar");
    tap(VK_ESCAPE);
    e.when("todos otra vez", |v| names(v) == ALL);
    chord(&[VK_CONTROL, VK_L]);
    e.when("en la dirección", |v| v["focus"] == "Field(Address)" && v["field"] == own.0.to_str().unwrap());
    write(own.at("AL").to_str().unwrap());
    e.when("una pista", |v| v["buttons"].as_array().unwrap().iter().any(|b| b["act"] == "Hint(0)"));
    wait(200);
    capture("e-direccion");
    tap(VK_DOWN);
    tap(VK_RETURN);
    at(e, &own.at("alfa"));
    tap(VK_BACK);
    at(e, &own.0);
}

/// Lo que hacen otros programas se ve solo.
fn cambios(e: &Aparte, own: &Place) {
    let start = Instant::now();
    own.file("nuevo.txt", "");
    e.when("el nuevo", |v| names(v).contains(&"nuevo.txt"));
    println!("un archivo nuevo sale en {:?}", start.elapsed());
    std::fs::remove_file(own.at("nuevo.txt")).unwrap();
    e.when("ya no está", |v| names(v) == ALL);
}

fn pestanas(e: &Aparte, own: &Place) {
    let many = |v: &Value| v["tabs"].as_array().unwrap().len();
    chord(&[VK_CONTROL, VK_T]);
    let v = e.when("el inicio", |v| many(v) == 2 && v["path"].is_null() && !names(v).is_empty());
    println!("en el inicio: {:?}, en {:?}", names(&v), list(&v, "groups"));
    assert!(names(&v).contains(&r"C:\") && names(&v).iter().any(|n| n.ends_with("Downloads")));
    wait(300);
    capture("e-inicio");
    chord(&[VK_CONTROL, VK_W]);
    e.when("cerrada", |v| many(v) == 1);
    at(e, &own.0);
    // Con el botón del medio, detrás.
    let (x, y) = e.button(&act(Act::Item(0)));
    click_with([MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], x, y);
    let v = e.when("otra detrás", |v| many(v) == 2);
    assert_eq!((&v["at"], &v["tabs"][1]["name"]), (&Value::from(0), &Value::from("alfa")));
    chord(&[VK_CONTROL, VK_TAB]);
    at(e, &own.at("alfa"));
    chord(&[VK_CONTROL, VK_F4]);
    e.when("cerrada", |v| many(v) == 1);
    at(e, &own.0);
}

/// Abrir el programa otra vez.
fn copias(e: &Aparte, own: &Place) {
    let many = |v: &Value| v["tabs"].as_array().unwrap().len();
    let run = |args: &[&Path]| {
        let start = Instant::now();
        let end = Command::new(exe("tessera-explorador.exe")).args(args).status().unwrap();
        println!("se lo pasa a la que hay en {:?}", start.elapsed());
        assert!(end.success());
    };
    run(&[&own.at("Beta")]);
    at(e, &own.at("Beta"));
    assert_eq!(many(&e.view()), 2);
    // La que ya está abierta no se abre dos veces, y se puede pedir que salga algo elegido.
    run(&[Path::new("--elegir"), &own.at("Zeta.md")]);
    let v = at(e, &own.0);
    assert_eq!((many(&v), list(&v, "picked")), (2, vec!["Zeta.md"]));
    run(&[]);
    let v = e.when("el inicio", |v| v["path"].is_null() && v["reading"] == false);
    assert_eq!(many(&v), 3);
    for left in [2, 1] {
        chord(&[VK_CONTROL, VK_W]);
        e.when("una menos", |v| many(v) == left);
    }
    at(e, &own.0);
    // En otra ventana.
    chord(&[VK_CONTROL, VK_N]);
    let two = another(e);
    let v = view_of(two, own.0.parent().unwrap(), "explorador");
    println!("la otra ventana, en {}", v["path"]);
    wait(300);
    capture("e-dos-ventanas");
    chord(&[VK_CONTROL, VK_SHIFT, VK_W]);
    until("cerrada", || !unsafe { IsWindow(Some(hwnd(two))) }.as_bool());
    until("otra vez delante", || front() == e.hwnd);
}

/// Otra ventana del explorador, ya delante.
fn another(e: &Aparte) -> isize {
    let class = |h: &windows::Win32::Foundation::HWND| win::class(*h) == EXPLORADOR && id(*h) != e.hwnd;
    let mut two = None;
    until("otra ventana", || {
        two = win::top_level().into_iter().find(class).map(id).filter(|h| visible(*h) && front() == *h);
        two.is_some()
    });
    two.unwrap()
}

/// Lo que se abre con otros programas, y los accesos directos a carpetas.
fn programas(e: &Aparte, own: &Place) {
    let says = |name: &str| std::fs::read_to_string(own.at(name)).unwrap_or_default().trim_end().to_string();
    at(e, &own.0);
    double(e, 3);
    let start = Instant::now();
    // Los programas se abren en la carpeta en la que están.
    until("lo que escribe", || says("donde.txt") == own.0.to_str().unwrap());
    println!("abierto en {:?}", start.elapsed());
    std::fs::remove_file(own.at("donde.txt")).unwrap();
    e.when("como estaba", |v| names(v) == ALL);
    until("otra vez delante", || front() == e.hwnd);

    double(e, 2);
    at(e, &own.at("Beta"));
    tap(VK_BACK);
    at(e, &own.0);

    // Una consola, escribiéndolo en la dirección como en el de Windows.
    chord(&[VK_CONTROL, VK_L]);
    write("cmd");
    tap(VK_RETURN);
    until("la consola", || front() != e.hwnd && win::title(hwnd(front())).to_lowercase().contains("cmd"));
    wait(500);
    capture("e-consola");
    write("cd> consola.txt");
    tap(VK_RETURN);
    until("dónde está la consola", || says("consola.txt") == own.0.to_str().unwrap());
    write("exit");
    tap(VK_RETURN);
    until("otra vez delante", || front() == e.hwnd);
    std::fs::remove_file(own.at("consola.txt")).unwrap();
    e.when("como estaba", |v| names(v) == ALL);
}

fn vistas(e: &Aparte, own: &Place) {
    e.press("Menu(View)");
    e.when("«Ver»", |v| items(v).contains(&"Iconos grandes"));
    wait(300);
    capture("e-ver");
    e.choose("Iconos grandes");
    e.when("en iconos", |v| v["form"].as_str().unwrap().contains("Icons(96)"));
    wait(400);
    capture("e-iconos");
    // La rueda con Ctrl los hace más grandes.
    glide(e.button(&act(Act::Item(0))));
    key(VK_CONTROL, true);
    wheel(-1.0);
    key(VK_CONTROL, false);
    e.when("más grandes", |v| v["form"].as_str().unwrap().contains("Icons(128)"));
    chord(&[VK_CONTROL, VK_SHIFT, VK_6]);
    e.when("en filas", |v| v["form"].as_str().unwrap().contains("Rows"));
    // Por tamaño, con el título de la columna.
    e.press(&act(Act::Sort(By::Size)));
    e.when("por tamaño", |v| v["form"].as_str().unwrap().contains("Size"));
    println!("por tamaño: {:?}", names(&e.view()));
    e.press("Menu(Sort)");
    e.when("«Ordenar»", |v| items(v).contains(&"Agrupar por"));
    e.choose("Agrupar por");
    e.when("los grupos", |v| items(v).contains(&"Nada"));
    wait(300);
    capture("e-ordenar");
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    e.when("sin menú", |v| v["menu"].is_null());
    e.press(&act(Act::Sort(By::Name)));
    e.when("por nombre", |v| names(v) == ALL);
    at(e, &own.0);
}

/// Una carpeta que no está, y la que desaparece mientras se ve.
fn fallos(e: &Aparte, own: &Place) {
    chord(&[VK_CONTROL, VK_L]);
    write(own.at("ninguna").to_str().unwrap());
    tap(VK_RETURN);
    e.when("no está", |v| v["trouble"] == "Missing");
    wait(300);
    capture("e-no-esta");
    chord(&[VK_MENU, VK_LEFT]);
    at(e, &own.0);
    let gone = own.folder("se va");
    e.when("la nueva", |v| names(v).contains(&"se va"));
    write("se");
    e.when("elegida", |v| list(v, "picked") == ["se va"]);
    tap(VK_RETURN);
    at(e, &gone);
    std::fs::remove_dir(&gone).unwrap();
    at(e, &own.0);
    e.when("sin ella", |v| names(v) == ALL);
}

/// Al cerrar no queda nada, y al volver está como se dejó. Aquí, con un tema claro.
fn recordar(mut e: Aparte, own: &Place) -> Aparte {
    e.press("Menu(View)");
    e.when("«Ver»", |v| items(v).contains(&"Iconos medianos"));
    e.choose("Iconos medianos");
    e.when("en iconos", |v| v["form"].as_str().unwrap().contains("Icons(48)"));
    chord(&[VK_CONTROL, VK_SHIFT, VK_W]);
    let start = Instant::now();
    until_ms(3000, "cerrada", || e.child.try_wait().unwrap().is_some());
    println!("cerrada en {:?}", start.elapsed());
    drop(e);
    std::fs::write(own.0.parent().unwrap().join("tessera.toml"), light_theme()).unwrap();
    let start = Instant::now();
    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    println!("otra vez a la vista en {:?}", start.elapsed());
    let v = at(&e, &own.0);
    assert!(v["form"].as_str().unwrap().contains("Icons(48)"), "{}", v["form"]);
    e.when("delante", |v| v["front"] == true);
    tap(VK_DOWN);
    tap(VK_RIGHT);
    wait(400);
    capture("e-claro");
    chord(&[VK_CONTROL, VK_SHIFT, VK_6]);
    wait(400);
    capture("e-claro-filas");
    e
}

/// Una carpeta con diez mil archivos.
fn muchos(e: &Aparte, own: &Place) {
    let many = own.folder("muchos");
    for i in 0..10_000 {
        std::fs::write(many.join(format!("foto {i}.jpg")), "").unwrap();
    }
    wait(1000);
    let small = memory(e.child.id());
    chord(&[VK_CONTROL, VK_L]);
    write(many.to_str().unwrap());
    let start = Instant::now();
    tap(VK_RETURN);
    e.when("los diez mil", |v| v["many"] == 10_000 && v["reading"] == false);
    let took = start.elapsed();
    wait(1000);
    let (big, cpu) = (memory(e.child.id()), cpu_ms(e.child.id()));
    println!("diez mil en {took:?}: de {small:.1} a {big:.1} MB");
    tap(VK_END);
    e.when("la última", |v| list(v, "picked") == ["foto 9999.jpg"]);
    wait(300);
    capture("e-muchos");
    for _ in 0..20 {
        wheel(-3.0);
        wait(30);
    }
    println!("ir al final y volver con la rueda, {:.0} ms de procesador", cpu_ms(e.child.id()) - cpu);
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert!(big < 40.0, "{big} MB");
}
