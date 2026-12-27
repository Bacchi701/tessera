//! Panel de inicio: qué enseña, dónde va cada cosa y cómo se recorre.

use crate::catalog::Group;
use crate::command::{Command, Power};
use crate::panels::{Look, glyph};
use crate::ui::{Align, Measure, Op, RectF, Scene, Scroll};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub image: Option<u64>,
    /// Símbolo de [`crate::panels::symbol`] si no hay imagen.
    pub glyph: &'static str,
}

/// Cómo se enseñan los elementos de una sección.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Icono grande con el nombre debajo.
    #[default]
    Tiles,
    /// Icono pequeño con el nombre al lado.
    Names,
    /// Una fila para cada uno, con una explicación.
    Rows,
}

impl Shape {
    /// Cuántos van en cada fila y lo que ocupa una.
    fn grid(self) -> (usize, f32) {
        match self {
            Shape::Tiles => (6, 90.0),
            Shape::Names => (3, 40.0),
            Shape::Rows => (1, 51.0),
        }
    }
}

/// Un grupo que se puede plegar pulsando su título.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    pub group: Group,
    pub count: usize,
    pub closed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    /// Vacío, sin título.
    pub title: String,
    /// Aclaración a la derecha del título.
    pub note: &'static str,
    pub shape: Shape,
    /// Ninguno si está plegada.
    pub items: Vec<Item>,
    pub fold: Option<Fold>,
}

/// Dónde va cada cosa, en puntos desde lo alto de la lista.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub titles: Vec<RectF>,
    /// Los elementos de todas las secciones, seguidos.
    pub items: Vec<RectF>,
    pub height: f32,
}

/// Lo que hay que enseñar.
pub struct Start<'a> {
    pub query: &'a str,
    pub sections: &'a [Section],
    pub layout: &'a Layout,
    pub selected: Option<usize>,
    /// Alto del hueco de la lista y cuánto ha subido.
    pub height: f32,
    pub scroll: f32,
    pub spanish: bool,
    /// Se buscan también archivos.
    pub files: bool,
    /// Segundo clic pendiente para apagar o reiniciar.
    pub confirm: Option<Power>,
    pub loading: bool,
}

pub const WIDTH: f32 = 720.0;
const SIDE: f32 = 18.0;
const INNER: f32 = WIDTH - 2.0 * SIDE;
const FIELD: f32 = 46.0;
const TOP: f32 = SIDE + FIELD + 8.0;
const FOOT: f32 = 52.0;
const TITLE: f32 = 34.0;
/// Aire entre una sección y la siguiente.
const GAP: f32 = 10.0;

/// Alto de la lista que cabe en un panel de `room` puntos como mucho.
pub fn height(room: f32) -> f32 {
    (room - TOP - FOOT).clamp(200.0, 560.0).floor()
}

pub fn layout(sections: &[Section]) -> Layout {
    let mut l = Layout { height: GAP / 2.0, ..Default::default() };
    for s in sections {
        let mut y = l.height;
        let title = if s.title.is_empty() { 0.0 } else { TITLE };
        l.titles.push(RectF::new(SIDE, y, INNER, title));
        y += title;
        let (columns, h) = s.shape.grid();
        let w = INNER / columns as f32;
        for i in 0..s.items.len() {
            l.items.push(RectF::new(SIDE + w * (i % columns) as f32, y + h * (i / columns) as f32, w, h));
        }
        l.height = y + h * s.items.len().div_ceil(columns) as f32 + GAP;
    }
    l
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
    /// Tantos puntos hacia abajo, o hacia arriba si es negativo.
    Page(f32),
    First,
    Last,
}

