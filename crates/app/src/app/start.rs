//! Inicio: lo fijado y lo más usado arriba, debajo todos los programas por grupos, y
//! la búsqueda.

use super::App;
use super::apps::image_id;
use super::panel::View;
use crate::index::{self, Index, Pictures};
use crate::surface::{Renderer, Surface};
use crate::tray::{self, Entry};
use crate::usage::Usage;
use crate::win::wide;
use crate::{paths, programs};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};
use tessera_core::anim::Track;
use tessera_core::catalog::{Group, faded};
use tessera_core::command::{Command, Power};
use tessera_core::config::Settings;
use tessera_core::search;
use tessera_core::start::{self, Fold, Item, Layout, Section, Shape, Start, Step};
use tessera_core::ui::Scene;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SAVED: &str = "inicio.json";
const USES: &str = "usos.json";
/// Los más usados que se enseñan: una fila.
const TOP: usize = 6;
/// Lo que avanza la lista por cada renglón de los que mueve la rueda, en puntos.
const LINE: f32 = 34.0;
/// Lo que tarda en llegar, en segundos.
const GLIDE: f32 = 0.28;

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

/// Qué hace un elemento al elegirlo.
#[derive(Clone)]
enum Act {
    /// Posición en la lista de programas instalados.
    App(usize),
    Open(String),
    Copy(String),
    Run(Command),
}

/// Lo que el usuario ha cambiado del inicio.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Mientras no se toque, lo mismo que hay anclado en la barra.
    pins: Option<Vec<String>>,
    /// Programas que ha llevado a otro grupo.
    groups: BTreeMap<String, Group>,
    /// Mientras no se toque, solo las herramientas de Windows.
    folded: Option<BTreeSet<Group>>,
}

impl Saved {
    fn group(&self, app: &index::App) -> Group {
        self.groups.get(&app.id).copied().unwrap_or(app.group)
    }
    fn closed(&self, g: Group) -> bool {
        self.folded.as_ref().map_or(g == Group::Windows, |f| f.contains(&g))
    }
}

/// Días desde 1970.
fn today() -> u32 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() / 86_400) as u32
}

pub(super) struct Home {
    query: String,
    /// Primera mitad de un carácter que llega en dos mensajes.
    half: Option<u16>,
    saved: Saved,
    /// Veces que se abrió cada programa desde aquí y qué día fue la última.
    uses: BTreeMap<String, (f32, u32)>,
    /// Lo que Windows sabe de ellos.
    usage: Usage,
    sections: Vec<Section>,
    layout: Layout,
    /// Qué hace cada elemento, en el orden en que se ven.
    acts: Vec<Act>,
    selected: Option<usize>,
    /// Apagar o reiniciar, a la espera de un segundo clic.
    pub confirm: Option<Power>,
    /// Alto del hueco de la lista y cuánto ha subido.
    height: f32,
    scroll: Track,
    sliding: bool,
    /// El usuario arrastra la marca que enseña por dónde va.
    grabbed: bool,
    pictures: Option<Pictures>,
}

