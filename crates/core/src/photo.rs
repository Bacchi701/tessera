//! Las cuentas del visor de fotos: dónde cae la foto, cuánto se amplía, cómo se gira, qué trozo
//! hay que leer con más detalle y cómo se arma cada cuadro de un GIF. Todo en píxeles.

use crate::anim::Track;
use crate::geom::Rect;
use crate::ui::RectF;

/// Ancho y alto.
pub type Size = (f32, f32);

/// Lo más que se amplía, y lo que cambia con cada muesca de la rueda.
pub const MOST: f32 = 16.0;
const NOTCH: f32 = 1.25;
/// Lo que tarda en pararse una foto que se suelta en marcha.
const COAST: f32 = 1.1;
/// Lo que se lee de más por cada lado, en ventanas: así arrastrar no enseña nada a medio leer.
const MARGIN: f32 = 0.15;

/// Cómo está puesta una foto: primero se refleja de lado a lado y después se gira, en cuartos de
/// vuelta a la derecha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pose {
    pub mirror: bool,
    pub turns: u8,
}

impl Pose {
    /// La que apunta la cámara: de 1 a 8, como en EXIF.
    pub fn from_exif(n: u16) -> Pose {
        let (mirror, turns) = match n {
            2 => (true, 0),
            3 => (false, 2),
            4 => (true, 2),
            5 => (true, 3),
            6 => (false, 1),
            7 => (true, 1),
            8 => (false, 3),
            _ => (false, 0),
        };
        Pose { mirror, turns }
    }

    pub fn turned(self, right: bool) -> Pose {
        Pose { turns: (self.turns + if right { 1 } else { 3 }) % 4, ..self }
    }

    /// Lo que mide una vez puesta.
    pub fn size(self, raw: Size) -> Size {
        if self.turns % 2 == 1 { (raw.1, raw.0) } else { raw }
    }

    /// Un trozo de la foto puesta, buscado en la foto tal como está guardada.
    pub fn stored(self, seen: RectF, raw: Size) -> RectF {
        let (w, h) = self.size(raw);
        // De cada esquina, qué parte del ancho y del alto lleva andada.
        let back = |x: f32, y: f32| {
            let (s, t) = (x / w, y / h);
            let (u, v) = match self.turns % 4 {
                0 => (s, t),
                1 => (t, 1.0 - s),
                2 => (1.0 - s, 1.0 - t),
                _ => (1.0 - t, s),
            };
            ((if self.mirror { 1.0 - u } else { u }) * raw.0, v * raw.1)
        };
        let (a, b) = (back(seen.x, seen.y), back(seen.right(), seen.bottom()));
        RectF::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }

    /// Para recorrerla como se ve: de qué punto de la guardada sale el primero, y cuánto se anda en
    /// ella con cada paso a la derecha y con cada fila.
    pub fn steps(self, raw: (i32, i32)) -> ((i32, i32), (i32, i32), (i32, i32)) {
        let at = |x: f32, y: f32| {
            let one = self.stored(RectF::new(x, y, 1.0, 1.0), (raw.0 as f32, raw.1 as f32));
            (one.x.round() as i32, one.y.round() as i32)
        };
        let from = at(0.0, 0.0);
        let by = |to: (i32, i32)| (to.0 - from.0, to.1 - from.1);
        (from, by(at(1.0, 0.0)), by(at(0.0, 1.0)))
    }
}

/// Dónde se ve la foto: píxeles de la pantalla por cada uno suyo, y el punto de la ventana en
/// el que cae su centro.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
}

impl View {
    /// Entera y en el centro. Una foto pequeña no se agranda.
    pub fn fitted(photo: Size, room: Size) -> View {
        View { zoom: filling(photo, room).min(1.0), x: room.0 / 2.0, y: room.1 / 2.0 }
    }

    /// El hueco que ocupa.
    pub fn place(&self, photo: Size) -> RectF {
        let (w, h) = (photo.0 * self.zoom, photo.1 * self.zoom);
        RectF::new(self.x - w / 2.0, self.y - h / 2.0, w, h)
    }

    /// Centrada por el lado por el que cabe, y sin dejar hueco por el que no.
    pub fn held(self, photo: Size, room: Size) -> View {
        let hold = |c: f32, long: f32, room: f32| {
            // Medio píxel de más es del redondeo.
            if long <= room + 0.5 { room / 2.0 } else { c.clamp(room - long / 2.0, long / 2.0) }
        };
        View { x: hold(self.x, photo.0 * self.zoom, room.0), y: hold(self.y, photo.1 * self.zoom, room.1), ..self }
    }

    /// Con otro aumento, sin que se mueva lo que hay en el punto `at` de la ventana.
    pub fn zoomed(self, zoom: f32, at: (f32, f32), photo: Size, room: Size) -> View {
        let k = zoom / self.zoom;
        View { zoom, x: at.0 - (at.0 - self.x) * k, y: at.1 - (at.1 - self.y) * k }.held(photo, room)
    }

    pub fn moved(self, by: (f32, f32), photo: Size, room: Size) -> View {
        View { x: self.x + by.0, y: self.y + by.1, ..self }.held(photo, room)
    }
}

/// El aumento con el que toca los bordes de la ventana por un lado y cabe por el otro.
fn filling(photo: Size, room: Size) -> f32 {
    (room.0.max(1.0) / photo.0.max(1.0)).min(room.1.max(1.0) / photo.1.max(1.0))
}

/// El aumento después de girar la rueda. Al pasar por el 100 % se para en él, y nunca baja de
/// `least`, que es el que la enseña entera.
pub fn wheel(from: f32, turns: f32, least: f32) -> f32 {
    let to = from * NOTCH.powf(turns);
    let to = if from != 1.0 && (from < 1.0) != (to < 1.0) { 1.0 } else { to };
    // Casi entera es entera: si no, la última muesca no haría nada que se viera.
    if to < least * 1.02 { least } else { to.min(MOST) }
}

/// El aumento al hacer doble clic: del que la enseña entera al 100 %, y al revés. Una foto que
/// ya cabía al 100 % llena la ventana.
pub fn other(v: &View, photo: Size, room: Size) -> f32 {
    let fit = View::fitted(photo, room).zoom;
    if (v.zoom / fit - 1.0).abs() > 0.01 {
        fit
    } else if fit < 1.0 {
        1.0
    } else {
        filling(photo, room).min(MOST)
    }
}

/// La vista mientras viaja de un sitio a otro.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    from: View,
    to: View,
    /// El logaritmo del aumento: así ampliar va al mismo paso de principio a fin.
    zoom: Track,
    x: Track,
    y: Track,
}

impl Camera {
    pub fn new(v: View) -> Self {
        Self { from: v, to: v, zoom: Track::new(v.zoom.ln()), x: Track::new(v.x), y: Track::new(v.y) }
    }

