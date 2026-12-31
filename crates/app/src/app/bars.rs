//! La barra y los widgets: dónde van, cuándo se ven, cómo se ponen al día y cómo se
//! esconde sola la barra que lo tenga pedido.

use super::{App, T_CLOCK, T_SAMPLE, T_TUCK, WM_APPBAR, WM_PROGRAM};
use crate::surface::{Renderer, Surface};
use crate::win::{self, Screen, id};
use crate::{notify, programs, sample};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::anim::Track;
use tessera_core::command::{Command, Panel};
use tessera_core::config::{self, Edge, Layer, Screens, Settings};
use tessera_core::geom::Rect;
use tessera_core::live::{Live, WsInfo};
use tessera_core::template::Source;
use tessera_core::ui::{self, Color, Island, RectF, Scene};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que tarda la barra en asomar y en esconderse, en segundos.
const APPEAR: f32 = 0.26;
const TUCK: f32 = 0.22;
/// Lo que espera para esconderse desde que nadie la usa, en milisegundos.
pub(super) const PATIENCE: u32 = 420;
/// Lo que se queda a la vista recién puesta, para que se sepa dónde está.
const HELLO: u32 = 1500;
/// Alto de la franja del borde que la hace asomar, en píxeles.
const STRIP: i32 = 2;

#[derive(Clone, Copy)]
pub(super) enum What {
    Bar(usize),
    Widget(usize),
}

pub(super) struct Placed {
    pub what: What,
    pub surface: Surface,
    /// Espacio que ocupa la barra, en píxeles.
    pub bar: Rect,
    pub appbar: bool,
    /// Programas y escritorios a medio aparecer, irse o cambiar.
    pub live: Live,
    tuck: Option<Tuck>,
}

/// Lo que tiene de más una barra que se esconde sola.
struct Tuck {
    /// Franja invisible en el borde de la pantalla que la hace asomar.
    strip: Surface,
    /// Cuánto asoma, de 0 a 1.
    out: Track,
    settled: bool,
    /// Se ve algo de ella.
    seen: bool,
    /// Hacia dónde se va y cuánto, en píxeles.
    travel: i32,
}

impl Tuck {
    fn new(r: &Renderer, s: &Screen, others: &[Screen], bar: Rect, edge: Edge) -> windows::core::Result<Self> {
        let top = edge == Edge::Top;
        let mut strip = Surface::new(s.id, s.scale, true)?;
        let mut scene = Scene::default();
        scene.solid(RectF::new(0.0, 0.0, bar.w as f32, STRIP as f32));
        let y = if top { bar.y } else { bar.bottom() - STRIP };
        strip.present(r, Rect::new(bar.x, y, bar.w, STRIP), scene, 0.0)?;
        // Con otra pantalla detrás del borde se vería pasar por ella: apenas se mueve.
        let (cx, _) = s.full.center();
        let beyond = if top { s.full.y - 1 } else { s.full.bottom() };
        let far = if others.iter().any(|o| o.full.contains(cx, beyond)) { bar.h / 4 } else { bar.h };
        let travel = if top { -far } else { far };
        Ok(Self { strip, out: Track::new(1.0), settled: true, seen: true, travel })
    }
}

impl Placed {
    /// Escondida del todo: no hace falta dibujarla.
    pub fn hidden(&self) -> bool {
        self.tuck.as_ref().is_some_and(|t| !t.seen)
    }

    /// Se ve por encima de las ventanas, en el sitio que ellas usan.
    pub fn over_windows(&self, s: &Settings) -> bool {
        match self.what {
            What::Bar(_) => self.tuck.is_some(),
            What::Widget(i) => s.widgets.get(i).is_some_and(|w| w.layer == Layer::Top),
        }
    }

    pub fn busy(&self) -> bool {
        self.live.busy() || self.surface.busy() || self.tuck.as_ref().is_some_and(|t| !t.settled)
    }
}