impl Home {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            half: None,
            saved: paths::load(SAVED).unwrap_or_default(),
            uses: paths::load(USES).unwrap_or_default(),
            usage: Usage::read(),
            sections: vec![],
            layout: Layout::default(),
            acts: vec![],
            selected: None,
            confirm: None,
            height: 0.0,
            scroll: Track::new(0.0),
            sliding: false,
            grabbed: false,
            pictures: None,
        }
    }

    /// La lista se está moviendo.
    pub fn moving(&self) -> bool {
        self.sliding
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    fn worth(&self, app: &index::App, today: u32) -> f32 {
        let own = self.uses.get(&app.id).map_or(0.0, |(n, day)| faded(*n, today.saturating_sub(*day) as f32));
        own.max(self.usage.of(&app.id, &app.name))
    }

    /// Cuánto ha subido la lista en este instante, en píxeles enteros.
    fn place(&self, now: f64, scale: f32) -> f32 {
        let by = self.scroll.at(now).clamp(0.0, self.layout.most(self.height));
        (by * scale).round() / scale
    }

    fn slide(&mut self, to: f32, now: f64, seconds: f32) {
        self.scroll.go(to.clamp(0.0, self.layout.most(self.height)), now, seconds);
        self.sliding = true;
    }

    /// Carga los iconos que se ven con la lista en ese sitio.
    fn load(&mut self, index: &Index, r: &Renderer, by: f32) {
        for n in self.layout.seen(by, self.height) {
            let Some(Act::App(i)) = self.acts.get(n) else { continue };
            let Some(app) = index.apps.get(*i) else { continue };
            let image = image_id(&app.id.to_lowercase());
            if r.has_image(image) {
                continue;
            }
            if self.pictures.is_none() {
                self.pictures = index.pictures();
            }
            if let Some(p) = self.pictures.as_mut().and_then(|p| p.get(*i)) {
                r.add_image(image, &p);
            }
        }
    }

    /// Un cuadro del movimiento de la lista.
    pub fn step(&mut self, index: &Index, r: &Renderer, surface: &mut Surface, now: f64) {
        if self.sliding {
            self.sliding = self.scroll.moves(now);
            let by = self.place(now, surface.scale);
            self.load(index, r, by);
            surface.scroll(by, self.sliding, now);
        }
    }

    /// El dibujo del panel, en un sitio de `room` puntos de alto.
    pub fn draw(&mut self, index: &Index, set: &Settings, r: &Renderer, room: f32, scale: f32, now: f64) -> Drawn {
        self.height = start::height(room);
        let by = self.place(now, scale);
        self.load(index, r, by);
        let view = Start {
            query: &self.query,
            sections: &self.sections,
            layout: &self.layout,
            selected: self.selected,
            height: self.height,
            scroll: by,
            spanish: set.spanish,
            confirm: self.confirm,
            loading: index.apps.is_empty(),
        };
        start::start(&view, &set.look, r)
    }

    /// Lo que enseña, para las pruebas y `tesserac`.
    pub fn describe(&self, now: f64) -> serde_json::Value {
        let section = |s: &Section| {
            let names: Vec<&str> = s.items.iter().map(|i| i.title.as_str()).collect();
            let fold = s.fold.map(|f| (f.count, f.closed));
            serde_json::json!({"title": s.title, "items": names, "fold": fold})
        };
        serde_json::json!({
            "query": self.query,
            "sections": self.sections.iter().map(section).collect::<Vec<_>>(),
            "selected": self.selected,
            "scroll": self.scroll.at(now),
            "most": self.layout.most(self.height),
        })
    }
}

type Drawn = ((f32, f32), Scene);

impl App {
    fn home(&mut self) -> Option<&mut Home> {
        match self.panel.as_mut().filter(|p| !p.closing).map(|p| &mut p.view) {
            Some(View::Launcher(h)) => Some(h),
            _ => None,
        }
    }

    /// Rehace lo que enseña el inicio. `keep` conserva por dónde iba.
    pub(super) fn fill_home(&mut self, keep: bool) {
        let Some(mut p) = self.panel.take() else { return };
        if let View::Launcher(h) = &mut p.view {
            let (acts, sections) = if h.searching() { self.results(h) } else { self.groups(h) };
            h.layout = start::layout(&sections);
            (h.acts, h.sections, h.confirm) = (acts, sections, None);
            h.pictures = None;
            if keep {
                h.selected = h.selected.filter(|i| *i < h.acts.len());
                // Puede haber encogido: lo que sobre se recorre sin saltos.
                let most = h.layout.most(h.height);
                if h.scroll.goal() > most {
                    h.scroll = Track::new(most);
                }
            } else {
                h.selected = h.searching().then_some(0);
                h.scroll = Track::new(0.0);
            }
            h.sliding = true;
        }
        self.panel = Some(p);
        self.refresh_panel();
    }

