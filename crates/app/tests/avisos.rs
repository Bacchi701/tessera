//! Los avisos y el calendario, usados como lo haría una persona. Lo que Windows contaría sale de un guion, y
//! lo que se le pide se apunta. Con avisos de verdad, en `centro.rs`.
#![cfg(windows)]

mod comun;
#[path = "comun/toasts.rs"]
mod toasts;

use comun::*;
use std::process::Command;
use tessera_app::index::Index;
use tessera_app::{sample, win};
use tessera_core::center::*;
use tessera_core::config::DEFAULT;
use tessera_core::notices::{Note, Notice, Notices, stamp};
use toasts::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::w;

const LONG: &str = "Un aviso con mucho que contar, que no cabe en un renglón ni en dos: hay que partirlo por \
    las palabras y, si aún así sobra, acabar con unos puntos suspensivos para que se sepa que sigue.";

#[test]
fn avisos_y_calendario() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    // En una máquina recién encendida, la primera vez tarda.
    until_ms(40_000, "lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("mosaico", || settled(&t, a) && front() == a);

    let list = Index::load().unwrap();
    let map = list.apps.iter().find(|a| a.name == "Character Map").unwrap();
    let now = stamp(&sample::now());
    let notice = |id, app: &str, title: &str, body: &str, ago| Notice {
        id,
        app: app.into(),
        aumid: if app == "Mapa" { map.id.clone() } else { app.into() },
        title: title.into(),
        body: body.into(),
        at: now - ago,
        opens: app == "Mapa",
    };
    let all = [
        notice(9, "Mapa", "El primero", "Con un renglón", 20),
        notice(8, "Mapa", "Uno largo", LONG, 600),
        notice(7, "Mapa", "Otro más", "Con un renglón\ny otro debajo", 5000),
        notice(6, "Mapa", "No se ve de entrada", "", 90_000),
        notice(5, "Mapa", "Tampoco este", "", 400_000),
        notice(4, "Chat de prueba", "Alguien", "¿Quedamos mañana?", 60),
        notice(3, "Chat de prueba", "Otra persona", "Vale", 3000),
    ];
    let without = |gone: &[u32]| Some(all.iter().filter(|n| !gone.contains(&n.id)).cloned().collect());
    let mut p = Paneles::new(&t);
    // Lo que se pide al abrirlos: los que ya se sabían van con ello.
    let opens = |p: &mut Paneles, known: Option<Vec<Notice>>| {
        let (mut asked, mut known) = (vec![], known.unwrap());
        until("se pregunta", || {
            asked.extend(p.asked());
            !asked.is_empty()
        });
        let [Ask::Watch(Watch::Notices(sent))] = &mut asked[..] else { panic!("{asked:?}") };
        [&mut *sent, &mut known].into_iter().for_each(|all| all.sort_by_key(|n| n.id));
        assert_eq!(*sent, known);
    };

    // ---------------------------------------------------------------------- sin permiso
    p.says(Tell::Notices(None));
    let (x, y) = t.button("Panel(Notices)").unwrap().center();
    click(x, y);
    opens(&mut p, Some(vec![]));
    until("que no se pueden leer", || p.reads("Abrir la configuración"));
    p.still();
    wait(300);
    capture("a-sin-permiso");
    assert_eq!(p.window(), Some(front()), "se lleva el teclado");

    // ---------------------------------------------------------------------- con el ratón
    p.says(Tell::Notices(without(&[])));
    until("los avisos", || p.reads("El primero") && p.reads("Otra persona") && !p.reads("Abrir la configuración"));
    p.still();
    wait(300);
    capture("a-oscuro");
    let place = |p: &Paneles| win::window_rect(win::hwnd(p.window().unwrap())).unwrap();
    let over_list = |p: &Paneles| glide((place(p).center().0, place(p).y + 120));
    let whole = place(&p);
    println!("el panel, en {whole:?}, lo lleva {:?}", p.side());
    assert!(whole.x >= 0 && whole.y >= 0 && whole.bottom() <= y, "{whole:?}");
    assert!(p.reads("Ahora") && p.reads("10 min") && p.reads("1 min") && p.reads("50 min"));
    let note = Dial::Note;
    assert!(!p.has(note(Note::Dismiss(6))), "de cada uno, los tres últimos");
    // Los dos programas, con su nombre y su aspa. En una pantalla baja, el segundo está más abajo.
    let of = |aumid: &str| note(Note::DismissApp(image_of(aumid)));
    let (ours, other) = (of(&map.id), of("Chat de prueba"));
    assert!(p.has(ours) && p.has(note(Note::Open(9))));
    over_list(&p);
    p.bring(other, 1.0);
    p.bring(note(Note::Dismiss(4)), 1.0);
    p.bring(note(Note::Dismiss(8)), -1.0);

    // Quitar uno no espera a Windows, y los demás suben.
    p.press(note(Note::Dismiss(8)));
    p.asks(&[Ask::Dismiss(vec![8])]);
    until("quitado", || !p.reads("Uno largo") && p.reads("No se ve de entrada"));
    p.says(Tell::Notices(without(&[8])));
    let more = note(Note::More(image_of(&map.id)));
    p.bring(more, 1.0);
    p.press(more);
    until("todos los suyos", || p.reads("Tampoco este"));
    p.still();
    capture("a-todos");
    // Pulsar uno que no se puede abrir no hace nada.
    p.bring(note(Note::Open(4)), 1.0);
    p.press(note(Note::Open(4)));
    wait(200);
    assert_eq!((p.asked(), p.window()), (vec![], Some(front())));

    // El menú de uno, y el de todo el panel.
    p.bring(note(Note::Open(9)), -1.0);
    p.menu_of(note(Note::Open(9)));
    until("su menú", || t.item("Abrir Mapa").is_some() && t.item("Quitar los de Mapa").is_some());
    wait(300);
    capture("a-menu");
    t.choose("Quitar");
    p.asks(&[Ask::Dismiss(vec![9])]);
    until("sin menú", || p.menus() == 0 && p.window() == Some(front()) && !p.reads("El primero"));
    p.says(Tell::Notices(without(&[8, 9])));
    p.still();
    right_click(place(&p).x + 5, place(&p).y + 5);
    until("el de todos", || t.item("Quitar todos").is_some() && t.item("Ver en Windows").is_some());
    // Si con él abierto Windows quita uno, sigue.
    p.says(Tell::Notices(without(&[7, 8, 9])));
    until("uno menos", || !p.reads("Otro más"));
    assert_eq!(p.menus(), 1);
    tap(VK_ESCAPE);
    until("cerrado", || p.menus() == 0 && p.window() == Some(front()));
    // Los de un programa.
    p.still();
    over_list(&p);
    p.bring(other, 1.0);
    p.press(other);
    p.asks(&[Ask::Dismiss(vec![4, 3])]);
    until("sin sus avisos", || !p.reads("Alguien") && !p.reads("Chat de prueba"));
    p.says(Tell::Notices(without(&[3, 4, 7, 8, 9])));

    // -------------------------------------------------------------------- el calendario
    let month = |by: i64| {
        let first = Notices::new(true, sample::now()).month();
        let to = tessera_core::dates::Date::from_number(first.number() + by * 31 + 14).unwrap();
        to.month_text(true)
    };
    let shows = |by: i64| {
        until(&month(by), || p.reads(&month(by)));
        p.still();
    };
    shows(0);
    assert!(p.reads(&Notices::new(true, sample::now()).today().day_text(true)));
    p.press(note(Note::Month(1)));
    shows(1);
    // Encima, la rueda pasa de mes: hacia abajo, los que vienen.
    wheel(1.0);
    shows(2);
    capture("a-mes");
    wheel(-1.0);
    shows(1);
    p.press(note(Note::Today));
    shows(0);
    tap(VK_PRIOR);
    shows(-1);
    tap(VK_NEXT);
    shows(0);

    // ------------------------------------------------------------------- con el teclado
    p.says(Tell::Notices(without(&[])));
    until("otra vez todos", || p.reads("El primero") && p.reads("Alguien"));
    p.still();
    let on = |what: &str, id: Note| until(what, || p.on() == format!("Note({id:?})"));
    assert_eq!(p.on(), "");
    tap(VK_DOWN);
    on("el primero", Note::Open(9));
    tap(VK_DOWN);
    on("el de debajo", Note::Open(8));
    p.still();
    capture("a-teclado");
    chord(&[VK_SHIFT, VK_F10]);
    until("su menú, con lo primero", || p.state()["menu"][0]["selected"] == 0);
    tap(VK_ESCAPE);
    until("menos menús", || p.menus() == 0 && p.window() == Some(front()));
    tap(VK_DELETE);
    p.asks(&[Ask::Dismiss(vec![8])]);
    until("la marca pasa al siguiente", || p.on() == format!("Note({:?})", Note::Open(7)));
    p.says(Tell::Notices(without(&[8])));
    // Con Intro se abre su programa: su aviso se quita y el panel se cierra.
    let side = p.side().unwrap();
    tap(VK_RETURN);
    p.asks(&[Ask::Dismiss(vec![7])]);
    let opened = || unsafe { FindWindowW(None, w!("Character Map")) }.map(win::id).ok();
    until("abre su programa", || opened().is_some() && p.window().is_none());
    until("su proceso se va", || !alive(side));
    close(opened().unwrap());
    until("cerrado su programa", || opened().is_none());

    // Quitarlos todos: con Windows+N, que lo abre y lo cierra.
    chord(&[VK_LWIN, VK_N]);
    opens(&mut p, without(&[7, 8]));
    until("todos menos uno", || p.reads("El primero") && !p.reads("Uno largo"));
    p.press(note(Note::DismissAll));
    p.asks(&[Ask::Dismiss(vec![9, 7, 6, 5, 4, 3])]);
    p.says(Tell::Notices(Some(vec![])));
    until("ninguno", || p.reads("No hay notificaciones nuevas") && !p.reads("El primero"));
    p.still();
    wait(300);
    capture("a-ninguno");
    chord(&[VK_LWIN, VK_N]);
    until("cerrado con lo mismo", || p.window().is_none());

    // Mientras Windows no contesta se enseñan los que había.
    p.says(Tell::Notices(without(&[])));
    t.ask("toggle notices");
    opens(&mut p, Some(vec![]));
    until("todos de nuevo", || p.reads("El primero") && p.reads("Alguien"));
    t.ask("toggle notices");
    until("cerrados los de nuevo", || p.window().is_none());
    p.hush();
    t.ask("toggle notices");
    opens(&mut p, without(&[]));
    until("los de antes", || p.reads("El primero"));
    p.says(Tell::Notices(without(&[9])));
    until("los de ahora", || !p.reads("El primero") && p.reads("Uno largo"));
    t.ask("toggle notices");
    until("cerrados los de ahora", || p.window().is_none());

    // ------------------------------------------------------------------ el punto del reloj
    let dot = || t.ask("query state")["news"] == true;
    assert!(!dot());
    // Quien mira si queda alguno no cuenta nada más.
    p.hush();
    p.says(Tell::News(true));
    notify("MSEdge", "<text>Uno de verdad</text>");
    // Se mira cuando ya se ha ido su cartel.
    until_ms(45_000, "el punto", dot);
    p.still();
    capture("a-punto");
    let on = t.button("Panel(Notices)").unwrap();
    // `GetPixel` da primero el azul.
    let is = pixel(on.right() - 3, on.y + 3);
    assert!([(16, 0x54), (8, 0xB4), (0, 0xFF)].iter().all(|(at, c)| (is >> at & 0xFF).abs_diff(*c) < 12), "{is:06X}");

    // --------------------------------------------------------------------- con el tema claro
    std::fs::write(t.dir.join("tessera.toml"), light_theme()).unwrap();
    t.ask("reload");
    assert!(dot());
    t.ask("toggle notices");
    opens(&mut p, without(&[9]));
    until("los avisos, en claro", || p.reads("Uno largo"));
    assert!(!dot(), "ya se están viendo");
    p.still();
    wait(300);
    capture("a-claro");
    t.ask("toggle notices");
    until("cerrado el claro", || p.window().is_none());
    assert!(!dot());

    // Llega otro, y su programa lo quita cuando se lee en él: se vuelve a mirar al usar otra ventana.
    p.hush();
    p.says(Tell::News(true));
    notify("MSEdge", "<text>Otro de verdad</text>");
    until_ms(45_000, "otra vez el punto", dot);
    p.hush();
    p.says(Tell::News(false));
    let b = window("rosa", false);
    until_ms(45_000, "sin punto", || !dot());
    close(b);
    p.asked();
    assert!(matches!(p.news[..], [a, b, c] if a < b && b == c), "desde cuándo son nuevos: {:?}", p.news);

    // Si su proceso se muere, otro sigue; y si vuelve a pasar, los enseña Windows. Aquí ya no se espera a
    // ninguno: después de cerrar su panel, Windows a veces no atiende el siguiente.
    p.says(Tell::Notices(without(&[])));
    t.ask("toggle notices");
    opens(&mut p, without(&[9]));
    until("todos por última vez", || p.reads("El primero") && p.reads("Alguien"));
    let kill = |pid: u32| _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status();
    let side = p.side().unwrap();
    kill(side);
    until("otro proceso", || p.side().is_some_and(|s| s != side));
    opens(&mut p, without(&[]));
    kill(p.side().unwrap());
    until("se cierra", || p.window().is_none());
    until("los de Windows", theirs);
    wait(1000);
    capture("a-windows");
    assert!(t.log().contains("se ha caído dos veces"), "{}", t.log());
    tap(VK_ESCAPE);
    until("cerrados los de Windows", || !theirs());
    forget_theirs();

    // Nada de lo que decían se ha quedado en ningún sitio.
    ["centro.json", "centro-pedido.txt"].iter().for_each(|f| std::fs::remove_file(t.dir.join(f)).unwrap());
    for text in ["El primero", "Quedamos", "Otra persona", "Chat de prueba"] {
        assert_eq!(written(&t.dir, text), None, "{text}");
    }
    close(a);
}
