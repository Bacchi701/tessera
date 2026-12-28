//! Paneles abiertos: centro de control, iconos de notificación, cambio de ventana y lo
//! que tiene en común con ellos el inicio.

use super::bars::PATIENCE;
use super::start::Home;
use super::{App, T_FILES, T_PANEL, T_SWITCH, WM_MUSIC};
use crate::surface::{self, Renderer, Surface};
use crate::thumbs::Thumbs;
use crate::win::{self, id};
use crate::{icons, input, log, music, notify, sample, tweaks};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};
use tessera_core::command::{Command, Panel, Power};
use tessera_core::config::Edge;
use tessera_core::geom::Rect;
use tessera_core::notify::{Gesture, Key};
use tessera_core::panels::{self, Card, Controls};
use tessera_core::sheet;
use tessera_core::template::{Snapshot, Source};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPENING: Duration = Duration::from_millis(170);
const CLOSING: Duration = Duration::from_millis(90);
/// Más allá no se distinguen unas de otras.
const MAX_CARDS: usize = 40;

#[derive(Default)]
pub(super) struct Dials {
    /// Solo procesador y memoria; el volumen va por su lado.
    snap: Snapshot,
    sampler: sample::Sampler,
    volume: Option<f32>,
    playing: Option<(String, String)>,
    /// El usuario está moviendo el volumen, y hasta dónde lo ha llevado desde el
    /// último cuadro.
    sliding: bool,
    to: Option<i32>,
}

#[derive(Default)]
pub(super) struct Switch {
    windows: Vec<isize>,
    selected: usize,
    thumbs: Thumbs,
}

/// Un icono de notificación en el panel.
struct Notice {
    key: Key,
    name: String,
    image: u64,
    side: f32,
}

#[derive(Default)]
pub(super) struct Notices {
    icons: Vec<Notice>,
    /// El que está bajo el puntero.
    over: Option<usize>,
    selected: Option<usize>,
    /// El último que se pulsó, para reconocer un doble clic.
    last: Option<(Key, Instant)>,
}

pub(super) enum View {
    Launcher(Box<Home>),
    Controls(Box<Dials>),
    Tray(Notices),
    Switcher(Switch),
    /// La hoja de atajos, y si solo dura lo que se mantenga pulsada la tecla Windows.
    Keys(bool),
}

pub(super) struct Open {
    pub surface: Surface,
    /// Propio, para que todo lo que cargue se vaya con el panel.
    renderer: Renderer,
    pub view: View,
    since: Instant,
    pub closing: bool,
    settled: bool,
    /// Ventana a la que vuelve el teclado si se cierra sin elegir nada.
    back: isize,
}

impl App {
    pub(super) fn toggle_panel(&mut self, which: Panel) {
        self.drop_preview();
        self.close_menu(false);
        let same = self.panel.as_ref().is_some_and(|p| {
            !p.closing
                && matches!(
                    (&p.view, which),
                    (View::Launcher(_), Panel::Launcher)
                        | (View::Controls(_), Panel::Controls | Panel::Notices)
                        | (View::Tray(_), Panel::Tray)
                        | (View::Keys(_), Panel::Keys)
                )
        });
        if same {
            return self.close_panel(true);
        }
        self.open_panel(which, true);
    }