    /// Fijados, más usados y todos los programas por grupos.
    fn groups(&self, h: &Home) -> (Vec<Act>, Vec<Section>) {
        let es = self.settings.spanish;
        let tr = |a: &'static str, b: &'static str| if es { a } else { b };
        let apps = &self.index.apps;
        let (mut acts, mut out) = (vec![], vec![]);
        let mut add = |title: &str, note, shape, fold, list: &[usize]| {
            acts.extend(list.iter().map(|i| Act::App(*i)));
            let items = list.iter().map(|i| self.app_item(*i)).collect();
            out.push(Section { title: title.into(), note, shape, items, fold });
        };

        let bar = self.pins.iter().flatten();
        let pins = h.saved.pins.as_ref().map_or_else(|| bar.collect::<Vec<_>>(), |p| p.iter().collect());
        let pins: Vec<usize> = pins.into_iter().filter_map(|p| self.index.by_id(p)).collect();
        let fresh = h.saved.pins.is_none() && !apps.is_empty();
        if fresh || !pins.is_empty() {
            let how =
                tr("Clic derecho en un programa para fijarlo o quitarlo", "Right-click an app to pin or unpin it");
            add(tr("Fijados", "Pinned"), if fresh { how } else { "" }, Shape::Tiles, None, &pins);
        }

        let today = today();
        let mut top: Vec<(f32, usize)> = (0..apps.len()).map(|i| (h.worth(&apps[i], today), i)).collect();
        top.retain(|(n, i)| *n >= 0.5 && !pins.contains(i));
        top.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top: Vec<usize> = top.into_iter().take(TOP).map(|t| t.1).collect();
        if !top.is_empty() {
            add(tr("Más usados", "Most used"), "", Shape::Tiles, None, &top);
        }

        for group in Group::ALL {
            let all: Vec<usize> = (0..apps.len()).filter(|i| h.saved.group(&apps[*i]) == group).collect();
            if !all.is_empty() {
                let (count, closed) = (all.len(), h.saved.closed(group));
                let fold = Some(Fold { group, count, closed });
                add(group.title(es), "", Shape::Names, fold, if closed { &[] } else { &all });
            }
        }
        (acts, out)
    }

    fn app_item(&self, i: usize) -> Item {
        let app = &self.index.apps[i];
        let detail = if self.settings.spanish { "Programa" } else { "App" };
        let image = Some(image_id(&app.id.to_lowercase()));
        Item { title: app.name.clone(), detail: detail.into(), image, glyph: "window" }
    }

    /// Programas, páginas de Configuración, órdenes, cuentas y la web.
    fn results(&self, h: &Home) -> (Vec<Act>, Vec<Section>) {
        let es = self.settings.spanish;
        let tr = |a: &'static str, b: &'static str| if es { a } else { b };
        let item = |title: String, detail: &str, glyph| Item { title, detail: detail.into(), image: None, glyph };
        let (q, today) = (search::fold(h.query.trim()), today());

        let mut ranked: Vec<(i32, Act, Item)> = vec![];
        for (i, a) in self.index.apps.iter().enumerate() {
            if let Some(n) = search::score(&q, &search::fold(&a.name)) {
                ranked.push((n + h.worth(a, today).min(20.0) as i32, Act::App(i), self.app_item(i)));
            }
        }
        for (page, a, b) in SETTINGS {
            let best = search::score(&q, &search::fold(a)).max(search::score(&q, &search::fold(b)));
            if let Some(n) = best {
                let act = Act::Open(format!("ms-settings:{page}"));
                ranked.push((n - 15, act, item(tr(a, b).into(), tr("Configuración", "Settings"), "settings")));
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
                ranked.push((n - 25, act, item(tr(a, b).into(), tr("Equipo", "System"), glyph)));
            }
        }
        ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
        // Con aciertos claros, los de letras sueltas solo estorban.
        if ranked.first().is_some_and(|r| r.0 >= 250) {
            ranked.retain(|r| r.0 >= 150);
        }
        let mut out: Vec<(Act, Item)> = vec![];
        if let Some(r) = search::calculate(&h.query) {
            let how = tr("Intro para copiar", "Enter to copy");
            out.push((Act::Copy(r.clone()), item(format!("= {r}"), how, "calculator")));
        }
        out.extend(ranked.into_iter().take(40).map(|r| (r.1, r.2)));
        let address = self.settings.launcher.web.replacen("{}", &encode(h.query.trim()), 1);
        let title = format!("{} «{}»", tr("Buscar en la web", "Search the web for"), h.query.trim());
        out.push((Act::Open(address), item(title, tr("Navegador", "Browser"), "web")));
        let (acts, items) = out.into_iter().unzip();
        (acts, vec![Section { shape: Shape::Rows, items, ..Default::default() }])
    }

