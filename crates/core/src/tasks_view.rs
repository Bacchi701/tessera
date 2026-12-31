//! Cómo se ve el Administrador de tareas y qué se puede pulsar en él, en puntos.

use std::ops::Range;

use crate::columns::Columns;
use crate::command::Command;
use crate::panels::{Look, glyph};
use crate::table::{Column, Key, List, Row, Sheet, Sort, View};
use crate::ui::{Align, HISTORY, Measure, Op, RectF, Scene, Scroll};
use crate::{services, tasks, usage};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Processes,
    Performance,
    History,
    Startup,
    Users,
    Details,
    Services,
}

impl Tab {
    /// En el orden de la columna, que es el de Windows.
    pub const ALL: [Tab; 7] =
        [Tab::Processes, Tab::Performance, Tab::History, Tab::Startup, Tab::Users, Tab::Details, Tab::Services];

    /// Con qué nombre se recuerda.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Processes => "processes",
            Tab::Performance => "performance",
            Tab::History => "history",
            Tab::Startup => "startup",
            Tab::Users => "users",
            Tab::Details => "details",
            Tab::Services => "services",
        }
    }

    pub fn named(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name() == name)
    }

    /// Las columnas de las que son una lista. En las de programas, las que se hayan elegido.
    pub fn sheet(self, own: &Columns) -> Option<Sheet<'_>> {
        match self {
            Tab::Processes => Some(own.sheet(("Nombre", "Name"))),
            Tab::History => Some(usage::SHEET),
            Tab::Users => Some(own.sheet(("Usuario", "User"))),
            Tab::Details => Some(tasks::DETAILS),
            Tab::Services => Some(services::SHEET),
            Tab::Performance | Tab::Startup => None,
        }
    }

    pub fn is_list(self) -> bool {
        !matches!(self, Tab::Performance | Tab::Startup)
    }

    /// Su símbolo, y cómo se llama en español y en inglés.
    fn label(self) -> (&'static str, (&'static str, &'static str)) {
        match self {
            Tab::Processes => ("list", ("Procesos", "Processes")),
            Tab::Performance => ("tasks", ("Rendimiento", "Performance")),
            Tab::History => ("history", ("Historial", "App history")),
            Tab::Startup => ("run", ("Inicio", "Startup")),
            Tab::Users => ("people", ("Usuarios", "Users")),
            Tab::Details => ("details", ("Detalles", "Details")),
            Tab::Services => ("service", ("Servicios", "Services")),
        }
    }
}

/// Lo que responde a [`Command::Pick`], por posición.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    Sort(Sort),
    Row(Key),
    /// Despliega o pliega una fila.
    Fold(Key),
    /// El botón de arriba.
    Main,
    Switch(usize),
    Link(&'static str),
}

/// Lo que hace el botón de arriba con la fila elegida.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Button {
    pub icon: &'static str,
    pub text: &'static str,
    pub danger: bool,
    pub on: bool,
}

/// Una página que es una lista con columnas.
pub struct Table<'a> {
    pub tab: Tab,
    pub sheet: Sheet<'a>,
    pub list: &'a List,
    pub view: &'a View,
    pub selected: Option<&'a Key>,
    pub button: Button,
    /// Lo que se cuenta abajo.
    pub note: &'a str,
    /// Qué se dice mientras no hay nada que enseñar.
    pub empty: &'a str,
    /// El icono de un programa por su ruta, si ya se tiene.
    pub images: &'a dyn Fn(&str) -> Option<u64>,
}

const PAD: f32 = 12.0;
/// Barra de arriba, con el filtro y «Finalizar tarea».
const TOP: f32 = 56.0;
const HEAD: f32 = 46.0;
const FOOT: f32 = 28.0;
const TITLE: f32 = 32.0;
const ROW: f32 = 32.0;
/// Sitio de la marca de desplazamiento.
const MARGIN: f32 = 12.0;

/// Por debajo de esto la columna de páginas enseña solo los símbolos.
const WIDE: f32 = 720.0;

/// Lo que ocupa la columna de páginas.
fn side(w: f32) -> f32 {
    if w < WIDE { 48.0 } else { 176.0 }
}

