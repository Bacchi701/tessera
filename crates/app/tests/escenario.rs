//! El escenario de transiciones, con capturas de pantalla a mitad de camino.
#![cfg(windows)]

mod comun;

use comun::*;
use std::time::{Duration, Instant};
use tessera_app::stage::{Actor, Stage};
use tessera_app::win::{self, hwnd};
use tessera_core::anim::Easing;
use tessera_core::geom::Rect;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn place(h: isize, r: Rect) {
    let [l, t, rr, b] = win::shadow(hwnd(h)).unwrap();
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(hwnd(h), None, r.x - l, r.y - t, r.w + l + rr, r.h + t + b, flags).unwrap() };
}

fn private_mb() -> f64 {
    use windows::Win32::System::ProcessStatus::*;
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    unsafe {
        let me = windows::Win32::System::Threading::GetCurrentProcess();
        GetProcessMemoryInfo(me, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size).unwrap()
    };
    m.PrivateUsage as f64 / 1048576.0
}

#[test]
fn las_ventanas_viajan() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let screen = win::screens()[0];
    println!("{screen:?}");
    let area = screen.work;
    let left = Rect::new(area.x + 10, area.y + 10, 300, 300);
    let right = Rect::new(area.right() - 410, area.y + 100, 400, 500);
    let a = window("viajera", false);
    std::thread::sleep(Duration::from_millis(600));
    place(a, left);
    std::thread::sleep(Duration::from_millis(400));
    println!("visible {:?} total {:?}", win::visible_rect(hwnd(a)), win::window_rect(hwnd(a)));
    let desk = pixel(area.x + area.w / 2, area.y + 600);
    let white = pixel(left.x + 150, left.y + 200);
    println!("fondo {desk:06x} ventana {white:06x}");

    let before = private_mb();
    let mut s = Stage::new().expect("escenario");
    let ready = private_mb();
    let corners = [(0, 0), (left.w - 1, 0), (0, left.h - 1), (left.w - 1, left.h - 1)];
    let corners = corners.map(|(x, y)| (left.x + x, left.y + y));
    s.play(area, &[], 0.1, Easing::Linear, None).unwrap().wait();
    let empty = corners.map(|(x, y)| pixel(x, y));
    let shot = |name: &str| capture(name);
    let t = Instant::now();
    s.play(area, &[Actor::new(a, left, right)], 2.0, Easing::Linear, None).unwrap().wait();
    println!("play tarda {:?}", t.elapsed());
    place(a, right);
    std::thread::sleep(Duration::from_millis(900));
    let now = s.seen_at(a).unwrap();
    let (cx, cy) = (now.x + now.w / 2, now.y + now.h * 2 / 3);
    println!("a medio camino en {now:?}: centro {:06x}", pixel(cx, cy));
    println!(
        "origen {:06x} destino {:06x}",
        pixel(left.x + 20, left.y + 200),
        pixel(right.right() - 20, right.bottom() - 30)
    );
    shot("medio");
    // Cambio de destino a medio camino.
    let t = Instant::now();
    s.play(area, &[Actor::new(a, right, left)], 2.0, Easing::Spring, None).unwrap().wait();
    println!("segundo play tarda {:?}", t.elapsed());
    std::thread::sleep(Duration::from_millis(2100));
    println!(
        "al final en origen {:06x}, destino real tapado {:06x}",
        pixel(left.x + 150, left.y + 200),
        pixel(right.right() - 20, right.bottom() - 30)
    );
    shot("final");
    let round = std::array::from_fn(|i| looks(corners[i], empty[i]));
    assert_eq!(round, [true; 4], "las cuatro esquinas son redondas");
    println!("memoria: antes {before:.1}, con escenario {ready:.1}, tras animar {:.1} MB", private_mb());
    s.clear();
    std::thread::sleep(Duration::from_millis(100));
    println!("retirado: destino real {:06x}", pixel(right.right() - 20, right.bottom() - 30));
    println!("memoria al retirar {:.1} MB", private_mb());
    close(a);

    // Cuando una ventana crece, Windows se queda un momento sin parte de su imagen. Debajo hay
    // otra, así que por ahí no asoma el escritorio. Al encoger no le falta nada.
    let b = open("elástica", Shape { color: 0xC08040, ..NORMAL });
    place(b, left);
    let mut bare = [0, 0];
    for i in 0..16 {
        let (from, to) = if i % 2 == 0 { (left, right) } else { (right, left) };
        std::thread::sleep(Duration::from_millis(300));
        s.play(area, &[Actor::new(b, from, to)], 1.0, Easing::Linear, None).unwrap().wait();
        place(b, to);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) {
            let now = s.seen_at(b).unwrap();
            bare[i % 2] += !looks((now.x + now.w / 2, now.y + now.h * 17 / 20), 0xC08040) as i32;
        }
        s.clear();
    }
    close(b);
    assert_eq!(bare, [0, 0], "veces que se vio el escritorio al crecer y al encoger");
}
