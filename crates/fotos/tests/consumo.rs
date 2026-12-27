//! Lo que gasta el visor con una foto grande a la vista y lo que tarda en enseñarla. Si está el de
//! Windows, los dos con la misma foto. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;
mod muestras;

use comun::*;
use muestras::*;
use std::path::Path;
use std::process::Command;
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

/// Por ciento de un núcleo del programa y del compositor de Windows, y MB propios.
#[derive(Debug)]
struct Cost {
    own: f64,
    dwm: f64,
    ram: f64,
}

impl std::fmt::Display for Cost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.2} % de un núcleo y {:.1} MB; Windows al componerlo, {:.2} %", self.own, self.ram, self.dwm)
    }
}

/// Lo que gastan entre todos mientras se hace algo.
fn cost(pids: &[u32], during: impl FnOnce()) -> Cost {
    let dwm = compositor();
    let now = || (pids.iter().map(|p| cpu_ms(*p)).sum::<f64>(), cpu_ms(dwm));
    let (before, start) = (now(), Instant::now());
    during();
    let (after, tenths) = (now(), start.elapsed().as_secs_f64() * 10.0);
    let ram = pids.iter().map(|p| memory(*p)).sum();
    Cost { own: (after.0 - before.0) / tenths, dwm: (after.1 - before.1) / tenths, ram }
}

/// La foto está en la pantalla, donde sea: se ven sus cuatro colores.
fn seen() -> bool {
    let screen = win::screens()[0].full;
    let grid: Vec<_> = (1..32).flat_map(|x| (1..24).map(move |y| (screen.w * x / 32, screen.h * y / 24))).collect();
    let all = pixels(&grid);
    let near = |seen: u32, want: [u8; 3]| (0..3).all(|i| ((seen >> (16 - 8 * i)) as u8).abs_diff(want[i]) <= 12);
    COLORS.iter().all(|want| all.iter().filter(|p| near(**p, *want)).count() > 20)
}

fn powershell(script: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// La abre con el de Windows, por su enlace.
fn photos_app(photo: &Path) {
    let link = HSTRING::from(format!("ms-photos:viewer?fileName={}", photo.display()));
    unsafe { ShellExecuteW(None, w!("open"), &link, None, None, SW_SHOWNORMAL) };
}

/// Su foto, a la vista. No siempre se pone delante, y aquí solo cuenta lo que tarda en enseñarla.
fn seen_there() -> bool {
    let over = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    for h in win::top_level().into_iter().filter(|h| visible(win::id(*h)) && win::exe(*h) == "Photos.exe") {
        let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, over) };
    }
    seen()
}

fn photos_processes() -> Vec<u32> {
    let all = powershell("Get-Process | ? Path -like '*\\Microsoft.Windows.Photos_*' | % Id");
    all.split_whitespace().map(|n| n.parse().unwrap()).collect()
}

fn photos_away() {
    for pid in photos_processes() {
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
    }
    until("sin el de Windows", || !seen());
}

#[test]
fn cumple_las_metas() {
    let dir = Place::new("consumo");
    // Como la de una cámara, de 24 millones de puntos.
    let photo = dir.at("grande.jpg");
    jpeg(&photo, (6000, 4000), &quarters(6000, 4000));
    for i in 0..5 {
        dir.put(&format!("otra {i}.png"), &png(400, 300, 8, 2, &quarters(400, 300), &[]));
    }
    let _ = unsafe { SetCursorPos(2, 2) };
    let quiet = |secs: u64| move || wait(secs * 1000);

    let mut best = u128::MAX;
    for _ in 0..4 {
        until("sin foto", || !seen());
        let start = Instant::now();
        let t = Fotos::start(DEFAULT, Some(&photo));
        until("la foto", seen);
        best = best.min(start.elapsed().as_millis());
        drop(t);
    }
    println!("desde abrir hasta ver la foto: {best} ms");

    let t = Fotos::start(DEFAULT, Some(&photo));
    let pid = [t.child.id()];
    until("la foto", seen);
    let first = cost(&pid, quiet(2));
    println!("recién abierta: {first}");
    // Lo que se guarda para la siguiente se suelta si no se usa.
    wait(10_000);
    let still = cost(&pid, quiet(20));
    println!("quieta: {still}");
    let moving = cost(&pid, || {
        glide((512, 330));
        (0..4).for_each(|_| wheel(-1.0));
        for _ in 0..12 {
            press(MOUSEEVENTF_LEFTDOWN);
            glide((400, 300));
            glide((512, 330));
            press(MOUSEEVENTF_LEFTUP);
        }
    });
    println!("moviéndola sin parar: {moving}");
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    wait(12_000);
    let away = cost(&pid, quiet(15));
    println!("minimizada: {away}");
    drop(t);

    if !powershell("Get-AppxPackage Microsoft.Windows.Photos").is_empty() {
        let mut fastest = u128::MAX;
        for _ in 0..4 {
            photos_away();
            let start = Instant::now();
            photos_app(&photo);
            until_ms(60_000, "la foto en el de Windows", seen_there);
            fastest = fastest.min(start.elapsed().as_millis());
        }
        println!("el de Windows, desde abrir hasta ver la foto: {fastest} ms");
        capture("fotos-windows");
        wait(10_000);
        let theirs = cost(&photos_processes(), quiet(20));
        println!("el de Windows, quieta y con {} procesos: {theirs}", photos_processes().len());
        photos_away();
        // Solo tiene sentido que ocupe su lugar si gasta menos. Quietos, ninguno de los dos hace nada.
        assert!(still.ram < theirs.ram, "{still:?} {theirs:?}");
        assert!(best < fastest, "{best} ms frente a {fastest} ms");
    }
    assert!(still.own <= 0.1 && still.ram <= 16.0, "{still:?}");
    assert!(away.own <= 0.1 && away.ram <= 16.0, "{away:?}");
    assert!(best < 1000, "{best} ms");
}
