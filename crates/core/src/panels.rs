//! Paneles: centro de control, iconos de notificación y cambio de ventana. Cada uno
//! recibe lo que hay que enseñar y devuelve un dibujo y su tamaño, en puntos. El de
//! inicio está en [`crate::start`].

use crate::center::{Dial, Do, Tell};
use crate::command::{Command, Media};
use crate::dates::days_in;
use crate::menu::Item;
use crate::reach::{Hand, Key, under};
use crate::roll::Roll;
use crate::template::Time;
use crate::ui::{Align, Color, Font, Measure, Op, RectF, Scene};

/// Colores y letra de los paneles, sacados del tema.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub background: Color,
    pub card: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub danger: Color,
    pub font: String,
    pub size: f32,
    pub radius: f32,
    /// El fondo deja ver el vidrio que lleva detrás.
    pub glass: bool,
}

/// Letra de Windows 11 con sus símbolos.
pub const SYMBOLS: &str = "Segoe Fluent Icons";

/// Símbolos con nombre, para la configuración.
pub fn symbol(name: &str) -> Option<char> {
    Some(match name {
        "apps" => '\u{ECAA}',
        "start" => '\u{F0E2}',
        "search" => '\u{E721}',
        "settings" => '\u{E713}',
        "controls" => '\u{E9E9}',
        "volume" => '\u{E767}',
        "mute" => '\u{E74F}',
        "power" => '\u{E7E8}',
        "lock" => '\u{E72E}',
        "sleep" => '\u{E708}',
        "restart" => '\u{E777}',
        "signout" => '\u{F3B1}',
        "up" => '\u{E70E}',
        "down" => '\u{E70D}',
        "play" => '\u{E768}',
        "next" => '\u{E893}',
        "previous" => '\u{E892}',
        "music" => '\u{E8D6}',
        "network" => '\u{E839}',
        "wifi" => '\u{E701}',
        "calculator" => '\u{E8EF}',
        "web" => '\u{E774}',
        "moon" => '\u{E708}',
        "dark" => '\u{E793}',
        "layout" => '\u{F0E2}',
        "taskbar" => '\u{E90E}',
        "folder" => '\u{E8B7}',
        "file" => '\u{E8A5}',
        "photo" => '\u{E91B}',
        "video" => '\u{E714}',
        "bell" => '\u{EA8F}',
        "calendar" => '\u{E787}',
        "window" => '\u{E737}',
        "check" => '\u{E73E}',
        "back" => '\u{E76B}',
        "forward" => '\u{E76C}',
        "close" => '\u{E8BB}',
        "minimize" => '\u{E921}',
        "add" => '\u{E710}',
        "minus" => '\u{E738}',
        "more" => '\u{E712}',
        "turn" => '\u{E7AD}',
        "swap" => '\u{E8CB}',
        "full" => '\u{E740}',
        "restore" => '\u{E73F}',
        "print" => '\u{E749}',
        "shield" => '\u{EA18}',
        "pin" => '\u{E718}',
        "unpin" => '\u{E77A}',
        "delete" => '\u{E74D}',
        "terminal" => '\u{E756}',
        "tasks" => '\u{E9D9}',
        "run" => '\u{E945}',
        "camera" => '\u{F7ED}',
        "desktop" => '\u{E7F4}',
        "keyboard" => '\u{EDA7}',
        "brush" => '\u{E771}',
        "hide" => '\u{ED1A}',
        "pause" => '\u{E769}',
        "edit" => '\u{E70F}',
        "refresh" => '\u{E72C}',
        "exit" => '\u{F3B1}',
        "undo" => '\u{E7A7}',
        "redo" => '\u{E7A6}',
        "save" => '\u{E74E}',
        "cut" => '\u{E8C6}',
        "paste" => '\u{E77F}',
        "font" => '\u{E8D2}',
        "new" => '\u{E8A7}',
        "move" => '\u{E7C2}',
        "float" => '\u{E8A0}',
        "stop" => '\u{E711}',
        "first" => '\u{E898}',
        "list" => '\u{E8FD}',
        "clock" => '\u{E823}',
        "mixer" => '\u{E9E9}',
        "info" => '\u{E946}',
        "devices" => '\u{E772}',
        "disk" => '\u{EDA2}',
        "report" => '\u{E9F9}',
        "copy" => '\u{E8C8}',
        "overview" => '\u{E7C4}',
        "history" => '\u{E81C}',
        "people" => '\u{E716}',
        "user" => '\u{E77B}',
        "details" => '\u{EA37}',
        "service" => '\u{EA86}',
        "chip" => '\u{E950}',
        "speed" => '\u{EC4A}',
        "tree" => '\u{F003}',
        "zoomin" => '\u{E8A3}',
        "zoomout" => '\u{E71F}',
        "fit" => '\u{E9A6}',
        "home" => '\u{E80F}',
        "bluetooth" => '\u{E702}',
        "airplane" => '\u{E709}',
        "energy" => '\u{E945}',
        "night" => '\u{F08C}',
        "quiet" => '\u{E7ED}',
        "project" => '\u{EBC6}',
        "cast" => '\u{EC15}',
        "captions" => '\u{E7F0}',
        "accessibility" => '\u{E776}',
        "narrator" => '\u{ED4D}',
        "hotspot" => '\u{E88A}',
        "share" => '\u{F3E2}',
        "vpn" => '\u{E705}',
        "mobile" => '\u{E870}',
        "offline" => '\u{F384}',
        "brightness" => '\u{E706}',
        "microphone" => '\u{E720}',
        "speakers" => '\u{E7F5}',
        "headphones" => '\u{E7F6}',
        "headset" => '\u{E95B}',
        "battery" => '\u{E83F}',
        "enter" => '\u{E751}',
        _ => return None,
    })
}

