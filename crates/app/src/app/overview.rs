//! Vista general, como Mission Control: todas las ventanas de un escritorio a la vez, en
//! vivo y sin taparse, con los escritorios arriba. Las ventanas de verdad no se mueven de su
//! sitio: lo que encoge son sus imágenes en el escenario, y al salir vuelven a él.

use super::App;
use super::menu::{About, At};
use super::transitions::{is_here, shift};
use crate::behind::Scene;
use crate::stage::{Actor, Stage};
use crate::surface::{self, Renderer, Surface};
use crate::win::{self, id};
use crate::{icons, log};
use std::collections::HashMap;
use tessera_core::anim::Track;
use tessera_core::command::{Command, WORKSPACES};
use tessera_core::geom::{Dir, Rect, neighbor};
use tessera_core::overview::{self, Shown, Space, View};
use tessera_core::ui::RectF;
use tessera_core::wm::Monitor;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const APPEAR: f32 = 0.24;
const VANISH: f32 = 0.12;
/// Lo que se mueve el ratón antes de que cuente como arrastrar, en puntos.
const SLACK: f32 = 6.0;

/// Una ventana agarrada con el ratón.
struct Hold {
    window: isize,
    /// Por dónde se agarró, de 0 a 1 en cada sentido, y lo que medía.
    grip: (f32, f32),
    size: (f32, f32),
    start: (i32, i32),
    at: (i32, i32),
    moved: bool,
    /// Falta llevar su imagen hasta el puntero.
    stale: bool,
}

pub(super) struct Overview {
    pub surface: Surface,
    /// Propio, para que sus iconos y letras se vayan con la vista.
    renderer: Renderer,
    /// Las ventanas, de atrás adelante, y dónde se ve cada una en la pantalla.
    windows: Vec<(isize, Rect)>,
    /// La elegida, y si es porque tiene el puntero encima.
    over: Option<isize>,
    pointed: bool,
    mouse: (i32, i32),
    hold: Option<Hold>,
    /// Escritorio de la tira sobre el que se lleva una ventana.
    onto: Option<u8>,
    /// La que se acaba de soltar en uno, que se va hacia él.
    sent: Option<(isize, Rect)>,
    /// Lo que se ha girado la rueda sin llegar a un paso.
    wheel: i32,
    /// El clic solo sirvió para cerrar un menú, o para arrastrar algo que ya no se lleva.
    swallow: bool,
    seen: Track,
    settled: bool,
    /// Ya se vio: lo que no sale en ella terminó de desvanecerse.
    opened: bool,
    /// Ventana que tenía el teclado.
    back: isize,
    /// Al salir, la que queda delante, y si las demás ya van a su sitio.
    chosen: Option<isize>,
    returned: bool,
}

impl Overview {
    pub fn closing(&self) -> bool {
        self.seen.goal() == 0.0
    }
    pub fn shown(&self) -> Vec<isize> {
        self.windows.iter().map(|(h, _)| *h).collect()
    }
    fn place(&self, h: isize) -> Option<Rect> {
        self.windows.iter().find(|w| w.0 == h).map(|w| w.1)
    }
    /// Dónde está la que se lleva agarrada: encoge al acercarse a la tira.
    fn held_at(&self) -> Option<Rect> {
        let h = self.hold.as_ref().filter(|h| h.moved)?;
        let k = overview::shrink(h.at.1 as f32 / self.surface.scale);
        let (w, tall) = (h.size.0 * k, h.size.1 * k);
        let at = |o: i32, p: i32, grip: f32, size: f32| (o as f32 + p as f32 - grip * size).round() as i32;
        let (x, y) = (at(self.surface.rect.x, h.at.0, h.grip.0, w), at(self.surface.rect.y, h.at.1, h.grip.1, tall));
        Some(Rect::new(x, y, w.round() as i32, tall.round() as i32))
    }
}

impl App {
    /// Pantalla en la que está abierta.
    pub(super) fn overview_on(&self) -> Option<isize> {
        self.overview.as_ref().filter(|o| !o.closing()).map(|o| o.surface.monitor)
    }

    pub(super) fn is_overview(&self, h: HWND) -> bool {
        self.overview.as_ref().is_some_and(|o| o.surface.hwnd == h)
    }

