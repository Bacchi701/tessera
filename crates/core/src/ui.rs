//! Disposición de barra y widgets. Convierte un árbol declarativo en una lista
//! de dibujo; si la lista no cambia respecto a la anterior no se repinta nada.

use crate::command::Command;
use crate::template::{Snapshot, Source, Template};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.strip_prefix('#')?;
        if !h.is_ascii() || !matches!(h.len(), 6 | 8) {
            return None;
        }
        let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        Some(Color { r: b(0)?, g: b(2)?, b: b(4)?, a: if h.len() == 8 { b(6)? } else { 255 } })
    }
    pub fn faded(self, by: f32) -> Color {
        Color { a: (self.a as f32 * by) as u8, ..self }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w: w.max(0.0), h: h.max(0.0) }
    }
    pub fn inset(&self, p: f32) -> Self {
        Self::new(self.x + p, self.y + p, self.w - 2.0 * p, self.h - 2.0 * p)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: String,
    pub size: f32,
    pub weight: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text {
        text: Template,
        font: Font,
        align: Align,
    },
    /// Barra horizontal de progreso.
    Gauge {
        value: Source,
        max: f32,
        track: Color,
    },
    Ring {
        value: Source,
        max: f32,
        track: Color,
        thickness: f32,
    },
    Graph {
        value: Source,
        max: f32,
    },
    Workspaces {
        font: Font,
        accent: Color,
    },
    /// Programas anclados y abiertos.
    Apps {
        size: f32,
        accent: Color,
    },
    Row(Vec<Node>),
    Column(Vec<Node>),
    Spacer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub color: Color,
    pub background: Option<Color>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub padding: f32,
    pub gap: f32,
    pub radius: f32,
    pub on_click: Option<Command>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Rect {
        rect: RectF,
        radius: f32,
        color: Color,
    },
    Text {
        rect: RectF,
        text: String,
        font: Font,
        color: Color,
        align: Align,
    },
    Ring {
        rect: RectF,
        thickness: f32,
        fraction: f32,
        color: Color,
    },
    /// Imagen guardada por quien dibuja; si no la tiene, no pinta nada.
    Image {
        rect: RectF,
        image: u64,
    },
    /// Puntos ya en coordenadas de la superficie, con relleno hasta `base`.
    Graph {
        points: Vec<(f32, f32)>,
        base: f32,
        color: Color,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rect: RectF,
    pub command: Command,
    pub radius: f32,
    /// Cuántas operaciones había al añadirla: el resalte va justo detrás.
    pub at: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub ops: Vec<Op>,
    pub hits: Vec<Hit>,
}

impl Scene {
    pub fn hit(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.rect.contains(x, y))
    }

    pub fn rect(&mut self, rect: RectF, radius: f32, color: Color) {
        self.ops.push(Op::Rect { rect, radius, color });
    }

    pub fn text(&mut self, rect: RectF, text: impl Into<String>, font: &Font, color: Color, align: Align) {
        self.ops.push(Op::Text { rect, text: text.into(), font: font.clone(), color, align });
    }

    /// Hace pulsable lo que se dibuje a continuación.
    pub fn click(&mut self, rect: RectF, radius: f32, command: Command) {
        self.hits.push(Hit { rect, command, radius, at: self.ops.len() });
    }

    /// Resalta lo que hay bajo el puntero.
    pub fn highlight(&mut self, x: f32, y: f32, color: Color) {
        if let Some((rect, radius, at)) = self.hit(x, y).map(|h| (h.rect, h.radius, h.at)) {
            self.ops.insert(at.min(self.ops.len()), Op::Rect { rect, radius, color });
        }
    }
}