    pub fn at(&self, now: f64) -> View {
        let (from, to) = (self.from, self.to);
        if self.zoom.moves(now) {
            // El sitio va con el aumento y no con el reloj. Así lo que hay bajo el puntero no se
            // mueve tampoco por el camino.
            let zoom = self.zoom.at(now).exp();
            let k = (zoom - from.zoom) / (to.zoom - from.zoom);
            return View { zoom, x: from.x + (to.x - from.x) * k, y: from.y + (to.y - from.y) * k };
        }
        if self.moves(now) { View { x: self.x.at(now), y: self.y.at(now), ..to } } else { to }
    }

    pub fn goal(&self) -> View {
        self.to
    }

    pub fn moves(&self, now: f64) -> bool {
        self.zoom.moves(now) || self.x.moves(now) || self.y.moves(now)
    }

    pub fn go(&mut self, to: View, now: f64, seconds: f32) {
        let from = self.at(now);
        if seconds <= 0.0 {
            *self = Self::new(to);
            return;
        }
        if (to.zoom / from.zoom).ln().abs() < 1e-3 {
            // Solo cambia de sitio.
            if self.zoom.moves(now) {
                (self.x, self.y) = (Track::new(from.x), Track::new(from.y));
            }
            self.zoom = Track::new(to.zoom.ln());
            self.x.go(to.x, now, seconds);
            self.y.go(to.y, now, seconds);
        } else {
            if !self.zoom.moves(now) {
                self.zoom = Track::new(from.zoom.ln());
            }
            self.zoom.go(to.zoom.ln(), now, seconds);
            (self.x, self.y) = (Track::new(to.x), Track::new(to.y));
        }
        (self.from, self.to) = (from, to);
    }

    /// Se suelta con esa velocidad, en píxeles por segundo, y sigue sola hasta pararse.
    pub fn toss(&mut self, speed: (f32, f32), photo: Size, room: Size, now: f64) {
        let from = self.at(now);
        let rest = |v: f32, speed: f32| Track::rest(v, speed, COAST);
        let to = View { x: rest(from.x, speed.0), y: rest(from.y, speed.1), ..from }.held(photo, room);
        *self = Self::new(to);
        // Contra un borde no llega con esa velocidad: se pasaría y volvería.
        let track = |v: f32, speed: f32, to: f32| {
            let free = (rest(v, speed) - to).abs() < 0.5;
            Track::tossed(v, if free { speed } else { 0.0 }, to, now, if free { COAST } else { COAST / 3.0 })
        };
        (self.x, self.y) = (track(from.x, speed.0, to.x), track(from.y, speed.1, to.y));
    }
}

/// Una imagen ya leída: qué trozo de la foto enseña, tal como está guardada, y cuántos píxeles
/// tiene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub of: RectF,
    pub size: (i32, i32),
}

/// Lleva los píxeles de una imagen a la ventana: `x' = m[0]·x + m[2]·y + m[4]` y
/// `y' = m[1]·x + m[3]·y + m[5]`. `turns` puede ir a medio girar. Quieta (`still`) cae en píxeles
/// enteros, y a su tamaño si le falta o le sobra menos de uno.
pub fn matrix(p: &Piece, raw: Size, mirror: bool, turns: f32, v: &View, still: bool) -> [f32; 6] {
    // El seno y el coseno de un cuarto de vuelta no salen exactos.
    let (sin, cos) = match turns.rem_euclid(4.0) {
        0.0 => (0.0, 1.0),
        1.0 => (1.0, 0.0),
        2.0 => (0.0, -1.0),
        3.0 => (-1.0, 0.0),
        t => (t * std::f32::consts::FRAC_PI_2).sin_cos(),
    };
    let side = if mirror { -1.0 } else { 1.0 };
    let long = (p.size.0.max(1) as f32, p.size.1.max(1) as f32);
    let scale = |of: f32, long: f32| {
        let k = v.zoom * of / long;
        if still && ((k - 1.0) * long).abs() < 1.0 { 1.0 } else { k }
    };
    let (kx, ky) = (scale(p.of.w, long.0) * side, scale(p.of.h, long.1));
    // Del centro de la foto al centro de este trozo, y de ahí a su esquina.
    let (cx, cy) = (p.of.x + p.of.w / 2.0 - raw.0 / 2.0, p.of.y + p.of.h / 2.0 - raw.1 / 2.0);
    let (x, y) = (cx * v.zoom * side - kx * long.0 / 2.0, cy * v.zoom - ky * long.1 / 2.0);
    let at = (v.x + cos * x - sin * y, v.y + sin * x + cos * y);
    let at = if still { (at.0.round(), at.1.round()) } else { at };
    [cos * kx, sin * kx, -sin * ky, cos * ky, at.0, at.1]
}

/// Lo que hay que leer: la foto entera encogida a `level`, y de ella solo `part`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub level: (i32, i32),
    pub part: Rect,
}

impl Want {
    pub fn whole(level: (i32, i32)) -> Want {
        Want { level, part: Rect::new(0, 0, level.0, level.1) }
    }
    pub fn is_whole(&self) -> bool {
        *self == Want::whole(self.level)
    }

    pub fn piece(&self, raw: (i32, i32)) -> Piece {
        let (kx, ky) = (raw.0 as f32 / self.level.0 as f32, raw.1 as f32 / self.level.1 as f32);
        let r = &self.part;
        Piece { of: RectF::new(r.x as f32 * kx, r.y as f32 * ky, r.w as f32 * kx, r.h as f32 * ky), size: (r.w, r.h) }
    }

    /// Todavía vale para lo que se ve ahora, con `margin` ventanas de más por cada lado.
    pub fn serves(&self, raw: (i32, i32), pose: Pose, v: &View, room: Size, margin: f32) -> bool {
        let Some(seen) = stored_view(raw, pose, v, room, margin) else { return true };
        let of = self.piece(raw).of.inset(-1.0);
        let detail = level(raw, v).0 as f32 / self.level.0 as f32;
        // Con mucho detalle de más, al encogerlo salen dientes de sierra.
        let fine = (0.55..=1.02).contains(&detail);
        fine && of.x <= seen.x && of.y <= seen.y && of.right() >= seen.right() && of.bottom() >= seen.bottom()
    }
}

/// Lo que mide la foto guardada con el detalle que cabe en la pantalla, que como mucho es todo
/// el que tiene.
fn level(raw: (i32, i32), v: &View) -> (i32, i32) {
    let k = v.zoom.min(1.0);
    let long = |n: i32| ((n as f32 * k).round() as i32).clamp(1, n.max(1));
    (long(raw.0), long(raw.1))
}

/// Lo que mide la foto guardada, encogida para que se vea entera en `room`.
pub fn base(raw: (i32, i32), pose: Pose, room: (i32, i32)) -> (i32, i32) {
    let photo = pose.size((raw.0 as f32, raw.1 as f32));
    level(raw, &View::fitted(photo, (room.0 as f32, room.1 as f32)))
}

