//! Disposición de barra y widgets. Convierte un árbol declarativo en una lista
//! de dibujo; si la lista no cambia respecto a la anterior no se repinta nada.

use crate::center::Dial;
use crate::command::{Command, Panel};
use crate::geom::Rect;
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
        Color { a: (self.a as f32 * by.clamp(0.0, 1.0)) as u8, ..self }
    }
    /// Este color con cuatro opacidades, para el canto del vidrio.
    pub fn shades(self, by: [f32; 4]) -> [Color; 4] {
        by.map(|b| self.faded(b))
    }
    /// Más cerca del blanco que del negro.
    pub fn is_light(self) -> bool {
        0.3 * self.r as f32 + 0.59 * self.g as f32 + 0.11 * self.b as f32 > 127.5
    }
    /// De este color a otro, con `t` de 0 a 1.
    pub fn mix(self, to: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color { r: f(self.r, to.r), g: f(self.g, to.g), b: f(self.b, to.b), a: f(self.a, to.a) }
    }
    /// Para escribir con él sobre vidrio, donde lo de detrás puede ser cualquier cosa: a medio
    /// camino del color del texto, que es el que más resalta.
    pub fn on_glass(self, text: Color) -> Color {
        Color { a: self.a, ..self.mix(text, 0.5) }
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
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn meets(&self, o: &RectF) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// La parte que tienen en común.
    pub fn common(&self, o: &RectF) -> Option<Self> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        self.meets(o).then(|| Self::new(x, y, self.right().min(o.right()) - x, self.bottom().min(o.bottom()) - y))
    }
    pub fn area(&self) -> f32 {
        self.w * self.h
    }
    /// El menor que los contiene a los dos.
    pub fn union(&self, o: &RectF) -> Self {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Self::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    /// Cabe entero en otro de esquinas redondeadas, sin llegar a su borde.
    pub fn inside(&self, o: &RectF, radius: f32) -> bool {
        let o = o.inset(1.0);
        let r = (radius - 1.0).clamp(0.0, o.w.min(o.h) / 2.0);
        // Lo que se sale de la cruz del centro, que es lo que queda al quitar las esquinas.
        let past = |v: f32, from: f32, to: f32| (from + r - v).max(v - to + r).max(0.0);
        let holds = |x: f32, y: f32| past(x, o.x, o.right()).hypot(past(y, o.y, o.bottom())) <= r;
        // Es una forma convexa: basta con que estén dentro las cuatro esquinas.
        [self.x, self.right()].iter().all(|x| [self.y, self.bottom()].iter().all(|y| holds(*x, *y)))
    }
    /// Los píxeles que toca, aunque sea un poco.
    pub fn pixels(&self, scale: f32) -> Rect {
        let (x, y) = ((self.x * scale).floor() as i32, (self.y * scale).floor() as i32);
        Rect::new(x, y, (self.right() * scale).ceil() as i32 - x, (self.bottom() * scale).ceil() as i32 - y)
    }
    /// De este rectángulo a otro, con `t` de 0 a 1.
    pub fn mix(&self, to: &RectF, t: f32) -> Self {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Self::new(f(self.x, to.x), f(self.y, to.y), f(self.w, to.w), f(self.h, to.h))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
}

impl Font {
    pub fn new(family: impl Into<String>, size: f32, weight: u16) -> Self {
        Self { family: family.into(), size, weight, italic: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Cómo se reparte un texto en su hueco.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flow {
    /// En una línea, centrada a lo alto. Si no cabe, acaba en puntos suspensivos.
    Line(Align),
    /// En renglones de la misma altura, desde arriba. Con un ancho, lo que no cabe en él sigue en otro.
    Rows(Option<f32>),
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
        flow: Flow,
    },
    Ring {
        rect: RectF,
        thickness: f32,
        fraction: f32,
        color: Color,
    },
    /// Borde que va cambiando de color de la esquina de arriba a la izquierda a la de abajo a la
    /// derecha. La línea va por dentro de `rect`.
    Edge {
        rect: RectF,
        radius: f32,
        line: f32,
        light: [Color; 4],
    },
    /// Imagen guardada por quien dibuja; si no la tiene, no pinta nada.
    Image {
        rect: RectF,
        image: u64,
        alpha: f32,
    },
    /// Puntos ya en coordenadas de la superficie, con relleno hasta `base`.
    Graph {
        points: Vec<(f32, f32)>,
        base: f32,
        color: Color,
    },
    /// Una línea que puede ir a trozos, recortada a un hueco.
    Line {
        runs: Vec<Vec<(f32, f32)>>,
        width: f32,
        color: Color,
        clip: RectF,
    },
    /// Una línea que sube y baja, de lado a lado de su caja.
    Wave {
        rect: RectF,
        color: Color,
    },
    /// Lo que sigue está en una lista que se desplaza, hasta que llega otra sin nada.
    Scroll(Option<Scroll>),
}

/// Hueco por el que se ve una lista más larga que él. Lo que hay dentro no cambia al
/// moverla: solo cambia cuánto ha subido.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub clip: RectF,
    pub by: f32,
    /// Lo que mide la lista entera. Cero es que la mueve el programa, y no la ventana.
    pub long: f32,
}

impl Scroll {
    /// La marca que enseña por dónde va, a la derecha del hueco.
    fn thumb(&self) -> RectF {
        let h = (self.clip.h * self.clip.h / self.long.max(1.0)).max(30.0).min(self.clip.h);
        let y = self.by / (self.long - self.clip.h).max(1.0) * (self.clip.h - h);
        RectF::new(self.clip.right() + 3.0, self.clip.y + y, 3.0, h)
    }

    /// Lo que ha subido, en píxeles. Casi siempre son enteros, y aquí se quita lo que se desvían al contarlos en
    /// puntos: así una misma letra cae siempre igual.
    pub fn pixels(&self, scale: f32) -> f32 {
        let by = self.by * scale;
        if (by - by.round()).abs() < 0.1 { by.round() } else { by }
    }

    /// Dónde se ve algo de la lista, si se ve.
    pub fn seen(&self, r: &RectF) -> Option<RectF> {
        RectF::new(r.x, r.y - self.by, r.w, r.h).common(&self.clip)
    }
}

impl Op {
    /// Lo que puede llegar a pintar, con el suavizado de los bordes incluido.
    pub fn bounds(&self) -> RectF {
        match self {
            Op::Rect { rect, .. }
            | Op::Edge { rect, .. }
            | Op::Ring { rect, .. }
            | Op::Image { rect, .. }
            | Op::Wave { rect, .. } => rect.inset(-1.0),
            // Algunas letras se salen un poco de su caja.
            Op::Text { rect, .. } => rect.inset(-4.0),
            Op::Graph { points, base, .. } => {
                let start = points.first().map_or(RectF::default(), |p| RectF::new(p.0, *base, 0.0, 0.0));
                points.iter().fold(start, |r, p| r.union(&RectF::new(p.0, p.1, 0.0, 0.0))).inset(-2.0)
            }
            Op::Line { runs, width, clip, .. } => {
                let points = runs.iter().flatten().map(|p| RectF::new(p.0, p.1, 0.0, 0.0));
                let all = points.reduce(|a, b| a.union(&b)).map(|r| r.inset(-width / 2.0 - 1.0));
                all.and_then(|r| r.common(clip)).unwrap_or_default()
            }
            Op::Scroll(s) => s.map_or(RectF::default(), |s| s.clip),
        }
    }

    /// Lo corre a un lado y deja ver solo esa parte de él, de 0 a 1.
    pub fn drift(&mut self, dx: f32, seen: f32) {
        match self {
            Op::Rect { rect, color, .. }
            | Op::Text { rect, color, .. }
            | Op::Ring { rect, color, .. }
            | Op::Wave { rect, color } => {
                rect.x += dx;
                *color = color.faded(seen);
            }
            Op::Edge { rect, light, .. } => {
                rect.x += dx;
                *light = light.map(|c| c.faded(seen));
            }
            Op::Image { rect, alpha, .. } => {
                rect.x += dx;
                *alpha *= seen;
            }
            Op::Graph { points, color, .. } => {
                points.iter_mut().for_each(|p| p.0 += dx);
                *color = color.faded(seen);
            }
            Op::Line { runs, color, clip, .. } => {
                runs.iter_mut().flatten().for_each(|p| p.0 += dx);
                clip.x += dx;
                *color = color.faded(seen);
            }
            Op::Scroll(s) => s.iter_mut().for_each(|s| s.clip.x += dx),
        }
    }
}

/// Las operaciones que se ven y dónde pinta cada una, contando con las listas que se desplazan.
fn seen(ops: &[Op]) -> Vec<(&Op, RectF)> {
    let mut within: Option<Scroll> = None;
    let place = |op| {
        let r = Op::bounds(op);
        if let Op::Scroll(s) = op {
            within = *s;
            return Some((op, r));
        }
        Some((op, within.map_or(Some(r), |s| s.seen(&r))?))
    };
    ops.iter().filter_map(place).filter(|(_, r)| r.area() > 0.0).collect()
}

/// El menor rectángulo en el que cabe todo lo que se ve. Ninguno si no se dibuja nada.
pub fn extent(ops: &[Op]) -> Option<RectF> {
    seen(ops).into_iter().map(|(_, r)| r).reduce(|a, b| a.union(&b))
}

/// Zonas que hay que volver a pintar para pasar de una lista de dibujo a otra. Fuera de ellas, a cada punto lo
/// pintan las mismas operaciones y en el mismo orden.
pub fn changed(old: &[Op], new: &[Op]) -> Vec<RectF> {
    /// Hasta cuántas pueden entrar o salir de un mismo sitio sin que se pierda la cuenta.
    const NEAR: usize = 32;
    // Lo que no se ve no cuenta: al mover una lista, lo que sale de ella no descuadra lo demás.
    let (old, new) = (seen(old), seen(new));
    let same = |(a, b): &(&(&Op, RectF), &(&Op, RectF))| a == b;
    let head = old.iter().zip(&new).take_while(same).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(same).count();
    let (mut old, mut new) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut zones: Vec<RectF> = vec![];
    let mut mark = |ops: &[(&Op, RectF)]| ops.iter().for_each(|(_, place)| add_zone(&mut zones, *place));
    while let (Some(a), Some(b)) = (old.first(), new.first()) {
        if a == b {
            (old, new) = (&old[1..], &new[1..]);
            continue;
        }
        // Se sigue por donde antes vuelvan a coincidir. Si no se ve cerca, es la misma pieza con otro aspecto.
        let find = |ops: &[(&Op, RectF)], op| ops.iter().take(NEAR).position(|o| o == op);
        let (gone, come) = match (find(old, b), find(new, a)) {
            (Some(n), m) if m.is_none_or(|m| n <= m) => (n, 0),
            (_, Some(m)) => (0, m),
            _ => (1, 1),
        };
        mark(&old[..gone]);
        mark(&new[..come]);
        (old, new) = (&old[gone..], &new[come..]);
    }
    mark(old);
    mark(new);
    zones
}

/// Junta una zona con las que tenga encima o tan cerca que no compense separarlas.
pub fn add_zone(zones: &mut Vec<RectF>, mut zone: RectF) {
    const MANY: usize = 8;
    while let Some(i) = zones.iter().position(|z| {
        let both = z.union(&zone).area();
        both <= 1.25 * (z.area() + zone.area())
    }) {
        zone = zone.union(&zones.swap_remove(i));
    }
    zones.push(zone);
    if zones.len() > MANY {
        // Cada una cuesta por sí misma: se juntan las dos que menos hacen pintar de más.
        let pairs = (0..zones.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
        let extra = |&(a, b): &(usize, usize)| {
            let (a, b) = (zones[a], zones[b]);
            a.union(&b).area() - a.area() - b.area()
        };
        if let Some((a, b)) = pairs.min_by(|x, y| extra(x).total_cmp(&extra(y))) {
            let both = zones.swap_remove(b).union(&zones.swap_remove(a));
            add_zone(zones, both);
        }
    }
}

/// Cómo responde al ratón un elemento pulsable, de 0 a 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    pub hover: f32,
    pub press: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Su sitio donde se dibuja: en una lista, dentro de ella.
    pub rect: RectF,
    pub command: Command,
    pub radius: f32,
    /// Cuántas operaciones había al añadirla: el resalte va justo detrás.
    pub at: usize,
    pub within: Option<Scroll>,
    /// Se enciende con el puntero encima.
    pub glows: bool,
}

impl Hit {
    /// Lo que es, si es de un panel.
    pub fn dial(&self) -> Option<Dial> {
        if let Command::Dial(d) = self.command { Some(d) } else { None }
    }

    /// Dónde se ve en la superficie, si se ve.
    pub fn seen(&self) -> Option<RectF> {
        self.within.map_or(Some(self.rect), |s| s.seen(&self.rect))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub ops: Vec<Op>,
    pub hits: Vec<Hit>,
    /// Fondos translúcidos y su radio: detrás de ellos va el vidrio.
    pub glass: Vec<(RectF, f32)>,
    /// El color del texto, si se escribe sobre vidrio.
    light: Option<Color>,
    /// La lista que se está escribiendo.
    within: Option<Scroll>,
    /// Cuál de las operaciones es la marca de por dónde va la lista.
    thumb: Option<usize>,
}

impl Scene {
    /// Cuál de los elementos pulsables hay en un punto.
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.hits.iter().rposition(|h| h.seen().is_some_and(|r| r.contains(x, y)))
    }

    /// En una barra pegada al borde vale toda su altura y, en las puntas, lo que falte
    /// hasta la orilla: basta con lanzar el ratón contra el borde o la esquina.
    pub fn along(&self, x: f32, width: f32, reach: f32) -> Option<usize> {
        let apart = |h: &Hit| (h.rect.x - x).max(x - h.rect.right()).max(0.0);
        let list = self.hits.iter().enumerate().rev();
        let (i, h) = list.min_by(|a, b| apart(a.1).total_cmp(&apart(b.1)))?;
        let end = x < reach || x >= width - reach;
        (apart(h) <= if end { 2.0 * reach } else { 2.5 }).then_some(i)
    }

    /// Lo que se añada a partir de aquí va en una lista que se desplaza.
    pub fn list(&mut self, s: Scroll) {
        self.ops.push(Op::Scroll(Some(s)));
        self.within = Some(s);
    }

    /// Termina la lista. Si no cabe entera, añade una marca que enseña por dónde va y
    /// que se puede arrastrar.
    pub fn end_list(&mut self, color: Color) {
        self.ops.push(Op::Scroll(None));
        if let Some(s) = self.within.take().filter(|s| s.long > s.clip.h) {
            let margin = RectF::new(s.clip.right(), s.clip.y, 10.0, s.clip.h);
            self.click(margin, 0.0, Command::Scrollbar);
            self.thumb = Some(self.ops.len());
            self.rect(s.thumb(), 1.5, color);
        }
    }

    /// Mueve la lista sin rehacer nada. Devuelve si cambió.
    pub fn scroll(&mut self, by: f32) -> bool {
        let mut list = None;
        for op in &mut self.ops {
            if let Op::Scroll(Some(s)) = op
                && s.long > 0.0
            {
                list = Some(std::mem::replace(&mut s.by, by) != by).map(|moved| (moved, *s));
            }
        }
        let Some((true, now)) = list else { return false };
        for h in &mut self.hits {
            h.within = h.within.map(|_| now);
        }
        if let Some(Op::Rect { rect, .. }) = self.thumb.and_then(|i| self.ops.get_mut(i)) {
            *rect = now.thumb();
        }
        true
    }

    /// Lo que tiene que subir la lista para llevar el centro de la marca a una altura.
    pub fn scrolled_to(&self, y: f32) -> Option<f32> {
        let s = self.ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None })?;
        let h = s.thumb().h;
        Some(((y - s.clip.y - h / 2.0) / (s.clip.h - h).max(1.0)).clamp(0.0, 1.0) * (s.long - s.clip.h).max(0.0))
    }

    pub fn rect(&mut self, rect: RectF, radius: f32, color: Color) {
        self.ops.push(Op::Rect { rect, radius, color });
    }

    /// Hace que también los huecos reciban el ratón: Windows se lo da a lo que haya
    /// debajo donde una ventana es del todo transparente.
    pub fn solid(&mut self, rect: RectF) {
        self.rect(rect, 0.0, Color { a: 1, ..Color::default() });
    }

    /// Un borde de `line` de grueso.
    pub fn edge(&mut self, rect: RectF, radius: f32, line: f32, light: [Color; 4]) {
        self.ops.push(Op::Edge { rect, radius, line, light });
    }

    /// Un fondo de vidrio: el tinte y el canto. La luz entra por una esquina y asoma otra vez por
    /// donde sale, y por dentro deja un brillo en el grueso del vidrio.
    pub fn glass(&mut self, rect: RectF, radius: f32, tint: Color, text: Color) {
        self.glass.push((rect, radius));
        self.light = Some(text);
        self.rect(rect, radius, tint);
        let (line, shine) = if tint.is_light() {
            // Un brillo blanco no se separa de un fondo claro: el contorno es una línea oscura.
            let white = Color { r: 255, g: 255, b: 255, a: 255 };
            (text.shades([0.16; 4]), white.shades([0.9, 0.4, 0.35, 0.8]))
        } else {
            (text.shades([0.75, 0.32, 0.28, 0.62]), text.shades([0.2, 0.08, 0.06, 0.16]))
        };
        self.edge(rect, radius, 1.0, line);
        self.edge(rect.inset(1.0), (radius - 1.0).max(0.0), 1.5, shine);
    }

    /// Con qué escribir lo que lleva ese color en la configuración, para que se lea.
    fn ink(&self, color: Color) -> Color {
        self.light.map_or(color, |text| color.on_glass(text))
    }

    pub fn text(&mut self, rect: RectF, text: impl Into<String>, font: &Font, color: Color, align: Align) {
        self.ops.push(Op::Text { rect, text: text.into(), font: font.clone(), color, flow: Flow::Line(align) });
    }

    /// Hace pulsable lo que se dibuje a continuación.
    pub fn click(&mut self, rect: RectF, radius: f32, command: Command) {
        self.hits.push(Hit { rect, command, radius, at: self.ops.len(), within: self.within, glows: true });
    }

    /// Un hueco que se puede pulsar y que no se enciende: lo que se ve en él no se dibuja aquí.
    pub fn area(&mut self, rect: RectF, command: Command) {
        self.hits.push(Hit { rect, command, radius: 0.0, at: self.ops.len(), within: self.within, glows: false });
    }

    /// La lista de dibujo con los elementos que responden al ratón: fondo que se
    /// enciende, icono que se levanta y que cede al pulsarlo.
    pub fn lit(&self, color: Color, glow: impl Fn(usize) -> Option<Glow>) -> Vec<Op> {
        let mut out = self.ops.clone();
        // De atrás adelante, para que insertar no mueva lo que falta por mirar.
        for (i, h) in self.hits.iter().enumerate().rev() {
            let Some(g) = glow(i).filter(|g| h.glows && (g.hover > 0.0 || g.press > 0.0)) else { continue };
            let at = h.at.min(self.ops.len());
            let end = self.hits.get(i + 1).map_or(self.ops.len(), |n| n.at.clamp(at, self.ops.len()));
            for op in &mut out[at..end] {
                if let Op::Image { rect, .. } = op
                    && h.rect.contains(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
                {
                    *rect = rect.inset(rect.w * PRESSED * g.press);
                    rect.y -= LIFT * g.hover * (1.0 - g.press);
                }
            }
            let strength = (g.hover + 0.5 * g.press).min(1.4) / 1.4;
            let lit = Color { a: (color.a as f32 * 1.4).min(255.0) as u8, ..color };
            out.insert(at, Op::Rect { rect: h.rect, radius: h.radius, color: lit.faded(strength) });
        }
        out
    }
}

/// Lo que encoge un icono al pulsarlo, por cada lado, y lo que sube al pasar por
/// encima. Píxeles enteros: quieto se ve igual de nítido que sin resaltar.
const PRESSED: f32 = 0.07;
const LIFT: f32 = 2.0;

pub trait Measure {
    fn text(&self, text: &str, font: &Font) -> (f32, f32);
}

/// Un escritorio tal como se ve en este instante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WsCell {
    pub index: u8,
    /// Cuánto ha aparecido, de 0 a 1.
    pub shown: f32,
    /// Ya no existe y se está yendo: no se puede pulsar.
    pub leaving: bool,
}

