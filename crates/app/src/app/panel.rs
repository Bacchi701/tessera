//! Paneles abiertos: inicio, centro de control y cambio de ventana.

use super::apps::image_id;
use super::{App, T_PANEL, T_SWITCH, WM_MUSIC};
use crate::surface::Surface;
use crate::win::{self, id, wide};
use crate::{icons, input, log, music, paths, programs, sample, tweaks};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};
use tessera_core::command::{Command, Panel, Power};
use tessera_core::config::Edge;
use tessera_core::geom::Rect;
use tessera_core::panels::{self, COLUMNS, Card, Controls, GRID_ROWS, Item, LIST_ROWS, Launcher};
use tessera_core::search;
use tessera_core::template::{Snapshot, Source};
use tessera_core::ui::RectF;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const USES: &str = "usos.json";
const OPENING: Duration = Duration::from_millis(170);
const CLOSING: Duration = Duration::from_millis(90);
/// Más allá no se distinguen unas de otras.
const MAX_CARDS: usize = 40;

/// Páginas de Configuración: dirección, nombre y palabras con las que se buscan.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("display", "Pantalla", "Display"),
    ("nightlight", "Luz nocturna", "Night light"),
    ("sound", "Sonido", "Sound"),
    ("apps-volume", "Mezclador de volumen", "Volume mixer"),
    ("notifications", "Notificaciones", "Notifications"),
    ("powersleep", "Energía y suspensión", "Power and sleep"),
    ("storagesense", "Almacenamiento", "Storage"),
    ("bluetooth", "Bluetooth y dispositivos", "Bluetooth and devices"),
    ("printers", "Impresoras", "Printers"),
    ("mousetouchpad", "Ratón", "Mouse"),
    ("typing", "Teclado", "Keyboard"),
    ("network-status", "Red e internet", "Network and internet"),
    ("network-wifi", "Wi-Fi", "Wi-Fi"),
    ("network-vpn", "VPN", "VPN"),
    ("personalization-background", "Fondo de pantalla", "Wallpaper"),
    ("colors", "Colores", "Colors"),
    ("themes", "Temas", "Themes"),
    ("lockscreen", "Pantalla de bloqueo", "Lock screen"),
    ("fonts", "Fuentes", "Fonts"),
    ("appsfeatures", "Aplicaciones instaladas", "Installed apps"),
    ("defaultapps", "Aplicaciones predeterminadas", "Default apps"),
    ("startupapps", "Aplicaciones de inicio", "Startup apps"),
    ("signinoptions", "Opciones de inicio de sesión", "Sign-in options"),
    ("dateandtime", "Fecha y hora", "Date and time"),
    ("regionlanguage", "Idioma y región", "Language and region"),
    ("gaming-gamemode", "Modo de juego", "Game mode"),
    ("easeofaccess", "Accesibilidad", "Accessibility"),
    ("privacy", "Privacidad", "Privacy"),
    ("windowsupdate", "Windows Update", "Windows Update"),
    ("about", "Acerca de este equipo", "About this PC"),
];

/// Qué hace un resultado al elegirlo.
#[derive(Clone)]
enum Act {
    /// Posición en la lista de programas instalados.
    App(usize),
    Open(String),
    Copy(String),
    Run(Command),
}

struct Found {
    act: Act,
    title: String,
    detail: &'static str,
    glyph: &'static str,
}

#[derive(Default)]
struct Search {
    query: String,
    found: Vec<Found>,
    selected: usize,
    first: usize,
    confirm: Option<Power>,
    /// Primera mitad de un carácter que llega en dos mensajes.
    half: Option<u16>,
}

impl Search {
    fn grid(&self) -> bool {
        self.query.trim().is_empty()
    }
    fn page(&self) -> usize {
        if self.grid() { COLUMNS * GRID_ROWS } else { LIST_ROWS }
    }
    /// Deja la selección a la vista.
    fn follow(&mut self) {
        let step = if self.grid() { COLUMNS } else { 1 };
        self.selected = self.selected.min(self.found.len().saturating_sub(1));
        let row = self.selected / step * step;
        if row < self.first {
            self.first = row;
        } else if row >= self.first + self.page() {
            self.first = row + step - self.page();
        }
    }
    fn go(&mut self, by: isize) {
        let last = self.found.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(by).min(last);
        self.follow();
    }
    fn scroll(&mut self, rows: isize) {
        let step = if self.grid() { COLUMNS } else { 1 };
        let last = self.found.len().div_ceil(step).saturating_sub(self.page() / step);
        self.first = (self.first / step).saturating_add_signed(rows).min(last) * step;
    }
}

