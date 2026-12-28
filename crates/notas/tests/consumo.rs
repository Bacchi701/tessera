//! Lo que gasta el bloc de notas quieto, escribiendo, recorriendo un texto, con un archivo grande y minimizado,
//! y lo que tarda en abrirse. Si está el de Windows 11, los dos, con lo mismo: el mismo texto, en ventanas
//! iguales y con el corrector de cada uno encendido, como vienen. Con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, wide};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

fn powershell(script: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn theirs() -> Vec<u32> {
    let all = powershell("Get-Process | ? Path -like '*\\Microsoft.WindowsNotepad_*' | % Id");
    all.split_whitespace().map(|n| n.parse().unwrap()).collect()
}

/// La ventana del de Windows, si ya se ve y ha abierto ese archivo.
fn their_window(name: &str) -> Option<HWND> {
    let shown = |h: &HWND| visible(win::id(*h)) && !win::is_cloaked(*h);
    let is = |h: &HWND| win::class(*h) == "Notepad" && win::title(*h).contains(name);
    win::top_level().into_iter().find(|h| is(h) && shown(h))
}

fn away() {
    for pid in theirs() {
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
    }
    until("sin el de Windows", || their_window("").is_none());
}

/// Abre ese archivo con el de Windows y espera a verlo.
fn launch(exe: &Path, file: &Path) -> (HWND, Instant) {
    away();
    let name = file.file_stem().unwrap().to_str().unwrap();
    let (exe, file) = (wide(exe.to_str().unwrap()), wide(&format!("\"{}\"", file.display())));
    let start = Instant::now();
    let done =
        unsafe { ShellExecuteW(None, w!("open"), PCWSTR(exe.as_ptr()), PCWSTR(file.as_ptr()), None, SW_SHOWNORMAL) };
    assert!(done.0 as usize > 32, "{done:?}");
    until_ms(60_000, "el de Windows", || their_window(name).is_some());
    (their_window(name).unwrap(), start)
}

/// Si se ven letras en medio de la hoja.
fn has_text(h: HWND) -> bool {
    let r = win::window_rect(h).unwrap();
    contrast(Rect::new(r.x + r.w / 20, r.y + r.h / 4, r.w / 2, r.h / 3)) > 100
}

/// Lo que pasa desde entonces hasta que se ven letras, o hasta que dejan de verse.
fn until_text(h: HWND, start: Instant, is_on: bool) -> Duration {
    while has_text(h) != is_on {
        assert!(start.elapsed() < Duration::from_secs(120), "no llega");
    }
    start.elapsed()
}

/// Seis renglones, cuatro veces más deprisa de lo que escribe nadie.
fn prose() {
    for _ in 0..6 {
        for c in "A plain sentence with one mistke in it.".chars() {
            write(&c.to_string());
            wait(25);
        }
        tap(VK_RETURN);
    }
}

/// Baja y sube por el texto con la rueda.
fn scroll(h: HWND) {
    let r = win::window_rect(h).unwrap();
    glide((r.x + r.w / 2, r.y + r.h / 2));
    for i in 0..160 {
        wheel(if i % 80 < 40 { 1.0 } else { -1.0 });
        wait(20);
    }
}

/// Elige texto con el ratón, de un lado a otro sin parar.
fn pick(h: HWND) {
    let r = win::window_rect(h).unwrap();
    for _ in 0..6 {
        glide((r.x + r.w / 5, r.y + r.h / 4));
        press(MOUSEEVENTF_LEFTDOWN);
        glide((r.x + r.w * 3 / 5, r.y + r.h * 3 / 4));
        glide((r.x + r.w / 5, r.y + r.h / 2));
        press(MOUSEEVENTF_LEFTUP);
    }
}

/// Lo que gasta cada uno haciendo lo mismo.
struct Costs {
    fresh: Cost,
    still: Cost,
    typing: Cost,
    scrolling: Cost,
    picking: Cost,
    hidden: Cost,
}

fn measure(who: &str, h: HWND, pids: &[u32]) -> Costs {
    let quiet = |secs: u64| move || wait(secs * 1000);
    let _ = unsafe { SetCursorPos(2, 2) };
    win::to_front(h);
    unsafe { MoveWindow(h, 60, 20, 900, 660, true) }.unwrap();
    wait(3000);
    let fresh = cost(pids, quiet(20));
    println!("{who}, recién abierto: {fresh}");
    wait(15_000);
    let still = cost(pids, quiet(20));
    println!("{who}, quieto: {still}");
    let typing = cost(pids, prose);
    println!("{who}, escribiendo sin parar: {typing}");
    capture(&format!("consumo-{}", who.replace(' ', "-")));
    let scrolling = cost(pids, || scroll(h));
    println!("{who}, recorriendo un texto: {scrolling}");
    let picking = cost(pids, || pick(h));
    println!("{who}, eligiendo texto: {picking}");
    let _ = unsafe { SetCursorPos(2, 2) };
    let _ = unsafe { ShowWindow(h, SW_MINIMIZE) };
    wait(35_000);
    let hidden = cost(pids, quiet(10));
    println!("{who}, minimizado: {hidden}");
    let _ = unsafe { ShowWindow(h, SW_RESTORE) };
    wait(1000);
    Costs { fresh, still, typing, scrolling, picking, hidden }
}

/// Con un archivo grande recién abierto, cuánto tarda en verse y en ir al final, que está en blanco. Y lo
/// que gasta un rato después.
fn weigh(who: &str, h: HWND, start: Instant, pids: impl Fn() -> Vec<u32>) -> (Duration, Duration, Cost) {
    let opened = until_text(h, start, true);
    win::to_front(h);
    wait(3000);
    let start = Instant::now();
    chord(&[VK_CONTROL, VK_END]);
    let ended = until_text(h, start, false);
    wait(10_000);
    let after = cost(&pids(), || wait(5000));
    println!("{who}, archivo grande: a la vista en {opened:?}, al final en {ended:?}; luego, {after}");
    (opened, ended, after)
}

#[test]
fn cumple_las_metas() {
    let _ = unsafe { SetCursorPos(2, 2) };
    let dir = std::env::temp_dir().join(format!("notas-consumo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, lines: usize| -> PathBuf {
        let line = |n| format!("Line {n} of a plain text file, with a few words and one mistke in it.\r\n");
        let text = (0..lines).map(line).collect::<String>() + &"\r\n".repeat(100);
        std::fs::write(dir.join(name), text).unwrap();
        dir.join(name)
    };
    let (text, big) = (put("texto.txt", 2000), put("grande.txt", 500_000));

    let mut best = u128::MAX;
    for _ in 0..4 {
        let start = Instant::now();
        let n = Aparte::notas(DEFAULT, Some(&text));
        best = best.min(until_text(hwnd(n.hwnd), start, true).as_millis());
        drop(n);
    }
    println!("el de Tessera, desde abrir hasta ver el texto: {best} ms");
    let n = Aparte::notas(DEFAULT, Some(&text));
    let ours = measure("el de Tessera", hwnd(n.hwnd), &[n.child.id()]);
    drop(n);
    let start = Instant::now();
    let n = Aparte::notas(DEFAULT, Some(&big));
    let heavy = weigh("el de Tessera", hwnd(n.hwnd), start, || vec![n.child.id()]);
    drop(n);

    // El que se abre así es el de la Tienda, que es el que trae Windows 11.
    let alias = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("Microsoft/WindowsApps/notepad.exe");
    if !powershell("Get-AppxPackage Microsoft.WindowsNotepad").is_empty() {
        let mut fastest = u128::MAX;
        for _ in 0..4 {
            let (h, start) = launch(&alias, &text);
            println!("el de Windows, desde abrir hasta ver su ventana: {} ms", start.elapsed().as_millis());
            fastest = fastest.min(until_text(h, start, true).as_millis());
            wait(2000);
        }
        println!("el de Windows, desde abrir hasta ver el texto: {fastest} ms");
        let (h, _) = launch(&alias, &text);
        wait(5000);
        let pids = theirs();
        println!("el de Windows tiene {} procesos", pids.len());
        let his = measure("el de Windows", h, &pids);
        let (h, start) = launch(&alias, &big);
        let load = weigh("el de Windows", h, start, theirs);
        capture("consumo-grande-windows");
        away();
        // Solo tiene sentido ofrecerlo en su lugar si gasta menos.
        assert!(ours.fresh.ram < his.fresh.ram && ours.still.ram < his.still.ram && ours.hidden.ram < his.hidden.ram);
        assert!(ours.typing.own < his.typing.own && ours.typing.ram < his.typing.ram);
        assert!(ours.scrolling.own < his.scrolling.own && ours.picking.own < his.picking.own);
        assert!(heavy.0 < load.0 && heavy.1 < load.1 && heavy.2.ram < load.2.ram);
        assert!(best < fastest, "{best} ms frente a {fastest} ms");
    }
    std::fs::remove_dir_all(&dir).unwrap();
    for (c, most) in [(&ours.still, 6.0), (&ours.hidden, 6.0), (&heavy.2, 50.0)] {
        assert!(c.own <= 0.05 && c.ram <= most, "{c:?}");
    }
    assert!(best < 1000, "{best} ms");
}