    pub(super) fn overview_shows(&self, h: isize) -> bool {
        self.overview.as_ref().is_some_and(|o| !o.closing() && o.place(h).is_some())
    }

    pub(super) fn toggle_overview(&mut self) {
        if self.overview_on().is_some() {
            return self.close_overview(true);
        }
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let under = self.screens.iter().find(|s| s.full.contains(p.x, p.y)).or(self.screens.first());
        let Some((monitor, scale)) = under.map(|s| (s.id, s.scale)) else { return };
        let Some((i, area)) = self.wm.monitors.iter().enumerate().find(|m| m.1.id == monitor).map(|(i, m)| (i, m.area))
        else {
            return;
        };
        // Nada se pone encima de un juego.
        let covered = self.fullscreen.is_some_and(|h| win::monitor_of(win::hwnd(h)) == monitor);
        if self.no_stage || covered {
            return;
        }
        let (Ok(mut surface), Ok(renderer)) = (Surface::panel(monitor, scale, true), Renderer::new()) else { return };
        self.drop_preview();
        self.close_menu(false);
        self.close_panel(false);
        let (now, animated) = (self.now(), self.pace() > 0.0);
        (surface.hover, surface.glass) = (self.look.hover(), self.glazier.glass.clone());
        (surface.animated, surface.alpha, surface.rect) = (animated, 0, area);
        let hwnd = id(surface.hwnd);
        let mut seen = Track::new(0.0);
        seen.go(1.0, now, if animated { APPEAR } else { 0.0 });
        self.wm.focused_monitor = i;
        self.overview = Some(Overview {
            surface,
            renderer,
            windows: vec![],
            over: Some(self.foreground),
            pointed: false,
            mouse: (p.x - area.x, p.y - area.y),
            hold: None,
            onto: None,
            sent: None,
            wheel: 0,
            swallow: false,
            seen,
            settled: false,
            opened: false,
            back: self.foreground,
            chosen: None,
            returned: false,
        });
        self.arrange(true);
        if !self.stages.get(&monitor).is_some_and(Stage::playing) {
            // Sin escenario no hay nada que enseñar.
            return self.drop_overview();
        }
        self.show_overview();
        if let Some(o) = &mut self.overview {
            o.opened = true;
            o.surface.show(true);
        }
        self.focus(Some(hwnd));
    }

    /// Empieza a irse. Falta devolver las ventanas a su sitio, que es cosa de [`App::land`]:
    /// entre medias, lo que se haga ya cuenta con que no está. `to` es la que quedará delante.
    pub(super) fn leave_overview(&mut self, to: Option<isize>) {
        let (now, animated) = (self.now(), self.pace() > 0.0);
        let Some(o) = &mut self.overview else { return };
        o.chosen = to.or(o.chosen);
        if o.closing() {
            return;
        }
        o.seen.go(0.0, now, if animated { VANISH } else { 0.0 });
        o.settled = false;
        if o.hold.take().is_some() {
            let _ = unsafe { ReleaseCapture() };
        }
    }

    /// Lleva las ventanas a su sitio, si no lo ha hecho ya lo que se eligió.
    pub(super) fn land(&mut self) {
        let Some(o) = self.overview.as_ref().filter(|o| o.closing()) else { return };
        let (monitor, hwnd, returned) = (o.surface.monitor, id(o.surface.hwnd), o.returned);
        let to = o.chosen.or_else(|| self.after_overview());
        if id(unsafe { GetForegroundWindow() }) == hwnd {
            // Lo que se hizo al salir no se llevó el teclado.
            self.focus(to);
        }
        if returned {
            return;
        }
        self.arrange(true);
        if let Some(o) = self.overview.as_mut().filter(|o| !o.returned) {
            o.returned = true;
            if let Some(s) = self.stages.get_mut(&monitor) {
                s.clear();
            }
        }
    }

    /// El escenario ya lleva las ventanas de una pantalla a su sitio.
    pub(super) fn returned(&mut self, monitor: isize) {
        if let Some(o) = self.overview.as_mut().filter(|o| o.closing() && o.surface.monitor == monitor) {
            o.returned = true;
        }
    }

