//! Mientras alguien captura la pantalla, como al compartirla, Windows la dibuja otra vez entera para él en cuanto se
//! mueve el ratón. El vidrio se queda fuera de esa copia, que es lo que costaba, y vuelve al acabar.
//! Sin tarjeta gráfica solo hay vidrio con `--nocapture`: ver `force_effects`.
#![cfg(windows)]

mod comun;

use comun::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, factory};

/// Algo que se repite en otro hilo hasta que se suelta, y cuántas veces ha dado fruto.
struct Loop {
    on: Arc<AtomicBool>,
    n: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Loop {
    fn new<S>(start: impl FnOnce() -> Result<S> + Send + 'static, step: impl Fn(&S) -> bool + Send + 'static) -> Self {
        let (on, n) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU32::new(0)));
        let (a, b) = (on.clone(), n.clone());
        let thread = std::thread::spawn(move || {
            let s = start().unwrap();
            while a.load(Ordering::Relaxed) {
                if step(&s) {
                    b.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        Self { on, n, thread: Some(thread) }
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        self.on.store(false, Ordering::Relaxed);
        let _ = self.thread.take().unwrap().join();
    }
}

fn device() -> Result<ID3D11Device> {
    let mut made = None;
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        let made_it = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&mut made),
                None,
                None,
            )
        };
        if made_it.is_ok() {
            break;
        }
    }
    made.ok_or_else(|| E_FAIL.into())
}

/// La captura de Windows de la pantalla entera, que es la que usan los navegadores y los programas de llamadas.
fn share() -> Loop {
    Loop::new(
        || unsafe {
            let d: IDXGIDevice = device()?.cast()?;
            let d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d)?.cast()?;
            let make = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let screen = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let item: GraphicsCaptureItem = make.CreateForMonitor(screen)?;
            let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d, format, 2, item.Size()?)?;
            let session = pool.CreateCaptureSession(&item)?;
            session.StartCapture()?;
            Ok((pool, session, item))
        },
        |(pool, _, _)| {
            let got = pool.TryGetNextFrame().map(|f| f.Close()).is_ok();
            wait(2);
            got
        },
    )
}

/// El ratón dando vueltas por el medio, a unas 500 veces por segundo.
fn mouse() -> Loop {
    Loop::new(
        || Ok(Instant::now()),
        |t| {
            let a = t.elapsed().as_secs_f64() * 6.0;
            unsafe { SetCursorPos(512 + (150.0 * a.cos()) as i32, 380 + (100.0 * a.sin()) as i32) }.unwrap();
            wait(2);
            true
        },
    )
}

/// Lo roja que se ve una zona, en cuatro puntos alrededor de este: lo que tiene de rojo más que de azul.
fn red(at: (i32, i32)) -> i32 {
    let around = [(-14, -16), (14, -16), (-14, 16), (14, 16)].map(|(x, y)| (at.0 + x, at.1 + y));
    let all = pixels(&around);
    all.iter().map(|c| (c >> 16 & 0xFF) as i32 - (c & 0xFF) as i32).sum::<i32>() / all.len() as i32
}

fn put(h: isize, x: i32, y: i32, w: i32, high: i32) {
    unsafe { SetWindowPos(win::hwnd(h), None, x, y, w, high, SWP_NOACTIVATE | SWP_NOZORDER) }.unwrap();
}

/// Por ciento de un núcleo que se lleva Windows al componer la pantalla, mientras se comparte y se mueve el ratón.
fn composing(what: &str) -> f64 {
    let _mouse = mouse();
    wait(300);
    let mut all: Vec<f64> = (0..3).map(|_| cost(&[], || wait(2000)).dwm).collect();
    all.sort_by(f64::total_cmp);
    println!("compartiendo, {what}: {all:.1?} % de un núcleo");
    all[1]
}

/// Algo que se pinta 30 veces por segundo, como la vista previa de una llamada.
fn lively(h: isize) -> Loop {
    Loop::new(
        move || Ok((h, Instant::now())),
        |(h, t)| unsafe {
            let w = win::hwnd(*h);
            let n = (t.elapsed().as_millis() / 33) as u32;
            let dc = GetDC(Some(w));
            let b = CreateSolidBrush(COLORREF(0x20_20_20 + (n * 37 % 200) * 0x01_01_01));
            FillRect(dc, &RECT { left: 0, top: 0, right: 420, bottom: 300 }, b);
            let _ = DeleteObject(b.into());
            ReleaseDC(Some(w), dc);
            wait(33);
            true
        },
    )
}

fn score(what: &str, shared: Option<&Loop>) {
    let _mouse = mouse();
    wait(300);
    let n = || shared.map_or(0, |s| s.n.load(Ordering::Relaxed));
    let mut all: Vec<(f64, u32)> = (0..4)
        .map(|_| {
            let a = n();
            let c = cost(&[], || wait(2000)).dwm;
            (c, (n() - a) / 2)
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("SONDA {what}: {:?}", all.iter().map(|(c, f)| format!("{c:.1}%/{f}")).collect::<Vec<_>>());
}

#[test]
fn sonda() {
    force_effects();
    let back = backdrop();
    let moving = open("viva", Shape { style: WS_POPUP, color: 0x404040, ..NORMAL });
    let off = DEFAULT.replace("[glass]\nenabled = true", "[glass]\nenabled = false");
    let frosted = DEFAULT.replace("[glass]\n", "[glass]\nstyle = \"frosted\"\n");
    assert!(off != DEFAULT && frosted != DEFAULT);
    for share_it in [std::env::var("SONDA_PARTE").is_ok()] {
        for (name, config) in [
            ("nada", None),
            ("sin vidrio", Some(&off)),
            ("liquido", Some(&DEFAULT.to_string())),
            ("esmerilado", Some(&frosted)),
        ] {
            let notes = config.map(|c| {
                let n = Aparte::notas(c, None);
                put(n.hwnd, 400, 200, 560, 400);
                n
            });
            wait(1500);
            let shared = share_it.then(share);
            wait(2000);
            for (scene, at, live) in
                [("quieto", (20, 100), false), ("viva al lado", (20, 100), true), ("viva detras", (420, 240), true)]
            {
                put(moving, at.0, at.1, if at.0 == 20 { 370 } else { 420 }, 300);
                let _live = live.then(|| lively(moving));
                wait(1500);
                score(
                    &format!("{} {name} {scene}", if share_it { "compartiendo" } else { "sin compartir" }),
                    shared.as_ref(),
                );
                if share_it && config.is_some() && name == "liquido" {
                    capture(&format!("s-{}", scene.replace(' ', "-")));
                }
            }
            drop(shared);
            drop(notes);
            wait(1500);
        }
    }
    close(moving);
    close(back);
}
