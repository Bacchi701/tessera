//! Utilidades para arrancar el programa real y crear ventanas de prueba.
#![allow(dead_code)]

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use tessera_app::win::{self, hwnd, id};
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

pub struct Tessera {
    pub child: Child,
    pub dir: PathBuf,
}

impl Tessera {
    pub fn start(config: &str) -> Self {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let dir = std::env::temp_dir().join(format!("tessera-prueba-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tessera.toml"), config).unwrap();
        // El cliente del canal y el programa comparten estas carpetas.
        unsafe {
            std::env::set_var("TESSERA_CONFIG_DIR", &dir);
            std::env::set_var("TESSERA_STATE_DIR", &dir);
        }
        let child = Command::new(env!("CARGO_BIN_EXE_tessera")).spawn().unwrap();
        let t = Self { child, dir };
        until("arranque", || t.try_ask("query state").is_ok());
        t
    }
    pub fn try_ask(&self, line: &str) -> Result<Value, String> {
        tessera_app::ipc::request(line)
    }
    pub fn ask(&self, line: &str) -> Value {
        let v = self.try_ask(line).unwrap();
        assert!(v.get("error").is_none(), "{line}: {v}");
        v["data"].clone()
    }
    pub fn tile(&self, h: isize) -> Option<Rect> {
        let s = self.ask("query state");
        let t = s["tiles"].as_array()?.iter().find(|t| t["window"] == h)?.clone();
        let n = |k: &str| t["rect"][k].as_i64().unwrap() as i32;
        Some(Rect::new(n("x"), n("y"), n("w"), n("h")))
    }
    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("tessera.log")).unwrap_or_default()
    }
}

impl Drop for Tessera {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- estado\n{:#?}", self.try_ask("query state"));
            for h in win::top_level().into_iter().filter(|h| win::class(*h) == "PruebaTessera") {
                eprintln!("{} visible {:?} total {:?}", id(h), win::visible_rect(h), win::window_rect(h));
            }
        }
        let _ = self.try_ask("quit");
        std::thread::sleep(Duration::from_millis(500));
        let _ = self.child.kill();
        let _ = self.child.wait();
        eprintln!("--- registro\n{}", self.log());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(10), "no se cumplió: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Ventana de prueba en su propio hilo, como si fuera otro programa.
pub fn window(title: &str, popup: bool) -> isize {
    let (tx, rx) = channel();
    let title = win::wide(title);
    std::thread::spawn(move || unsafe {
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: w!("PruebaTessera"),
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            ..Default::default()
        });
        let style = if popup { WS_POPUP } else { WS_OVERLAPPEDWINDOW };
        let h = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("PruebaTessera"),
            PCWSTR(title.as_ptr()),
            style | WS_VISIBLE,
            100,
            100,
            500,
            400,
            None,
            None,
            Some(win::instance()),
            None,
        )
        .unwrap();
        let _ = SetForegroundWindow(h);
        tx.send(id(h)).unwrap();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
    rx.recv().unwrap()
}

pub fn close(h: isize) {
    let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)) }.as_bool()
}

pub fn settled(t: &Tessera, h: isize) -> bool {
    let (Some(want), Some(have)) = (t.tile(h), win::visible_rect(hwnd(h))) else { return false };
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    near(want.x, have.x) && near(want.y, have.y) && near(want.w, have.w) && near(want.h, have.h)
}