impl App {
    pub(super) fn refresh_screens(&mut self, force: bool) {
        let found = win::screens();
        if found.is_empty() {
            return;
        }
        let key = |s: &[Screen]| s.iter().map(|s| (s.id, s.full, s.scale.to_bits(), s.primary)).collect::<Vec<_>>();
        let rebuild = force || key(&found) != key(&self.screens);
        let moved = rebuild || found != self.screens;
        self.screens = found;
        if moved {
            self.drop_overview();
        }
        // Un panel no sobrevive a su pantalla.
        let on = self.panel.as_ref().map(|p| p.surface.monitor);
        if on.is_some_and(|on| self.screens.iter().all(|s| s.id != on)) {
            self.close_panel(false);
        }
        if rebuild {
            self.shadows.clear();
            self.retile_tries = 0;
            self.build_surfaces();
            // Registrar la barra cambia el área de trabajo.
            self.screens = win::screens();
        }
        if !moved {
            return;
        }
        let areas: Vec<_> = self.screens.iter().map(|s| (s.id, self.area(s), s.scale)).collect();
        self.wm.set_monitors(&areas);
        self.arrange(false);
    }

    /// Donde caben las ventanas: el área de Windows menos nuestras barras, por si el
    /// Explorador no atendió la reserva de espacio.
    fn area(&self, s: &Screen) -> Rect {
        self.free_of(s, |p| p.tuck.is_none())
    }

    /// Donde caben los paneles y los menús, que no tapan ninguna barra.
    pub(super) fn panel_area(&self, s: &Screen) -> Rect {
        self.free_of(s, |_| true)
    }

    fn free_of(&self, s: &Screen, counts: impl Fn(&Placed) -> bool) -> Rect {
        let (mut top, mut bottom) = (s.work.y, s.work.bottom());
        for p in self.placed.iter().filter(|p| p.surface.monitor == s.id && counts(p)) {
            if let What::Bar(i) = p.what {
                match self.settings.bars[i].edge {
                    Edge::Top => top = top.max(p.bar.bottom()),
                    Edge::Bottom => bottom = bottom.min(p.bar.y),
                }
            }
        }
        Rect::new(s.work.x, top, s.work.w, (bottom - top).max(1))
    }

    pub(super) fn clear_surfaces(&mut self) {
        self.cancel_carry();
        for p in self.placed.drain(..) {
            if p.appbar {
                let mut d = appbar(p.surface.hwnd);
                unsafe { SHAppBarMessage(ABM_REMOVE, &mut d) };
            }
        }
    }

    fn build_surfaces(&mut self) {
        self.clear_surfaces();
        let on = |s: &Screen, which: Screens| which == Screens::All || s.primary;
        for s in self.screens.clone() {
            for (i, b) in self.settings.bars.iter().enumerate().filter(|(_, b)| self.bars_on && on(&s, b.screens)) {
                let Ok(surface) = Surface::new(s.id, s.scale * b.scale, true) else { continue };
                let (bar, appbar) = reserve(&surface, &s, b);
                if s.primary {
                    notify::place(bar);
                }
                let tuck =
                    if b.autohide { Tuck::new(&self.renderer, &s, &self.screens, bar, b.edge).ok() } else { None };
                self.placed.push(Placed { what: What::Bar(i), surface, bar, appbar, live: Live::default(), tuck });
            }
            for (i, w) in self.settings.widgets.iter().enumerate().filter(|(_, w)| self.widgets_on && on(&s, w.screens))
            {
                let Ok(surface) = Surface::new(s.id, s.scale, w.layer == Layer::Top) else { continue };
                if w.layer == Layer::Desktop {
                    surface.stack(HWND_BOTTOM);
                }
                let live = Live::default();
                self.placed.push(Placed {
                    what: What::Widget(i),
                    surface,
                    bar: s.work,
                    appbar: false,
                    live,
                    tuck: None,
                });
            }
        }
        self.dress();
        self.sample();
        self.paint();
        self.flush();
        self.update_visibility();
        self.schedule();
        self.tuck_soon(HELLO);
    }

    /// Da a la barra y a los widgets el aspecto actual.
    pub(super) fn dress(&mut self) {
        for p in &mut self.placed {
            p.surface.hover = self.look.hover();
            p.surface.glass = self.glazier.glass.clone();
            if let What::Bar(i) = p.what {
                p.surface.reach = self.settings.bars.get(i).map(|b| b.margin + b.padding);
            }
        }
    }

    /// Un color del tema puesto como fondo: sobre vidrio, solo lo tiñe.
    fn island(&self, color: Color, radius: f32, padding: f32, cover: f32) -> Island {
        let glass = self.glazier.glass.as_ref().map(|_| self.look.text);
        let tint = self.glazier.glass.as_ref().map(|g| (g.style.kind.tint(cover) * 255.0) as u8);
        let a = tint.map_or(color.a, |t| color.a.min(t));
        Island { color: Color { a, ..color }, radius, padding, glass }
    }

