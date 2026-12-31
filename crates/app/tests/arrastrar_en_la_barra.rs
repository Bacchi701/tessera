//! Los programas de la barra se cambian de sitio con el ratón, y se quedan donde se dejan.
#![cfg(windows)]

mod comun;

use comun::*;
use serde_json::Value;
use tessera_app::win::hwnd;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Los que cuentan, por lo que tiene de propio su identificador. El último es la prueba, que no está anclada.
const NAMES: [&str; 5] = ["explorer", "charmap", "msinfo32", "regedit", "arrastrar"];

#[test]
fn cambiar_programas_de_sitio() {
    force_effects();
    let pins = r#"["Microsoft.Windows.Explorer", "C:\\Windows\\System32\\charmap.exe",
        "C:\\Windows\\System32\\msinfo32.exe", "C:\\Windows\\regedit.exe"]"#;
    let t = Tessera::start_after(DEFAULT, "anclados.json", pins);
    let state = || t.ask("query state");
    until("lista de programas", || state()["installed"].as_u64().unwrap() > 5);
    let azul = open("azul", Shape { color: 0xC08040, ..NORMAL });
    until("mosaico", || settled(&t, azul));
    let named = |key: &str| {
        let key = key.to_lowercase();
        NAMES.into_iter().find(|n| key.contains(n)).unwrap_or_default().to_string()
    };
    // Puede haber abierto alguno más, de la máquina.
    let all =
        |v: Value| v["apps"].as_array().unwrap().iter().map(|a| named(a["key"].as_str().unwrap())).collect::<Vec<_>>();
    let seen = |v: Value| all(v).into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" ");
    let order = || seen(state());
    // Los anclados, tal como están guardados.
    let kept = || -> String {
        let all = std::fs::read_to_string(t.dir.join("anclados.json")).unwrap();
        let all: Vec<String> = serde_json::from_str(&all).unwrap();
        all.iter().map(|k| named(k)).collect::<Vec<_>>().join(" ")
    };
    let spot = |name: &str| {
        let i = all(state()).iter().position(|n| n == name).unwrap();
        t.button(&format!("App({i})")).unwrap()
    };
    let still = || {
        until("quieto", || state()["moving"] == false);
        wait(100);
    };
    // Coge uno y lo lleva hasta el sitio en el que se ve otro, sin soltarlo.
    let carry = |from: &str, to: &str| {
        let ((x, y), to) = (spot(from).center(), spot(to).center());
        let _ = unsafe { SetCursorPos(x, y) };
        wait(60);
        press(MOUSEEVENTF_LEFTDOWN);
        wait(40);
        glide(to);
        wait(60);
    };
    let bar = state()["surfaces"][0]["window"].as_i64().unwrap() as isize;
    until("todos en la barra", || order() == "explorer charmap msinfo32 regedit arrastrar");
    still();
    let before = kept();
    let first = spot("explorer");
    let step = spot("charmap").x - first.x;

    // Por el camino los demás le hacen sitio, y él va con el ratón.
    carry("regedit", "charmap");
    assert_eq!(order(), "explorer regedit charmap msinfo32 arrastrar");
    assert_eq!(kept(), before, "hasta que se suelte no se guarda");
    wait(700);
    capture("a-cogido");
    assert_eq!(state()["moving"], false, "con el ratón quieto no se dibuja nada");
    assert!(state()["preview"].is_null(), "ni sale la vista previa");
    let _ = unsafe { SetCursorPos(first.x + 3 * step / 2 + first.w / 2, first.center().1 - 200) };
    until("lo sigue", || (spot("regedit").x - first.x - 3 * step / 2).abs() <= 2);
    // Lo que se dibuja mientras se lleva de un lado a otro.
    let was = t.ask("query stats");
    for _ in 0..4 {
        glide((first.x, first.center().1));
        glide((first.x + 4 * step, first.center().1));
    }
    let now = t.ask("query stats");
    let more = |k: &str| now[k].as_f64().unwrap() - was[k].as_f64().unwrap();
    println!("llevándolo 1,5 s: {} ms de procesador, {} dibujos", more("cpu_ms"), more("paints"));
    glide((first.center().0 + step, first.center().1));
    wait(60);
    let (busy, shown) = (front(), minimized(azul));
    press(MOUSEEVENTF_LEFTUP);
    until("guardado", || kept() == "explorer regedit charmap msinfo32");
    assert_eq!(order(), "explorer regedit charmap msinfo32 arrastrar");
    wait(1000);
    assert_eq!((front(), minimized(azul)), (busy, shown), "soltarlo no es un clic");
    let program = |name: &str| {
        let v = state();
        let i = all(v.clone()).iter().position(|n| n == name).unwrap();
        v["apps"][i]["windows"].as_array().unwrap().len()
    };
    assert_eq!(program("regedit"), 0, "no se ha abierto");
    assert_eq!(spot("regedit").x - first.x, step, "cada uno, en su casilla");

    // El del final, delante del todo. Aunque el ratón se pase de largo.
    let (from, y) = (spot("msinfo32").center(), first.center().1);
    drag(from, (first.x - 3 * step, y));
    until("el primero", || kept() == "msinfo32 explorer regedit charmap");
    assert_eq!(order(), "msinfo32 explorer regedit charmap arrastrar");
    still();
    assert_eq!(spot("msinfo32"), first);

    // Uno que solo está abierto también se mueve, y se queda ahí aunque cambien las ventanas.
    drag(spot("arrastrar").center(), spot("explorer").center());
    until("entre los anclados", || order() == "msinfo32 arrastrar explorer regedit charmap");
    assert_eq!(kept(), "msinfo32 explorer regedit charmap");
    let roja = open("roja", Shape { color: 0x4060D0, ..NORMAL });
    until("otra ventana suya", || program("arrastrar") == 2 && settled(&t, roja));
    assert_eq!(order(), "msinfo32 arrastrar explorer regedit charmap");
    close(roja);
    until("una menos", || program("arrastrar") == 1 && front() == azul);

    // Un clic sigue siendo un clic, con el pulso que sea; soltar fuera, no.
    still();
    let (x, y) = spot("arrastrar").center();
    drag((x, y), (x + 2, y - 3));
    until("minimizada", || minimized(azul));
    click(x, y);
    until("de vuelta", || !minimized(azul) && front() == azul);
    drag((x, y), (x, y - 200));
    wait(600);
    assert!(!minimized(azul), "se arrepintió");

    // Si Windows le quita el ratón a medias, todo queda como estaba.
    carry("charmap", "msinfo32");
    assert_eq!(order(), "charmap msinfo32 arrastrar explorer regedit");
    let _ = unsafe { PostMessageW(Some(hwnd(bar)), WM_CANCELMODE, Default::default(), Default::default()) };
    until("como estaba", || order() == "msinfo32 arrastrar explorer regedit charmap");
    press(MOUSEEVENTF_LEFTUP);
    wait(1000);
    assert_eq!(kept(), "msinfo32 explorer regedit charmap");
    assert_eq!((program("charmap"), front()), (0, azul), "ni cuenta como clic");
    still();

    // Con uno cogido, la barra que se esconde sola no se va.
    let config = DEFAULT.replacen("autohide = false", "autohide = true", 1);
    assert_ne!(config, DEFAULT);
    let saved = std::fs::read_to_string(t.dir.join("anclados.json")).unwrap();
    close(azul);
    drop(t);
    let t = Tessera::start_after(&config, "anclados.json", &saved);
    let state = || t.ask("query state");
    until("el mismo orden que al salir", || seen(state()) == "msinfo32 explorer regedit charmap");
    let bar = state()["surfaces"][0]["window"].as_i64().unwrap() as isize;
    until("a la vista", || visible(bar) && t.button("App(3)").is_some());
    let (a, b) = (t.button("App(1)").unwrap().center(), t.button("App(0)").unwrap().center());
    let _ = unsafe { SetCursorPos(a.0, a.1) };
    wait(300);
    press(MOUSEEVENTF_LEFTDOWN);
    glide(b);
    glide((b.0, b.1 - 300));
    wait(2500);
    assert!(visible(bar), "se ha ido con uno en la mano");
    press(MOUSEEVENTF_LEFTUP);
    until("se esconde", || !visible(bar));
    assert_eq!(seen(state()), "explorer msinfo32 regedit charmap");
}

fn minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)) }.as_bool()
}
