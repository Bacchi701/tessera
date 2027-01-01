//! Mientras alguien captura la pantalla, como al compartirla, Windows la dibuja otra vez entera para él en cuanto se
//! mueve el ratón. El vidrio se queda fuera de esa copia, que es lo que costaba, y en la pantalla sigue siendo el de
//! siempre. Lo que se mueve al lado, como la vista previa de la llamada, no obliga a rehacerlo.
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

/// Por ciento de un núcleo que se lleva Windows al componer la pantalla mientras se mueve el ratón.
fn composing(what: &str) -> f64 {
    let _mouse = mouse();
    wait(300);
    let mut all: Vec<f64> = (0..3).map(|_| cost(&[], || wait(2000)).dwm).collect();
    all.sort_by(f64::total_cmp);
    println!("{what}: {all:.1?} % de un núcleo");
    all[1]
}

/// Una ventana que se pinta 30 veces por segundo, como la vista previa de una llamada.
fn lively(h: isize) -> Loop {
    Loop::new(
        || Ok(Instant::now()),
        move |t| unsafe {
            let (w, n) = (win::hwnd(h), t.elapsed().as_millis() as u32 / 33);
            let (dc, brush) = (GetDC(Some(w)), CreateSolidBrush(COLORREF(0x202020 + n * 37 % 200 * 0x010101)));
            FillRect(dc, &RECT { left: 0, top: 0, right: 400, bottom: 400 }, brush);
            let _ = DeleteObject(brush.into());
            ReleaseDC(Some(w), dc);
            wait(33);
            true
        },
    )
}

#[test]
fn compartir_la_pantalla_no_paga_el_vidrio() {
    force_effects();
    let back = backdrop();
    let below = open("detrás", Shape { style: WS_POPUP, color: 0x1010E0, ..NORMAL });
    put(below, 300, 120, 640, 480);
    // Pegada a la ventana propia, sin llegar a quedar detrás: el vidrio líquido recoge también lo que tiene al lado.
    let beside = open("al lado", Shape { style: WS_POPUP, color: 0x404040, ..NORMAL });
    put(beside, 20, 200, 320, 300);
    let moving = lively(beside);
    let off = DEFAULT.replace("[glass]\nenabled = true", "[glass]\nenabled = false");
    assert!(off != DEFAULT);

    // Una ventana propia, sola. Así de caro sería sin vidrio.
    let plain = {
        let notes = Aparte::notas(&off, None);
        put(notes.hwnd, 340, 160, 560, 400);
        wait(1500);
        let alone = composing("sin vidrio");
        let _shared = share();
        wait(2000);
        (alone, composing("compartiendo, sin vidrio"))
    };
    let notes = Aparte::notas(DEFAULT, None);
    put(notes.hwnd, 340, 160, 560, 400);
    let inside = (620, 400);
    until("el vidrio deja ver lo de detrás", || red(inside) > 60);
    // El líquido, y no el desenfoque de Windows, que también deja ver el rojo.
    let is_liquid = || notes.view()["glass"] == "Liquid" && notes.view()["calm"] == false;
    assert!(is_liquid() && notes.view()["shared"] == false);
    wait(1500);
    let alone = composing("con vidrio");
    // Cuando también enseñaba lo de al lado, más de veinte veces más.
    assert!(alone < 3.0 * plain.0 + 3.0, "con vidrio {alone:.1} %, sin él {:.1} %", plain.0);

    let shared = share();
    notes.when("sabe que se comparte", |v| v["shared"] == true);
    until("no sale en la captura, y en su lugar hay un fondo liso", || red(inside).abs() < 30);
    wait(1000);
    capture("compartiendo");
    let glass = composing("compartiendo, con vidrio");
    assert!(shared.n.load(Ordering::Relaxed) > 50, "no se ha capturado nada");
    // Cuando también se dibujaba el vidrio, más del doble.
    assert!(glass < 1.6 * plain.1, "compartiendo, con vidrio {glass:.1} %, sin él {:.1} %", plain.1);
    assert!(is_liquid(), "al que comparte se le ha cambiado el vidrio");
    // Si se mueve, su fondo va con ella.
    put(notes.hwnd, 360, 190, 560, 400);
    wait(500);
    // Hasta aquí no llegaba. Windows cuenta como de la ventana siete píxeles de más por cada lado.
    assert!(red((420, 560)).abs() < 30, "el fondo no la ha seguido");

    drop(moving);
    drop(shared);
    notes.when("sabe que ya no se comparte", |v| v["shared"] == false);
    until("vuelve a salir el vidrio", || red(inside) > 60);
    assert!(is_liquid(), "no ha vuelto el de siempre");
    drop(notes);
    close(beside);

    // La barra y sus paneles, sin más permisos que los de un programa corriente.
    put(below, 300, 300, 640, 468);
    let t = Tessera::start_limited(DEFAULT);
    // Alrededor de la flecha, que es lo primero de la derecha de la barra y queda encima de lo rojo.
    let on_bar = || t.button("Panel(Tray)").map_or(0, |b| red(b.center()));
    until("la barra deja ver lo de detrás", || on_bar() > 40);
    let shared = share();
    until("la barra sabe que se comparte", || t.ask("query stats")["shared"] == true);
    until("la barra no sale en la captura", || on_bar().abs() < 30);
    t.ask("toggle controls");
    until("panel", || !t.ask("query state")["panel"].is_null());
    wait(1000);
    capture("compartiendo-barra");
    drop(shared);
    until("la barra sabe que ya no se comparte", || t.ask("query stats")["shared"] == false);
    until("la barra vuelve a dejar ver", || on_bar() > 40);
    t.ask("toggle controls");
    drop(t);
    close(below);
    close(back);
}
