//! El tablero: el compositor de Windows coloca, amplía, gira y funde imágenes sin que nadie
//! las vuelva a dibujar. Se mira en la pantalla que cada punto salga donde dice la matriz.
#![cfg(windows)]

mod comun;

use comun::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tessera_app::board::{Board, Id, Picture, Place};
use tessera_app::surface::{Renderer, Surface};
use tessera_app::win;
use tessera_core::geom::Rect;
use tessera_core::ui::{Color, RectF, Scene};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const RED: Color = Color { r: 220, g: 30, b: 30, a: 255 };
const GREEN: Color = Color { r: 30, g: 200, b: 40, a: 255 };
const BLUE: Color = Color { r: 30, g: 60, b: 230, a: 255 };
const SAND: Color = Color { r: 240, g: 230, b: 120, a: 255 };
const DARK: Color = Color { r: 20, g: 22, b: 26, a: 255 };

/// Dónde está la ventana en la pantalla, y lo que mide.
const AT: Rect = Rect { x: 120, y: 90, w: 640, h: 480 };

/// Como los da [`pixels`].
fn screen(c: Color) -> u32 {
    c.b as u32 | (c.g as u32) << 8 | (c.r as u32) << 16
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

const CLASS: PCWSTR = w!("PruebaTesseraTablero");

fn stand() -> HWND {
    unsafe {
        let class = CLASS;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let own = Some(win::instance());
        let h = CreateWindowExW(ex, class, w!(""), WS_POPUP, AT.x, AT.y, AT.w, AT.h, None, None, own, None).unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        h
    }
}

/// Deja pasar unos cuadros atendiendo a las ventanas de la prueba.
fn frames(n: u32) {
    let mut m = MSG::default();
    for _ in 0..n {
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            let _ = DwmFlush();
        }
    }
}

/// Cada punto de la ventana acaba viéndose de su color.
fn seen(what: &str, points: &[((f32, f32), Color)]) {
    let start = Instant::now();
    loop {
        frames(2);
        let now = pixels(&points.iter().map(|((x, y), _)| (AT.x + *x as i32, AT.y + *y as i32)).collect::<Vec<_>>());
        let near = |a: u32, b: u32| (0..3).all(|i| (a >> (8 * i) & 0xFF).abs_diff(b >> (8 * i) & 0xFF) <= 6);
        if points.iter().zip(&now).all(|((_, c), n)| near(screen(*c), *n)) {
            return println!("{what}: bien en {:?}", start.elapsed());
        }
        if start.elapsed() > Duration::from_secs(3) {
            capture("fallo");
            let bad: Vec<_> = points
                .iter()
                .zip(&now)
                .map(|((p, c), n)| format!("{p:?} se ve {n:06x} y no {:06x}", screen(*c)))
                .collect();
            panic!("{what}: {bad:#?}\n{}", on_screen());
        }
    }
}

/// Cuatro cuadrantes: rojo y verde arriba, azul y arena abajo.
fn quarters(w: i32, h: i32) -> Picture {
    let mut p = Picture::new(w, h).unwrap();
    let (stride, half) = (p.stride(), (w as usize / 2, h as usize / 2));
    for (y, row) in p.pixels().chunks_exact_mut(stride).enumerate() {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let c = match (x < half.0, y < half.1) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => SAND,
            };
            *px = [c.b, c.g, c.r, c.a];
        }
    }
    p
}

/// El centro de cada cuadrante, llevado a la ventana por la matriz.
fn corners(m: [f32; 6], (w, h): (f32, f32)) -> [((f32, f32), Color); 4] {
    let go = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    [
        (go(w * 0.25, h * 0.25), RED),
        (go(w * 0.75, h * 0.25), GREEN),
        (go(w * 0.25, h * 0.75), BLUE),
        (go(w * 0.75, h * 0.75), SAND),
    ]
}

fn put(b: &mut Board, id: Id, matrix: [f32; 6]) {
    b.place(id, Place { matrix, opacity: 1.0, blocky: false }).unwrap();
    b.commit().unwrap();
}