    /// `keyboard` si se lleva el teclado.
    fn open_panel(&mut self, which: Panel, keyboard: bool) {
        self.leave_icons();
        self.panel = None;
        let view = match which {
            Panel::Launcher => {
                self.update_index();
                View::Launcher(Box::new(Home::new()))
            }
            Panel::Controls | Panel::Notices => View::Controls(Box::default()),
            Panel::Tray => View::Tray(Notices::default()),
            Panel::Keys => View::Keys(!keyboard),
        };
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let under = self.screens.iter().find(|s| s.full.contains(p.x, p.y)).or(self.screens.first());
        let Some((monitor, scale)) = under.map(|s| (s.id, s.scale)) else { return };
        let (Ok(mut surface), Ok(renderer)) = (Surface::panel(monitor, scale, keyboard), Renderer::new()) else {
            return;
        };
        surface.hover = self.look.hover();
        surface.glass = self.glazier.glass.clone();
        surface.animated = self.pace() > 0.0;
        surface.alpha = 0;
        let hwnd = surface.hwnd;
        let back = self.foreground;
        let since = Instant::now();
        if which != Panel::Keys {
            self.reveal(monitor);
        }
        self.panel = Some(Open { surface, renderer, view, since, closing: false, settled: false, back });
        match which {
            Panel::Launcher => self.fill_home(false),
            Panel::Controls | Panel::Notices => {
                self.sample_dials();
                self.refresh_volume();
                let main = id(self.main);
                music::ask(move |found| {
                    let boxed = Box::into_raw(Box::new(found)) as isize;
                    let to = Some(win::hwnd(main));
                    if unsafe { PostMessageW(to, WM_MUSIC, WPARAM(0), LPARAM(boxed)) }.is_err() {
                        drop(unsafe { Box::from_raw(boxed as *mut Option<(String, String)>) });
                    }
                });
                self.timer(T_PANEL, 400);
            }
            Panel::Tray => {
                if let Some(i) = &self.icons {
                    i.watch(true);
                    i.catch_up();
                }
                self.refresh_icons();
            }
            Panel::Keys => {}
        }
        self.show_panel();
        if let Some(p) = &mut self.panel {
            p.since = Instant::now();
            p.surface.show(true);
        }
        if keyboard {
            self.focus(Some(id(hwnd)));
        }
    }

    /// `back` devuelve el teclado a la ventana que lo tenía.
    pub(super) fn close_panel(&mut self, back: bool) {
        self.stop_timer(T_PANEL);
        self.stop_timer(T_SWITCH);
        self.stop_timer(T_FILES);
        let active = id(unsafe { GetForegroundWindow() });
        let menu = self.panel.as_ref().is_some_and(|p| self.menu_over(id(p.surface.hwnd), active));
        let Some(p) = &mut self.panel else { return };
        if p.closing {
            return;
        }
        p.closing = true;
        p.settled = false;
        p.since = Instant::now();
        let (to, had) = (p.back, menu || active == id(p.surface.hwnd));
        if menu {
            self.close_menu(false);
        }
        self.leave_icons();
        self.tuck_soon(PATIENCE);
        if back && had {
            self.focus((to != 0).then_some(to));
        }
    }

    /// Pantalla en la que hay un panel de los que salen de la barra.
    pub(super) fn panel_on(&self) -> Option<isize> {
        let p = self.panel.as_ref().filter(|p| !p.closing)?;
        (!matches!(p.view, View::Switcher(_) | View::Keys(_))).then_some(p.surface.monitor)
    }

    /// Un panel con teclado no sobrevive a que se use otra ventana.
    pub(super) fn leave_panel(&mut self) {
        if self.panel.as_ref().is_some_and(|p| !matches!(p.view, View::Switcher(_))) {
            self.close_panel(false);
        }
    }