impl Layout {
    /// A qué elemento se llega desde otro con el teclado.
    pub fn step(&self, from: usize, step: Step) -> usize {
        let last = self.items.len().saturating_sub(1);
        let Some(at) = self.items.get(from) else { return 0 };
        // El más cercano de la fila que esté a esa altura o la siguiente en ese sentido.
        let row = |y: f32, down: bool| {
            let there = |r: &&RectF| if down { r.y > at.y + 0.5 && r.y >= y } else { r.y < at.y - 0.5 && r.y <= y };
            let ys = self.items.iter().filter(there).map(|r| r.y);
            let y = if down { ys.reduce(f32::min) } else { ys.reduce(f32::max) }?;
            let apart = |i: &usize| (self.items[*i].x + self.items[*i].w / 2.0 - at.x - at.w / 2.0).abs();
            let same = (0..self.items.len()).filter(|i| (self.items[*i].y - y).abs() < 0.5);
            same.min_by(|a, b| apart(a).total_cmp(&apart(b)))
        };
        match step {
            Step::Left => from.saturating_sub(1),
            Step::Right => (from + 1).min(last),
            Step::Down => row(at.y, true).unwrap_or(from),
            Step::Up => row(at.y, false).unwrap_or(from),
            Step::Page(by) if by > 0.0 => row(at.y + by, true).unwrap_or(last),
            Step::Page(by) => row(at.y + by, false).unwrap_or(0),
            Step::First => 0,
            Step::Last => last,
        }
    }

    /// Lo más que puede subir la lista en un hueco de `height` puntos.
    pub fn most(&self, height: f32) -> f32 {
        (self.height - height).max(0.0)
    }

    /// Cuánto tiene que subir la lista para que se vea un elemento, moviéndola lo
    /// menos posible desde `scroll`.
    pub fn reveal(&self, i: usize, scroll: f32, height: f32) -> f32 {
        let Some(r) = self.items.get(i) else { return 0.0 };
        // Con su título, si está justo debajo.
        let title = self.titles.iter().find(|t| (t.bottom() - r.y).abs() < 0.5).map_or(r.y, |t| t.y);
        scroll.max(r.bottom() + GAP - height).min(title - GAP / 2.0).clamp(0.0, self.most(height))
    }

    /// Los elementos que se ven.
    pub fn seen(&self, scroll: f32, height: f32) -> impl Iterator<Item = usize> {
        let on = move |r: &RectF| r.bottom() > scroll && r.y < scroll + height;
        self.items.iter().enumerate().filter(move |(_, r)| on(r)).map(|(i, _)| i)
    }
}