fn all() {
    let h = stand();
    let mut b = Board::new(h).unwrap();
    let back = b.add(0).unwrap();
    b.paint(back, DARK).unwrap();
    b.place(back, Board::stretched((0.0, 0.0), (AT.w as f32, AT.h as f32), 1.0)).unwrap();
    b.commit().unwrap();
    let ends = [(1.0, 1.0), (638.0, 1.0), (1.0, 478.0), (638.0, 478.0), (320.0, 240.0)];
    seen("fondo de lado a lado", &ends.map(|p| (p, DARK)));

    let photo = b.add(1).unwrap();
    b.fill(photo, &quarters(120, 80), None).unwrap();
    let there = [1.0, 0.0, 0.0, 1.0, 50.0, 40.0];
    put(&mut b, photo, there);
    seen("a su tamaño", &corners(there, (120.0, 80.0)));
    seen("y nada fuera", &[((47.0, 60.0), DARK), ((173.0, 60.0), DARK), ((90.0, 37.0), DARK), ((90.0, 123.0), DARK)]);

    let large = [3.5, 0.0, 0.0, 3.5, 30.0, 20.0];
    put(&mut b, photo, large);
    seen("ampliada", &corners(large, (120.0, 80.0)));
    let right = [0.0, 2.0, -2.0, 0.0, 300.0, 60.0];
    put(&mut b, photo, right);
    seen("girada a la derecha", &corners(right, (120.0, 80.0)));
    let mirror = [-2.0, 0.0, 0.0, 2.0, 400.0, 60.0];
    put(&mut b, photo, mirror);
    seen("en espejo", &corners(mirror, (120.0, 80.0)));
    let (s, c) = (0.4f32.sin() * 2.0, 0.4f32.cos() * 2.0);
    let leaning = [c, s, -s, c, 220.0, 60.0];
    put(&mut b, photo, leaning);
    seen("torcida", &corners(leaning, (120.0, 80.0)));
    capture("hojas");

    b.place(photo, Place { matrix: large, opacity: 0.5, blocky: false }).unwrap();
    b.commit().unwrap();
    seen("a medias", &corners(large, (120.0, 80.0)).map(|(p, c)| (p, DARK.mix(c, 0.5))));
    put(&mut b, photo, large);

    // Una hoja de una capa de más arriba tapa a las que se añadan luego por debajo.
    let front = b.add(9).unwrap();
    b.paint(front, SAND).unwrap();
    b.place(front, Board::stretched((100.0, 60.0), (60.0, 60.0), 1.0)).unwrap();
    let middle = b.add(1).unwrap();
    b.paint(middle, GREEN).unwrap();
    b.place(middle, Board::stretched((70.0, 40.0), (120.0, 60.0), 1.0)).unwrap();
    b.commit().unwrap();
    seen("en orden", &[((130.0, 80.0), SAND), ((80.0, 50.0), GREEN), ((60.0, 30.0), RED)]);
    b.remove(front);
    b.remove(middle);
    b.commit().unwrap();
    seen("al quitarlas", &[((130.0, 80.0), RED), ((80.0, 50.0), RED)]);

    // Una capa con un hueco se ve solo por él, amplíe lo que amplíe, y las demás siguen enteras.
    let cut = |b: &mut Board, r: RectF| b.crop(5, r).unwrap();
    cut(&mut b, RectF::new(100.0, 80.0, 200.0, 120.0));
    let above = b.add(9).unwrap();
    b.paint(above, BLUE).unwrap();
    b.place(above, Board::stretched((280.0, 60.0), (60.0, 60.0), 1.0)).unwrap();
    let map = b.add(5).unwrap();
    b.fill(map, &quarters(120, 80), None).unwrap();
    b.remove(photo);
    put(&mut b, map, large);
    let out = [((95.0, 90.0), DARK), ((200.0, 75.0), DARK), ((200.0, 205.0), DARK), ((305.0, 190.0), DARK)];
    let hole = [((105.0, 85.0), RED), ((270.0, 85.0), GREEN), ((105.0, 195.0), BLUE), ((295.0, 195.0), SAND)];
    seen("por su hueco", &[&hole[..], &out, &[((290.0, 70.0), BLUE), ((330.0, 110.0), BLUE)]].concat());
    // Otra más grande en la misma capa, encima de la anterior y también recortada.
    let next = b.add(5).unwrap();
    b.paint(next, GREEN).unwrap();
    b.place(next, Board::stretched((0.0, 0.0), (180.0, 400.0), 1.0)).unwrap();
    b.commit().unwrap();
    seen("dos en el hueco", &[((105.0, 85.0), GREEN), ((170.0, 195.0), GREEN), ((90.0, 85.0), DARK), hole[3]]);
    b.remove(next);
    cut(&mut b, RectF::new(60.0, 40.0, 60.0, 60.0));
    b.commit().unwrap();
    seen("con otro hueco", &[((65.0, 45.0), RED), hole[0], ((125.0, 90.0), DARK), ((65.0, 105.0), DARK)]);
    let photo = b.add(1).unwrap();
    b.fill(photo, &quarters(120, 80), None).unwrap();
    put(&mut b, photo, large);
    b.remove(map);
    b.remove(above);

    // Solo cambia la zona que se entrega.
    let full = Picture::plain(120, 80, SAND).unwrap();
    b.fill(photo, &full, Some(Rect::new(0, 0, 60, 40))).unwrap();
    let mut want = corners(large, (120.0, 80.0));
    want[0].1 = SAND;
    seen("solo una zona", &want);

    // Otro tamaño en la misma hoja.
    b.fill(photo, &quarters(300, 200), None).unwrap();
    put(&mut b, photo, there);
    seen("otro tamaño", &corners(there, (300.0, 200.0)));

    // Más ancha que la pantalla: Windows la compone entera aunque buena parte quede fuera.
    let wide = win::screens()[0].full.w * 2;
    b.fill(photo, &quarters(wide, 300), None).unwrap();
    let small = 600.0 / wide as f32;
    let whole = [small, 0.0, 0.0, 1.0, 20.0, 50.0];
    put(&mut b, photo, whole);
    seen("más ancha que la pantalla", &corners(whole, (wide as f32, 300.0)));

    // De cerca, los puntos se ven como cuadrados si se pide; si no, se funden.
    b.fill(photo, &quarters(2, 2), None).unwrap();
    let near = [100.0, 0.0, 0.0, 100.0, 100.0, 100.0];
    b.place(photo, Place { matrix: near, opacity: 1.0, blocky: true }).unwrap();
    b.commit().unwrap();
    seen(
        "a cuadros",
        &[((195.0, 130.0), RED), ((205.0, 130.0), GREEN), ((195.0, 270.0), BLUE), ((205.0, 270.0), SAND)],
    );
    put(&mut b, photo, near);
    seen("fundidos", &[((200.0, 150.0), RED.mix(GREEN, 0.5)), ((150.0, 200.0), RED.mix(BLUE, 0.5))]);

    // Lo que cuesta un cuadro: mover una foto de la pantalla entera.
    let screen = win::screens()[0].full;
    let empty = memory(std::process::id());
    b.fill(photo, &quarters(screen.w, screen.h), None).unwrap();
    frames(5);
    println!("una foto de {}x{} ocupa {:.1} MB", screen.w, screen.h, memory(std::process::id()) - empty);
    let start = Instant::now();
    for i in 0..500 {
        let k = 0.3 + i as f32 * 0.001;
        put(&mut b, photo, [k, 0.0, 0.0, k, i as f32 * 0.1, 0.0]);
    }
    println!("colocar y avisar, {:?}", start.elapsed() / 500);

    // El compositor de Windows se reinicia: hay que decírselo todo otra vez.
    b.fill(photo, &quarters(120, 80), None).unwrap();
    put(&mut b, photo, large);
    if std::env::var_os("CI").is_some() {
        let kill = "Stop-Process -Name dwm -Force; Start-Sleep 4";
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", kill]).status();
        frames(5);
        b.revive().unwrap();
        seen("tras reiniciarse el compositor", &corners(large, (120.0, 80.0)));
        seen("con su fondo", &[((620.0, 470.0), DARK)]);
        b.remove(photo);
        let map = b.add(5).unwrap();
        b.fill(map, &quarters(120, 80), None).unwrap();
        put(&mut b, map, large);
        seen("y su hueco", &[((65.0, 45.0), RED), ((125.0, 90.0), DARK), ((65.0, 105.0), DARK)]);
        b.remove(map);
    }

    // Al soltarlo no quedan ventanas.
    let sheets = || win::top_level().into_iter().filter(|h| win::class(*h) == "TesseraHoja").count();
    assert_eq!(sheets(), 2, "una ventana por hoja");
    drop(b);
    assert_eq!(sheets(), 0, "ninguna al soltarlo");
    let _ = unsafe { DestroyWindow(h) };
}

