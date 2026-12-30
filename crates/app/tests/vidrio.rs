//! El vidrio deja ver de verdad lo que hay detrás, lo sigue cuando se mueve y no gasta.
//! Sin tarjeta gráfica solo hay vidrio con `--nocapture`: ver `force_effects`.
#![cfg(windows)]

mod comun;

use comun::*;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Pinta en una ventana sin que ella se entere: Windows no avisa de que ha cambiado.
fn paint(h: isize, color: u32, stripes: bool) {
    unsafe {
        let dc = GetDC(Some(hwnd(h)));
        let mut r = RECT::default();
        GetClientRect(hwnd(h), &mut r).unwrap();
        let fill = |r: &RECT, color| {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(dc, r, brush);
            let _ = DeleteObject(brush.into());
        };
        fill(&r, color);
        for i in (0..r.right / 40).filter(|_| stripes) {
            let c = [0x3030E0, 0x30C030, 0xE08030, 0x20C0F0, 0x201008][i as usize % 5];
            fill(&RECT { left: i * 40, right: i * 40 + 9, ..r }, c);
            let text = win::wide("El veloz murciélago hindú comía feliz cardillo y kiwi");
            SetBkMode(dc, TRANSPARENT);
            let _ = TextOutW(dc, 12, i * 26, &text[..text.len() - 1]);
        }
        ReleaseDC(Some(hwnd(h)), dc);
    }
}