pub fn start(v: &Start, k: &Look, m: &dyn Measure) -> ((f32, f32), Scene) {
    let height = TOP + v.height + FOOT;
    let mut s = k.frame(WIDTH, height);
    let tr = |es: &'static str, en: &'static str| if v.spanish { es } else { en };

    // Campo de búsqueda.
    let field = RectF::new(SIDE, SIDE, INNER, FIELD);
    s.rect(field, 10.0, k.card);
    let icon = RectF::new(field.x + 4.0, field.y, 40.0, FIELD);
    s.text(icon, glyph("search"), &k.symbols(16.0), k.dim, Align::Center);
    let font = k.font(16.0, 400);
    let at = RectF::new(field.x + 48.0, field.y, INNER - 64.0, FIELD);
    let caret = |x: f32| RectF::new(x, at.y + 13.0, 1.5, FIELD - 26.0);
    if v.query.is_empty() {
        let hint = if v.files {
            tr("Busca un programa, un archivo, una cuenta o en la web", "Search apps, files, sums or the web")
        } else {
            tr("Busca un programa, una cuenta o en la web", "Search apps, sums or the web")
        };
        s.text(at, hint, &font, k.dim, Align::Left);
        s.rect(caret(at.x - 3.0), 0.0, k.accent);
    } else {
        // Se ve siempre el final, que es donde se escribe.
        let mut shown = v.query;
        while m.text(shown, &font).0 > at.w {
            let mut c = shown.chars();
            c.next();
            shown = c.as_str();
        }
        s.text(at, shown, &font, k.text, Align::Left);
        s.rect(caret((at.x + m.text(shown, &font).0).min(at.right())), 0.0, k.accent);
    }

    if v.sections.iter().all(|s| s.items.is_empty() && s.fold.is_none()) {
        let text = if v.loading {
            tr("Leyendo tus programas…", "Reading your apps…")
        } else {
            tr("Sin resultados", "No results")
        };
        s.text(RectF::new(SIDE, TOP, INNER, 60.0), text, &k.font(14.0, 400), k.dim, Align::Center);
    } else {
        s.list(Scroll { clip: RectF::new(0.0, TOP, WIDTH - 12.0, v.height), by: v.scroll, long: v.layout.height });
        list(&mut s, v, k, m);
        s.end_list(k.text.faded(0.25));
    }

    // Pie: ajustes y apagado. Lo que cierra programas pide un segundo clic.
    let y = height - FOOT;
    s.rect(RectF::new(SIDE, y, INNER, 1.0), 0.0, k.text.faded(0.08));
    let mut x = WIDTH - SIDE;
    let buttons = [
        (Power::ShutDown, "power", tr("Apagar", "Shut down")),
        (Power::Restart, "restart", tr("Reiniciar", "Restart")),
        (Power::Sleep, "sleep", tr("Suspender", "Sleep")),
        (Power::Lock, "lock", tr("Bloquear", "Lock")),
    ];
    for (what, icon, label) in buttons {
        let asked = v.confirm == Some(what);
        let ask = if v.spanish { format!("¿{label}?") } else { format!("{label}?") };
        let font = k.font(12.5, 600);
        let w = if asked { m.text(&ask, &font).0 + 26.0 } else { 38.0 };
        x -= w;
        let b = RectF::new(x, y + 8.0, w - 4.0, 34.0);
        s.click(b, 8.0, Command::Power(what));
        if asked {
            s.rect(b, 8.0, k.danger.faded(0.25));
            s.text(b, ask, &font, k.danger, Align::Center);
        } else {
            s.text(b, glyph(icon), &k.symbols(15.0), k.text, Align::Center);
        }
    }
    let b = RectF::new(SIDE, y + 8.0, 34.0, 34.0);
    s.click(b, 8.0, Command::Open("ms-settings:".into()));
    s.text(b, glyph("settings"), &k.symbols(15.0), k.text, Align::Center);
    ((WIDTH, height), s)
}

