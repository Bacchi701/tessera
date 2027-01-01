//! SONDA: lo que le cuesta a Windows componer la pantalla mientras alguien la captura.
#![cfg(windows)]

mod comun;

use comun::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tessera_app::win;
use tessera_core::config::DEFAULT;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::*;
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
            let s = match start() {
                Ok(s) => s,
                Err(e) => return println!("   no se puede: {e}"),
            };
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
            D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut made), None, None)
        };
        if made_it.is_ok() {
            break;
        }
    }
    made.ok_or_else(|| E_FAIL.into())
}

/// Como Discord y los navegadores: la captura de Windows, de la pantalla o de una ventana.
fn modern(of: Option<isize>) -> Loop {
    Loop::new(
        move || unsafe {
            let d: IDXGIDevice = device()?.cast()?;
            let d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d)?.cast()?;
            let make = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match of {
                Some(h) => make.CreateForWindow(win::hwnd(h))?,
                None => make.CreateForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY))?,
            };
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

/// La otra manera, la de la pantalla entera tal como sale.
fn copied() -> Loop {
    Loop::new(
        || unsafe {
            let d = device()?;
            let adapter = d.cast::<IDXGIDevice>()?.GetAdapter()?;
            let out: IDXGIOutput1 = adapter.EnumOutputs(0)?.cast()?;
            Ok((out.DuplicateOutput(&d)?, d))
        },
        |(copy, _)| unsafe {
            let (mut info, mut got) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            let ok = copy.AcquireNextFrame(50, &mut info, &mut got).is_ok();
            if ok {
                let _ = copy.ReleaseFrame();
            } else {
                wait(1);
            }
            ok
        },
    )
}