    pub(super) fn update_visibility(&mut self) {
        let covered = self.fullscreen.map(|h| win::monitor_of(win::hwnd(h)));
        for p in &mut self.placed {
            // La barra de Windows sale en el borde de abajo.
            let below = matches!(p.what, What::Bar(i) if self.settings.bars[i].edge == Edge::Bottom);
            let free = Some(p.surface.monitor) != covered && !(below && self.peeking);
            let hidden = p.hidden();
            p.surface.show(free && !hidden);
            if let Some(t) = &mut p.tuck {
                t.strip.show(free && hidden);
            }
        }
    }

    // ----------------------------------------------------- esconderse y asomar

    /// Hace asomar la barra que se esconde en una pantalla.
    pub(super) fn reveal(&mut self, monitor: isize) {
        let (now, seconds) = (self.now(), if self.pace() > 0.0 { APPEAR } else { 0.0 });
        let watched = self.watched();
        let (mut some, mut woke) = (false, false);
        for p in self.placed.iter_mut().filter(|p| p.surface.monitor == monitor) {
            let Some(t) = p.tuck.as_mut().filter(|t| t.out.goal() < 1.0) else { continue };
            t.out.go(1.0, now, seconds);
            t.settled = false;
            some = true;
            if !std::mem::replace(&mut t.seen, true) {
                woke = true;
                p.surface.stack(HWND_TOPMOST);
            }
        }
        if woke {
            self.glance();
            // Mientras no se veía tampoco se ponía al día.
            if !watched {
                self.sampler.forget();
            }
            self.sample();
            self.schedule();
            self.paint();
            self.update_visibility();
        }
        if some {
            self.tuck_soon(2 * PATIENCE);
        }
    }

    /// Mira dentro de un momento si alguna barra tiene que esconderse.
    pub(super) fn tuck_soon(&self, ms: u32) {
        if self.placed.iter().any(|p| p.tuck.as_ref().is_some_and(|t| t.out.goal() > 0.0)) {
            self.timer(T_TUCK, ms);
        }
    }

    /// Esconde las barras que ya no usa nadie.
    pub(super) fn tuck_bars(&mut self) {
        self.stop_timer(T_TUCK);
        let (x, y) = win::pointer();
        let (now, seconds) = (self.now(), if self.pace() > 0.0 { TUCK } else { 0.0 });
        let busy = [self.panel_on(), self.menu_on(), self.preview_on()];
        let carrying = self.carrying();
        let mut used = false;
        for p in &mut self.placed {
            let Some(t) = p.tuck.as_mut().filter(|t| t.out.goal() > 0.0) else { continue };
            if p.bar.contains(x, y) || busy.contains(&Some(p.surface.monitor)) || carrying == Some(id(p.surface.hwnd)) {
                used = true;
            } else {
                t.out.go(0.0, now, seconds);
                t.settled = false;
            }
        }
        if used {
            // Lo normal es enterarse antes, por el ratón o porque se cierre el panel.
            self.timer(T_TUCK, 1000);
        }
    }

    /// Un cuadro de las barras que asoman o se esconden.
    pub(super) fn step_bars(&mut self, now: f64) {
        let mut gone = false;
        for p in &mut self.placed {
            let Some(t) = p.tuck.as_mut().filter(|t| !t.settled) else { continue };
            let out = t.out.at(now).clamp(0.0, 1.0);
            p.surface.alpha = ((out * 1.5).min(1.0) * 255.0) as u8;
            p.surface.offset = ((1.0 - out) * t.travel as f32).round() as i32;
            let _ = p.surface.place();
            t.settled = !t.out.moves(now);
            if t.settled && t.out.goal() == 0.0 {
                t.seen = false;
                gone = true;
            }
        }
        if gone {
            self.update_visibility();
            self.schedule();
        }
    }