pub(crate) fn glyph(name: &str) -> String {
    symbol(name).map(String::from).unwrap_or_default()
}

impl Look {
    pub(crate) fn font(&self, size: f32, weight: u16) -> Font {
        Font::new(&self.font, size, weight)
    }
    pub(crate) fn symbols(&self, size: f32) -> Font {
        Font::new(SYMBOLS, size, 400)
    }
    pub fn hover(&self) -> Color {
        self.text.faded(0.09)
    }
    /// El mismo aspecto para ponerlo sobre vidrio, que se ve según lo que lo tape el fondo.
    pub fn over_glass(&self, cover: f32) -> Look {
        let background = Color { a: 255, ..self.background }.faded(cover);
        Look { background, dim: self.dim.on_glass(self.text), glass: true, ..self.clone() }
    }
    /// El acento, para escribir con él.
    pub(crate) fn ink(&self) -> Color {
        if self.glass { self.accent.on_glass(self.text) } else { self.accent }
    }
    pub(crate) fn frame(&self, w: f32, h: f32) -> Scene {
        let mut s = Scene::default();
        let all = RectF::new(0.0, 0.0, w, h);
        if self.glass {
            s.glass(all, self.radius, self.background, self.text);
        } else {
            s.rect(all, self.radius, self.text.faded(0.12));
            s.rect(all.inset(1.0), self.radius - 1.0, self.background);
        }
        s
    }
}

/// Con qué se dibuja un panel que se mueve.
pub struct Kit<'a> {
    pub look: &'a Look,
    pub letters: &'a dyn Measure,
    /// Lo que hay de alto para el panel, en puntos, y cuántos píxeles son cada punto.
    pub room: f32,
    pub scale: f32,
    pub now: f64,
    /// Con animaciones.
    pub moves: bool,
}

/// Un panel que se usa con el ratón y con el teclado. La ventana que lo enseña le cuenta lo que pasa y
/// hace lo que le devuelve.
pub trait Board {
    /// El panel y lo que mide.
    fn draw(&mut self, k: &Kit) -> ((f32, f32), Scene);

    /// Lo que se acaba de oír del otro proceso.
    fn hear(&mut self, t: Tell, now: f64);

    /// Lo que hace un clic, o Intro.
    fn click(&mut self, d: Dial, now: f64) -> Vec<Do>;

    /// Lo demás que se puede hacer con algo.
    fn menu(&self, d: Dial, now: f64) -> Vec<Item<Do>>;

    /// Lo que hace una tecla.
    fn key(&mut self, k: Key, now: f64, moves: bool) -> Vec<Do>;

    /// Lo que hace la rueda ahí. `lines` es lo que Windows dice que mueve cada muesca.
    fn wheel(&mut self, turns: f32, lines: f32, s: &Scene, at: (f32, f32), now: f64, moves: bool) -> Vec<Do>;

    /// Lo que tiene marcado el teclado.
    fn hand(&mut self) -> &mut Hand;

    /// La lista que se desplaza.
    fn list(&mut self) -> &mut Roll;

    /// Hay algo a medias: hay que volver a dibujar en el próximo cuadro.
    fn stirs(&self) -> bool;

    /// Algo se va a pedir, desde aquí o desde un menú.
    fn choose(&mut self, _d: &Do, _now: f64) {}

    /// El botón del ratón baja ahí. Devuelve si es para arrastrar algo.
    fn grab(&mut self, s: &Scene, at: (f32, f32), now: f64, moves: bool) -> bool {
        self.list().grab(s, at, now, moves)
    }

    /// El puntero va por ahí con el botón pulsado.
    fn drag(&mut self, s: &Scene, at: (f32, f32), now: f64) {
        self.list().drag(s, at, now);
    }

    /// Se suelta el botón.
    fn release(&mut self, _now: f64) {
        self.list().release();
    }

    /// El botón del ratón baja ahí.
    fn down(&mut self, s: &Scene, at: (f32, f32), now: f64, moves: bool) {
        self.hand().leave();
        self.hand().pressed = under(s, at);
        self.grab(s, at, now, moves);
    }

    /// Y sube. Es un clic si es en lo mismo.
    fn up(&mut self, s: &Scene, at: (f32, f32), now: f64) -> Vec<Do> {
        self.release(now);
        match self.hand().pressed.take().filter(|d| under(s, at) == Some(*d)) {
            Some(d) => self.click(d, now),
            None => vec![],
        }
    }

    /// Windows se lleva el ratón a medias.
    fn lost(&mut self, now: f64) {
        self.hand().pressed = None;
        self.release(now);
    }