pub trait Measure {
    fn text(&self, text: &str, font: &Font) -> (f32, f32);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WsInfo {
    pub index: u8,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AppInfo {
    pub image: u64,
    pub windows: usize,
    pub active: bool,
}

pub const HISTORY: usize = 60;

#[derive(Default)]
pub struct Data {
    pub snap: Snapshot,
    pub workspaces: Vec<WsInfo>,
    pub apps: Vec<AppInfo>,
    pub history: BTreeMap<Source, VecDeque<f32>>,
}

impl Data {
    pub fn record(&mut self, graphs: &BTreeSet<Source>) {
        self.history.retain(|k, _| graphs.contains(k));
        for g in graphs {
            let h = self.history.entry(g.clone()).or_default();
            if h.len() == HISTORY {
                h.pop_front();
            }
            h.push_back(g.value(&self.snap));
        }
    }
}

const DEFAULT_GRAPH: (f32, f32) = (120.0, 40.0);
const WS_PAD: f32 = 9.0;
/// Aire a cada lado de un icono de programa.
const APP_PAD: f32 = 8.0;

impl Node {
    pub fn sources(&self, all: &mut BTreeSet<Source>, graphs: &mut BTreeSet<Source>) {
        match &self.kind {
            Kind::Text { text, .. } => text.sources(all),
            Kind::Gauge { value, .. } | Kind::Ring { value, .. } => drop(all.insert(value.clone())),
            Kind::Graph { value, .. } => {
                all.insert(value.clone());
                graphs.insert(value.clone());
            }
            Kind::Row(c) | Kind::Column(c) => c.iter().for_each(|n| n.sources(all, graphs)),
            Kind::Workspaces { .. } => drop(all.insert(Source::Workspace)),
            Kind::Spacer | Kind::Apps { .. } => {}
        }
    }

    fn is_spacer(&self) -> bool {
        matches!(self.kind, Kind::Spacer) && self.width.is_none() && self.height.is_none()
    }

    pub fn size(&self, d: &Data, m: &dyn Measure) -> (f32, f32) {
        let (w, h) = match &self.kind {
            Kind::Text { text, font, .. } => {
                let t = text.render(&d.snap);
                if t.is_empty() { (0.0, 0.0) } else { m.text(&t, font) }
            }
            Kind::Gauge { .. } => (80.0, 6.0),
            Kind::Ring { .. } => (48.0, 48.0),
            Kind::Graph { .. } => DEFAULT_GRAPH,
            Kind::Workspaces { font, .. } => d.workspaces.iter().fold((0.0, 0.0), |(w, h), ws| {
                let (tw, th) = m.text(&ws.index.to_string(), font);
                (w + tw.max(th * 0.6) + 2.0 * WS_PAD, f32::max(h, th + 6.0))
            }),
            Kind::Apps { size, .. } => (d.apps.len() as f32 * (size + 2.0 * APP_PAD), size + 2.0 * APP_PAD),
            Kind::Row(c) => stack(c, self.gap, d, m, |s| s),
            Kind::Column(c) => swap(stack(c, self.gap, d, m, swap)),
            Kind::Spacer => (0.0, 0.0),
        };
        (self.width.unwrap_or(w + 2.0 * self.padding), self.height.unwrap_or(h + 2.0 * self.padding))
    }

    pub fn draw(&self, rect: RectF, d: &Data, m: &dyn Measure, out: &mut Scene) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        if let Some(color) = self.background {
            out.ops.push(Op::Rect { rect, radius: self.radius, color });
        }
        if let Some(command) = &self.on_click {
            // Algo de aire alrededor, para que el resalte no quede pegado al texto.
            let grown = RectF::new(rect.x - 6.0, rect.y - 4.0, rect.w + 12.0, rect.h + 8.0);
            let radius = self.radius.max(6.0);
            out.click(if self.background.is_some() { rect } else { grown }, radius, command.clone());
        }
        let inner = rect.inset(self.padding);
        let fraction = |v: &Source, max: f32| (v.value(&d.snap) / max.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
        match &self.kind {
            Kind::Text { text, font, align } => {
                let text = text.render(&d.snap);
                if !text.is_empty() {
                    out.ops.push(Op::Text { rect: inner, text, font: font.clone(), color: self.color, align: *align });
                }
            }
            Kind::Gauge { value, max, track } => {
                let radius = inner.h / 2.0;
                out.ops.push(Op::Rect { rect: inner, radius, color: *track });
                // Se redondea a medio píxel para no repintar por cambios invisibles.
                let w = (inner.w * fraction(value, *max) * 2.0).round() / 2.0;
                if w > 0.0 {
                    let rect = RectF::new(inner.x, inner.y, w.max(inner.h.min(inner.w)), inner.h);
                    out.ops.push(Op::Rect { rect, radius, color: self.color });
                }
            }
            Kind::Ring { value, max, track, thickness } => {
                let side = inner.w.min(inner.h);
                let sq = RectF::new(inner.x + (inner.w - side) / 2.0, inner.y + (inner.h - side) / 2.0, side, side);
                let ring = |fraction, color| Op::Ring { rect: sq, thickness: *thickness, fraction, color };
                out.ops.push(ring(1.0, *track));
                let f = (fraction(value, *max) * 200.0).round() / 200.0;
                if f > 0.0 {
                    out.ops.push(ring(f, self.color));
                }
            }
            Kind::Graph { value, max } => {
                let Some(h) = d.history.get(value).filter(|h| h.len() > 1) else { return };
                // La red no tiene tope fijo: se escala a su propio máximo.
                let top = if value.is_network() { h.iter().copied().fold(*max, f32::max) } else { *max };
                let step = inner.w / (HISTORY - 1) as f32;
                let x0 = inner.x + inner.w - step * (h.len() - 1) as f32;
                let points = h
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        (x0 + step * i as f32, inner.y + inner.h * (1.0 - (v / top.max(1e-6)).clamp(0.0, 1.0)))
                    })
                    .collect();
                out.ops.push(Op::Graph { points, base: inner.y + inner.h, color: self.color });
            }
            Kind::Workspaces { font, accent } => {
                let mut x = inner.x;
                for ws in &d.workspaces {
                    let text = ws.index.to_string();
                    let (tw, th) = m.text(&text, font);
                    let w = tw.max(th * 0.6) + 2.0 * WS_PAD;
                    let h = (th + 6.0).min(inner.h);
                    let pill = RectF::new(x, inner.y + (inner.h - h) / 2.0, w, h);
                    out.click(pill, h / 2.0, Command::Workspace(ws.index));
                    if ws.active {
                        out.ops.push(Op::Rect { rect: pill, radius: h / 2.0, color: accent.faded(0.25) });
                    }
                    let color = if ws.active { *accent } else { self.color };
                    out.ops.push(Op::Text { rect: pill, text, font: font.clone(), color, align: Align::Center });
                    x += w;
                }
            }
            Kind::Apps { size, accent } => {
                let side = size + 2.0 * APP_PAD;
                let y = inner.y + (inner.h - side) / 2.0;
                for (i, app) in d.apps.iter().enumerate() {
                    let cell = RectF::new(inner.x + side * i as f32, y, side, side);
                    if cell.x + cell.w > inner.x + inner.w + 0.5 {
                        break;
                    }
                    out.click(cell.inset(2.0), 8.0, Command::App(i));
                    out.ops.push(Op::Image { rect: cell.inset(APP_PAD), image: app.image });
                    if app.windows > 0 {
                        let w = if app.active { 14.0 } else { 5.0 };
                        let mark = RectF::new(cell.x + (side - w) / 2.0, cell.y + side - 4.5, w, 3.0);
                        out.rect(mark, 1.5, if app.active { *accent } else { self.color });
                    }
                }
            }
            Kind::Row(c) => place(
                c,
                self.gap,
                inner.w,
                d,
                m,
                out,
                |s| s,
                |at, size, natural| {
                    let h = natural.1.min(inner.h);
                    RectF::new(inner.x + at, inner.y + (inner.h - h) / 2.0, size, h)
                },
            ),
            Kind::Column(c) => place(c, self.gap, inner.h, d, m, out, swap, |at, size, _| {
                RectF::new(inner.x, inner.y + at, inner.w, size)
            }),
            Kind::Spacer => {}
        }
    }
}

