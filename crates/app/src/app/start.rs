//! Inicio: lo fijado y lo más usado arriba, debajo todos los programas por grupos, y
//! la búsqueda.

use super::apps::image_id;
use super::menu::{About, At, Tweak, tool};
use super::panel::View;
use super::{App, T_FILES, WM_FILES};
use crate::files::Search;
use crate::index::{self, Index, Pictures};
use crate::programs::How;
use crate::surface::{Renderer, Surface};
use crate::usage::Usage;
use crate::win::{hwnd, id, wheel_lines};
use crate::{clipboard, paths, programs, region};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};
use tessera_core::anim::Track;
use tessera_core::catalog::{Group, faded};
use tessera_core::command::{Command, Power};
use tessera_core::files::{self, Found, Question};
use tessera_core::panels::Look;
use tessera_core::search;
use tessera_core::start::{self, Fold, Item, Layout, Section, Shape, Start, Step};
use tessera_core::ui::Scene;
use windows::Win32::Foundation::*;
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
/// Programas que se enseñan cuando hay archivos debajo.
const FEW: usize = 8;
/// Desde aquí un acierto es claro; por debajo son letras salteadas.
const CLEAR: i32 = 150;
/// Lo que espera Intro a los archivos, en milisegundos.
const RUSH: u32 = 2000;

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
    File(Found),
    /// Donde se enciende la búsqueda de Windows.
    Services,
}

/// Lo que falta por llegar de los archivos.
#[derive(Clone, Copy, PartialEq)]
enum Due {
    Nothing,
    /// Solo los que salgan al mirar todos los nombres, que van detrás.
    Loose,
    All,
}

impl Act {
    /// Lo que lo distingue de los demás aunque cambie la lista.
    fn key(&self, index: &Index) -> String {
        match self {
            Act::App(i) => index.apps.get(*i).map_or(String::new(), |a| a.id.clone()),
            Act::Open(text) | Act::Copy(text) => text.clone(),
            Act::Run(c) => format!("{c:?}"),
            Act::File(f) => f.path.clone(),
            Act::Services => String::new(),
        }
    }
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
    /// Quien busca los archivos, desde que se escriben dos letras hasta que se cierra el inicio.
    search: Option<Search>,
    /// Los de la última respuesta. Mientras llega la siguiente se enseñan los que aún encajan.
    found: Vec<Found>,
    /// La búsqueda de Windows está apagada.
    off: bool,
    /// Número de la última pregunta y lo que falta de su respuesta.
    asked: u32,
    due: Due,
    /// Lo que falta no va a cambiar lo primero.
    sure: bool,
    /// Lo que se eligió con las flechas.
    chosen: Option<String>,
    /// Se pulsó Intro sin esperar a los archivos.
    entered: bool,
    /// Hay un botón del ratón pulsado.
    held: bool,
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
            search: None,
            found: vec![],
            off: false,
            asked: 0,
            due: Due::Nothing,
            sure: false,
            chosen: None,
            entered: false,
            held: false,
        }
    }

    /// La lista se está moviendo.
    pub fn moving(&self) -> bool {
        self.sliding
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Pregunta por los archivos de lo que hay escrito.
    fn ask(&self, now: bool) -> bool {
        let q = Question { n: self.asked, text: self.query.trim().into(), now };
        self.search.as_ref().is_some_and(|s| s.ask(q).is_ok())
    }

    /// Lo primero ya no va a cambiar.
    fn settled(&self) -> bool {
        self.due == Due::Nothing || self.sure
    }

    /// Lo que se elige solo: lo primero, salvo que pueda ejecutar algo o no sea un resultado.
    fn first(&self) -> Option<usize> {
        match self.acts.first()? {
            Act::File(f) if f.runs => None,
            Act::Services => Some(1),
            _ => Some(0),
        }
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
                r.add_image(image, p);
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
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        index: &Index,
        k: &Look,
        (es, files): (bool, bool),
        r: &Renderer,
        room: f32,
        scale: f32,
        now: f64,
    ) -> Drawn {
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
            spanish: es,
            files,
            confirm: self.confirm,
            loading: index.apps.is_empty(),
        };
        start::start(&view, k, r)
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
            "files": {
                "pid": self.search.as_ref().and_then(Search::pid),
                "pending": self.due != Due::Nothing,
                "off": self.off,
            },
        })
    }
}

