//! Cómo se ve el mapa del disco y qué se puede pulsar en él, en puntos. El mapa es una imagen aparte,
//! que dibuja otro hilo y mueve el compositor: [`map`] es lo que lleva dentro, y [`draw`], todo lo
//! que va alrededor de su hueco.

use crate::command::Command;
use crate::disk::{Id, Kind, No};
use crate::menu::Item;
use crate::panels::{Look, glyph};
use crate::treemap::{Cell, Item as Piece, TITLE, What};
use crate::ui::{Align, Color, Font, Measure, Op, RectF, Scene, Scroll};
use std::collections::HashMap;
use std::ops::Range;

/// Lo que se puede pedir. Lo pulsable responde con [`Command::Pick`] y su posición en la lista que
/// devuelve [`draw`], y el menú con la suya.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Disk(char),
    /// Leer otra vez.
    Again,
    /// A una de las carpetas del camino.
    Go(Id),
    /// El hueco del mapa.
    Map,
    Tab(Tab),
    Row(usize),
    /// Entrar en ella; de un archivo de los más grandes, ir a su carpeta.
    Enter,
    Open,
    Folder,
    Copy,
    Delete,
}

/// Qué enseña la lista.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// Lo que hay en la carpeta que se mira.
    #[default]
    Here,
    /// Los archivos que más ocupan de todos los leídos.
    Largest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub letter: char,
    pub name: String,
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: Piece,
    /// En qué carpeta está, y su ruta si hay que decirla.
    pub at: Id,
    pub note: String,
}

impl Row {
    /// Es lo mismo, aunque ahora ocupe otra cosa.
    pub fn is(&self, other: &Row) -> bool {
        (self.at, self.item.what, &self.item.name) == (other.at, other.item.what, &other.item.name)
    }
}

/// Lo que hay en una caja del mapa de la carpeta `top`.
pub fn row(cells: &[Cell], n: usize, top: Id) -> Row {
    let at = cells[n].from.map(|f| cells[f].item.what);
    let at = if let Some(What::Folder(id)) = at { id } else { top };
    Row { item: cells[n].item.clone(), at, note: String::new() }
}

/// Las filas de ahora, cada una en el sitio que tenía. Las que no estaban van detrás.
pub fn in_place(was: &[Row], mut now: Vec<Row>) -> Vec<Row> {
    let places: HashMap<_, _> = was.iter().enumerate().map(|(i, r)| ((r.at, &r.item.name), i)).collect();
    now.sort_by_key(|r| match r.item.what {
        What::Rest => usize::MAX,
        _ => places.get(&(r.at, &r.item.name)).copied().unwrap_or(was.len()),
    });
    now
}

/// En qué caja está.
pub fn cell(cells: &[Cell], top: Id, of: &Row) -> Option<usize> {
    (0..cells.len()).find(|n| cells[*n].item.what == of.item.what && row(cells, *n, top).is(of))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Reading,
    Done,
    /// Lo que se pidió mirar no está.
    Missing,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown<'a> {
    pub disks: &'a [Disk],
    /// El que se mira.
    pub letter: Option<char>,
    /// De la raíz a la carpeta que se mira, las dos incluidas.
    pub chain: Vec<(Id, String)>,
    pub size: u64,
    pub files: u32,
    pub stage: Stage,
    /// Las carpetas leídas, lo que ocupa lo que hay en ellas y, si se mira un disco entero, lo que
    /// tiene ocupado.
    pub folders: u32,
    pub read: u64,
    pub used: Option<u64>,
    /// Las que Windows no deja leer.
    pub denied: u32,
    pub tab: Tab,
    /// De más a menos.
    pub rows: &'a [Row],
    pub chosen: Option<usize>,
    /// La caja del mapa que hay bajo el puntero, y lo que es.
    pub under: Option<(RectF, Row)>,
    /// La de lo elegido en la lista.
    pub marked: Option<RectF>,
    /// Lo que acaba de pasar, como que se ha borrado algo.
    pub note: String,
    pub spanish: bool,
}

impl Shown<'_> {
    fn say(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.spanish { es } else { en }
    }
    /// Lo leído de lo que hay ocupado, en %. Hasta que se acaba no llega a cien: puede haber algo
    /// que Windows no cuenta igual.
    fn progress(&self) -> Option<u64> {
        let used = self.used.filter(|u| *u > 0 && self.stage == Stage::Reading)?;
        Some((self.read.saturating_mul(100) / used).min(99))
    }
}

/// «45,2 GB». Con tres cifras, que es lo que se lee de un vistazo.
pub fn amount(bytes: u64, spanish: bool) -> String {
    let (mut v, mut unit) = (bytes as f64 / 1024.0, "KB");
    for next in ["MB", "GB", "TB"] {
        if v < 1000.0 {
            break;
        }
        (v, unit) = (v / 1024.0, next);
    }
    let text = match unit {
        // Como el Explorador: lo que hay, aunque sea poco, no es cero.
        "KB" => format!("{:.0}", v.ceil()),
        _ if v >= 100.0 => format!("{v:.0}"),
        _ if v >= 10.0 || unit == "MB" => format!("{v:.1}"),
        _ => format!("{v:.2}"),
    };
    format!("{} {unit}", if spanish { text.replace('.', ",") } else { text })
}

/// Con los miles separados.
pub fn count(n: u32, spanish: bool) -> String {
    let (text, dot) = (n.to_string(), if spanish { '.' } else { ',' });
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 && (text.len() - i).is_multiple_of(3) {
            out.push(dot);
        }
        out.push(c);
    }
    out
}

/// Los colores del mapa. Solo hay tres que se distinguen dos a dos también con daltonismo, así que
/// son para lo que se suele querer encontrar; lo demás va en gris.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Media,
    Packed,
    Document,
    Program,
    Other,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Media, Group::Packed, Group::Document, Group::Program, Group::Other];

    pub fn of(kind: Kind) -> Group {
        match kind {
            Kind::Video | Kind::Picture | Kind::Music => Group::Media,
            Kind::Packed => Group::Packed,
            Kind::Document => Group::Document,
            Kind::Program => Group::Program,
            Kind::Other => Group::Other,
        }
    }

    pub fn color(self, k: &Look) -> Color {
        let of = |v: u32| Color { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 255 };
        let (light, dark) = match self {
            Group::Media => (0x257DE0, 0x338CED),
            Group::Packed => (0xF47230, 0xE76624),
            Group::Document => (0x00B894, 0x00A888),
            Group::Program => (0x8A8F98, 0x6B727C),
            Group::Other => (0xB9BDC4, 0x4A4F57),
        };
        of(if k.background.is_light() { light } else { dark })
    }

    /// El color para escribir encima.
    fn ink(self, k: &Look) -> Color {
        let v = if self == Group::Other && k.background.is_light() { 0x19 } else { 0xFF };
        Color { r: v, g: v, b: v, a: 255 }
    }

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Group::Media => ("Fotos, vídeo y música", "Photos, video and music"),
            Group::Packed => ("Comprimidos y copias", "Archives and images"),
            Group::Document => ("Documentos", "Documents"),
            Group::Program => ("Programas", "Programs"),
            Group::Other => ("Otros", "Other"),
        }
    }
}

fn kind(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Video => ("Vídeo", "Video"),
        Kind::Picture => ("Imagen", "Image"),
        Kind::Music => ("Audio", "Audio"),
        Kind::Document => ("Documento", "Document"),
        Kind::Packed => ("Comprimido o imagen de disco", "Archive or disk image"),
        Kind::Program => ("Programa", "Program"),
        Kind::Other => ("Archivo", "File"),
    }
}