    /// El puntero está en ese punto de la pantalla. Devuelve si hay que volver a dibujar.
    fn moved(&mut self, to: (i32, i32)) -> bool {
        self.hand().moved(to)
    }

    /// Un cuadro.
    fn step(&mut self, _now: f64) -> Vec<Do> {
        vec![]
    }

    /// La lista se mueve: [`Board::roll`] tiene algo que decir.
    fn rolls(&self) -> bool;

    /// Por dónde va la lista, si se está moviendo, y si aún le queda. Para esto no hace falta volver
    /// a dibujar.
    fn roll(&mut self, now: f64, scale: f32) -> Option<(f32, bool)> {
        self.list().step(now, scale)
    }
}

/// Con qué se escribe una página de un panel.
pub(crate) struct Pen<'a> {
    pub s: Scene,
    pub k: &'a Kit<'a>,
    /// Lo que tiene marcado el teclado.
    pub focus: Option<Dial>,
    pub spanish: bool,
}

impl Pen<'_> {
    pub fn tr(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.spanish { es } else { en }
    }

    pub fn text(&mut self, r: RectF, text: impl Into<String>, (size, weight): (f32, u16), color: Color, align: Align) {
        self.s.text(r, text, &self.k.look.font(size, weight), color, align);
    }

    pub fn icon(&mut self, r: RectF, name: &str, size: f32, color: Color) {
        self.s.text(r, glyph(name), &self.k.look.symbols(size), color, Align::Center);
    }

    /// Algo que se pulsa. Lo que lleve va después.
    pub fn dial(&mut self, r: RectF, radius: f32, d: Dial) {
        self.s.click(r, radius, Command::Dial(d));
        self.ring(r, radius, d);
    }

    /// Por dónde va el dibujo, para [`Pen::fade`].
    pub fn mark(&self) -> (usize, usize) {
        (self.s.ops.len(), self.s.hits.len())
    }

    /// Una fila que aparece o se va: lo que se ha dibujado desde ahí. Hasta que no tiene la mitad de su
    /// sitio no se ve, para no pisar a la siguiente; y si se está yendo, no se puede pulsar.
    pub fn fade(&mut self, from: (usize, usize), grown: f32, stays: bool) {
        if grown <= 0.5 {
            self.s.ops.truncate(from.0);
        } else if grown < 1.0 {
            self.s.ops[from.0..].iter_mut().for_each(|o| o.drift(0.0, 2.0 * grown - 1.0));
        }
        if grown <= 0.5 || !stays {
            self.s.hits.truncate(from.1);
        }
    }

    /// La marca del teclado.
    pub fn ring(&mut self, r: RectF, radius: f32, d: Dial) {
        if self.focus == Some(d) {
            self.s.edge(r, radius, 2.0, [self.k.look.ink(); 4]);
        }
    }
}

const SIDE: f32 = 18.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    pub time: Time,
    pub spanish: bool,
    /// De 0 a 100; negativo si está silenciado.
    pub volume: Option<f32>,
    pub dark: bool,
    pub tiling: bool,
    /// Qué suena, si algún programa lo cuenta.
    pub playing: Option<(String, String)>,
    /// Falta hasta que pasa el tiempo de la primera medida.
    pub cpu: Option<f32>,
    pub ram: f32,
    pub own_mb: f32,
}