/// Una ventana que no para de cambiar, como un vídeo.
fn playing(h: isize) -> Loop {
    Loop::new(
        || Ok(Instant::now()),
        move |t| unsafe {
            let dc = GetDC(Some(win::hwnd(h)));
            let n = t.elapsed().as_millis() as u32;
            let b = CreateSolidBrush(COLORREF(n.wrapping_mul(2654435) & 0xFFFFFF));
            FillRect(dc, &RECT { left: 20, top: 20, right: 280, bottom: 180 }, b);
            let _ = DeleteObject(b.into());
            ReleaseDC(Some(win::hwnd(h)), dc);
            wait(16);
            true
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

/// Los cuadros que compone Windows.
fn frames() -> Loop {
    Loop::new(|| Ok(()), |_| unsafe { DwmFlush() }.is_ok())
}

fn round(what: &str, pids: &[u32], video: isize) {
    for capture in ["nada", "pantalla", "ventana", "copia"] {
        let c = match capture {
            "pantalla" => Some(modern(None)),
            "ventana" => Some(modern(Some(video))),
            "copia" => Some(copied()),
            _ => None,
        };
        wait(1200);
        for act in ["quieto", "raton", "video"] {
            let _act = match act {
                "raton" => Some(mouse()),
                "video" => Some(playing(video)),
                _ => None,
            };
            wait(300);
            let f = frames();
            let n = |l: &Loop| l.n.load(Ordering::Relaxed);
            let (a, b, start) = (n(&f), c.as_ref().map_or(0, n), Instant::now());
            let cost = cost(pids, || wait(2500));
            let s = start.elapsed().as_secs_f64();
            println!(
                "MIDE {what:<22} captura={capture:<9} {act:<7} dwm {:>6.1} %  tessera {:>5.1} %  cuadros {:>4.0}/s  capturados {:>4.0}/s",
                cost.dwm,
                cost.own,
                f64::from(n(&f) - a) / s,
                f64::from(c.as_ref().map_or(0, n) - b) / s
            );
        }
        if capture == "pantalla" {
            capture_windows();
        }
        drop(c);
        wait(500);
    }
}

/// Lo que se ve en la pantalla mientras se captura: por si Windows pone algo suyo.
fn capture_windows() {
    for h in win::top_level().into_iter().filter(|h| visible(win::id(*h)) && !win::is_cloaked(*h)).take(14) {
        let (st, ex) = win::style(h);
        println!("   {:<32} {:?} {:08x} {:08x}", win::class(h), win::window_rect(h), st.0, ex.0);
    }
}


/// Lo que apunta Windows de quién captura, y los servicios en marcha.
fn notes_of_windows() -> Vec<String> {
    let script = r"$k='SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore'
        foreach($h in 'HKCU:','HKLM:'){ Get-ChildItem ($h+'\'+$k) -Recurse -EA 0 | ? Name -match 'graphics|capture' | % { $n=$_.Name; $_.GetValueNames() | % -Begin {$n} { $n+' '+$_+' = '+(Get-ItemProperty ('Registry::'+$n)).$_ } } }
        Get-Service | ? Status -eq Running | % { 'servicio '+$_.Name }";
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).collect()
}

fn every_window() -> Vec<String> {
    let all = win::top_level().into_iter();
    all.map(|h| format!("ventana {} {} visible={} oculta={} {:?}", win::class(h), win::id(h), visible(win::id(h)), win::is_cloaked(h), win::window_rect(h))).collect()
}

fn differ(what: &str, a: &[String], b: &[String]) {
    println!("SABE {what}");
    for l in b.iter().filter(|l| !a.contains(l)) {
        println!("SABE   + {l}");
    }
    for l in a.iter().filter(|l| !b.contains(l)) {
        println!("SABE   - {l}");
    }
}

fn timing() -> String {
    use windows::Win32::Graphics::Dwm::*;
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let ok = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) };
    let t = unsafe { std::ptr::read_unaligned(&raw const t) };
    let (a, b, c, d, e, f, g) = (t.cRefresh, t.cFrame, t.cFramesLate, t.cFramesDropped, t.cFramesMissed, t.cFramesDisplayed, t.cFramesOutstanding);
    format!("{ok:?} refrescos {a} cuadros {b} tarde {c} perdidos {d} fallados {e} vistos {f} pendientes {g}")
}

fn once(what: &str) {
    let c = modern(None);
    wait(1200);
    let m = mouse();
    wait(300);
    let t0 = timing();
    let mut all: Vec<f64> = (0..3).map(|_| cost(&[], || wait(2000)).dwm).collect();
    all.sort_by(f64::total_cmp);
    let t1 = timing();
    let n = c.n.load(Ordering::Relaxed);
    println!("MIDE {what:<44} dwm {:>6.1} % {all:.1?} capturados {n}", all[1]);
    println!("TIEMPOS {t0}\nTIEMPOS {t1}");
    drop(m);
    drop(c);
    wait(500);
}

fn with_notes(what: &str, config: &str) {
    let t = Tessera::start(config);
    let notes = Aparte::notas(config, None);
    wait(3000);
    once(what);
    capture(&what.replace([' ', ','], "-"));
    drop(notes);
    drop(t);
    wait(500);
}

#[test]
fn lo_que_cuesta_capturar() {
    force_effects();
    let back = backdrop();
    println!("{:?}", playing as fn(isize) -> Loop as usize != 0);
    let _ = (copied as fn() -> Loop, frames as fn() -> Loop, round as fn(&str, &[u32], isize));
    wait(8000);
    let (a, w) = (notes_of_windows(), every_window());
    let c = modern(None);
    wait(3000);
    let (b, v) = (notes_of_windows(), every_window());
    differ("al empezar", &a, &b);
    differ("ventanas al empezar", &w, &v);
    drop(c);
    wait(3000);
    let (e, u) = (notes_of_windows(), every_window());
    differ("al acabar", &b, &e);
    differ("ventanas al acabar", &v, &u);

    let hidden = DEFAULT.replace("autohide = false", "autohide = true");
    let frosted = hidden.replace("[glass]\n", "[glass]\nstyle = \"frosted\"\n");
    let off = hidden.replace("[glass]\nenabled = true", "[glass]\nenabled = false");
    once("sin Tessera");
    with_notes("notas, sin vidrio", &off);
    with_notes("notas, esmerilado", &frosted);
    with_notes("notas, liquido", &hidden);
    unsafe { std::env::set_var("SONDA_CALMA", "1") };
    with_notes("notas, en calma", &hidden);
    unsafe { std::env::remove_var("SONDA_CALMA") };
    unsafe { std::env::set_var("SONDA_FUERA", "1") };
    with_notes("notas, fuera de la captura", &hidden);
    unsafe { std::env::remove_var("SONDA_FUERA") };

    // Cambiar de vidrio varias veces.
    let t = Tessera::start(DEFAULT);
    wait(3000);
    once("barra, liquido recien puesto");
    let style = |s: &str| {
        let text = DEFAULT.replace("[glass]\n", &format!("[glass]\nstyle = \"{s}\"\n"));
        std::fs::write(t.dir.join("tessera.toml"), text).unwrap();
        t.ask("reload");
        until(s, || t.ask("query stats")["glass_style"] == *s);
        wait(700);
    };
    for i in 1..=6 {
        style("frosted");
        if i == 1 {
            once("barra, esmerilado");
        }
        style("liquid");
        if i % 3 == 1 || i == 6 {
            once(&format!("barra, liquido tras {i} cambios"));
        }
    }
    right_click(700, 740);
    wait(600);
    once("barra con su menu");
    drop(t);
    close(back);
}
