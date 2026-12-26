//! Clic derecho en la barra, en un programa, en el reloj y en el inicio, y los atajos
//! con la tecla Windows, usados como lo haría una persona.
#![cfg(windows)]

mod comun;

use comun::*;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn clic_derecho_y_atajos() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let menu = || state()["menu"].as_array().map_or(0, Vec::len);
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    println!("vidrio: {}", t.ask("query stats")["glass"]);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    let b = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("mosaico", || settled(&t, a) && settled(&t, b) && front() == b);
    wait(700);
    capture("m-barra");
    println!("reposo {}", t.ask("query stats"));

    // En un hueco de la barra: lo primero, el Administrador de tareas.
    let (screen, start) = (win::screens()[0].full, t.button("Panel(Launcher)").unwrap());
    let y = start.center().1;
    let apps: Vec<Rect> = (0..).map_while(|i| t.button(&format!("App({i})"))).collect();
    let empty = apps[0].x / 2 + start.right() / 2;
    println!("botones {apps:?}, hueco en {empty}");
    right_click(empty, y);
    until("menú de la barra", || menu() == 1);
    until("con el teclado", || front() != b);
    wait(400);
    capture("m-menu");
    println!("menú {}", t.ask("query stats"));
    // Escape lo cierra y devuelve el teclado.
    tap(VK_ESCAPE);
    until("cerrado", || menu() == 0);
    until("el teclado vuelve", || front() == b);
    right_click(empty, y);
    t.choose("Administrador de tareas");
    until("administrador de tareas", || find(TAREAS).is_some());
    assert_eq!(menu(), 0);
    until("delante", || find(TAREAS) == Some(front()));
    wait(900);
    // Se cierra para que no tape a ninguna: aquí no caben cuatro.
    gone(TAREAS);
    until("en su sitio", || settled(&t, a) && settled(&t, b));

    // Pulsar en otra parte lo cierra.
    right_click(empty, y);
    until("menú otra vez", || menu() == 1);
    let to = win::visible_rect(hwnd(a)).unwrap().center();
    click(to.0, to.1);
    until("cerrado con un clic fuera", || menu() == 0 && front() == a);

    // Los ajustes se prueban sin que el menú se vaya, y quedan en el archivo.
    let text = || std::fs::read_to_string(t.dir.join("tessera.toml")).unwrap();
    right_click(empty, y);
    t.choose("Personalizar");
    until("submenú", || menu() == 2);
    wait(400);
    capture("m-personalizar");
    assert_eq!(t.item("Animaciones").unwrap()["on"], true);
    t.choose("Animaciones");
    until("sin animaciones", || t.item("Animaciones").is_some_and(|i| i["on"] == false));
    assert!(text().contains("\nenabled = false\nduration_ms"), "{}", text());
    t.choose("Animaciones");
    until("con animaciones", || t.item("Animaciones").is_some_and(|i| i["on"] == true));
    t.choose("Color");
    until("colores", || menu() == 3);
    wait(400);
    capture("m-colores");
    t.choose("Coral");
    until("otro acento", || t.item("Coral").is_some_and(|i| i["on"] == true));
    assert!(text().contains("acento = \"#F7768E\""), "{}", text());
    wait(400);
    capture("m-coral");
    t.choose("Azul");
    until("el de antes", || t.item("Azul").is_some_and(|i| i["on"] == true));
    // Con el teclado: a la izquierda se vuelve de un submenú y Escape acaba cerrando.
    tap(VK_LEFT);
    until("un nivel menos", || menu() == 2);
    tap(VK_ESCAPE);
    until("dos menos", || menu() == 1);
    tap(VK_ESCAPE);
    until("ninguno", || menu() == 0);
    until("el teclado vuelve otra vez", || front() == a);

    // Un programa: sus ventanas, llevarlas a otro escritorio y cerrarlas.
    let spot = || {
        let s = state();
        let i =
            s["apps"].as_array()?.iter().position(|p| p["windows"].as_array().is_some_and(|w| w.contains(&a.into())));
        Some(t.button(&format!("App({})", i?))?.center())
    };
    let (x, _) = spot().unwrap();
    right_click(x, y);
    until("menú del programa", || menu() == 1);
    wait(400);
    capture("m-programa");
    t.choose("roja");
    until("la elegida, delante", || front() == b && menu() == 0);
    right_click(x, y);
    t.choose("Fuera del mosaico");
    let floats = || state()["wm"]["workspaces"][0]["floating"].as_array().is_some_and(|f| f.contains(&b.into()));
    until("flota", floats);
    right_click(x, y);
    t.choose("Fuera del mosaico");
    until("de vuelta", || !floats());
    right_click(x, y);
    t.choose("Mover a otro escritorio");
    t.choose("Escritorio 3");
    until("se fue", || visible(a) != visible(b) && menu() == 0);
    let gone = if visible(a) { b } else { a };

    // Un escritorio: ir a él y cambiar su disposición sin estar en él.
    let space = t.button("Workspace(3)").unwrap().center();
    right_click(space.0, space.1);
    until("menú del escritorio", || menu() == 1);
    t.choose("Disposición");
    t.choose("Columnas");
    until("en columnas", || state()["wm"]["workspaces"][2]["layout"] == "columns");
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    until("cerrado también", || menu() == 0);
    // El reemplazo de las herramientas de Windows, apagado: aquí nadie lo ha puesto.
    right_click(empty, y);
    t.choose("Tessera");
    until("el interruptor", || t.item("Ocupar el lugar de las").is_some_and(|i| i["on"] == false));
    wait(400);
    capture("m-tessera");
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    until("cerrado el de Tessera", || menu() == 0);
    right_click(space.0, space.1);
    t.choose("Ir a este escritorio");
    until("en el tercero", || visible(gone));
    t.ask("send 1");
    t.ask("workspace 1");
    until("juntas", || visible(a) && visible(b));
    wait(700);

    // El reloj y el botón de inicio.
    let clock = t.button("Panel(Controls)").unwrap().center();
    right_click(clock.0, clock.1);
    until("menú del reloj", || t.item("Bloquear").is_some());
    wait(300);
    capture("m-reloj");
    tap(VK_ESCAPE);
    until("reloj cerrado", || menu() == 0);
    right_click(start.center().0, y);
    until("menú del inicio", || t.item("Ejecutar").is_some());
    wait(300);
    capture("m-inicio");
    tap(VK_ESCAPE);
    until("inicio cerrado", || menu() == 0);

    // Dentro del inicio, en un programa, sin que el inicio se vaya.
    t.ask("toggle launcher");
    until("inicio", || panel().is_some_and(|p| p == front()));
    wait(700);
    let first = t.button("Pick(0)").unwrap().center();
    right_click(first.0, first.1);
    until("menú dentro del inicio", || t.item("Mover al grupo").is_some());
    wait(300);
    capture("m-fijado");
    assert!(panel().is_some(), "el inicio sigue abierto");
    tap(VK_ESCAPE);
    until("solo queda el inicio", || menu() == 0 && panel().is_some_and(|p| p == front()));
    tap(VK_ESCAPE);
    until("tampoco el inicio", || panel().is_none());

    // Atajos con la tecla Windows.
    chord(&[VK_LWIN, VK_X]);
    until("Win+X", || t.item("Ejecutar").is_some());
    chord(&[VK_LWIN, VK_X]);
    until("Win+X otra vez", || menu() == 0);
    chord(&[VK_LWIN, VK_A]);
    until("Win+A", || panel().is_some());
    wait(500);
    capture("m-controles");
    chord(&[VK_LWIN, VK_A]);
    until("Win+A otra vez", || panel().is_none());
    chord(&[VK_LWIN, VK_F1]);
    until("hoja de atajos", || state()["shows"]["keys"] == false);
    wait(500);
    capture("m-hoja");
    tap(VK_ESCAPE);
    until("hoja cerrada", || panel().is_none());
    until("de nuevo una de las dos", || [a, b].contains(&front()));
    // Las flechas llevan la ventana de un hueco a otro.
    let (me, before) = (front(), t.tile(front()).unwrap());
    let right = before.x > screen.w / 4;
    chord(&[VK_LWIN, if right { VK_LEFT } else { VK_RIGHT }]);
    until("cambió de hueco", || t.tile(me).is_some_and(|r| r != before));
    until("y se colocó", || settled(&t, me));
    // Hacia arriba va subiendo de hueco y, cuando no hay más, ocupa todo.
    let whole = || state()["wm"]["workspaces"][0]["layout"] == "monocle";
    for _ in 0..5 {
        if !whole() {
            chord(&[VK_LWIN, VK_UP]);
            wait(400);
        }
    }
    until("ocupa todo", whole);
    chord(&[VK_LWIN, VK_DOWN]);
    until("vuelve al mosaico", || state()["wm"]["workspaces"][0]["layout"] == "dwindle");
    // Soltar la tecla después de un atajo no abre el inicio.
    wait(400);
    assert!(panel().is_none() && menu() == 0);
    assert_eq!(front(), me);

    // «Finalizar tarea» acaba con un programa que no se quiere cerrar.
    right_click(empty, y);
    t.choose("Administrador de tareas");
    until("otra vez delante", || find(TAREAS) == Some(front()));
    let tasks = find(TAREAS).unwrap();
    let icon = || {
        let state = state();
        let mut apps = state["apps"].as_array().unwrap().iter();
        let i = apps.position(|p| p["windows"].as_array().is_some_and(|w| w.contains(&tasks.into())))?;
        t.button(&format!("App({i})"))
    };
    until("en la barra", || icon().is_some());
    // Al entrar en la barra, los iconos se apartan.
    wait(900);
    let on = icon().unwrap().center();
    right_click(on.0, on.1);
    t.choose("Finalizar tarea");
    until("terminado", || !unsafe { IsWindow(Some(hwnd(tasks))) }.as_bool());
    println!("final {}", t.ask("query stats"));
    close(a);
    close(b);
}