    /// Algo se mueve en el panel y hay que seguir dibujándolo.
    pub(super) fn panel_moving(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| {
            let more = match &p.view {
                View::Controls(d) => d.to.is_some(),
                View::Launcher(h) => h.moving(),
                _ => false,
            };
            more || !p.settled || p.surface.busy()
        })
    }

    /// Un cuadro del panel.
    pub(super) fn step_panel(&mut self) {
        // El volumen sigue al ratón una vez por cuadro y no con cada aviso, que
        // con algunos ratones son mil por segundo.
        if let Some(View::Controls(d)) = self.panel.as_mut().map(|p| &mut p.view)
            && let Some(x) = d.to.take()
        {
            self.slide(x);
        }
        let (now, animated) = (self.now(), self.pace() > 0.0);
        let bottom = self.settings.bars.first().is_none_or(|b| b.edge == Edge::Bottom);
        let Some(p) = &mut self.panel else { return };
        if let View::Launcher(h) = &mut p.view {
            h.step(&self.index, &p.renderer, &mut p.surface, now);
        }
        if p.surface.busy() {
            let _ = p.surface.draw(&p.renderer, now);
        }
        if p.settled {
            return;
        }
        let long = if p.closing { CLOSING } else { OPENING };
        let t = if animated { (p.since.elapsed().as_secs_f32() / long.as_secs_f32()).min(1.0) } else { 1.0 };
        // Rápido al principio y suave al llegar.
        let eased = 1.0 - (1.0 - t).powi(3);
        let seen = if p.closing { 1.0 - eased } else { eased };
        let travel = if matches!(p.view, View::Switcher(_)) { 0.0 } else { 18.0 * p.surface.scale };
        p.surface.alpha = (seen * 255.0) as u8;
        p.surface.offset = ((1.0 - seen) * travel * if bottom { 1.0 } else { -1.0 }) as i32;
        let _ = p.surface.place();
        if t >= 1.0 {
            p.settled = true;
            if p.closing {
                self.panel = None;
                surface::give_back();
            }
        }
    }

    /// El panel abierto se vuelve a dibujar al acabar con los avisos pendientes.
    pub(super) fn refresh_panel(&mut self) {
        self.panel_stale = true;
    }

    pub(super) fn show_panel(&mut self) {
        self.panel_stale = false;
        let Some(mut p) = self.panel.take() else { return };
        if !p.closing
            && let Err(e) = self.draw_panel(&mut p)
        {
            log::line(&format!("panel: {}", e.message()));
        }
        self.panel = Some(p);
    }

    fn draw_panel(&mut self, p: &mut Open) -> windows::core::Result<()> {
        let Some(screen) = self.screens.iter().find(|s| s.id == p.surface.monitor).copied() else { return Ok(()) };
        let (area, now) = (self.panel_area(&screen), self.now());
        let (scale, renderer) = (p.surface.scale, &p.renderer);
        let px = |v: f32| (v * scale).round() as i32;
        let gap = px(8.0);
        let edge = self.settings.bars.first().map_or(Edge::Bottom, |b| b.edge);
        let along = |h: i32| match edge {
            Edge::Top => area.y + gap,
            Edge::Bottom => (area.bottom() - gap - h).max(area.y),
        };
        let side = self.icon_side();
        match &mut p.view {
            View::Launcher(h) => {
                let room = (area.h - 2 * gap) as f32 / scale;
                let says = (self.settings.spanish, self.settings.launcher.files);
                let ((w, h), scene) = h.draw(&self.index, &self.look, says, renderer, room, scale, now);
                let rect = Rect::new(area.x + gap, along(px(h)), px(w), px(h));
                p.surface.present(renderer, rect, scene, now)?;
            }
            View::Controls(d) => {
                let view = Controls {
                    time: sample::now(),
                    spanish: self.settings.spanish,
                    volume: d.volume,
                    dark: tweaks::is_dark(),
                    tiling: !self.activity.paused,
                    playing: d.playing.clone(),
                    cpu: d.sampler.cpu.shown(),
                    ram: d.snap.ram_used as f32 * 100.0 / d.snap.ram_total.max(1) as f32,
                    own_mb: super::memory().0,
                };
                let ((w, h), scene) = panels::controls(&view, &self.look, renderer);
                let rect = Rect::new(area.right() - gap - px(w), along(px(h)), px(w), px(h));
                p.surface.present(renderer, rect, scene, now)?;
            }
            View::Tray(t) => {
                let view = panels::Tray {
                    icons: t.icons.iter().map(|i| (i.image, i.side)).collect(),
                    selected: t.selected,
                    text: t.over.or(t.selected).and_then(|i| t.icons.get(i)).map_or(String::new(), |i| i.name.clone()),
                    spanish: self.settings.spanish,
                };
                let ((w, h), scene) = panels::tray(&view, &self.look);
                let (w, h) = (px(w), px(h));
                // Centrado sobre la flecha que lo abre.
                let bars = self.placed.iter().filter(|b| b.surface.monitor == screen.id);
                let arrow = bars.filter_map(|b| b.surface.place_of(&Command::Panel(Panel::Tray))).next();
                let (left, right) = (area.x + gap, area.right() - gap - w);
                let x = arrow.map_or(right, |a| a.x + (a.w - w) / 2).min(right).max(left);
                p.surface.present(renderer, Rect::new(x, along(h), w, h), scene, now)?;
                let at = |i: usize| p.surface.place_of(&Command::Pick(i));
                let spots = t.icons.iter().enumerate().filter_map(|(i, n)| Some((n.key, at(i)?))).collect();
                notify::spots(|s| s.icons = spots);
            }
            View::Keys(_) => {
                let room = ((area.w - 2 * gap) as f32 / scale, (area.h - 2 * gap) as f32 / scale);
                let ((w, h), scene) = sheet::draw(&sheet::groups(&self.settings), room, &self.look, renderer);
                let (w, h) = (px(w), px(h));
                let rect = Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h);
                p.surface.present(renderer, rect, scene, now)?;
            }
            View::Switcher(s) => {
                let mut cards = vec![];
                for h in &s.windows {
                    let w = win::hwnd(*h);
                    let live = unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() };
                    let size = win::visible_rect(w)
                        .filter(|r| r.w > 200 && r.h > 100)
                        .map_or((16.0, 10.0), |r| (r.w as f32, r.h as f32));
                    let app = self.apps.iter().find(|a| a.windows.contains(h));
                    let image = app.map_or(*h as u64, |a| a.image);
                    if !renderer.has_image(image) {
                        let icon = app.map(|a| self.picture(a));
                        let icon = icon.unwrap_or_else(|| icons::or_blank(*h, &win::exe_path(w), side));
                        renderer.add_image(image, icon);
                    }
                    cards.push(Card { title: win::title(w), image: Some(image), size, live });
                }
                let max = (area.w as f32 / scale * 0.9, area.h as f32 / scale * 0.9);
                let ((w, h), scene, places) = panels::switcher(&cards, s.selected, max, &self.look);
                let (w, h) = (px(w), px(h));
                let rect = Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h);
                p.surface.present(renderer, rect, scene, now)?;
                if s.thumbs.is_empty() {
                    let live = s.windows.iter().zip(&cards).zip(places).filter(|((_, c), _)| c.live);
                    s.thumbs = Thumbs::new(p.surface.hwnd, live.map(|((h, _), at)| (*h, at)), scale, 255);
                }
            }
        }
        Ok(())
    }

    /// Elige un elemento del panel abierto.
    pub(super) fn pick(&mut self, i: usize) {
        match self.panel.as_mut().filter(|p| !p.closing).map(|p| &mut p.view) {
            Some(View::Launcher(_)) => self.choose(i),
            Some(View::Tray(_)) => self.poke(i, Gesture::Left { double: false }),
            Some(View::Switcher(s)) => {
                s.selected = i;
                self.switch_accept();
            }
            _ => {}
        }
    }

    /// Orden pulsada dentro de un panel.
    pub(super) fn panel_command(&mut self, c: &Command) {
        if let Command::Power(what @ (Power::Restart | Power::ShutDown | Power::SignOut)) = c
            && let Some(View::Launcher(h)) = self.panel.as_mut().map(|p| &mut p.view)
            && h.confirm != Some(*what)
        {
            // Cierra programas: hace falta pulsarlo dos veces.
            h.confirm = Some(*what);
            return self.refresh_panel();
        }
        match c {
            Command::Pick(i) => return self.pick(*i),
            Command::Fold(g) => return self.fold(*g),
            _ => {}
        }
        if panels::closes(c) {
            self.close_panel(false);
        }
        self.run_command(c);
        self.refresh_panel();
    }

    pub(super) fn on_panel(&mut self, msg: u32, wp: usize, lp: isize) {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let now = self.now();
        let over = self.panel.as_ref().is_some_and(|p| self.menu_over(id(p.surface.hwnd), lp));
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        match msg {
            WM_ACTIVATE if over => {}
            WM_ACTIVATE if wp & 0xFFFF == WA_INACTIVE as usize && !matches!(p.view, View::Switcher(_)) => {
                self.close_panel(false);
            }
            WM_RBUTTONUP if !matches!(p.view, View::Tray(_)) => self.panel_menu(x, y),
            WM_CLOSE => self.close_panel(true),
            WM_KEYDOWN if wp as u16 == VK_ESCAPE.0 => self.close_panel(true),
            _ if matches!(p.view, View::Launcher(_)) => {
                if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                    p.surface.press(msg == WM_LBUTTONDOWN, now);
                }
                self.on_home(msg, wp, x, y);
            }
            WM_LBUTTONDOWN => {
                let on = p.surface.hit(x, y).is_some_and(|h| h.command == Command::VolumeSlider);
                p.surface.press(true, now);
                if let (true, View::Controls(d)) = (on, &mut p.view) {
                    (d.sliding, d.to) = (true, Some(x));
                    let _ = unsafe { SetCapture(p.surface.hwnd) };
                }
            }
            WM_MOUSEMOVE | WM_MOUSELEAVE => match &mut p.view {
                View::Controls(d) if d.sliding && msg == WM_MOUSEMOVE => d.to = Some(x),
                View::Tray(t) => {
                    let under = if msg == WM_MOUSEMOVE { p.surface.hit(x, y).map(|h| &h.command) } else { None };
                    let over = if let Some(Command::Pick(i)) = under { Some(*i) } else { None };
                    if over != t.over {
                        let to = |i: Option<usize>, what| {
                            if let Some(n) = i.and_then(|i| t.icons.get(i))
                                && let Some(r) = p.surface.place_of(&Command::Pick(i.unwrap_or_default()))
                            {
                                notify::tell(&n.key, what, r.center());
                            }
                        };
                        to(t.over, Gesture::Leave);
                        to(over, Gesture::Enter);
                        t.over = over;
                        self.refresh_panel();
                    }
                }
                _ => {}
            },
            WM_RBUTTONUP | WM_MBUTTONUP => {
                if let Some(Command::Pick(i)) = p.surface.hit(x, y).map(|h| h.command.clone())
                    && let View::Tray(_) = p.view
                {
                    self.poke(i, if msg == WM_RBUTTONUP { Gesture::Right } else { Gesture::Middle });
                }
            }
            WM_CAPTURECHANGED => {
                if let View::Controls(d) = &mut p.view {
                    d.sliding = false;
                }
            }
            WM_LBUTTONUP => {
                p.surface.press(false, now);
                if let View::Controls(d) = &mut p.view
                    && std::mem::take(&mut d.sliding)
                {
                    let _ = unsafe { ReleaseCapture() };
                    return;
                }
                if let Some(c) = p.surface.hit(x, y).map(|h| h.command.clone()) {
                    self.panel_command(&c);
                }
            }
            WM_MOUSEWHEEL if matches!(p.view, View::Controls(_)) => {
                let up = (wp >> 16) as i16 > 0;
                self.panel_command(&Command::Volume(if up { 2 } else { -2 }));
            }
            WM_KEYDOWN => {
                let View::Tray(t) = &mut p.view else { return };
                let key = VIRTUAL_KEY(wp as u16);
                let columns = panels::tray_columns(t.icons.len()) as isize;
                let by = match key {
                    VK_RIGHT | VK_TAB => 1,
                    VK_LEFT => -1,
                    VK_DOWN => columns,
                    VK_UP => -columns,
                    VK_RETURN | VK_SPACE | VK_APPS => {
                        let what = if key == VK_APPS { Gesture::Right } else { Gesture::Left { double: false } };
                        return t.selected.into_iter().for_each(|i| self.poke(i, what));
                    }
                    _ => return,
                };
                let last = t.icons.len().saturating_sub(1);
                t.selected = Some(t.selected.map_or(0, |i| i.saturating_add_signed(by).min(last)));
                self.refresh_panel();
            }
            _ => {}
        }
    }

    // ------------------------------------------------------- centro de control

    pub(super) fn sample_dials(&mut self) {
        if let Some(View::Controls(d)) = self.panel.as_mut().map(|p| &mut p.view) {
            let wanted = BTreeSet::from([Source::Cpu, Source::RamUsed]);
            d.sampler.read(&wanted, &mut d.snap);
            self.refresh_panel();
        }
    }

    pub(super) fn show_volume(&mut self, volume: Option<f32>) {
        if let Some(View::Controls(d)) = self.panel.as_mut().map(|p| &mut p.view)
            && d.volume != volume
        {
            d.volume = volume;
            self.refresh_panel();
        }
    }

    /// Lo que enseña el panel abierto, para las pruebas y `tesserac`.
    pub(super) fn describe_panel(&self) -> serde_json::Value {
        match self.panel.as_ref().map(|p| &p.view) {
            Some(View::Controls(d)) => serde_json::json!({"cpu": d.sampler.cpu.shown(), "volume": d.volume}),
            Some(View::Launcher(h)) => h.describe(self.now()),
            Some(View::Keys(held)) => serde_json::json!({"keys": held}),
            _ => serde_json::Value::Null,
        }
    }

    pub(super) fn set_playing(&mut self, playing: Option<(String, String)>) {
        if let Some(View::Controls(d)) = self.panel.as_mut().map(|p| &mut p.view) {
            d.playing = playing;
            self.refresh_panel();
        }
    }

    fn slide(&mut self, x: i32) {
        let Some(p) = &self.panel else { return };
        let track = p.surface.scene.hits.iter().find(|h| h.command == Command::VolumeSlider).map(|h| h.rect);
        let Some(track) = track.filter(|t| t.w > 0.0) else { return };
        let to = (x as f32 / p.surface.scale - track.x) / track.w;
        self.sampler.audio.set(to);
        self.refresh_volume();
    }

    // --------------------------------------------------- iconos de notificación

    /// Vuelve a leer los iconos que registraron los programas.
    pub(super) fn refresh_icons(&mut self) {
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        let View::Tray(t) = &mut p.view else { return };
        let scale = p.surface.scale;
        let max = (20.0 * scale).round() as u32;
        let mut icons = vec![];
        for s in notify::list(Some(max)).into_iter().take(panels::MAX_ICONS) {
            let owner = notify::window(&s.key);
            // Quien no da un dibujo sale con el de su programa.
            let picture = s.picture.unwrap_or_else(|| icons::or_blank(owner, &win::exe_path(win::hwnd(owner)), max));
            let mut h = DefaultHasher::new();
            (picture.side, &picture.data).hash(&mut h);
            let (image, side) = (h.finish(), picture.side as f32 / scale);
            if !p.renderer.has_image(image) {
                p.renderer.add_image(image, picture);
            }
            icons.push(Notice { key: s.key, name: s.name, image, side });
        }
        p.renderer.keep_images(|i| icons.iter().any(|n| n.image == i));
        // La lista puede haber cambiado debajo del puntero.
        t.over = t.over.filter(|i| *i < icons.len());
        t.selected = t.selected.filter(|i| *i < icons.len());
        t.icons = icons;
        self.refresh_panel();
    }

    /// Ya no se ven los iconos: se deja de seguir sus cambios.
    fn leave_icons(&mut self) {
        let Some(View::Tray(t)) = self.panel.as_mut().map(|p| &mut p.view) else { return };
        if let Some(n) = t.over.take().and_then(|i| t.icons.get(i)) {
            notify::tell(&n.key, Gesture::Leave, (0, 0));
        }
        notify::spots(|s| s.icons.clear());
        if let Some(i) = &self.icons {
            i.watch(false);
        }
    }

    /// Pasa un clic al programa dueño de un icono.
    fn poke(&mut self, i: usize, what: Gesture) {
        let Some(View::Tray(t)) = self.panel.as_mut().map(|p| &mut p.view) else { return };
        let Some(key) = t.icons.get(i).map(|n| n.key) else { return };
        let what = if let Gesture::Left { .. } = what {
            let long = unsafe { GetDoubleClickTime() } as u128;
            let double = t.last.is_some_and(|(k, at)| k == key && at.elapsed().as_millis() <= long);
            t.last = (!double).then(|| (key, Instant::now()));
            Gesture::Left { double }
        } else {
            what
        };
        if notify::window(&key) == id(self.main) {
            // El menú de Tessera ocupa el lugar del panel.
            self.close_panel(false);
        }
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        notify::tell(&key, what, (at.x, at.y));
    }

    /// Qué iconos hay, para las pruebas y `tesserac`.
    pub(super) fn icon_names(&self) -> Vec<String> {
        notify::list(None).into_iter().map(|s| s.name).collect()
    }

    // ----------------------------------------------------------------- Alt+Tab

    pub(super) fn on_keys(&mut self, what: usize) {
        self.recheck_foreground();
        match what {
            input::LAUNCHER => self.toggle_panel(Panel::Launcher),
            input::NEXT | input::PREVIOUS => self.switch(what == input::NEXT),
            input::ACCEPT => self.switch_accept(),
            input::HELP if self.panel.is_none() && self.menu.is_none() => self.open_panel(Panel::Keys, false),
            input::HELPED if matches!(self.panel.as_ref().map(|p| &p.view), Some(View::Keys(true))) => {
                self.close_panel(false);
            }
            _ if what >= input::SHORTCUT => {
                if let Some((_, c)) = self.hooked.get(what - input::SHORTCUT).cloned() {
                    self.run_command(&c);
                }
            }
            input::CANCEL if matches!(self.panel.as_ref().map(|p| &p.view), Some(View::Switcher(_))) => {
                self.close_panel(false);
            }
            _ => {}
        }
    }

    fn switch(&mut self, forward: bool) {
        if let Some(Open { view: View::Switcher(s), closing: false, .. }) = &mut self.panel {
            let n = s.windows.len().max(1);
            s.selected = (s.selected + if forward { 1 } else { n - 1 }) % n;
            return self.refresh_panel();
        }
        // Las usadas hace poco, primero.
        let mut windows: Vec<isize> =
            win::top_level().into_iter().filter(|w| win::in_taskbar(*w, self.is_away(id(*w)))).map(id).collect();
        windows.sort_by_key(|h| self.recent.iter().position(|r| r == h).unwrap_or(usize::MAX));
        windows.truncate(MAX_CARDS);
        if windows.is_empty() {
            return;
        }
        let current = usize::from(windows[0] == self.foreground);
        let selected = if forward { current % windows.len() } else { windows.len() - 1 };
        let fg = win::monitor_of(unsafe { GetForegroundWindow() });
        let screen = self.screens.iter().find(|s| s.id == fg).or(self.screens.first());
        let Some((monitor, scale)) = screen.map(|s| (s.id, s.scale)) else { return };
        let (Ok(mut surface), Ok(renderer)) = (Surface::panel(monitor, scale, false), Renderer::new()) else { return };
        surface.hover = self.look.hover();
        surface.glass = self.glazier.glass.clone();
        surface.animated = self.pace() > 0.0;
        surface.alpha = 0;
        self.leave_icons();
        let view = View::Switcher(Switch { windows, selected, thumbs: Thumbs::default() });
        let (since, back) = (Instant::now(), self.foreground);
        self.panel = Some(Open { surface, renderer, view, since, closing: false, settled: true, back });
        // Con un toque rápido se cambia sin llegar a enseñar nada.
        self.timer(T_SWITCH, 90);
    }

    pub(super) fn show_switcher(&mut self) {
        self.stop_timer(T_SWITCH);
        self.show_panel();
        if let Some(p) = &mut self.panel {
            p.surface.show(true);
            p.since = Instant::now();
            p.settled = false;
        }
    }

    fn switch_accept(&mut self) {
        let chosen = match self.panel.as_ref().filter(|p| !p.closing).map(|p| &p.view) {
            Some(View::Switcher(s)) => s.windows.get(s.selected).copied(),
            _ => return,
        };
        if let Some(h) = chosen {
            self.activate(h);
        }
        self.close_panel(false);
    }
}