pub fn controls(v: &Controls, k: &Look, m: &dyn Measure) -> ((f32, f32), Scene) {
    let (w, h) = (360.0, if v.playing.is_some() { 624.0 } else { 584.0 });
    let mut s = k.frame(w, h);
    let tr = |es: &'static str, en: &'static str| if v.spanish { es } else { en };
    let inner = w - 2.0 * SIDE;
    let mut y = SIDE;

    // Interruptores.
    let gap = 10.0;
    let bw = (inner - gap) / 2.0;
    let tiles = [
        ("dark", tr("Modo oscuro", "Dark mode"), v.dark, Command::DarkMode),
        ("layout", tr("Mosaico", "Tiling"), v.tiling, Command::TogglePause),
        ("network", tr("Red", "Network"), false, Command::Open("ms-availablenetworks:".into())),
        ("taskbar", tr("Barra de Windows", "Windows taskbar"), false, Command::PeekTaskbar),
    ];
    for (i, (icon, label, on, command)) in tiles.into_iter().enumerate() {
        let b = RectF::new(SIDE + (i % 2) as f32 * (bw + gap), y + (i / 2) as f32 * 62.0, bw, 52.0);
        s.rect(b, 10.0, if on { k.accent.faded(0.28) } else { k.card });
        s.click(b, 10.0, command);
        let color = if on { k.ink() } else { k.text };
        s.text(RectF::new(b.x + 8.0, b.y, 32.0, b.h), glyph(icon), &k.symbols(16.0), color, Align::Center);
        s.text(RectF::new(b.x + 44.0, b.y, b.w - 50.0, b.h), label, &k.font(12.5, 500), k.text, Align::Left);
    }
    y += 2.0 * 62.0 + 4.0;

    // Volumen.
    let muted = v.volume.is_none_or(|v| v < 0.0);
    let b = RectF::new(SIDE, y, 36.0, 36.0);
    s.click(b, 8.0, Command::Mute);
    s.text(b, glyph(if muted { "mute" } else { "volume" }), &k.symbols(16.0), k.text, Align::Center);
    let level = v.volume.unwrap_or(0.0).max(0.0) / 100.0;
    let track = RectF::new(SIDE + 46.0, y + 15.0, inner - 46.0 - 44.0, 6.0);
    s.rect(track, 3.0, k.text.faded(0.16));
    let full = (track.w * level).round();
    s.rect(RectF::new(track.x, track.y, full, 6.0), 3.0, k.accent);
    s.rect(RectF::new(track.x + full - 8.0, track.y - 5.0, 16.0, 16.0), 8.0, k.accent);
    s.click(RectF::new(track.x, y, track.w, 36.0), 0.0, Command::VolumeSlider);
    let text = if muted { "–".into() } else { format!("{:.0}", level * 100.0) };
    s.text(RectF::new(SIDE + inner - 36.0, y, 36.0, 36.0), text, &k.font(13.0, 600), k.text, Align::Right);
    y += 48.0;

    // Música.
    let card = if v.playing.is_some() { 92.0 } else { 52.0 };
    let b = RectF::new(SIDE, y, inner, card);
    s.rect(b, 10.0, k.card);
    if let Some((title, artist)) = &v.playing {
        let line = |dy| RectF::new(b.x + 14.0, b.y + dy, b.w - 28.0, 18.0);
        s.text(line(8.0), title.clone(), &k.font(13.0, 600), k.text, Align::Center);
        s.text(line(26.0), artist.clone(), &k.font(12.0, 400), k.dim, Align::Center);
    }
    for (i, (icon, what)) in
        [("previous", Media::Previous), ("play", Media::PlayPause), ("next", Media::Next)].into_iter().enumerate()
    {
        let c = RectF::new(b.x + b.w / 2.0 - 66.0 + 44.0 * i as f32, b.y + b.h - 45.0, 44.0, 38.0);
        s.click(c, 10.0, Command::Media(what));
        s.text(c, glyph(icon), &k.symbols(16.0), k.text, Align::Center);
    }
    y += card + 12.0;

    // Equipo.
    let meters = [("CPU", v.cpu), ("RAM", Some(v.ram))];
    for (i, (name, value)) in meters.into_iter().enumerate() {
        let b = RectF::new(SIDE + i as f32 * (bw + gap), y, bw, 46.0);
        s.rect(b, 10.0, k.card);
        s.text(RectF::new(b.x + 12.0, b.y + 5.0, 60.0, 20.0), name, &k.font(12.0, 500), k.dim, Align::Left);
        let at = RectF::new(b.x + 12.0, b.y + 5.0, b.w - 24.0, 20.0);
        let text = value.map_or("–".into(), |v| format!("{v:.0}%"));
        let value = value.unwrap_or(0.0);
        s.text(at, text, &k.font(12.0, 600), k.text, Align::Right);
        let bar = RectF::new(b.x + 12.0, b.y + 32.0, b.w - 24.0, 4.0);
        s.rect(bar, 2.0, k.text.faded(0.14));
        s.rect(RectF::new(bar.x, bar.y, (bar.w * value / 100.0).round().clamp(0.0, bar.w), 4.0), 2.0, k.accent);
    }
    y += 58.0;

    calendar(&mut s, RectF::new(SIDE, y, inner, 216.0), v, k);
    let own = format!("Tessera: {:.0} MB", v.own_mb);
    let font = k.font(11.0, 400);
    let tw = m.text(&own, &font).0;
    s.text(RectF::new(w - SIDE - tw, h - 26.0, tw, 16.0), own, &font, k.dim, Align::Left);
    ((w, h), s)
}

/// Mes actual, de lunes a domingo.
fn calendar(s: &mut Scene, r: RectF, v: &Controls, k: &Look) {
    let t = &v.time;
    let title = t.format(if v.spanish { "%B de %Y" } else { "%B %Y" }, v.spanish);
    s.text(RectF::new(r.x + 4.0, r.y, r.w, 24.0), title, &k.font(13.0, 600), k.text, Align::Left);
    let cw = r.w / 7.0;
    let names = if v.spanish { ["L", "M", "X", "J", "V", "S", "D"] } else { ["M", "T", "W", "T", "F", "S", "S"] };
    for (i, n) in names.into_iter().enumerate() {
        s.text(RectF::new(r.x + cw * i as f32, r.y + 28.0, cw, 20.0), n, &k.font(11.0, 600), k.dim, Align::Center);
    }
    let (start, days) = month(t);
    for d in 1..=days {
        let i = start + d - 1;
        let cell = RectF::new(r.x + cw * (i % 7) as f32, r.y + 50.0 + 27.0 * (i / 7) as f32, cw, 26.0);
        let today = d == t.day as u32;
        if today {
            s.rect(RectF::new(cell.x + (cw - 26.0) / 2.0, cell.y, 26.0, 26.0), 13.0, k.accent);
        }
        let color = if today { k.background } else { k.text };
        s.text(
            cell,
            d.to_string(),
            &k.font(12.0, if today { 700 } else { 400 }),
            Color { a: 255, ..color },
            Align::Center,
        );
    }
}