/// Un programa de la barra tal como se ve en este instante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppCell {
    pub image: u64,
    /// Su sitio en la lista de programas; ninguno si se está yendo.
    pub index: Option<usize>,
    /// Cuánto ha aparecido, si tiene ventanas, si es el que se usa y si pide atención, de
    /// 0 a 1.
    pub shown: f32,
    pub open: f32,
    pub active: f32,
    pub call: f32,
    /// Lo que se levanta de su sitio mientras da un bote.
    pub lift: f32,
    /// Lo que le falta para llegar a su sitio, en casillas.
    pub slide: f32,
    /// Cuánto se le nota que se lleva con el ratón, de 0 a 1.
    pub held: f32,
}

/// La casilla entera de un programa, a partir de su botón.
pub fn cell_of(hit: &RectF) -> RectF {
    hit.inset(-APP_AIR)
}

pub const HISTORY: usize = 60;

#[derive(Default)]
pub struct Data {
    pub snap: Snapshot,
    pub workspaces: Vec<WsCell>,
    /// Escritorio activo; mientras se cambia, un punto entre dos.
    pub at: Option<f32>,
    pub apps: Vec<AppCell>,
    /// Lo que se ve el punto del botón de los avisos: nada si no hay ninguno sin ver.
    pub dot: f32,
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
/// Lo que separa el botón de un programa de la orilla de su casilla.
const APP_AIR: f32 = 2.0;
/// Lo que se levanta el que se lleva con el ratón.
const HOIST: f32 = 2.0;
/// La marca de un programa que pide atención.
const CALL: Color = Color { r: 0xFF, g: 0xB4, b: 0x54, a: 0xFF };
/// Lo que mide el punto del botón de los avisos.
const DOT: f32 = 6.0;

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

