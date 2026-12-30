//! Las columnas de Procesos y de Usuarios, que se eligen con clic derecho en sus títulos.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que se lee en su título, y con qué nombre se recuerda.
const ALL: [(&str, &str); 11] = [
    ("Estado", "state"),
    ("Editor", "maker"),
    ("PID", "pid"),
    ("Nombre del proceso", "file"),
    ("Línea de comandos", "line"),
    ("CPU", "cpu"),
    ("Memoria", "memory"),
    ("Disco", "disk"),
    ("Red", "network"),
    ("GPU", "gpu"),
    ("Motor de GPU", "engine"),
];
/// Las que hay si no se toca nada.
const USUAL: [&str; 3] = ["cpu", "memory", "disk"];
const RESET: &str = "Las de siempre";

struct Page(Tareas);

impl Page {
    fn own(&self) -> Value {
        self.0.view()["columns"].clone()
    }

    /// Dónde está el título de una, si se ve.
    fn head(&self, name: &str) -> Option<(i32, i32)> {
        let v = self.0.view();
        v["heads"][name].is_object().then(|| rect(&v["heads"][name]).center())
    }

    /// Lo que ofrece el menú abierto: lo que se lee, si está puesto y si se puede elegir.
    fn menu(&self) -> Vec<(String, Option<bool>, bool)> {
        let of = |i: &Value| (i["text"].as_str().unwrap().into(), i["on"].as_bool(), i["active"] == true);
        self.0.view()["menu"].as_array().map(|all| all.iter().map(of).collect()).unwrap_or_default()
    }

    fn is_on(&self, text: &str) -> bool {
        self.menu().iter().any(|(t, on, _)| t.starts_with(text) && *on == Some(true))
    }

    fn open_menu(&self, (x, y): (i32, i32)) {
        right_click(x, y);
        until("menú", || !self.menu().is_empty());
        // Se queda donde se suelta el botón: que salga entero.
        wait(300);
    }

    fn shut_menu(&self) {
        until("sin menú", || {
            tap(VK_ESCAPE);
            wait(100);
            self.menu().is_empty()
        });
    }

    /// La fila de un proceso, solo o con otros del mismo programa.
    fn row(&self, pid: u32) -> Option<(Value, Value)> {
        let v = self.0.view();
        let r = v["rows"].as_array()?.iter().find(|r| r["pids"].as_array().unwrap().contains(&json!(pid)))?.clone();
        Some((v, r))
    }

    /// Lo que pone una columna de esa fila.
    fn cell(&self, pid: u32, column: &str) -> String {
        let Some((v, r)) = self.row(pid) else { return String::new() };
        let place = v["columns"].as_array().unwrap().iter().position(|c| c == column);
        place.and_then(|n| r["cells"][n].as_str()).unwrap_or_default().into()
    }
}

/// La cifra con la que empieza un texto.
fn figure(text: &str) -> Option<f32> {
    text.split(' ').next()?.replace(',', ".").parse().ok()
}

/// Esta prueba se manda cosas a sí misma, por dentro del equipo, mientras dura.
fn talk() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut to = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    let mut from = server.accept().unwrap().0;
    std::thread::spawn(move || {
        let mut part = vec![7; 32 << 10];
        while to.write_all(&part).is_ok() && from.read_exact(&mut part).is_ok() {
            wait(10);
        }
    });
}