/// Lo de los bordes de la ventana, y entre el mapa y la lista. Con las medidas de cuatro en cuatro,
/// el hueco del mapa cae en puntos enteros de la pantalla en todas las escalas de Windows.
const GAP: f32 = 12.0;
const TOP: f32 = 60.0;
const PATH: f32 = 36.0;
const FOOT: f32 = 36.0;
/// Las dos pestañas de la lista.
const TABS: f32 = 40.0;
/// Con una ventana más estrecha no hay lista.
const WIDE: f32 = 700.0;

/// Dónde va cada cosa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spots {
    pub map: RectF,
    pub list: Option<RectF>,
}

pub fn spots(room: (f32, f32)) -> Spots {
    let even = |v: f32| (v / 4.0).floor() * 4.0;
    let (y, bottom) = (TOP + PATH, even(room.1 - FOOT));
    let list = (room.0 >= WIDE).then(|| {
        let w = even((room.0 * 0.28).clamp(260.0, 360.0));
        RectF::new(even(room.0 - GAP - w), y, w, bottom - y)
    });
    let right = list.map_or(even(room.0 - GAP), |l| l.x - GAP);
    Spots { map: RectF::new(GAP, y, right - GAP, bottom - y), list }
}

/// El hueco por el que se ven las filas. A su derecha va la marca de por dónde va la lista.
fn clip(list: RectF) -> RectF {
    RectF::new(list.x, list.y + TABS, list.w - 10.0, list.h - TABS)
}

fn tall(tab: Tab) -> f32 {
    if tab == Tab::Here { 40.0 } else { 50.0 }
}

/// Dónde está una fila dentro de la lista.
pub fn place(v: &Shown, n: usize, room: (f32, f32)) -> Option<RectF> {
    let c = clip(spots(room).list?);
    let h = tall(v.tab);
    (n < v.rows.len()).then(|| RectF::new(c.x, c.y + h * n as f32, c.w, h))
}

pub fn draw(v: &Shown, room: (f32, f32), by: f32, k: &Look, m: &dyn Measure) -> (Scene, Vec<Act>) {
    let (mut s, mut acts) = (Scene::default(), vec![]);
    let at = spots(room);
    let hole = at.map;
    s.area(hole, Command::Pick(acts.len()));
    acts.push(Act::Map);
    if let Some(cell) = v.marked {
        s.edge(cell, 4.0, 2.0, k.accent.shades([1.0; 4]));
    }
    if let Some((cell, _)) = &v.under {
        s.rect(*cell, 4.0, k.text.faded(0.1));
        s.edge(*cell, 4.0, 2.0, k.text.shades([1.0; 4]));
    }
    bar(&mut s, &mut acts, v, room, k, m);
    path(&mut s, &mut acts, v, room, k, m);
    if let Some(list) = at.list {
        rows(&mut s, &mut acts, v, list, by, k, m);
    }
    foot(&mut s, v, RectF::new(GAP, hole.bottom(), room.0 - 2.0 * GAP, room.1 - hole.bottom()), k, m);
    (s, acts)
}

fn pick(s: &mut Scene, acts: &mut Vec<Act>, r: RectF, radius: f32, act: Act) {
    s.click(r, radius, Command::Pick(acts.len()));
    acts.push(act);
}

/// Los discos y el botón de leer otra vez.
fn bar(s: &mut Scene, acts: &mut Vec<Act>, v: &Shown, room: (f32, f32), k: &Look, m: &dyn Measure) {
    let again = RectF::new(room.0 - GAP - 40.0, 10.0, 40.0, 40.0);
    pick(s, acts, again, 8.0, Act::Again);
    s.text(again, glyph("refresh"), &k.symbols(15.0), k.text, Align::Center);
    let n = v.disks.len().max(1) as f32;
    let gap = if n > 6.0 { 4.0 } else { 8.0 };
    let w = ((again.x - 8.0 - GAP - gap * (n - 1.0)) / n).min(230.0);
    for (i, d) in v.disks.iter().enumerate() {
        let r = RectF::new(GAP + (w + gap) * i as f32, 8.0, w, 44.0);
        let on = v.letter == Some(d.letter);
        pick(s, acts, r, 8.0, Act::Disk(d.letter));
        s.rect(r, 8.0, if on { k.text.faded(0.1) } else { k.card });
        let part = (d.used as f64 / d.total.max(1) as f64).clamp(0.0, 1.0) as f32;
        // Como el Explorador, en rojo cuando queda poco.
        let color = if part > 0.9 { k.danger } else { k.accent };
        let letter = format!("{}:", d.letter);
        let line = if w >= 150.0 {
            let icon = RectF::new(r.x + 4.0, r.y, 32.0, r.h);
            s.text(icon, glyph("disk"), &k.symbols(17.0), k.text, Align::Center);
            let (strong, small) = (k.font(13.0, 600), k.font(11.5, 400));
            let x = r.x + 40.0;
            let lw = m.text(&letter, &strong).0 + 6.0;
            s.text(RectF::new(x, r.y + 3.0, lw, 18.0), letter, &strong, k.text, Align::Left);
            let of = format!("{} {} {}", amount(d.used, v.spanish), v.say("de", "of"), amount(d.total, v.spanish));
            let rest = r.right() - 8.0 - x;
            s.text(RectF::new(x + lw, r.y + 3.0, rest - lw, 18.0), d.name.clone(), &small, k.dim, Align::Left);
            s.text(RectF::new(x, r.y + 19.0, rest, 16.0), of, &small, k.dim, Align::Left);
            RectF::new(x, r.bottom() - 7.0, rest, 3.0)
        } else {
            s.text(RectF { h: r.h - 6.0, ..r }, letter, &k.font(12.0, 600), k.text, Align::Center);
            RectF::new(r.x + 4.0, r.bottom() - 9.0, (w - 8.0).max(0.0), 3.0)
        };
        s.rect(line, 1.5, k.text.faded(0.16));
        s.rect(RectF { w: (line.w * part).max(2.0).min(line.w), ..line }, 1.5, color);
    }
}