fn swap((a, b): (f32, f32)) -> (f32, f32) {
    (b, a)
}

fn stack(c: &[Node], gap: f32, d: &Data, m: &dyn Measure, axis: fn((f32, f32)) -> (f32, f32)) -> (f32, f32) {
    let mut out = (0.0f32, 0.0f32);
    let mut seen = 0;
    for n in c {
        let (main, cross) = axis(n.size(d, m));
        if main > 0.0 {
            out.0 += main + if seen > 0 { gap } else { 0.0 };
            seen += 1;
        }
        out.1 = out.1.max(cross);
    }
    out
}

/// Coloca los hijos en el eje principal. Los espaciadores se reparten lo que
/// sobra y lo que no cabe se recorta en vez de salirse.
#[allow(clippy::too_many_arguments)]
fn place(
    c: &[Node],
    gap: f32,
    total: f32,
    d: &Data,
    m: &dyn Measure,
    out: &mut Scene,
    axis: fn((f32, f32)) -> (f32, f32),
    slot: impl Fn(f32, f32, (f32, f32)) -> RectF,
) {
    let sizes: Vec<_> = c.iter().map(|n| n.size(d, m)).collect();
    let used = stack(c, gap, d, m, axis).0;
    let spacers = c.iter().filter(|n| n.is_spacer()).count();
    let extra = if spacers > 0 { (total - used).max(0.0) / spacers as f32 } else { 0.0 };
    let mut at = 0.0;
    for (n, natural) in c.iter().zip(sizes) {
        if n.is_spacer() {
            at += extra;
            continue;
        }
        let main = axis(natural).0;
        if main <= 0.0 {
            continue;
        }
        let size = main.min(total - at);
        if size <= 0.0 {
            break;
        }
        n.draw(slot(at, size, natural), d, m, out);
        at += main + gap;
    }
}