/// La ventana que hace falta para que la lista mida tanto, y desde la que ya no mide menos: al ensancharla, la columna
/// de páginas crece de golpe.
pub fn window_for(wide: f32) -> f32 {
    let around = |w: f32| side(w) + PAD + MARGIN;
    if wide + around(WIDE) <= WIDE { wide + around(0.0) } else { wide + around(WIDE) }
}

/// El hueco de la lista.
fn clip(room: (f32, f32)) -> RectF {
    let x = side(room.0) + PAD;
    let y = TOP + HEAD;
    RectF::new(x, y, (room.0 - x - MARGIN).max(0.0), (room.1 - y - FOOT).max(0.0))
}

/// Lo que hay por encima de una fila.
fn above(l: &List, n: usize) -> f32 {
    ROW * n as f32 + TITLE * l.titles.iter().filter(|(at, _)| *at <= n).count() as f32
}

fn place(l: &List, n: usize, c: RectF) -> RectF {
    RectF::new(c.x, c.y + above(l, n), c.w, ROW)
}

/// Dónde está una fila dentro de la lista.
pub fn place_of(l: &List, n: usize, room: (f32, f32)) -> Option<RectF> {
    (n < l.rows.len()).then(|| place(l, n, clip(room)))
}

/// Las filas que asoman por un hueco que empieza en `from` y mide `high`.
fn between(l: &List, from: f32, high: f32) -> Range<usize> {
    let n = l.rows.len();
    let start = (0..n).find(|i| above(l, *i) + ROW > from).unwrap_or(n);
    let end = (start..n).find(|i| above(l, *i) >= from + high).unwrap_or(n);
    start..end
}

/// Las filas que se ven, para pedir solo sus iconos.
pub fn seen(l: &List, room: (f32, f32), by: f32) -> Range<usize> {
    between(l, by, clip(room).h)
}

/// El fondo de la ventana y la columna de páginas.
pub fn pages(tab: Tab, room: (f32, f32), spanish: bool, k: &Look, acts: &mut Vec<Act>) -> Scene {
    let mut s = Scene::default();
    s.rect(RectF::new(0.0, 0.0, room.0, room.1), 0.0, k.background);
    let w = side(room.0);
    // En una ventana baja se juntan un poco.
    let pitch = ((room.1 - 2.0 * PAD) / Tab::ALL.len() as f32).clamp(24.0, 40.0);
    for (i, page) in Tab::ALL.into_iter().enumerate() {
        let (icon, label) = page.label();
        let r = RectF::new(6.0, PAD + pitch * i as f32, w - 12.0, pitch - 4.0);
        pick(&mut s, acts, r, 8.0, Act::Tab(page));
        if page == tab {
            s.rect(r, 8.0, k.text.faded(0.08));
            s.rect(RectF::new(r.x, r.y + 10.0, 3.0, r.h - 20.0), 1.5, k.accent);
        }
        s.text(RectF::new(r.x, r.y, 36.0, r.h), glyph(icon), &k.symbols(15.0), k.text, Align::Center);
        if w > 100.0 {
            let label = if spanish { label.0 } else { label.1 };
            s.text(RectF::new(r.x + 42.0, r.y, r.w - 46.0, r.h), label, &k.font(13.0, 400), k.text, Align::Left);
        }
    }
    s
}

fn pick(s: &mut Scene, acts: &mut Vec<Act>, r: RectF, radius: f32, act: Act) {
    s.click(r, radius, Command::Pick(acts.len()));
    acts.push(act);
}

/// Dónde se escribe en una columna: las cifras a la derecha, y lo demás a la izquierda.
fn within(c: &Column, x: f32) -> (RectF, Align) {
    if c.figure {
        (RectF::new(x + 4.0, 0.0, c.wide - 12.0, 0.0), Align::Right)
    } else {
        (RectF::new(x + 12.0, 0.0, c.wide - 16.0, 0.0), Align::Left)
    }
}