/// El camino hasta la carpeta que se mira, y lo que ocupa.
fn path(s: &mut Scene, acts: &mut Vec<Act>, v: &Shown, room: (f32, f32), k: &Look, m: &dyn Measure) {
    let (y, h) = (TOP, PATH - 6.0);
    let (font, strong) = (k.font(13.0, 400), k.font(13.0, 600));
    let files = if v.files == 1 { v.say("archivo", "file") } else { v.say("archivos", "files") };
    let total = format!("{} · {} {files}", amount(v.size, v.spanish), count(v.files, v.spanish));
    let tw = m.text(&total, &font).0.ceil() + 2.0;
    s.text(RectF::new(room.0 - GAP - tw, y, tw, h), total, &font, k.dim, Align::Right);

    const APART: f32 = 16.0;
    const PAD: f32 = 7.0;
    let Some(((_, last), up)) = v.chain.split_last() else { return };
    let end = room.0 - GAP - tw - 12.0;
    let wide = |name: &str, font: &Font| m.text(name, font).0.ceil() + 2.0 * PAD;
    let all: Vec<f32> = up.iter().map(|(_, name)| wide(name, &font) + APART).collect();
    let mut x = GAP - PAD;
    // Las de arriba que se quitan, siempre después de la primera.
    let mut skip = 0;
    let room_for = |skip: usize| {
        let hidden = if skip > 0 { wide("…", &font) + APART } else { 0.0 };
        end - x - all.first().unwrap_or(&0.0) - hidden - all.iter().skip(1 + skip).sum::<f32>()
    };
    while room_for(skip) < wide(last, &strong) && skip + 1 < up.len() {
        skip += 1;
    }
    let mark = |s: &mut Scene, x: &mut f32| {
        let r = RectF::new(*x, y, APART, h);
        s.text(r, glyph("forward"), &k.symbols(8.0), k.dim, Align::Center);
        *x += APART;
    };
    for (i, (id, name)) in up.iter().enumerate() {
        if (1..=skip).contains(&i) {
            if i == 1 {
                let w = wide("…", &font);
                s.text(RectF::new(x, y, w, h), "…", &font, k.dim, Align::Center);
                x += w;
                mark(s, &mut x);
            }
            continue;
        }
        let w = all[i] - APART;
        let r = RectF::new(x, y + 2.0, w, h - 4.0);
        pick(s, acts, r, 6.0, Act::Go(*id));
        s.text(RectF::new(x, y, w, h), name.clone(), &font, k.text, Align::Center);
        x += w;
        mark(s, &mut x);
    }
    s.text(RectF::new(x + PAD, y, end - x - PAD, h), last.clone(), &strong, k.text, Align::Left);
}

/// Las filas que asoman por un hueco que empieza en `from` y mide `high`.
fn between(v: &Shown, from: f32, high: f32) -> Range<usize> {
    let (h, n) = (tall(v.tab), v.rows.len());
    let first = ((from / h).floor().max(0.0) as usize).min(n);
    let end = (((from + high) / h).ceil().max(0.0) as usize).min(n);
    first..end.max(first)
}

fn rows(s: &mut Scene, acts: &mut Vec<Act>, v: &Shown, list: RectF, by: f32, k: &Look, m: &dyn Measure) {
    let w = (list.w - 4.0) / 2.0;
    let tabs = [(Tab::Here, ("Esta carpeta", "This folder")), (Tab::Largest, ("Los más grandes", "Largest files"))];
    for (i, (tab, (es, en))) in tabs.into_iter().enumerate() {
        let r = RectF::new(list.x + (w + 4.0) * i as f32, list.y, w, TABS - 8.0);
        pick(s, acts, r, 8.0, Act::Tab(tab));
        let on = tab == v.tab;
        s.rect(r, 8.0, if on { k.text.faded(0.1) } else { Color::default() });
        let color = if on { k.text } else { k.dim };
        s.text(r, v.say(es, en), &k.font(12.5, if on { 600 } else { 400 }), color, Align::Center);
    }
    let area = clip(list);
    if v.rows.is_empty() {
        let text = match v.stage {
            Stage::Reading => v.say("Leyendo…", "Reading…"),
            _ => v.say("No hay nada", "Nothing here"),
        };
        s.text(RectF { h: area.h.min(60.0), ..area }, text, &k.font(13.0, 400), k.dim, Align::Center);
        return;
    }
    s.list(Scroll { clip: area, by, long: tall(v.tab) * v.rows.len() as f32 });
    let most = v.rows[0].item.size.max(1);
    // Solo las que se ven y las de alrededor, que asoman al moverse la lista antes de que se vuelva
    // a dibujar.
    for n in between(v, by - area.h / 2.0, 2.0 * area.h) {
        let (row, h) = (&v.rows[n], tall(v.tab));
        let r = RectF::new(area.x, area.y + h * n as f32 + 1.0, area.w, h - 2.0);
        pick(s, acts, r, 6.0, Act::Row(n));
        s.rect(r, 6.0, if v.chosen == Some(n) { k.text.faded(0.1) } else { Color::default() });
        let line = RectF::new(r.x, r.y + 3.0, r.w, 22.0);
        let color = mark(s, row.item.what, RectF::new(r.x + 4.0, line.y, 24.0, line.h), k);
        let (size, strong) = (amount(row.item.size, v.spanish), k.font(12.5, 600));
        let sw = m.text(&size, &strong).0.ceil() + 2.0;
        let x = r.x + 32.0;
        let right = r.right() - 8.0;
        s.text(RectF::new(right - sw, line.y, sw, line.h), size, &strong, k.text, Align::Right);
        let name = RectF::new(x, line.y, right - sw - 8.0 - x, line.h);
        s.text(name, title(&row.item, v.spanish), &k.font(13.0, 400), k.text, Align::Left);
        if v.tab == Tab::Here {
            let track = RectF::new(x, r.y + 28.0, right - x, 3.0);
            let part = (row.item.size as f64 / most as f64) as f32;
            s.rect(track, 1.5, k.text.faded(0.08));
            s.rect(RectF { w: (track.w * part).max(1.0), ..track }, 1.5, color);
        } else {
            let font = k.font(11.5, 400);
            let at = RectF::new(x, r.y + 25.0, right - x, 17.0);
            s.text(at, shorten(&row.note, at.w, &font, m), &font, k.dim, Align::Left);
        }
    }
    s.end_list(k.text.faded(0.25));
}

/// Lo que se lee de una fila o de una caja.
pub fn title(i: &Piece, spanish: bool) -> String {
    let say = |es: &str, en: &str| String::from(if spanish { es } else { en });
    match i.what {
        What::Rest => format!("{} {}", count(i.files, spanish), say("más", "more")),
        What::Hidden => say("Lo que Windows no deja ver", "What Windows doesn’t show"),
        _ => String::from_utf8_lossy(&i.name).into_owned(),
    }
}

/// El símbolo de una carpeta o el color de un archivo. Devuelve con qué color va su barra.
fn mark(s: &mut Scene, what: What, r: RectF, k: &Look) -> Color {
    let icon = match what {
        What::File(kind) => {
            let color = Group::of(kind).color(k);
            s.rect(RectF::new(r.x + 6.0, r.y + (r.h - 12.0) / 2.0, 12.0, 12.0), 3.0, color);
            return color;
        }
        What::Folder(_) => "folder",
        What::Hidden => "lock",
        What::Rest => "more",
    };
    s.text(r, glyph(icon), &k.symbols(14.0), k.dim, Align::Center);
    k.text.faded(0.5)
}

/// Una ruta que no cabe pierde lo de en medio: lo que importa es el disco y la última carpeta.
fn shorten(path: &str, w: f32, font: &Font, m: &dyn Measure) -> String {
    if m.text(path, font).0 <= w {
        return path.into();
    }
    let Some((disk, mut rest)) = path.split_once('\\') else { return path.into() };
    while let Some((_, next)) = rest.split_once('\\') {
        rest = next;
        let short = format!(r"{disk}\…\{rest}");
        if m.text(&short, font).0 <= w {
            return short;
        }
    }
    format!(r"…\{rest}")
}

