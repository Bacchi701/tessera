//! Cómo se ve el Administrador de tareas y qué se puede pulsar en él, en puntos.

use std::ops::Range;

use crate::command::Command;
use crate::panels::{Look, glyph};
use crate::tasks::{Key, List, Load, Row, Sort, View, bytes, percent};
use crate::ui::{Align, HISTORY, Measure, Op, RectF, Scene, Scroll};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Processes,
    Performance,
    Startup,
}

/// Lo que responde a [`Command::Pick`], por posición.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    Sort(Sort),
    Row(Key),
    /// Despliega o pliega un programa.
    Fold(Key),
    End,
    Section(usize),
    Switch(usize),
    Link(&'static str),
}

pub struct Processes<'a> {
    pub list: &'a List,
    pub view: &'a View,
    pub selected: Option<&'a Key>,
    /// Lo que se cuenta abajo.
    pub note: &'a str,
    pub spanish: bool,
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

/// El hueco de la lista de procesos.
fn clip(room: (f32, f32)) -> RectF {
    let x = side(room.0) + PAD;
    let y = TOP + HEAD;
    RectF::new(x, y, (room.0 - x - MARGIN).max(0.0), (room.1 - y - FOOT).max(0.0))
}

/// Dónde va cada fila y cada título, sin contar lo que se haya desplazado.
struct Places {
    titles: [f32; 2],
    rows: Vec<f32>,
    long: f32,
}

fn places(l: &List, top: f32) -> Places {
    let mut p = Places { titles: [top; 2], rows: Vec::with_capacity(l.apps.len() + l.back.len()), long: 0.0 };
    let mut y = top;
    for (i, rows) in [&l.apps, &l.back].into_iter().enumerate() {
        p.titles[i] = y;
        if !rows.is_empty() {
            y += TITLE;
            p.rows.extend((0..rows.len()).map(|n| y + ROW * n as f32));
            y += ROW * rows.len() as f32;
        }
    }
    p.long = y - top;
    p
}

/// Todas las filas, como salen: primero las aplicaciones.
pub fn rows(l: &List) -> impl Iterator<Item = &Row> {
    l.apps.iter().chain(&l.back)
}

/// Dónde está una fila dentro de la lista.
pub fn place_of(l: &List, n: usize, room: (f32, f32)) -> Option<RectF> {
    let c = clip(room);
    Some(RectF::new(c.x, *places(l, c.y).rows.get(n)?, c.w, ROW))
}

/// Las filas que se ven, para pedir solo sus iconos.
pub fn seen(l: &List, room: (f32, f32), by: f32) -> Range<usize> {
    let c = clip(room);
    let p = places(l, c.y);
    let start = p.rows.partition_point(|y| y + ROW - by <= c.y);
    let end = p.rows.partition_point(|y| y - by < c.bottom());
    start..end.max(start)
}

/// El fondo de la ventana y la columna de páginas.
pub fn pages(tab: Tab, room: (f32, f32), spanish: bool, k: &Look, acts: &mut Vec<Act>) -> Scene {
    let mut s = Scene::default();
    s.rect(RectF::new(0.0, 0.0, room.0, room.1), 0.0, k.background);
    let tr = |es: &'static str, en: &'static str| if spanish { es } else { en };
    let w = side(room.0);
    let all = [
        (Tab::Processes, "list", tr("Procesos", "Processes")),
        (Tab::Performance, "tasks", tr("Rendimiento", "Performance")),
        (Tab::Startup, "run", tr("Inicio", "Startup")),
    ];
    for (i, (page, icon, label)) in all.into_iter().enumerate() {
        let r = RectF::new(6.0, PAD + 40.0 * i as f32, w - 12.0, 36.0);
        pick(&mut s, acts, r, 8.0, Act::Tab(page));
        if page == tab {
            s.rect(r, 8.0, k.text.faded(0.08));
            s.rect(RectF::new(r.x, r.y + 10.0, 3.0, r.h - 20.0), 1.5, k.accent);
        }
        s.text(RectF::new(r.x, r.y, 36.0, r.h), glyph(icon), &k.symbols(15.0), k.text, Align::Center);
        if w > 100.0 {
            s.text(RectF::new(r.x + 42.0, r.y, r.w - 46.0, r.h), label, &k.font(13.0, 400), k.text, Align::Left);
        }
    }
    s
}