#[derive(Default)]
struct Dials {
    snap: Snapshot,
    sampler: sample::Sampler,
    playing: Option<(String, String)>,
    /// El usuario está moviendo el volumen.
    sliding: bool,
}

#[derive(Default)]
struct Switch {
    windows: Vec<isize>,
    selected: usize,
    thumbs: Vec<isize>,
}

enum View {
    Launcher(Search),
    Controls(Box<Dials>),
    Switcher(Switch),
}

pub(super) struct Open {
    pub surface: Surface,
    view: View,
    since: Instant,
    closing: bool,
    settled: bool,
    /// Ventana a la que vuelve el teclado si se cierra sin elegir nada.
    back: isize,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let View::Switcher(s) = &self.view {
            for t in &s.thumbs {
                let _ = unsafe { DwmUnregisterThumbnail(*t) };
            }
        }
    }
}

impl App {
    pub(super) fn toggle_panel(&mut self, which: Panel) {
        let same = self.panel.as_ref().is_some_and(|p| {
            !p.closing
                && matches!(
                    (&p.view, which),
                    (View::Launcher(_), Panel::Launcher) | (View::Controls(_), Panel::Controls)
                )
        });
        if same {
            return self.close_panel(true);
        }
        // El clic que cerró el panel por perder el foco es el mismo que lo pide.
        if self.panel_closed.is_some_and(|(p, at)| p == which && at.elapsed() < Duration::from_millis(250)) {
            self.panel_closed = None;
            return;
        }
        self.panel = None;
        let view = match which {
            Panel::Launcher => {
                self.update_index();
                View::Launcher(Search::default())
            }
            Panel::Controls => View::Controls(Box::default()),
        };
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let under = self.screens.iter().find(|s| s.full.contains(p.x, p.y)).or(self.screens.first());
        let Some((monitor, scale)) = under.map(|s| (s.id, s.scale)) else { return };
        let Ok(mut surface) = Surface::panel(monitor, scale) else { return };
        surface.hover = self.settings.look.hover();
        surface.alpha = 0;
        let hwnd = surface.hwnd;
        let back = self.foreground;
        self.panel = Some(Open { surface, view, since: Instant::now(), closing: false, settled: false, back });
        match which {
            Panel::Launcher => self.search(),
            Panel::Controls => {
                self.sample_dials();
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
        }
        self.refresh_panel();
        if let Some(p) = &mut self.panel {
            p.since = Instant::now();
            p.surface.show(true);
        }
        self.focus(Some(id(hwnd)));
    }

    /// `back` devuelve el teclado a la ventana que lo tenía.
    pub(super) fn close_panel(&mut self, back: bool) {
        self.stop_timer(T_PANEL);
        self.stop_timer(T_SWITCH);
        let Some(p) = &mut self.panel else { return };
        if p.closing {
            return;
        }
        p.closing = true;
        p.settled = false;
        p.since = Instant::now();
        let (to, had) = (p.back, unsafe { GetForegroundWindow() } == p.surface.hwnd);
        self.panel_closed = match p.view {
            View::Launcher(_) => Some((Panel::Launcher, Instant::now())),
            View::Controls(_) => Some((Panel::Controls, Instant::now())),
            View::Switcher(_) => None,
        };
        if back && had {
            self.focus((to != 0).then_some(to));
        }
    }

    /// Un panel con teclado no sobrevive a que se use otra ventana.
    pub(super) fn leave_panel(&mut self) {
        if self.panel.as_ref().is_some_and(|p| !matches!(p.view, View::Switcher(_))) {
            self.close_panel(false);
        }
    }

    /// El panel se está moviendo: el hilo principal sigue el ritmo del monitor.
    pub(super) fn panel_moving(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| !p.settled)
    }