pub fn table(t: &Table, room: (f32, f32), by: f32, k: &Look, m: &dyn Measure) -> (Scene, Vec<Act>) {
    let mut acts = Vec::new();
    let mut s = pages(t.tab, room, t.view.spanish, k, &mut acts);
    let area = clip(room);

    // Filtro y botón.
    let b = t.button;
    let short = room.0 < 560.0;
    let font = k.font(13.0, 500);
    let bw = if short { 38.0 } else { m.text(b.text, &font).0 + 50.0 };
    let button = RectF::new(area.right() - bw, 10.0, bw, 36.0);
    if b.on {
        pick(&mut s, &mut acts, button, 8.0, Act::Main);
    }
    let strong = if b.danger { k.danger } else { k.text };
    s.rect(button, 8.0, if b.on && b.danger { k.danger.faded(0.2) } else { k.card });
    let color = if b.on { strong } else { k.dim.faded(0.6) };
    s.text(RectF::new(button.x, button.y, 38.0, 36.0), glyph(b.icon), &k.symbols(13.0), color, Align::Center);
    if !short {
        s.text(RectF::new(button.x + 36.0, button.y, bw - 44.0, 36.0), b.text, &font, color, Align::Left);
    }
    let field = RectF::new(area.x, 10.0, (button.x - 10.0 - area.x).min(420.0), 36.0);
    s.rect(field, 8.0, k.card);
    let icon = RectF::new(field.x, field.y, 36.0, 36.0);
    s.text(icon, glyph("search"), &k.symbols(13.0), k.dim, Align::Center);
    let at = RectF::new(field.x + 38.0, field.y, field.w - 48.0, field.h);
    let font = k.font(13.0, 400);
    let mut shown = t.view.filter.as_str();
    if shown.is_empty() {
        s.text(at, t.view.tr(t.sheet.hint), &font, k.dim, Align::Left);
    } else {
        // Se ve siempre el final, que es donde se escribe.
        while m.text(shown, &font).0 > at.w {
            let mut c = shown.chars();
            c.next();
            shown = c.as_str();
        }
        s.text(at, shown, &font, k.text, Align::Left);
        let x = (at.x + m.text(shown, &font).0 + 1.0).min(at.right());
        s.rect(RectF::new(x, at.y + 10.0, 1.5, at.h - 20.0), 0.0, k.accent);
    }

    // Cabecera: por qué se ordena y, si suma algo, el total.
    let columns = t.sheet.shown(room.0);
    let name_w = area.w - columns.iter().map(|(_, c)| c.wide).sum::<f32>();
    let head = |x: f32, w: f32| RectF::new(x, TOP, w, HEAD - 6.0);
    let mark = |s: &mut Scene, sort: Sort, r: RectF| {
        if t.view.sort == sort {
            let at = RectF::new(r.x + (r.w - 12.0) / 2.0, r.y - 1.0, 12.0, 8.0);
            s.text(at, glyph(if t.view.up { "up" } else { "down" }), &k.symbols(7.0), k.ink(), Align::Center);
        }
    };
    let r = head(area.x, name_w);
    pick(&mut s, &mut acts, r, 6.0, Act::Sort(Sort::Name));
    mark(&mut s, Sort::Name, r);
    let line = RectF::new(r.x + 34.0, r.y + 19.0, r.w - 38.0, 18.0);
    s.text(line, t.view.tr(t.sheet.name), &k.font(12.0, 400), k.dim, Align::Left);
    let mut x = area.x + name_w;
    for (i, c) in &columns {
        let r = head(x, c.wide);
        pick(&mut s, &mut acts, r, 6.0, Act::Sort(c.sort));
        mark(&mut s, c.sort, r);
        let (at, align) = within(c, x);
        let line = |dy: f32| RectF { y: r.y + dy, h: 18.0, ..at };
        if let Some(total) = t.list.totals.get(*i).filter(|t| !t.is_empty()) {
            s.text(line(4.0), total.as_str(), &k.font(12.5, 600), k.text, align);
        }
        s.text(line(19.0), t.view.tr(c.title), &k.font(12.0, 400), k.dim, align);
        x += c.wide;
    }
    s.rect(RectF::new(area.x, TOP + HEAD - 3.0, area.w, 1.0), 0.0, k.text.faded(0.08));

    // Filas: solo las que se ven y las de alrededor, que asoman al moverse la lista antes de que
    // se vuelva a dibujar.
    let l = t.list;
    if l.rows.is_empty() {
        let text = if t.view.filter.is_empty() { t.empty } else { t.view.tr(("Sin resultados", "No results")) };
        let r = RectF::new(area.x, area.y, area.w, 60.0f32.min(area.h));
        s.text(r, text, &k.font(14.0, 400), k.dim, Align::Center);
    } else {
        s.list(Scroll { clip: area, by, long: above(l, l.rows.len()) });
        let near = between(l, by - area.h / 2.0, 2.0 * area.h);
        for (n, title) in l.titles.iter().filter(|(n, _)| near.contains(n)) {
            let r = RectF::new(area.x + 8.0, place(l, *n, area).y - TITLE, area.w - 16.0, TITLE);
            s.text(r, title.as_str(), &k.font(12.5, 600), k.text.faded(0.85), Align::Left);
        }
        for n in near {
            row(&mut s, &mut acts, t, &l.rows[n], place(l, n, area), &columns, k);
        }
        s.end_list(k.text.faded(0.25));
    }
    let foot = RectF::new(area.x + 8.0, room.1 - FOOT, area.w - 16.0, FOOT);
    s.text(foot, t.note, &k.font(12.0, 400), k.dim, Align::Left);
    (s, acts)
}