/// Abajo: por dónde va la lectura, o lo que hay bajo el puntero, y qué es cada color.
fn foot(s: &mut Scene, v: &Shown, r: RectF, k: &Look, m: &dyn Measure) {
    let font = k.font(12.0, 400);
    let labels: Vec<_> = Group::ALL.iter().map(|g| (g.color(k), v.say(g.label().0, g.label().1))).collect();
    let wide = |label: &str| 16.0 + m.text(label, &font).0.ceil() + 14.0;
    let legend: f32 = labels.iter().map(|(_, l)| wide(l)).sum::<f32>() - 14.0;
    // Lo que se lee a la izquierda va primero.
    let legend = if r.w >= legend + 420.0 { legend } else { 0.0 };
    if legend > 0.0 {
        let mut x = r.right() - legend;
        for (color, label) in labels {
            s.rect(RectF::new(x, r.y + (r.h - 10.0) / 2.0, 10.0, 10.0), 3.0, color);
            let w = wide(label);
            s.text(RectF::new(x + 16.0, r.y, w - 30.0 + 2.0, r.h), label, &font, k.dim, Align::Left);
            x += w;
        }
    }
    let left = RectF { w: r.w - legend - if legend > 0.0 { 20.0 } else { 0.0 }, ..r };
    let mut color = k.dim;
    let text = if !v.note.is_empty() {
        color = k.text;
        v.note.clone()
    } else if let Some((_, Row { item, .. })) = &v.under {
        color = k.text;
        let detail = match item.what {
            What::Folder(_) => format!("{} {}", count(item.files, v.spanish), v.say("archivos", "files")),
            What::File(of) => v.say(kind(of).0, kind(of).1).into(),
            What::Rest => v.say("Demasiado pequeño para dibujarlo", "Too small to draw").into(),
            What::Hidden => v
                .say(
                    "Lo del propio Windows y lo de otras cuentas",
                    "What belongs to Windows itself and to other accounts",
                )
                .into(),
        };
        format!("{} · {} · {detail}", title(item, v.spanish), amount(item.size, v.spanish))
    } else {
        match v.stage {
            Stage::Missing => v.say("Lo que se quería mirar ya no está", "What you wanted to see is gone").into(),
            Stage::Reading => {
                let part =
                    v.progress().map_or(String::new(), |p| format!(" {p}{}", if v.spanish { " %" } else { "%" }));
                let folders = v.say("carpetas", "folders");
                let word = v.say("Leyendo…", "Reading…");
                let size = amount(v.read, v.spanish);
                format!("{word}{part} · {} {folders} · {size}", count(v.folders, v.spanish))
            }
            Stage::Done if v.denied > 0 => {
                let n = count(v.denied, v.spanish);
                let (one, some) = if v.spanish {
                    ("carpeta no se deja leer con tu cuenta", "carpetas no se dejan leer con tu cuenta")
                } else {
                    ("folder can’t be read with your account", "folders can’t be read with your account")
                };
                format!("{n} {}", if v.denied == 1 { one } else { some })
            }
            Stage::Done => String::new(),
        }
    };
    s.text(left, text, &font, color, Align::Left);
    if v.stage == Stage::Reading {
        let track = RectF::new(r.x, r.y + 3.0, r.w, 2.0);
        s.rect(track, 1.0, k.text.faded(0.12));
        let part = v.progress().unwrap_or(0) as f32 / 100.0;
        s.rect(RectF { w: track.w * part, ..track }, 1.0, k.accent);
    }
}

/// Lo que hay en la imagen del mapa. Las cajas de fuera van antes que las de dentro.
pub fn map(cells: &[Cell], spanish: bool, k: &Look, m: &dyn Measure) -> Vec<Op> {
    let mut s = Scene::default();
    let (strong, plain) = (k.font(12.0, 600), k.font(11.5, 400));
    for c in cells {
        // Entre una y otra queda una raya del fondo.
        let r = if c.rect.w > 4.0 && c.rect.h > 4.0 { c.rect.inset(1.0) } else { c.rect };
        let radius = (r.w.min(r.h) / 4.0).min(4.0);
        let (fill, ink) = match c.item.what {
            What::Folder(_) if c.open => (k.text.faded(0.07), k.text),
            What::Folder(_) => (k.text.faded(0.16), k.text),
            What::File(kind) => (Group::of(kind).color(k), Group::of(kind).ink(k)),
            What::Rest | What::Hidden => (k.text.faded(0.05), k.dim),
        };
        s.rect(r, radius, fill);
        let inner = RectF::new(r.x + 5.0, r.y, r.w - 10.0, r.h);
        if inner.w < 30.0 || inner.h < 16.0 {
            continue;
        }
        let (name, size) = (title(&c.item, spanish), amount(c.item.size, spanish));
        let sw = m.text(&size, &plain).0.ceil() + 2.0;
        let line = RectF { h: TITLE - 1.0, ..inner };
        if c.open {
            // El tamaño, al lado del nombre si caben los dos.
            let both = m.text(&name, &strong).0 + 8.0 + sw <= line.w;
            let w = if both { line.w - sw - 8.0 } else { line.w };
            s.text(RectF { w, ..line }, name, &strong, ink, Align::Left);
            if both {
                s.text(RectF::new(line.right() - sw, line.y, sw, line.h), size, &plain, k.dim, Align::Right);
            }
            continue;
        }
        s.text(line, name, &strong, ink, Align::Left);
        if inner.h >= 2.0 * TITLE - 2.0 && sw <= inner.w {
            s.text(RectF { y: line.bottom() - 2.0, ..line }, size, &plain, ink.faded(0.85), Align::Left);
        }
    }
    s.ops
}

/// Al entrar en una caja del mapa, dónde van por el camino el mapa que se deja y el de dentro: el
/// primero se amplía hasta que la caja llena el hueco, y el otro va encima de ella. `t` es de 0 a 1;
/// al revés, es salir.
pub fn zoom(cell: RectF, room: (f32, f32), t: f32) -> [RectF; 2] {
    // De un lado: cuánto se ha ampliado, y lo que queda fuera por delante. Se amplía lo mismo en
    // cada instante, que es como parece que va a la misma velocidad.
    let axis = |at: f32, long: f32, room: f32| {
        let part = (long / room).clamp(0.001, 1.0);
        let seen = part.powf(t);
        (1.0 / seen, if part < 1.0 { at * (1.0 - seen) / (1.0 - part) } else { 0.0 })
    };
    let (kx, x) = axis(cell.x, cell.w, room.0);
    let (ky, y) = axis(cell.y, cell.h, room.1);
    [
        RectF::new(-x * kx, -y * ky, room.0 * kx, room.1 * ky),
        RectF::new((cell.x - x) * kx, (cell.y - y) * ky, cell.w * kx, cell.h * ky),
    ]
}

/// Por dónde se pasa de un mapa a otro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// En el sitio.
    Fade,
    /// Entrando por esa caja del mapa que se deja, o saliendo por ella al nuevo.
    In(RectF),
    Out(RectF),
}

impl Way {
    /// Dónde va cada mapa por el camino y cuánto se ve: el que se deja y el que llega, que va encima.
    /// `t` es de 0 a 1.
    pub fn at(self, room: (f32, f32), t: f32) -> [(RectF, f32); 2] {
        let whole = RectF::new(0.0, 0.0, room.0, room.1);
        let [old, new] = match self {
            Way::Fade => [whole, whole],
            Way::In(cell) => zoom(cell, room, t),
            Way::Out(cell) => {
                let [outer, inner] = zoom(cell, room, 1.0 - t);
                [inner, outer]
            }
        };
        // El que se va se queda entero hasta que el otro lo tapa a medias: si no, entre los dos se
        // vería el fondo.
        [(old, (2.0 * (1.0 - t)).min(1.0)), (new, t)]
    }
}

