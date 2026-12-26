//! Lo que gasta el Administrador de tareas, con la lista moviéndose. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::process::Command;
use std::time::Instant;
use tessera_app::win::hwnd;
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Milisegundos de procesador y MB propios.
fn used(pid: u32) -> (f64, f64) {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).unwrap();
        let (mut a, mut b, mut kernel, mut user) = Default::default();
        GetProcessTimes(h, &mut a, &mut b, &mut kernel, &mut user).unwrap();
        let ms = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 10_000.0;
        let mut m =
            PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        GetProcessMemoryInfo(h, &mut m as *mut _ as _, m.cb).unwrap();
        let _ = CloseHandle(h);
        (ms(kernel) + ms(user), m.PrivateWorkingSetSize as f64 / 1_048_576.0)
    }
}

#[test]
fn cumple_las_metas() {
    // Uno que gasta procesador, para que la lista cambie de orden.
    let script = "$t=Get-Date; while(((Get-Date)-$t).TotalSeconds -lt 240){ 1..20000 | % {$_*2} | Out-Null; Start-Sleep -m 300 }";
    let mut noise = Command::new("powershell").args(["-NoProfile", "-Command", script]).spawn().unwrap();
    let mut best = u128::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let t = Tareas::start(DEFAULT);
        best = best.min(start.elapsed().as_millis());
        drop(t);
    }
    let t = Tareas::start(DEFAULT);
    let pid = t.child.id();
    let _ = unsafe { SetCursorPos(2, 2) };
    let over_of = |pid: u32, secs: f64| {
        wait(3000);
        let before = used(pid).0;
        wait((secs * 1000.0) as u64);
        let (cpu, ram) = used(pid);
        ((cpu - before) / (secs * 10.0), ram)
    };
    let over = |secs: f64| over_of(pid, secs);
    let list = over(30.0);
    println!("lista: {:.2} % de un núcleo y {:.1} MB; {} filas", list.0, list.1, t.rows().len());
    // El de Windows en las mismas condiciones, con el de Tessera sin leer nada.
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    drop(Command::new("taskmgr.exe").spawn().unwrap());
    until("el de Windows", || find(WINDOWS).is_some());
    let h = find(WINDOWS).unwrap();
    let theirs = over_of(tessera_app::win::pid(hwnd(h)), 30.0);
    println!("el de Windows: {:.2} % de un núcleo y {:.1} MB", theirs.0, theirs.1);
    gone(WINDOWS);
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_RESTORE) };
    until("de vuelta", || {
        tessera_app::win::to_front(hwnd(t.hwnd));
        front() == t.hwnd
    });
    chord(&[VK_CONTROL, VK_2]);
    until("rendimiento", || t.view()["page"] == "performance");
    let meters = over(30.0);
    println!("rendimiento: {:.2} % y {:.1} MB", meters.0, meters.1);
    chord(&[VK_CONTROL, VK_1]);
    let count = || t.view()["count"].as_u64().unwrap();
    let _ = unsafe { ShowWindow(hwnd(t.hwnd), SW_MINIMIZE) };
    // La lectura que estuviera a medias.
    wait(2000);
    let before = count();
    let away = over(20.0);
    println!("minimizado: {:.2} % y {:.1} MB; {} lecturas", away.0, away.1, count() - before);
    println!("desde abrir hasta la segunda lectura: {best} ms");
    let read = count() - before;
    let _ = noise.kill();
    let _ = noise.wait();
    assert_eq!(read, 0, "lee aunque no se vea");
    // Solo tiene sentido que ocupe su lugar si gasta menos.
    assert!(list.0 < theirs.0 && list.1 < theirs.1, "{list:?} frente a {theirs:?}");
    assert!(list.1 < 20.0 && meters.1 < 25.0, "{list:?} {meters:?}");
    assert!(list.0 < 3.0 && meters.0 < 5.0 && away.0 < 0.1, "{list:?} {meters:?} {away:?}");
    assert!(best < 1000, "{best} ms");
}