/// Una fila. Dibuja siempre la misma cantidad de piezas, aunque algunas no se vean: así, de una
/// lectura a otra solo se repinta lo que cambia.
fn row(s: &mut Scene, acts: &mut Vec<Act>, t: &Table, row: &Row, r: RectF, columns: &[(usize, Column)], k: &Look) {
    let cell = RectF::new(r.x, r.y + 1.0, r.w, r.h - 2.0);
    pick(s, acts, cell, 6.0, Act::Row(row.key.clone()));
    s.rect(cell, 6.0, k.accent.faded(if t.selected == Some(&row.key) { 0.24 } else { 0.0 }));
    let arrow = RectF::new(r.x + 2.0, r.y + 3.0, 24.0, r.h - 6.0);
    let folds = row.depth == 0 && row.ids.len() > 1;
    if folds {
        pick(s, acts, arrow, 6.0, Act::Fold(row.key.clone()));
    }
    let shape = if !folds {
        ""
    } else if row.open {
        "down"
    } else {
        "forward"
    };
    s.text(arrow, glyph(shape), &k.symbols(9.0), k.dim, Align::Center);
    let icon = RectF::new(r.x + 30.0 + 22.0 * row.depth as f32, r.y + (r.h - 18.0) / 2.0, 18.0, 18.0);
    match (t.images)(&row.path) {
        Some(image) => s.ops.push(Op::Image { rect: icon, image, alpha: 1.0 }),
        None => {
            let (shape, color) = match row.key {
                Key::Session(_) => ("user", k.text),
                Key::Service(_) if row.faint => ("service", k.dim),
                Key::Service(_) => ("service", k.ink()),
                _ => ("window", k.dim),
            };
            s.text(icon, glyph(shape), &k.symbols(13.0), color, Align::Center);
        }
    }
    let figures: f32 = columns.iter().map(|(_, c)| c.wide).sum();
    let x = icon.right() + 10.0;
    let mut name = row.name.clone();
    if row.ids.len() > 1 {
        name += &format!(" ({})", row.ids.len());
    }
    if row.hung {
        name += t.view.tr((" · No responde", " · Not responding"));
    }
    let label = RectF::new(x, r.y, (r.right() - figures - x - 4.0).max(0.0), r.h);
    let color = if row.hung {
        k.danger
    } else if row.faint {
        k.dim
    } else {
        k.text
    };
    s.text(label, name, &k.font(13.0, 400), color, Align::Left);
    let mut x = r.right() - figures;
    for (i, c) in columns {
        let cell = row.cells.get(*i);
        let heat = cell.map_or(0.0, |c| c.heat);
        let strength = if heat > 0.0 { 0.06 + 0.36 * heat } else { 0.0 };
        s.rect(RectF::new(x + 2.0, r.y + 3.0, c.wide - 4.0, r.h - 6.0), 5.0, k.accent.faded(strength));
        let (at, align) = within(c, x);
        let color = if heat > 0.0 { k.text } else { k.dim };
        let text = cell.map_or("", |c| c.text.as_str());
        s.text(RectF { y: r.y, h: r.h, ..at }, text, &k.font(12.5, 400), color, align);
        x += c.wide;
    }
}

/// Un medidor de la página Rendimiento.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    pub title: String,
    /// Lo que marca ahora.
    pub value: String,
    pub detail: String,
    /// El último minuto, de 0 a 1.
    pub history: Vec<f32>,
    /// Quién lo está usando y cuánto.
    pub lines: Vec<(String, String)>,
}

