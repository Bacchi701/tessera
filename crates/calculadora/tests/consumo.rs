//! Lo que gasta la calculadora quieta, escribiendo en ella y minimizada, y lo que tarda en abrirse. Si
//! está la de Windows, las dos. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::process::Command;
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn powershell(script: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn theirs() -> Vec<u32> {
    let all = powershell("Get-Process | ? Path -like '*\\Microsoft.WindowsCalculator_*' | % Id");
    all.split_whitespace().map(|n| n.parse().unwrap()).collect()
}

/// La ventana de la de Windows, si ya se ve.
fn their_window() -> Option<HWND> {
    let shown = |h: &HWND| visible(win::id(*h)) && !win::is_cloaked(*h);
    let named = |h: &HWND| ["Calculator", "Calculadora"].contains(&win::title(*h).as_str());
    win::top_level().into_iter().find(|h| shown(h) && named(h) && win::class(*h) == "ApplicationFrameWindow")
}

fn away() {
    for pid in theirs() {
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
    }
    until("sin la de Windows", || their_window().is_none());
}

/// Seis operaciones, como a mano.
fn sums() {
    for _ in 0..6 {
        write("1234+56*78=");
        wait(300);
    }
}

#[test]
fn cumple_las_metas() {
    let _ = unsafe { SetCursorPos(2, 2) };
    let quiet = |secs: u64| move || wait(secs * 1000);

    let mut best = u128::MAX;
    for _ in 0..4 {
        let start = Instant::now();
        let c = Aparte::calculadora(DEFAULT);
        best = best.min(start.elapsed().as_millis());
        drop(c);
    }
    println!("desde abrir hasta verla: {best} ms");
    let c = Aparte::calculadora(DEFAULT);
    let pid = [c.child.id()];
    wait(3000);
    let still = cost(&pid, quiet(20));
    println!("quieta: {still}");
    let typing = cost(&pid, sums);
    println!("escribiendo sin parar: {typing}");
    assert_eq!(c.view()["history"], 6);
    let _ = unsafe { ShowWindow(hwnd(c.hwnd), SW_MINIMIZE) };
    wait(3000);
    let hidden = cost(&pid, quiet(10));
    println!("minimizada: {hidden}");
    drop(c);

    if !powershell("Get-AppxPackage Microsoft.WindowsCalculator").is_empty() {
        let mut fastest = u128::MAX;
        for _ in 0..4 {
            away();
            let start = Instant::now();
            let app = w!("shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
            unsafe { ShellExecuteW(None, w!("open"), app, None, None, SW_SHOWNORMAL) };
            until_ms(60_000, "la de Windows", || their_window().is_some());
            fastest = fastest.min(start.elapsed().as_millis());
        }
        println!("la de Windows, desde abrir hasta ver su ventana: {fastest} ms");
        wait(5000);
        win::to_front(their_window().unwrap());
        let quiet = cost(&theirs(), quiet(20));
        println!("la de Windows, quieta y con {} procesos: {quiet}", theirs().len());
        let busy = cost(&theirs(), sums);
        println!("la de Windows, escribiendo sin parar: {busy}");
        capture("calculadora-windows");
        away();
        // Solo tiene sentido que ocupe su lugar si gasta menos. Quietas, ninguna de las dos hace nada.
        assert!(still.ram < quiet.ram && typing.own < busy.own, "{still:?} {typing:?} {quiet:?} {busy:?}");
        assert!(best < fastest, "{best} ms frente a {fastest} ms");
    }
    assert!(still.own <= 0.05 && still.ram <= 12.0, "{still:?}");
    assert!(hidden.own <= 0.05 && hidden.ram <= 12.0, "{hidden:?}");
    assert!(best < 1000, "{best} ms");
}
