//! Lo que se hace con los archivos desde la ventana: crear, cambiar nombres, borrar, copiar, mover y deshacerlo.
#![cfg(windows)]

mod ayudas;
#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use ayudas::*;
use comun::*;
use serde_json::Value;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;
use tessera_app::clipboard;
use tessera_app::win::{self, hwnd};
use tessera_core::browse_menu::Act;
use tessera_core::config::DEFAULT;
use tessera_core::folder::By;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Lo que hay en la carpeta de la prueba.
const ALL: [&str; 4] = ["alfa", "a.txt", "b.txt", "c.txt"];

#[test]
fn se_hacen_cosas_con_los_archivos() {
    let dir = Place::new("explorador-archivos");
    let own = Place(dir.folder("cosas"));
    own.file(r"alfa\dentro.txt", "dentro");
    ALL[1..].iter().for_each(|name| _ = own.file(name, name));
    dir.file("fuera.txt", "fuera");

    let e = Aparte::explorador(DEFAULT, Some(&own.0));
    assert_eq!(names(&at(&e, &own.0)), ALL);
    e.when("delante", |v| v["front"] == true);
    crear(&e, &own);
    nombres(&e, &own);
    varios(&e, &own);
    papelera(&e, &own);
    copiar(&e, &own);
    cortar(&e, &own);
    con_otros(&e, &own);
    preguntas(&e, &own);
    para_siempre(&e, &own);
    caida(&e, &own);
    irse(e, &own);

    dir.is_silent(&["cosas", "alfa", ".txt", "viajes", "explorador-archivos"]);
    std::fs::remove_dir_all(&dir.0).unwrap();
}

fn writing(v: &Value, name: &str) -> bool {
    v["focus"] == "Field(Name)" && v["field"].as_str().is_some_and(|f| f.trim_end_matches(".txt") == name)
}

fn crear(e: &Aparte, own: &Place) {
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_SHIFT, VK_N]);
    e.when("con el nombre por escribir", |v| writing(v, "Nueva carpeta"));
    println!("una carpeta nueva, en {:?}", start.elapsed());
    wait(300);
    capture("a-nueva");
    write("viajes");
    tap(VK_RETURN);
    let v = are(e, own, "", &["alfa", "viajes", "a.txt", "b.txt", "c.txt"]);
    assert_eq!((list(&v, "picked"), &v["focus"]), (vec!["viajes"], &Value::from("List")));
    assert!(own.at("viajes").is_dir());

    // Un documento, desde el menú. Con un nombre cogido no se puede.
    e.press("Menu(New)");
    e.when("«Nuevo»", |v| items(v).contains(&"Documento de texto"));
    e.choose("Documento de texto");
    e.when("con el nombre por escribir", |v| writing(v, "Nuevo documento de texto"));
    write("a");
    tap(VK_RETURN);
    says(e, "Ya hay otro que se llama «a.txt» en la misma carpeta");
    assert!(writing(&e.view(), "a"));
    wait(200);
    capture("a-cogido");
    chord(&[VK_CONTROL, VK_A]);
    write("lista");
    tap(VK_RETURN);
    let v = are(e, own, "", &["alfa", "viajes", "a.txt", "b.txt", "c.txt", "lista.txt"]);
    assert_eq!((list(&v, "picked"), own.read("lista.txt")), (vec!["lista.txt"], Some(String::new())));

    // Y como si nada. Lo que se ha creado va a la Papelera.
    back(e, VK_Z, "Deshecho: cambiar el nombre de «Nuevo documento de texto.txt»");
    back(e, VK_Z, "Deshecho: crear «Nuevo documento de texto.txt»");
    back(e, VK_Z, "Deshecho: cambiar el nombre de «Nueva carpeta»");
    back(e, VK_Z, "Deshecho: crear «Nueva carpeta»");
    are(e, own, "", &ALL);
}

fn nombres(e: &Aparte, own: &Place) {
    pick(e, "a.txt");
    tap(VK_F2);
    e.when("escribiendo", |v| writing(v, "a"));
    write("z");
    let start = Instant::now();
    tap(VK_RETURN);
    let v = are(e, own, "", &["alfa", "b.txt", "c.txt", "z.txt"]);
    println!("otro nombre, en {:?}", start.elapsed());
    assert_eq!((list(&v, "picked"), own.read("z.txt")), (vec!["z.txt"], Some("a.txt".into())));
    // Solo las mayúsculas, y pasando de uno a otro.
    tap(VK_F2);
    write("Z");
    are(e, own, "", &["alfa", "b.txt", "c.txt", "z.txt"]);
    tap(VK_TAB);
    are(e, own, "", &["alfa", "b.txt", "c.txt", "Z.txt"]);
    pick(e, "b.txt");
    tap(VK_F2);
    write("1");
    tap(VK_TAB);
    e.when("el siguiente", |v| writing(v, "c"));
    write("2");
    tap(VK_RETURN);
    are(e, own, "", &["alfa", "1.txt", "2.txt", "Z.txt"]);
    for name in ["c.txt", "b.txt", "z.txt", "a.txt"] {
        back(e, VK_Z, &format!("Deshecho: cambiar el nombre de «{name}»"));
    }
    are(e, own, "", &ALL);
}