fn list(s: &mut Scene, v: &Start, k: &Look, m: &dyn Measure) {
    let down = |r: &RectF| RectF::new(r.x, r.y + TOP, r.w, r.h);
    let mut n = 0;
    for (section, title) in v.sections.iter().zip(&v.layout.titles) {
        if !section.title.is_empty() {
            let r = down(title);
            let font = k.font(13.0, 600);
            if let Some(f) = section.fold {
                s.click(RectF::new(r.x, r.y + 2.0, r.w, r.h - 4.0), 8.0, Command::Fold(f.group));
                let x = r.x + 16.0 + m.text(&section.title, &font).0;
                let count = RectF::new(x, r.y, 60.0, r.h);
                s.text(count, f.count.to_string(), &k.font(12.0, 400), k.dim, Align::Left);
                let arrow = RectF::new(r.right() - 34.0, r.y, 30.0, r.h);
                s.text(arrow, glyph(if f.closed { "down" } else { "up" }), &k.symbols(10.0), k.dim, Align::Center);
            }
            let at = RectF::new(r.x + 8.0, r.y, r.w - 90.0, r.h);
            s.text(at, section.title.as_str(), &font, k.text.faded(0.85), Align::Left);
            if !section.note.is_empty() {
                let at = RectF::new(r.x + 120.0, r.y, r.w - 132.0, r.h);
                s.text(at, section.note, &k.font(12.0, 400), k.dim, Align::Right);
            }
        }
        for item in &section.items {
            let Some(r) = v.layout.items.get(n).map(down) else { return };
            let lit = |s: &mut Scene, cell: RectF| {
                s.click(cell, 10.0, Command::Pick(n));
                if Some(n) == v.selected {
                    s.rect(cell, 10.0, k.accent.faded(0.22));
                }
            };
            match section.shape {
                Shape::Tiles => {
                    let cell = r.inset(3.0);
                    lit(s, cell);
                    let side = 36.0;
                    // En un punto entero, para que el icono salga nítido.
                    let x = (cell.x + (cell.w - side) / 2.0).round();
                    picture(s, item, RectF::new(x, cell.y + 11.0, side, side), k);
                    let label = RectF::new(cell.x + 6.0, cell.y + 54.0, cell.w - 12.0, 22.0);
                    s.text(label, item.title.as_str(), &k.font(12.0, 400), k.text, Align::Center);
                }
                Shape::Names => {
                    let cell = RectF::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
                    lit(s, cell);
                    picture(s, item, RectF::new(r.x + 9.0, r.y + 8.0, 24.0, 24.0), k);
                    let label = RectF::new(r.x + 43.0, r.y, r.w - 51.0, r.h);
                    s.text(label, item.title.as_str(), &k.font(12.5, 400), k.text, Align::Left);
                }
                Shape::Rows => {
                    let cell = RectF::new(r.x, r.y, r.w, r.h - 4.0);
                    lit(s, cell);
                    picture(s, item, RectF::new(cell.x + 12.0, cell.y + 9.0, 28.0, 28.0), k);
                    let small = k.font(12.0, 400);
                    let dw = (m.text(&item.detail, &small).0 + 4.0).min(r.w * 0.4);
                    let label = RectF::new(cell.x + 54.0, cell.y, cell.w - 54.0 - dw - 28.0, cell.h);
                    s.text(label, item.title.as_str(), &k.font(14.0, 500), k.text, Align::Left);
                    let detail = RectF::new(cell.right() - dw - 14.0, cell.y, dw, cell.h);
                    s.text(detail, item.detail.as_str(), &small, k.dim, Align::Right);
                }
            }
            n += 1;
        }
    }
}