    /// El ratón tocó el borde de una barra escondida.
    pub(super) fn touch_edge(&mut self, h: HWND) -> bool {
        let strip = self.placed.iter().find(|p| p.tuck.as_ref().is_some_and(|t| t.strip.hwnd == h));
        let Some(monitor) = strip.map(|p| p.surface.monitor) else { return false };
        // Al arrastrar algo, el borde es solo un sitio por el que se pasa.
        if unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } >= 0 {
            self.reveal(monitor);
        }
        true
    }

    // --------------------------------------------------------- ponerse al día

    /// Alguien ve la barra o los widgets.
    fn watched(&self) -> bool {
        self.activity.sampling() && self.placed.iter().any(|p| !p.hidden())
    }

    pub(super) fn schedule(&self) {
        self.stop_timer(T_CLOCK);
        self.stop_timer(T_SAMPLE);
        if !self.watched() {
            return;
        }
        self.schedule_clock();
        // El volumen no hace falta mirarlo si Windows avisa de sus cambios.
        let told = self.sampler.audio.tells();
        let polled = |s: &Source| s.is_sampled() && !(told && *s == Source::Volume);
        if self.settings.sources.iter().any(polled) || !self.settings.programs.is_empty() {
            self.timer(T_SAMPLE, self.settings.performance.sample_ms);
        }
    }

    pub(super) fn schedule_clock(&self) {
        if self.settings.sources.iter().any(|s| matches!(s, Source::Time(_))) {
            let every_second = self.settings.sources.iter().any(Source::ticks_every_second);
            let ms = sample::until_next(every_second);
            unsafe { SetCoalescableTimer(Some(self.main), T_CLOCK, ms, None, TIMERV_DEFAULT_COALESCING) };
        }
    }

    /// Apunta lo que se lleva usado el procesador, ya que está despierto por otra cosa.
    pub(super) fn glance(&mut self) {
        if let Some(now) = sample::counts() {
            self.past.note(now.ms, now);
        }
    }

    pub(super) fn sample(&mut self) {
        if !self.watched() {
            return;
        }
        self.data.snap.time = sample::now();
        self.sampler.read(&self.settings.sources, &mut self.data.snap);
        self.data.record(&self.settings.graphs);
        for (p, last) in self.settings.programs.iter().zip(&mut self.program_runs) {
            // Un programa atascado no se vuelve a lanzar, para no acumular copias.
            let due = last.as_ref().is_none_or(|(t, running)| {
                t.elapsed() >= Duration::from_secs(p.interval_s as u64) && running.strong_count() == 0
            });
            if due {
                let running = Arc::new(());
                *last = Some((Instant::now(), Arc::downgrade(&running)));
                let (name, tx, main) = (p.name.clone(), self.program_out.0.clone(), id(self.main));
                programs::collect(p, running, move |value| {
                    let _ = tx.send((name, value));
                    let _ = unsafe { PostMessageW(Some(win::hwnd(main)), WM_PROGRAM, WPARAM(0), LPARAM(0)) };
                });
            }
        }
    }

    /// La barra y los widgets se ponen al día al acabar con los avisos pendientes.
    pub(super) fn paint(&mut self) {
        self.stale = true;
    }

    /// Escritorios que se ven en la barra de un monitor.
    pub(super) fn spaces(&self, monitor: isize) -> Vec<WsInfo> {
        let monitor = self.wm.monitors.iter().find(|m| m.id == monitor);
        self.wm
            .workspaces
            .iter()
            .filter(|w| !w.is_empty() || self.wm.monitor_showing(w.index).is_some())
            .map(|w| WsInfo { index: w.index, active: monitor.is_some_and(|m| m.active == w.index) })
            .collect()
    }

    /// Lleva el estado actual a la barra y los widgets, animando lo que cambió.
    pub(super) fn follow(&mut self) {
        if !self.watched() {
            return;
        }
        let snap = &mut self.data.snap;
        snap.spanish = self.settings.spanish;
        snap.workspace = self.wm.active();
        snap.layout = self.wm.ws(self.wm.active()).layout.name();
        let (now, pace, apps) = (self.now(), self.pace(), self.app_infos());
        for i in 0..self.placed.len() {
            if self.placed[i].hidden() {
                continue;
            }
            let spaces = self.spaces(self.placed[i].surface.monitor);
            self.placed[i].live.follow(&apps, &spaces, now, pace);
            self.placed[i].live.dot(self.dot.on(), now, pace);
            self.placed[i].surface.animated = pace > 0.0;
            self.show_placed(i, now);
        }
    }

    /// Dibuja una barra o un widget tal como está en este instante.
    pub(super) fn show_placed(&mut self, i: usize, now: f64) {
        self.placed[i].live.frame(now, &mut self.data);
        let p = &self.placed[i];
        let (scale, cover) = (p.surface.scale, self.settings.glass);
        let (rect, scene) = match p.what {
            What::Bar(i) => {
                let b = &self.settings.bars[i];
                let island = self.island(b.background, b.radius, b.padding, cover.bar);
                let whole = RectF::new(0.0, 0.0, p.bar.w as f32 / scale, p.bar.h as f32 / scale);
                // Píxeles enteros, para que los bordes salgan nítidos.
                let m = (b.margin * scale).round() / scale;
                let y = if b.edge == Edge::Top { m } else { 0.0 };
                let all = RectF::new(m, y, whole.w - 2.0 * m, whole.h - m);
                let mut s = Scene::default();
                // La ventana llega hasta el borde de la pantalla, huecos incluidos.
                s.solid(whole);
                if b.islands {
                    ui::bar(&b.zones, all, Some(island), &self.data, &self.renderer, &mut s);
                } else {
                    let inner = RectF::new(all.x + b.padding, all.y, all.w - 2.0 * b.padding, all.h);
                    island.draw(all, &mut s);
                    ui::bar(&b.zones, inner, None, &self.data, &self.renderer, &mut s);
                }
                (p.bar, s)
            }
            What::Widget(i) => {
                let w = &self.settings.widgets[i];
                let area = self.screens.iter().find(|s| s.id == p.surface.monitor).map_or(p.bar, |s| s.work);
                let (cw, ch) = w.root.size(&self.data, &self.renderer);
                let px = |v: f32| (v * scale).ceil() as i32;
                let (width, height) = (px(cw), px(ch));
                let (fx, fy) = w.anchor.factors();
                let at = |start: i32, len: i32, size: i32, f: f32, off: f32| {
                    let dir = if f > 0.9 { -1.0 } else { 1.0 };
                    start + ((len - size) as f32 * f + off * scale * dir).round() as i32
                };
                let r =
                    Rect::new(at(area.x, area.w, width, fx, w.x), at(area.y, area.h, height, fy, w.y), width, height);
                let mut s = Scene::default();
                let all = RectF::new(0.0, 0.0, cw, ch);
                if let Some(color) = w.root.background {
                    self.island(color, w.root.radius, 0.0, cover.panels).draw(all, &mut s);
                }
                w.root.fill(all, &self.data, &self.renderer, &mut s);
                (r, s)
            }
        };
        let p = &mut self.placed[i];
        p.surface.lively = p.live.busy();
        let drawn = p.surface.present(&self.renderer, rect, scene, now);
        if matches!(p.what, What::Bar(_)) {
            let main = self.screens.iter().any(|s| s.primary && s.id == p.surface.monitor);
            if main && let Some(r) = p.surface.place_of(&Command::Panel(Panel::Tray)) {
                notify::spots(|s| s.arrow = Some(r));
            }
        }
        self.count(drawn);
    }
}

fn appbar(h: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_APPBAR, ..Default::default() }
}

/// Reserva espacio en el borde para que las ventanas maximizadas no tapen la barra. Una
/// que se esconde no lo necesita: solo se registra para saber si algo ocupa la pantalla.
fn reserve(s: &Surface, screen: &Screen, b: &config::Bar) -> (Rect, bool) {
    let h = ((b.height + b.margin) * s.scale).round() as i32;
    let (f, top) = (screen.full, b.edge == Edge::Top);
    let along = |r: Rect| Rect::new(r.x, if top { r.y } else { r.bottom() - h }, r.w, h);
    let mut d = appbar(s.hwnd);
    unsafe {
        let registered = SHAppBarMessage(ABM_NEW, &mut d) != 0;
        if b.autohide {
            return (along(f), registered);
        }
        if !registered {
            return (along(screen.work), false);
        }
        d.uEdge = if top { ABE_TOP } else { ABE_BOTTOM };
        d.rc = win::to_rect(along(f));
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        // Windows ajusta solo el lado ocupado; se vuelve a fijar el alto.
        if top {
            d.rc.bottom = d.rc.top + h;
        } else {
            d.rc.top = d.rc.bottom - h;
        }
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
    (win::from_rect(d.rc), true)
}
