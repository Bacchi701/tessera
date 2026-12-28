//! Lo que gasta el mapa del disco mientras lee y después, con la carpeta de Windows entera: más de cien
//! mil archivos. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn cumple_las_metas() {
    let _ = unsafe { SetCursorPos(2, 2) };
    let quiet = |secs: u64| move || wait(secs * 1000);

    let start = Instant::now();
    let m = Aparte::disco(DEFAULT, Some(&win::windows_dir()));
    let pid = [m.child.id()];
    println!("la ventana sale en {:?}", start.elapsed());
    until("el primer mapa", || !m.view()["cells"].as_array().unwrap().is_empty());
    println!("y el primer mapa, en {:?}", start.elapsed());
    let mut most = 0.0_f64;
    let reading = cost(&pid, || {
        until_ms(400_000, "todo leído", || {
            most = most.max(memory(pid[0]));
            wait(200);
            m.view()["stage"] == "Done"
        });
    });
    let v = m.view();
    println!("leídos {} archivos de {} carpetas en {:?}", v["files"], v["folders"], start.elapsed());
    println!("mientras lee: {reading}, y hasta {most:.1} MB");
    assert!(v["files"].as_u64().unwrap() > 50_000, "{}", v["files"]);

    until("quieto", || m.view()["waiting"] == false && m.view()["moves"] == false);
    wait(3000);
    let still = cost(&pid, quiet(20));
    println!("quieto: {still}");
    // Mirarlo de un lado a otro, entrar y salir.
    let map = rect(&m.view()["map"]);
    let inside = |x: i32, y: i32| (map.x + map.w * x / 10, map.y + map.h * y / 10);
    let looking = cost(&pid, || {
        for _ in 0..4 {
            for to in [(1, 1), (9, 2), (2, 8), (8, 9), (5, 5)] {
                glide(inside(to.0, to.1));
            }
            tap(VK_HOME);
            tap(VK_RETURN);
            wait(700);
            tap(VK_BACK);
            wait(700);
        }
    });
    println!("mirándolo sin parar: {looking}");
    let _ = unsafe { ShowWindow(hwnd(m.hwnd), SW_MINIMIZE) };
    wait(3000);
    let away = cost(&pid, quiet(10));
    println!("minimizado: {away}");
    assert!(still.own <= 0.03 && still.ram <= 18.0, "{still:?}");
    assert!(away.own <= 0.03 && away.ram <= 18.0, "{away:?}");
}