/// Columna del día 1 (lunes = 0) y número de días.
fn month(t: &Time) -> (u32, u32) {
    let monday = (t.weekday as i32 + 6) % 7;
    ((monday - (t.day as i32 - 1)).rem_euclid(7) as u32, days_in(t.year.into(), t.month.into()))
}

/// Ventana en el cambio con Alt+Tab. `size` es el de la ventana real.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub image: Option<u64>,
    pub size: (f32, f32),
    /// Se puede mostrar su imagen en vivo.
    pub live: bool,
}

const THUMB: f32 = 150.0;

/// Devuelve también dónde va la imagen en vivo de cada ventana.
pub fn switcher(cards: &[Card], selected: usize, max: (f32, f32), k: &Look) -> ((f32, f32), Scene, Vec<RectF>) {
    let pad = 14.0;
    let shape = |c: &Card, th: f32| {
        let ratio = (c.size.0.max(1.0) / c.size.1.max(1.0)).clamp(0.6, 2.2);
        (th * ratio, th)
    };
    // Con muchas ventanas se encogen hasta que entran.
    let mut th = THUMB;
    let (rows, width) = loop {
        let mut rows: Vec<Vec<usize>> = vec![vec![]];
        let (mut x, mut widest) = (0.0f32, 0.0f32);
        for (i, c) in cards.iter().enumerate() {
            let w = shape(c, th).0 + 2.0 * pad;
            if x + w > max.0 - 2.0 * pad && x > 0.0 {
                rows.push(vec![]);
                x = 0.0;
            }
            x += w;
            widest = widest.max(x);
            if let Some(r) = rows.last_mut() {
                r.push(i);
            }
        }
        if rows.len() as f32 * (th + 36.0 + 2.0 * pad) + 2.0 * pad <= max.1 || th < 40.0 {
            break (rows, widest);
        }
        th *= 0.85;
    };
    let rh = th + 34.0 + 2.0 * pad;
    let (w, h) = (width + 2.0 * pad, rows.len() as f32 * rh + 2.0 * pad);
    let mut s = k.frame(w, h);
    let mut places = vec![RectF::default(); cards.len()];
    for (r, row) in rows.iter().enumerate() {
        let used: f32 = row.iter().map(|i| shape(&cards[*i], th).0 + 2.0 * pad).sum();
        let mut x = (w - used) / 2.0;
        for &i in row {
            let c = &cards[i];
            let tw = shape(c, th).0;
            let cell = RectF::new(x, pad + r as f32 * rh, tw + 2.0 * pad, rh);
            s.click(cell, 12.0, Command::Pick(i));
            if i == selected {
                s.rect(cell, 12.0, k.accent.faded(0.30));
            }
            let icon = RectF::new(cell.x + pad, cell.y + pad, 20.0, 20.0);
            if let Some(image) = c.image {
                s.ops.push(Op::Image { rect: icon, image, alpha: 1.0 });
            }
            let label = RectF::new(icon.x + 28.0, icon.y - 1.0, tw - 28.0, 22.0);
            s.text(label, c.title.clone(), &k.font(12.5, 500), k.text, Align::Left);
            let at = RectF::new(cell.x + pad, cell.y + pad + 30.0, tw, th);
            if !c.live {
                s.rect(at, 8.0, k.card);
                if let Some(image) = c.image {
                    let side = 48.0f32.min(th * 0.5);
                    let rect = RectF::new(at.x + (tw - side) / 2.0, at.y + (th - side) / 2.0, side, side);
                    s.ops.push(Op::Image { rect, image, alpha: 1.0 });
                }
            }
            places[i] = at;
            x += cell.w;
        }
    }
    ((w, h), s, places)
}

/// Lo que mide como mucho la imagen de una ventana en la vista de su programa.
const SHOT: (f32, f32) = (216.0, 126.0);