/// El nombre de varios a la vez, y lo que hace falta si uno se queda con el de otro o no se puede cambiar.
fn varios(e: &Aparte, own: &Place) {
    let rename = |name: &str| {
        tap(VK_F2);
        e.when("escribiendo", |v| v["focus"] == "Field(Name)");
        write(name);
        e.when(name, |v| writing(v, name));
    };
    // Lo que lleva cada uno dentro.
    let hold = |all: [(&str, &str); 3]| {
        until(&format!("{all:?}"), || all.iter().all(|(name, what)| own.read(name).as_deref() == Some(*what)));
    };
    pick(e, "a.txt");
    chord(&[VK_SHIFT, VK_END]);
    e.when("los tres", |v| list(v, "picked") == ALL[1..]);
    rename("Viaje #");
    wait(300);
    capture("a-varios");
    assert_eq!(names(&e.view()), ALL);
    let start = Instant::now();
    tap(VK_RETURN);
    let v = are(e, own, "", &["alfa", "Viaje 1.txt", "Viaje 2.txt", "Viaje 3.txt"]);
    println!("tres nombres, en {:?}", start.elapsed());
    assert_eq!(list(&v, "picked"), ["Viaje 1.txt", "Viaje 2.txt", "Viaje 3.txt"]);
    hold([("Viaje 1.txt", "a.txt"), ("Viaje 2.txt", "b.txt"), ("Viaje 3.txt", "c.txt")]);
    says(e, "Se ha cambiado el nombre de 3 elementos");

    // Al revés, el primero se queda con el nombre del último.
    let sort = act(Act::Sort(By::Name));
    e.press(&sort);
    let turned = ["alfa", "Viaje 3.txt", "Viaje 2.txt", "Viaje 1.txt"];
    e.when("al revés", |v| names(v) == turned && list(v, "picked").len() == 3);
    rename("Viaje #");
    tap(VK_RETURN);
    hold([("Viaje 1.txt", "c.txt"), ("Viaje 2.txt", "b.txt"), ("Viaje 3.txt", "a.txt")]);
    says(e, "Se ha cambiado el nombre de 2 elementos");
    are(e, own, "", &turned);

    // Uno está abierto en otro programa: lo dice Windows, y con los demás se sigue.
    let held = File::options().read(true).share_mode(0).open(own.at("Viaje 2.txt")).unwrap();
    rename("Mar #");
    tap(VK_RETURN);
    let q = Question::new("File In Use");
    let all = ["Viaje 2.txt", "Mar 3.txt", "Mar 1.txt"];
    // Mientras pregunta ya ha cambiado los otros, y siguen elegidos los tres.
    e.when("los tres, mientras pregunta", |v| list(v, "picked") == all);
    capture("a-varios-en-uso");
    q.press("Skip");
    q.is_gone();
    let v = are(e, own, "", &["alfa", all[0], all[1], all[2]]);
    assert_eq!(list(&v, "picked"), all);
    drop(held);
    hold([("Mar 1.txt", "a.txt"), ("Viaje 2.txt", "b.txt"), ("Mar 3.txt", "c.txt")]);

    for _ in 0..2 {
        back(e, VK_Z, "Deshecho: cambiar el nombre de 2 elementos");
        e.when("ya no se dice nada", |v| v["note"].is_null());
    }
    back(e, VK_Z, "Deshecho: cambiar el nombre de 3 elementos");
    e.press(&sort);
    are(e, own, "", &ALL);
    hold([("a.txt", "a.txt"), ("b.txt", "b.txt"), ("c.txt", "c.txt")]);
}

fn papelera(e: &Aparte, own: &Place) {
    pick(e, "a.txt");
    key(VK_SHIFT, true);
    tap(VK_DOWN);
    key(VK_SHIFT, false);
    e.when("dos", |v| list(v, "picked") == ["a.txt", "b.txt"]);
    let start = Instant::now();
    tap(VK_DELETE);
    e.when("apagados", |v| list(v, "faded") == ["a.txt", "b.txt"] || names(v).len() == 2);
    e.when("sin ellos", |v| names(v) == ["alfa", "c.txt"]);
    println!("dos a la Papelera: se van de la lista en {:?}", start.elapsed());
    says(e, "2 elementos están en la Papelera");
    println!("    y se dice en {:?}", start.elapsed());
    are(e, own, "", &["alfa", "c.txt"]);
    wait(300);
    capture("a-papelera");
    e.press("Undo");
    says(e, "Deshecho: borrar 2 elementos");
    let v = are(e, own, "", &ALL);
    assert_eq!((list(&v, "picked"), own.read("b.txt")), (vec!["a.txt", "b.txt"], Some("b.txt".into())));
    back(e, VK_Y, "Hecho otra vez: borrar 2 elementos");
    are(e, own, "", &["alfa", "c.txt"]);
    back(e, VK_Z, "Deshecho: borrar 2 elementos");
    are(e, own, "", &ALL);
}