/// El perfil de color de un archivo es el corriente, y no hay nada que convertir. Lo dice su
/// nombre, que va en la etiqueta `desc`.
pub fn is_srgb(profile: &[u8]) -> bool {
    let number = |at: usize| Some(u32::from_be_bytes(profile.get(at..at + 4)?.try_into().ok()?) as usize);
    let name = || {
        // Los de verdad llevan una docena de etiquetas.
        let tag =
            (0..number(128)?.min(100)).map(|i| 132 + 12 * i).find(|t| profile.get(*t..*t + 4) == Some(b"desc"))?;
        let from = number(tag + 4)?;
        profile.get(from..from + number(tag + 8)?)
    };
    let has = |what: &[u8]| name().is_some_and(|n| n.windows(what.len()).any(|w| w == what));
    has(b"sRGB") || has(b"\0s\0R\0G\0B")
}

/// Lo que se ve de la foto, tal como está guardada, con `margin` ventanas de más por cada lado.
fn stored_view(raw: (i32, i32), pose: Pose, v: &View, room: Size, margin: f32) -> Option<RectF> {
    let raw = (raw.0 as f32, raw.1 as f32);
    let photo = pose.size(raw);
    let place = v.place(photo);
    let (dx, dy) = (room.0 * margin, room.1 * margin);
    let window = RectF::new(-dx, -dy, room.0 + 2.0 * dx, room.1 + 2.0 * dy);
    let seen = place.common(&window)?;
    let part = |v: f32| v / place.w * photo.0;
    let seen = RectF::new(part(seen.x - place.x), part(seen.y - place.y), part(seen.w), part(seen.h));
    Some(pose.stored(seen, raw))
}

/// El trozo que hace falta para verla nítida, con un margen alrededor, o nada si basta con la
/// foto ya encogida a `base`.
pub fn want(raw: (i32, i32), pose: Pose, v: &View, room: Size, base: (i32, i32)) -> Option<Want> {
    let level = level(raw, v);
    if level.0 as f32 <= base.0 as f32 * 1.02 && level.1 as f32 <= base.1 as f32 * 1.02 {
        return None;
    }
    let seen = stored_view(raw, pose, v, room, MARGIN)?;
    let span = |from: f32, to: f32, raw: i32, level: i32| {
        let k = level as f32 / raw as f32;
        let from = ((from * k).floor() as i32).clamp(0, level - 1);
        (from, ((to * k).ceil() as i32).clamp(from + 1, level) - from)
    };
    let (x, w) = span(seen.x, seen.right(), raw.0, level.0);
    let (y, h) = span(seen.y, seen.bottom(), raw.1, level.1);
    Some(Want { level, part: Rect::new(x, y, w, h) })
}

/// Lo que falta por leer para verla nítida con la foto entera ya leída a `base`: si cabe en la
/// ventana, ella misma a su tamaño exacto, y si no, un trozo.
pub fn need(raw: (i32, i32), pose: Pose, v: &View, room: Size, base: (i32, i32)) -> Option<Want> {
    let place = v.place(pose.size((raw.0 as f32, raw.1 as f32)));
    if place.w > room.0 + 0.5 || place.h > room.1 + 0.5 {
        return want(raw, pose, v, room, base);
    }
    let level = level(raw, v);
    (level != base).then_some(Want::whole(level))
}

/// Qué queda de un cuadro de un GIF cuando le toca al siguiente.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaves {
    #[default]
    Itself,
    Nothing,
    /// Lo que había antes de él.
    Before,
}

impl Leaves {
    /// Como se apunta en el archivo.
    pub fn from_gif(n: u8) -> Leaves {
        match n {
            2 => Leaves::Nothing,
            3 => Leaves::Before,
            _ => Leaves::Itself,
        }
    }
}

/// Milésimas que dura un cuadro que dice durar esas centésimas. Los que piden cero o una van
/// como en los navegadores, porque quien los hizo no contaba con que se le hiciera caso.
pub fn lasts(hundredths: u16) -> u32 {
    if hundredths < 2 { 100 } else { hundredths as u32 * 10 }
}

/// Arma los cuadros de un GIF, cada uno encima de lo que dejó el anterior.
pub struct Film {
    size: (i32, i32),
    /// En BGRA.
    pub pixels: Vec<u8>,
    /// Lo que había donde está el cuadro de ahora, si hay que devolverlo.
    saved: Vec<u8>,
    last: Option<(Rect, Leaves)>,
    /// Está vacío porque se vuelve a empezar.
    fresh: bool,
}

impl Film {
    pub fn new(size: (i32, i32)) -> Film {
        let size = (size.0.max(1), size.1.max(1));
        Film { size, pixels: vec![0; size.0 as usize * size.1 as usize * 4], saved: vec![], last: None, fresh: false }
    }

    /// Los puntos de cada renglón de una zona.
    fn rows(size: (i32, i32), r: Rect) -> impl Iterator<Item = std::ops::Range<usize>> {
        (r.y..r.bottom()).map(move |y| {
            let from = (y as usize * size.0 as usize + r.x as usize) * 4;
            from..from + r.w as usize * 4
        })
    }

    /// Pone el cuadro siguiente, que ocupa `at` y viene en BGRA. Devuelve la zona que cambia.
    pub fn show(&mut self, at: Rect, bgra: &[u8], leaves: Leaves) -> Rect {
        let all = Rect::new(0, 0, self.size.0, self.size.1);
        let mut changed = std::mem::take(&mut self.fresh).then_some(all);
        match self.last.take() {
            Some((r, Leaves::Nothing)) => {
                Self::rows(self.size, r).for_each(|row| self.pixels[row].fill(0));
                changed = join(changed, r);
            }
            Some((r, Leaves::Before)) => {
                for (row, was) in Self::rows(self.size, r).zip(self.saved.chunks(r.w as usize * 4)) {
                    self.pixels[row].copy_from_slice(was);
                }
                changed = join(changed, r);
            }
            _ => {}
        }
        let long = at.w.max(0) as usize * at.h.max(0) as usize * 4;
        let Some(r) = at.overlap(&all).filter(|_| bgra.len() >= long) else { return changed.unwrap_or_default() };
        if leaves == Leaves::Before {
            self.saved.clear();
            Self::rows(self.size, r).for_each(|row| self.saved.extend_from_slice(&self.pixels[row]));
        }
        let from = Self::rows((at.w, at.h), Rect::new(r.x - at.x, r.y - at.y, r.w, r.h));
        for (to, from) in Self::rows(self.size, r).zip(from) {
            let (to, from) = (self.pixels[to].as_chunks_mut::<4>().0, bgra[from].as_chunks::<4>().0);
            for (to, from) in to.iter_mut().zip(from).filter(|(_, from)| from[3] != 0) {
                *to = *from;
            }
        }
        self.last = Some((r, leaves));
        join(changed, r).unwrap_or_default()
    }

