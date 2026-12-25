//! Paneles: inicio, centro de control y cambio de ventana. Cada uno recibe lo
//! que hay que enseñar y devuelve un dibujo y su tamaño, en puntos.

use crate::command::{Command, Media, Panel, Power};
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
        "bell" => '\u{EA8F}',
        "calendar" => '\u{E787}',
        "window" => '\u{E737}',
        _ => return None,
    })
}

fn glyph(name: &str) -> String {
    symbol(name).map(String::from).unwrap_or_default()
}

impl Look {
    fn font(&self, size: f32, weight: u16) -> Font {
        Font { family: self.font.clone(), size, weight }
    }
    fn symbols(&self, size: f32) -> Font {
        Font { family: SYMBOLS.into(), size, weight: 400 }
    }
    pub fn hover(&self) -> Color {
        self.text.faded(0.09)
    }
    fn frame(&self, w: f32, h: f32) -> Scene {
        let mut s = Scene::default();
        let all = RectF::new(0.0, 0.0, w, h);
        s.rect(all, self.radius, self.text.faded(0.12));
        s.rect(all.inset(1.0), self.radius - 1.0, self.background);
        s
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub image: Option<u64>,
    /// Símbolo de [`symbol`] si no hay imagen.
    pub glyph: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launcher {
    pub query: String,
    /// Solo la parte visible; los índices de los clics empiezan en `first`.
    pub items: Vec<Item>,
    pub first: usize,
    pub total: usize,
    pub selected: usize,
    /// Cuadrícula de programas en lugar de lista de resultados.
    pub grid: bool,
    pub spanish: bool,
    /// Segundo clic pendiente para apagar o reiniciar.
    pub confirm: Option<Power>,
    pub loading: bool,
}

pub const COLUMNS: usize = 6;
pub const GRID_ROWS: usize = 4;
pub const LIST_ROWS: usize = 8;

const WIDTH: f32 = 660.0;
const SIDE: f32 = 18.0;
const FIELD: f32 = 46.0;
const BODY: f32 = 408.0;
const FOOT: f32 = 52.0;

pub fn launcher(v: &Launcher, k: &Look, m: &dyn Measure) -> ((f32, f32), Scene) {
    let height = SIDE + FIELD + 14.0 + BODY + FOOT;
    let mut s = k.frame(WIDTH, height);
    let tr = |es: &'static str, en: &'static str| if v.spanish { es } else { en };
    let inner = WIDTH - 2.0 * SIDE;

    // Campo de búsqueda.
    let field = RectF::new(SIDE, SIDE, inner, FIELD);
    s.rect(field, 10.0, k.card);
    let icon = RectF::new(field.x + 4.0, field.y, 40.0, FIELD);
    s.text(icon, glyph("search"), &k.symbols(16.0), k.dim, Align::Center);
    let font = k.font(16.0, 400);
    let at = RectF::new(field.x + 48.0, field.y, inner - 64.0, FIELD);
    if v.query.is_empty() {
        let hint = tr("Busca un programa, una cuenta o en la web", "Search apps, sums or the web");
        s.text(at, hint, &font, k.dim, Align::Left);
        s.rect(RectF::new(at.x - 3.0, at.y + 13.0, 1.5, FIELD - 26.0), 0.0, k.accent);
    } else {
        // Se ve siempre el final, que es donde se escribe.
        let mut shown = v.query.as_str();
        while m.text(shown, &font).0 > at.w {
            let mut c = shown.chars();
            c.next();
            shown = c.as_str();
        }
        s.text(at, shown, &font, k.text, Align::Left);
        let x = (at.x + m.text(shown, &font).0).min(at.x + at.w);
        s.rect(RectF::new(x, at.y + 13.0, 1.5, FIELD - 26.0), 0.0, k.accent);
    }

    let top = SIDE + FIELD + 14.0;
    if v.items.is_empty() {
        let text = if v.loading {
            tr("Leyendo tus programas…", "Reading your apps…")
        } else {
            tr("Sin resultados", "No results")
        };
        s.text(RectF::new(SIDE, top, inner, 60.0), text, &k.font(14.0, 400), k.dim, Align::Center);
    } else if v.grid {
        let (cw, ch) = (inner / COLUMNS as f32, BODY / GRID_ROWS as f32);
        for (i, item) in v.items.iter().enumerate() {
            let cell = RectF::new(SIDE + cw * (i % COLUMNS) as f32, top + ch * (i / COLUMNS) as f32, cw, ch).inset(3.0);
            s.click(cell, 10.0, Command::Pick(v.first + i));
            if v.first + i == v.selected {
                s.rect(cell, 10.0, k.accent.faded(0.22));
            }
            let box_ = RectF::new(cell.x + (cell.w - 36.0) / 2.0, cell.y + 14.0, 36.0, 36.0);
            picture(&mut s, item, box_, k);
            let label = RectF::new(cell.x + 6.0, cell.y + 58.0, cell.w - 12.0, 22.0);
            s.text(label, item.title.clone(), &k.font(12.0, 400), k.text, Align::Center);
        }
    } else {
        let ch = BODY / LIST_ROWS as f32;
        for (i, item) in v.items.iter().enumerate() {
            let row = RectF::new(SIDE, top + ch * i as f32, inner, ch - 4.0);
            s.click(row, 10.0, Command::Pick(v.first + i));
            if v.first + i == v.selected {
                s.rect(row, 10.0, k.accent.faded(0.22));
            }
            picture(&mut s, item, RectF::new(row.x + 12.0, row.y + (row.h - 28.0) / 2.0, 28.0, 28.0), k);
            let dw = (m.text(&item.detail, &k.font(12.0, 400)).0 + 4.0).min(inner * 0.4);
            let title = RectF::new(row.x + 54.0, row.y, inner - 54.0 - dw - 28.0, row.h);
            s.text(title, item.title.clone(), &k.font(14.0, 500), k.text, Align::Left);
            let detail = RectF::new(row.x + row.w - dw - 14.0, row.y, dw, row.h);
            s.text(detail, item.detail.clone(), &k.font(12.0, 400), k.dim, Align::Right);
        }
    }
    if v.total > v.items.len() && !v.items.is_empty() {
        let long = (BODY * v.items.len() as f32 / v.total as f32).max(30.0);
        let room = (v.total - v.items.len()).max(1) as f32;
        let y = top + (BODY - long) * (v.first as f32 / room).min(1.0);
        s.rect(RectF::new(WIDTH - 9.0, y, 3.0, long), 1.5, k.text.faded(0.25));
    }

    // Pie: apagado. Lo que cierra programas pide un segundo clic.
    let y = height - FOOT;
    s.rect(RectF::new(SIDE, y, inner, 1.0), 0.0, k.text.faded(0.08));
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

fn picture(s: &mut Scene, item: &Item, rect: RectF, k: &Look) {
    match item.image {
        Some(image) => s.ops.push(Op::Image { rect, image }),
        None => s.text(rect, glyph(item.glyph), &k.symbols(rect.h * 0.7), k.accent, Align::Center),
    }
}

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
    pub cpu: f32,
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
        let color = if on { k.accent } else { k.text };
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
    let meters = [("CPU", v.cpu), ("RAM", v.ram)];
    for (i, (name, value)) in meters.into_iter().enumerate() {
        let b = RectF::new(SIDE + i as f32 * (bw + gap), y, bw, 46.0);
        s.rect(b, 10.0, k.card);
        s.text(RectF::new(b.x + 12.0, b.y + 5.0, 60.0, 20.0), name, &k.font(12.0, 500), k.dim, Align::Left);
        let at = RectF::new(b.x + 12.0, b.y + 5.0, b.w - 24.0, 20.0);
        s.text(at, format!("{value:.0}%"), &k.font(12.0, 600), k.text, Align::Right);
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
    let y = t.year as u32;
    let leap = y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
    let days = match t.month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let monday = (t.weekday as i32 + 6) % 7;
    ((monday - (t.day as i32 - 1)).rem_euclid(7) as u32, days)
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
                s.ops.push(Op::Image { rect: icon, image });
            }
            let label = RectF::new(icon.x + 28.0, icon.y - 1.0, tw - 28.0, 22.0);
            s.text(label, c.title.clone(), &k.font(12.5, 500), k.text, Align::Left);
            let at = RectF::new(cell.x + pad, cell.y + pad + 30.0, tw, th);
            if !c.live {
                s.rect(at, 8.0, k.card);
                if let Some(image) = c.image {
                    let side = 48.0f32.min(th * 0.5);
                    let rect = RectF::new(at.x + (tw - side) / 2.0, at.y + (th - side) / 2.0, side, side);
                    s.ops.push(Op::Image { rect, image });
                }
            }
            places[i] = at;
            x += cell.w;
        }
    }
    ((w, h), s, places)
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
            | Command::Panel(Panel::Launcher | Panel::Controls)
    )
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
    fn look() -> Look {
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
        }
    }
    fn inside(size: (f32, f32), s: &Scene) {
        let ok = |r: &RectF| r.x >= -0.1 && r.y >= -0.1 && r.x + r.w <= size.0 + 0.1 && r.y + r.h <= size.1 + 0.1;
        assert!(s.hits.iter().all(|h| ok(&h.rect)), "{:?}", s.hits);
        for o in &s.ops {
            if let Op::Rect { rect, .. } | Op::Text { rect, .. } | Op::Image { rect, .. } = o {
                assert!(ok(rect), "{o:?}");
            }
        }
    }

    #[test]
    fn el_inicio_no_se_sale_del_panel() {
        let item = Item {
            title: "Programa con un nombre larguísimo".into(),
            detail: "Aplicación".into(),
            ..Default::default()
        };
        for (grid, n) in [(true, COLUMNS * GRID_ROWS), (false, LIST_ROWS), (true, 0)] {
            for query in [String::new(), "x".repeat(500)] {
                let v = Launcher {
                    items: vec![item.clone(); n],
                    total: 200,
                    first: 6,
                    grid,
                    query,
                    confirm: Some(Power::ShutDown),
                    spanish: true,
                    ..Default::default()
                };
                let (size, s) = launcher(&v, &look(), &Mono);
                inside(size, &s);
                assert_eq!(s.hits.iter().filter(|h| matches!(h.command, Command::Pick(_))).count(), n);
            }
        }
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
                    cpu: 100.0,
                    spanish: true,
                    ..Default::default()
                };
                let (size, s) = controls(&v, &look(), &Mono);
                inside(size, &s);
            }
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