pub fn performance(meters: &[Meter], room: (f32, f32), by: f32, spanish: bool, k: &Look) -> (Scene, Vec<Act>) {
    let mut acts = Vec::new();
    let mut s = pages(Tab::Performance, room, spanish, k, &mut acts);
    let x = side(room.0) + PAD;
    let area = RectF::new(x, PAD, room.0 - x - MARGIN, room.1 - 2.0 * PAD);
    let columns = if area.w >= 640.0 { 2 } else { 1 };
    let gap = 10.0;
    let w = (area.w - gap * (columns - 1) as f32) / columns as f32;
    let height = |m: &Meter| 158.0 + 22.0 * m.lines.len() as f32;
    let row_height = |row: &[Meter]| row.iter().map(height).fold(0.0, f32::max);
    let long: f32 = meters.chunks(columns).map(|r| row_height(r) + gap).sum();
    s.list(Scroll { clip: area, by, long });
    let mut y = area.y;
    for row in meters.chunks(columns) {
        let h = row_height(row);
        for (i, m) in row.iter().enumerate() {
            let r = RectF::new(area.x + (w + gap) * i as f32, y, w, h);
            s.rect(r, 10.0, k.card);
            let line = |dy: f32, h: f32| RectF::new(r.x + 14.0, r.y + dy, r.w - 28.0, h);
            let left = RectF { w: (r.w - 28.0) * 0.6, ..line(10.0, 22.0) };
            s.text(left, m.title.as_str(), &k.font(13.5, 600), k.text, Align::Left);
            let right = RectF::new(left.right(), left.y, r.right() - 14.0 - left.right(), left.h);
            s.text(right, m.value.as_str(), &k.font(13.5, 600), k.accent.mix(k.text, 0.45), Align::Right);
            s.text(line(32.0, 18.0), m.detail.as_str(), &k.font(12.0, 400), k.dim, Align::Left);
            let g = line(60.0, 84.0);
            s.rect(g, 6.0, k.text.faded(0.05));
            if m.history.len() > 1 {
                let step = g.w / (HISTORY - 1) as f32;
                let from = g.right() - step * (m.history.len() - 1) as f32;
                let point = |(i, v): (usize, &f32)| {
                    (from + step * i as f32, g.bottom() - 1.0 - (g.h - 2.0) * v.clamp(0.0, 1.0))
                };
                let points = m.history.iter().enumerate().map(point).collect();
                s.ops.push(Op::Graph { points, base: g.bottom(), color: k.accent });
            }
            for (n, (who, what)) in m.lines.iter().enumerate() {
                let l = line(150.0 + 22.0 * n as f32, 22.0);
                s.text(RectF { w: l.w * 0.7, ..l }, who.as_str(), &k.font(12.0, 400), k.text, Align::Left);
                let at = RectF::new(l.x + l.w * 0.7, l.y, l.w * 0.3, l.h);
                s.text(at, what.as_str(), &k.font(12.0, 400), k.dim, Align::Right);
            }
        }
        y += h + gap;
    }
    s.end_list(k.text.faded(0.25));
    (s, acts)
}

/// Un programa de la página Inicio.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub on: bool,
    /// Lo pone un administrador, o Windows lo guarda de una forma que no se conoce.
    pub fixed: bool,
}

const ENTRY: f32 = 54.0;