/// De cada mapa, su carpeta con todas las que la contienen, desde la raíz, y sus cajas.
pub fn way(from: (&[Id], &[Cell]), to: (&[Id], &[Cell])) -> Way {
    // La caja más honda de las que llevan de una a la otra.
    let gate = |(outer, cells): (&[Id], &[Cell]), inner: &[Id]| {
        let on = inner.strip_prefix(outer)?;
        let on = |c: &&Cell| matches!(c.item.what, What::Folder(id) if on.contains(&id));
        cells.iter().rev().find(on).map(|c| c.rect)
    };
    let (enter, leave) = (gate(from, to.0), gate(to, from.0));
    enter.map(Way::In).or(leave.map(Way::Out)).unwrap_or(Way::Fade)
}

/// Lo que se puede hacer con una fila o con una caja. `delete` es si se puede borrar.
pub fn menu(what: What, tab: Tab, delete: bool, spanish: bool) -> (Vec<Item<usize>>, Vec<Act>) {
    let mut acts = vec![];
    let mut item = |icon, es: &str, en: &str, act, keys: (&str, &str)| {
        acts.push(act);
        Item::new(icon, if spanish { es } else { en }, acts.len() - 1).keys(if spanish { keys.0 } else { keys.1 })
    };
    let enter = ("Intro", "Enter");
    let mut all = vec![];
    match what {
        What::Folder(_) => {
            all.push(item("forward", "Entrar", "Go in", Act::Enter, enter));
            all.push(item("folder", "Abrir en el Explorador", "Open in Explorer", Act::Folder, ("", "")));
        }
        What::File(_) => {
            if tab == Tab::Largest {
                all.push(item("search", "Ver dónde está en el mapa", "Show it on the map", Act::Enter, enter));
            }
            all.push(item("file", "Abrir", "Open", Act::Open, ("", "")));
            all.push(item("folder", "Abrir su carpeta", "Open its folder", Act::Folder, ("", "")));
        }
        What::Rest | What::Hidden => return (vec![], vec![]),
    }
    all.push(item("copy", "Copiar la ruta", "Copy path", Act::Copy, ("Ctrl+C", "Ctrl+C")));
    if delete {
        all.push(Item::line());
        let (es, en) = ("Mandar a la Papelera…", "Move to Recycle Bin…");
        all.push(item("delete", es, en, Act::Delete, ("Supr", "Del")).danger());
    }
    (all, acts)
}

/// Lo que se pregunta antes de mandar algo a la Papelera. `files`, los que lleva una carpeta.
pub fn question(name: &str, size: u64, files: Option<u32>, spanish: bool) -> String {
    let size = amount(size, spanish);
    let holds = files.map(|n| (count(n, spanish), n == 1));
    if spanish {
        let holds = holds
            .map_or(String::new(), |(n, one)| format!(" y tiene {n} {}", if one { "archivo" } else { "archivos" }));
        format!(
            "¿Mandar «{name}» a la Papelera?\n\nOcupa {size}{holds}. El espacio se libera al vaciar la Papelera, y hasta entonces se puede recuperar."
        )
    } else {
        let holds =
            holds.map_or(String::new(), |(n, one)| format!(" and has {n} {}", if one { "file" } else { "files" }));
        format!(
            "Move “{name}” to the Recycle Bin?\n\nIt takes up {size}{holds}. The space is freed when the Recycle Bin is emptied, and until then it can be restored."
        )
    }
}