/// Lo que sale al dejar el ratón sobre un programa de la barra: sus ventanas, con su imagen
/// y un botón para cerrarlas, o solo su nombre si no tiene ninguna. `Pick(i)` elige la
/// ventana i y `Pick(cuántas + i)` la cierra. `over` es la que está bajo el puntero.
pub fn preview(
    name: &str,
    cards: &[Card],
    over: Option<usize>,
    max: f32,
    k: &Look,
    m: &dyn Measure,
) -> ((f32, f32), Scene, Vec<RectF>) {
    if cards.is_empty() {
        let font = k.font(12.5, 500);
        let (tw, th) = m.text(name, &font);
        let (w, h) = (tw.min(max - 24.0) + 24.0, th + 14.0);
        let mut s = k.frame(w, h);
        s.text(RectF::new(12.0, 7.0, w - 24.0, th), name, &font, k.text, Align::Center);
        return ((w, h), s, vec![]);
    }
    let (pad, inner, head) = (6.0, 8.0, 28.0);
    // Con muchas ventanas se encogen hasta que entran.
    let fits = (max - 2.0 * pad) / cards.len() as f32 - 2.0 * inner;
    let (most, tall) = (SHOT.0.min(fits.max(40.0)), SHOT.1);
    let shape = |c: &Card| {
        let by = (most / c.size.0.max(1.0)).min(tall / c.size.1.max(1.0));
        (c.size.0 * by, c.size.1 * by)
    };
    let row = cards.iter().map(|c| shape(c).1).fold(40.0, f32::max);
    // Una ventana alta y estrecha necesita sitio para su título de todas formas.
    let wide = |c: &Card| shape(c).0.max(most.min(120.0)) + 2.0 * inner;
    let (w, h) = (cards.iter().map(wide).sum::<f32>() + 2.0 * pad, row + head + 2.0 * (pad + inner));
    let mut s = k.frame(w, h);
    let mut places = vec![];
    let mut x = pad;
    for (i, c) in cards.iter().enumerate() {
        let cell = RectF::new(x, pad, wide(c), h - 2.0 * pad);
        s.click(cell, (k.radius - pad).max(4.0), Command::Pick(i));
        let icon = RectF::new(cell.x + inner, cell.y + inner, 16.0, 16.0);
        if let Some(image) = c.image {
            s.ops.push(Op::Image { rect: icon, image, alpha: 1.0 });
        }
        let close = RectF::new(cell.right() - inner - 20.0, cell.y + inner - 2.0, 20.0, 20.0);
        let end = if over == Some(i) { close.x - 4.0 } else { cell.right() - inner };
        let label = RectF::new(icon.right() + 8.0, icon.y - 1.0, end - icon.right() - 8.0, 18.0);
        s.text(label, c.title.clone(), &k.font(12.0, 500), k.text, Align::Left);
        let (tw, th) = shape(c);
        let at = RectF::new(cell.x + (cell.w - tw) / 2.0, cell.y + inner + head + (row - th) / 2.0, tw, th);
        if !c.live {
            s.rect(at, 6.0, k.card);
            if let Some(image) = c.image {
                let side = 40.0f32.min(th * 0.6);
                let rect = RectF::new(at.x + (tw - side) / 2.0, at.y + (th - side) / 2.0, side, side);
                s.ops.push(Op::Image { rect, image, alpha: 1.0 });
            }
        }
        if over == Some(i) {
            s.click(close, 6.0, Command::Pick(cards.len() + i));
            s.text(close, glyph("close"), &k.symbols(9.0), k.text, Align::Center);
        }
        places.push(at);
        x += cell.w;
    }
    ((w, h), s, places)
}

/// Iconos de notificación de los programas abiertos.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tray {
    /// Cada dibujo y lo que mide de lado.
    pub icons: Vec<(u64, f32)>,
    /// El elegido con el teclado.
    pub selected: Option<usize>,
    /// Lo que dice de sí mismo el que está bajo el puntero.
    pub text: String,
    pub spanish: bool,
}

/// Con más no cabrían en una pantalla pequeña.
pub const MAX_ICONS: usize = 96;

/// Cuántos iconos van en cada fila.
pub fn tray_columns(icons: usize) -> usize {
    if icons > 30 { 8 } else { 5 }
}

pub fn tray(v: &Tray, k: &Look) -> ((f32, f32), Scene) {
    const CELL: f32 = 44.0;
    const PAD: f32 = 10.0;
    const FOOT: f32 = 42.0;
    let columns = tray_columns(v.icons.len());
    let rows = v.icons.len().div_ceil(columns).max(1);
    let (w, h) = (2.0 * PAD + CELL * columns as f32, 2.0 * PAD + CELL * rows as f32 + FOOT);
    let mut s = k.frame(w, h);
    let tr = |es: &'static str, en: &'static str| if v.spanish { es } else { en };
    if v.icons.is_empty() {
        let all = RectF::new(PAD, PAD, w - 2.0 * PAD, CELL);
        s.text(all, tr("Ningún programa tiene iconos", "No icons yet"), &k.font(12.5, 400), k.dim, Align::Center);
    }
    for (i, (image, side)) in v.icons.iter().enumerate() {
        let at = RectF::new(PAD + CELL * (i % columns) as f32, PAD + CELL * (i / columns) as f32, CELL, CELL);
        let cell = at.inset(2.0);
        s.click(cell, 8.0, Command::Pick(i));
        if v.selected == Some(i) {
            s.rect(cell, 8.0, k.accent.faded(0.22));
        }
        // En un punto entero, para que no salga borroso.
        let gap = ((CELL - side) / 2.0).round();
        s.ops.push(Op::Image { rect: RectF::new(at.x + gap, at.y + gap, *side, *side), image: *image, alpha: 1.0 });
    }
    let y = h - FOOT;
    s.rect(RectF::new(PAD, y, w - 2.0 * PAD, 1.0), 0.0, k.text.faded(0.08));
    let b = RectF::new(w - PAD - 32.0, y + 6.0, 32.0, 30.0);
    s.click(b, 8.0, Command::PeekTaskbar);
    s.text(b, glyph("taskbar"), &k.symbols(14.0), k.dim, Align::Center);
    let text = if v.text.is_empty() { tr("Iconos de notificación", "Notification icons") } else { v.text.as_str() };
    let color = if v.text.is_empty() { k.dim } else { k.text };
    s.text(RectF::new(PAD + 6.0, y + 1.0, b.x - PAD - 12.0, FOOT - 2.0), text, &k.font(12.0, 400), color, Align::Left);
    ((w, h), s)
}