    /// Vuelve a empezar.
    pub fn rewind(&mut self) {
        self.pixels.fill(0);
        (self.last, self.fresh) = (None, true);
    }
}

fn join(a: Option<Rect>, b: Rect) -> Option<Rect> {
    Some(a.map_or(b, |a| a.join(&b)))
}

/// Adónde ir dentro de una carpeta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Next,
    Previous,
    First,
    Last,
}

/// Las fotos de una carpeta, ya en orden, y en cuál se está.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    files: Vec<String>,
    at: usize,
}

impl Album {
    pub fn new(files: Vec<String>, current: &str) -> Album {
        let mut a = Album { files, at: 0 };
        match a.find(current) {
            Some(at) => a.at = at,
            None => a.files.insert(0, current.into()),
        }
        a
    }

    /// Windows no distingue mayúsculas en los nombres.
    fn find(&self, name: &str) -> Option<usize> {
        let same = |f: &String| f == name || f.to_lowercase() == name.to_lowercase();
        self.files.iter().position(same)
    }

    pub fn current(&self) -> Option<&str> {
        self.files.get(self.at).map(String::as_str)
    }

    /// Cuál es, contando desde uno, y cuántas hay.
    pub fn place(&self) -> Option<(usize, usize)> {
        self.current().map(|_| (self.at + 1, self.files.len()))
    }

    fn index(&self, to: Go) -> Option<usize> {
        let last = self.files.len().checked_sub(1)?;
        let at = match to {
            Go::Next => self.at + 1,
            Go::Previous => self.at.checked_sub(1)?,
            Go::First => 0,
            Go::Last => last,
        };
        (at <= last && at != self.at).then_some(at)
    }

    /// La que hay en esa dirección. En las puntas, nada.
    pub fn toward(&self, to: Go) -> Option<&str> {
        self.index(to).map(|i| self.files[i].as_str())
    }

    /// Va a ella. Devuelve si es otra.
    pub fn go(&mut self, to: Go) -> bool {
        let at = self.index(to);
        self.at = at.unwrap_or(self.at);
        at.is_some()
    }

    /// Ha cambiado lo que hay en la carpeta. Sigue en la misma foto y, si ya no está, en la que
    /// ahora ocupa su lugar.
    pub fn renew(&mut self, files: Vec<String>) {
        let was = self.current().map(String::from);
        let at = self.at;
        self.files = files;
        self.at = was.and_then(|w| self.find(&w)).unwrap_or(at.min(self.files.len().saturating_sub(1)));
    }