fn copiar(e: &Aparte, own: &Place) {
    pick(e, "a.txt");
    chord(&[VK_CONTROL, VK_C]);
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_V]);
    // El nombre lo pone Windows, en su lengua.
    let v = are(e, own, "", &["alfa", "a - Copy.txt", "a.txt", "b.txt", "c.txt"]);
    println!("una copia al lado, en {:?}", start.elapsed());
    e.when("elegida", |v| list(v, "picked") == ["a - Copy.txt"]);
    assert_eq!((v["note"].is_null(), own.read("a - Copy.txt")), (true, Some("a.txt".into())));
    back(e, VK_Z, "Deshecho: copiar «a.txt»");

    // Una carpeta y un archivo, a otra.
    own.folder("otra");
    e.when("la otra", |v| names(v).contains(&"otra"));
    pick(e, "alfa");
    key(VK_CONTROL, true);
    let i = names(&e.view()).iter().position(|n| *n == "b.txt").unwrap();
    e.press(&act(Act::Item(i)));
    key(VK_CONTROL, false);
    e.when("los dos", |v| list(v, "picked") == ["alfa", "b.txt"]);
    chord(&[VK_CONTROL, VK_C]);
    enter(e, own, "otra");
    chord(&[VK_CONTROL, VK_V]);
    are(e, own, "otra", &["alfa", "b.txt"]);
    e.when("elegidos", |v| list(v, "picked") == ["alfa", "b.txt"]);
    assert_eq!(own.read(r"otra\alfa\dentro.txt"), Some("dentro".into()));
    back(e, VK_Z, "Deshecho: copiar 2 elementos");
    are(e, own, "otra", &[]);
    leave(e, own);
    are(e, own, "", &["alfa", "otra", "a.txt", "b.txt", "c.txt"]);
}

fn cortar(e: &Aparte, own: &Place) {
    pick(e, "c.txt");
    chord(&[VK_CONTROL, VK_X]);
    e.when("apagado", |v| list(v, "faded") == ["c.txt"]);
    wait(300);
    capture("a-cortado");
    enter(e, own, "otra");
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_V]);
    are(e, own, "otra", &["c.txt"]);
    println!("movido en {:?}", start.elapsed());
    until("nada que pegar", || !clipboard::has_files());
    back(e, VK_Z, "Deshecho: mover «c.txt»");
    are(e, own, "otra", &[]);
    leave(e, own);
    let v = are(e, own, "", &["alfa", "otra", "a.txt", "b.txt", "c.txt"]);
    assert_eq!(list(&v, "faded"), [""; 0]);
}

/// Una orden de PowerShell, y lo que contesta.
fn shell(order: &str, path: &Path) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", order]).env("RUTA", path).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().into()
}

/// Lo que se copia aquí lo pegan los demás, y al revés.
fn con_otros(e: &Aparte, own: &Place) {
    pick(e, "b.txt");
    chord(&[VK_CONTROL, VK_C]);
    until("copiado", clipboard::has_files);
    let there = shell("(Get-Clipboard -Format FileDropList).FullName", Path::new(""));
    assert_eq!(there, own.at("b.txt").to_str().unwrap());
    let outside = own.0.parent().unwrap().join("fuera.txt");
    shell("Set-Clipboard -LiteralPath $env:RUTA", &outside);
    chord(&[VK_CONTROL, VK_V]);
    are(e, own, "", &["alfa", "otra", "a.txt", "b.txt", "c.txt", "fuera.txt"]);
    assert!(outside.exists());
    back(e, VK_Z, "Deshecho: copiar «fuera.txt»");
}

fn is_on(e: &Aparte) -> bool {
    unsafe { IsWindowEnabled(hwnd(e.hwnd)) }.as_bool()
}