    /// Hace lo que toque con un elemento.
    pub(super) fn choose(&mut self, n: usize) {
        let act = self.home().and_then(|h| h.acts.get(n).cloned());
        match act {
            Some(Act::App(i)) => {
                let Some(id) = self.index.apps.get(i).map(|a| a.id.clone()) else { return };
                if let Some(h) = self.home() {
                    let (n, day) = h.uses.get(&id).copied().unwrap_or_default();
                    let today = today();
                    h.uses.insert(id.clone(), (faded(n, today.saturating_sub(day) as f32) + 1.0, today));
                    let saved = paths::save(USES, &h.uses);
                    self.report(saved);
                }
                self.close_panel(false);
                self.report(programs::open(&programs::address(&id)));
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

    /// Pliega o despliega un grupo.
    pub(super) fn fold(&mut self, group: Group) {
        let Some(h) = self.home() else { return };
        let mut folded: BTreeSet<Group> = Group::ALL.into_iter().filter(|g| h.saved.closed(*g)).collect();
        let open = folded.remove(&group);
        if !open {
            folded.insert(group);
        }
        h.saved.folded = Some(folded);
        h.selected = None;
        let saved = paths::save(SAVED, &h.saved);
        self.report(saved);
        self.fill_home(true);
        let now = self.now();
        let Some(h) = self.home().filter(|_| open) else { return };
        // Lo que se acaba de abrir sube para que se vea.
        let at = h.sections.iter().position(|s| s.fold.is_some_and(|f| f.group == group));
        if let Some(title) = at.map(|i| h.layout.titles[i]) {
            let rows = h.layout.items.iter().filter(|r| r.y >= title.bottom() - 0.5);
            let next = at.and_then(|i| h.layout.titles.get(i + 1)).map_or(f32::MAX, |t| t.y);
            let bottom = rows.map(|r| r.bottom()).filter(|b| *b <= next).fold(title.bottom(), f32::max);
            let from = h.scroll.at(now);
            h.slide(from.max(bottom + 10.0 - h.height).min(title.y), now, GLIDE);
        }
    }

    /// Menú de un programa: fijarlo, anclarlo o llevarlo a otro grupo.
    fn app_options(&mut self, n: usize, at: Option<(i32, i32)>) {
        const OPEN: usize = 1;
        const PIN: usize = 2;
        const FIRST: usize = 3;
        const BAR: usize = 4;
        const MOVE: usize = 10;
        let es = self.settings.spanish;
        let tr = |a: &'static str, b: &'static str| if es { a } else { b };
        let (index, bar) = (&self.index, self.pins.clone().unwrap_or_default());
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        let View::Launcher(h) = &mut p.view else { return };
        let Some(Act::App(i)) = h.acts.get(n) else { return };
        let Some(app) = index.apps.get(*i) else { return };
        let (id, group) = (app.id.clone(), h.saved.group(app));
        let has = |list: &[String]| list.iter().position(|p| p.eq_ignore_ascii_case(&id));
        let mut pins = h.saved.pins.clone().unwrap_or_else(|| bar.clone());
        let (pinned, in_bar) = (has(&pins), has(&bar).is_some());
        let mut entries = vec![Entry::Item(OPEN, tr("Abrir", "Open")), Entry::Line];
        entries.push(Entry::Item(
            PIN,
            if pinned.is_some() {
                tr("Quitar de fijados", "Unpin from start")
            } else {
                tr("Fijar en el inicio", "Pin to start")
            },
        ));
        if pinned.is_some_and(|i| i > 0) {
            entries.push(Entry::Item(FIRST, tr("Poner el primero", "Move to front")));
        }
        entries.push(Entry::Item(
            BAR,
            if in_bar { tr("Desanclar de la barra", "Unpin from bar") } else { tr("Anclar a la barra", "Pin to bar") },
        ));
        let groups = Group::ALL.iter().enumerate().map(|(k, g)| Entry::Check(MOVE + k, g.title(es), *g == group));
        entries.push(Entry::More(tr("Mover al grupo", "Move to group"), groups.collect()));

        let under = || p.surface.place_of(&Command::Pick(n)).map(|r| (r.x + 8, r.bottom()));
        let chosen = tray::popup(p.surface.hwnd, &entries, at.or_else(under));
        match chosen {
            OPEN => return self.choose(n),
            PIN | FIRST => {
                if let Some(i) = pinned {
                    pins.remove(i);
                }
                if chosen == FIRST {
                    pins.insert(0, id);
                } else if pinned.is_none() {
                    pins.push(id);
                }
                h.saved.pins = Some(pins);
            }
            BAR => {
                // Lo fijado deja de seguir a la barra en cuanto las dos son distintas.
                h.saved.pins = Some(pins);
                self.toggle_pin(&id);
            }
            _ => match Group::ALL.get(chosen.wrapping_sub(MOVE)) {
                Some(to) => drop(h.saved.groups.insert(id, *to)),
                None => return,
            },
        }
        let saved = self.home().map(|h| paths::save(SAVED, &h.saved));
        self.report(saved.unwrap_or(Ok(())));
        self.fill_home(true);
    }

    /// Ratón y teclado sobre el inicio.
    pub(super) fn on_home(&mut self, msg: u32, wp: usize, x: i32, y: i32) {
        let (now, main) = (self.now(), self.main);
        let quick = if self.pace() > 0.0 { GLIDE } else { 0.0 };
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        let View::Launcher(h) = &mut p.view else { return };
        let to = p.surface.scene.scrolled_to(y as f32 / p.surface.scale);
        match msg {
            WM_LBUTTONDOWN if p.surface.hit(x, y).is_some_and(|h| h.command == Command::Scrollbar) => {
                h.grabbed = true;
                let _ = unsafe { SetCapture(p.surface.hwnd) };
                h.slide(to.unwrap_or_default(), now, quick / 2.0);
            }
            WM_MOUSEMOVE if h.grabbed => h.slide(to.unwrap_or_default(), now, 0.0),
            WM_CAPTURECHANGED => h.grabbed = false,
            WM_LBUTTONUP if h.grabbed => {
                h.grabbed = false;
                let _ = unsafe { ReleaseCapture() };
            }
            WM_LBUTTONUP => {
                if let Some(c) = p.surface.hit(x, y).map(|h| h.command.clone()) {
                    self.panel_command(&c);
                }
            }
            WM_RBUTTONUP => {
                if let Some(Command::Pick(n)) = p.surface.hit(x, y).map(|h| h.command.clone()) {
                    self.app_options(n, None);
                }
            }
            WM_MOUSEWHEEL => {
                // Un giro rápido llega como un solo aviso de varias muescas: cuentan todas.
                let turns = -((wp >> 16) as i16 as f32) / WHEEL_DELTA as f32;
                let by = turns * (lines() * LINE).min(h.height);
                // Un panel táctil ya manda pasos pequeños y seguidos: se le sigue de cerca.
                let seconds = if turns.abs() < 1.0 { quick / 4.0 } else { quick };
                h.slide(h.scroll.goal() + by, now, seconds);
            }
            WM_CHAR => {
                let changed = match wp as u16 {
                    8 => h.query.pop().is_some(),
                    // Ctrl+Retroceso borra la última palabra.
                    0x7F => {
                        let kept = h.query.trim_end().rfind(' ').map_or(0, |i| i + 1);
                        h.query.truncate(kept);
                        true
                    }
                    0x16 => {
                        let text = paste(main);
                        h.query.extend(text.chars().filter(|c| !c.is_control()).take(200));
                        true
                    }
                    c if c < 0x20 => false,
                    c => {
                        let units: Vec<u16> = h.half.take().into_iter().chain([c]).collect();
                        if (0xD800..0xDC00).contains(&c) {
                            h.half = Some(c);
                        }
                        let text = String::from_utf16(&units).unwrap_or_default();
                        h.query.push_str(&text);
                        !text.is_empty()
                    }
                };
                if changed {
                    self.fill_home(false);
                }
            }
            WM_KEYDOWN => {
                let step = match VIRTUAL_KEY(wp as u16) {
                    VK_DOWN => Step::Down,
                    VK_UP => Step::Up,
                    VK_TAB if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 => Step::Left,
                    VK_TAB | VK_RIGHT => Step::Right,
                    VK_LEFT => Step::Left,
                    VK_NEXT => Step::Page(h.height),
                    VK_PRIOR => Step::Page(-h.height),
                    VK_HOME => Step::First,
                    VK_END => Step::Last,
                    VK_RETURN => return h.selected.into_iter().for_each(|i| self.choose(i)),
                    VK_APPS => return h.selected.into_iter().for_each(|i| self.app_options(i, None)),
                    _ => return,
                };
                if h.acts.is_empty() {
                    return;
                }
                // La primera pulsación solo marca por dónde se empieza.
                let i = h.selected.map_or(0, |i| h.layout.step(i, step));
                h.selected = Some(i);
                let by = h.layout.reveal(i, h.scroll.goal(), h.height);
                h.slide(by, now, quick * 0.8);
                self.refresh_panel();
            }
            _ => {}
        }
    }
}

/// Renglones que avanza la rueda, según la Configuración de Windows.
fn lines() -> f32 {
    let mut n = 3u32;
    let to = Some(&mut n as *mut u32 as _);
    let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, to, Default::default()) };
    n.clamp(1, 30) as f32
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