/// Fondo propio de cada zona, como islas separadas.
#[derive(Clone, Copy, Debug)]
pub struct Island {
    pub color: Color,
    pub radius: f32,
    pub padding: f32,
}

/// Barra con tres zonas. La central queda centrada en el monitor y cede espacio
/// si las laterales crecen.
pub fn bar(zones: &[Node; 3], area: RectF, island: Option<Island>, d: &Data, m: &dyn Measure) -> Scene {
    let mut out = Scene::default();
    let pad = island.map_or(0.0, |i| i.padding);
    let width = |z: &Node| {
        let w = z.size(d, m).0;
        if w > 0.0 { w + 2.0 * pad } else { 0.0 }
    };
    let [left, center, right] = zones;
    let lw = width(left).min(area.w);
    let rw = width(right).min(area.w - lw);
    let cw = width(center).min(area.w - 2.0 * lw.max(rw) - 16.0);
    let places = [(left, area.x, lw), (center, area.x + (area.w - cw) / 2.0, cw), (right, area.x + area.w - rw, rw)];
    for (zone, x, w) in places {
        if w <= 2.0 * pad {
            continue;
        }
        if let Some(i) = island {
            out.rect(RectF::new(x, area.y, w, area.h), i.radius, i.color);
        }
        zone.draw(RectF::new(x + pad, area.y, w - 2.0 * pad, area.h), d, m, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mono;
    impl Measure for Mono {
        fn text(&self, t: &str, f: &Font) -> (f32, f32) {
            (t.chars().count() as f32 * f.size * 0.5, f.size)
        }
    }

    fn node(kind: Kind) -> Node {
        Node {
            kind,
            color: Color::default(),
            background: None,
            width: None,
            height: None,
            padding: 0.0,
            gap: 4.0,
            radius: 0.0,
            on_click: None,
        }
    }
    fn text(t: &str) -> Node {
        let font = Font { family: "x".into(), size: 10.0, weight: 400 };
        node(Kind::Text { text: Template::parse(t).unwrap(), font, align: Align::Left })
    }
    fn rects(s: &Scene) -> Vec<RectF> {
        s.ops
            .iter()
            .map(|o| match o {
                Op::Text { rect, .. } | Op::Rect { rect, .. } | Op::Ring { rect, .. } | Op::Image { rect, .. } => *rect,
                Op::Graph { .. } => RectF::default(),
            })
            .collect()
    }

    #[test]
    fn el_centro_no_pisa_los_lados() {
        let d = Data::default();
        let zones = [
            node(Kind::Row(vec![text("izquierda")])),
            node(Kind::Row(vec![text(&"t".repeat(500))])),
            node(Kind::Row(vec![text("der")])),
        ];
        let s = bar(&zones, RectF::new(0.0, 0.0, 400.0, 30.0), None, &d, &Mono);
        let r = rects(&s);
        assert!(r[0].x + r[0].w <= r[1].x && r[1].x + r[1].w <= r[2].x, "{r:?}");
        assert!((r[1].x + r[1].w / 2.0 - 200.0).abs() < 0.01);
    }

    #[test]
    fn el_espaciador_empuja_al_final() {
        let row = node(Kind::Row(vec![text("ab"), node(Kind::Spacer), text("cd")]));
        let mut s = Scene::default();
        row.draw(RectF::new(0.0, 0.0, 100.0, 20.0), &Data::default(), &Mono, &mut s);
        let r = rects(&s);
        assert!((r[1].x + r[1].w - 100.0).abs() < 4.01, "{r:?}");
    }

    #[test]
    fn clic_y_colores() {
        let mut n = text("x");
        n.on_click = Some(Command::Reload);
        let mut s = Scene::default();
        n.draw(RectF::new(10.0, 10.0, 20.0, 20.0), &Data::default(), &Mono, &mut s);
        assert_eq!(s.hit(15.0, 15.0).map(|h| &h.command), Some(&Command::Reload));
        assert_eq!(s.hit(1.0, 1.0), None);
        let before = s.ops.len();
        s.highlight(15.0, 15.0, Color::default());
        assert!(matches!(s.ops[0], Op::Rect { .. }) && s.ops.len() == before + 1, "el resalte va detrás");
        assert_eq!(Color::parse("#01020304"), Some(Color { r: 1, g: 2, b: 3, a: 4 }));
        for bad in ["", "#", "123456", "#12345", "#ñ1234", "#zzzzzz"] {
            assert_eq!(Color::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn las_islas_rodean_su_contenido() {
        let d = Data { apps: vec![AppInfo { image: 1, windows: 2, active: true }; 3], ..Default::default() };
        let apps = node(Kind::Apps { size: 24.0, accent: Color::default() });
        let zones = [node(Kind::Row(vec![text("izq")])), node(Kind::Row(vec![apps])), node(Kind::Row(vec![]))];
        let island = Island { color: Color::default(), radius: 12.0, padding: 6.0 };
        let s = bar(&zones, RectF::new(0.0, 0.0, 800.0, 48.0), Some(island), &d, &Mono);
        assert_eq!(s.hits.iter().filter(|h| matches!(h.command, Command::App(_))).count(), 3);
        let islands = s.ops.iter().filter(|o| matches!(o, Op::Rect { radius: 12.0, .. })).count();
        assert_eq!(islands, 2, "una zona vacía no deja un hueco pintado");
    }

    #[test]
    fn el_historial_tiene_tope() {
        let mut d = Data::default();
        let g = BTreeSet::from([Source::Cpu]);
        (0..500).for_each(|_| d.record(&g));
        assert_eq!(d.history[&Source::Cpu].len(), HISTORY);
        d.record(&BTreeSet::new());
        assert!(d.history.is_empty());
    }
}