fn pick(s: &mut Scene, acts: &mut Vec<Act>, r: RectF, radius: f32, act: Act) {
    s.click(r, radius, Command::Pick(acts.len()));
    acts.push(act);
}

/// Las columnas de cifras que caben, de izquierda a derecha.
fn columns(w: f32) -> Vec<(Sort, f32)> {
    let mut c = vec![(Sort::Cpu, 74.0)];
    if w >= 420.0 {
        c.push((Sort::Memory, 100.0));
    }
    if w >= 560.0 {
        c.push((Sort::Disk, 100.0));
    }
    c
}

pub fn processes(p: &Processes, room: (f32, f32), by: f32, k: &Look, m: &dyn Measure) -> (Scene, Vec<Act>) {
    let mut acts = Vec::new();
    let mut s = pages(Tab::Processes, room, p.spanish, k, &mut acts);
    let tr = |es: &'static str, en: &'static str| if p.spanish { es } else { en };
    let area = clip(room);

    // Filtro y botón.
    let short = room.0 < 560.0;
    let label = tr("Finalizar tarea", "End task");
    let font = k.font(13.0, 500);
    let bw = if short { 38.0 } else { m.text(label, &font).0 + 50.0 };
    let button = RectF::new(area.right() - bw, 10.0, bw, 36.0);
    let ready = p.selected.is_some();
    if ready {
        pick(&mut s, &mut acts, button, 8.0, Act::End);
    }
    s.rect(button, 8.0, if ready { k.danger.faded(0.2) } else { k.card });
    let color = if ready { k.danger } else { k.dim.faded(0.6) };
    s.text(RectF::new(button.x, button.y, 38.0, 36.0), glyph("stop"), &k.symbols(13.0), color, Align::Center);
    if !short {
        s.text(RectF::new(button.x + 36.0, button.y, bw - 44.0, 36.0), label, &font, color, Align::Left);
    }
    let field = RectF::new(area.x, 10.0, (button.x - 10.0 - area.x).min(420.0), 36.0);
    s.rect(field, 8.0, k.card);
    let icon = RectF::new(field.x, field.y, 36.0, 36.0);
    s.text(icon, glyph("search"), &k.symbols(13.0), k.dim, Align::Center);
    let at = RectF::new(field.x + 38.0, field.y, field.w - 48.0, field.h);
    let font = k.font(13.0, 400);
    let mut shown = p.view.filter.as_str();
    if shown.is_empty() {
        let hint = tr("Escribe para filtrar por nombre o número", "Type to filter by name or number");
        s.text(at, hint, &font, k.dim, Align::Left);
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

    // Cabecera: el total y por qué se ordena.
    let columns = columns(room.0);
    let figures: f32 = columns.iter().map(|c| c.1).sum();
    let name_w = area.w - figures;
    let head = |x: f32, w: f32| RectF::new(x, TOP, w, HEAD - 6.0);
    let mark = |s: &mut Scene, sort: Sort, r: RectF| {
        if p.view.sort == sort {
            let at = RectF::new(r.x + (r.w - 12.0) / 2.0, r.y - 1.0, 12.0, 8.0);
            s.text(at, glyph(if p.view.up { "up" } else { "down" }), &k.symbols(7.0), k.accent, Align::Center);
        }
    };
    let r = head(area.x, name_w);
    pick(&mut s, &mut acts, r, 6.0, Act::Sort(Sort::Name));
    mark(&mut s, Sort::Name, r);
    let line = RectF::new(r.x + 34.0, r.y + 19.0, r.w - 38.0, 18.0);
    s.text(line, tr("Nombre", "Name"), &k.font(12.0, 400), k.dim, Align::Left);
    let mut x = area.x + name_w;
    for &(sort, w) in &columns {
        let r = head(x, w);
        pick(&mut s, &mut acts, r, 6.0, Act::Sort(sort));
        mark(&mut s, sort, r);
        let half = |dy: f32| RectF::new(r.x + 4.0, r.y + dy, r.w - 12.0, 18.0);
        s.text(half(4.0), figure(&p.list.total, sort, p.spanish), &k.font(12.5, 600), k.text, Align::Right);
        let label = match sort {
            Sort::Cpu => "CPU",
            Sort::Memory => tr("Memoria", "Memory"),
            _ => tr("Disco", "Disk"),
        };
        s.text(half(19.0), label, &k.font(12.0, 400), k.dim, Align::Right);
        x += w;
    }
    s.rect(RectF::new(area.x, TOP + HEAD - 3.0, area.w, 1.0), 0.0, k.text.faded(0.08));

    // Filas.
    if p.list.apps.is_empty() && p.list.back.is_empty() {
        let text = if p.view.filter.is_empty() {
            tr("Leyendo los procesos…", "Reading processes…")
        } else {
            tr("Sin resultados", "No results")
        };
        let r = RectF::new(area.x, area.y, area.w, 60.0f32.min(area.h));
        s.text(r, text, &k.font(14.0, 400), k.dim, Align::Center);
    } else {
        let at = places(p.list, area.y);
        s.list(Scroll { clip: area, by, long: at.long });
        let titles = [tr("Aplicaciones", "Apps"), tr("Procesos en segundo plano", "Background processes")];
        for ((rows, title), y) in [&p.list.apps, &p.list.back].into_iter().zip(titles).zip(at.titles) {
            if !rows.is_empty() {
                let n = rows.iter().filter(|r| r.depth == 0).count();
                let r = RectF::new(area.x + 8.0, y, area.w - 16.0, TITLE);
                s.text(r, format!("{title} ({n})"), &k.font(12.5, 600), k.text.faded(0.85), Align::Left);
            }
        }
        for (row, y) in rows(p.list).zip(at.rows) {
            draw_row(&mut s, &mut acts, p, row, RectF::new(area.x, y, area.w, ROW), &columns, k);
        }
        s.end_list(k.text.faded(0.25));
    }
    let foot = RectF::new(area.x + 8.0, room.1 - FOOT, area.w - 16.0, FOOT);
    s.text(foot, p.note, &k.font(12.0, 400), k.dim, Align::Left);
    (s, acts)
}

fn draw_row(s: &mut Scene, acts: &mut Vec<Act>, p: &Processes, row: &Row, r: RectF, columns: &[(Sort, f32)], k: &Look) {
    let cell = RectF::new(r.x, r.y + 1.0, r.w, r.h - 2.0);
    pick(s, acts, cell, 6.0, Act::Row(row.key.clone()));
    if p.selected == Some(&row.key) {
        s.rect(cell, 6.0, k.accent.faded(0.24));
    }
    let indent = 22.0 * row.depth as f32;
    if row.depth == 0 && row.ids.len() > 1 {
        let arrow = RectF::new(r.x + 2.0, r.y + 3.0, 24.0, r.h - 6.0);
        pick(s, acts, arrow, 6.0, Act::Fold(row.key.clone()));
        s.text(arrow, glyph(if row.open { "down" } else { "forward" }), &k.symbols(9.0), k.dim, Align::Center);
    }
    let icon = RectF::new(r.x + 30.0 + indent, r.y + (r.h - 18.0) / 2.0, 18.0, 18.0);
    match (p.images)(&row.path) {
        Some(image) => s.ops.push(Op::Image { rect: icon, image, alpha: 1.0 }),
        None => s.text(icon, glyph("window"), &k.symbols(13.0), k.dim, Align::Center),
    }
    let figures: f32 = columns.iter().map(|c| c.1).sum();
    let x = icon.right() + 10.0;
    let mut name = row.name.clone();
    if row.ids.len() > 1 {
        name += &format!(" ({})", row.ids.len());
    }
    if row.hung {
        name += if p.spanish { " · No responde" } else { " · Not responding" };
    }
    let label = RectF::new(x, r.y, (r.right() - figures - x - 4.0).max(0.0), r.h);
    s.text(label, name, &k.font(13.0, 400), if row.hung { k.danger } else { k.text }, Align::Left);
    let mut x = r.right() - figures;
    for &(sort, w) in columns {
        let heat = heat(&row.load, sort);
        if heat > 0.0 {
            s.rect(RectF::new(x + 2.0, r.y + 3.0, w - 4.0, r.h - 6.0), 5.0, k.accent.faded(0.06 + 0.36 * heat));
        }
        let at = RectF::new(x + 4.0, r.y, w - 12.0, r.h);
        let color = if heat > 0.0 { k.text } else { k.dim };
        s.text(at, figure(&row.load, sort, p.spanish), &k.font(12.5, 400), color, Align::Right);
        x += w;
    }
}

fn figure(l: &Load, sort: Sort, spanish: bool) -> String {
    match sort {
        Sort::Memory => bytes(l.memory, spanish),
        Sort::Disk => bytes(l.io, spanish) + "/s",
        _ => percent(l.cpu, spanish),
    }
}

/// Cuánto llama la atención una cifra, de 0 a 1 y en pasos, para que un cambio
/// que no se nota no obligue a repintar.
fn heat(l: &Load, sort: Sort) -> f32 {
    let mega = 1_048_576.0;
    let part = match sort {
        Sort::Memory => l.memory as f32 / (2048.0 * mega),
        Sort::Disk => l.io as f32 / (100.0 * mega),
        _ => l.cpu / 60.0,
    };
    let seen = match sort {
        Sort::Memory => l.memory as f32 >= 50.0 * mega,
        Sort::Disk => l.io as f32 >= 0.05 * mega,
        _ => l.cpu >= 0.05,
    };
    if seen { (part.min(1.0).sqrt() * 10.0).ceil() / 10.0 } else { 0.0 }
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
        s.rect(RectF::new(knob, at.y + 3.0, 16.0, 16.0), 8.0, if e.on { k.background } else { k.text.faded(strength) });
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
mod tests {
    use super::*;
    use crate::panels::tests::{Mono, inside, look};
    use crate::tasks::Id;

    fn row(pid: u32, depth: u8) -> Row {
        let id = Id { pid, born: 1 };
        Row {
            key: if depth == 0 { Key::Back(pid.to_string()) } else { Key::One(id) },
            name: "Un programa con un nombre larguísimo que no cabe en ningún sitio".into(),
            path: String::new(),
            depth,
            ids: vec![id; if depth == 0 { 3 } else { 1 }],
            load: Load { cpu: 100.0, memory: 9 << 30, io: 900 << 20 },
            hung: pid.is_multiple_of(2),
            open: pid.is_multiple_of(3),
        }
    }

    fn many(n: u32) -> List {
        let all: Vec<Row> = (0..n).map(|i| row(i, (i % 4 == 1) as u8)).collect();
        let (apps, back) = all.split_at(n as usize / 10);
        List { apps: apps.into(), back: back.into(), total: Load { cpu: 100.0, memory: 40 << 30, io: 2 << 30 } }
    }

    fn draw(l: &List, v: &View, selected: Option<&Key>, room: (f32, f32)) -> (Scene, Vec<Act>) {
        let p = Processes { list: l, view: v, selected, note: "312 procesos", spanish: true, images: &|_| Some(1) };
        processes(&p, room, 0.0, &look(), &Mono)
    }

    #[test]
    fn en_un_hueco_estrecho_no_se_pisa_nada() {
        let (l, view) = (many(300), View { filter: "un filtro que no termina nunca".repeat(9), ..View::default() });
        for w in [360.0, 419.0, 560.0, 719.0, 720.0, 1200.0] {
            for l in [&l, &List::default()] {
                let (s, acts) =
                    draw(l, &view, Some(&l.back.first().map_or(Key::App("x".into()), |r| r.key.clone())), (w, 500.0));
                inside((w, 500.0), &s);
                // Ningún hueco negativo, y cada pulsación tiene su respuesta.
                for o in &s.ops {
                    let r = o.bounds();
                    assert!(r.w >= 0.0 && r.h >= 0.0, "{w}: {o:?}");
                }
                assert!(s.hits.iter().all(|h| !matches!(h.command, Command::Pick(n) if n >= acts.len())));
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
    }

    #[test]
    fn se_pulsa_lo_que_se_ve() {
        let (l, room) = (many(40), (900.0, 600.0));
        let (s, acts) = draw(&l, &View::default(), None, room);
        let on = |x: f32, y: f32| match s.at(x, y).map(|i| &s.hits[i].command) {
            Some(Command::Pick(n)) => Some(acts[*n].clone()),
            _ => None,
        };
        let r = place_of(&l, 2, room).unwrap();
        let key = l.apps[2].key.clone();
        assert_eq!(on(r.x + 200.0, r.y + 10.0), Some(Act::Row(key.clone())));
        assert_eq!(on(r.x + 12.0, r.y + 16.0), Some(Act::Fold(key.clone())));
        // Sin nada elegido, «Finalizar tarea» no responde.
        assert!(!acts.contains(&Act::End));
        assert!(draw(&l, &View::default(), Some(&key), room).1.contains(&Act::End));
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
}
