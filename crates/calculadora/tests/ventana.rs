//! La calculadora de principio a fin, con el programa de verdad, el ratón, el teclado y el portapapeles.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::path::Path;
use tessera_app::clipboard;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Espera a que lo escrito y lo que vale sean esos.
fn shows(c: &Aparte, line: &str, value: &str) {
    c.when(&format!("«{line}» = {value}"), |v| v["line"] == line && v["value"] == value);
}

fn is_top(c: &Aparte) -> bool {
    win::style(hwnd(c.hwnd)).1.contains(WS_EX_TOPMOST)
}

fn size_to(c: &Aparte, w: i32, h: i32) {
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd(c.hwnd), None, 0, 0, w, h, flags) }.unwrap();
}

/// Todo lo que hay escrito en una carpeta.
fn written(dir: &Path) -> String {
    let files = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
    // Lo que enseña se escribe solo porque lo pide la prueba.
    let own = files.filter(|p| p.is_file() && !p.to_string_lossy().ends_with("-vista.json"));
    own.map(|p| String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned()).collect()
}

#[test]
fn se_usa_con_el_raton_y_con_el_teclado() {
    // La carpeta es de la prueba: se abre y se cierra varias veces con ella.
    let dir = std::env::temp_dir().join(format!("calculadora-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tessera.toml"), DEFAULT).unwrap();
    // SAFETY: es la única prueba de este ejecutable y aún no hay más hilos.
    unsafe {
        std::env::set_var("TESSERA_CONFIG_DIR", &dir);
        std::env::set_var("TESSERA_STATE_DIR", &dir);
    }

    let c = Aparte::calculadora(DEFAULT);
    let v = c.when("la calculadora", |v| v["page"] == "standard" && v["line"] == "");
    assert_eq!(front(), c.hwnd);
    let first = win::window_rect(hwnd(c.hwnd)).unwrap();
    println!("{}×{}, {} botones", first.w, first.h, v["buttons"].as_array().unwrap().len());

    // Con el teclado, y con el ratón.
    write("1+2*3");
    shows(&c, "1 + 2 × 3", "7");
    assert_eq!(c.view()["done"], false);
    tap(VK_RETURN);
    c.when("el resultado", |v| v["done"] == true && v["history"] == 1);
    for act in ["Key(Digit(7))", "Key(Op(Mul))", "Key(Digit(8))", "Key(Equals)"] {
        c.press(act);
    }
    shows(&c, "7 × 8", "56");
    glide((2, 2));
    capture("estandar");
    // Pulsado deprisa dos veces, son dos pulsaciones.
    tap(VK_ESCAPE);
    let at = c.button("Key(Digit(5))");
    let _ = unsafe { SetCursorPos(at.0, at.1) };
    wait(100);
    for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
        press(flags);
        wait(20);
    }
    shows(&c, "55", "55");
    // También si está ocupada y le llega junto todo menos soltar la segunda.
    tap(VK_ESCAPE);
    c.when("nada escrito", |v| v["line"] == "");
    thread_of(hwnd(c.hwnd), true);
    for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN] {
        press(flags);
        wait(20);
    }
    thread_of(hwnd(c.hwnd), false);
    wait(200);
    press(MOUSEEVENTF_LEFTUP);
    shows(&c, "55", "55");
    tap(VK_BACK);
    shows(&c, "5", "5");

    // El cursor se pone donde se pulse, y ahí se escribe.
    tap(VK_ESCAPE);
    write("12+34");
    shows(&c, "12 + 34", "46");
    c.press("Caret(1)");
    write("9");
    shows(&c, "192 + 34", "226");

    // El clic derecho, el portapapeles y las teclas de siempre.
    let (x, y) = c.button("Caret(1)");
    right_click(x, y);
    c.when("el menú", |v| v["menu"].is_array());
    c.choose("Copiar la operación");
    until("copiado", || clipboard::paste(HWND::default(), clipboard::LINE) == "192 + 34");
    chord(&[VK_CONTROL, VK_C]);
    until("copiado el resultado", || clipboard::paste(HWND::default(), clipboard::LINE) == "226");
    // Lo pegado va donde esté el cursor.
    clipboard::copy(HWND::default(), "0*");
    chord(&[VK_CONTROL, VK_V]);
    shows(&c, "190 × 2 + 34", "414");
    tap(VK_ESCAPE);
    clipboard::copy(HWND::default(), "(2 + 3) * 4 =");
    chord(&[VK_CONTROL, VK_V]);
    shows(&c, "(2 + 3) × 4", "20");
    clipboard::copy(HWND::default(), "hola");
    chord(&[VK_CONTROL, VK_V]);
    c.when("el aviso", |v| v["note"].is_string());
    write("+");
    c.when("sin aviso", |v| v["note"].is_null());
    // La tecla del menú saca el de lo escrito, en la ventana.
    tap(VK_APPS);
    let v = c.when("el menú con el teclado", |v| v["menu"].is_array());
    let inside = win::window_rect(hwnd(c.hwnd)).unwrap();
    let at = rect(&v["menu"][0]["rect"]).center();
    assert!(inside.contains(at.0, at.1), "{at:?} de {inside:?}");
    tap(VK_ESCAPE);
    c.when("sin menú", |v| v["menu"].is_null());

    // En estrecho, el historial va encima de las teclas.
    chord(&[VK_CONTROL, VK_H]);
    c.when("el historial", |v| v["open"] == true);
    assert!(c.place("Key(Digit(7))").is_none());
    capture("historial");
    c.press("Recall(1)");
    c.when("la operación de antes", |v| v["open"] == false && v["line"] == "1 + 2 × 3");
    chord(&[VK_CONTROL, VK_M]);
    c.when("guardado", |v| v["memory"] == 1);
    // En ancho, al lado.
    size_to(&c, 860, first.h);
    until("al lado", || c.place("Recall(0)").is_some() && c.place("Key(Digit(7))").is_some());
    capture("ancha");

    // Siempre encima, y como una más.
    assert!(!is_top(&c));
    c.press("Top(true)");
    until("encima", || is_top(&c));
    let other = window("Otra", false);
    unsafe { SetWindowPos(hwnd(other), Some(HWND_TOP), first.x, first.y, 700, 500, SWP_SHOWWINDOW) }.unwrap();
    let mut order = win::top_level().into_iter().map(win::id);
    assert_eq!(order.find(|h| [c.hwnd, other].contains(h)), Some(c.hwnd));
    close(other);
    c.press("Top(false)");
    until("como una más", || !is_top(&c));

    // Las páginas, con el menú y con Alt.
    size_to(&c, first.w, first.h);
    c.when("estrecha", |v| v["open"] == false);
    c.press("Menu(Pages)");
    let v = c.when("el menú de páginas", |v| v["menu"].as_array().is_some_and(|m| m.len() >= 16));
    let below = c.place("Menu(Pages)").unwrap();
    let top = rect(&v["menu"][1]["rect"]);
    assert!(top.x.abs_diff(below.x) < 30 && top.y >= below.bottom() - 2, "{top:?} de {below:?}");
    capture("paginas");
    c.choose("Longitud");
    c.when("el conversor", |v| v["page"] == "length" && v["line"] == "1");
    write("12");
    let v = c.when("doce", |v| v["line"] == "12");
    println!("{} {} son {} {}", v["line"], v["units"][0], v["converted"], v["units"][1]);
    // La medida elegida se ve al abrir la lista, aunque sea de las últimas.
    c.press("Choose(false)");
    c.when("las medidas", |v| v["open"] == true);
    let (first, last) = ("Unit(0)", "Unit(11)");
    let shown = (0..12).find_map(|i| c.place(&format!("Unit({i})"))).unwrap();
    glide((shown.center().0, shown.bottom() + 40));
    for turn in [-1.0, 1.0] {
        for _ in 0..6 {
            wheel(turn);
        }
        until("hasta el final", || c.place(if turn < 0.0 { first } else { last }).is_some());
    }
    c.press(last);
    let v = c.when("elegida", |v| v["open"] == false);
    let chosen = v["units"][1].clone();
    c.press("Choose(false)");
    c.when("otra vez las medidas", |v| v["open"] == true);
    until("a la vista", || c.place(last).is_some_and(|r| r.h > 30));
    capture("medidas");
    tap(VK_ESCAPE);
    c.when("cerrada", |v| v["open"] == false);

    let pages = [(VK_2, "scientific"), (VK_3, "graphing"), (VK_4, "programmer"), (VK_5, "date calculation")];
    for (key, page) in pages.into_iter().chain([(VK_1, "standard")]) {
        chord(&[VK_MENU, key]);
        c.when(page, |v| v["page"] == page);
        glide((2, 2));
        capture(&page.replace(' ', "-"));
    }
    chord(&[VK_MENU, VK_5]);
    c.when("fechas", |v| v["page"] == "date calculation");
    c.press("Dates(Field(To))");
    tap(VK_RIGHT);
    c.when("un día", |v| v["dates"] == "1 día");

    // Se pueden tener dos.
    chord(&[VK_MENU, VK_3]);
    write("4321987x");
    c.when("una función", |v| v["graph"]["drawn"] == 1);
    chord(&[VK_MENU, VK_4]);
    c.when("programador", |v| v["page"] == "programmer");
    write("4321987");
    c.when("escrito", |v| v["value"].as_str().is_some_and(|t| t.starts_with('4')));
    let two = Aparte::calculadora(DEFAULT);
    assert_ne!(two.hwnd, c.hwnd);
    until("otra, vacía", || win::top_level().into_iter().filter(|h| win::class(*h) == CALCULADORA).count() == 2);
    drop(two);

    // Recuerda la página y las medidas, y nada de lo calculado.
    unsafe { PostMessageW(Some(hwnd(c.hwnd)), WM_CLOSE, Default::default(), Default::default()) }.unwrap();
    until("cerrada del todo", || !alive(c.child.id()));
    std::mem::forget(c);
    let text = written(&dir);
    assert!(text.contains("\"page\":\"programmer\""), "{text}");
    for secret in ["4321987", "4,321,987", "4.321.987", "hola"] {
        assert!(!text.contains(secret), "{secret} está escrito: {text}");
    }
    let c = Aparte::calculadora(DEFAULT);
    let v = c.when("la misma página", |v| v["page"] == "programmer");
    assert_eq!((&v["line"], &v["history"], &v["memory"]), (&"".into(), &0.into(), &0.into()));
    c.press("Menu(Pages)");
    c.when("el menú otra vez", |v| v["menu"].is_array());
    c.choose("Longitud");
    let v = c.when("la longitud", |v| v["page"] == "length");
    assert_eq!(v["units"][1], chosen);
    drop(c);

    // En claro y sin vidrio, lo que no tapa ningún botón es del color del tema.
    let plain = light_theme().replace("[glass]\nenabled = true", "[glass]\nenabled = false");
    assert_ne!(plain, light_theme());
    std::fs::write(dir.join("tessera.toml"), &plain).unwrap();
    let c = Aparte::calculadora(&plain);
    c.when("la longitud, en claro", |v| v["page"] == "length" && v["glass"].is_null());
    glide((2, 2));
    let key = c.place("Key(Digit(7))").unwrap();
    until("el fondo del tema", || looks((key.x - 2, key.center().1), 0xF9F5F4));
    capture("clara");
    let log = std::fs::read_to_string(dir.join("tessera.log")).unwrap_or_default();
    assert_eq!(log, "", "no tenía nada que contar");
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