    /// Si las ventanas de una pantalla vienen de la vista, y la que queda delante.
    pub(super) fn coming_back(&self, monitor: isize) -> (bool, Option<isize>) {
        let o = self.overview.as_ref().filter(|o| o.closing() && o.surface.monitor == monitor);
        (o.is_some_and(|o| !o.returned), o.and_then(|o| o.chosen))
    }

    /// Sale sin elegir nada. `back` devuelve el teclado a la ventana que lo tenía.
    pub(super) fn close_overview(&mut self, back: bool) {
        let active = id(unsafe { GetForegroundWindow() });
        let Some(o) = self.overview.as_ref().filter(|o| !o.closing()) else { return };
        let hwnd = id(o.surface.hwnd);
        let (menu, to) = (self.menu_over(hwnd, active), self.after_overview());
        self.leave_overview(to);
        if menu {
            self.close_menu(false);
        }
        if back && (menu || active == hwnd) {
            self.focus(to);
        }
        self.land();
    }

    /// La ventana que se usaba antes de la vista, o la de este escritorio si aquella se cerró
    /// mientras tanto o se quedó en otro.
    fn after_overview(&self) -> Option<isize> {
        let there = |h: &isize| {
            let w = win::hwnd(*h);
            let up = unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() };
            up && !self.hidden.contains(h)
        };
        self.overview.as_ref().map(|o| o.back).filter(there).or(self.wm.focused())
    }

    /// Se va de golpe: hay un juego delante, se bloqueó el equipo o cambiaron las pantallas.
    pub(super) fn drop_overview(&mut self) {
        let Some(o) = self.overview.take() else { return };
        if !o.returned
            && let Some(s) = self.stages.get_mut(&o.surface.monitor)
        {
            s.clear();
        }
        drop(o);
        self.show_through();
        surface::give_back();
    }

    /// Lo que se ve a través de la tira y de los menús es la vista: las ventanas de verdad
    /// siguen debajo, en su sitio.
    pub(super) fn show_through(&self) {
        let scene = self.overview.as_ref().and_then(|o| {
            let (stage, area) = self.stages.get(&o.surface.monitor).filter(|s| s.playing())?.place();
            let held = o.held_at().zip(o.hold.as_ref().map(|h| h.window));
            let at = |&(h, r): &(isize, Rect)| (h, held.filter(|(_, w)| *w == h).map_or(r, |(at, _)| at));
            Some(Scene { stage, area, windows: o.windows.iter().rev().map(at).collect() })
        });
        // Si falla es que el compositor se ha reiniciado, y de eso ya avisa Windows.
        if let Some(g) = &self.glazier.glass {
            let _ = g.stage(scene);
        }
    }

    /// Dónde va cada ventana de la pantalla en la que está la vista, de atrás adelante.
    pub(super) fn spread_out(
        &mut self,
        m: &Monitor,
        order: &[HWND],
        goals: &HashMap<isize, Rect>,
        show: &[isize],
        hide: &[isize],
    ) -> Vec<Actor> {
        let step = self.side(m, hide);
        let stage = self.stages.get(&m.id).filter(|s| s.playing());
        let Some(o) = &self.overview else { return vec![] };
        // Dónde estaría cada una sin la vista, y dónde se la está viendo ahora.
        let mut stay: Vec<(isize, Rect, Option<Rect>)> = vec![];
        let mut out = vec![];
        for w in order.iter().rev() {
            let h = id(*w);
            let entering = self.is_entering(m, h, show);
            if !entering && !unsafe { IsWindowVisible(*w).as_bool() && !IsIconic(*w).as_bool() } {
                continue;
            }
            let Some(real) = win::visible_rect(*w).filter(|r| r.w > 1 && r.h > 1) else { continue };
            let seen = stage.and_then(|s| s.seen_at(h));
            if hide.contains(&h) {
                let from = seen.unwrap_or(real);
                match o.sent.filter(|s| s.0 == h) {
                    Some((_, chip)) => {
                        let ((x, y), (w, tall)) = (chip.center(), (chip.h * from.w / from.h.max(1), chip.h));
                        let to = Rect::new(x - w / 2, y - tall / 2, w, tall);
                        out.push(Actor { leaves: true, ..Actor::new(h, from, to) });
                    }
                    None if seen.is_some() || is_here(&m.area, &real) => {
                        out.push(Actor::new(h, from, shift(from, -step)));
                    }
                    None => {}
                }
                continue;
            }
            let goal = goals.get(&h).copied().unwrap_or(real);
            if !is_here(&m.area, &goal) || win::pid(*w) == std::process::id() {
                continue;
            }
            if self.wm.is_managed(h) || win::in_taskbar(*w, entering) {
                stay.push((h, goal, seen));
            } else if !o.opened && !win::is_shell(*w) && !win::is_cloaked(*w) {
                // Lo que no es una ventana de las de cambiar se quita de en medio.
                out.push(Actor { leaves: true, ..Actor::new(h, real, real) });
            }
        }
        let held = o.held_at().zip(o.hold.as_ref().map(|h| h.window));
        let rects: Vec<Rect> = stay.iter().map(|s| s.1).collect();
        let places = overview::spread(&rects, m.area, m.scale);
        let mut windows = vec![];
        for ((h, goal, seen), to) in stay.into_iter().zip(places) {
            windows.push((h, to));
            let new = show.contains(&h);
            let enters = !new && seen.is_none() && self.fresh.contains(&h);
            let from = match seen {
                Some(r) => r,
                None if new => shift(to, step),
                None if enters => to.inset((to.w.min(to.h) as f32 * 0.04) as i32),
                None => win::visible_rect(win::hwnd(h)).unwrap_or(goal),
            };
            // La que se lleva agarrada sigue en la mano.
            let to = held.filter(|(_, w)| *w == h).map_or(to, |(at, _)| at);
            let from = if held.is_some_and(|(_, w)| w == h) { to } else { from };
            out.push(Actor { enters, full: (goal.w, goal.h), ..Actor::new(h, from, to) });
        }
        if let Some(o) = &mut self.overview {
            o.windows = windows;
            o.sent = None;
            if o.over.is_none_or(|h| o.place(h).is_none()) {
                let next = self.wm.focused().filter(|h| o.place(*h).is_some());
                (o.over, o.pointed) = (next.or(o.windows.last().map(|w| w.0)), false);
            }
        }
        out
    }

    /// Escritorios que se ofrecen en una pantalla: los que tienen algo y, detrás del
    /// último, uno vacío.
    pub(super) fn offered(&self, monitor: isize) -> Vec<Space> {
        let image = |h: isize| self.apps.iter().find(|a| a.windows.contains(&h)).map_or(h as u64, |a| a.image);
        let space = |w: tessera_core::live::WsInfo| {
            let mut images = vec![];
            for i in self.wm.ws(w.index).all().map(image) {
                if !images.contains(&i) {
                    images.push(i);
                }
            }
            Space { index: w.index, images, active: w.active, new: false }
        };
        let mut all: Vec<Space> = self.spaces(monitor).into_iter().map(space).collect();
        let last = all.last().map_or(0, |s| s.index);
        if (1..WORKSPACES).contains(&last) && !self.wm.ws(last).is_empty() {
            all.push(Space { index: last + 1, new: true, ..Default::default() });
        }
        all
    }

    /// Dibuja los títulos, la tira y lo elegido.
    pub(super) fn show_overview(&mut self) {
        let Some(mut o) = self.overview.take() else { return };
        if !o.closing() {
            let (area, scale) = (o.surface.rect, o.surface.scale);
            let area = self.wm.monitors.iter().find(|m| m.id == o.surface.monitor).map_or(area, |m| m.area);
            let side = self.icon_side();
            let spaces = self.offered(o.surface.monitor);
            let picture = |h: isize| {
                let app = self.apps.iter().find(|a| a.windows.contains(&h));
                let image = app.map_or(h as u64, |a| a.image);
                if !o.renderer.has_image(image) {
                    let icon = app.map(|a| self.picture(a));
                    let icon = icon.unwrap_or_else(|| icons::or_blank(h, &win::exe_path(win::hwnd(h)), side));
                    o.renderer.add_image(image, &icon);
                }
                image
            };
            self.wm.windows().into_iter().for_each(|h| {
                picture(h);
            });
            let shown = |(h, r): &(isize, Rect)| Shown {
                title: win::title(win::hwnd(*h)),
                image: picture(*h),
                at: RectF::new(
                    (r.x - area.x) as f32 / scale,
                    (r.y - area.y) as f32 / scale,
                    r.w as f32 / scale,
                    r.h as f32 / scale,
                ),
            };
            let at = |h: Option<isize>| h.and_then(|h| o.windows.iter().position(|w| w.0 == h));
            let view = View {
                size: (area.w as f32 / scale, area.h as f32 / scale),
                windows: o.windows.iter().map(shown).collect(),
                spaces,
                over: at(o.over),
                pointed: o.pointed,
                held: at(o.hold.as_ref().filter(|h| h.moved).map(|h| h.window)),
                onto: o.onto,
                spanish: self.settings.spanish,
            };
            let scene = overview::draw(&view, &self.look, &o.renderer);
            if let Err(e) = o.surface.present(&o.renderer, area, scene, self.now()) {
                log::line(&format!("vista general: {}", e.message()));
            }
        }
        self.overview = Some(o);
    }

    pub(super) fn overview_moving(&self) -> bool {
        self.overview
            .as_ref()
            .is_some_and(|o| !o.settled || o.surface.busy() || o.hold.as_ref().is_some_and(|h| h.stale))
    }

    pub(super) fn step_overview(&mut self) {
        let now = self.now();
        let Some(o) = &mut self.overview else { return };
        let at = o.held_at();
        if let Some(h) = o.hold.as_mut().filter(|h| h.stale) {
            h.stale = false;
            if let (Some(at), Some(s)) = (at, self.stages.get_mut(&o.surface.monitor)) {
                if let Err(e) = s.hold(h.window, at) {
                    log::line(&format!("arrastrar: {}", e.message()));
                }
                if let Some(g) = &self.glazier.glass {
                    let _ = g.carry(h.window, at);
                }
            }
        }
        if o.surface.busy() {
            let _ = o.surface.draw(&o.renderer, now);
        }
        if o.settled {
            return;
        }
        o.surface.alpha = (o.seen.at(now).clamp(0.0, 1.0) * 255.0) as u8;
        let _ = o.surface.place();
        o.settled = !o.seen.moves(now);
        if o.settled && o.closing() {
            self.overview = None;
            self.show_through();
            surface::give_back();
        }
    }

    // ------------------------------------------------------------------- manejarla

    pub(super) fn on_overview(&mut self, msg: u32, wp: usize, lp: isize) {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let now = self.now();
        let over = self.overview.as_ref().is_some_and(|o| self.menu_over(id(o.surface.hwnd), lp));
        let busy = self.menu.is_some();
        let Some(o) = self.overview.as_mut().filter(|o| !o.closing()) else { return };
        let n = o.windows.len();
        let under = o.surface.hit(x, y).map(|h| h.command.clone());
        // La ventana que hay bajo el puntero, y si es en su botón de cerrar.
        let window = match under {
            Some(Command::Pick(i)) if n > 0 => o.windows.get(i % n).map(|w| (w.0, i >= n)),
            _ => None,
        };
        match msg {
            WM_ACTIVATE if wp & 0xFFFF == WA_INACTIVE as usize && !over => self.close_overview(false),
            WM_CLOSE => self.close_overview(true),
            WM_MOUSEMOVE if (x, y) != o.mouse => {
                o.mouse = (x, y);
                self.point_overview(window.map(|w| w.0), under);
            }
            WM_MOUSELEAVE if o.pointed => {
                o.pointed = false;
                self.show_overview();
            }
            WM_LBUTTONDOWN => {
                o.swallow = busy;
                o.surface.press(true, now);
                if let Some((h, false)) = window.filter(|_| !busy)
                    && let Some(r) = o.place(h)
                {
                    let (rx, ry) = (r.x - o.surface.rect.x, r.y - o.surface.rect.y);
                    let grip = ((x - rx) as f32 / r.w.max(1) as f32, (y - ry) as f32 / r.h.max(1) as f32);
                    let size = (r.w as f32, r.h as f32);
                    let (start, at) = ((x, y), (x, y));
                    o.hold = Some(Hold { window: h, grip, size, start, at, moved: false, stale: false });
                    let _ = unsafe { SetCapture(o.surface.hwnd) };
                }
            }
            WM_LBUTTONUP => {
                o.surface.press(false, now);
                let hold = o.hold.take();
                if hold.is_some() {
                    let _ = unsafe { ReleaseCapture() };
                }
                if std::mem::take(&mut o.swallow) {
                    return;
                }
                if let Some(h) = hold.filter(|h| h.moved) {
                    return self.drop_window(h.window);
                }
                match (window, under) {
                    (Some((h, false)), _) => self.activate(h),
                    (Some((h, true)), _) => close(h),
                    (_, Some(c)) => self.run_command(&c),
                    _ => self.close_overview(true),
                }
            }
            WM_MBUTTONUP => window.into_iter().for_each(|(h, _)| close(h)),
            WM_RBUTTONUP if o.hold.is_none() => {
                let about = match (window, under) {
                    (Some((h, _)), _) => About::Window(h),
                    (_, Some(Command::Workspace(n))) => About::Space(n),
                    _ => About::Space(self.wm.active()),
                };
                let at = At::Point(o.surface.rect.x + x, o.surface.rect.y + y);
                self.open_menu(about, at);
            }
            WM_CAPTURECHANGED if o.hold.is_some() => self.let_go(),
            WM_MOUSEWHEEL => {
                o.wheel += (wp >> 16) as i16 as i32;
                let by = o.wheel / WHEEL_DELTA as i32;
                o.wheel -= by * WHEEL_DELTA as i32;
                if by != 0 {
                    self.turn_page(-by.signum() as isize);
                }
            }
            WM_KEYDOWN => self.overview_key(VIRTUAL_KEY(wp as u16)),
            _ => {}
        }
    }

    /// El puntero está sobre una ventana de la vista o sobre algo de la tira.
    fn point_overview(&mut self, window: Option<isize>, under: Option<Command>) {
        let Some(o) = &mut self.overview else { return };
        let slack = SLACK * o.surface.scale;
        let before = (o.over, o.pointed, o.onto);
        let mut grabbed = false;
        if let Some(h) = &mut o.hold {
            h.at = o.mouse;
            let far = (h.at.0 - h.start.0).abs().max((h.at.1 - h.start.1).abs()) as f32 > slack;
            grabbed = far && !h.moved;
            h.moved |= far;
            h.stale = h.moved;
        }
        match o.hold.as_ref().filter(|h| h.moved).map(|h| h.window) {
            Some(held) => {
                // Con una en la mano se marca dónde caería: un escritorio u otra ventana del mosaico.
                o.onto = if let Some(Command::Workspace(n)) = under { Some(n) } else { None };
                let tiled = |h: &isize| self.wm.tile_of(*h).is_some();
                o.over = window.filter(|h| *h != held && tiled(h) && tiled(&held));
            }
            // Fuera de las ventanas, la última sigue elegida para el teclado.
            None => (o.over, o.pointed) = (window.or(o.over), window.is_some()),
        }
        if grabbed || before != (o.over, o.pointed, o.onto) {
            self.show_overview();
        }
    }

    /// Se suelta una ventana: en un escritorio de la tira va a él, sobre otra se cambian el
    /// sitio y en cualquier otra parte vuelve al suyo.
    fn drop_window(&mut self, h: isize) {
        let Some(o) = &mut self.overview else { return };
        let (onto, other) = (o.onto.take(), o.over.take());
        o.over = Some(h);
        if let Some(n) = onto.filter(|n| self.wm.workspace_of(h).is_some_and(|w| w != *n)) {
            o.sent = o.surface.place_of(&Command::Workspace(n)).map(|r| (h, r));
            self.wm.send(h, n);
        } else if let Some(other) = other {
            self.wm.swap(h, other);
        }
        self.arrange(true);
    }

    /// Se deja de llevar una ventana sin soltarla en ninguna parte.
    fn let_go(&mut self) {
        let Some(o) = &mut self.overview else { return };
        o.onto = None;
        if let Some(h) = o.hold.take() {
            o.over = Some(h.window);
            // Cuando por fin se suelte el botón, no será un clic.
            o.swallow = true;
            let _ = unsafe { ReleaseCapture() };
            self.arrange(true);
        }
    }

    /// Pasa al escritorio de al lado sin salir de la vista.
    fn turn_page(&mut self, by: isize) {
        let Some(monitor) = self.overview_on() else { return };
        let here = |n: u8| self.wm.monitor_showing(n).is_none_or(|i| self.wm.monitors[i].id == monitor);
        let all: Vec<u8> = self.offered(monitor).iter().map(|s| s.index).filter(|n| here(*n)).collect();
        let at = all.iter().position(|n| *n == self.wm.active()).unwrap_or(0);
        if let Some(to) = at.checked_add_signed(by).and_then(|i| all.get(i)).copied() {
            self.wm.run(&Command::Workspace(to));
            self.retile_tries = 0;
            self.arrange(true);
        }
    }

    fn overview_key(&mut self, key: VIRTUAL_KEY) {
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let Some(o) = &self.overview else { return };
        let rects: Vec<Rect> = o.windows.iter().map(|w| w.1).collect();
        let now = o.over.and_then(|h| o.windows.iter().position(|w| w.0 == h));
        let toward = |dir| match now {
            Some(i) => neighbor(rects[i], dir, &rects),
            None => (!rects.is_empty()).then_some(0),
        };
        let to = match key {
            VK_ESCAPE if o.hold.is_some() => return self.let_go(),
            VK_ESCAPE => return self.close_overview(true),
            VK_RETURN | VK_SPACE => {
                return match o.over.filter(|_| now.is_some()) {
                    Some(h) => self.activate(h),
                    None => self.close_overview(true),
                };
            }
            VK_DELETE => return o.over.filter(|_| now.is_some()).into_iter().for_each(close),
            VK_PRIOR => return self.turn_page(-1),
            VK_NEXT => return self.turn_page(1),
            VK_APPS => {
                let Some(i) = now else { return };
                let (x, y) = rects[i].center();
                return self.open_menu(About::Window(o.windows[i].0), At::Point(x, y));
            }
            VK_LEFT => toward(Dir::Left),
            VK_RIGHT => toward(Dir::Right),
            VK_UP => toward(Dir::Up),
            VK_DOWN => toward(Dir::Down),
            VK_TAB | VK_HOME | VK_END => {
                let order = overview::reading_order(&rects);
                let at = now.and_then(|i| order.iter().position(|o| *o == i));
                let last = order.len().saturating_sub(1);
                let next = match (key, at) {
                    (VK_HOME, _) | (VK_TAB, None) => 0,
                    (VK_END, _) => last,
                    (_, Some(i)) if shift => i.checked_sub(1).unwrap_or(last),
                    (_, Some(i)) => (i + 1) % order.len().max(1),
                    _ => return,
                };
                order.get(next).copied()
            }
            VIRTUAL_KEY(k @ 0x31..=0x39) => return self.run_command(&Command::Workspace((k - 0x30) as u8)),
            _ => return,
        };
        if let Some(h) = to.map(|i| o.windows[i].0)
            && let Some(o) = &mut self.overview
        {
            (o.over, o.pointed) = (Some(h), false);
            self.show_overview();
        }
    }

    /// Lo que se ve, para las pruebas y `tesserac`.
    pub(super) fn describe_overview(&self) -> serde_json::Value {
        let Some(o) = self.overview.as_ref().filter(|o| !o.closing()) else { return serde_json::Value::Null };
        let windows: Vec<_> = o
            .windows
            .iter()
            .map(|(h, r)| serde_json::json!({"window": h, "rect": r, "over": o.over == Some(*h)}))
            .collect();
        let spaces: Vec<_> = self
            .offered(o.surface.monitor)
            .iter()
            .map(|s| serde_json::json!({"index": s.index, "active": s.active, "new": s.new, "apps": s.images.len()}))
            .collect();
        serde_json::json!({"window": id(o.surface.hwnd), "windows": windows, "spaces": spaces, "held": o.held_at()})
    }
}

/// Le pide a una ventana que se cierre, como con su botón.
fn close(h: isize) {
    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}