    /// Se queda con el sitio que sobra.
    pub(crate) fn is_spacer(&self) -> bool {
        matches!(self.kind, Kind::Spacer) && self.width.is_none() && self.height.is_none()
    }

    /// Al pulsarlo, o al pulsar algo de lo que lleva dentro, pasa algo.
    pub(crate) fn clicks(&self) -> bool {
        self.on_click.is_some()
            || match &self.kind {
                Kind::Row(c) | Kind::Column(c) => c.iter().any(Node::clicks),
                Kind::Apps { .. } | Kind::Workspaces { .. } => true,
                _ => false,
            }
    }

    /// Al pulsarlo, o al pulsar algo de lo que lleva dentro, pasa eso.
    pub(crate) fn runs(&self, c: &Command) -> bool {
        let inside = if let Kind::Row(all) | Kind::Column(all) = &self.kind { &all[..] } else { &[] };
        self.on_click.as_ref() == Some(c) || inside.iter().any(|n| n.runs(c))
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
                (w + (tw.max(th * 0.6) + 2.0 * WS_PAD) * ws.shown, f32::max(h, th + 6.0))
            }),
            Kind::Apps { size, .. } => {
                let side = size + 2.0 * APP_PAD;
                (d.apps.iter().map(|a| a.shown * side).sum(), side)
            }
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
        self.fill(rect, d, m, out);
    }

    /// Lo mismo, con el fondo ya puesto.
    pub fn fill(&self, rect: RectF, d: &Data, m: &dyn Measure, out: &mut Scene) {
        let Some(command) = &self.on_click else { return self.content(rect, d, m, out) };
        // Algo de aire alrededor, para que el resalte no quede pegado al texto.
        let grown = RectF::new(rect.x - 6.0, rect.y - 4.0, rect.w + 12.0, rect.h + 8.0);
        let hit = if self.background.is_some() { rect } else { grown };
        out.click(hit, self.radius.max(6.0), command.clone());
        self.content(rect, d, m, out);
        if d.dot > 0.0 && *command == Command::Panel(Panel::Notices) {
            let dot = RectF::new(hit.right() - DOT, hit.y, DOT, DOT).inset(DOT / 2.0 * (1.0 - d.dot));
            out.rect(dot, dot.w / 2.0, CALL.faded(d.dot));
        }
    }

    fn content(&self, rect: RectF, d: &Data, m: &dyn Measure, out: &mut Scene) {
        let inner = rect.inset(self.padding);
        let fraction = |v: &Source, max: f32| (v.value(&d.snap) / max.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
        match &self.kind {
            Kind::Text { text, font, align } => {
                let text = text.render(&d.snap);
                if !text.is_empty() {
                    out.text(inner, text, font, out.ink(self.color), *align);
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
                let mut cells = Vec::with_capacity(d.workspaces.len());
                for ws in &d.workspaces {
                    let text = ws.index.to_string();
                    let (tw, th) = m.text(&text, font);
                    let w = (tw.max(th * 0.6) + 2.0 * WS_PAD) * ws.shown;
                    let h = (th + 6.0).min(inner.h);
                    cells.push((*ws, text, RectF::new(x, inner.y + (inner.h - h) / 2.0, w, h)));
                    x += w;
                }
                // La marca se desliza por los escritorios que hay por medio.
                let mark = d.at.and_then(|at| {
                    let before = cells.iter().rfind(|c| c.0.index as f32 <= at);
                    let after = cells.iter().find(|c| c.0.index as f32 >= at);
                    let (a, b) = (before.or(after)?, after.or(before)?);
                    let gap = (b.0.index - a.0.index) as f32;
                    Some(if gap > 0.0 { a.2.mix(&b.2, (at - a.0.index as f32) / gap) } else { a.2 })
                });
                if let Some(r) = mark {
                    out.rect(r, r.h / 2.0, accent.faded(0.25));
                }
                for (ws, text, cell) in cells {
                    if !ws.leaving {
                        out.click(cell, cell.h / 2.0, Command::Workspace(ws.index));
                    }
                    let near = mark.map_or(0.0, |m| {
                        let apart = (m.x + m.w / 2.0 - cell.x - cell.w / 2.0).abs();
                        1.0 - (apart / cell.w.max(1.0)).min(1.0)
                    });
                    let color = out.ink(self.color.mix(*accent, near)).faded(ws.shown);
                    out.text(cell, text, font, color, Align::Center);
                }
            }
            Kind::Apps { size, accent } => {
                let side = size + 2.0 * APP_PAD;
                let y = inner.y + (inner.h - side) / 2.0;
                let mut x = inner.x;
                let mut carried = vec![];
                for app in &d.apps {
                    let w = side * app.shown;
                    if x + w > inner.x + inner.w + 0.5 {
                        break;
                    }
                    let cell = RectF::new(x + (w - side) / 2.0 + app.slide * side, y, side, side);
                    x += w;
                    if app.held > 0.0 {
                        carried.push((app, cell));
                    } else {
                        self.app(app, cell, *size, *accent, out);
                    }
                }
                // El que se lleva con el ratón va por encima de los demás.
                carried.into_iter().for_each(|(app, cell)| self.app(app, cell, *size, *accent, out));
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

    /// Un programa de la barra, con su botón y la marca de que está abierto.
    fn app(&self, app: &AppCell, cell: RectF, size: f32, accent: Color, out: &mut Scene) {
        if let Some(i) = app.index {
            out.click(cell.inset(APP_AIR), 8.0, Command::App(i));
        }
        // Al aparecer crece desde el centro de su hueco.
        let mut rect = cell.inset(APP_PAD + size * 0.25 * (1.0 - app.shown));
        rect.y -= app.lift + HOIST * app.held;
        out.ops.push(Op::Image { rect, image: app.image, alpha: app.shown });
        let w = (5.0 + 9.0 * app.active.max(app.call)) * app.open;
        if w > 0.5 {
            let mark = RectF::new(cell.x + (cell.w - w) / 2.0, cell.bottom() - 4.5, w, 3.0);
            let color = out.ink(self.color).mix(accent, app.active).mix(CALL, app.call);
            out.rect(mark, 1.5, color.faded(app.shown * app.open));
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
    /// De vidrio, con la luz de este color en el borde.
    pub glass: Option<Color>,
}

impl Island {
    pub fn draw(&self, rect: RectF, out: &mut Scene) {
        match self.glass {
            Some(light) => out.glass(rect, self.radius, self.color, light),
            None => out.rect(rect, self.radius, self.color),
        }
    }
}

/// Barra con tres zonas. La central queda centrada en el monitor y cede espacio
/// si las laterales crecen.
pub fn bar(zones: &[Node; 3], area: RectF, island: Option<Island>, d: &Data, m: &dyn Measure, out: &mut Scene) {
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
            i.draw(RectF::new(x, area.y, w, area.h), out);
        }
        zone.draw(RectF::new(x + pad, area.y, w - 2.0 * pad, area.h), d, m, out);
    }
}

/// Parte un texto por sus saltos de línea y por las palabras (una ruta, también por sus carpetas) o, si una no cabe entera,
/// por donde toque. Lo que pase de `most` renglones no se dice, ni se mide.
pub fn rows(text: &str, wide: f32, font: &Font, m: &dyn Measure, most: usize) -> Vec<String> {
    let fits = |t: &str| m.text(t, font).0 <= wide;
    let (mut out, mut now) = (vec![], String::new());
    for line in text.lines() {
        for (n, word) in line.split_whitespace().flat_map(|word| word.split_inclusive('\\').enumerate()) {
            let gap = if now.is_empty() || n > 0 { "" } else { " " };
            if fits(&format!("{now}{gap}{word}")) {
                now = format!("{now}{gap}{word}");
                continue;
            }
            if !now.is_empty() {
                out.push(std::mem::take(&mut now));
            }
            for c in word.chars() {
                if !now.is_empty() && !fits(&format!("{now}{c}")) {
                    out.push(std::mem::take(&mut now));
                }
                now.push(c);
                if out.len() > most {
                    break;
                }
            }
            if out.len() > most {
                break;
            }
        }
        if !now.is_empty() {
            out.push(std::mem::take(&mut now));
        }
        if out.len() > most {
            break;
        }
    }
    if out.len() > most {
        out.truncate(most);
        let last = &mut out[most - 1];
        last.push('…');
        while !fits(last) && last.chars().count() > 2 {
            last.truncate(last.trim_end_matches('…').char_indices().next_back().map_or(0, |(i, _)| i));
            last.push('…');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::tests::Mono;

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
        let font = Font::new("x", 10.0, 400);
        node(Kind::Text { text: Template::parse(t).unwrap(), font, align: Align::Left })
    }
    fn app(i: usize) -> AppCell {
        AppCell {
            image: i as u64,
            index: Some(i),
            shown: 1.0,
            open: 1.0,
            active: 0.0,
            call: 0.0,
            lift: 0.0,
            slide: 0.0,
            held: 0.0,
        }
    }
    fn rects(s: &Scene) -> Vec<RectF> {
        s.ops
            .iter()
            .map(|o| match o {
                Op::Text { rect, .. } | Op::Rect { rect, .. } | Op::Ring { rect, .. } | Op::Image { rect, .. } => *rect,
                Op::Edge { .. } | Op::Graph { .. } | Op::Line { .. } | Op::Wave { .. } | Op::Scroll(_) => {
                    RectF::default()
                }
            })
            .collect()
    }

    #[test]
    fn todo_se_corre_y_se_desvanece() {
        let c = Color { r: 9, g: 9, b: 9, a: 200 };
        let half = c.faded(0.5);
        let at = |x: f32| RectF::new(x, 5.0, 20.0, 10.0);
        let font = Font::new("x", 12.0, 400);
        let flow = Flow::Line(Align::Left);
        let make = |x: f32, color: Color, alpha: f32| {
            vec![
                Op::Rect { rect: at(x), radius: 2.0, color },
                Op::Text { rect: at(x), text: "a".into(), font: font.clone(), color, flow },
                Op::Ring { rect: at(x), thickness: 1.0, fraction: 0.5, color },
                Op::Edge { rect: at(x), radius: 2.0, line: 1.0, light: [color; 4] },
                Op::Image { rect: at(x), image: 7, alpha },
                Op::Graph { points: vec![(x, 1.0), (x + 9.0, 2.0)], base: 9.0, color },
                Op::Line { runs: vec![vec![(x, 1.0), (x + 9.0, 2.0)]], width: 1.0, color, clip: at(x) },
                Op::Wave { rect: at(x), color },
                Op::Scroll(Some(Scroll { clip: at(x), by: 3.0, long: 90.0 })),
                Op::Scroll(None),
            ]
        };
        let mut all = make(10.0, c, 0.8);
        all.iter_mut().for_each(|o| o.drift(-4.0, 0.5));
        assert_eq!(all, make(6.0, half, 0.4));
        all.iter_mut().for_each(|o| o.drift(4.0, 1.0));
        assert_eq!(all, make(10.0, half, 0.4));
    }

    #[test]
    fn el_centro_no_pisa_los_lados() {
        let d = Data::default();
        let zones = [
            node(Kind::Row(vec![text("izquierda")])),
            node(Kind::Row(vec![text(&"t".repeat(500))])),
            node(Kind::Row(vec![text("der")])),
        ];
        let mut s = Scene::default();
        bar(&zones, RectF::new(0.0, 0.0, 400.0, 30.0), None, &d, &Mono, &mut s);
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
    fn basta_con_llevar_el_raton_al_borde() {
        let mut s = Scene::default();
        for x in [20.0, 100.0, 140.0] {
            s.click(RectF::new(x, 4.0, 36.0, 30.0), 6.0, Command::App(x as usize));
        }
        let on = |x: f32| s.along(x, 200.0, 16.0).map(|i| s.hits[i].command.clone());
        // Encima o debajo de un botón, y en el hueco entre dos que van juntos.
        assert_eq!(on(110.0), Some(Command::App(100)));
        assert_eq!(on(137.0), Some(Command::App(100)));
        assert_eq!(on(139.0), Some(Command::App(140)));
        // Las esquinas de la pantalla son de los botones de las puntas.
        assert_eq!((on(0.0), on(199.0)), (Some(Command::App(20)), Some(Command::App(140))));
        // Entre dos islas no hay nada que pulsar.
        assert_eq!((on(70.0), on(181.0)), (None, None));
    }

    #[test]
    fn clic_y_colores() {
        let mut n = text("x");
        n.on_click = Some(Command::Reload);
        let mut s = Scene::default();
        n.draw(RectF::new(10.0, 10.0, 20.0, 20.0), &Data::default(), &Mono, &mut s);
        assert_eq!(s.at(15.0, 15.0).map(|i| &s.hits[i].command), Some(&Command::Reload));
        assert_eq!(s.at(1.0, 1.0), None);
        let lit = s.lit(Color::default(), |_| Some(Glow { hover: 1.0, press: 0.0 }));
        assert!(matches!(lit[0], Op::Rect { .. }) && lit.len() == s.ops.len() + 1, "el resalte va detrás");
        assert_eq!(s.lit(Color::default(), |_| Some(Glow::default())), s.ops);
        assert_eq!(Color::parse("#01020304"), Some(Color { r: 1, g: 2, b: 3, a: 4 }));
        for bad in ["", "#", "123456", "#12345", "#ñ1234", "#zzzzzz"] {
            assert_eq!(Color::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn el_boton_de_los_avisos_lleva_un_punto_si_hay_alguno_sin_ver() {
        let look = |panel, dot| {
            let mut n = text("07:30");
            n.on_click = Some(Command::Panel(panel));
            let mut s = Scene::default();
            n.draw(RectF::new(10.0, 10.0, 40.0, 16.0), &Data { dot, ..Default::default() }, &Mono, &mut s);
            s
        };
        let plain = look(Panel::Notices, 0.0);
        assert_eq!(plain.ops.len(), 1);
        assert_eq!(look(Panel::Controls, 1.0).ops, plain.ops, "los demás botones no");
        // Dentro del botón, arriba a la derecha y sin tocar la hora ni moverla.
        let s = look(Panel::Notices, 1.0);
        assert_eq!((&s.ops[..1], &s.hits), (&plain.ops[..], &plain.hits));
        let Op::Rect { rect, radius, color } = s.ops[1] else { panic!("{:?}", s.ops) };
        let hit = s.hits[0].rect;
        assert_eq!((rect.w, rect.h, radius, color), (DOT, DOT, DOT / 2.0, CALL));
        assert_eq!((rect.right(), rect.y), (hit.right(), hit.y));
        assert_eq!(s.ops.len(), 2);
        // Crece desde su centro.
        let Op::Rect { rect: half, radius, color } = look(Panel::Notices, 0.5).ops[1] else { panic!() };
        assert_eq!((half, radius, color), (rect.inset(DOT / 4.0), DOT / 4.0, CALL.faded(0.5)));
    }

    #[test]
    fn las_islas_rodean_su_contenido() {
        let d = Data { apps: (0..3).map(app).collect(), ..Default::default() };
        let apps = node(Kind::Apps { size: 24.0, accent: Color::default() });
        let zones = [node(Kind::Row(vec![text("izq")])), node(Kind::Row(vec![apps])), node(Kind::Row(vec![]))];
        let mut island = Island { color: Color::default(), radius: 12.0, padding: 6.0, glass: None };
        let look = |island| {
            let mut s = Scene::default();
            bar(&zones, RectF::new(0.0, 0.0, 800.0, 48.0), Some(island), &d, &Mono, &mut s);
            s
        };
        let s = look(island);
        assert_eq!(s.hits.iter().filter(|h| matches!(h.command, Command::App(_))).count(), 3);
        let islands = s.ops.iter().filter(|o| matches!(o, Op::Rect { radius: 12.0, .. })).count();
        assert_eq!(islands, 2, "una zona vacía no deja un hueco pintado");
        assert!(s.glass.is_empty());
        let color =
            |s: &Scene| s.ops.iter().find_map(|o| if let Op::Text { color, .. } = o { Some(*color) } else { None });
        assert_eq!(color(&s), Some(Color::default()));
        island.glass = Color::parse("#E0E0E0");
        let s = look(island);
        assert_eq!(s.glass.len(), 2, "cada isla con su vidrio");
        assert_eq!(color(&s), Some(Color { a: 0, ..Color::parse("#707070").unwrap() }), "más cerca del texto");
    }

    #[test]
    fn la_marca_del_escritorio_pasa_por_medio() {
        let accent = Color::parse("#ff0000").unwrap();
        let font = Font::new("x", 10.0, 400);
        let n = node(Kind::Workspaces { font, accent });
        let cell = |index| WsCell { index, shown: 1.0, leaving: false };
        let mut d = Data { workspaces: [1, 2, 5].map(cell).into(), ..Default::default() };
        let mut look = |at: f32| {
            d.at = Some(at);
            let mut s = Scene::default();
            n.draw(RectF::new(0.0, 0.0, 200.0, 20.0), &d, &Mono, &mut s);
            let colors: Vec<Color> =
                s.ops.iter().filter_map(|o| if let Op::Text { color, .. } = o { Some(*color) } else { None }).collect();
            (rects(&s)[0], rects(&s)[1..].to_vec(), colors)
        };
        let (one, cells, colors) = look(1.0);
        assert_eq!(one, cells[0]);
        assert_eq!(colors[0], accent);
        assert_eq!(look(2.0).0, cells[1]);
        assert_eq!(look(5.0).0, cells[2]);
        let half = look(3.5).0;
        assert!(half.x > cells[1].x && half.x < cells[2].x, "a medio camino entre el 2 y el 5: {half:?}");
        assert_eq!(look(9.0).0, cells[2], "nunca se sale");
    }

    #[test]
    fn un_programa_que_se_va_deja_su_hueco_poco_a_poco() {
        let n = node(Kind::Apps { size: 24.0, accent: Color::default() });
        let gone = AppCell { index: None, shown: 0.5, ..app(1) };
        let d = Data { apps: vec![app(0), gone, app(2)], ..Default::default() };
        assert_eq!(n.size(&d, &Mono).0, 2.5 * 40.0);
        let mut s = Scene::default();
        n.draw(RectF::new(0.0, 0.0, 100.0, 40.0), &d, &Mono, &mut s);
        let hits: Vec<_> = s.hits.iter().map(|h| h.command.clone()).collect();
        assert_eq!(hits, [Command::App(0), Command::App(2)], "el que se va no se puede pulsar");
    }

    #[test]
    fn el_que_se_lleva_va_por_encima_de_los_demas() {
        let n = node(Kind::Apps { size: 24.0, accent: Color::default() });
        let look = |apps: Vec<AppCell>| {
            let mut s = Scene::default();
            n.draw(RectF::new(0.0, 0.0, 120.0, 40.0), &Data { apps, ..Default::default() }, &Mono, &mut s);
            let image =
                |o: &Op| if let Op::Image { rect, image, .. } = o { Some((*image, rect.x, rect.y)) } else { None };
            (s.ops.iter().filter_map(image).collect::<Vec<_>>(), s)
        };
        let still = look((0..3).map(app).collect()).0;
        assert_eq!(still, [(0, 8.0, 8.0), (1, 48.0, 8.0), (2, 88.0, 8.0)]);
        // El primero va por la mitad del segundo, que le está dejando sitio.
        let (moved, s) =
            look(vec![AppCell { slide: -0.25, ..app(1) }, AppCell { slide: -0.5, held: 1.0, ..app(0) }, app(2)]);
        assert_eq!(moved, [(1, -2.0, 8.0), (2, 88.0, 8.0), (0, 28.0, 8.0 - HOIST)]);
        let top = s.at(30.0, 20.0).unwrap();
        assert_eq!(s.hits[top].command, Command::App(0), "donde se pisan, manda el que se lleva");
        // Y su botón ocupa la casilla en la que se ve.
        assert_eq!(cell_of(&s.hits[top].rect), RectF::new(20.0, 0.0, 40.0, 40.0));
    }

    #[test]
    fn solo_se_repinta_lo_que_cambia() {
        let r = |x: f32, a: u8| Op::Rect {
            rect: RectF::new(x, 0.0, 10.0, 10.0),
            radius: 0.0,
            color: Color { a, ..Default::default() },
        };
        let old = [r(0.0, 1), r(100.0, 1), r(200.0, 1)];
        let grown = |x: f32| RectF::new(x - 1.0, -1.0, 12.0, 12.0);
        assert_eq!(changed(&old, &old), []);
        assert_eq!(changed(&old, &[r(0.0, 1), r(100.0, 9), r(200.0, 1)]), [grown(100.0)]);
        let extra = [r(0.0, 1), r(50.0, 1), r(100.0, 1), r(200.0, 1)];
        assert_eq!(changed(&old, &extra), [grown(50.0)]);
        // Lo que está lejos va por separado, y lo que está al lado, junto.
        let apart = changed(&old, &[r(5.0, 1), r(100.0, 1), r(200.0, 2)]);
        assert_eq!(apart, [RectF::new(-1.0, -1.0, 17.0, 12.0), grown(200.0)]);
        assert_eq!(changed(&old, &[]).len(), 3);
        // Nunca muchas: cada una cuesta por sí misma.
        let many: Vec<Op> = (0..40).map(|i| r(i as f32 * 100.0, 1)).collect();
        assert!(changed(&many, &[]).len() <= 8);
        assert!(changed(&many, &[]).iter().any(|z| z.meets(&grown(3900.0))));
        // Se juntan las que están más cerca: entre dos franjas lejanas no se pinta nada.
        let bit = |x: f32, y: f32| Op::Rect { rect: RectF::new(x, y, 10.0, 4.0), radius: 0.0, color: Color::default() };
        let two: Vec<Op> = [0.0, 400.0].iter().flat_map(|y| (0..9).map(|i| bit(60.0 * i as f32, *y))).collect();
        let all: f32 = changed(&two, &[]).iter().map(RectF::area).sum();
        assert!(all <= 2.0 * 492.0 * 6.0, "{all}");
    }

    /// El resalte va delante de lo de su renglón: al saltar de uno a otro, lo de en medio sigue igual.
    #[test]
    fn lo_que_entra_o_sale_no_descuadra_lo_que_lo_sigue() {
        let rows = |lit: &[usize]| {
            let mut s = Scene::default();
            for i in 0..12 {
                let y = 20.0 * i as f32;
                if lit.contains(&i) {
                    s.rect(RectF::new(0.0, y, 90.0, 20.0), 4.0, Color::default());
                }
                (0..4).for_each(|n| s.rect(RectF::new(20.0 * n as f32, y + 4.0, 12.0, 12.0), 0.0, Color::default()));
            }
            s.ops
        };
        let own = |i: usize| RectF::new(-1.0, 20.0 * i as f32 - 1.0, 92.0, 22.0);
        assert_eq!(changed(&rows(&[1]), &rows(&[6])), [own(1), own(6)]);
        assert_eq!(changed(&rows(&[6]), &rows(&[1])), [own(1), own(6)]);
        assert_eq!(changed(&rows(&[1, 9]), &rows(&[4, 9])), [own(1), own(4)]);
        assert_eq!(changed(&rows(&[]), &rows(&[2, 5, 11])), [own(2), own(5), own(11)]);
        assert_eq!(changed(&rows(&[2, 5, 11]), &rows(&[])), [own(2), own(5), own(11)]);
        // Un renglón que cambia de aspecto mientras otro se enciende.
        let mut other = rows(&[8]);
        other[13] = Op::Rect { rect: RectF::new(20.0, 64.0, 12.0, 12.0), radius: 3.0, color: Color::default() };
        assert_eq!(changed(&rows(&[]), &other), [RectF::new(19.0, 63.0, 14.0, 14.0), own(8)]);
    }

    /// Una lista de la que solo se ponen los renglones que se ven: al moverla salen unos por un lado y
    /// entran otros por el otro.
    #[test]
    fn al_mover_un_texto_solo_se_pinta_lo_que_asoma() {
        let clip = RectF::new(0.0, 0.0, 90.0, 100.0);
        let page = |from: usize, by: f32| {
            let mut s = Scene::default();
            s.ops.push(Op::Scroll(Some(Scroll { clip, by, long: 0.0 })));
            for i in from..from + 6 {
                s.rect(RectF::new(2.0, 20.0 * i as f32 + 2.0, 50.0 + i as f32, 16.0), 0.0, Color::default());
            }
            s.rect(RectF::new(70.0, 62.0, 2.0, 16.0), 0.0, Color::default());
            s.ops.push(Op::Scroll(None));
            s.ops
        };
        // Lo ya pintado se ha movido con la lista, y por eso lo de antes lleva puesto lo que ha subido.
        assert_eq!(changed(&page(0, 20.0), &page(1, 20.0)), [], "lo de abajo aún no asoma");
        assert_eq!(changed(&page(0, 25.0), &page(1, 25.0)), [RectF::new(1.0, 96.0, 58.0, 4.0)]);
        assert_eq!(changed(&page(2, 25.0), &page(1, 25.0)), [RectF::new(1.0, 0.0, 53.0, 14.0)]);
    }

    /// Las listas que mueve el programa se quedan como están cuando se mueve la de la ventana.
    #[test]
    fn la_ventana_no_mueve_las_listas_del_programa() {
        let own = Op::Scroll(Some(Scroll { clip: RectF::new(0.0, 0.0, 90.0, 100.0), by: 25.0, long: 0.0 }));
        let mut s = Scene { ops: vec![own.clone(), Op::Scroll(None)], ..Scene::default() };
        assert!(!s.scroll(0.0));
        assert_eq!(s.ops[0], own);
    }

    #[test]
    fn una_linea_ocupa_lo_que_se_ve_de_ella() {
        let line = |runs| {
            let clip = RectF::new(10.0, 10.0, 100.0, 50.0);
            Op::Line { runs, width: 2.0, color: Color::default(), clip }.bounds()
        };
        let two = vec![vec![(20.0, 30.0), (40.0, 35.0)], vec![(50.0, 20.0), (60.0, -500.0)]];
        assert_eq!(line(two), RectF::new(18.0, 10.0, 44.0, 27.0), "con su grueso, y sin lo que se recorta");
        for hidden in [vec![], vec![vec![(200.0, 30.0), (300.0, 30.0)]]] {
            assert_eq!(line(hidden).area(), 0.0);
        }
    }

    #[test]
    fn lo_que_ocupa_un_dibujo() {
        let mut s = Scene::default();
        assert_eq!(extent(&s.ops), None);
        s.rect(RectF::new(100.0, 40.0, 50.0, 20.0), 4.0, Color::default());
        s.rect(RectF::new(300.0, 10.0, 10.0, 10.0), 0.0, Color::default());
        assert_eq!(extent(&s.ops), Some(RectF::new(99.0, 9.0, 212.0, 52.0)), "con el suavizado");
        // De una lista cuenta lo que se ve, no lo que mide.
        let clip = RectF::new(0.0, 100.0, 80.0, 50.0);
        let mut s = Scene::default();
        s.list(Scroll { clip, by: 0.0, long: 9000.0 });
        s.rect(RectF::new(10.0, 8000.0, 50.0, 20.0), 0.0, Color::default());
        s.ops.push(Op::Scroll(None));
        assert_eq!(extent(&s.ops), Some(clip));
    }

    #[test]
    fn se_sabe_que_queda_lejos_del_borde() {
        let island = RectF::new(100.0, 0.0, 200.0, 48.0);
        let inside = |x, y, w, h| RectF::new(x, y, w, h).inside(&island, 14.0);
        assert!(inside(150.0, 39.0, 60.0, 5.0));
        assert!(inside(115.0, 2.0, 170.0, 44.0));
        // Toca un lado, o llega justo a él.
        assert!(!inside(150.0, 43.0, 60.0, 5.0) && !inside(150.0, 42.5, 60.0, 5.0));
        // Está dentro del rectángulo, pero en una esquina redondeada.
        assert!(!inside(102.0, 2.0, 20.0, 20.0) && inside(102.0, 14.0, 20.0, 20.0));
        assert!(inside(106.0, 6.0, 20.0, 20.0));
        assert!(!inside(0.0, 10.0, 60.0, 5.0));
        // Un círculo.
        let round = RectF::new(0.0, 0.0, 20.0, 20.0);
        assert!(RectF::new(5.0, 5.0, 10.0, 10.0).inside(&round, 10.0));
        assert!(!RectF::new(3.0, 3.0, 14.0, 14.0).inside(&round, 10.0));
    }

    #[test]
    fn una_lista_se_desplaza_sin_rehacerla() {
        let mut s = Scene::default();
        let c = Color::default();
        s.rect(RectF::new(0.0, 0.0, 100.0, 20.0), 0.0, c);
        s.list(Scroll { clip: RectF::new(0.0, 20.0, 90.0, 50.0), by: 0.0, long: 200.0 });
        for i in 0..10 {
            let cell = RectF::new(0.0, 20.0 + 20.0 * i as f32, 90.0, 20.0);
            s.click(cell, 0.0, Command::Pick(i));
            s.rect(cell, 0.0, c);
        }
        s.end_list(c);
        s.click(RectF::new(0.0, 70.0, 100.0, 20.0), 0.0, Command::Quit);
        s.rect(RectF::new(0.0, 70.0, 100.0, 20.0), 0.0, c);
        let pick = |s: &Scene, y: f32| s.at(5.0, y).map(|i| s.hits[i].command.clone());
        assert_eq!(pick(&s, 25.0), Some(Command::Pick(0)));
        assert_eq!(pick(&s, 65.0), Some(Command::Pick(2)));
        // Lo que queda por debajo del hueco no tapa lo de fuera.
        assert_eq!(pick(&s, 75.0), Some(Command::Quit));
        let before = s.clone();
        assert!(!s.scroll(0.0));
        assert!(s.scroll(30.0));
        assert_eq!(pick(&s, 25.0), Some(Command::Pick(1)));
        assert_eq!(pick(&s, 35.0), Some(Command::Pick(2)));
        assert_eq!(pick(&s, 75.0), Some(Command::Quit));
        assert_eq!(s.hits[0].seen(), None, "ya no se ve");
        assert_eq!(s.hits[1].seen(), Some(RectF::new(0.0, 20.0, 90.0, 10.0)), "se ve a medias");
        // Al moverse cambian su hueco y la marca, que se arrastra a su aire.
        let moved = changed(&before.ops, &s.ops).into_iter().reduce(|a, b| a.union(&b)).unwrap();
        assert_eq!((moved.x, moved.y, moved.h), (0.0, 19.0, 51.0));
        assert_eq!(pick(&s, 65.0), Some(Command::Pick(3)));
        assert_eq!(s.at(95.0, 40.0).map(|i| &s.hits[i].command), Some(&Command::Scrollbar));
        assert_eq!((s.scrolled_to(-9.0), s.scrolled_to(999.0)), (Some(0.0), Some(150.0)));
        // Cambiar algo que no se ve no repinta nada, y lo que se ve, solo donde se ve.
        let lit = |i: usize| s.lit(c, |h| (h == i).then_some(Glow { hover: 1.0, press: 0.0 }));
        assert_eq!(changed(&s.ops, &lit(0)), []);
        assert_eq!(changed(&s.ops, &lit(1)), [RectF::new(0.0, 20.0, 90.0, 11.0)]);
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

    #[test]
    fn se_parte_por_las_palabras() {
        let font = Font::new("x", 20.0, 400);
        let rows = |t: &str, wide: f32, most: usize| rows(t, wide * 10.0, &font, &Mono, most);
        assert_eq!(rows("uno dos tres", 8.0, 9), ["uno dos", "tres"]);
        assert_eq!(rows("uno dos tres", 7.0, 9), ["uno dos", "tres"]);
        assert_eq!(rows("uno dos tres", 6.0, 9), ["uno", "dos", "tres"]);
        assert_eq!(rows("abcdefgh ij", 3.0, 9), ["abc", "def", "gh", "ij"]);
        assert_eq!(rows("a bcdef", 3.0, 9), ["a", "bcd", "ef"]);
        assert_eq!(rows("uno dos tres", 4.0, 2), ["uno", "dos…"]);
        assert_eq!(rows("uno dos tres", 3.0, 2), ["uno", "do…"]);
        assert_eq!(rows("uno dos", 3.0, 2), ["uno", "dos"]);
        assert_eq!(rows("  ", 3.0, 2), Vec::<String>::new());
        assert_eq!(rows("ab", 0.0, 9), ["a", "b"]);
        // De una ruta, por donde acaba cada carpeta.
        assert_eq!(rows(r"en C:\uno\dos\tres", 8.0, 9), [r"en C:\", r"uno\dos\", "tres"]);
        assert_eq!(rows(r"C:\uno\dos", 10.0, 9), [r"C:\uno\dos"]);
        assert_eq!(rows(r"C:\abcdefgh\ij", 5.0, 9), [r"C:\", "abcde", r"fgh\", "ij"]);
        assert_eq!(rows(r"C:\uno\dos", 5.0, 2), [r"C:\", r"uno\…"]);
    }

    #[test]
    fn cada_salto_de_linea_empieza_un_renglon() {
        let font = Font::new("x", 20.0, 400);
        let rows = |t: &str, wide: f32, most: usize| rows(t, wide * 10.0, &font, &Mono, most);
        assert_eq!(rows("uno\r\ndos\n\n tres cuatro\n", 12.0, 9), ["uno", "dos", "tres cuatro"]);
        assert_eq!(rows("uno dos\ntres", 5.0, 9), ["uno", "dos", "tres"]);
        assert_eq!(rows("uno\ndos\ntres", 12.0, 2), ["uno", "dos…"]);
    }

    #[test]
    fn un_texto_larguisimo_no_cuesta_mas_que_lo_que_se_ve() {
        struct Counted(std::cell::Cell<usize>);
        impl Measure for Counted {
            fn text(&self, t: &str, f: &Font) -> (f32, f32) {
                self.0.set(self.0.get() + 1);
                Mono.text(t, f)
            }
        }
        for text in ["palabra ".repeat(100_000), "x".repeat(100_000), "renglón\n".repeat(100_000)] {
            let m = Counted(Default::default());
            assert_eq!(rows(&text, 200.0, &Font::new("x", 20.0, 400), &m, 3).len(), 3);
            assert!(m.0.get() < 200, "{}", m.0.get());
        }
    }
}