    pub(super) fn step_panel(&mut self) {
        let Some(p) = &mut self.panel else { return };
        let long = if p.closing { CLOSING } else { OPENING };
        let animated = self.settings.animations.enabled && self.activity.animations();
        let t = if animated { (p.since.elapsed().as_secs_f32() / long.as_secs_f32()).min(1.0) } else { 1.0 };
        // Rápido al principio y suave al llegar.
        let eased = 1.0 - (1.0 - t).powi(3);
        let seen = if p.closing { 1.0 - eased } else { eased };
        let bottom = self.settings.bars.first().is_none_or(|b| b.edge == Edge::Bottom);
        let travel = if matches!(p.view, View::Switcher(_)) { 0.0 } else { 18.0 * p.surface.scale };
        p.surface.alpha = (seen * 255.0) as u8;
        p.surface.offset = ((1.0 - seen) * travel * if bottom { 1.0 } else { -1.0 }) as i32;
        let _ = p.surface.update();
        if t >= 1.0 {
            p.settled = true;
            if p.closing {
                self.panel = None;
                let used: Vec<u64> = self.apps.iter().map(|a| a.image).collect();
                self.renderer.keep_images(|i| used.contains(&i));
            }
        }
    }

    /// Vuelve a dibujar el panel abierto.
    pub(super) fn refresh_panel(&mut self) {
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
        let area = self.area(&screen);
        let scale = p.surface.scale;
        let px = |v: f32| (v * scale).round() as i32;
        let gap = px(8.0);
        let edge = self.settings.bars.first().map_or(Edge::Bottom, |b| b.edge);
        let along = |h: i32| match edge {
            Edge::Top => area.y + gap,
            Edge::Bottom => (area.bottom() - gap - h).max(area.y),
        };
        let side = self.icon_side();
        match &mut p.view {
            View::Launcher(s) => {
                let page = s.page();
                let mut items = vec![];
                for f in s.found.iter().skip(s.first).take(page) {
                    let image = if let Act::App(i) = f.act {
                        let app = &self.index.apps[i];
                        let image = image_id(&app.id.to_lowercase());
                        if !self.renderer.has_image(image)
                            && let Some(p) = self.index.icon(i)
                        {
                            self.renderer.add_image(image, &p);
                        }
                        Some(image)
                    } else {
                        None
                    };
                    items.push(Item { title: f.title.clone(), detail: f.detail.into(), image, glyph: f.glyph });
                }
                let view = Launcher {
                    query: s.query.clone(),
                    items,
                    first: s.first,
                    total: s.found.len(),
                    selected: s.selected,
                    grid: s.grid(),
                    spanish: self.settings.spanish,
                    confirm: s.confirm,
                    loading: self.index.apps.is_empty(),
                };
                let ((w, h), scene) = panels::launcher(&view, &self.settings.look, &self.renderer);
                let rect = Rect::new(area.x + gap, along(px(h)), px(w), px(h));
                p.surface.present(&self.renderer, rect, scene)?;
            }
            View::Controls(d) => {
                let view = Controls {
                    time: sample::now(),
                    spanish: self.settings.spanish,
                    volume: d.snap.volume,
                    dark: tweaks::is_dark(),
                    tiling: !self.activity.paused,
                    playing: d.playing.clone(),
                    cpu: d.snap.cpu,
                    ram: d.snap.ram_used as f32 * 100.0 / d.snap.ram_total.max(1) as f32,
                    own_mb: super::memory().0,
                };
                let ((w, h), scene) = panels::controls(&view, &self.settings.look, &self.renderer);
                let rect = Rect::new(area.right() - gap - px(w), along(px(h)), px(w), px(h));
                p.surface.present(&self.renderer, rect, scene)?;
            }
            View::Switcher(s) => {
                let mut cards = vec![];
                for h in &s.windows {
                    let w = win::hwnd(*h);
                    let live = unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() };
                    let size = win::window_rect(w)
                        .filter(|r| r.w > 200 && r.h > 100)
                        .map_or((16.0, 10.0), |r| (r.w as f32, r.h as f32));
                    let image = self.apps.iter().find(|a| a.windows.contains(h)).map(|a| a.image);
                    let image = image.unwrap_or_else(|| {
                        let image = *h as u64;
                        if !self.renderer.has_image(image) {
                            self.renderer.add_image(image, &icons::or_blank(*h, &win::exe_path(w), side));
                        }
                        image
                    });
                    cards.push(Card { title: win::title(w), image: Some(image), size, live });
                }
                let max = (area.w as f32 / scale * 0.9, area.h as f32 / scale * 0.9);
                let ((w, h), scene, places) = panels::switcher(&cards, s.selected, max, &self.settings.look);
                let (w, h) = (px(w), px(h));
                let rect = Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h);
                p.surface.present(&self.renderer, rect, scene)?;
                if s.thumbs.is_empty() {
                    s.thumbs = live(p.surface.hwnd, &s.windows, &cards, &places, scale);
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ inicio

    /// Rehace los resultados con lo escrito hasta ahora.
    fn search(&mut self) {
        let Some(mut p) = self.panel.take() else { return };
        if let View::Launcher(s) = &mut p.view {
            s.found = self.results(&s.query);
            s.selected = 0;
            s.first = 0;
            s.confirm = None;
        }
        self.panel = Some(p);
    }

    fn uses() -> BTreeMap<String, u32> {
        let read = std::fs::read(paths::state_dir().join(USES)).ok();
        read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn results(&self, query: &str) -> Vec<Found> {
        let es = self.settings.spanish;
        let tr = |a: &'static str, b: &'static str| if es { a } else { b };
        let uses = Self::uses();
        let used = |i: &usize| uses.get(&self.index.apps[*i].id).copied().unwrap_or(0);
        let app = |i: usize| Found {
            act: Act::App(i),
            title: self.index.apps[i].name.clone(),
            detail: tr("Programa", "App"),
            glyph: "window",
        };
        let q = search::fold(query.trim());
        if q.is_empty() {
            // Primero lo que más se usa y después todo por orden alfabético.
            let all = 0..self.index.apps.len();
            let mut top: Vec<usize> = all.clone().filter(|i| used(i) > 0).collect();
            top.sort_by_key(|i| std::cmp::Reverse(used(i)));
            top.truncate(2 * COLUMNS);
            let rest: Vec<usize> = all.filter(|i| !top.contains(i)).collect();
            return top.into_iter().chain(rest).map(app).collect();
        }

        let mut ranked: Vec<(i32, Found)> = vec![];
        for (i, a) in self.index.apps.iter().enumerate() {
            if let Some(n) = search::score(&q, &search::fold(&a.name)) {
                ranked.push((n + used(&i).min(20) as i32, app(i)));
            }
        }
        for (page, a, b) in SETTINGS {
            let best = search::score(&q, &search::fold(a)).max(search::score(&q, &search::fold(b)));
            if let Some(n) = best {
                let act = Act::Open(format!("ms-settings:{page}"));
                let detail = tr("Configuración", "Settings");
                ranked.push((n - 15, Found { act, title: tr(a, b).into(), detail, glyph: "settings" }));
            }
        }
        for (what, a, b, glyph) in [
            (Power::Lock, "Bloquear", "Lock", "lock"),
            (Power::Sleep, "Suspender", "Sleep", "sleep"),
            (Power::SignOut, "Cerrar sesión", "Sign out", "signout"),
            (Power::Restart, "Reiniciar", "Restart", "restart"),
            (Power::ShutDown, "Apagar", "Shut down", "power"),
        ] {
            let best = search::score(&q, &search::fold(a)).max(search::score(&q, &search::fold(b)));
            if let Some(n) = best {
                let act = Act::Run(Command::Power(what));
                ranked.push((n - 25, Found { act, title: tr(a, b).into(), detail: tr("Equipo", "System"), glyph }));
            }
        }
        ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
        // Con aciertos claros, los de letras sueltas solo estorban.
        if ranked.first().is_some_and(|r| r.0 >= 250) {
            ranked.retain(|r| r.0 >= 150);
        }
        let mut out: Vec<Found> = vec![];
        if let Some(r) = search::calculate(query) {
            let detail = tr("Intro para copiar", "Enter to copy");
            out.push(Found { act: Act::Copy(r.clone()), title: format!("= {r}"), detail, glyph: "calculator" });
        }
        out.extend(ranked.into_iter().take(40).map(|r| r.1));
        let address = self.settings.launcher.web.replacen("{}", &encode(query.trim()), 1);
        let title = format!("{} «{}»", tr("Buscar en la web", "Search the web for"), query.trim());
        out.push(Found { act: Act::Open(address), title, detail: tr("Navegador", "Browser"), glyph: "web" });
        out
    }

    /// Elige un elemento del panel abierto.
    pub(super) fn pick(&mut self, i: usize) {
        let act = match self.panel.as_mut().filter(|p| !p.closing).map(|p| &mut p.view) {
            Some(View::Launcher(s)) => s.found.get(i).map(|f| f.act.clone()),
            Some(View::Switcher(s)) => {
                s.selected = i;
                return self.switch_accept();
            }
            _ => None,
        };
        match act {
            Some(Act::App(i)) => {
                let Some(app) = self.index.apps.get(i) else { return };
                let app = app.id.clone();
                let mut uses = Self::uses();
                *uses.entry(app.clone()).or_default() += 1;
                if let Ok(b) = serde_json::to_vec(&uses) {
                    let _ = paths::write_atomic(&paths::state_dir().join(USES), &b);
                }
                self.close_panel(false);
                self.report(programs::open(&format!(r"shell:AppsFolder\{app}")));
            }
            Some(Act::Open(target)) => {
                self.close_panel(false);
                self.report(programs::open(&target));
            }
            Some(Act::Copy(text)) => {
                copy(self.main, &text);
                self.close_panel(true);
            }
            Some(Act::Run(c)) => self.panel_command(&c),
            None => {}
        }
    }

    /// Orden pulsada dentro de un panel.
    pub(super) fn panel_command(&mut self, c: &Command) {
        if let Command::Power(what @ (Power::Restart | Power::ShutDown | Power::SignOut)) = c
            && let Some(View::Launcher(s)) = self.panel.as_mut().map(|p| &mut p.view)
            && s.confirm != Some(*what)
        {
            // Cierra programas: hace falta pulsarlo dos veces.
            s.confirm = Some(*what);
            return self.refresh_panel();
        }
        if let Command::Pick(i) = c {
            return self.pick(*i);
        }
        if panels::closes(c) {
            self.close_panel(false);
        }
        self.run_command(c);
        if let Some(View::Controls(_)) = self.panel.as_ref().map(|p| &p.view) {
            self.sample_dials();
            self.refresh_panel();
        }
    }

    pub(super) fn on_panel(&mut self, msg: u32, wp: usize, lp: isize) {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        match msg {
            WM_ACTIVATE if wp & 0xFFFF == WA_INACTIVE as usize && !matches!(p.view, View::Switcher(_)) => {
                self.close_panel(false);
            }
            WM_CLOSE => self.close_panel(true),
            WM_LBUTTONDOWN => {
                let on = p.surface.hit(x, y).is_some_and(|h| h.command == Command::VolumeSlider);
                if let (true, View::Controls(d)) = (on, &mut p.view) {
                    d.sliding = true;
                    let _ = unsafe { SetCapture(p.surface.hwnd) };
                    self.slide(x);
                }
            }
            WM_MOUSEMOVE if matches!(&p.view, View::Controls(d) if d.sliding) => self.slide(x),
            WM_CAPTURECHANGED => {
                if let View::Controls(d) = &mut p.view {
                    d.sliding = false;
                }
            }
            WM_LBUTTONUP => {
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
            WM_MOUSEWHEEL => {
                let up = (wp >> 16) as i16 > 0;
                match &mut p.view {
                    View::Launcher(s) => {
                        s.scroll(if up { -1 } else { 1 });
                        self.refresh_panel();
                    }
                    View::Controls(_) => self.panel_command(&Command::Volume(if up { 2 } else { -2 })),
                    View::Switcher(_) => {}
                }
            }
            WM_CHAR => {
                let View::Launcher(s) = &mut p.view else { return };
                let changed = match wp as u16 {
                    8 => s.query.pop().is_some(),
                    // Ctrl+Retroceso borra la última palabra.
                    0x7F => {
                        let kept = s.query.trim_end().rfind(' ').map_or(0, |i| i + 1);
                        s.query.truncate(kept);
                        true
                    }
                    0x16 => {
                        let text = paste(self.main);
                        s.query.extend(text.chars().filter(|c| !c.is_control()).take(200));
                        true
                    }
                    c if c < 0x20 => false,
                    c => {
                        let units: Vec<u16> = s.half.take().into_iter().chain([c]).collect();
                        if (0xD800..0xDC00).contains(&c) {
                            s.half = Some(c);
                        }
                        let text = String::from_utf16(&units).unwrap_or_default();
                        s.query.push_str(&text);
                        !text.is_empty()
                    }
                };
                if changed {
                    self.search();
                    self.refresh_panel();
                }
            }
            WM_KEYDOWN => {
                let key = VIRTUAL_KEY(wp as u16);
                if key == VK_ESCAPE {
                    return self.close_panel(true);
                }
                let View::Launcher(s) = &mut p.view else { return };
                let row = if s.grid() { COLUMNS as isize } else { 1 };
                let page = s.page() as isize;
                match key {
                    VK_DOWN => s.go(row),
                    VK_UP => s.go(-row),
                    VK_TAB if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 => s.go(-1),
                    VK_TAB => s.go(1),
                    VK_RIGHT if s.grid() => s.go(1),
                    VK_LEFT if s.grid() => s.go(-1),
                    VK_NEXT => s.go(page),
                    VK_PRIOR => s.go(-page),
                    VK_RETURN => {
                        let i = s.selected;
                        return self.pick(i);
                    }
                    _ => return,
                }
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
            d.snap.volume = self.sampler.audio.level();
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
        self.sample_dials();
        self.refresh_panel();
    }

    // ----------------------------------------------------------------- Alt+Tab

    pub(super) fn on_keys(&mut self, what: usize) {
        match what {
            input::LAUNCHER => self.toggle_panel(Panel::Launcher),
            input::NEXT | input::PREVIOUS => self.switch(what == input::NEXT),
            input::ACCEPT => self.switch_accept(),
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
        let mut windows: Vec<isize> = win::top_level()
            .into_iter()
            .filter(|w| win::in_taskbar(*w, self.hidden.contains(&id(*w))))
            .map(id)
            .collect();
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
        let Ok(mut surface) = Surface::new(monitor, scale, true) else { return };
        surface.hover = self.settings.look.hover();
        surface.alpha = 0;
        let view = View::Switcher(Switch { windows, selected, thumbs: vec![] });
        self.panel =
            Some(Open { surface, view, since: Instant::now(), closing: false, settled: true, back: self.foreground });
        // Con un toque rápido se cambia sin llegar a enseñar nada.
        self.timer(T_SWITCH, 90);
    }

    pub(super) fn show_switcher(&mut self) {
        self.stop_timer(T_SWITCH);
        self.refresh_panel();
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

/// Imágenes en vivo sobre las tarjetas; las compone Windows sin copiar nada.
fn live(to: HWND, windows: &[isize], cards: &[Card], places: &[RectF], scale: f32) -> Vec<isize> {
    let mut out = vec![];
    for ((h, c), at) in windows.iter().zip(cards).zip(places) {
        if !c.live {
            continue;
        }
        let Ok(thumb) = (unsafe { DwmRegisterThumbnail(to, win::hwnd(*h)) }) else { continue };
        let px = |v: f32| (v * scale).round() as i32;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: px(at.x), top: px(at.y), right: px(at.x + at.w), bottom: px(at.y + at.h) },
            opacity: 255,
            fVisible: TRUE,
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &props) };
        out.push(thumb);
    }
    out
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn copy(owner: HWND, text: &str) {
    let units = wide(text);
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let at = GlobalLock(m) as *mut u16;
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), at, units.len());
                let _ = GlobalUnlock(m);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn paste(owner: HWND) -> String {
    let mut out = String::new();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return out;
        }
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let m = HGLOBAL(h.0);
            let at = GlobalLock(m) as *const u16;
            if !at.is_null() {
                let max = (GlobalSize(m) / 2).min(4096);
                let units = std::slice::from_raw_parts(at, max);
                let n = units.iter().position(|c| *c == 0).unwrap_or(max);
                out = String::from_utf16_lossy(&units[..n]);
                let _ = GlobalUnlock(m);
            }
        }
        let _ = CloseClipboard();
    }
    out
}