/// Encima de otro que se llama igual, lo pregunta Windows, y entretanto se puede seguir.
fn preguntas(e: &Aparte, own: &Place) {
    own.file(r"otra\b.txt", "el de antes");
    e.when("ya no se dice nada", |v| v["note"].is_null());
    pick(e, "b.txt");
    chord(&[VK_CONTROL, VK_C]);
    enter(e, own, "otra");
    e.when("el de antes", |v| names(v) == ["b.txt"]);
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_V]);
    let q = Question::new("Replace or Skip Files");
    println!("pregunta a los {:?}", start.elapsed());
    assert!(is_on(e));
    capture("a-pregunta");
    close(q.window);
    q.is_gone();
    until("otra vez delante", || front() == e.hwnd);
    assert_eq!(own.read(r"otra\b.txt"), Some("el de antes".into()));
    chord(&[VK_CONTROL, VK_V]);
    let q = Question::new("Replace or Skip Files");
    q.press("Replace the file in the destination");
    q.is_gone();
    until("el nuevo", || own.read(r"otra\b.txt").as_deref() == Some("b.txt"));
    let v = e.when("elegido", |v| list(v, "picked") == ["b.txt"]);
    assert!(v["note"].is_null(), "{}", v["note"]);
    until("otra vez delante", || front() == e.hwnd);
    leave(e, own);
}

fn para_siempre(e: &Aparte, own: &Place) {
    pick(e, "c.txt");
    chord(&[VK_SHIFT, VK_DELETE]);
    let q = Question::new("Delete File");
    assert!(!is_on(e));
    capture("a-para-siempre");
    q.press("No");
    q.is_gone();
    until("otra vez delante", || is_on(e) && front() == e.hwnd);
    are(e, own, "", &["alfa", "otra", "a.txt", "b.txt", "c.txt"]);
    chord(&[VK_SHIFT, VK_DELETE]);
    Question::new("Delete File").press("Yes");
    let v = are(e, own, "", &["alfa", "otra", "a.txt", "b.txt"]);
    assert!(v["note"].is_null(), "{}", v["note"]);
    until("otra vez delante", || is_on(e) && front() == e.hwnd);
}

/// Si el proceso se cae preguntando algo, la ventana se puede seguir usando.
fn caida(e: &Aparte, own: &Place) {
    pick(e, "b.txt");
    chord(&[VK_SHIFT, VK_DELETE]);
    let q = Question::new("Delete File");
    let pid = win::pid(hwnd(q.window));
    assert_ne!(pid, e.child.id());
    let end = Command::new("taskkill").args(["/f", "/pid", &pid.to_string()]).output().unwrap();
    println!("parado: {}", String::from_utf8_lossy(&end.stdout).trim());
    says(e, "Windows no ha acabado lo que se le ha pedido");
    until("se puede usar", || is_on(e) && front() == e.hwnd);
    capture("a-caida");
    pick(e, "otra");
    are(e, own, "", &["alfa", "otra", "a.txt", "b.txt"]);
}

/// Lo que se ha pedido se hace aunque se cierre al momento, y un nombre a medio escribir se queda puesto.
fn irse(mut e: Aparte, own: &Place) {
    let gone = |e: &mut Aparte| until("cerrada", || e.child.try_wait().unwrap().is_some());
    pick(&e, "a.txt");
    chord(&[VK_CONTROL, VK_X]);
    enter(&e, own, "otra");
    chord(&[VK_CONTROL, VK_V]);
    chord(&[VK_CONTROL, VK_SHIFT, VK_W]);
    gone(&mut e);
    assert_eq!((own.read(r"otra\a.txt"), own.read("a.txt")), (Some("a.txt".into()), None));
    drop(e);

    let mut e = Aparte::explorador(DEFAULT, Some(&own.0));
    at(&e, &own.0);
    e.when("delante", |v| v["front"] == true);
    pick(&e, "b.txt");
    tap(VK_F2);
    write("último");
    // Pedido por otro programa, el cierre se atiende antes que las teclas que falten.
    e.when("escrito", |v| writing(v, "último"));
    close(e.hwnd);
    gone(&mut e);
    assert_eq!((own.read("último.txt"), own.read("b.txt")), (Some("b.txt".into()), None));
    drop(e);

    // Lo que haga Windows sigue sin la ventana.
    (0..2000).for_each(|i| _ = own.file(&format!(r"muchos\{i}.dat"), "x"));
    let mut e = Aparte::explorador(DEFAULT, Some(&own.0));
    at(&e, &own.0);
    e.when("delante", |v| v["front"] == true);
    pick(&e, "muchos");
    chord(&[VK_CONTROL, VK_C]);
    enter(&e, own, "otra");
    chord(&[VK_CONTROL, VK_V]);
    let there = || std::fs::read_dir(own.at(r"otra\muchos")).map_or(0, |d| d.count());
    until("empieza", || there() > 0);
    // La ventana en la que Windows cuenta cómo va puede haberse puesto delante.
    println!("al empezar está delante «{}»", win::class(hwnd(front())));
    close(e.hwnd);
    gone(&mut e);
    let then = there();
    until_ms(30_000, "los dos mil", || there() == 2000);
    println!("al cerrar había {then}, y ha acabado con los 2.000");
}