type Drawn = ((f32, f32), Scene);
/// Qué hace cada elemento, cómo se enseñan y si lo que falta no cambia lo primero.
type Shown = (Vec<Act>, Vec<Section>, bool);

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
            let (acts, sections, sure) = if h.searching() { self.results(h) } else { self.groups(h) };
            h.layout = start::layout(&sections);
            (h.acts, h.sections, h.sure, h.confirm) = (acts, sections, sure, None);
            h.pictures = None;
            h.selected = match &h.chosen {
                _ if !h.searching() => h.selected.filter(|i| keep && *i < h.acts.len()),
                Some(k) => h.acts.iter().position(|a| a.key(&self.index) == *k),
                None => h.first(),
            };
            if keep {
                // Puede haber encogido, o haber entrado algo por encima de lo elegido.
                let goal = h.scroll.goal();
                let mine = h.selected.filter(|_| h.chosen.is_some());
                let to = mine.map_or(goal, |i| h.layout.reveal(i, goal, h.height)).min(h.layout.most(h.height));
                if to != goal {
                    h.scroll = Track::new(to);
                }
            } else {
                h.scroll = Track::new(0.0);
            }
            h.sliding = true;
        }
        self.panel = Some(p);
        self.refresh_panel();
    }

    /// Pregunta por los archivos de lo que se acaba de escribir.
    fn look_for_files(&mut self) {
        self.stop_timer(T_FILES);
        let (on, main) = (self.settings.launcher.files, id(self.main));
        let Some(h) = self.home() else { return };
        (h.chosen, h.entered, h.due) = (None, false, Due::Nothing);
        if !on || !files::enough(&h.query) {
            return;
        }
        let wake = move || {
            let _ = unsafe { PostMessageW(Some(hwnd(main)), WM_FILES, WPARAM(0), LPARAM(0)) };
        };
        h.search.get_or_insert_with(|| Search::open(std::env::current_exe().unwrap_or_default(), wake));
        h.asked += 1;
        // Si no arranca o se cae, quedan los programas y la web hasta que se vuelva a abrir.
        if h.ask(false) {
            h.due = Due::All;
        }
    }

    /// Recoge la respuesta que haya. Con un botón del ratón pulsado, al soltarlo: lo que hay
    /// debajo no puede cambiar a mitad de un clic.
    pub(super) fn files_found(&mut self) {
        let Some(h) = self.home().filter(|h| !h.held) else { return };
        let Some(a) = h.search.as_ref().and_then(Search::answer) else { return };
        if a.n == h.asked {
            h.due = if a.more { Due::Loose } else { Due::Nothing };
        }
        h.off = a.off;
        // Los de antes no se van y vuelven mientras falte una parte.
        h.found = if a.more { files::join(a.found, std::mem::take(&mut h.found)) } else { a.found };
        // Se borró lo escrito mientras buscaba.
        if !h.searching() {
            return;
        }
        self.fill_home(true);
        // Ahora mismo: un clic que ya venga de camino elige en lo que se ve.
        self.show_panel();
        if self.home().is_some_and(|h| h.settled()) {
            self.enter_now();
        }
    }

    /// Intro. Si los archivos pueden cambiar lo primero, les da un momento para llegar.
    fn enter(&mut self) {
        let Some(h) = self.home() else { return };
        if !h.settled() && h.chosen.is_none() {
            if !std::mem::replace(&mut h.entered, true) {
                h.ask(true);
                self.timer(T_FILES, RUSH);
            }
        } else if let Some(i) = h.selected {
            self.choose(i);
        }
    }

    /// Han llegado los que esperaba Intro, o no llegan.
    pub(super) fn enter_now(&mut self) {
        self.stop_timer(T_FILES);
        let Some(h) = self.home() else { return };
        if std::mem::take(&mut h.entered)
            && let Some(i) = h.selected
        {
            self.choose(i);
        }
    }

    /// Fijados, más usados y todos los programas por grupos.
    fn groups(&self, h: &Home) -> Shown {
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
        (acts, out, false)
    }

    fn app_item(&self, i: usize) -> Item {
        let app = &self.index.apps[i];
        let detail = if self.settings.spanish { "Programa" } else { "App" };
        let image = Some(image_id(&app.id.to_lowercase()));
        Item { title: app.name.clone(), detail: detail.into(), image, glyph: "window" }
    }

    /// Programas, páginas de Configuración, órdenes, cuentas, archivos y la web.
    fn results(&self, h: &Home) -> Shown {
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
        let sum = search::calculate(&h.query, region::marks(), es);
        let clear = sum.is_some() || ranked.first().is_some_and(|r| r.0 >= CLEAR);

        let mut found: Vec<(Act, Item)> = vec![];
        let looks = self.settings.launcher.files && files::enough(&h.query);
        if looks {
            let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
            let best = files::rank(&h.query, &h.found, now).into_iter().take(files::SHOWN).map(|i| &h.found[i]);
            found.extend(best.map(|f| (Act::File(f.clone()), files::row(f))));
        }
        // Lo que venga suelto va detrás de lo que haya.
        let sure = clear || (h.due == Due::Loose && !(ranked.is_empty() && found.is_empty()));
        // Con aciertos claros, los de letras salteadas solo estorban.
        let solid = |(act, _): &(Act, Item)| matches!(act, Act::File(f) if !f.loose);
        if found.iter().any(solid) || ranked.first().is_some_and(|r| r.0 >= 250) {
            ranked.retain(|r| r.0 >= CLEAR);
        }
        let most = if found.is_empty() { 40 } else { FEW };
        // Con un programa claro no hace falta decirlo en cada búsqueda.
        if looks && h.off && !clear {
            let text = tr("La búsqueda de Windows está apagada", "Windows Search is turned off");
            found.push((Act::Services, item(text.into(), tr("Abrir Servicios", "Open Services"), "settings")));
        }
        let mut out: Vec<(Act, Item)> = vec![];
        if let Some((shown, copied)) = sum {
            let how = tr("Intro para copiar", "Enter to copy");
            out.push((Act::Copy(copied), item(format!("= {shown}"), how, "calculator")));
        }
        out.extend(ranked.into_iter().take(most).map(|r| (r.1, r.2)));
        let address = search::address(&self.settings.launcher.web, h.query.trim());
        let title = format!("{} «{}»", tr("Buscar en la web", "Search the web for"), h.query.trim());
        let web = (Act::Open(address), item(title, tr("Navegador", "Browser"), "web"));
        let parts = if found.is_empty() {
            out.push(web);
            vec![("", out)]
        } else {
            vec![("", out), (tr("Archivos", "Files"), found), ("", vec![web])]
        };
        let (mut acts, mut sections) = (vec![], vec![]);
        for (title, list) in parts.into_iter().filter(|(_, list)| !list.is_empty()) {
            let (does, items): (Vec<_>, _) = list.into_iter().unzip();
            acts.extend(does);
            sections.push(Section { title: title.into(), shape: Shape::Rows, items, ..Default::default() });
        }
        (acts, sections, sure)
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
                self.report(self.open(How::Normal, &programs::address(&id)));
            }
            Some(Act::Open(target)) => {
                self.close_panel(false);
                self.report(self.open(How::Normal, &target));
            }
            Some(Act::Copy(text)) => {
                clipboard::copy(self.main, &text);
                self.close_panel(true);
            }
            Some(Act::Run(c)) => self.panel_command(&c),
            Some(Act::File(f)) => {
                self.close_panel(false);
                self.report(self.open(How::Normal, &f.path));
            }
            Some(Act::Services) => {
                self.close_panel(false);
                self.report(self.open(How::Normal, &tool("services.msc")));
            }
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

    /// Menú de un programa: fijarlo, anclarlo, llevarlo a otro grupo… O de un archivo.
    pub(super) fn home_menu(&mut self, n: usize, at: Option<At>) {
        let Some(p) = &self.panel else { return };
        let View::Launcher(h) = &p.view else { return };
        let about = match h.acts.get(n) {
            Some(Act::App(i)) => self.index.apps.get(*i).map(|a| About::Installed(a.id.clone())),
            Some(Act::File(f)) => Some(About::File(f.path.clone())),
            _ => None,
        };
        let under = p.surface.place_of(&Command::Pick(n)).map(|r| At::Point(r.x + 8, r.bottom()));
        if let (Some(about), Some(at)) = (about, at.or(under)) {
            self.open_menu(about, at);
        }
    }

    /// Grupo de un programa y su puesto entre los fijados, si está.
    pub(super) fn home_place(&self, id: &str) -> Option<(Group, Option<usize>)> {
        let Some(View::Launcher(h)) = self.panel.as_ref().map(|p| &p.view) else { return None };
        let app = &self.index.apps[self.index.by_id(id)?];
        let pins = h.saved.pins.as_ref().or(self.pins.as_ref());
        let at = pins.and_then(|p| p.iter().position(|p| p.eq_ignore_ascii_case(id)));
        Some((h.saved.group(app), at))
    }

    /// Hace lo que se eligió en el menú de un programa.
    pub(super) fn tweak_home(&mut self, id: &str, what: Tweak) {
        let (index, bar) = (&self.index, self.pins.clone().unwrap_or_default());
        let Some(p) = self.panel.as_mut().filter(|p| !p.closing) else { return };
        let View::Launcher(h) = &mut p.view else { return };
        let mut pins = h.saved.pins.clone().unwrap_or(bar);
        let at = pins.iter().position(|p| p.eq_ignore_ascii_case(id));
        match what {
            Tweak::Open => {
                let same = |a: &Act| matches!(a, Act::App(i) if index.apps.get(*i).is_some_and(|a| a.id == id));
                return h.acts.iter().position(same).into_iter().for_each(|n| self.choose(n));
            }
            Tweak::Pin(_) | Tweak::First => {
                at.map(|i| pins.remove(i));
                match what {
                    Tweak::First => pins.insert(0, id.into()),
                    Tweak::Pin(true) => pins.push(id.into()),
                    _ => {}
                }
                h.saved.pins = Some(pins);
            }
            Tweak::Bar => {
                // Lo fijado deja de seguir a la barra en cuanto las dos son distintas.
                h.saved.pins = Some(pins);
                self.toggle_pin(id);
            }
            Tweak::Group(to) => drop(h.saved.groups.insert(id.into(), to)),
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
            WM_LBUTTONDOWN => {
                h.held = true;
                let _ = unsafe { SetCapture(p.surface.hwnd) };
                if p.surface.hit(x, y).is_some_and(|h| h.command == Command::Scrollbar) {
                    h.grabbed = true;
                    h.slide(to.unwrap_or_default(), now, quick / 2.0);
                }
            }
            WM_MOUSEMOVE if h.grabbed => h.slide(to.unwrap_or_default(), now, 0.0),
            WM_CAPTURECHANGED => {
                (h.held, h.grabbed) = (false, false);
                self.files_found();
            }
            WM_LBUTTONUP => {
                let on = p.surface.hit(x, y).map(|h| h.command.clone()).filter(|_| !h.grabbed);
                (h.held, h.grabbed) = (false, false);
                let _ = unsafe { ReleaseCapture() };
                on.into_iter().for_each(|c| self.panel_command(&c));
                self.files_found();
            }
            WM_MOUSEWHEEL => {
                // Un giro rápido llega como un solo aviso de varias muescas: cuentan todas.
                let turns = -((wp >> 16) as i16 as f32) / WHEEL_DELTA as f32;
                let by = turns * (wheel_lines() * LINE).min(h.height);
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
                        let text = clipboard::paste(main, clipboard::LINE);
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
                    self.look_for_files();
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
                    VK_RETURN => return self.enter(),
                    VK_APPS => return h.selected.into_iter().for_each(|i| self.home_menu(i, None)),
                    _ => return,
                };
                if h.acts.is_empty() {
                    return;
                }
                // La primera pulsación solo marca por dónde se empieza.
                let i = h.selected.map_or(0, |i| h.layout.step(i, step));
                h.selected = Some(i);
                (h.chosen, h.entered) = (h.acts.get(i).map(|a| a.key(&self.index)), false);
                let by = h.layout.reveal(i, h.scroll.goal(), h.height);
                h.slide(by, now, quick * 0.8);
                self.refresh_panel();
            }
            _ => {}
        }
    }
}
