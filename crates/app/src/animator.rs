//! Hilo que mueve ventanas al ritmo del compositor. Sin animaciones pendientes
//! está dormido en un canal y no consume nada.

use crate::stage::Curtain;
use crate::{helper, win};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tessera_core::anim::{Easing, Slide};
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, s, w};

#[derive(Default)]
pub struct Batch {
    /// Lo que tiene que verse antes de empezar, para que tape lo que cambia.
    pub after: Vec<Curtain>,
    /// Rectángulos de ventana completos, con los bordes invisibles incluidos.
    pub moves: Vec<(isize, Rect)>,
    /// `None` coloca de inmediato.
    pub animate: Option<(u32, Easing)>,
    /// Se muestran ya colocadas y solo después se ocultan las otras, para que al
    /// cambiar de escritorio no se vea el fondo un instante.
    pub show: Vec<isize>,
    pub hide: Vec<isize>,
}

pub enum Msg {
    Place(Batch),
    Forget(isize),
}

/// Medidas que publica `tesserac query stats`.
#[derive(Default)]
pub struct Stats {
    pub frames: AtomicU64,
    pub last_interval_us: AtomicU32,
    pub animations: AtomicU64,
}

pub static STATS: Stats =
    Stats { frames: AtomicU64::new(0), last_interval_us: AtomicU32::new(0), animations: AtomicU64::new(0) };

pub fn spawn(notify: isize) -> (Sender<Msg>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = std::thread::Builder::new()
        .name("animador".into())
        .stack_size(256 * 1024)
        .spawn(move || run(rx, notify))
        .expect("no se pudo crear el hilo de animación");
    (tx, thread)
}

type WaitClock = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
type BoostClock = unsafe extern "system" fn(BOOL) -> HRESULT;

/// Espera al siguiente cuadro del compositor. En Windows 11 sigue la frecuencia
/// real del monitor, también con refresco variable.
pub struct Clock {
    wait: Option<WaitClock>,
    boost: Option<BoostClock>,
}

impl Clock {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        // SAFETY: las firmas coinciden con dcomp.h.
        unsafe {
            Self {
                wait: win::optional(w!("dcomp.dll"), s!("DCompositionWaitForCompositorClock")),
                boost: win::optional(w!("dcomp.dll"), s!("DCompositionBoostCompositorClock")),
            }
        }
    }
    pub fn boost(&self, on: bool) {
        if let Some(f) = self.boost {
            let _ = unsafe { f(on.into()) };
        }
    }
    pub fn tick(&self) {
        let start = Instant::now();
        let ok = match self.wait {
            // Sin manejadores, WAIT_OBJECT_0 indica que llegó el cuadro.
            Some(f) => unsafe { f(0, std::ptr::null(), 100) == 0 },
            None => false,
        };
        if !ok {
            let _ = unsafe { DwmFlush() };
        }
        // Con la pantalla apagada las esperas pueden volver al instante; esto
        // impide que el hilo gire en vacío.
        if start.elapsed() < Duration::from_micros(300) {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

fn run(rx: Receiver<Msg>, notify: isize) {
    use windows::Win32::System::Threading::*;
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    let clock = Clock::new();
    let epoch = Instant::now();
    let now = || epoch.elapsed().as_secs_f64() * 1000.0;
    let mut slides: HashMap<isize, Slide> = HashMap::new();
    loop {
        if slides.is_empty() {
            match rx.recv() {
                Ok(m) => accept(m, &mut slides, now(), notify),
                Err(_) => return,
            }
            if slides.is_empty() {
                continue;
            }
            clock.boost(true);
        }
        let mut previous = None;
        while !slides.is_empty() {
            loop {
                match rx.try_recv() {
                    Ok(m) => accept(m, &mut slides, now(), notify),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        // Se cierra el programa: todo a su sitio definitivo.
                        slides.iter().for_each(|(h, s)| {
                            let _ = shift(*h, s.to.x, s.to.y);
                        });
                        return;
                    }
                }
            }
            clock.tick();
            let t = now();
            slides.retain(|h, s| {
                let ((x, y), done) = s.at(t);
                shift(*h, x, y) && !done
            });
            STATS.frames.fetch_add(1, Relaxed);
            let at = Instant::now();
            if let Some(p) = previous.replace(at) {
                STATS.last_interval_us.store(at.duration_since(p).as_micros() as u32, Relaxed);
            }
        }
        clock.boost(false);
    }
}

const QUIET: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOZORDER.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0);

fn shift(h: isize, x: i32, y: i32) -> bool {
    unsafe { SetWindowPos(win::hwnd(h), None, x, y, 0, 0, QUIET | SWP_NOSIZE) }.is_ok()
}

fn accept(msg: Msg, slides: &mut HashMap<isize, Slide>, now: f64, notify: isize) {
    let batch = match msg {
        Msg::Place(b) => b,
        Msg::Forget(h) => {
            slides.remove(&h);
            return;
        }
    };
    batch.after.into_iter().for_each(Curtain::wait);
    // Hace falta el ayudante y no está: que lo llame quien puede.
    let denied = |h: isize| {
        let _ = unsafe { PostMessageW(Some(win::hwnd(notify)), crate::app::WM_DENIED, WPARAM(h as usize), LPARAM(0)) };
    };
    for (h, to) in batch.moves {
        let Some(cur) = win::window_rect(win::hwnd(h)) else {
            slides.remove(&h);
            continue;
        };
        if slides.get(&h).is_some_and(|s| s.to == to) || (cur == to && !slides.contains_key(&h)) {
            continue;
        }
        let animate = batch.animate.filter(|_| !batch.show.contains(&h));
        let far = (cur.x, cur.y) != (to.x, to.y);
        let (x, y) = if animate.is_some() { (cur.x, cur.y) } else { (to.x, to.y) };
        let placed = unsafe { SetWindowPos(win::hwnd(h), None, x, y, to.w, to.h, QUIET) };
        if let Err(e) = placed {
            slides.remove(&h);
            // Ventana de un programa elevado: Windows solo deja moverla al ayudante.
            if e.code() == E_ACCESSDENIED && !helper::place(h, to) {
                denied(h);
            }
            continue;
        }
        match animate {
            Some((ms, easing)) if far => {
                STATS.animations.fetch_add(1, Relaxed);
                slides.insert(h, Slide { from: (cur.x, cur.y), to, start_ms: now, duration_ms: ms as f64, easing });
            }
            _ => drop(slides.remove(&h)),
        }
    }
    for h in batch.show {
        if !helper::show(h, SW_SHOWNA) {
            denied(h);
        }
    }
    for h in batch.hide {
        slides.remove(&h);
        if !helper::show(h, SW_HIDE) {
            denied(h);
        }
    }
}
