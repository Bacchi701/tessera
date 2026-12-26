//! La barra que llega hasta el borde, la que se esconde sola y los cambios de aspecto que
//! no la rehacen.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::Instant;
use tessera_app::tweaks;
use tessera_app::win::{self, id};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn se_esconde_y_vuelve() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let menu = || state()["menu"].as_array().map_or(0, Vec::len);
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    let bar = || state()["surfaces"][0]["window"].as_i64().unwrap() as isize;
    let seen = || visible(bar());
    let mouse = |x: i32, y: i32| drop(unsafe { SetCursorPos(x, y) });
    let full = win::screens()[0].full;
    let (edge, middle) = (full.bottom() - 1, full.h / 2);
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let a = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("mosaico", || settled(&t, a));
    let low = t.tile(a).unwrap().bottom();

    // Basta con lanzar el ratón contra la esquina o el borde.
    click(0, edge);
    until("inicio desde la esquina", || panel().is_some_and(|p| p == front()));
    tap(VK_ESCAPE);
    until("inicio cerrado", || panel().is_none());
    let arrow = t.button("Panel(Tray)").unwrap().center();
    click(arrow.0, edge);
    until("iconos desde el borde", || panel().is_some());
    tap(VK_ESCAPE);
    until("iconos cerrados", || panel().is_none());

    // Un cambio de color no rehace la barra; esconderse sola, sí.
    let first = bar();
    let start = t.button("Panel(Launcher)").unwrap();
    let apps = t.button("App(0)").unwrap();
    right_click((start.right() + apps.x) / 2 + 40, start.center().1);
    t.choose("Personalizar");
    t.choose("Color");
    t.choose("Lila");
    until("otro color", || t.item("Lila").is_some_and(|i| i["on"] == true));
    assert_eq!(bar(), first, "la misma ventana");
    t.choose("Azul");
    until("el de antes", || t.item("Azul").is_some_and(|i| i["on"] == true));

    // Con la barra y el menú a la vista, el vidrio se quita y se pone sin taparlos.
    let glass = || t.ask("query stats")["glass"] == true;
    let legible = |more: Option<Rect>| {
        let parts = ["Panel(Launcher)", "App(0)", "Panel(Controls)"].map(|b| t.button(b).unwrap());
        let seen: Vec<u32> = parts.into_iter().chain(more).map(contrast).collect();
        println!("vidrio {}, resaltan {seen:?}", glass());
        seen.iter().all(|c| *c > 60)
    };
    let flag = |on: bool| t.item("Vidrio").is_some_and(|i| i["on"] == on);
    let item = || t.item("Vidrio").map(|i| rect(&i["rect"]));
    let style = || t.ask("query stats")["glass_style"].clone();
    let (had, kept) = (glass(), style());
    assert!(legible(item()));
    t.choose("Vidrio");
    until("sin vidrio", || flag(false) && !glass());
    wait(400);
    assert!(legible(item()));
    t.choose("Vidrio");
    until("con vidrio", || flag(true) && glass() == had);
    wait(400);
    capture("b-vidrio");
    assert!(legible(item()), "el vidrio lo tapa");
    assert_eq!(style(), kept);

    // Si es Windows quien no deja que haya vidrio, el menú lo dice y lo arregla.
    let notice = || t.item("Activar la transparencia").is_some();
    assert!(!notice());
    tweaks::set_transparent(false).unwrap();
    until("el menú avisa", || notice() && !glass());
    capture("b-sin-transparencia");
    t.choose("Activar la transparencia");
    until("ya no hace falta", || !notice() && flag(true) && glass() == had);
    assert!(tweaks::is_transparent());
    assert_eq!(style(), kept, "apagarlo y encenderlo no lo cambia por otro");

    // Más grande con todo lo que lleva dentro: las ventanas le hacen sitio y los menús que
    // hay encima se apartan.
    let place = |h: isize| win::window_rect(win::hwnd(h)).unwrap();
    let normal = place(bar()).h;
    t.choose("Tamaño de la barra");
    t.choose("Muy grande");
    until("muy grande", || t.item("Muy grande").is_some_and(|i| i["on"] == true));
    let large = place(bar());
    assert_eq!(large.h, (normal as f32 * 1.3).round() as i32);
    assert!(t.button("App(0)").unwrap().w > apps.w, "también lo de dentro");
    until("más sitio", || t.tile(a).unwrap().bottom() == low - (large.h - normal) && settled(&t, a));
    for l in state()["menu"].as_array().unwrap() {
        let menu = place(l["window"].as_i64().unwrap() as isize);
        assert!(menu.bottom() < large.y, "{menu:?} tapa {large:?}");
    }
    wait(400);
    capture("b-grande");
    t.choose("Normal");
    until("el tamaño de antes", || t.item("Normal").is_some_and(|i| i["on"] == true));
    until("y su sitio", || t.tile(a).unwrap().bottom() == low && settled(&t, a));
    t.choose("Ocultar la barra");
    until("se esconde sola", || t.item("Ocultar la barra").is_some_and(|i| i["on"] == true));
    until("las ventanas ocupan su sitio", || t.tile(a).unwrap().bottom() == full.bottom() - 8 && settled(&t, a));
    // Mientras el menú está abierto, se queda.
    mouse(full.w / 2, middle);
    wait(1500);
    assert!(seen(), "con el menú abierto no se va");
    capture("b-puesta");
    while menu() > 0 {
        tap(VK_ESCAPE);
        wait(200);
    }
    until("escondida", || !seen());
    wait(500);
    capture("b-escondida");

    // Escondida no trabaja.
    let cost = |ms: u64| {
        let was = t.ask("query stats");
        wait(ms);
        let now = t.ask("query stats");
        let more = |k: &str| now[k].as_f64().unwrap() - was[k].as_f64().unwrap();
        (more("wakeups"), more("cpu_ms"), more("paints"))
    };
    let (wakeups, cpu, paints) = cost(5000);
    println!("escondida, en 5 s: {wakeups} despertares, {cpu} ms de procesador, {paints} dibujos");
    assert_eq!(paints, 0.0);

    // El borde la hace asomar, sin mover las ventanas, y se va cuando el ratón se va.
    let began = Instant::now();
    mouse(full.w / 2, edge);
    until("asoma", seen);
    println!("asoma a los {:?}", began.elapsed());
    wait(120);
    capture("b-asomando");
    until("quieta", || state()["moving"] == false);
    capture("b-fuera");
    assert_eq!(t.tile(a).unwrap().bottom(), full.bottom() - 8);
    let button = t.button("App(0)").unwrap().center();
    mouse(button.0, button.1);
    wait(1500);
    assert!(seen(), "con el ratón encima no se va");
    let began = Instant::now();
    mouse(full.w / 2, middle);
    until("se esconde al salir", || !seen());
    println!("se esconde a los {:?}", began.elapsed());

    // La tecla Windows también la trae, y se va con el inicio.
    tap(VK_LWIN);
    until("inicio con barra", || panel().is_some_and(|p| p == front()) && seen());
    wait(700);
    capture("b-inicio");
    assert!(seen(), "sigue mientras haya un panel");
    tap(VK_ESCAPE);
    until("se van los dos", || panel().is_none() && !seen());

    // Un programa que pide atención la hace asomar un momento, y queda marcado hasta que
    // se va a él.
    let b = open("Mensajes", Shape { color: 0x4060D0, ..NORMAL });
    until("dos ventanas", || settled(&t, a) && settled(&t, b) && front() == b);
    until("delante la otra", || {
        win::to_front(win::hwnd(a));
        front() == a
    });
    wait(500);
    let calls = || state()["apps"].as_array().unwrap().iter().map(|a| a["calls"].as_u64().unwrap()).sum::<u64>();
    assert!(calls() == 0 && !seen());
    let size = size_of::<FLASHWINFO>() as u32;
    let flash = FLASHWINFO { cbSize: size, hwnd: win::hwnd(b), dwFlags: FLASHW_TRAY, uCount: 4, dwTimeout: 0 };
    let _ = unsafe { FlashWindowEx(&flash) };
    until("asoma para avisar", || seen() && calls() == 1);
    wait(200);
    capture("b-aviso");
    until("y se vuelve a ir", || !seen());
    wait(3000);
    assert_eq!(calls(), 1, "varios parpadeos son un solo aviso");
    until("se le hace caso", || {
        win::to_front(win::hwnd(b));
        front() == b && calls() == 0
    });
    close(b);
    until("sola otra vez", || settled(&t, a) && front() == a);

    // Una sola ventana y sin separación ocupa la pantalla, y no es un juego.
    let text = std::fs::read_to_string(t.dir.join("tessera.toml")).unwrap();
    let tight = text.replace("gap_inner = 8", "gap_inner = 0").replace("gap_outer = 8", "gap_outer = 0");
    std::fs::write(t.dir.join("tessera.toml"), &tight).unwrap();
    until("sin separación", || t.tile(a).unwrap().bottom() == full.bottom() && settled(&t, a));
    unsafe { SetForegroundWindow(win::hwnd(a)) }.ok().unwrap();
    wait(400);
    assert_eq!(t.ask("query stats")["activity"]["fullscreen"], false);
    mouse(full.w / 2, edge);
    until("asoma igual", seen);
    mouse(full.w / 2, middle);
    until("y se esconde", || !seen());
    // Un juego sí, y a su lado el borde no hace nada.
    let game = window("juego", true);
    let _ = unsafe { SetWindowPos(win::hwnd(game), None, 0, 0, full.w, full.h, SWP_NOZORDER) };
    until("pausa en pantalla completa", || t.ask("query stats")["activity"]["fullscreen"] == true);
    mouse(full.w / 2, edge);
    wait(600);
    assert!(!seen(), "en un juego el borde es del juego");
    mouse(full.w / 2, middle);
    close(game);
    until("fin del juego", || t.ask("query stats")["activity"]["fullscreen"] == false);

    // Al quitarlo, la barra vuelve a tener su sitio.
    std::fs::write(t.dir.join("tessera.toml"), DEFAULT).unwrap();
    until("fija otra vez", || seen() && t.tile(a).unwrap().bottom() == low && settled(&t, a));
    wait(2500);
    assert!(seen());

    // Si Windows reinicia lo que dibuja la pantalla, como tras un fallo de la tarjeta
    // gráfica, el vidrio vuelve solo.
    force_effects();
    until("el vidrio vuelve", || style() == kept);
    wait(400);
    capture("b-reinicio");
    assert!(legible(None), "el vidrio la tapa");
    println!("final {}", t.ask("query stats"));
    assert_eq!(id(unsafe { GetForegroundWindow() }), a);
    close(a);
}