#[test]
fn deja_ver_lo_de_detras() {
    force_effects();
    let t = Tessera::start(DEFAULT);
    let stats = || t.ask("query stats");
    until("lista de programas", || t.ask("query state")["installed"].as_u64().unwrap() > 5);
    if stats()["glass"] != true {
        println!("aquí no hay vidrio: {}", stats()["no_glass"]);
        return;
    }
    assert_eq!(stats()["glass_style"], "liquid", "{}", t.log());

    // Una ventana que pasa por debajo de la barra, en un hueco sin nada escrito.
    let bar = t.button("Panel(Launcher)").unwrap();
    let first = t.button("App(0)").map_or(win::screens()[0].full.w / 2, |b| b.x);
    let at = (bar.right() + (first - bar.right()) / 2, bar.center().1);
    // Rojo menos azul, para no depender de cuánto se oscurezca.
    let warm = || {
        let c = pixel(at.0, at.1);
        (c & 255) as i32 - (c >> 16 & 255) as i32
    };
    let below = open("debajo", Shape { style: WS_POPUP, color: 0x1010E0, ..NORMAL });
    let place = |x: i32| {
        let r = Rect::new(x, at.1 - 120, 400, 240);
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        unsafe { SetWindowPos(hwnd(below), None, r.x, r.y, r.w, r.h, flags) }.unwrap();
    };
    place(at.0 - 200);
    until("se ve roja", || warm() > 60);
    wait(300);
    capture("v-barra");
    paint(below, 0xE01010, false);
    until("cambia de color con ella", || warm() < -40);
    paint(below, 0x1010E0, false);
    until("y vuelve", || warm() > 60);
    place(at.0 + 300);
    until("se aparta", || warm() < 40);
    // Sobre algo claro se lee también lo secundario, como la fecha, y por el canto no asoma lo
    // negro de más allá de la pantalla.
    let full = win::screens()[0].full;
    place(full.right() - 260);
    paint(below, 0xF4F4F4, false);
    let clock = t.button("Panel(Notices)").unwrap();
    let date = Rect::new(clock.x + 4, clock.y + 6, clock.w * 3 / 5, clock.h - 12);
    until("claro hasta el canto", || pixel(date.x, full.bottom() - 12) & 255 > 90);
    let seen = contrast(date);
    println!("la fecha resalta {seen} sobre fondo claro");
    capture("v-barra-clara");
    assert!(seen > 45, "la fecha no se lee sobre fondo claro");
    paint(below, 0x1010E0, false);
    place(at.0 - 200);
    until("vuelve a pasar", || warm() > 60);
    let _ = unsafe { ShowWindowAsync(hwnd(below), SW_MINIMIZE) };
    until("minimizada no se ve", || warm() < 40);
    let _ = unsafe { ShowWindowAsync(hwnd(below), SW_RESTORE) };
    until("restaurada, sí", || warm() > 60);
    // Al cambiar de tamaño se ve como es y no estirada: donde estaba lo azul cae ahora lo rojo.
    let halves = |w: i32| {
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        unsafe { SetWindowPos(hwnd(below), None, at.0 - 350, at.1 - 120, w, 240, flags) }.unwrap();
        wait(100);
        paint(below, 0x1010E0, false);
        unsafe {
            let dc = GetDC(Some(hwnd(below)));
            let brush = CreateSolidBrush(COLORREF(0xE01010));
            FillRect(dc, &RECT { left: w * 3 / 4, top: 0, right: w, bottom: 240 }, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(hwnd(below)), dc);
        }
    };
    halves(400);
    until("lo de la derecha, azul", || warm() < -40);
    halves(800);
    until("al crecer, lo de la izquierda", || warm() > 60);
    close(below);
    until("cerrada no se ve", || warm() < 40);

    // Los paneles y los menús, sobre algo claro y sobre algo oscuro.
    let a = open("fondo", NORMAL);
    until("mosaico", || settled(&t, a));
    // Se pasa a ella: es a la que tiene que volver el teclado después.
    let title = t.tile(a).unwrap();
    click(title.center().0, title.y + 12);
    until("delante", || front() == a);
    let state = || t.ask("query state");
    let panel = || state()["panel"].as_i64().map(|p| p as isize);
    // Se deslizan al abrirse y al cerrarse. Decirle al vidrio qué tiene detrás en cada cuadro, y no solo al
    // ponerlo, obligaría a Windows a volver a dibujarlo entero cada vez.
    let aims = || stats()["glass_aims"].as_u64().unwrap();
    for (name, color) in [("claro", 0xF4F4F4), ("oscuro", 0x281E1A)] {
        paint(a, color, true);
        t.ask("toggle controls");
        until("panel", || panel().is_some());
        wait(900);
        capture(&format!("v-panel-{name}"));
        let before = aims();
        t.ask("toggle controls");
        until("sin panel", || panel().is_none());
        assert_eq!(aims() - before, 0, "al cerrarse el panel");
        until("el teclado vuelve del panel", || front() == a);
        t.ask("toggle notices");
        until("avisos", || panel().is_some());
        wait(900);
        capture(&format!("v-avisos-{name}"));
        t.ask("toggle notices");
        until("sin avisos", || panel().is_none());
        until("el teclado vuelve de los avisos", || front() == a);
        let before = aims();
        right_click(at.0, at.1);
        until("menú", || t.item("Personalizar").is_some());
        wait(500);
        capture(&format!("v-menu-{name}"));
        assert_eq!(aims() - before, 1, "al abrirse un menú");
        for item in ["Personalizar", "Administrador"] {
            let r = rect(&t.item(item).unwrap()["rect"]);
            let seen = contrast(r);
            println!("«{item}» resalta {seen} sobre fondo {name}");
            assert!(seen > 90, "«{item}» no se lee sobre fondo {name}");
        }
        tap(VK_ESCAPE);
        until("sin menú", || t.item("Personalizar").is_none());
        until("el teclado vuelve del menú", || front() == a);
        assert_eq!(aims() - before, 1, "al cerrarse un menú");
    }

    // En la vista general se ve a través de la tira y de los menús lo que hay en ella, y no las
    // ventanas de verdad, que siguen debajo en su sitio.
    paint(a, 0x1010E0, false);
    let warm_at = |(x, y): (i32, i32)| {
        let c = pixel(x, y);
        (c & 255) as i32 - (c >> 16 & 255) as i32
    };
    let card = || {
        let all = state()["overview"]["windows"].as_array().cloned().unwrap_or_default();
        all.iter().find(|w| w["window"] == a).map(|w| rect(&w["rect"]))
    };
    let _ = unsafe { SetCursorPos(full.w / 2, full.h - 4) };
    chord(&[VK_LWIN, VK_TAB]);
    until("vista general", || card().is_some());
    wait(900);
    // Un trozo de la tira sin nada escrito, encima de la ventana de verdad.
    let new = t.button("Workspace(2)").unwrap();
    let strip = (new.right() - 5, new.bottom() - 5);
    assert!(win::visible_rect(hwnd(a)).unwrap().contains(strip.0, strip.1), "{strip:?}");
    capture("v-vista");
    println!("la tira se ve {} de roja", warm_at(strip));
    assert!(warm_at(strip) < 20, "en la tira asoma una ventana que no está ahí");
    // Lo que se lleva por debajo sí se ve, y al apartarlo deja de verse.
    let from = card().unwrap().center();
    glide(from);
    press(MOUSEEVENTF_LEFTDOWN);
    wait(60);
    glide((strip.0, new.bottom() + 10));
    until("pasa por debajo de la tira", || warm_at(strip) > 40);
    capture("v-vista-arrastre");
    glide(from);
    until("se aparta de la tira", || warm_at(strip) < 20);
    // Con Escape se deja de llevar, y soltar entonces el botón no elige nada.
    tap(VK_ESCAPE);
    press(MOUSEEVENTF_LEFTUP);
    wait(600);
    let (x, y) = card().unwrap().center();
    right_click(x, y);
    until("menú de la ventana", || t.item("Cerrar").is_some());
    wait(500);
    capture("v-vista-menu");
    let menu = win::window_rect(hwnd(state()["menu"][0]["window"].as_i64().unwrap() as isize)).unwrap();
    // Junto al puntero, salga hacia donde salga.
    let near = (x.clamp(menu.x + 4, menu.right() - 4), y.clamp(menu.y + 20, menu.bottom() - 20));
    println!("el menú se ve {} de rojo", warm_at(near));
    assert!(warm_at(near) > 40, "el menú no enseña la ventana que tiene detrás");
    tap(VK_ESCAPE);
    until("sin menú de la ventana", || t.item("Cerrar").is_none());
    tap(VK_ESCAPE);
    until("fuera de la vista", || state()["overview"].is_null() && front() == a);

    // Quieto no trabaja nadie.
    wait(2500);
    let before = stats();
    wait(8000);
    let after = stats();
    let n = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
    println!(
        "en reposo con vidrio: {:.2} % de un núcleo, {} MB",
        (n(&after, "cpu_ms") - n(&before, "cpu_ms")) / 80.0,
        after["private_working_set_mb"]
    );
    assert!(n(&after, "private_working_set_mb") < 16.0);
    assert!(!t.dir.join("vidrio.json").exists(), "se ha visto: no queda la nota");

    // Tampoco Windows, que es quien hace el vidrio; y si cambia lo de detrás, lo hace una vez.
    // Este equipo no tiene tarjeta gráfica y hace más cosas: de varias medidas, la del medio.
    let dwm = compositor();
    let middle = |times: usize, ms: u64, act: &dyn Fn(usize)| {
        let mut all: Vec<f64> = (0..times)
            .map(|i| {
                let before = cpu_ms(dwm);
                act(i);
                wait(ms);
                cpu_ms(dwm) - before
            })
            .collect();
        all.sort_by(f64::total_cmp);
        all[times / 2]
    };
    let idle = || middle(5, 1500, &|_| ()) / 15.0;
    let alone = idle();
    t.ask("toggle controls");
    until("panel", || panel().is_some());
    wait(2500);
    let under = idle();
    let each = middle(9, 400, &|i| paint(a, [0xF4F4F4, 0x281E1A][i % 2], true)) - under * 4.0;
    t.ask("toggle controls");
    until("sin panel", || panel().is_none());
    println!(
        "lo que hace Windows: {alone:.1} % con la barra, {under:.1} % con un panel, {each:.0} ms por cambio detrás de él"
    );
    assert!(alone < 8.0 && under < 8.0, "Windows no para de rehacer el vidrio");
    assert!(each < 250.0, "a Windows le cuesta demasiado cada cambio");

    // Desde el menú se cambia por el esmerilado y se vuelve.
    right_click(at.0, at.1);
    t.choose("Personalizar");
    t.choose("Aspecto del vidrio");
    t.choose("Esmerilado");
    until("esmerilado", || stats()["glass_style"] == "frosted");
    wait(500);
    capture("v-esmerilado");
    t.choose("Más transparente");
    t.choose("Líquido");
    until("líquido", || stats()["glass_style"] == "liquid");
    wait(500);
    capture("v-transparente");
    // El del medio no ha cambiado de dibujo, pero también tiene que llevar su vidrio nuevo.
    let level = |i: usize| hwnd(state()["menu"][i]["window"].as_i64().unwrap() as isize);
    for i in 0..3 {
        let under = unsafe { GetWindow(level(i), GW_HWNDNEXT) }.unwrap();
        let (front, back) = (win::window_rect(level(i)).unwrap(), win::window_rect(under).unwrap());
        assert_eq!(win::class(under), "TesseraGlass");
        assert!(back.w >= front.w && back.h >= front.h, "menú {i}: {front:?} sobre {back:?}");
    }
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    tap(VK_ESCAPE);
    until("de vuelta", || front() == a);

    // Si lo que compone la pantalla se reinicia, el vidrio vuelve a enseñar lo de detrás.
    let below = open("debajo", Shape { style: WS_POPUP, color: 0x1010E0, ..NORMAL });
    let flags = SWP_NOACTIVATE | SWP_NOZORDER;
    unsafe { SetWindowPos(hwnd(below), None, at.0 - 200, at.1 - 120, 400, 240, flags) }.unwrap();
    until("se ve roja", || warm() > 60);
    force_effects();
    until("tras reiniciarse el compositor", || stats()["glass_style"] == "liquid" && warm() > 60);
    // También si nadie lo miraba, como en un juego. Dos veces seguidas no sería casualidad y se
    // quedaría el esmerilado: se deja pasar un rato.
    wait(10_500);
    let game = window("juego", true);
    unsafe { SetWindowPos(hwnd(game), None, 0, 0, full.w, full.h, SWP_NOZORDER) }.unwrap();
    until("en pausa", || stats()["activity"]["fullscreen"] == true);
    force_effects();
    close(game);
    until("fin del juego", || stats()["activity"]["fullscreen"] == false);
    until("y se ve roja otra vez", || stats()["glass_style"] == "liquid" && warm() > 60);
    capture("v-reinicio");
    close(below);
    drop(t);

    // Si las últimas veces se cerró al ponerlo, no se insiste.
    let note = format!("[\"{}\",2]", env!("CARGO_PKG_VERSION"));
    let t = Tessera::start_after(DEFAULT, "vidrio.json", &note);
    until("esmerilado", || t.ask("query stats")["glass_style"] == "frosted");
    close(a);
}
