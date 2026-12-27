//! Lo que gasta la calculadora quieta, escribiendo en ella, moviendo una gráfica y minimizada, y lo que
//! tarda en abrirse. Si está la de Windows, las dos. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::process::Command;
use std::time::Instant;
use tessera_app::win::{self, hwnd};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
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

/// La página de gráficas, con tres funciones.
fn curves() {
    chord(&[VK_MENU, VK_3]);
    wait(1500);
    for f in ["x^2-4", "sin(x)", "tan(x)"] {
        write(f);
        tap(VK_RETURN);
        wait(300);
    }
}

/// Mueve una gráfica sin parar, y la acerca y la aleja.
fn sway(at: (i32, i32)) {
    for i in 0..10 {
        glide(at);
        press(MOUSEEVENTF_LEFTDOWN);
        glide((at.0 + 80, at.1 + 50));
        glide((at.0 - 40, at.1 - 30));
        glide(at);
        press(MOUSEEVENTF_LEFTUP);
        (0..4).for_each(|_| wheel(if i % 2 == 0 { -1.0 } else { 1.0 }));
    }
}

/// Lee lo que valen las curvas, de un lado a otro.
fn read(at: (i32, i32)) {
    for _ in 0..10 {
        glide((at.0 - 90, at.1));
        glide((at.0 + 90, at.1));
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
    curves();
    let v = c.when("las tres curvas", |v| v["graph"]["drawn"] == 3);
    println!("{}", v["graph"]);
    let at = c.button("Graph(Plane)");
    let swaying = cost(&pid, || sway(at));
    println!("moviendo una gráfica sin parar: {swaying}");
    let reading = cost(&pid, || read(at));
    println!("leyendo lo que valen las curvas: {reading}");
    capture("consumo-grafica");
    let _ = unsafe { SetCursorPos(2, 2) };
    wait(3000);
    let drawn = cost(&pid, quiet(20));
    println!("con la gráfica quieta: {drawn}");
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
        let resting = cost(&theirs(), quiet(20));
        println!("la de Windows, quieta y con {} procesos: {resting}", theirs().len());
        let busy = cost(&theirs(), sums);
        println!("la de Windows, escribiendo sin parar: {busy}");
        capture("calculadora-windows");
        // Con sitio para la gráfica y las funciones a la vez.
        let theirs_at = their_window().unwrap();
        unsafe { SetWindowPos(theirs_at, None, 20, 20, 900, 620, SWP_NOZORDER) }.unwrap();
        curves();
        let r = win::window_rect(theirs_at).unwrap();
        let at = (r.x + r.w * 3 / 10, r.y + r.h * 3 / 5);
        let there = cost(&theirs(), || sway(at));
        println!("la de Windows, moviendo una gráfica sin parar: {there}");
        let reads = cost(&theirs(), || read(at));
        println!("la de Windows, leyendo lo que valen las curvas: {reads}");
        capture("grafica-windows");
        let _ = unsafe { SetCursorPos(2, 2) };
        wait(5000);
        let stays = cost(&theirs(), quiet(20));
        println!("la de Windows, con la gráfica quieta: {stays}");
        away();
        // Solo tiene sentido que ocupe su lugar si gasta menos. Quietas, ninguna de las dos hace nada.
        assert!(still.ram < resting.ram && typing.own < busy.own, "{still:?} {typing:?} {resting:?} {busy:?}");
        assert!(drawn.ram < stays.ram && reading.ram < reads.ram, "{drawn:?} {stays:?} {reading:?} {reads:?}");
        assert!(swaying.own < there.own && swaying.ram < there.ram, "{swaying:?} {there:?}");
        assert!(best < fastest, "{best} ms frente a {fastest} ms");
    }
    assert!(still.own <= 0.05 && still.ram <= 6.0, "{still:?}");
    assert!(drawn.own <= 0.05 && drawn.ram <= 6.0, "{drawn:?}");
    assert!(hidden.own <= 0.05 && hidden.ram <= 6.0, "{hidden:?}");
    assert!(best < 1000, "{best} ms");
}