/// Órdenes que cierran el panel al pulsarlas.
pub fn closes(c: &Command) -> bool {
    !matches!(
        c,
        Command::Mute
            | Command::VolumeSlider
            | Command::Media(_)
            | Command::DarkMode
            | Command::TogglePause
            | Command::Panel(_)
            | Command::Fold(_)
            | Command::Scrollbar
            | Command::Dial(_)
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub struct Mono;
    impl Measure for Mono {
        fn text(&self, t: &str, f: &Font) -> (f32, f32) {
            (t.chars().count() as f32 * f.size * 0.5, f.size)
        }
    }
    pub fn look() -> Look {
        let c = Color { r: 1, g: 2, b: 3, a: 255 };
        Look {
            background: c,
            card: c,
            text: c,
            dim: c,
            accent: c,
            danger: c,
            font: "x".into(),
            size: 13.0,
            radius: 14.0,
            glass: false,
        }
    }
    /// Nada se sale del panel. Una lista puede ser más alta que él, no más ancha.
    pub fn inside(size: (f32, f32), s: &Scene) {
        let mut high = size.1;
        let ok = |r: &RectF, high: f32| r.x >= -0.1 && r.y >= -0.1 && r.right() <= size.0 + 0.1 && r.bottom() <= high;
        assert!(s.hits.iter().all(|h| h.seen().is_none_or(|r| ok(&r, high))), "{:?}", s.hits);
        for o in &s.ops {
            match o {
                Op::Scroll(l) => high = if l.is_some() { f32::MAX } else { size.1 },
                Op::Rect { rect, .. } | Op::Edge { rect, .. } | Op::Text { rect, .. } | Op::Image { rect, .. } => {
                    assert!(ok(rect, high), "{o:?}")
                }
                _ => {}
            }
        }
    }

    /// Un aspecto con un color distinto en cada cosa.
    pub fn paints() -> Look {
        let c = |r, a| Color { r, g: 0, b: 0, a };
        Look {
            background: c(10, 255),
            card: c(20, 255),
            text: c(200, 255),
            dim: c(90, 255),
            accent: c(150, 255),
            ..look()
        }
    }

    pub fn texts(s: &Scene) -> Vec<(String, RectF)> {
        let text = |o: &Op| if let Op::Text { rect, text, .. } = o { Some((text.clone(), *rect)) } else { None };
        s.ops.iter().filter_map(text).collect()
    }

    pub fn says(s: &Scene, what: &str) -> bool {
        texts(s).iter().any(|t| t.0 == what)
    }

    pub fn dials(s: &Scene) -> Vec<Dial> {
        let dial = |c: &Command| if let Command::Dial(d) = c { Some(*d) } else { None };
        s.hits.iter().filter_map(|h| dial(&h.command)).collect()
    }

    pub fn place(s: &Scene, d: Dial) -> RectF {
        s.hits.iter().find(|h| h.command == Command::Dial(d)).unwrap_or_else(|| panic!("{d:?}")).rect
    }

    pub fn within(a: &RectF, b: &RectF) -> bool {
        a.x >= b.x && a.y >= b.y && a.right() <= b.right() && a.bottom() <= b.bottom()
    }

    /// Nada se sale, ningún texto tapa a otro y lo que se pulsa no se pisa, salvo lo que está dentro
    /// de un botón.
    pub fn tidy(size: (f32, f32), s: &Scene) {
        inside(size, s);
        let all = texts(s);
        for (i, (a, ra)) in all.iter().enumerate() {
            for (b, rb) in &all[i + 1..] {
                assert!(!ra.meets(rb) || ra.area() == 0.0 || rb.area() == 0.0, "«{a}» {ra:?} y «{b}» {rb:?}");
            }
        }
        for (i, a) in s.hits.iter().enumerate() {
            for b in &s.hits[i + 1..] {
                let (Some(ra), Some(rb)) = (a.seen(), b.seen()) else { continue };
                assert!(!ra.meets(&rb) || within(&rb, &ra), "{:?} y {:?}", a.command, b.command);
            }
        }
    }

    /// Un panel con su último dibujo: lo que hace la ventana de verdad.
    pub struct Desk<B> {
        pub c: B,
        pub s: Scene,
        pub now: f64,
        pub room: f32,
        pub moves: bool,
    }

    impl<B: Board> Desk<B> {
        pub fn new(c: B) -> Self {
            let mut d = Desk { c, s: Scene::default(), now: 10.0, room: 900.0, moves: false };
            d.draw();
            d
        }

        pub fn draw(&mut self) -> (f32, f32) {
            let look = paints();
            let (room, now, moves) = (self.room, self.now, self.moves);
            let (size, s) = self.c.draw(&Kit { look: &look, letters: &Mono, room, scale: 1.0, now, moves });
            self.s = s;
            size
        }

        pub fn key(&mut self, k: Key) -> Vec<Do> {
            let does = self.c.key(k, self.now, self.moves);
            self.draw();
            does
        }

        /// El botón del ratón baja y sube.
        pub fn down(&mut self, at: (f32, f32)) {
            self.c.down(&self.s, at, self.now, self.moves);
        }

        pub fn up(&mut self, at: (f32, f32)) -> Vec<Do> {
            self.c.up(&self.s, at, self.now)
        }

        pub fn wait(&mut self, seconds: f64) {
            self.now += seconds;
            if let Some((by, _)) = self.roll() {
                self.s.scroll(by);
            }
        }

        pub fn roll(&mut self) -> Option<(f32, bool)> {
            let (rolls, by) = (self.c.rolls(), self.c.roll(self.now, 1.0));
            assert_eq!(rolls, by.is_some());
            by
        }

        /// El anillo que marca lo elegido, y lo que tiene debajo.
        pub fn ring(&self) -> Option<RectF> {
            let ring =
                |o: &Op| if let Op::Edge { rect, line, .. } = o { (*line == 2.0).then_some(*rect) } else { None };
            let all: Vec<RectF> = self.s.ops.iter().filter_map(ring).collect();
            assert!(all.len() <= 1, "{all:?}");
            all.first().copied()
        }

        pub fn wheel(&mut self, turns: f32, on: Dial) -> Vec<Do> {
            let r = place(&self.s, on);
            self.c.wheel(turns, 3.0, &self.s, (r.x + 20.0, r.y + r.h / 2.0), self.now, self.moves)
        }

        pub fn seen(&self, d: Dial) -> Option<RectF> {
            self.s.hits.iter().find(|h| h.command == Command::Dial(d)).and_then(|h| h.seen())
        }
    }

    #[test]
    fn la_vista_previa_cabe_con_cualquier_ventana() {
        let card = |w: f32, h: f32| Card { title: "Título".into(), image: Some(1), size: (w, h), live: true };
        let sizes = [(1920.0, 1080.0), (300.0, 1000.0), (2000.0, 200.0), (1.0, 1.0)];
        for n in [1, 2, 4, 12] {
            let cards: Vec<Card> = sizes.iter().cycle().take(n).map(|(w, h)| card(*w, *h)).collect();
            for over in [None, Some(0), Some(n - 1)] {
                let ((w, h), s, places) = preview("Programa", &cards, over, 1000.0, &look(), &Mono);
                inside((w, h), &s);
                assert!(w <= 1000.0 || n == 12, "{n}: {w}");
                assert_eq!(places.len(), n);
                // La imagen cabe en el hueco de su ventana y conserva su forma.
                for (i, (at, c)) in places.iter().zip(&cards).enumerate() {
                    let cell = s.hits.iter().find(|h| h.command == Command::Pick(i)).unwrap().rect;
                    assert!(at.x >= cell.x && at.right() <= cell.right() && at.bottom() <= cell.bottom());
                    assert!((at.w / at.h - c.size.0 / c.size.1).abs() < 0.01 * at.w / at.h);
                }
                // Solo se puede cerrar la que está bajo el puntero.
                assert_eq!(s.hits.len(), n + usize::from(over.is_some()));
            }
        }
        let ((w, h), s, places) = preview("Un nombre", &[], None, 60.0, &look(), &Mono);
        inside((w, h), &s);
        assert!(w <= 60.0 && places.is_empty() && s.hits.is_empty());
    }

    #[test]
    fn el_centro_de_control_cabe_en_cualquier_mes() {
        // 1 de agosto de 2026 es sábado: ese mes ocupa seis filas.
        let time = Time { year: 2026, month: 8, day: 31, weekday: 1, ..Default::default() };
        assert_eq!(month(&time), (5, 31));
        assert_eq!(month(&Time { year: 2026, month: 12, day: 25, weekday: 5, ..time }), (1, 31));
        for playing in [None, Some(("Canción".to_string(), "Artista".to_string()))] {
            for volume in [None, Some(-1.0), Some(0.0), Some(100.0)] {
                let v = Controls {
                    time,
                    volume,
                    playing: playing.clone(),
                    cpu: Some(100.0),
                    spanish: true,
                    ..Default::default()
                };
                let (size, s) = controls(&v, &look(), &Mono);
                inside(size, &s);
            }
        }
    }

    #[test]
    fn los_iconos_de_notificacion_caben_y_se_pulsan() {
        for n in [0, 1, 5, 6, 30, 31, MAX_ICONS] {
            let v = Tray {
                icons: vec![(1, 16.0); n],
                selected: Some(0),
                text: "Un programa que cuenta muchas cosas de sí mismo".into(),
                spanish: true,
            };
            let (size, s) = tray(&v, &look());
            inside(size, &s);
            assert!(size.1 < 620.0, "{n}: {size:?}");
            let picks = s.hits.iter().filter(|h| matches!(h.command, Command::Pick(_)));
            assert_eq!(picks.count(), n);
            // La barra de Windows sigue a mano, pero solo si se pide.
            assert!(s.hits.iter().any(|h| h.command == Command::PeekTaskbar));
        }
    }

    #[test]
    fn el_cambio_de_ventana_cabe_en_la_pantalla() {
        for n in [1, 5, 30] {
            let cards =
                vec![Card { title: "Ventana".into(), image: Some(1), size: (1900.0, 1000.0), live: n % 2 == 0 }; n];
            let (size, s, places) = switcher(&cards, 0, (1700.0, 900.0), &look());
            assert!(size.0 <= 1700.0 && size.1 <= 900.0, "{n}: {size:?}");
            assert_eq!(places.len(), n);
            inside(size, &s);
        }
    }
}