pub fn startup(all: &[Entry], note: &str, room: (f32, f32), by: f32, spanish: bool, k: &Look) -> (Scene, Vec<Act>) {
    let mut acts = Vec::new();
    let mut s = pages(Tab::Startup, room, spanish, k, &mut acts);
    let tr = |es: &'static str, en: &'static str| if spanish { es } else { en };
    let x = side(room.0) + PAD;
    let area = RectF::new(x, 44.0, room.0 - x - MARGIN, room.1 - 44.0 - FOOT);
    let head = RectF::new(area.x + 4.0, 10.0, area.w - 8.0, 28.0);
    s.text(
        head,
        tr("Programas que se abren con Windows", "Apps that open with Windows"),
        &k.font(14.0, 600),
        k.text,
        Align::Left,
    );
    s.list(Scroll { clip: area, by, long: ENTRY * (all.len() + 1) as f32 });
    for (i, e) in all.iter().enumerate() {
        let r = RectF::new(area.x, area.y + ENTRY * i as f32, area.w, ENTRY - 6.0);
        s.rect(r, 8.0, k.card);
        let end = 76.0;
        let line = |dy: f32| RectF::new(r.x + 14.0, r.y + dy, r.w - 28.0 - end, 20.0);
        s.text(line(5.0), e.name.as_str(), &k.font(13.0, 500), k.text, Align::Left);
        let below = if e.fixed {
            tr("Para todo el equipo: lo cambia un administrador", "For the whole computer: an administrator changes it")
        } else {
            e.command.as_str()
        };
        s.text(line(24.0), below, &k.font(11.5, 400), k.dim, Align::Left);
        let at = RectF::new(r.right() - 58.0, r.y + (r.h - 22.0) / 2.0, 44.0, 22.0);
        if !e.fixed {
            pick(&mut s, &mut acts, at, 11.0, Act::Switch(i));
        }
        let strength = if e.fixed { 0.4 } else { 1.0 };
        s.rect(at, 11.0, if e.on { k.accent.faded(strength) } else { k.text.faded(0.18 * strength) });
        let knob = if e.on { at.right() - 19.0 } else { at.x + 3.0 };
        s.rect(RectF::new(knob, at.y + 3.0, 16.0, 16.0), 8.0, if e.on { k.solid() } else { k.text.faded(strength) });
    }
    let r = RectF::new(area.x, area.y + ENTRY * all.len() as f32, area.w, ENTRY - 6.0);
    pick(&mut s, &mut acts, r, 8.0, Act::Link("ms-settings:startupapps"));
    let text = tr(
        "Las aplicaciones de la Tienda y las del equipo, en Configuración",
        "Store apps and computer-wide ones, in Settings",
    );
    s.text(
        RectF::new(r.x + 14.0, r.y, r.w - 50.0, r.h),
        text,
        &k.font(12.5, 400),
        k.accent.mix(k.text, 0.45),
        Align::Left,
    );
    s.text(RectF::new(r.right() - 34.0, r.y, 24.0, r.h), glyph("forward"), &k.symbols(11.0), k.dim, Align::Center);
    s.end_list(k.text.faded(0.25));
    let foot = RectF::new(area.x + 8.0, room.1 - FOOT, area.w - 16.0, FOOT);
    s.text(foot, note, &k.font(12.0, 400), k.dim, Align::Left);
    (s, acts)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::columns::tests::every;
    use crate::panels::tests::{Mono, inside, look, paints};
    use crate::table::Cell;
    use crate::tasks::Id;
    use crate::ui::{Color, Op};

    /// Lo que mide la lista en una ventana de ese ancho.
    pub fn room_for(wide: f32) -> f32 {
        clip((wide, 600.0)).w
    }

    fn a_row(n: u32, depth: u8, cells: usize) -> Row {
        let id = Id { pid: n, born: 1 };
        let key = if depth == 0 { Key::Back(n.to_string()) } else { Key::One(id) };
        let cell = Cell { text: "9.999.999,9 MB/s".into(), rank: None, heat: 1.0 };
        Row {
            depth,
            ids: vec![id; if depth == 0 { 3 } else { 1 }],
            hung: n.is_multiple_of(2),
            open: n.is_multiple_of(3),
            cells: vec![cell; cells],
            ..Row::new(key, "Un programa con un nombre larguísimo que no cabe en ningún sitio")
        }
    }

    fn many(n: u32) -> List {
        List {
            rows: (0..n).map(|i| a_row(i, (i % 4 == 1) as u8, 11)).collect(),
            titles: vec![(0, "Aplicaciones".into()), (n as usize / 10, "Lo demás".into())],
            totals: vec!["100,0 %".into(); 11],
        }
    }

    const LISTS: [Tab; 5] = [Tab::Processes, Tab::History, Tab::Users, Tab::Details, Tab::Services];

    fn draw(tab: Tab, l: &List, v: &View, chosen: Option<&Key>, room: (f32, f32), by: f32) -> (Scene, Vec<Act>) {
        draw_with(&Columns::default(), tab, l, v, chosen, room, by)
    }

    fn draw_with(
        own: &Columns,
        tab: Tab,
        l: &List,
        v: &View,
        chosen: Option<&Key>,
        room: (f32, f32),
        by: f32,
    ) -> (Scene, Vec<Act>) {
        let button = Button { icon: "stop", text: "Finalizar tarea", danger: true, on: chosen.is_some() };
        let t = Table {
            tab,
            sheet: tab.sheet(own).unwrap(),
            list: l,
            view: v,
            selected: chosen,
            button,
            note: "312 procesos",
            empty: "Leyendo…",
            images: &|_| Some(1),
        };
        table(&t, room, by, &look(), &Mono)
    }

    #[test]
    fn en_un_hueco_estrecho_no_se_pisa_nada() {
        let (l, view) = (many(300), View { filter: "un filtro que no termina nunca".repeat(9), ..View::default() });
        let (key, every) = (&l.rows[0].key, every());
        for tab in LISTS {
            for w in [360.0, 419.0, 560.0, 719.0, 720.0, 980.0, 1200.0, 1900.0] {
                for l in [&l, &List::default()] {
                    let (s, acts) = draw_with(&every, tab, l, &view, Some(key), (w, 500.0), 0.0);
                    inside((w, 500.0), &s);
                    // Ningún hueco negativo, y cada pulsación tiene su respuesta.
                    for o in &s.ops {
                        let r = o.bounds();
                        assert!(r.w >= 0.0 && r.h >= 0.0, "{tab:?} {w}: {o:?}");
                    }
                    assert!(s.hits.iter().all(|h| !matches!(h.command, Command::Pick(n) if n >= acts.len())));
                }
            }
        }
    }

    #[test]
    fn el_nombre_se_lee_con_cualquier_ancho() {
        // Lo que dejan las columnas basta para saber qué es cada fila.
        let every = every();
        for tab in LISTS {
            let sheet = tab.sheet(&every).unwrap();
            for w in (360..2000).step_by(10).map(|w| w as f32) {
                let columns: f32 = sheet.shown(w).iter().map(|(_, c)| c.wide).sum();
                let name = clip((w, 500.0)).w - columns;
                assert!(name >= if w < 500.0 { 150.0 } else { 200.0 }, "{tab:?} a {w}: {name}");
            }
        }
    }

    #[test]
    fn solo_pide_iconos_de_lo_que_se_ve() {
        let (l, room) = (many(300), (900.0, 600.0));
        let at = seen(&l, room, 2000.0);
        assert!((10..=20).contains(&at.len()), "{at:?}");
        assert_eq!(seen(&l, room, 0.0).start, 0);
        // La primera que se ve es la que hay arriba del todo del hueco.
        let r = place_of(&l, at.start, room).unwrap();
        assert!(r.y - 2000.0 <= clip(room).y && r.bottom() - 2000.0 > clip(room).y);
        assert!(seen(&List::default(), room, 0.0).is_empty());
        assert_eq!(place_of(&l, 300, room), None);
    }

    #[test]
    fn dibuja_lo_que_se_ve_y_lo_que_puede_asomar() {
        let (l, room) = (many(1000), (900.0, 600.0));
        let v = View::default();
        let rows = |by: f32| -> Vec<usize> {
            let acts = draw(Tab::Details, &l, &v, None, room, by).1;
            acts.iter().filter_map(|a| if let Act::Row(k) = a { l.place(k) } else { None }).collect()
        };
        for by in [0.0, 3000.0, 31_000.0] {
            let (drawn, high) = (rows(by), clip(room).h);
            // Hasta un tercio de página en cualquier sentido no hace falta volver a dibujar.
            for moved in [-high / 3.0, 0.0, high / 3.0] {
                let need = seen(&l, room, (by + moved).max(0.0));
                assert!(need.clone().all(|n| drawn.contains(&n)), "{by} {moved}: {need:?}");
            }
            assert!(drawn.len() < 60, "{}", drawn.len());
        }
    }

    #[test]
    fn de_una_lectura_a_otra_solo_cambia_lo_que_cambia() {
        let (before, room) = (many(40), (1200.0, 600.0));
        let mut after = before.clone();
        after.rows[3].cells[0] = Cell::default();
        after.rows[5].ids.truncate(1);
        let v = View::default();
        let ops = |l: &List, k| draw(Tab::Details, l, &v, k, room, 0.0).0.ops;
        let (a, b) = (ops(&before, None), ops(&after, None));
        let c = ops(&after, Some(&after.rows[4].key));
        assert_eq!((a.len(), a.len()), (b.len(), c.len()));
        assert!(a.iter().zip(&b).filter(|(a, b)| a != b).count() <= 4);
        // Una fila sin nada marcado no pinta nada de más.
        let clear = |o: &&Op| matches!(o, Op::Rect { color: Color { a: 0, .. }, .. });
        assert!(b.iter().filter(clear).count() > 10);
    }

    #[test]
    fn se_pulsa_lo_que_se_ve() {
        let (l, room) = (many(40), (900.0, 600.0));
        let (s, acts) = draw(Tab::Processes, &l, &View::default(), None, room, 0.0);
        let on = |x: f32, y: f32| match s.at(x, y).map(|i| &s.hits[i].command) {
            Some(Command::Pick(n)) => Some(acts[*n].clone()),
            _ => None,
        };
        let r = place_of(&l, 2, room).unwrap();
        let key = l.rows[2].key.clone();
        assert_eq!(on(r.x + 200.0, r.y + 10.0), Some(Act::Row(key.clone())));
        assert_eq!(on(r.x + 12.0, r.y + 16.0), Some(Act::Fold(key.clone())));
        // Lo que va dentro de otra no se despliega.
        let r = place_of(&l, 1, room).unwrap();
        assert_eq!(on(r.x + 12.0, r.y + 16.0), Some(Act::Row(l.rows[1].key.clone())));
        // Sin nada elegido, el botón no responde.
        assert!(!acts.contains(&Act::Main));
        assert!(draw(Tab::Processes, &l, &View::default(), Some(&key), room, 0.0).1.contains(&Act::Main));
        // Las siete páginas.
        assert!(Tab::ALL.iter().all(|t| acts.contains(&Act::Tab(*t))));
    }

    #[test]
    fn la_columna_de_paginas_cabe_en_la_ventana_mas_pequena() {
        for high in [280.0, 300.0, 680.0] {
            let mut acts = vec![];
            let s = pages(Tab::Services, (360.0, high), true, &look(), &mut acts);
            inside((360.0, high), &s);
            let tops: Vec<f32> = s.hits.iter().map(|h| h.rect.y).collect();
            assert!(tops.windows(2).all(|p| p[1] >= p[0] + 30.0), "{tops:?}");
        }
        assert!(Tab::ALL.iter().all(|t| Tab::named(t.name()) == Some(*t)));
        assert!(Tab::ALL.iter().all(|t| !glyph(t.label().0).is_empty()));
    }

    #[test]
    fn las_otras_paginas_caben() {
        let m = Meter {
            title: "Un disco con un nombre muy largo que no cabe".into(),
            value: "1.234,5 MB/s".into(),
            history: vec![0.0, 2.0, -1.0],
            lines: vec![("Programa".into(), "3 %".into()); 5],
            ..Meter::default()
        };
        let e = |fixed| Entry { name: "Programa".into(), command: r"C:\x.exe".repeat(40), on: fixed, fixed };
        for w in [360.0, 700.0, 1200.0] {
            for n in [0, 1, 4] {
                inside((w, 400.0), &performance(&vec![m.clone(); n], (w, 400.0), 0.0, true, &look()).0);
            }
            let (s, acts) = startup(&[e(false), e(true)], "", (w, 400.0), 0.0, true, &look());
            inside((w, 400.0), &s);
            // Lo que es del equipo no se puede tocar.
            assert!(acts.contains(&Act::Switch(0)) && !acts.contains(&Act::Switch(1)));
        }
    }

    /// El botón de un interruptor puesto es del color del fondo: sobre vidrio, que apenas se ve, no se
    /// distinguiría.
    #[test]
    fn el_boton_de_un_interruptor_se_ve() {
        let e = Entry { name: "Programa".into(), command: String::new(), on: true, fixed: false };
        for k in [paints(), paints().over_glass(0.2)] {
            let (s, _) = startup(std::slice::from_ref(&e), "", (700.0, 400.0), 0.0, true, &k);
            let is_it = |o: &&Op| matches!(o, Op::Rect { rect, radius: 8.0, .. } if (rect.w, rect.h) == (16.0, 16.0));
            let Some(Op::Rect { color, .. }) = s.ops.iter().find(is_it) else { panic!("{:?}", s.ops) };
            assert_eq!(*color, paints().background);
        }
    }
}
