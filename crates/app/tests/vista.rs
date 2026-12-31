//! La vista general: todas las ventanas a la vez, usada con el ratón y con el teclado.
#![cfg(windows)]

mod comun;

use comun::*;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const BLUE: u32 = 0xC08040;
const RED: u32 = 0x4060D0;
const GREEN: u32 = 0x50B060;

#[test]
fn todas_las_ventanas_a_la_vista() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    let state = || t.ask("query state");
    let view = || state()["overview"].clone();
    let shut = || view().is_null();
    // Las ventanas de la vista, dónde se ve cada una y si es la elegida.
    let places = || -> Vec<(isize, Rect, bool)> {
        let all = view()["windows"].as_array().cloned().unwrap_or_default();
        let one = |w: &serde_json::Value| (w["window"].as_i64().unwrap() as isize, rect(&w["rect"]), w["over"] == true);
        all.iter().map(one).collect()
    };
    let place = |h: isize| places().into_iter().find(|p| p.0 == h).map(|p| p.1);
    let over = || places().into_iter().find(|p| p.2).map(|p| p.0);
    let spaces = || view()["spaces"].as_array().map_or(0, Vec::len);
    let home = |h: isize| {
        let all = state()["wm"]["workspaces"].as_array().unwrap().clone();
        let has = |w: &serde_json::Value| w.to_string().contains(&h.to_string());
        all.iter().position(has).map(|i| i + 1)
    };
    let screen = win::screens()[0].full;
    // Sobre un programa de la barra, del que no debe salir la vista previa.
    let _ = unsafe { SetCursorPos(screen.w / 2, screen.h - 4) };
    let a = open("Fotos del viaje", Shape { color: BLUE, ..NORMAL });
    let b = open("Presupuesto de enero, hoja de cálculo", Shape { color: RED, ..NORMAL });
    let c = open("Notas", Shape { color: GREEN, ..NORMAL });
    let all = [(a, BLUE), (b, RED), (c, GREEN)];
    until("mosaico", || all.iter().all(|w| settled(&t, w.0)) && front() == c);
    wait(900);
    println!("antes {}", t.ask("query stats"));

    // Win+Tab las enseña todas, sin taparse y en vivo, sin mover las de verdad.
    chord(&[VK_LWIN, VK_TAB]);
    until("a la vista", || places().len() >= 3 && view()["window"] == front());
    wait(80);
    capture("v-llegando");
    wait(600);
    capture("v-abierta");
    println!("abierta {} {}", view(), t.ask("query stats"));
    assert!(state()["preview"].is_null());
    assert_eq!(over(), Some(c), "empieza en la que se estaba usando");
    for (h, color) in all {
        let r = place(h).unwrap();
        let real = win::visible_rect(hwnd(h)).unwrap();
        assert!(r.w < real.w && r.h < real.h, "encoge: {real:?} {r:?}");
        assert!(looks(r.center(), color), "{h} en {r:?}");
        assert!(settled(&t, h));
    }
    let rects: Vec<Rect> = places().iter().map(|p| p.1).collect();
    let meets = |a: &Rect, b: &Rect| a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
    assert!(rects.iter().enumerate().all(|(i, a)| rects[i + 1..].iter().all(|b| !meets(a, b))), "{rects:?}");
    // Abierta y quieta no gasta.
    let before = t.ask("query stats");
    wait(3000);
    let after = t.ask("query stats");
    let more = |k: &str| after[k].as_f64().unwrap() - before[k].as_f64().unwrap();
    println!("quieta 3 s: {} despertares, {} ms, {} dibujos", more("wakeups"), more("cpu_ms"), more("paints"));

    // Escape la cierra y todo queda como estaba.
    tap(VK_ESCAPE);
    until("cerrada", || shut() && front() == c);
    wait(700);
    for (h, color) in all {
        assert!(looks(win::visible_rect(hwnd(h)).unwrap().center(), color), "{h} de vuelta");
    }

    // Con el teclado: el tabulador pasa a la siguiente e Intro va a ella.
    chord(&[VK_LWIN, VK_TAB]);
    until("otra vez", || places().len() >= 3 && view()["window"] == front());
    tap(VK_TAB);
    until("la siguiente", || over().is_some_and(|h| h != c));
    for _ in 0..8 {
        if over() == Some(a) {
            break;
        }
        tap(VK_TAB);
        wait(60);
    }
    assert_eq!(over(), Some(a));
    tap(VK_RETURN);
    until("la elegida", || shut() && front() == a);
    wait(500);

    // Con el ratón: la de debajo se marca y con un clic se va a ella.
    chord(&[VK_LWIN, VK_TAB]);
    until("una vez más", || places().len() >= 3 && view()["window"] == front());
    wait(500);
    glide(place(b).unwrap().center());
    until("marcada", || over() == Some(b));
    wait(300);
    capture("v-encima");
    press(MOUSEEVENTF_LEFTDOWN);
    wait(40);
    press(MOUSEEVENTF_LEFTUP);
    until("la del clic", || shut() && front() == b);
    wait(500);

    // Arrastrar una a un escritorio nuevo de la tira la lleva allí, y la vista sigue.
    chord(&[VK_LWIN, VK_TAB]);
    until("para arrastrar", || places().len() >= 3 && view()["window"] == front());
    wait(500);
    let count = places().len();
    let last = spaces();
    assert!(last >= 2, "siempre hay uno vacío al final");
    glide(place(b).unwrap().center());
    press(MOUSEEVENTF_LEFTDOWN);
    wait(60);
    let chip = t.button(&format!("Workspace({last})")).unwrap().center();
    glide(((screen.w / 2 + chip.0) / 2, screen.h / 2));
    until("agarrada", || view()["held"].is_object());
    wait(200);
    capture("v-arrastre");
    glide(chip);
    wait(300);
    capture("v-sobre-la-tira");
    press(MOUSEEVENTF_LEFTUP);
    until("en el otro escritorio", || home(b) == Some(last) && places().len() == count - 1);
    assert!(!shut() && view()["held"].is_null());
    until("un escritorio más", || spaces() == last + 1);
    wait(600);
    capture("v-enviada");
    until("ya no está a la vista", || !visible(b));

    // Sobre otra ventana, se cambian el sitio.
    let (ra, rc) = (t.tile(a).unwrap(), t.tile(c).unwrap());
    glide(place(a).unwrap().center());
    press(MOUSEEVENTF_LEFTDOWN);
    wait(60);
    glide(place(c).unwrap().center());
    wait(200);
    capture("v-cambio");
    press(MOUSEEVENTF_LEFTUP);
    until("cambiadas", || t.tile(a) == Some(rc) && t.tile(c) == Some(ra));
    // Soltarla donde no hay nada no cambia nada.
    wait(500);
    glide(place(a).unwrap().center());
    press(MOUSEEVENTF_LEFTDOWN);
    wait(60);
    let empty = (4, screen.h / 2);
    glide(empty);
    press(MOUSEEVENTF_LEFTUP);
    until("suelta", || view()["held"].is_null());
    wait(500);
    assert!(t.tile(a) == Some(rc) && looks(place(a).unwrap().center(), BLUE));
    // Windows puede avisar de que se suelta sin haber avisado del último movimiento: vale dónde se
    // suelta, y no por dónde se iba.
    let window = view()["window"].as_i64().unwrap() as isize;
    let (from, to) = (place(a).unwrap().center(), place(c).unwrap().center());
    glide(to);
    wait(100);
    tell(window, WM_LBUTTONDOWN, from);
    tell(window, WM_MOUSEMOVE, to);
    tell(window, WM_LBUTTONUP, empty);
    wait(700);
    assert!(!shut() && t.tile(a) == Some(rc) && t.tile(c) == Some(ra), "ha caído en el sitio anterior");
    // Y si no ha avisado de ninguno, es llevarla y no un clic.
    for (ta, tc) in [(ra, rc), (rc, ra)] {
        let (from, to) = (place(a).unwrap().center(), place(c).unwrap().center());
        tell(window, WM_LBUTTONDOWN, from);
        tell(window, WM_LBUTTONUP, to);
        until("cambiadas de una vez", || t.tile(a) == Some(ta) && t.tile(c) == Some(tc));
        wait(500);
    }
    // Soltar una y coger otra vez enseguida, con Tessera ocupada: la segunda también se lleva.
    let (from, to) = (place(a).unwrap().center(), place(c).unwrap().center());
    main_thread(true);
    tell(window, WM_LBUTTONDOWN, from);
    tell(window, WM_LBUTTONUP, empty);
    tell(window, WM_LBUTTONDOWN, from);
    main_thread(false);
    wait(200);
    tell(window, WM_LBUTTONUP, to);
    until("cambiadas a la segunda", || t.tile(a) == Some(ra) && t.tile(c) == Some(rc));
    wait(500);
    let at = place(a).unwrap().center();
    assert!(!shut() && looks(at, BLUE));

    // Clic derecho: su menú, que se cierra sin llevarse la vista.
    right_click(at.0, at.1);
    until("menú de la ventana", || t.item("Ir a esta ventana").is_some());
    wait(300);
    capture("v-menu");
    tap(VK_ESCAPE);
    until("solo el menú", || state()["menu"].is_null() && view()["window"] == front());
    right_click(at.0, at.1);
    until("menú de nuevo", || t.item("Ir a esta ventana").is_some());
    click(empty.0, empty.1);
    until("un clic fuera cierra solo el menú", || state()["menu"].is_null() && view()["window"] == front());
    wait(200);
    assert!(!shut());

    // La rueda pasa de un escritorio a otro sin salir.
    let wheel = |by: i32| {
        let mi = MOUSEINPUT { dwFlags: MOUSEEVENTF_WHEEL, mouseData: by as u32, ..Default::default() };
        let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
        unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
    };
    for _ in 1..last {
        wheel(-120);
        wait(400);
    }
    until("las del otro", || places().iter().any(|p| p.0 == b) && place(a).is_none());
    wait(300);
    capture("v-otro-escritorio");
    assert!(looks(place(b).unwrap().center(), RED));
    // Un clic en un escritorio de la tira sale en él.
    let first = t.button("Workspace(1)").unwrap().center();
    click(first.0, first.1);
    until("en el primero", || shut() && visible(a) && !visible(b) && [a, c].contains(&front()));
    wait(600);

    // Pulsar en la barra el escritorio en el que ya se está también la abre, y la cierra.
    let active = t.button("Workspace(1)").unwrap().center();
    click(active.0, active.1);
    until("desde la barra", || place(a).is_some() && view()["window"] == front());
    wait(500);
    click(active.0, active.1);
    until("y se cierra", || shut() && [a, c].contains(&front()));
    wait(500);

    // El botón de cerrar de una ventana la cierra, y la vista se queda con las demás.
    chord(&[VK_LWIN, VK_TAB]);
    until("para cerrar", || place(c).is_some() && view()["window"] == front());
    wait(500);
    let n = places().len();
    let i = places().iter().position(|p| p.0 == c).unwrap();
    glide(place(c).unwrap().center());
    let cross = format!("Pick({})", n + i);
    until("botón de cerrar", || t.button(&cross).is_some());
    let at = t.button(&cross).unwrap().center();
    click(at.0, at.1);
    until("una menos", || places().len() == n - 1 && place(c).is_none() && !shut());
    // Lo que se abra con la vista delante la cierra y queda encima.
    let d = open("Recién abierta", Shape { color: GREEN, ..NORMAL });
    until("la nueva", || shut() && front() == d && settled(&t, d));
    wait(700);
    assert!(looks(win::visible_rect(hwnd(d)).unwrap().center(), GREEN));

    // En un escritorio vacío lo dice, y se sale igual.
    t.ask("workspace 7");
    until("vacío", || !visible(a) && !visible(d));
    wait(500);
    t.ask("toggle overview");
    until("nada que ver", || places().is_empty() && !shut() && view()["window"] == front());
    wait(400);
    capture("v-vacia");
    chord(&[VK_LWIN, VK_TAB]);
    until("cerrada con el mismo atajo", shut);
    t.ask("workspace 1");
    until("todo en su sitio", || visible(a) && visible(d));
    wait(1200);
    println!("final {}", t.ask("query stats"));
    [a, b, d].into_iter().for_each(close);
}