/// Lo que se dice si no puede ir.
pub fn refusal(name: &str, size: u64, no: No, spanish: bool) -> String {
    let size = amount(size, spanish);
    if spanish {
        let why = match no {
            No::Bin => format!("«{name}» no puede ir a la Papelera: está apagada, o ese disco no tiene."),
            No::Room(most) => {
                let most = amount(most, spanish);
                format!("«{name}» no cabe en la Papelera: ocupa {size}, y en la de ese disco caben {most}.")
            }
            No::Long => format!("«{name}» no puede ir a la Papelera: su ruta es demasiado larga."),
        };
        format!(
            "{why}\n\nDesde aquí no se borra nada para siempre. ¿Abrir su carpeta en el Explorador para hacerlo desde allí?"
        )
    } else {
        let why = match no {
            No::Bin => format!("“{name}” can’t go to the Recycle Bin: it’s turned off, or that drive has none."),
            No::Room(most) => {
                let most = amount(most, spanish);
                format!(
                    "“{name}” doesn’t fit in the Recycle Bin: it takes up {size}, and that drive’s bin holds {most}."
                )
            }
            No::Long => format!("“{name}” can’t go to the Recycle Bin: its path is too long."),
        };
        format!("{why}\n\nNothing is deleted permanently from here. Open its folder in File Explorer to do it there?")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::Kind;
    use crate::menu::Does;
    use crate::panels::tests::{Mono, look};
    use crate::treemap::{self, Item as Piece};
    use crate::ui::{Color, Op, RectF, Scene};

    const ROOM: (f32, f32) = (1080.0, 700.0);
    const GB: u64 = 1 << 30;

    fn disks() -> Vec<Disk> {
        [('C', "Windows", 123, 150), ('D', "Juegos", 700, 1000)]
            .map(|(letter, name, used, total)| Disk { letter, name: name.into(), used: used * GB, total: total * GB })
            .into()
    }

    fn rows(n: usize) -> Vec<Row> {
        (0..n)
            .map(|i| {
                let what = if i % 3 == 0 { What::Folder(i as Id + 10) } else { What::File(Kind::Video) };
                let (name, size) = (format!("cosa {i}").into_bytes().into(), (n - i) as u64 * GB);
                Row { item: Piece { what, name, size, files: 4 }, at: 2, note: r"C:\Users\ana\Videos".into() }
            })
            .collect()
    }

    fn chain(names: &[&str]) -> Vec<(Id, String)> {
        names.iter().enumerate().map(|(i, n)| (i as Id, n.to_string())).collect()
    }

    fn shown<'a>(disks: &'a [Disk], rows: &'a [Row]) -> Shown<'a> {
        Shown {
            disks,
            letter: Some('C'),
            chain: chain(&[r"C:\", "Users", "ana"]),
            size: 45 * GB,
            files: 12_345,
            stage: Stage::Done,
            rows,
            spanish: true,
            ..Shown::default()
        }
    }

    fn texts(s: &Scene) -> Vec<String> {
        let text = |o: &Op| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None };
        s.ops.iter().filter_map(text).collect()
    }

    fn says(s: &Scene, what: &str) -> bool {
        texts(s).iter().any(|t| t.contains(what))
    }

    /// Nada se sale de la ventana. Lo de una lista puede ser más alto que ella, no más ancho.
    fn inside(s: &Scene, room: (f32, f32)) {
        let mut high = room.1;
        for op in &s.ops {
            if let Op::Scroll(l) = op {
                high = if l.is_some() { f32::MAX } else { room.1 };
                continue;
            }
            let r = match op {
                Op::Text { rect, .. } | Op::Rect { rect, .. } | Op::Edge { rect, .. } => *rect,
                _ => op.bounds().inset(1.0),
            };
            assert!(r.x >= -0.1 && r.right() <= room.0 + 0.1 && r.bottom() <= high + 0.1, "{room:?} {op:?}");
        }
    }

    fn act(s: &Scene, acts: &[Act], x: f32, y: f32) -> Option<Act> {
        let hit = &s.hits[s.at(x, y)?];
        if let Command::Pick(n) = hit.command { Some(acts[n]) } else { None }
    }

    #[test]
    fn los_tamanos_se_leen_de_un_vistazo() {
        for (bytes, es, en) in [
            (0, "0 KB", "0 KB"),
            (1, "1 KB", "1 KB"),
            (640 << 10, "640 KB", "640 KB"),
            (1_100 << 10, "1,1 MB", "1.1 MB"),
            (345 << 20, "345 MB", "345 MB"),
            (1_010 << 20, "0,99 GB", "0.99 GB"),
            (GB + GB / 5, "1,20 GB", "1.20 GB"),
            (45 * GB + GB / 5, "45,2 GB", "45.2 GB"),
            (123 * GB, "123 GB", "123 GB"),
            (1536 * GB, "1,50 TB", "1.50 TB"),
        ] {
            assert_eq!((amount(bytes, true), amount(bytes, false)), (es.into(), en.into()), "{bytes}");
        }
        assert_eq!((count(1_234_567, true), count(999, true)), ("1.234.567".into(), "999".into()));
        assert_eq!(count(12_345, false), "12,345");
    }

    #[test]
    fn el_mapa_siempre_tiene_sitio() {
        for room in [(420.0, 320.0), (700.0, 500.0), ROOM, (3840.0, 2100.0)] {
            let at = spots(room);
            assert!(at.map.w >= 380.0 && at.map.h >= 180.0, "{room:?} {at:?}");
            assert!(at.map.right() <= room.0 && at.map.bottom() <= room.1);
            if let Some(list) = at.list {
                assert!(list.x >= at.map.right() && list.right() <= room.0 && list.w >= 240.0, "{room:?} {at:?}");
            }
            // En una ventana estrecha, primero el mapa.
            assert_eq!(at.list.is_some(), room.0 >= 700.0);
        }
    }

    /// El mapa va por debajo de todo esto, y se tiene que ver.
    #[test]
    fn en_el_hueco_del_mapa_no_se_dibuja_nada() {
        let (disks, rows) = (disks(), rows(50));
        for room in [(420.0, 320.0), ROOM, (1900.0, 1000.0)] {
            let (s, acts) = draw(&shown(&disks, &rows), room, 0.0, &look(), &Mono);
            inside(&s, room);
            let hole = spots(room).map;
            // Con lo que se le deja a las letras para salirse de su caja.
            assert!(s.ops.iter().all(|o| !o.bounds().inset(4.0).meets(&hole)), "{room:?}");
            assert_eq!(act(&s, &acts, hole.x + 9.0, hole.y + 9.0), Some(Act::Map));
        }
    }

    #[test]
    fn cada_disco_dice_lo_que_tiene_ocupado() {
        let disks = disks();
        let (s, acts) = draw(&shown(&disks, &[]), ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "C:") && says(&s, "Juegos") && says(&s, "123 GB de 150 GB"), "{:?}", texts(&s));
        assert!(acts.contains(&Act::Disk('D')) && acts.contains(&Act::Again));
        // Con muchos, todos caben.
        let many: Vec<Disk> =
            ('C'..='P').map(|letter| Disk { letter, name: "Un disco".into(), used: GB, total: 2 * GB }).collect();
        for w in [420.0, 700.0, 1080.0] {
            let (s, acts) = draw(&shown(&many, &[]), (w, 500.0), 0.0, &look(), &Mono);
            inside(&s, (w, 500.0));
            assert!(('C'..='P').all(|l| acts.contains(&Act::Disk(l))), "{w}");
        }
    }

    #[test]
    fn el_camino_lleva_a_cada_carpeta_de_arriba() {
        let disks = disks();
        let (s, acts) = draw(&shown(&disks, &[]), ROOM, 0.0, &look(), &Mono);
        assert!(acts.contains(&Act::Go(0)) && acts.contains(&Act::Go(1)));
        assert!(!acts.contains(&Act::Go(2)), "en la última ya se está");
        assert!(says(&s, "45,0 GB") && says(&s, "12.345 archivos"), "{:?}", texts(&s));
        // Si no cabe entero se quitan las de en medio: la primera y la última se ven siempre.
        let mut names = vec![r"C:\"];
        names.extend(["una carpeta con un nombre bastante largo"; 12]);
        names.push("la última");
        for w in [420.0, 700.0, 1080.0, 1900.0] {
            let v = Shown { chain: chain(&names), ..shown(&disks, &[]) };
            let (s, acts) = draw(&v, (w, 500.0), 0.0, &look(), &Mono);
            inside(&s, (w, 500.0));
            assert!(says(&s, r"C:\") && says(&s, "la última") && says(&s, "…"), "{w} {:?}", texts(&s));
            assert!(acts.contains(&Act::Go(0)));
        }
        // Y un solo nombre que no cabe se recorta, sin pisar lo de su derecha.
        let long = "x".repeat(200);
        let v = Shown { chain: chain(&[r"C:\", &long]), ..shown(&disks, &[]) };
        inside(&draw(&v, (420.0, 400.0), 0.0, &look(), &Mono).0, (420.0, 400.0));
    }

    #[test]
    fn mientras_lee_dice_por_donde_va() {
        let disks = disks();
        let read =
            Shown { stage: Stage::Reading, folders: 45_123, read: 30 * GB, used: Some(120 * GB), ..shown(&disks, &[]) };
        let (s, _) = draw(&read, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "Leyendo") && says(&s, "25 %") && says(&s, "45.123 carpetas"), "{:?}", texts(&s));
        // De una carpeta suelta no se sabe cuánto falta.
        let (s, _) = draw(&Shown { used: None, ..read.clone() }, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "Leyendo") && !says(&s, "%"), "{:?}", texts(&s));
        // Nunca dice que ya está si aún no ha terminado.
        let (s, _) = draw(&Shown { read: 121 * GB, ..read }, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "99 %"), "{:?}", texts(&s));
        // Al terminar, lo que no se ha podido mirar.
        let (s, _) = draw(&Shown { denied: 12, ..shown(&disks, &[]) }, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "12 carpetas") && !says(&s, "Leyendo"), "{:?}", texts(&s));
        let (s, _) = draw(&Shown { stage: Stage::Missing, ..shown(&disks, &[]) }, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "ya no está"), "{:?}", texts(&s));
    }

    #[test]
    fn lo_que_hay_bajo_el_puntero_se_marca_y_se_dice() {
        let disks = disks();
        let at = spots(ROOM).map;
        let cell = RectF::new(at.x + 20.0, at.y + 30.0, 120.0, 80.0);
        let mut row = rows(2).remove(1);
        row.item.name = b"viaje.mp4".as_slice().into();
        let v = Shown { under: Some((cell, row)), ..shown(&disks, &[]) };
        let (s, _) = draw(&v, ROOM, 0.0, &look(), &Mono);
        assert!(s.ops.iter().any(|o| matches!(o, Op::Edge { rect, .. } if *rect == cell)));
        assert!(says(&s, "viaje.mp4") && says(&s, "Vídeo") && says(&s, "1,00 GB"), "{:?}", texts(&s));
        // La que se ha elegido en la lista, con otro color y sin decir nada.
        let v = Shown { marked: Some(cell), ..shown(&disks, &[]) };
        let (s, _) = draw(&v, ROOM, 0.0, &look(), &Mono);
        let accent = look().accent;
        assert!(s.ops.iter().any(|o| matches!(o, Op::Edge { rect, light, .. } if *rect == cell && light[0] == accent)));
        assert!(!says(&s, "viaje.mp4"));
    }

    #[test]
    fn la_lista_dibuja_solo_lo_que_se_ve() {
        let (disks, rows) = (disks(), rows(5_000));
        let v = Shown { chosen: Some(2), ..shown(&disks, &rows) };
        let end = 5_000.0 * 40.0 - (spots(ROOM).map.h - 40.0);
        for by in [0.0, 2_000.0, end] {
            let (s, acts) = draw(&v, ROOM, by, &look(), &Mono);
            inside(&s, ROOM);
            let n = acts.iter().filter(|a| matches!(a, Act::Row(_))).count();
            assert!((16..80).contains(&n), "{by}: {n}");
        }
        // Al entrar en una carpeta con menos cosas, la lista se dibuja una vez más abajo de su final.
        draw(&Shown { rows: &rows[..3], ..v.clone() }, ROOM, end, &look(), &Mono);
        let (s, acts) = draw(&v, ROOM, 0.0, &look(), &Mono);
        let list = s.ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None }).unwrap();
        // Donde dice que está cada una es donde se pulsa.
        for n in [0, 3] {
            let r = place(&v, n, ROOM).unwrap();
            assert_eq!(act(&s, &acts, r.x + 20.0, r.y + r.h / 2.0), Some(Act::Row(n)));
        }
        assert!(place(&v, 4_999, ROOM).unwrap().bottom() <= list.clip.y + list.long + 0.1);
        assert_eq!(place(&v, 5_000, ROOM), None);
        assert!(says(&s, "cosa 0") && says(&s, "4,88 TB"), "{:?}", &texts(&s)[..20]);
        // De los más grandes se dice además dónde están.
        assert!(!says(&s, r"C:\Users\ana\Videos"));
        let (s, _) = draw(&Shown { tab: Tab::Largest, ..v }, ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, r"C:\Users\ana\Videos"));
        // Una carpeta vacía lo dice.
        let (s, _) = draw(&shown(&disks, &[]), ROOM, 0.0, &look(), &Mono);
        assert!(says(&s, "No hay nada"), "{:?}", texts(&s));
    }

    fn pieces() -> Vec<treemap::Cell> {
        let file = |name: &str, size| Piece {
            what: What::File(Kind::of(name.as_bytes())),
            name: name.as_bytes().into(),
            size,
            files: 1,
        };
        let dir = |id, name: &str, size| Piece { what: What::Folder(id), name: name.as_bytes().into(), size, files: 9 };
        let mut top = vec![dir(1, "Videos", 500 * GB), file("disco.vhdx", 200 * GB), dir(2, "cosas", 9 * GB)];
        top.push(Piece { what: What::Hidden, name: Box::default(), size: 40 * GB, files: 0 });
        top.extend((0..60).map(|i| file(&format!("x{i}.dat"), GB / 4)));
        treemap::nest(RectF::new(0.0, 0.0, 700.0, 480.0), top, &mut |id| match id {
            1 => vec![
                file("viaje.mp4", 300 * GB),
                file("un nombre que no cabe en su caja.mkv", 4 * GB),
                file("a.txt", 50 * GB),
            ],
            _ => vec![file("b.exe", 9 * GB)],
        })
    }

    #[test]
    fn en_el_mapa_cada_letrero_cabe_en_su_caja() {
        let cells = pieces();
        let ops = map(&cells, true, &look(), &Mono);
        for op in &ops {
            let Op::Text { rect, text, font, .. } = op else { continue };
            let cell = &cells[treemap::under(&cells, rect.x + 1.0, rect.y + rect.h / 2.0).unwrap()];
            assert!(rect.right() <= cell.rect.right() + 0.1 && rect.bottom() <= cell.rect.bottom() + 0.1, "{text}");
            assert!(Mono.text(text, font).0 <= rect.w + 0.1 || rect.w >= 30.0, "{text} {rect:?}");
        }
        let all: Vec<_> =
            ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(&**text) } else { None }).collect();
        for t in ["Videos", "viaje.mp4", "300 GB", "disco.vhdx"] {
            assert!(all.contains(&t), "{t} {all:?}");
        }
        assert!(all.iter().any(|t| t.contains("no deja ver")), "{all:?}");
    }

    #[test]
    fn al_entrar_en_una_caja_crece_hasta_llenar_el_hueco() {
        let room = (700.0, 480.0);
        let whole = RectF::new(0.0, 0.0, room.0, room.1);
        let near = |a: RectF, b: RectF| [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 0.5);
        for cell in [
            RectF::new(350.0, 120.0, 140.0, 48.0),
            RectF::new(0.0, 0.0, 700.0, 48.0),
            RectF::new(690.0, 470.0, 10.0, 10.0),
            whole,
        ] {
            let [outer, inner] = zoom(cell, room, 0.0);
            assert!(near(outer, whole) && near(inner, cell), "{cell:?} {outer:?} {inner:?}");
            let mut last = inner;
            for i in 0..=20 {
                let [outer, inner] = zoom(cell, room, i as f32 / 20.0);
                // La caja sigue estando en su sitio del mapa de fuera, que siempre tapa el hueco.
                let (kx, ky) = (outer.w / room.0, outer.h / room.1);
                let there = RectF::new(outer.x + cell.x * kx, outer.y + cell.y * ky, cell.w * kx, cell.h * ky);
                assert!(near(there, inner), "{cell:?} {i} {there:?} {inner:?}");
                assert!(outer.x <= 0.01 && outer.y <= 0.01, "{outer:?}");
                assert!(outer.right() >= room.0 - 0.01 && outer.bottom() >= room.1 - 0.01, "{outer:?}");
                assert!(inner.w >= last.w - 0.01 && inner.h >= last.h - 0.01);
                last = inner;
            }
            assert!(near(last, whole), "{cell:?} {last:?}");
        }
    }

    #[test]
    fn de_una_carpeta_a_otra_se_pasa_por_su_caja() {
        // En la raíz se ven la 1, que va abierta, y la 2; dentro de la 1, la 5.
        let dir = |id, size| Piece { what: What::Folder(id), name: b"c".as_slice().into(), size, files: 1 };
        let whole = RectF::new(0.0, 0.0, 700.0, 480.0);
        let root = treemap::nest(whole, vec![dir(1, 600), dir(2, 300)], &mut |id| match id {
            1 => vec![dir(5, 500), dir(6, 100)],
            _ => vec![],
        });
        let deep = treemap::nest(whole, vec![dir(8, 10)], &mut |_| vec![]);
        let cell = |id| root.iter().find(|c| c.item.what == What::Folder(id)).unwrap().rect;
        let go = |from: &[Id], to: &[Id]| {
            let of = |chain: &[Id]| if chain.len() == 1 { root.clone() } else { deep.clone() };
            way((from, &of(from)), (to, &of(to)))
        };
        assert_eq!(go(&[0], &[0, 2]), Way::In(cell(2)));
        assert_eq!(go(&[0], &[0, 1, 5]), Way::In(cell(5)));
        assert_eq!(go(&[0, 2], &[0]), Way::Out(cell(2)));
        // Más adentro de lo que se ve: por la última que se vea.
        assert_eq!(go(&[0], &[0, 1, 5, 77]), Way::In(cell(5)));
        assert_eq!(go(&[0, 1, 5, 77], &[0]), Way::Out(cell(5)));
        // Una que no se ve, otra que no tiene que ver, o la misma vuelta a dibujar.
        assert_eq!(go(&[0], &[0, 3]), Way::Fade);
        assert_eq!(go(&[0, 2], &[0, 1]), Way::Fade);
        assert_eq!(go(&[0], &[0]), Way::Fade);
    }

    #[test]
    fn una_caja_se_encuentra_otra_vez_aunque_cambie_de_tamano() {
        let file =
            |name: &str, size| Piece { what: What::File(Kind::Other), name: name.as_bytes().into(), size, files: 1 };
        let dir = |id, size| Piece { what: What::Folder(id), name: b"c".as_slice().into(), size, files: 2 };
        // Dentro de la 7 hay uno que se llama como el de fuera.
        let cells =
            treemap::nest(RectF::new(0.0, 0.0, 700.0, 480.0), vec![dir(7, 600), file("a.bin", 300)], &mut |_| {
                vec![file("a.bin", 400), file("b.bin", 200)]
            });
        assert_eq!(cells.len(), 4);
        for (n, c) in cells.iter().enumerate() {
            let r = row(&cells, n, 3);
            assert_eq!((&r.item, r.at), (&c.item, if c.from.is_some() { 7 } else { 3 }));
            let mut later = r.clone();
            (later.item.size, later.item.files) = (1, 50);
            assert!(r.is(&later));
            assert_eq!(cell(&cells, 3, &later), Some(n));
            assert_eq!(cells.iter().enumerate().filter(|(m, _)| row(&cells, *m, 3).is(&r)).count(), 1);
        }
    }

    #[test]
    fn las_filas_se_quedan_donde_estaban() {
        let row = |name: &str, what, size| Row {
            item: Piece { what, name: name.as_bytes().into(), size, files: 1 },
            at: 3,
            note: String::new(),
        };
        let (dir, file, rest) = (What::Folder(5), What::File(Kind::Other), What::Rest);
        let was = [row("a", dir, 9), row("b", file, 5), row("c", file, 4), row("", rest, 1)];
        let now = [row("d", file, 20), row("c", file, 12), row("a", dir, 11), row("e", file, 7), row("", rest, 9)];
        let got = in_place(&was, now.to_vec());
        // La que ya no está deja sitio, y las nuevas van detrás, de más a menos.
        assert_eq!(got, [2, 1, 0, 3, 4].map(|i| now[i].clone()));
        assert_eq!(in_place(&[], now.to_vec()), now);
    }

    #[test]
    fn un_mapa_da_paso_a_otro_sin_que_se_vea_el_fondo() {
        let (room, cell) = ((700.0, 480.0), RectF::new(100.0, 50.0, 200.0, 120.0));
        let whole = RectF::new(0.0, 0.0, room.0, room.1);
        let near = |a: RectF, b: RectF| [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 0.01);
        for (way, from) in [(Way::Fade, whole), (Way::In(cell), cell), (Way::Out(cell), whole)] {
            let [(old, seen), (new, hidden)] = way.at(room, 0.0);
            assert!(near(old, whole) && (seen, hidden) == (1.0, 0.0), "{way:?} {old:?}");
            if !matches!(way, Way::Out(_)) {
                assert!(near(new, from), "{way:?} {new:?}");
            }
            let [(old, hidden), (new, seen)] = way.at(room, 1.0);
            assert!(near(new, whole) && (seen, hidden) == (1.0, 0.0), "{way:?} {new:?}");
            if let Way::Out(cell) = way {
                assert!(near(old, cell), "{old:?}");
            }
            for i in 0..=20 {
                let [(_, a), (_, b)] = way.at(room, i as f32 / 20.0);
                assert!((1.0 - a) * (1.0 - b) < 0.15, "{i}: {a} y {b}");
            }
        }
    }

    #[test]
    fn el_color_dice_de_que_es_y_se_lee_encima() {
        let near =
            |a: Color, b: Color| [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)].iter().all(|d| *d < 25);
        for light in [false, true] {
            let v = if light { 250 } else { 25 };
            let k = Look { background: Color { r: v, g: v, b: v, a: 255 }, ..look() };
            let all: Vec<Color> = Group::ALL.iter().map(|g| g.color(&k)).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| !near(*a, *b)), "{all:?}");
                assert!(!near(*a, k.background));
            }
        }
        // Lo que se puede querer borrar tiene color; lo demás va en gris.
        assert_eq!(Group::of(Kind::Video), Group::of(Kind::Picture));
        assert_ne!(Group::of(Kind::Video), Group::of(Kind::Packed));
        let grey = |g: Group| {
            let c = g.color(&look());
            c.r.abs_diff(c.g) < 20 && c.g.abs_diff(c.b) < 20
        };
        assert!(grey(Group::of(Kind::Program)) && grey(Group::of(Kind::Other)) && !grey(Group::of(Kind::Document)));
    }

    #[test]
    fn la_leyenda_dice_que_es_cada_color_si_cabe() {
        let disks = disks();
        let (s, _) = draw(&shown(&disks, &[]), (1400.0, 800.0), 0.0, &look(), &Mono);
        assert!(says(&s, "Programas") && says(&s, "Documentos"), "{:?}", texts(&s));
        for w in [420.0, 640.0, 800.0, 1000.0] {
            let (s, _) = draw(&shown(&disks, &[]), (w, 500.0), 0.0, &look(), &Mono);
            inside(&s, (w, 500.0));
        }
    }

    fn usable(row: &Row, tab: Tab, delete: bool) -> Vec<Act> {
        let (items, acts) = menu(row.item.what, tab, delete, true);
        let act = |i: &Item<usize>| if let Does::Act(n) = i.does { Some(acts[n]) } else { None };
        items.iter().filter_map(act).collect()
    }

    #[test]
    fn el_menu_ofrece_lo_que_se_puede_hacer() {
        let all = rows(3);
        let (dir, file) = (&all[0], &all[1]);
        assert_eq!(usable(dir, Tab::Here, true), [Act::Enter, Act::Folder, Act::Copy, Act::Delete]);
        assert_eq!(usable(file, Tab::Here, true), [Act::Open, Act::Folder, Act::Copy, Act::Delete]);
        assert_eq!(usable(file, Tab::Largest, true), [Act::Enter, Act::Open, Act::Folder, Act::Copy, Act::Delete]);
        // Lo que Windows necesita no se ofrece borrarlo.
        assert!(!usable(dir, Tab::Here, false).contains(&Act::Delete));
        // De lo que va junto, o no se ve, no hay nada que hacer.
        let mut rest = file.clone();
        rest.item.what = What::Rest;
        assert!(usable(&rest, Tab::Here, true).is_empty());
    }

    #[test]
    fn antes_de_borrar_se_dice_que_es_y_adonde_va() {
        let t = question("Juegos viejos", 12 * GB + GB / 2, Some(1_234), true);
        for part in ["«Juegos viejos»", "Papelera", "12,5 GB", "1.234 archivos"] {
            assert!(t.contains(part), "{part}: {t}");
        }
        let t = question("disco.iso", 5 * GB, None, false);
        assert!(t.contains("“disco.iso”") && t.contains("5.00 GB") && !t.contains("files"), "{t}");
        // Si no cabe se dice cuánto cabe; si no hay Papelera, no.
        let t = refusal("copia.vhdx", 45 * GB, No::Room(13 * GB), true);
        assert!(t.contains("45,0 GB") && t.contains("13,0 GB") && t.contains("para siempre"), "{t}");
        let t = refusal("copia.vhdx", 45 * GB, No::Bin, true);
        assert!(!t.contains("GB") && t.contains("apagada") && t.contains("para siempre"), "{t}");
        let t = refusal("copia.vhdx", 45 * GB, No::Long, true);
        assert!(!t.contains("apagada") && t.contains("larga") && t.contains("para siempre"), "{t}");
    }
}
