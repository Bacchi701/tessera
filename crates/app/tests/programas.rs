//! Programas reales de Windows abiertos a la vez: ninguno del mosaico debe quedar
//! encima de otro, salvo los que comparten hueco porque ya no caben.
#![cfg(windows)]

mod comun;

use comun::*;
use std::process::Command;
use std::time::Duration;
use tessera_app::programs;
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use windows::Win32::UI::WindowsAndMessaging::*;

const PROGRAMS: &[(&str, &[&str])] = &[
    ("notepad.exe", &[]),
    ("charmap.exe", &[]),
    ("taskmgr.exe", &[]),
    ("regedit.exe", &[]),
    ("mspaint.exe", &[]),
    ("msinfo32.exe", &[]),
    ("resmon.exe", &[]),
    ("control.exe", &[]),
    ("mmc.exe", &["eventvwr.msc"]),
    ("calc.exe", &[]),
    ("mstsc.exe", &[]),
    ("dxdiag.exe", &[]),
    ("explorer.exe", &["ms-settings:display"]),
];

fn listed() -> Vec<isize> {
    win::top_level().into_iter().filter(|h| win::in_taskbar(*h, false)).map(id).collect()
}

#[test]
fn programas_reales() {
    let t = Tessera::start(DEFAULT);
    let before = listed();
    let mut bad = vec![];
    for (exe, args) in PROGRAMS {
        let known = listed();
        if Command::new(exe).args(*args).spawn().is_err() {
            println!("{exe}: no está en este equipo");
            continue;
        }
        let start = std::time::Instant::now();
        let mut new = None;
        while new.is_none() && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(100));
            new = listed().into_iter().find(|h| !known.contains(h));
        }
        let Some(h) = new else {
            println!("{exe}: sin ventana");
            continue;
        };
        // Cada uno, junto a una ventana normal.
        std::thread::sleep(Duration::from_millis(2500));
        let w = hwnd(h);
        // Muchos vuelven a su último sitio después de abrirse, y todos se pueden
        // minimizar y recuperar: el hueco tiene que seguir siendo el suyo.
        if t.tile(h).is_some() {
            unsafe {
                let _ = SetForegroundWindow(w);
                std::thread::sleep(Duration::from_millis(400));
                let _ = SetWindowPos(w, None, 60, 90, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                std::thread::sleep(Duration::from_millis(1200));
                let _ = ShowWindowAsync(w, SW_MINIMIZE);
                std::thread::sleep(Duration::from_millis(700));
                let _ = ShowWindowAsync(w, SW_RESTORE);
                std::thread::sleep(Duration::from_millis(1200));
            }
            let (want, have) = (t.tile(h), win::visible_rect(w));
            if let (Some(a), Some(b)) = (want, have)
                && [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)].iter().any(|(a, b)| (a - b).abs() > 2)
            {
                bad.push(format!("{exe} fuera de su hueco: {a:?} {b:?}"));
            }
        }
        let (st, ex) = win::style(w);
        let real = win::visible_rect(w);
        let tile = t.tile(h);
        println!(
            "{exe}: {} {:?} estilo {:x} {:x} hueco {tile:?} real {real:?}",
            win::class(w),
            win::classify(w),
            st.0,
            ex.0
        );
        let state = t.ask("query state");
        let tiles = state["tiles"].as_array().unwrap();
        for a in tiles.iter().filter_map(|t| t["window"].as_i64()).map(|a| a as isize) {
            if a != h && t.tile(a) != tile && tile.is_some() {
                let (Some(r), Some(o)) = (real, win::visible_rect(hwnd(a))) else { continue };
                let over = r.x + 2 < o.right() && o.x + 2 < r.right() && r.y + 2 < o.bottom() && o.y + 2 < r.bottom();
                if over {
                    bad.push(format!("{exe} pisa a {}: {r:?} {o:?}", win::class(hwnd(a))));
                }
            }
        }
        capture(&format!("prog-{}", exe.trim_end_matches(".exe")));
        close(h);
        let start = std::time::Instant::now();
        while listed().contains(&h) && start.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(100));
        }
        // La pregunta de dxdiag no se deja cerrar, y se quedaría delante en las demás pruebas.
        if listed().contains(&h) && win::exe_path(w).to_lowercase().ends_with(&format!(r"\{exe}")) {
            println!("{exe}: no se cierra, se termina");
            programs::kill(win::pid(w)).unwrap();
        }
    }
    for h in listed().into_iter().filter(|h| !before.contains(h)) {
        close(h);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