/// Los botones de una ventana van en una hoja encima de la foto, que ocupa solo su trozo.
fn hosted() {
    let r = Renderer::new().unwrap();
    let mut s = Surface::framed(CLASS, "Botones", AT, 1.0, true).unwrap();
    let h = s.hwnd;
    // Si lo último se pulsó en otro programa, Windows no hace caso de ponerla encima, y no lo dice.
    // Quitarla antes, aunque no lo esté, basta para que sí.
    let up = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    for order in [HWND_NOTOPMOST, HWND_TOPMOST] {
        unsafe { SetWindowPos(h, Some(order), 0, 0, 0, 0, up) }.unwrap();
    }
    let board = Rc::new(RefCell::new(Board::new(h).unwrap()));
    s.host(board.clone(), 9);
    {
        let mut b = board.borrow_mut();
        let photo = b.add(0).unwrap();
        b.paint(photo, DARK).unwrap();
        b.place(photo, Board::stretched((0.0, 0.0), (AT.w as f32, AT.h as f32), 1.0)).unwrap();
    }
    let sheets = || win::top_level().into_iter().filter(|h| win::class(*h) == "TesseraHoja").count();
    let mut show = |parts: &[(RectF, Color)], alpha: u8| {
        let mut scene = Scene::default();
        parts.iter().for_each(|(r, c)| scene.rect(*r, 0.0, *c));
        s.present(&r, AT, scene, 0.0).unwrap();
        if s.alpha != alpha {
            s.alpha = alpha;
            s.place().unwrap();
        }
        // La que se sustituye se va unos cuadros después.
        while board.borrow().busy() {
            board.borrow_mut().commit().unwrap();
            frames(1);
        }
        board.borrow_mut().commit().unwrap();
        frames(2);
    };
    let (one, two) = (RectF::new(200.0, 300.0, 120.0, 40.0), RectF::new(340.0, 300.0, 40.0, 40.0));
    show(&[(one, GREEN), (two, RED)], 255);
    seen("botones", &[((260.0, 320.0), GREEN), ((360.0, 320.0), RED), ((330.0, 320.0), DARK), ((260.0, 280.0), DARK)]);
    assert_eq!(sheets(), 2);
    // Cambia uno solo: es la misma hoja.
    show(&[(one, GREEN), (two, BLUE)], 255);
    seen("cambia uno", &[((260.0, 320.0), GREEN), ((360.0, 320.0), BLUE)]);
    // Sale algo más arriba: la hoja crece y lo que había no se mueve.
    let note = RectF::new(240.0, 250.0, 60.0, 30.0);
    show(&[(one, GREEN), (two, BLUE), (note, SAND)], 255);
    seen("con aviso", &[((260.0, 320.0), GREEN), ((360.0, 320.0), BLUE), ((270.0, 265.0), SAND)]);
    assert_eq!(sheets(), 2, "la de antes se fue");
    show(&[(one, GREEN), (two, BLUE)], 255);
    seen("sin él", &[((260.0, 320.0), GREEN), ((360.0, 320.0), BLUE), ((270.0, 265.0), DARK)]);
    show(&[(one, GREEN), (two, BLUE)], 128);
    seen("a medio ir", &[((260.0, 320.0), DARK.mix(GREEN, 0.5)), ((360.0, 320.0), DARK.mix(BLUE, 0.5))]);
    show(&[], 128);
    seen("sin botones", &[((260.0, 320.0), DARK), ((360.0, 320.0), DARK)]);
    assert_eq!(sheets(), 1, "sin nada que dibujar no hay hoja");
}

#[test]
fn las_hojas_se_ven_donde_dice_la_matriz() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: CLASS,
            ..Default::default()
        });
    }
    all();
    hosted();
}