fn picture(s: &mut Scene, item: &Item, rect: RectF, k: &Look) {
    match item.image {
        Some(image) => s.ops.push(Op::Image { rect, image, alpha: 1.0 }),
        None => s.text(rect, glyph(item.glyph), &k.symbols(rect.h * 0.7), k.ink(), Align::Center),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::tests::{Mono, inside, look};

    fn sections(sizes: &[(Shape, usize)]) -> Vec<Section> {
        let item = Item {
            title: "Programa con un nombre larguísimo que no cabe".into(),
            detail: "Aplicación".into(),
            ..Default::default()
        };
        let section = |(i, (shape, n)): (usize, &(Shape, usize))| Section {
            title: if *shape == Shape::Rows { String::new() } else { format!("Sección {i}") },
            note: if i == 0 { "Una aclaración" } else { "" },
            shape: *shape,
            items: vec![item.clone(); *n],
            fold: (*shape == Shape::Names).then_some(Fold { group: Group::Code, count: 12, closed: *n == 0 }),
        };
        sizes.iter().enumerate().map(section).collect()
    }

    fn drawn(sections: &[Section], scroll: f32, height: f32) -> (Layout, (f32, f32), Scene) {
        let l = layout(sections);
        let v = Start {
            query: &"x".repeat(500),
            sections,
            layout: &l,
            selected: Some(1),
            height,
            scroll,
            spanish: true,
            files: true,
            confirm: Some(Power::ShutDown),
            loading: false,
        };
        let (size, s) = start(&v, &look(), &Mono);
        (l, size, s)
    }

    #[test]
    fn todo_cabe_y_se_llega_a_todo() {
        let many = [(Shape::Tiles, 8), (Shape::Tiles, 6), (Shape::Names, 40), (Shape::Names, 1), (Shape::Names, 0)];
        for (sizes, height) in [(&many[..], 400.0), (&[(Shape::Rows, 41)][..], 560.0), (&[][..], 200.0)] {
            let all = sections(sizes);
            let total: usize = sizes.iter().map(|s| s.1).sum();
            let (l, size, s) = drawn(&all, 0.0, height);
            inside(size, &s);
            assert_eq!(l.items.len(), total);
            let mut reached = vec![false; total];
            for step in 0..=(l.most(height) / 100.0).ceil() as usize {
                let scroll = (step as f32 * 100.0).min(l.most(height));
                let (_, _, s) = drawn(&all, scroll, height);
                for h in s.hits.iter().filter(|h| h.seen().is_some()) {
                    if let Command::Pick(i) = h.command {
                        reached[i] = true;
                    }
                }
            }
            assert!(reached.iter().all(|r| *r), "{sizes:?}");
        }
    }

    #[test]
    fn el_teclado_pasa_de_una_seccion_a_otra() {
        // 0-7 en cuadros de seis columnas, 8-12 en tres columnas, 13 y 14 en otra.
        let l = layout(&sections(&[(Shape::Tiles, 8), (Shape::Names, 5), (Shape::Names, 0), (Shape::Names, 2)]));
        for (from, step, want) in [
            (0, Step::Down, 6),
            (5, Step::Down, 7),
            (7, Step::Down, 8),
            (6, Step::Up, 0),
            (9, Step::Up, 7),
            (8, Step::Down, 11),
            (10, Step::Down, 12),
            (11, Step::Down, 13),
            (13, Step::Down, 13),
            (2, Step::Up, 2),
            (7, Step::Right, 8),
            (8, Step::Left, 7),
            (0, Step::Left, 0),
            (14, Step::Right, 14),
            (3, Step::Last, 14),
            (3, Step::First, 0),
            (0, Step::Page(100.0), 8),
            (14, Step::Page(-5000.0), 0),
            (0, Step::Page(5000.0), 14),
            (99, Step::Down, 0),
        ] {
            assert_eq!(l.step(from, step), want, "{from} {step:?}");
        }
        assert_eq!(Layout::default().step(0, Step::Down), 0);
    }

    #[test]
    fn se_ve_lo_elegido_moviendo_lo_justo() {
        let l = layout(&sections(&[(Shape::Tiles, 12), (Shape::Names, 60)]));
        let h = 300.0;
        assert_eq!(l.reveal(0, 0.0, h), 0.0);
        let down = l.reveal(71, 0.0, h);
        assert_eq!(down, l.most(h), "el último, con el hueco de abajo");
        assert_eq!(l.reveal(71, down, h), down, "ya se ve: no se mueve");
        // Al subir se ve también el título de su sección.
        let up = l.reveal(12, down, h);
        assert!(up <= l.titles[1].y && l.seen(up, h).any(|i| i == 12));
        assert_eq!(l.reveal(0, down, h), 0.0);
        assert!(l.seen(0.0, h).count() < 40);
        for i in 0..72 {
            for from in [0.0, 200.0, down] {
                let r = l.items[i];
                let to = l.reveal(i, from, h);
                assert!(r.y >= to && r.bottom() <= to + h, "{i} desde {from}: {to} {r:?}");
            }
        }
    }

    #[test]
    fn plegado_solo_queda_el_titulo() {
        let all = sections(&[(Shape::Names, 0)]);
        let (l, _, s) = drawn(&all, 0.0, 300.0);
        assert!(l.items.is_empty());
        assert!(s.hits.iter().any(|h| h.command == Command::Fold(Group::Code) && h.seen().is_some()));
        let texts = s.ops.iter().filter(|o| matches!(o, Op::Text { text, .. } if text == "12" || text == "Sección 0"));
        assert_eq!(texts.count(), 2);
    }
}