    /// Se ha borrado una. Si era la que se ve, pasa a la que ocupa su lugar.
    pub fn lose(&mut self, name: &str) {
        let Some(i) = self.find(name) else { return };
        self.files.remove(i);
        self.at -= (i < self.at || (self.at > 0 && self.at == self.files.len())) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Size = (1920.0, 1080.0);
    /// Una de 24 megapíxeles.
    const RAW: (i32, i32) = (6000, 4000);
    const PHOTO: Size = (6000.0, 4000.0);

    fn close(a: f32, b: f32, by: f32) -> bool {
        (a - b).abs() <= by
    }
    fn near(a: RectF, b: RectF, by: f32) -> bool {
        close(a.x, b.x, by) && close(a.y, b.y, by) && close(a.w, b.w, by) && close(a.h, b.h, by)
    }
    fn through(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
    fn whole(raw: (i32, i32), size: (i32, i32)) -> Piece {
        Piece { of: RectF::new(0.0, 0.0, raw.0 as f32, raw.1 as f32), size }
    }

    /// Qué esquina de la foto guardada se ve arriba a la izquierda, arriba a la derecha y abajo a
    /// la izquierda, con cada orientación. Según la norma EXIF, la primera fila y la primera
    /// columna de lo guardado son: 1 arriba e izquierda, 2 arriba y derecha, 3 abajo y derecha,
    /// 4 abajo e izquierda, 5 izquierda y arriba, 6 derecha y arriba, 7 derecha y abajo,
    /// 8 izquierda y abajo.
    #[test]
    fn cada_orientacion_de_la_camara_queda_derecha() {
        // Las esquinas guardadas: (columna, fila), de 0 a 1.
        let (tl, tr, bl, br) = ((0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0));
        let cases = [
            (1, [tl, tr, bl]),
            (2, [tr, tl, br]),
            (3, [br, bl, tr]),
            (4, [bl, br, tl]),
            (5, [tl, bl, tr]),
            (6, [bl, tl, br]),
            (7, [br, tr, bl]),
            (8, [tr, br, tl]),
        ];
        let raw = (400.0, 300.0);
        for (n, corners) in cases {
            let pose = Pose::from_exif(n);
            let photo = pose.size(raw);
            assert_eq!(photo, if n < 5 { raw } else { (300.0, 400.0) }, "{n}");
            let v = View { zoom: 1.0, x: photo.0 / 2.0, y: photo.1 / 2.0 };
            let m = matrix(&whole((400, 300), (400, 300)), raw, pose.mirror, pose.turns as f32, &v, true);
            let seen = [(0.0, 0.0), (photo.0, 0.0), (0.0, photo.1)];
            for (stored, at) in corners.into_iter().zip(seen) {
                assert_eq!(through(m, stored.0 * raw.0, stored.1 * raw.1), at, "orientación {n}: {stored:?}");
            }
        }
        assert_eq!([Pose::from_exif(0), Pose::from_exif(9)], [Pose::default(); 2], "lo que no se entiende, como está");
    }

    #[test]
    fn girar_cuatro_veces_la_deja_como_estaba() {
        for n in 1..=8 {
            let start = Pose::from_exif(n);
            for right in [true, false] {
                let mut p = start;
                for i in 0..4 {
                    assert!(i == 0 || p != start);
                    p = p.turned(right);
                }
                assert_eq!(p, start);
            }
            assert_eq!(start.turned(true).turned(false), start);
        }
        assert_eq!(Pose::default().turned(false).turns, 3);
    }

    /// Un trozo de lo que se ve, buscado en lo guardado y llevado otra vez a la ventana, cae
    /// donde estaba.
    #[test]
    fn un_trozo_va_y_vuelve() {
        let (raw, seen) = ((400.0, 300.0), RectF::new(20.0, 30.0, 100.0, 50.0));
        for n in 1..=8 {
            let pose = Pose::from_exif(n);
            let photo = pose.size(raw);
            let of = pose.stored(seen, raw);
            let v = View { zoom: 1.0, x: photo.0 / 2.0, y: photo.1 / 2.0 };
            let p = Piece { of, size: (of.w as i32, of.h as i32) };
            let m = matrix(&p, raw, pose.mirror, pose.turns as f32, &v, false);
            let (a, b) = (through(m, 0.0, 0.0), through(m, p.size.0 as f32, p.size.1 as f32));
            let back = RectF::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
            assert!(near(back, seen, 0.01), "{n}: {back:?}");
        }
    }

    #[test]
    fn al_abrirla_cabe_entera_y_una_pequena_no_se_agranda() {
        let v = View::fitted(PHOTO, ROOM);
        assert!(close(v.zoom, 0.27, 1e-6));
        assert!(near(v.place(PHOTO), RectF::new(150.0, 0.0, 1620.0, 1080.0), 0.01));
        let tiny = View::fitted((16.0, 16.0), ROOM);
        assert_eq!(tiny.place((16.0, 16.0)), RectF::new(952.0, 532.0, 16.0, 16.0));
        // Una panorámica larguísima o una ventana sin tamaño no dan un aumento de cero.
        for (photo, room) in [((60000.0, 10.0), (100.0, 100.0)), (PHOTO, (0.0, 0.0))] {
            let v = View::fitted(photo, room);
            assert!(v.zoom > 0.0 && v.zoom.is_finite() && v.x.is_finite());
        }
    }

    #[test]
    fn la_rueda_se_para_en_el_cien_por_cien() {
        let fit = 0.27;
        let mut z = fit;
        let mut seen = vec![];
        for _ in 0..8 {
            z = wheel(z, 1.0, fit);
            seen.push(z);
        }
        assert!(seen.windows(2).all(|w| w[1] > w[0]), "{seen:?}");
        assert_eq!(seen.iter().filter(|z| **z == 1.0).count(), 1, "{seen:?}");
        // Al volver también, y termina en la que la enseña entera.
        let mut back = vec![];
        while z > fit {
            z = wheel(z, -1.0, fit);
            back.push(z);
        }
        assert_eq!((back.iter().filter(|z| **z == 1.0).count(), back.last()), (1, Some(&fit)), "{back:?}");
        // Con un panel táctil llegan trocitos: se para, y luego sigue.
        let z = wheel(0.99, 0.2, fit);
        assert_eq!(z, 1.0);
        assert!(wheel(z, 0.2, fit) > 1.0);
        assert_eq!(wheel(15.0, 9.0, fit), 16.0);
        // Una pequeña se ve entera al 100 %: por debajo no baja.
        assert_eq!(wheel(1.0, -3.0, 1.0), 1.0);
    }

    #[test]
    fn el_doble_clic_va_y_vuelve() {
        let fit = View::fitted(PHOTO, ROOM);
        assert_eq!(other(&fit, PHOTO, ROOM), 1.0);
        assert_eq!(other(&View { zoom: 1.0, ..fit }, PHOTO, ROOM), fit.zoom);
        assert_eq!(other(&View { zoom: 3.0, ..fit }, PHOTO, ROOM), fit.zoom);
        let small = (400.0, 300.0);
        let v = View::fitted(small, ROOM);
        assert_eq!(other(&v, small, ROOM), 3.6, "llena la ventana");
        assert_eq!(other(&View { zoom: 3.6, ..v }, small, ROOM), 1.0);
        // Un icono no se amplía más de lo que se puede ampliar.
        assert_eq!(other(&View::fitted((8.0, 8.0), ROOM), (8.0, 8.0), ROOM), 16.0);
    }

    #[test]
    fn ampliar_no_mueve_lo_que_hay_bajo_el_puntero() {
        let v = View::fitted(PHOTO, ROOM);
        // Un punto cerca del centro: al ampliar sigue sin quedar hueco en los bordes.
        let at = (900.0, 500.0);
        let under = |v: &View| ((at.0 - v.x) / v.zoom, (at.1 - v.y) / v.zoom);
        let z = v.zoomed(1.0, at, PHOTO, ROOM);
        assert!(close(under(&v).0, under(&z).0, 0.01) && close(under(&v).1, under(&z).1, 0.01));
        // Y tampoco por el camino.
        let mut c = Camera::new(v);
        c.go(z, 5.0, 0.3);
        for i in 0..=30 {
            let now = c.at(5.0 + i as f64 / 100.0);
            let (a, b) = (under(&v), under(&now));
            assert!(close(a.0 * now.zoom, b.0 * now.zoom, 0.05), "{i}: {a:?} {b:?}");
            assert!(close(a.1 * now.zoom, b.1 * now.zoom, 0.05), "{i}: {a:?} {b:?}");
        }
        assert_eq!(c.at(5.3), z);
    }

    #[test]
    fn nunca_deja_hueco_por_el_lado_que_no_cabe() {
        let v = View { zoom: 0.4, x: 0.0, y: 5000.0 }.held(PHOTO, ROOM);
        assert_eq!(v.place(PHOTO), RectF::new(-480.0, 0.0, 2400.0, 1600.0));
        // Cabe a lo ancho y no a lo alto: centrada de lado, y arriba se queda donde estaba.
        let tall = (1000.0, 9000.0);
        let v = View { zoom: 1.0, x: 3.0, y: -200.0 }.held(tall, ROOM);
        assert_eq!((v.x, v.y), (960.0, -200.0));
        let v = View { zoom: 1.0, x: 960.0, y: 4500.0 }.moved((50.0, 70.0), tall, ROOM);
        assert_eq!((v.x, v.y), (960.0, 4500.0), "ya estaba arriba del todo");
        assert_eq!(v.moved((0.0, -70.0), tall, ROOM).y, 4430.0);
        // Reducir desde una esquina no la deja descolocada.
        let corner = View::fitted(PHOTO, ROOM).zoomed(4.0, (0.0, 0.0), PHOTO, ROOM);
        assert_eq!(corner.zoomed(0.27, (1919.0, 1079.0), PHOTO, ROOM), View::fitted(PHOTO, ROOM));
    }

    #[test]
    fn cambiar_de_idea_a_medio_camino_no_da_saltos() {
        let v = View::fitted(PHOTO, ROOM);
        let mut c = Camera::new(v);
        assert!(!c.moves(0.0) && c.at(0.0) == v);
        c.go(v.zoomed(1.0, (900.0, 500.0), PHOTO, ROOM), 1.0, 0.3);
        let steps = |c: &Camera, from: f64| (0..60).map(|i| c.at(from + i as f64 / 240.0)).collect::<Vec<_>>();
        let before = c.at(1.1);
        assert!(c.moves(1.1) && before.zoom > v.zoom && before.zoom < 1.0);
        for to in [
            v.zoomed(2.0, (300.0, 200.0), PHOTO, ROOM),
            v.zoomed(before.zoom, (900.0, 500.0), PHOTO, ROOM),
            before.moved((-200.0, 40.0), PHOTO, ROOM),
            v,
        ] {
            let mut c = c;
            c.go(to, 1.1, 0.3);
            let now = c.at(1.1);
            assert!(close(now.zoom, before.zoom, 1e-5) && close(now.x, before.x, 0.01) && close(now.y, before.y, 0.01));
            assert!(steps(&c, 1.1).iter().all(|v| v.zoom.is_finite() && v.x.is_finite() && v.zoom > 0.0), "{to:?}");
            assert_eq!((c.at(1.5), c.moves(1.5), c.goal()), (to, false, to));
        }
        // Sin animaciones llega de golpe.
        c.go(v, 1.1, 0.0);
        assert!(c.at(1.1) == v && !c.moves(1.1));
    }

    #[test]
    fn soltarla_en_marcha_la_deja_seguir_un_poco() {
        let v = View::fitted(PHOTO, ROOM).zoomed(1.0, (960.0, 540.0), PHOTO, ROOM);
        let mut c = Camera::new(v);
        c.toss((-1200.0, 300.0), PHOTO, ROOM, 2.0);
        let soon = c.at(2.01);
        assert!(close(soon.x - v.x, -12.0, 1.0) && close(soon.y - v.y, 3.0, 0.5), "al principio, a esa velocidad");
        let rest = c.goal();
        assert!(rest.x < v.x - 50.0 && rest.y > v.y + 10.0 && c.at(10.0) == rest && !c.moves(10.0));
        // Contra el borde se para en él.
        c.toss((90000.0, 0.0), PHOTO, ROOM, 20.0);
        assert_eq!(c.goal().place(PHOTO).x, 0.0);
    }

    #[test]
    fn quieta_cae_en_pixeles_enteros() {
        // A 0,27 mide 1620 por 1080 justos; en una ventana impar, la foto cae en medio píxel.
        for room in [(1920.0, 1080.0), (1001.0, 777.0), (853.0, 1033.0)] {
            for n in 1..=8 {
                let pose = Pose::from_exif(n);
                let photo = pose.size(PHOTO);
                let v = View::fitted(photo, room);
                let base = ((PHOTO.0 * v.zoom).round() as i32, (PHOTO.1 * v.zoom).round() as i32);
                let m = matrix(&whole(RAW, base), PHOTO, pose.mirror, pose.turns as f32, &v, true);
                let (a, b) = (through(m, 0.0, 0.0), through(m, base.0 as f32, base.1 as f32));
                for v in [a.0, a.1, b.0, b.1] {
                    assert_eq!(v, v.round(), "{room:?} {n}: {m:?}");
                }
                let long = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
                assert_eq!(long, pose.size((base.0 as f32, base.1 as f32)), "punto por punto");
                assert!(a.0.min(b.0) >= -1.0 && a.0.max(b.0) <= room.0 + 1.0, "{a:?} {b:?}");
            }
        }
        // En marcha, no: a saltos de un píxel se vería temblar.
        let v = View { zoom: 1.0, x: 960.3, y: 540.0 };
        let m = matrix(&whole((100, 100), (100, 100)), (100.0, 100.0), false, 0.0, &v, false);
        assert!(close(m[4], 910.3, 1e-3));
    }

    #[test]
    fn a_medio_girar_gira_sobre_su_centro() {
        let v = View { zoom: 0.5, x: 300.0, y: 200.0 };
        for i in 0..=8 {
            let m = matrix(&whole((400, 300), (200, 150)), (400.0, 300.0), false, i as f32 / 2.0, &v, false);
            let c = through(m, 100.0, 75.0);
            assert!(close(c.0, 300.0, 1e-3) && close(c.1, 200.0, 1e-3));
            // Sin deformarse.
            assert!(close(m[0].hypot(m[1]), 1.0, 1e-4) && close(m[2].hypot(m[3]), 1.0, 1e-4));
        }
        // A la derecha: lo que estaba arriba pasa por el lado derecho.
        let m = matrix(&whole((400, 300), (400, 300)), (400.0, 300.0), false, 0.5, &v, false);
        let top = through(m, 200.0, 0.0);
        assert!(top.0 > 300.0 && top.1 < 200.0, "{top:?}");
    }

    #[test]
    fn solo_se_lee_mas_cuando_falta_detalle() {
        let fit = View::fitted(PHOTO, ROOM);
        let base = (1620, 1080);
        assert_eq!(want(RAW, Pose::default(), &fit, ROOM, base), None);
        // Al 100 % se lee lo que se ve y un poco más por cada lado, y ni un píxel de sobra.
        let v = fit.zoomed(1.0, (960.0, 540.0), PHOTO, ROOM);
        let w = want(RAW, Pose::default(), &v, ROOM, base).unwrap();
        assert_eq!(w.level, RAW);
        let seen = Rect::new(2040, 1460, 1920, 1080);
        assert!(w.part.covers(&seen) && w.part.w < 2600 && w.part.h < 1500, "{:?}", w.part);
        // Por encima del 100 % no hay más que leer: menos trozo, el mismo nivel.
        let v = v.zoomed(4.0, (960.0, 540.0), PHOTO, ROOM);
        let w = want(RAW, Pose::default(), &v, ROOM, base).unwrap();
        assert!(w.level == RAW && w.part.w < 700, "{w:?}");
        // A medias, el nivel es el de la pantalla.
        let v = fit.zoomed(0.5, (0.0, 0.0), PHOTO, ROOM);
        let w = want(RAW, Pose::default(), &v, ROOM, base).unwrap();
        assert_eq!(w.level, (3000, 2000));
        assert!(w.part.x == 0 && w.part.y == 0 && w.part.right() < 3000);
        // Una foto que ya se leyó entera no necesita nada más, por mucho que se amplíe.
        let v = View::fitted((800.0, 600.0), ROOM);
        assert_eq!(want((800, 600), Pose::default(), &View { zoom: 16.0, ..v }, ROOM, (800, 600)), None);
    }

    /// El trozo leído, puesto con su matriz, tapa la ventana sea cual sea la orientación.
    #[test]
    fn el_detalle_tapa_lo_que_se_ve() {
        for n in 1..=8 {
            let pose = Pose::from_exif(n);
            let photo = pose.size(PHOTO);
            let fit = View::fitted(photo, ROOM);
            let base = ((PHOTO.0 * fit.zoom) as i32, (PHOTO.1 * fit.zoom) as i32);
            for (zoom, at) in [(0.6, (100.0, 900.0)), (1.0, (1500.0, 300.0)), (7.3, (960.0, 0.0))] {
                let v = fit.zoomed(zoom, at, photo, ROOM);
                let w = want(RAW, pose, &v, ROOM, base).unwrap();
                assert!(Rect::new(0, 0, w.level.0, w.level.1).covers(&w.part), "{w:?}");
                assert!(w.serves(RAW, pose, &v, ROOM, 0.0), "{n} {zoom}");
                let p = w.piece(RAW);
                assert_eq!(p.size, (w.part.w, w.part.h));
                let m = matrix(&p, PHOTO, pose.mirror, pose.turns as f32, &v, true);
                let (a, b) = (through(m, 0.0, 0.0), through(m, p.size.0 as f32, p.size.1 as f32));
                let covered = RectF::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
                let seen = v.place(photo).common(&RectF::new(0.0, 0.0, ROOM.0, ROOM.1)).unwrap();
                assert!(
                    covered.x <= seen.x + 1.0
                        && covered.y <= seen.y + 1.0
                        && covered.right() >= seen.right() - 1.0
                        && covered.bottom() >= seen.bottom() - 1.0,
                    "{n} a {zoom}: {covered:?} no tapa {seen:?}"
                );
                // Y cada punto suyo cae donde el de la foto entera.
                let all = matrix(&whole(RAW, RAW), PHOTO, pose.mirror, pose.turns as f32, &v, false);
                let own = matrix(&p, PHOTO, pose.mirror, pose.turns as f32, &v, false);
                let (x, y) = (p.of.x + p.of.w / 2.0, p.of.y + p.of.h / 2.0);
                let (a, b) = (through(all, x, y), through(own, p.size.0 as f32 / 2.0, p.size.1 as f32 / 2.0));
                assert!(close(a.0, b.0, 0.05) && close(a.1, b.1, 0.05), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn un_trozo_vale_hasta_que_deja_de_tapar_o_le_falta_detalle() {
        let fit = View::fitted(PHOTO, ROOM);
        let pose = Pose::default();
        let v = fit.zoomed(1.0, (960.0, 540.0), PHOTO, ROOM);
        let w = want(RAW, pose, &v, ROOM, (1620, 1080)).unwrap();
        assert!(w.serves(RAW, pose, &v.moved((200.0, -100.0), PHOTO, ROOM), ROOM, 0.0), "dentro del margen");
        assert!(!w.serves(RAW, pose, &v.moved((600.0, 0.0), PHOTO, ROOM), ROOM, 0.0), "fuera");
        assert!(w.serves(RAW, pose, &v.zoomed(3.0, (960.0, 540.0), PHOTO, ROOM), ROOM, 0.0), "no hay más detalle");
        let half = fit.zoomed(0.5, (960.0, 540.0), PHOTO, ROOM);
        let w = want(RAW, pose, &half, ROOM, (1620, 1080)).unwrap();
        assert!(!w.serves(RAW, pose, &v, ROOM, 0.0), "al ampliar, falta");
    }

    #[test]
    fn se_pide_otra_vez_antes_de_que_se_acabe() {
        let pose = Pose::default();
        let v = View::fitted(PHOTO, ROOM).zoomed(1.0, (960.0, 540.0), PHOTO, ROOM);
        let w = want(RAW, pose, &v, ROOM, (1620, 1080)).unwrap();
        let aside = v.moved((250.0, 0.0), PHOTO, ROOM);
        assert!(w.serves(RAW, pose, &aside, ROOM, 0.0) && !w.serves(RAW, pose, &aside, ROOM, 0.05));
        // En una esquina de la foto no hay más que pedir.
        let corner = v.moved((9e9, 9e9), PHOTO, ROOM);
        let w = want(RAW, pose, &corner, ROOM, (1620, 1080)).unwrap();
        assert!(w.serves(RAW, pose, &corner, ROOM, 0.1));
    }

    #[test]
    fn si_cabe_se_lee_entera_y_al_tamano_exacto() {
        let pose = Pose::default();
        let fit = View::fitted(PHOTO, ROOM);
        assert_eq!(need(RAW, pose, &fit, ROOM, (1620, 1080)), None);
        // La ventana ha crecido, o ha encogido.
        for (room, level) in [((2400.0, 1600.0), (2400, 1600)), ((900.0, 1000.0), (900, 600))] {
            let v = View::fitted(PHOTO, room);
            let w = need(RAW, pose, &v, room, (1620, 1080)).unwrap();
            assert_eq!(w, Want::whole(level));
            assert!(w.is_whole() && w.serves(RAW, pose, &v, room, 0.1));
        }
        // Girada cabe a otro tamaño, y la foto se lee como está guardada.
        let v = View::fitted((4000.0, 6000.0), ROOM);
        assert_eq!(need(RAW, pose.turned(true), &v, ROOM, (1620, 1080)), Some(Want::whole((1080, 720))));
        // Una pequeña que se agranda ya está leída entera.
        let v = View { zoom: 2.0, ..View::fitted((800.0, 500.0), ROOM) };
        assert_eq!(need((800, 500), pose, &v, ROOM, (800, 500)), None);
        // La que no cabe, a trozos.
        let v = fit.zoomed(1.0, (960.0, 540.0), PHOTO, ROOM);
        let w = need(RAW, pose, &v, ROOM, (1620, 1080));
        assert_eq!(w, want(RAW, pose, &v, ROOM, (1620, 1080)));
        assert!(!w.unwrap().is_whole());
    }

    fn bgra(colors: &[u8]) -> Vec<u8> {
        colors.iter().flat_map(|c| if *c == 0 { [0; 4] } else { [*c, *c, *c, 255] }).collect()
    }
    fn gray(f: &Film) -> Vec<u8> {
        f.pixels.chunks(4).map(|p| p[0]).collect()
    }

    #[test]
    fn los_cuadros_de_un_gif_se_ponen_uno_encima_de_otro() {
        let all = Rect::new(0, 0, 3, 2);
        let mut f = Film::new((3, 2));
        assert_eq!(f.show(all, &bgra(&[1, 1, 1, 1, 1, 1]), Leaves::Itself), all);
        // Lo transparente deja ver lo de antes, y solo cambia su trozo.
        let part = Rect::new(1, 0, 2, 1);
        assert_eq!(f.show(part, &bgra(&[2, 0]), Leaves::Before), part);
        assert_eq!(gray(&f), [1, 2, 1, 1, 1, 1]);
        // El anterior se quita antes de poner el siguiente: la zona incluye la suya.
        assert_eq!(f.show(Rect::new(0, 1, 1, 1), &bgra(&[3]), Leaves::Nothing), Rect::new(0, 0, 3, 2));
        assert_eq!(gray(&f), [1, 1, 1, 3, 1, 1]);
        // Y este deja un hueco.
        assert_eq!(f.show(Rect::new(2, 1, 1, 1), &bgra(&[4]), Leaves::Itself), Rect::new(0, 1, 3, 1));
        assert_eq!(gray(&f), [1, 1, 1, 0, 1, 4]);
        assert_eq!(f.pixels[3 * 4 + 3], 0, "transparente, no negro");
        // Al volver a empezar no queda nada de la vuelta anterior.
        f.rewind();
        assert_eq!(f.show(part, &bgra(&[5, 5]), Leaves::Itself), all);
        assert_eq!(gray(&f), [0, 5, 5, 0, 0, 0]);
    }

    /// Un archivo mal hecho puede decir que un cuadro se sale, o traer menos puntos.
    #[test]
    fn un_cuadro_que_se_sale_no_rompe_nada() {
        let mut f = Film::new((2, 2));
        assert_eq!(f.show(Rect::new(1, 1, 3, 3), &bgra(&[7; 9]), Leaves::Before), Rect::new(1, 1, 1, 1));
        assert_eq!(gray(&f), [0, 0, 0, 7]);
        f.show(Rect::new(9, 9, 2, 2), &bgra(&[8; 4]), Leaves::Nothing);
        assert_eq!(gray(&f), [0, 0, 0, 0]);
        f.show(Rect::new(0, 0, 2, 2), &bgra(&[6; 2]), Leaves::Itself);
        assert_eq!(gray(&f), [0, 0, 0, 0], "sin todos sus puntos no se pone");
        assert_eq!([lasts(0), lasts(1), lasts(2), lasts(10)], [100, 100, 20, 100]);
        let all = [0, 1, 2, 3, 7].map(Leaves::from_gif);
        assert_eq!(all, [Leaves::Itself, Leaves::Itself, Leaves::Nothing, Leaves::Before, Leaves::Itself]);
    }

    fn list(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn las_fotos_de_la_carpeta_no_dan_la_vuelta() {
        let mut a = Album::new(list(&["a.jpg", "b.jpg", "c.jpg"]), "B.JPG");
        assert_eq!((a.current(), a.place()), (Some("b.jpg"), Some((2, 3))));
        assert_eq!((a.toward(Go::Previous), a.toward(Go::Next)), (Some("a.jpg"), Some("c.jpg")));
        assert!(a.go(Go::Next) && !a.go(Go::Next) && !a.go(Go::Last));
        assert_eq!((a.current(), a.toward(Go::Next)), (Some("c.jpg"), None));
        assert!(a.go(Go::First) && a.current() == Some("a.jpg"));
        // Una que no sale en la lista, porque Windows no sabe abrir las de ese tipo o se acaba de
        // crear, sigue siendo la que se ve.
        let a = Album::new(list(&["a.jpg"]), "raro.xyz");
        assert_eq!((a.current(), a.place()), (Some("raro.xyz"), Some((1, 2))));
        let none = Album::default();
        assert_eq!((none.current(), none.place(), none.toward(Go::Next)), (None, None, None));
    }

    #[test]
    fn al_borrar_una_se_pasa_a_la_que_ocupa_su_lugar() {
        let mut a = Album::new(list(&["a", "b", "c"]), "b");
        a.renew(list(&["a", "c"]));
        assert_eq!(a.current(), Some("c"));
        a.renew(list(&["a"]));
        assert_eq!(a.current(), Some("a"), "era la última: la anterior");
        a.renew(list(&["0", "a", "z"]));
        assert_eq!((a.current(), a.place()), (Some("a"), Some((2, 3))), "llegan otras y sigue en la misma");
        a.renew(vec![]);
        assert_eq!((a.current(), a.place()), (None, None));
    }

    #[test]
    fn al_tirar_una_que_ya_no_se_ve_sigue_en_la_misma() {
        let mut a = Album::new(list(&["a.jpg", "b.jpg", "c.jpg"]), "b.jpg");
        a.lose("A.JPG");
        assert_eq!((a.current(), a.place()), (Some("b.jpg"), Some((1, 2))));
        a.lose("no está.jpg");
        assert_eq!(a.place(), Some((1, 2)));
        // La que se ve deja su sitio a la siguiente y, si era la última, a la de antes.
        a.lose("b.jpg");
        assert_eq!(a.current(), Some("c.jpg"));
        let mut a = Album::new(list(&["a.jpg", "b.jpg"]), "b.jpg");
        a.lose("b.jpg");
        assert_eq!(a.current(), Some("a.jpg"));
        a.lose("a.jpg");
        assert_eq!((a.current(), a.place()), (None, None));
    }

    /// Recorrer la foto como se ve, punto por punto, da los de la guardada donde dice `stored`.
    #[test]
    fn de_punto_en_punto_como_se_ve() {
        let raw = (3, 2);
        for n in 1..=8 {
            for extra in 0..4 {
                let mut pose = Pose::from_exif(n);
                (0..extra).for_each(|_| pose = pose.turned(true));
                let (from, right, down) = pose.steps(raw);
                let size = pose.size((3.0, 2.0));
                for y in 0..size.1 as i32 {
                    for x in 0..size.0 as i32 {
                        let one = pose.stored(RectF::new(x as f32, y as f32, 1.0, 1.0), (3.0, 2.0));
                        let at = (from.0 + x * right.0 + y * down.0, from.1 + x * right.1 + y * down.1);
                        assert_eq!(at, (one.x.round() as i32, one.y.round() as i32), "{n}, {extra} vueltas, {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn el_tamano_al_que_se_lee() {
        // Entra a lo ancho; de pie, a lo alto.
        assert_eq!(base((4000, 3000), Pose::default(), (1000, 900)), (1000, 750));
        assert_eq!(base((4000, 3000), Pose::from_exif(6), (1000, 900)), (900, 675));
        // Una pequeña no se agranda.
        assert_eq!(base((40, 30), Pose::default(), (1000, 900)), (40, 30));
        // Ni una muy alargada desaparece.
        assert_eq!(base((100_000, 10), Pose::default(), (1000, 900)), (1000, 1));
        assert_eq!(base((4000, 3000), Pose::default(), (0, 0)), (1, 1));
    }

    #[test]
    fn que_perfil_es_el_corriente() {
        let profile = |tags: &[(&[u8; 4], Vec<u8>)]| {
            let mut p = vec![0; 128];
            p.extend((tags.len() as u32).to_be_bytes());
            let mut at = 132 + 12 * tags.len();
            for (name, data) in tags {
                p.extend(*name);
                p.extend((at as u32).to_be_bytes());
                p.extend((data.len() as u32).to_be_bytes());
                at += data.len();
            }
            tags.iter().for_each(|(_, data)| p.extend(data));
            p
        };
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let old = |s: &str| [b"desc\0\0\0\0\0\0\0\x12", s.as_bytes()].concat();
        assert!(is_srgb(&profile(&[(b"cprt", vec![0; 9]), (b"desc", old("sRGB IEC61966-2.1"))])));
        assert!(is_srgb(&profile(&[(b"desc", [b"mluc".to_vec(), wide("sRGB")].concat())])));
        let phone = [b"mluc".to_vec(), wide("Display P3")].concat();
        assert!(!is_srgb(&profile(&[(b"desc", phone), (b"cprt", old("mejor que sRGB"))])));
        assert!(!is_srgb(&profile(&[(b"desc", old("Adobe RGB (1998)"))])));
        // Cortados o inventados.
        let whole = profile(&[(b"desc", old("sRGB IEC61966-2.1"))]);
        (0..whole.len()).for_each(|n| assert!(!is_srgb(&whole[..n]), "{n}"));
        let mut lies = whole.clone();
        lies[128..132].fill(0xFF);
        lies[136..144].fill(0xFF);
        assert!(!is_srgb(&lies));
        let mut lies = profile(&[(b"cprt", vec![0; 9])]);
        lies[128..132].fill(0xFF);
        assert!(!is_srgb(&lies), "dice tener más etiquetas de las que caben");
    }
}
