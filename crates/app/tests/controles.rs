//! El centro de control, usado como lo haría una persona: con el ratón, con la rueda y con el teclado. Las
//! máquinas de pruebas no tienen sonido, radios ni una pantalla con brillo: lo que Windows contaría sale
//! de un guion, y lo que se le pide se apunta. Con Windows de verdad, en `centro.rs`.
#![cfg(windows)]

mod comun;

use comun::*;
use std::process::Command;
use std::time::Instant;
use tessera_app::index::Index;
use tessera_app::programs::LISTED;
use tessera_app::{tweaks, win};
use tessera_core::center::*;
use tessera_core::command::Media;
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn device(id: &str, name: &str, chosen: bool) -> Device {
    Device { id: id.into(), name: name.into(), chosen }
}

fn voice(key: &str, name: &str, path: &str, at: f32) -> Voice {
    Voice { key: key.into(), name: name.into(), path: path.into(), level: Level { at, muted: false } }
}

fn kill(pid: u32) {
    let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status();
}

#[test]
fn centro_de_control() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    // En una máquina recién encendida, la primera vez tarda.
    until_ms(40_000, "lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("mosaico", || settled(&t, a) && front() == a);

    let screen = win::screens()[0];
    let watch = || Ask::Watch(Watch::Center { screen: win::output_of(screen.id), cover: 48 });
    let list = Index::load().unwrap();
    let map = list.apps.iter().find(|a| a.name == "Character Map").unwrap();
    println!("{map:?}, {:?}", watch());
    let sound = Sound {
        outputs: vec![device("uno", "Altavoces de prueba", true), device("dos", "Auriculares de prueba", false)],
        voices: vec![
            voice("hh", "Ayuda", r"C:\Windows\hh.exe", 100.0),
            voice("mapa", "Mapa", &map.target, 60.0),
            voice("nadie", "Nadie", r"C:\no\existe.exe", 30.0),
            voice("tienda", "Tienda", &format!("{LISTED}{}", map.id), 80.0),
            voice("", "", "", 100.0),
        ],
        inputs: vec![device("tres", "Micrófono de prueba", true)],
        mic: Some(Level { at: 90.0, muted: false }),
    };
    let song = "Una canción con eñe";
    let (title, artist, name) = (song.into(), "Quien la canta".into(), "Reproductor".into());
    let playing = Playing { title, artist, name, on: true, next: true, previous: false };
    let dots: Vec<u8> = (0..48 * 48u32).flat_map(|i| [(i % 48 * 5) as u8, 60, (i / 48 * 5) as u8, 255]).collect();
    let mut p = Paneles::new(&t);
    p.says(Tell::Net(Net { link: Link::Wifi, name: "Red de prueba".into(), internet: true }));
    p.says(Tell::Radios(Radios { wifi: Some(true), bluetooth: Some(true), mobile: None }));
    p.says(Tell::Energy(Some(Energy::Balanced)));
    p.says(Tell::Night(Some(false)));
    p.says(Tell::Light(Some(60.0)));
    p.says(Tell::Sound(sound.clone()));
    p.says(Tell::Playing(Some(playing)));
    p.says(Tell::Cover(Some(Cover::new(48, &dots))));

    // --------------------------------------------------------- con el ratón, desde la barra
    let (x, y) = t.button("Panel(Controls)").unwrap().center();
    click(x, y);
    p.asks(&[watch()]);
    until("lo que cuenta Windows", || p.reads("Red de prueba") && p.reads(song));
    p.still();
    wait(300);
    capture("c-oscuro");
    let whole = win::window_rect(win::hwnd(p.window().unwrap())).unwrap();
    println!("el panel, en {whole:?}, lo lleva {:?}", p.side());
    let inside = |r: Rect| r.x >= 0 && r.y >= 0 && r.right() <= screen.full.w && r.bottom() <= y;
    assert!(inside(whole), "{whole:?}");
    assert_eq!(p.window(), Some(front()), "se lleva el teclado");
    assert!(p.reads("Reproductor") && p.reads("Quien la canta") && p.reads("60"));
    assert!(p.has(Dial::Media(Media::Next)) && !p.has(Dial::Media(Media::Previous)));

    // Se enseña lo que se pide sin esperar a que Windows lo haga.
    assert!(!p.reads("Apagado") || !tweaks::is_dark());
    p.press(Dial::Tile(Tile::Bluetooth));
    p.asks(&[Ask::Bluetooth(false)]);
    p.says(Tell::Radios(Radios { wifi: Some(true), bluetooth: Some(false), mobile: None }));
    p.press(Dial::Tile(Tile::Energy));
    p.asks(&[Ask::Energy(Energy::Best)]);
    assert!(p.reads("Rendimiento"));
    p.says(Tell::Energy(Some(Energy::Best)));
    p.press(Dial::Media(Media::PlayPause));
    p.asks(&[Ask::Media(Media::PlayPause)]);
    p.press(Dial::Tile(Tile::Night));
    p.asks(&[Ask::Night(true)]);
    assert!(p.reads("Encendida"));
    p.says(Tell::Failed(Ask::Night(true)));
    until("no se pudo", || p.reads("No se pudo"));
    until("y deja de decirlo", || p.reads("Apagada") && !p.reads("No se pudo"));

    // Lo que hace Tessera por su cuenta.
    let dark = tweaks::is_dark();
    p.press(Dial::Tile(Tile::Dark));
    until("cambia el tema de Windows", || tweaks::is_dark() != dark);
    p.press(Dial::Tile(Tile::Dark));
    until("y vuelve", || tweaks::is_dark() == dark);
    p.press(Dial::Tile(Tile::Tiling));
    until("el mosaico, en pausa", || p.reads("En pausa"));
    p.press(Dial::Tile(Tile::Tiling));
    until("otra vez en marcha", || !p.reads("En pausa"));
    assert_eq!(p.asked(), []);

    // El brillo se arrastra, y con la rueda encima va de cinco en cinco.
    let bar = p.place(Dial::Light);
    let along = |r: Rect, part: f32| (r.x + (r.w as f32 * part) as i32, r.center().1);
    drag(along(bar, 0.25), along(bar, 0.75));
    wait(100);
    let pulled = p.asked();
    println!("al arrastrar: {pulled:?}");
    let to = |a: &Ask| if let Ask::Light(to) = a { *to } else { panic!("{a:?}") };
    assert!(pulled.len() > 3 && pulled.iter().map(to).is_sorted(), "{pulled:?}");
    let last = to(pulled.last().unwrap());
    assert!((23.0..27.0).contains(&to(&pulled[0])) && (73.0..77.0).contains(&last), "{pulled:?}");
    wheel(-1.0);
    p.asks(&[Ask::Light(last + 5.0)]);
    p.says(Tell::Light(Some(last + 5.0)));

    // ----------------------------------------------------------------------- los menús
    let tile = p.place(Dial::Tile(Tile::Energy));
    p.press(Dial::More(Tile::Energy));
    t.choose("Eficiencia");
    p.asks(&[Ask::Energy(Energy::Saver)]);
    until("sigue abierto, con lo elegido", || t.item("Eficiencia").is_some_and(|i| i["on"] == true));
    p.says(Tell::Energy(Some(Energy::Saver)));
    let first = |p: &Paneles| win::hwnd(p.state()["menu"][0]["window"].as_i64().unwrap() as isize);
    let menu = win::window_rect(first(&p)).unwrap();
    println!("botón {tile:?}, menú {menu:?}");
    assert!(menu.y >= tile.bottom() || menu.bottom() <= tile.y, "no tapa su botón");
    wait(300);
    capture("c-menu");
    // La misma flecha lo cierra, y no lo vuelve a abrir.
    p.press(Dial::More(Tile::Energy));
    until("menú cerrado", || p.menus() == 0);
    wait(500);
    assert_eq!((p.menus(), p.window()), (0, Some(front())));
    // Pulsar otra cosa del panel lo cierra y hace lo suyo.
    p.press(Dial::More(Tile::Energy));
    until("menú otra vez", || p.menus() == 1);
    p.press(Dial::Tile(Tile::Bluetooth));
    p.asks(&[Ask::Bluetooth(true)]);
    p.says(Tell::Radios(Radios { wifi: Some(true), bluetooth: Some(true), mobile: None }));
    until("sin menú", || p.menus() == 0 && p.window() == Some(front()));
    // Donde no hay nada, el de todo el panel.
    right_click(whole.x + 9, whole.y + 9);
    until("el de siempre", || t.item("Bloquear").is_some());
    tap(VK_ESCAPE);
    until("cerrado", || p.menus() == 0 && p.window() == Some(front()));

    // Los botones que salen se eligen sin que el menú se vaya, y quedan en la configuración.
    let kept = || std::fs::read_to_string(t.dir.join("tessera.toml")).unwrap();
    p.menu_of(Dial::Tile(Tile::Night));
    t.choose("Elegir los botones");
    t.choose("Modo avión");
    until("un botón más", || p.has(Dial::Tile(Tile::Airplane)));
    assert_eq!((p.menus(), t.item("Modo avión").unwrap()["on"].clone()), (2, true.into()));
    let usual = r#"[controls]
tiles = ["network", "bluetooth", "dark", "tiling", "energy", "night", "capture", "taskbar", "airplane"]"#;
    assert!(kept().contains(usual), "{}", kept());
    // También el del propio menú: se quita, y su menú sigue.
    t.choose("Luz nocturna");
    until("sin ese botón", || !p.has(Dial::Tile(Tile::Night)));
    p.still();
    capture("c-elegir");
    assert_eq!(p.menus(), 2);
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    until("sin menús", || p.menus() == 0 && p.window() == Some(front()));

    // ------------------------------------------------------------------- con el teclado
    let goes = |k: VIRTUAL_KEY, to: Dial| {
        tap(k);
        until(&format!("{k:?} lleva a {to:?}"), || p.on() == format!("{to:?}"));
    };
    assert_eq!(p.on(), "");
    goes(VK_DOWN, Dial::Tile(Tile::Network));
    goes(VK_RIGHT, Dial::More(Tile::Network));
    goes(VK_RIGHT, Dial::Tile(Tile::Bluetooth));
    goes(VK_LEFT, Dial::More(Tile::Network));
    goes(VK_LEFT, Dial::Tile(Tile::Network));
    goes(VK_DOWN, Dial::Tile(Tile::Dark));
    goes(VK_DOWN, Dial::Tile(Tile::Energy));
    p.still();
    capture("c-teclado");
    // Alt y F10 solas abrirían el menú de la ventana de Windows, que aquí no se ve y se queda el teclado.
    tap(VK_F10);
    tap(VK_MENU);
    goes(VK_UP, Dial::Tile(Tile::Dark));
    goes(VK_DOWN, Dial::Tile(Tile::Energy));
    chord(&[VK_SHIFT, VK_F10]);
    let marked = |n: usize| p.state()["menu"][0]["selected"] == n;
    until("el menú, con lo primero marcado", || marked(0));
    tap(VK_DOWN);
    until("lo segundo", || marked(1));
    tap(VK_RETURN);
    p.asks(&[Ask::Energy(Energy::Balanced)]);
    p.says(Tell::Energy(Some(Energy::Balanced)));
    tap(VK_ESCAPE);
    until("solo el panel", || p.menus() == 0 && p.window() == Some(front()));
    assert_eq!(p.on(), "Tile(Energy)");
    // Mantener una tecla que hace algo lo hace una vez.
    [true, true, true, false].into_iter().for_each(|down| key(VK_SPACE, down));
    p.asks(&[Ask::Energy(Energy::Best)]);
    p.says(Tell::Energy(Some(Energy::Best)));
    // En una barra, las flechas la mueven.
    while p.on() != "Light" {
        let was = p.on();
        tap(VK_TAB);
        until("lo siguiente", || p.on() != was);
    }
    tap(VK_HOME);
    p.asks(&[Ask::Light(0.0)]);
    tap(VK_RIGHT);
    p.asks(&[Ask::Light(5.0)]);
    tap(VK_PRIOR);
    p.asks(&[Ask::Light(15.0)]);
    p.says(Tell::Light(Some(15.0)));

    // ------------------------------------------------------------------ la página de sonido
    p.press(Dial::Mixer);
    until("la página de sonido", || p.shows()["page"] == "sound");
    p.still();
    wait(300);
    capture("c-sonido");
    assert!(p.reads("Auriculares de prueba") && p.reads("Sonidos del sistema") && !p.reads("Red de prueba"));
    let seen: Vec<u32> = (0..4).map(|i| contrast(p.place(Dial::Hush(i)))).collect();
    println!("los iconos resaltan {seen:?}");
    assert!(seen.iter().all(|c| *c > 40), "cada uno con su icono: {seen:?}");
    p.press(Dial::Output(1));
    p.asks(&[Ask::Output("dos".into())]);
    p.press(Dial::Hush(0));
    p.asks(&[Ask::Hush(Who::Voice("hh".into()), true)]);
    let bar = p.place(Dial::Voice(1));
    drag(along(bar, 0.6), along(bar, 0.2));
    wait(100);
    let pulled = p.asked();
    let last = pulled.last().cloned();
    let ours = |a: &Ask| matches!(a, Ask::Level(Who::Voice(key), _) if key == "mapa");
    assert!(pulled.len() > 3 && pulled.iter().all(ours), "{pulled:?}");
    assert!(matches!(last, Some(Ask::Level(_, to)) if (17.0..23.0).contains(&to)), "{last:?}");

    // El menú de un programa sigue al suyo si la lista cambia, y se va con él.
    p.menu_of(Dial::Voice(1));
    until("su menú", || t.item("Silenciar").is_some());
    let mut other = sound.clone();
    other.voices.insert(0, voice("antes", "Antes", "", 10.0));
    p.says(Tell::Sound(other.clone()));
    until("uno más", || p.reads("Antes"));
    t.choose("Silenciar");
    p.asks(&[Ask::Hush(Who::Voice("mapa".into()), true)]);
    until("silenciado", || t.item("Silenciar").is_some_and(|i| i["on"] == true));
    other.voices.retain(|v| v.key != "mapa");
    p.says(Tell::Sound(other));
    until("se fue con él", || p.menus() == 0 && !p.reads("Mapa"));
    p.says(Tell::Sound(sound));
    until("como antes", || p.reads("Mapa") && !p.reads("Antes"));

    // No cabe todo: la rueda la mueve, y con el teclado se ve siempre lo marcado.
    let at = p.place(Dial::Voice(1));
    glide(at.center());
    wheel(3.0);
    wait(100);
    p.still();
    let moved = p.place(Dial::Voice(1));
    println!("de {at:?} a {moved:?}");
    assert!(moved.y < at.y - 20, "{at:?} {moved:?}");
    capture("c-sonido-abajo");
    let mic = p.place(Dial::Mic);
    assert!(mic.h > 20, "se ve entero: {mic:?}");
    p.press(Dial::HushMic);
    p.asks(&[Ask::Hush(Who::Mic, true)]);
    tap(VK_HOME);
    until("arriba del todo", || p.on() == "Back");
    // Escape vuelve a la principal, con la misma flecha marcada, y otra vez cierra.
    tap(VK_ESCAPE);
    until("la principal", || p.shows()["page"] == "main" && p.on() == "Mixer");
    let side = p.side().unwrap();
    assert!(alive(side));
    tap(VK_ESCAPE);
    until("cerrado con Escape", || p.window().is_none() && front() == a);
    until("su proceso se va", || !alive(side));
    assert_eq!(p.asked(), []);

    // ------------------------------------------------------------- lo que hace que se cierre
    chord(&[VK_LWIN, VK_A]);
    p.asks(&[watch()]);
    // Mientras Windows contesta se enseña lo que ya se sabía del equipo.
    assert!(p.has(Dial::Light) && p.has(Dial::Tile(Tile::Energy)));
    let r = win::visible_rect(win::hwnd(a)).unwrap();
    click(r.x + 40, r.center().1);
    until("cerrado al usar otra ventana", || p.window().is_none() && front() == a);
    let bar = win::taskbar().map(win::id);
    if let Some(bar) = bar {
        t.ask("toggle controls");
        p.asks(&[watch()]);
        p.press(Dial::Tile(Tile::Taskbar));
        until("la barra de Windows", || visible(bar) && p.window().is_none());
        t.ask("toggle taskbar");
        until("oculta otra vez", || !visible(bar));
    }

    // Si su proceso se muere, otro sigue; y si vuelve a pasar, el panel se queda sin él.
    t.ask("toggle controls");
    p.asks(&[watch()]);
    until("lo que cuenta", || p.reads("Red de prueba"));
    let side = p.side().unwrap();
    kill(side);
    until("otro proceso", || p.side().is_some_and(|s| s != side));
    p.asks(&[watch()]);
    p.says(Tell::Net(Net { link: Link::Wire, name: "Otra red de prueba".into(), internet: false }));
    until("lo que cuenta el nuevo", || p.reads("Otra red de prueba") && p.reads("Sin internet"));
    kill(p.side().unwrap());
    until("ninguno", || p.side().is_none());
    p.press(Dial::Tile(Tile::Bluetooth));
    until("no se puede", || p.reads("No se pudo"));
    capture("c-sin-proceso");
    assert_eq!(p.asked(), []);
    t.ask("toggle controls");
    until("cerrado", || p.window().is_none());
    assert!(t.log().contains("se ha caído dos veces"), "{}", t.log());

    // ------------------------------------------------------------- lo que cuesta abrirlo no se cuenta
    // Se sabe cuánto se usaba el procesador desde la última vez que se cambió de ventana. Mientras el panel se
    // abre, y un rato más, todos los núcleos están ocupados.
    let other = open("otra", NORMAL);
    until("otra ventana", || front() == other);
    close(other);
    until("la de antes", || front() == a);
    wait(1500);
    let (start, mut busy, mut seen) = (Instant::now(), Some(Busy::new()), vec![]);
    t.ask("toggle controls");
    while start.elapsed().as_millis() < 3500 {
        if start.elapsed().as_millis() > 400 {
            busy = None;
        }
        let shows = p.shows();
        let cpu = shows["cpu"].as_f64();
        if shows.is_object() && seen.last().is_none_or(|(_, last)| *last != cpu) {
            seen.push((start.elapsed().as_millis(), cpu));
        }
        wait(20);
    }
    drop(busy);
    println!("el procesador, según el centro de control: {seen:?}");
    assert!(seen.iter().all(|(_, v)| v.is_some_and(|v| v < 50.0)), "{seen:?}");
    // Dos medidas seguidas pueden dar lo mismo con el equipo quieto: que sigue midiendo se ve si vuelve a haber trabajo.
    let busy = Busy::new();
    until("sigue midiendo", || p.shows()["cpu"].as_f64().is_some_and(|v| v > 50.0));
    drop(busy);
    p.asks(&[watch()]);
    t.ask("toggle controls");
    until("cerrado otra vez", || p.window().is_none());

    // --------------------------------------------------------------------- con el tema claro
    std::fs::write(t.dir.join("tessera.toml"), light_theme()).unwrap();
    t.ask("reload");
    t.ask("toggle controls");
    p.asks(&[watch()]);
    until("otra vez con todo", || p.reads(song));
    p.still();
    wait(300);
    capture("c-claro");
    p.press(Dial::Mixer);
    until("también el sonido", || p.shows()["page"] == "sound");
    p.still();
    wait(300);
    capture("c-claro-sonido");
    t.ask("toggle controls");
    until("cerrado el claro", || p.window().is_none());

    // De todo eso solo se guarda lo que casi nunca cambia del equipo.
    ["centro.json", "centro-pedido.txt"].iter().for_each(|f| std::fs::remove_file(t.dir.join(f)).unwrap());
    for text in ["ed de prueba", song, "Quien la canta", "Reproductor", "Auriculares", "Ayuda", "existe.exe"] {
        assert_eq!(written(&t.dir, text), None, "{text}");
    }
    let known: Known = serde_json::from_slice(&std::fs::read(t.dir.join("equipo.json")).unwrap()).unwrap();
    println!("{known:?}");
    assert_eq!((known.light, known.energy, known.radios.bluetooth), (Some(15.0), Some(Energy::Best), Some(true)));
    close(a);
}