#[test]
fn columnas() {
    let me = std::process::id();
    talk();
    let p = Page(Tareas::start(DEFAULT));
    until("al frente", || front() == p.0.hwnd);
    assert_eq!(p.own(), json!(USUAL));

    // En un título salen todas, con las que se ven marcadas.
    p.open_menu(p.head("memory").unwrap());
    let menu = p.menu();
    assert_eq!(menu.len(), ALL.len() + 2, "{menu:?}");
    for ((text, on, active), (title, name)) in menu.iter().zip(ALL) {
        assert_eq!((text.as_str(), *on, *active), (title, Some(USUAL.contains(&name)), true));
    }
    assert_eq!(menu.last(), Some(&(RESET.into(), None, false)));
    // Se ponen varias sin que se cierre.
    let start = Instant::now();
    for (text, name) in [("Red", "network"), ("GPU", "gpu")] {
        p.0.choose(text);
        until(text, || p.is_on(text) && p.head(name).is_some());
    }
    until("la red de esta prueba", || figure(&p.cell(me, "network")).is_some_and(|v| v > 0.5));
    println!("con sus cifras a los {} ms; {}", start.elapsed().as_millis(), p.cell(me, "network"));
    capture("co-menu");
    p.shut_menu();
    let _ = unsafe { SetCursorPos(2, 2) };
    wait(1200);
    capture("co-red-y-gpu");

    // Si algo se mueve, quien compone la pantalla usa la tarjeta gráfica.
    let dwm = compositor();
    let other = open("se mueve", Shape { color: 0x40A0E0, ..NORMAL });
    let mut n = 0;
    until("la gráfica", || {
        for _ in 0..20 {
            n += 1;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe { SetWindowPos(hwnd(other), None, 500 + n % 2 * 90, 480, 300, 200, flags) }.unwrap();
            wait(15);
        }
        figure(&p.cell(dwm, "gpu")).is_some_and(|v| v > 0.0)
    });
    let v = p.0.view();
    println!("la gráfica, {} de {}", p.cell(dwm, "gpu"), v["totals"]);
    assert!(v["totals"].as_array().unwrap().iter().all(|t| t != "–"), "{}", v["totals"]);
    close(other);
    until("fuera", || !visible(other));
    win::to_front(hwnd(p.0.hwnd));
    until("al frente otra vez", || front() == p.0.hwnd);

    // Con todas, el menú dice las que no caben, y son las que no se ven.
    p.open_menu(p.head("memory").unwrap());
    for (title, name) in ALL {
        if !p.own().as_array().unwrap().iter().any(|c| c == name) {
            p.0.choose(title);
            until(title, || p.is_on(title));
        }
    }
    assert_eq!(p.own(), json!(ALL.map(|(_, name)| name)));
    for ((text, ..), (title, name)) in p.menu().iter().zip(ALL) {
        let out = if p.head(name).is_none() { "  ·  no cabe" } else { "" };
        assert_eq!(*text, format!("{title}{out}"));
    }
    assert!(p.head("line").is_none() && p.head("gpu").is_some());
    capture("co-todas");
    p.shut_menu();
    let file = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
    until("lo que se dice de esta prueba", || p.cell(me, "line").contains(&file));
    assert_eq!((p.cell(me, "pid"), p.cell(me, "file")), (me.to_string(), file));
    assert_eq!(p.cell(dwm, "engine"), "3D");
    let shell = |v: &Value| {
        let mut all = v["rows"].as_array().unwrap().iter();
        all.find(|r| r["path"].as_str().unwrap().to_lowercase().ends_with(r"\windows\explorer.exe")).cloned()
    };
    until("quién hace el Explorador", || shell(&p.0.view()).is_some_and(|r| r["cells"][1] == "Microsoft Corporation"));
    let _ = unsafe { SetCursorPos(2, 2) };
    wait(1200);
    capture("co-todas-lista");

    // Quitar aquella por la que se ordena devuelve el orden de siempre.
    let (x, y) = p.head("network").unwrap();
    click(x, y);
    until("por la red", || p.0.view()["sort"] == json!(["network", false]));
    p.open_menu((x, y));
    p.0.choose("Red");
    until("por el procesador", || p.0.view()["sort"] == json!(["cpu", false]) && !p.is_on("Red"));
    p.0.choose(RESET);
    until("las de siempre", || p.own() == json!(USUAL));
    assert_eq!(p.menu().last(), Some(&(RESET.into(), None, false)));
    p.shut_menu();

    // Las de una fila van en su menú, delante de abrir el de Windows, que sigue al final.
    write("columnas");
    until("esta prueba", || p.row(me).is_some_and(|(_, r)| !r["rect"].is_null()) && p.0.rows().len() == 1);
    let (x, y) = rect(&p.row(me).unwrap().1["rect"]).center();
    p.open_menu((x, y));
    let texts: Vec<String> = p.menu().into_iter().map(|(t, ..)| t).collect();
    assert!(texts[0] != "Estado" && texts[texts.len() - 2] == "Columnas", "{texts:?}");
    p.0.choose("Columnas");
    p.0.choose("PID");
    until("el número", || p.is_on("PID") && p.cell(me, "pid") == me.to_string());
    capture("co-fila");
    p.shut_menu();
    // Donde no hay nada, las columnas. Con el teclado, lo de la elegida, y si no hay ninguna, también.
    let first = || p.menu().first().map(|(t, ..)| t.clone()).unwrap_or_default();
    p.open_menu((x, y + 150));
    assert_eq!(first(), "Estado");
    p.shut_menu();
    assert!(p.0.view()["selected"].is_null());
    tap(VK_APPS);
    until("el de las columnas", || first() == "Estado");
    p.shut_menu();
    click(x, y);
    until("elegida", || p.0.view()["selected_pids"] == json!([me]));
    tap(VK_APPS);
    until("el de la fila", || first() == texts[0]);
    p.shut_menu();

    // Las gráficas no tienen columnas.
    chord(&[VK_CONTROL, VK_2]);
    until("rendimiento", || p.0.view()["page"] == "performance");
    right_click(x, y);
    wait(500);
    assert_eq!(p.menu(), []);
    // Usuarios lleva las mismas.
    chord(&[VK_CONTROL, VK_5]);
    until("usuarios", || p.0.view()["page"] == "users" && p.head("pid").is_some());
    assert_eq!(p.own(), json!(["pid", "cpu", "memory", "disk"]));
    p.open_menu(p.head("pid").unwrap());
    p.0.choose("Memoria");
    until("sin la memoria", || p.head("memory").is_none());
    p.shut_menu();
    chord(&[VK_CONTROL, VK_1]);
    until("procesos", || p.0.view()["page"] == "processes" && p.head("pid").is_some());
    assert_eq!(p.own(), json!(["pid", "cpu", "disk"]));

    // Y la próxima vez salen las que se dejaron.
    close(p.0.hwnd);
    until("cerrado", || !alive(p.0.child.id()));
    let again = Page(Tareas::start(DEFAULT));
    assert_eq!(again.own(), json!(["pid", "cpu", "disk"]));
}
