//! Lo que gasta el Administrador de tareas, con la lista moviéndose, y lo que le hace trabajar
//! a Windows al componer su ventana. Con `--release`, y con `--nocapture` para que haya vidrio.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::process::Command;
use std::time::Instant;
use tessera_app::win::hwnd;
use tessera_core::config::DEFAULT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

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

#[test]
fn cumple_las_metas() {
    force_effects();
    backdrop();
    // Uno que gasta procesador, para que la lista cambie de orden.
    let script = "$t=Get-Date; while(((Get-Date)-$t).TotalSeconds -lt 420){ 1..20000 | % {$_*2} | Out-Null; Start-Sleep -m 300 }";
    let mut noise = Command::new("powershell").args(["-NoProfile", "-Command", script]).spawn().unwrap();
    let (mut first, mut second) = (u128::MAX, u128::MAX);
    for _ in 0..5 {
        let start = Instant::now();
        let t = Aparte::tareas(DEFAULT);
        let after = |readings| {
            t.when("lecturas", |v| v["count"].as_u64() >= Some(readings));
            start.elapsed().as_millis()
        };
        (first, second) = (first.min(after(1)), second.min(after(2)));
        let spent = cpu_ms(t.child.id());
        println!("al abrirse, hasta la primera cifra, {spent:.0} ms de procesador");
    }
    let t = Tareas::start(DEFAULT);
    let pid = t.child.id();
    let _ = unsafe { SetCursorPos(2, 2) };
    let dwm = compositor();
    let over_of = |pid: u32, secs: f64| {
        wait(3000);
        let before = [pid, dwm].map(cpu_ms);
        wait((secs * 1000.0) as u64);
        let spent = |pid, before| (cpu_ms(pid) - before) / (secs * 10.0);
        Cost { own: spent(pid, before[0]), dwm: spent(dwm, before[1]), ram: memory(pid) }
    };
    let over = |secs: f64| over_of(pid, secs);
    let list = over(30.0);
    println!("lista de {} filas, vidrio {}: {list}", t.rows().len(), t.view()["glass"]);
    // El de Windows en las mismas condiciones, con el de Tessera sin leer nada.
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    drop(Command::new("taskmgr.exe").spawn().unwrap());
    until("el de Windows", || find(WINDOWS).is_some());
    let h = find(WINDOWS).unwrap();
    let theirs = over_of(tessera_app::win::pid(hwnd(h)), 30.0);
    println!("el de Windows: {theirs}");
    gone(WINDOWS);
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_RESTORE) };
    until("de vuelta", || {
        tessera_app::win::to_front(hwnd(t.hwnd));
        front() == t.hwnd
    });
    chord(&[VK_CONTROL, VK_2]);
    until("rendimiento", || t.view()["page"] == "performance");
    let meters = over(30.0);
    println!("rendimiento: {meters}");
    // Las demás listas, que se rehacen mientras se miran.
    let pages = [(VK_5, "users"), (VK_6, "details"), (VK_7, "services")].map(|(key, name)| {
        chord(&[VK_CONTROL, key]);
        until(name, || t.view()["page"] == name && !t.rows().is_empty());
        let cost = over(20.0);
        println!("{name}, {} filas: {cost}", t.rows().len());
        (name, cost)
    });
    chord(&[VK_CONTROL, VK_1]);
    let count = || t.view()["count"].as_u64().unwrap();
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    // La lectura que estuviera a medias.
    wait(2000);
    let before = count();
    let away = over(20.0);
    println!("minimizado, {} lecturas: {away}", count() - before);
    println!("desde abrir hasta la lista, {first} ms; hasta la primera cifra, {second} ms");
    let read = count() - before;
    drop(t);
    // Con todas las columnas puestas, que es lo más que llega a mirar.
    let every =
        r#"{"own":{"columns":["state","maker","pid","file","line","cpu","memory","disk","network","gpu","engine"]}}"#;
    let start = Instant::now();
    let t = Tareas::start_after(DEFAULT, every);
    let third = start.elapsed().as_millis();
    let every = over_of(t.child.id(), 30.0);
    println!("con todas las columnas, {every}; hasta la primera cifra, {third} ms");
    let _ = noise.kill();
    let _ = noise.wait();
    assert_eq!(read, 0, "lee aunque no se vea");
    // Solo tiene sentido que ocupe su lugar si gasta menos, contando lo que hace trabajar a
    // Windows su vidrio.
    let all = |c: &Cost| c.own + c.dwm;
    assert!(all(&list) < all(&theirs) && list.ram < theirs.ram, "{list:?} frente a {theirs:?}");
    assert!(list.ram < 12.0 && meters.ram < 15.0, "{list:?} {meters:?}");
    assert!(list.own < 3.0 && meters.own < 5.0 && away.own < 0.1, "{list:?} {meters:?} {away:?}");
    assert!(all(&every) < all(&theirs) && every.own < 3.0 && every.ram < 20.0, "{every:?} frente a {theirs:?}");
    // Ninguna gasta más que la lista de siempre del de Windows.
    for (name, c) in &pages {
        assert!(all(c) < all(&theirs) && c.own < 3.0 && c.ram < 15.0, "{name}: {c:?} frente a {theirs:?}");
    }
    // La cifra espera a que lo que cuesta abrirlo ya no cuente.
    assert!(first < 500 && second < 1500 && third < 1500, "{first} ms, {second} ms, {third} ms");
}
