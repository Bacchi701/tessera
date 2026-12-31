//! Cómo se ve el centro de control: la página principal y la de sonido.

use crate::anim::{Track, steps};
use crate::center::{Ask, Button, COVER, Center, Device, Dial, ICON, Level, Page, Playing, Tile, image_of};
use crate::command::{Command, Media};
use crate::panels::{Kit, Pen};
use crate::roll::Roll;
use crate::ui::{Align, Op, RectF, Scene, Scroll};

const WIDE: f32 = 360.0;
const SIDE: f32 = 18.0;
const INNER: f32 = WIDE - 2.0 * SIDE;
const GAP: f32 = 10.0;
const HALF: f32 = (INNER - GAP) / 2.0;
/// Lo que ocupa un botón a lo alto, y con el hueco hasta el siguiente.
const TILE: f32 = 52.0;
const STEP: f32 = TILE + GAP;
/// Lo que ocupan a lo alto una barra con su icono, lo que suena, lo que ocupa el equipo y lo de abajo.
const BAR: f32 = 44.0;
const SONG: f32 = 108.0;
const METERS: f32 = 46.0;
const FOOT: f32 = 36.0;
/// La cabecera de la página de sonido.
const HEAD: f32 = 56.0;
/// En una pantalla baja se encoge el hueco de los botones, hasta aquí.
const LEAST: f32 = 1.75 * STEP;
/// Lo que crece la página de sonido si la principal es más baja, hasta aquí.
const ROOMY: f32 = 440.0;

/// Lo que tardan en encenderse un botón, en aparecer una fila y en cambiar de página, en segundos. La
/// mitad del camino la hacen en la sexta parte.
const LIGHT: f32 = 0.18;
const GROW: f32 = 0.28;
const TURN: f32 = 0.32;
/// Lo que se corren las páginas al cambiar de una a otra.
const SHIFT: f32 = 28.0;

/// Cómo van las animaciones del panel.
#[derive(Default)]
pub(crate) struct Stage {
    /// Ya se ha dibujado una vez: lo primero sale en su sitio.
    begun: bool,
    /// Cuánto se ven la fila del brillo y la tarjeta de lo que suena, y cuál de las páginas.
    lamp: Track,
    song: Track,
    turn: Track,
    lit: Vec<(Tile, Track)>,
    /// En el último dibujo quedaba algo a medias.
    pub(crate) moving: bool,
    /// Lo último que se vio, para que no desaparezca de golpe.
    light: Level,
    played: Playing,
    pub(crate) tiles: Roll,
    pub(crate) sound: Roll,
}

impl Stage {
    fn moves(&self, now: f64) -> bool {
        [self.lamp, self.song, self.turn].iter().chain(self.lit.iter().map(|l| &l.1)).any(|t| t.moves(now))
    }
}

impl Pen<'_> {
    /// Una barra que se arrastra. Lo que se pulsa es justo su ancho: así el puntero dice hasta dónde.
    fn bar(&mut self, r: RectF, d: Dial, level: Level) {
        let l = self.k.look;
        let track = RectF::new(r.x, r.y + r.h / 2.0 - 3.0, r.w, 6.0);
        self.s.rect(track, 3.0, l.text.faded(0.16));
        let color = if level.muted { l.dim } else { l.accent };
        let full = (track.w * level.at.clamp(0.0, 100.0) / 100.0 * self.k.scale).round() / self.k.scale;
        if full > 0.0 {
            self.s.rect(RectF { w: full, ..track }, 3.0, color);
        }
        self.s.rect(RectF::new(track.x + full - 8.0, track.y - 5.0, 16.0, 16.0), 8.0, color);
        self.s.area(r, Command::Dial(d));
        self.ring(RectF::new(r.x - 12.0, r.y + 2.0, r.w + 24.0, r.h - 4.0), 8.0, d);
    }

    /// El número de una barra.
    fn value(&mut self, r: RectF, level: Level) {
        let color = if level.muted { self.k.look.dim } else { self.k.look.text };
        self.text(r, format!("{:.0}", level.at), (13.0, 600), color, Align::Right);
    }
}

/// Un renglón de la página de sonido.
enum Row {
    Title(&'static str),
    /// No hay nada de eso.
    Empty(&'static str),
    Device(Device, Dial),
    Voice(usize),
    Mic,
}

impl Row {
    fn high(&self) -> f32 {
        match self {
            Row::Title(_) => 32.0,
            Row::Empty(_) => 36.0,
            Row::Device(..) => 42.0,
            Row::Voice(_) => 56.0,
            Row::Mic => 48.0,
        }
    }
}

impl Center {
    /// El panel y lo que mide.
    pub(crate) fn show(&mut self, k: &Kit) -> ((f32, f32), Scene) {
        let now = k.now;
        let buttons = self.buttons(now);
        self.pose(&buttons, k);
        let (lamp, song) = (self.stage.lamp.at(now), self.stage.song.at(now));
        let rows = buttons.len().div_ceil(2) as f32;
        let tiles = (rows * STEP - GAP).max(0.0);
        let below = if tiles > 0.0 { GAP } else { 0.0 };
        let fixed = SIDE + below + lamp * BAR + BAR + 6.0 + song * (SONG + GAP) + METERS + 8.0 + FOOT + GAP;
        let seen = tiles.min((k.room - fixed).max(LEAST));
        let turn = self.stage.turn.at(now).clamp(0.0, 1.0);
        let sound = self.page == Page::Sound;
        let rows = if sound || turn > 0.0 { self.sound_rows(now) } else { vec![] };
        let wanted = HEAD + rows.iter().map(Row::high).sum::<f32>() + 8.0 + FOOT + GAP;
        let more = (wanted.min(ROOMY).min(k.room) - fixed - seen).max(0.0);
        let h = (fixed + seen + more * turn).round();

        let mut p = Pen { s: k.look.frame(WIDE, h), k, focus: self.hand.on, spanish: self.spanish };
        // La que se va, primero y sin que se pueda pulsar. La que llega espera a que casi no se vea,
        // para que no se lean las dos a la vez.
        let here = if sound { turn } else { 1.0 - turn };
        for (page, seen_by) in [(!sound, 1.0 - 2.0 * here), (sound, ((here - 0.35) / 0.65).max(0.0))] {
            if seen_by <= 0.0 && page != sound {
                continue;
            }
            let (ops, hits) = p.mark();
            if page {
                self.sound_page(&mut p, &rows, h);
            } else {
                self.main_page(&mut p, &buttons, (tiles, seen));
            }
            if page != sound {
                p.s.hits.truncate(hits);
            }
            let dx = if page { 1.0 - turn } else { -turn } * SHIFT;
            if dx != 0.0 {
                let dx = (dx * k.scale).round() / k.scale;
                p.s.ops[ops..].iter_mut().for_each(|o| o.drift(dx, seen_by));
            }
        }
        self.hand.learn(&p.s);
        ((WIDE, h), p.s)
    }

    /// Lleva cada animación a donde toca.
    fn pose(&mut self, buttons: &[Button], k: &Kit) {
        let now = k.now;
        if let Some(l) = self.level(Dial::Light, now) {
            self.stage.light = l;
        }
        if let Some(p) = &self.known.playing {
            self.stage.played = p.clone();
        }
        let lamp = self.known.light.is_some();
        let (song, sound) = (self.known.playing.is_some(), self.page == Page::Sound);
        let s = &mut self.stage;
        let moves = k.moves && std::mem::replace(&mut s.begun, true);
        let long = |seconds: f32| if moves { seconds } else { 0.0 };
        let to = |on: bool| if on { 1.0 } else { 0.0 };
        s.lamp.go(to(lamp), now, long(GROW));
        s.song.go(to(song), now, long(GROW));
        s.turn.go(to(sound), now, long(TURN));
        s.lit.retain(|(t, _)| buttons.iter().any(|b| b.tile == *t));
        for b in buttons {
            match s.lit.iter_mut().find(|(t, _)| *t == b.tile) {
                Some((_, t)) => t.go(to(b.on), now, long(LIGHT)),
                None => s.lit.push((b.tile, Track::new(to(b.on)))),
            }
        }
        s.moving = s.moves(now);
    }

    fn main_page(&mut self, p: &mut Pen, buttons: &[Button], (long, seen): (f32, f32)) {
        let (k, now) = (p.k, p.k.now);
        let l = k.look;
        let mut y = SIDE;

        // Botones. En una pantalla baja no caben todos y se desplazan.
        let clip = RectF::new(SIDE - 4.0, y, INNER + 8.0, seen);
        let tight = seen < long;
        self.stage.tiles.fit(long, seen);
        if tight {
            p.s.list(Scroll { clip, by: self.stage.tiles.at(now, k.scale), long });
        }
        for (i, b) in buttons.iter().enumerate() {
            let alone = i % 2 == 0 && i + 1 == buttons.len();
            let x = SIDE + (i % 2) as f32 * (HALF + GAP);
            let r = RectF::new(x, y + (i / 2) as f32 * STEP, if alone { INNER } else { HALF }, TILE);
            let lit = self.stage.lit.iter().find(|(t, _)| *t == b.tile).map_or(0.0, |(_, t)| steps(t.at(now)));
            tile(p, b, r, lit);
        }
        if tight {
            p.s.end_list(l.text.faded(0.3));
        }
        y += seen + if seen > 0.0 { GAP } else { 0.0 };

        // Brillo y volumen.
        let lamp = self.stage.lamp.at(now).clamp(0.0, 1.0);
        if lamp > 0.0 {
            let from = p.mark();
            let r = RectF::new(SIDE, y, INNER, BAR);
            p.icon(RectF::new(r.x, r.y, 36.0, r.h), "brightness", 16.0, l.text);
            row(p, r, Dial::Light, self.stage.light);
            p.fade(from, lamp, self.known.light.is_some());
            y += BAR * lamp;
        }
        let r = RectF::new(SIDE, y, INNER, BAR);
        let level = self.own.volume;
        let b = RectF::new(r.x, r.y + 4.0, 36.0, 36.0);
        p.dial(b, 8.0, Dial::Mute);
        let off = level.is_none_or(|l| l.muted);
        p.icon(b, if off { "mute" } else { "volume" }, 16.0, l.text);
        match level {
            Some(level) => row(p, r, Dial::Volume, level),
            None => {
                let name = p.tr("Sin salida de sonido", "No sound output");
                p.text(RectF::new(r.x + 46.0, r.y, 200.0, r.h), name, (12.5, 400), l.dim, Align::Left);
            }
        }
        let more = RectF::new(r.right() - 28.0, r.y + 4.0, 28.0, 36.0);
        p.dial(more, 8.0, Dial::Mixer);
        p.icon(more, "forward", 11.0, l.dim);
        y += BAR + 6.0;

        // Lo que suena.
        let song = self.stage.song.at(now).clamp(0.0, 1.0);
        if song > 0.0 {
            let from = p.mark();
            self.song(p, RectF::new(SIDE, y, INNER, SONG));
            p.fade(from, song, self.known.playing.is_some());
            y += (SONG + GAP) * song;
        }

        // El equipo.
        let card = RectF::new(SIDE, y, INNER, METERS);
        p.s.rect(card, 10.0, l.card);
        p.dial(card, 10.0, Dial::Tasks);
        for (i, (name, value)) in [("CPU", self.own.cpu), ("RAM", Some(self.own.ram))].into_iter().enumerate() {
            let b = RectF::new(SIDE + i as f32 * (HALF + GAP) + 12.0, y, HALF - 24.0, METERS);
            p.text(RectF::new(b.x, b.y + 5.0, 60.0, 20.0), name, (12.0, 500), l.dim, Align::Left);
            let text = value.map_or("–".into(), |v| format!("{v:.0}%"));
            p.text(RectF::new(b.x + 60.0, b.y + 5.0, b.w - 60.0, 20.0), text, (12.0, 600), l.text, Align::Right);
            let bar = RectF::new(b.x, b.y + 32.0, b.w, 4.0);
            p.s.rect(bar, 2.0, l.text.faded(0.14));
            let full = (bar.w * value.unwrap_or(0.0) / 100.0).round().clamp(0.0, bar.w);
            p.s.rect(RectF { w: full, ..bar }, 2.0, l.accent);
        }
        y += METERS + 8.0;

        // Abajo del todo.
        let mut x = SIDE;
        if let Some(b) = self.own.battery {
            let text = format!("{b:.0}%");
            let w = k.letters.text(&text, &l.font(12.0, 500)).0.ceil();
            let r = RectF::new(x, y + 2.0, w + 40.0, 32.0);
            p.dial(r, 8.0, Dial::Battery);
            p.icon(RectF::new(r.x + 2.0, r.y, 28.0, r.h), "battery", 15.0, l.text);
            p.text(RectF::new(r.x + 32.0, r.y, w + 2.0, r.h), text, (12.0, 500), l.text, Align::Left);
            x = r.right() + 10.0;
        }
        let gear = RectF::new(SIDE + INNER - 36.0, y + 2.0, 36.0, 32.0);
        let own = format!("Tessera: {:.0} MB", self.own.own_mb);
        p.text(RectF::new(x + 4.0, y + 2.0, gear.x - x - 12.0, 32.0), own, (11.0, 400), l.dim, Align::Left);
        p.dial(gear, 8.0, Dial::Settings);
        p.icon(gear, "settings", 15.0, l.text);
    }

    /// La tarjeta de lo que suena.
    fn song(&self, p: &mut Pen, r: RectF) {
        let (l, on) = (p.k.look, &self.stage.played);
        p.s.rect(r, 10.0, l.card);
        let cover = RectF::new(r.x + 12.0, r.y + 12.0, COVER.0, COVER.0);
        match self.cover {
            Some(image) => p.s.ops.push(Op::Image { rect: cover, image, alpha: 1.0 }),
            None => {
                p.s.rect(cover, COVER.1, l.text.faded(0.08));
                p.icon(cover, "music", 20.0, l.dim);
            }
        }
        let (x, w) = (cover.right() + 12.0, r.right() - cover.right() - 24.0);
        p.text(RectF::new(x, r.y + 15.0, w, 20.0), on.title.clone(), (13.0, 600), l.text, Align::Left);
        p.text(RectF::new(x, r.y + 37.0, w, 18.0), on.artist.clone(), (12.0, 400), l.dim, Align::Left);
        let y = r.y + 66.0;
        let first = r.x + r.w / 2.0 - 66.0;
        let name = RectF::new(r.x + 12.0, y, first - r.x - 16.0, 36.0);
        p.text(name, on.name.clone(), (11.0, 400), l.dim, Align::Left);
        let play = if on.on { "pause" } else { "play" };
        let all = [
            ("previous", Media::Previous, on.previous),
            (play, Media::PlayPause, true),
            ("next", Media::Next, on.next),
        ];
        for (i, (icon, what, can)) in all.into_iter().enumerate() {
            let c = RectF::new(first + 44.0 * i as f32, y, 44.0, 36.0);
            if can {
                p.dial(c, 10.0, Dial::Media(what));
            }
            p.icon(c, icon, 16.0, if can { l.text } else { l.text.faded(0.3) });
        }
    }

    /// Los renglones de la página de sonido.
    fn sound_rows(&self, now: f64) -> Vec<Row> {
        let tr = |es, en| if self.spanish { es } else { en };
        let mut rows = vec![Row::Title(tr("Salida", "Output"))];
        let (outputs, inputs) = (self.outputs(now), self.inputs(now));
        if outputs.is_empty() {
            rows.push(Row::Empty(tr("No hay ninguna salida de sonido", "There is no sound output")));
        }
        rows.extend(outputs.into_iter().enumerate().map(|(i, d)| Row::Device(d, Dial::Output(i))));
        rows.push(Row::Title(tr("Programas", "Apps")));
        let voices = self.known.sound.voices.len();
        if voices == 0 {
            rows.push(Row::Empty(tr("Ningún programa usa el sonido", "No app is using sound")));
        }
        rows.extend((0..voices).map(Row::Voice));
        if !inputs.is_empty() {
            rows.push(Row::Title(tr("Micrófono", "Microphone")));
            rows.extend(inputs.into_iter().enumerate().map(|(i, d)| Row::Device(d, Dial::Input(i))));
            rows.extend(self.known.sound.mic.map(|_| Row::Mic));
        }
        rows
    }

    fn sound_page(&mut self, p: &mut Pen, rows: &[Row], h: f32) {
        let (k, now) = (p.k, p.k.now);
        let l = k.look;
        let back = RectF::new(SIDE - 6.0, 12.0, 36.0, 36.0);
        p.dial(back, 8.0, Dial::Back);
        p.icon(back, "back", 13.0, l.text);
        let title = p.tr("Sonido", "Sound");
        p.text(RectF::new(back.right() + 6.0, 12.0, 200.0, 36.0), title, (15.0, 600), l.text, Align::Left);

        let foot = h - FOOT - GAP;
        let clip = RectF::new(SIDE - 4.0, HEAD, INNER + 8.0, foot - HEAD - 8.0);
        let long = rows.iter().map(Row::high).sum();
        self.stage.sound.fit(long, clip.h);
        p.s.list(Scroll { clip, by: self.stage.sound.at(now, k.scale), long });
        let mut y = clip.y;
        for r in rows {
            self.sound_row(p, r, RectF::new(SIDE, y, INNER, r.high()));
            y += r.high();
        }
        p.s.end_list(l.text.faded(0.3));

        let more = RectF::new(SIDE, foot, INNER, FOOT);
        p.s.rect(more, 10.0, l.card);
        p.dial(more, 10.0, Dial::Sound);
        let text = p.tr("Más ajustes de sonido", "More sound settings");
        p.text(RectF::new(more.x + 14.0, more.y, more.w - 50.0, more.h), text, (12.5, 500), l.text, Align::Left);
        p.icon(RectF::new(more.right() - 32.0, more.y, 24.0, more.h), "settings", 13.0, l.dim);
    }

    fn sound_row(&self, p: &mut Pen, row: &Row, r: RectF) {
        let (l, now) = (p.k.look, p.k.now);
        let line = |x: f32, w: f32| RectF::new(r.x + x, r.y, w, r.h);
        match row {
            Row::Title(text) => {
                p.text(RectF::new(r.x + 4.0, r.y + 6.0, r.w, 20.0), *text, (12.0, 600), l.dim, Align::Left);
            }
            Row::Empty(text) => p.text(line(4.0, r.w - 8.0), *text, (12.5, 400), l.dim, Align::Left),
            Row::Device(d, dial) => {
                let b = RectF::new(r.x, r.y, r.w, r.h - 4.0);
                if d.chosen {
                    p.s.rect(b, 8.0, l.card);
                }
                p.dial(b, 8.0, *dial);
                let output = matches!(dial, Dial::Output(_));
                let icon = if output { "speakers" } else { "microphone" };
                p.icon(RectF::new(b.x + 4.0, b.y, 32.0, b.h), icon, 15.0, l.text);
                let ask = if output { Ask::Output(d.id.clone()) } else { Ask::Input(d.id.clone()) };
                let end = if self.refused(&ask, now) {
                    let text = p.tr("No se pudo", "Couldn't do it");
                    p.text(RectF::new(b.right() - 90.0, b.y, 80.0, b.h), text, (11.0, 400), l.danger, Align::Right);
                    96.0
                } else {
                    if d.chosen {
                        p.icon(RectF::new(b.right() - 32.0, b.y, 24.0, b.h), "check", 13.0, l.ink());
                    }
                    36.0
                };
                let name = RectF::new(b.x + 42.0, b.y, b.w - 42.0 - end, b.h);
                p.text(name, d.name.clone(), (12.5, 500), l.text, Align::Left);
            }
            Row::Voice(i) => {
                let Some(v) = self.known.sound.voices.get(*i) else { return };
                let level = self.level(Dial::Voice(*i), now).unwrap_or(v.level);
                let b = RectF::new(r.x, r.y + 8.0, 40.0, 40.0);
                p.dial(b, 8.0, Dial::Hush(*i));
                let (image, alpha) = (image_of(&v.path), if level.muted { 0.35 } else { 1.0 });
                match self.images.get(&image) {
                    _ if v.path.is_empty() => p.icon(b, "desktop", 18.0, l.text.faded(alpha)),
                    Some(true) => {
                        p.s.ops.push(Op::Image { rect: b.inset((b.w - ICON) / 2.0), image, alpha });
                    }
                    Some(false) => p.icon(b, "window", 18.0, l.text.faded(alpha)),
                    None => {}
                }
                let name = RectF::new(r.x + 52.0, r.y + 6.0, r.w - 56.0, 18.0);
                p.text(name, v.name.clone(), (12.0, 500), l.text, Align::Left);
                self.sound_bar(p, RectF::new(r.x, r.y + 22.0, r.w, 32.0), Dial::Voice(*i), level);
            }
            Row::Mic => {
                let level = self.level(Dial::Mic, now).unwrap_or_default();
                let b = RectF::new(r.x, r.y + 4.0, 40.0, 40.0);
                p.dial(b, 8.0, Dial::HushMic);
                p.icon(b, "microphone", 16.0, if level.muted { l.text.faded(0.35) } else { l.text });
                self.sound_bar(p, RectF::new(r.x, r.y + 8.0, r.w, 32.0), Dial::Mic, level);
            }
        }
    }

    /// La barra de un programa o del micrófono, con su número o con que está silenciado.
    fn sound_bar(&self, p: &mut Pen, r: RectF, d: Dial, level: Level) {
        p.bar(RectF::new(r.x + 52.0, r.y, r.w - 52.0 - 50.0, r.h), d, level);
        let end = RectF::new(r.right() - 38.0, r.y, 34.0, r.h);
        if level.muted {
            p.icon(RectF::new(end.right() - 20.0, end.y, 20.0, end.h), "mute", 13.0, p.k.look.dim);
        } else {
            p.value(end, level);
        }
    }
}

/// La barra y el número de una fila de la página principal.
fn row(p: &mut Pen, r: RectF, d: Dial, level: Level) {
    p.bar(RectF::new(r.x + 48.0, r.y, r.w - 48.0 - 78.0, r.h), d, level);
    p.value(RectF::new(r.right() - 66.0, r.y, 34.0, r.h), level);
}

/// Un botón: su icono, su nombre y, debajo, cómo está. A la derecha, si la tiene, la flecha de lo demás.
fn tile(p: &mut Pen, b: &Button, r: RectF, lit: f32) {
    let l = p.k.look;
    p.s.rect(r, 10.0, l.card.mix(l.accent.faded(0.28), lit));
    p.dial(r, 10.0, Dial::Tile(b.tile));
    p.icon(RectF::new(r.x + 8.0, r.y, 32.0, r.h), b.icon, 16.0, l.text.mix(l.ink(), lit));
    let w = r.w - 44.0 - if b.more { 28.0 } else { 6.0 };
    let line = |y: f32, h: f32| RectF::new(r.x + 44.0, r.y + y, w, h);
    if b.state.is_empty() {
        p.text(line(0.0, r.h), b.name.clone(), (12.5, 500), l.text, Align::Left);
    } else {
        p.text(line(8.0, 19.0), b.name.clone(), (12.5, 500), l.text, Align::Left);
        // Sobre el acento, el gris de siempre se lee mal.
        let color = if b.failed { l.danger } else { l.dim.mix(l.text, lit * 0.5) };
        p.text(line(27.0, 16.0), b.state.clone(), (11.0, 400), color, Align::Left);
    }
    if b.more {
        let m = RectF::new(r.right() - 28.0, r.y, 28.0, r.h);
        p.dial(m, 10.0, Dial::More(b.tile));
        p.icon(m, "forward", 9.0, l.dim);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::center::tests::{full, loaded, noisy};
    use crate::center::*;
    use crate::command::{Command, Media};
    use crate::geom::Dir;
    use crate::panels::tests::{Desk, Mono, dials, inside, paints, place, says, texts, tidy, within};
    use crate::panels::{Board, glyph};
    use crate::reach::Key;

    fn draw_in(c: &mut Center, room: f32, now: f64) -> ((f32, f32), Scene) {
        let look = paints();
        c.draw(&Kit { look: &look, letters: &Mono, room, scale: 1.0, now, moves: false })
    }

    fn draw(c: &mut Center) -> ((f32, f32), Scene) {
        draw_in(c, 900.0, 0.0)
    }

    /// Con de todo: brillo, sonido, algo que suena y batería.
    fn whole() -> Center {
        let mut c = loaded();
        c.own.battery = Some(85.0);
        c.own.cpu = Some(12.0);
        c.own.ram = 40.0;
        c.own.own_mb = 4.0;
        c.hear(Tell::Playing(Some(song())), 0.0);
        c
    }

    fn with(tiles: &[Tile]) -> Center {
        let mut c = full();
        c.tiles = tiles.into();
        c
    }

    pub fn song() -> Playing {
        Playing {
            title: "Una canción".into(),
            artist: "Alguien".into(),
            name: "Música".into(),
            on: true,
            next: true,
            previous: true,
        }
    }

    #[test]
    fn el_icono_de_un_programa_sale_cuando_se_tiene() {
        let mut c = whole();
        let mut s = noisy();
        for (v, path) in s.voices.iter_mut().zip([r"C:\Uno.exe", r"C:\Dos.exe", ""]) {
            v.path = path.into();
        }
        c.hear(Tell::Sound(s), 0.0);
        c.click(Dial::Mixer, 0.0);
        let mut d = Desk::new(c);
        d.draw();
        let icons = |d: &Desk<Center>| {
            let is = |o: &Op| if let Op::Image { image, rect, .. } = o { Some((*image, *rect)) } else { None };
            d.s.ops.iter().filter_map(is).filter(|i| Some(i.0) != d.c.cover).collect::<Vec<_>>()
        };
        assert_eq!(icons(&d), []);
        // Mientras se busca no hay nada: poner otra cosa se vería un instante.
        let window = |d: &Desk<Center>, i| {
            let b = place(&d.s, Dial::Hush(i));
            let is = |o: &Op| matches!(o, Op::Text { rect, text, .. } if *text == glyph("window") && within(rect, &b));
            d.s.ops.iter().any(is)
        };
        assert!(!window(&d, 0) && !window(&d, 1));
        d.c.images.extend([(image_of(r"c:\dos.exe"), true), (image_of(r"c:\uno.exe"), false)]);
        d.draw();
        assert!(window(&d, 0) && !window(&d, 1), "el que no tiene, con uno cualquiera");
        let one = icons(&d);
        assert_eq!((one.len(), one[0].0), (1, image_of(r"C:\Dos.exe")));
        let (at, b) = (one[0].1, place(&d.s, Dial::Hush(1)));
        assert_eq!((at.w, at.h, at.inset(-8.0)), (24.0, 24.0, b), "en el centro del suyo");
    }

    #[test]
    fn un_clic_empieza_y_acaba_en_lo_mismo() {
        let mut d = Desk::new(whole());
        let at = |d: &Desk<Center>, on| {
            let r = place(&d.s, on);
            (r.x + 5.0, r.y + r.h / 2.0)
        };
        let dark = at(&d, Dial::Tile(Tile::Dark));
        let tiling = at(&d, Dial::Tile(Tile::Tiling));
        let does = [Do::Run(Command::DarkMode)];
        // Al bajar el botón aún no pasa nada.
        d.down(dark);
        assert_eq!(d.up(dark), does);
        // Al soltarlo en otro sitio, fuera o sin haberlo pulsado, tampoco.
        for (from, to) in [(dark, tiling), (dark, (-50.0, 9.0)), (dark, (2.0, 2.0)), ((2.0, 2.0), dark)] {
            d.down(from);
            assert_eq!(d.up(to), [], "{from:?} {to:?}");
            assert_eq!(d.up(dark), []);
        }
        // Se puede salir y volver.
        d.down(dark);
        d.c.drag(&d.s, tiling, d.now);
        assert_eq!(d.up(dark), does);
        // Si Windows se lleva el ratón a medias, no es un clic.
        d.down(dark);
        d.c.lost(d.now);
        assert_eq!(d.up(dark), []);
        // Arrastrar una barra tampoco, aunque se suelte donde se cogió.
        let volume = at(&d, Dial::Volume);
        d.down(volume);
        assert!(d.c.held());
        assert_eq!((d.up(volume), d.c.held()), (vec![], false));
        d.down(volume);
        d.c.lost(d.now);
        assert!(!d.c.held());
    }

    #[test]
    fn si_lo_que_se_pulsa_cambia_de_sitio_no_se_hace_con_otro() {
        let mut d = Desk::new(whole());
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        let r = place(&d.s, Dial::Hush(1));
        let at = (r.x + 5.0, r.y + 5.0);
        d.down(at);
        // El de encima deja de sonar: en ese sitio está ahora el siguiente.
        let mut s = noisy();
        s.voices.remove(0);
        d.c.hear(Tell::Sound(s), d.now);
        d.draw();
        assert_eq!(place(&d.s, Dial::Hush(1)), r);
        assert_eq!(d.up(at), []);
        d.down(at);
        assert_eq!(d.up(at), [Do::Ask(Ask::Hush(Who::Voice("tres".into()), true))]);
    }

    #[test]
    fn la_marca_se_va_al_mover_el_raton_de_verdad() {
        let mut d = Desk::new(whole());
        // Donde estaba al abrirse el panel no es moverlo, ni lo son los avisos que manda Windows cuando
        // cambia lo que hay debajo.
        assert!(!d.c.moved((5, 5)));
        d.key(Key::Next);
        assert!(!d.c.moved((5, 5)) && d.c.hand.on.is_some());
        assert!(d.c.moved((6, 5)) && d.c.hand.on.is_none());
        assert!(!d.c.moved((7, 5)), "ya no había");
        d.key(Key::Next);
        assert!(!d.c.moved((7, 5)) && d.c.moved((7, 4)));
        // Al pulsar también.
        d.key(Key::Next);
        d.down((2.0, 2.0));
        assert_eq!(d.c.hand.on, None);
    }

    #[test]
    fn la_pagina_principal_ensena_todo() {
        let mut c = whole();
        let (size, s) = draw(&mut c);
        tidy(size, &s);
        for text in ["Casa", "Conectada", "Modo oscuro", "Equilibrado", "Cuadrícula", "Una canción", "Alguien"] {
            assert!(says(&s, text), "{text}");
        }
        for text in ["60", "40", "12%", "40%", "85%", "Tessera: 4 MB", "Música"] {
            assert!(says(&s, text), "{text}");
        }
        let has = dials(&s);
        for t in Tile::ALL {
            assert!(has.contains(&Dial::Tile(t)), "{t:?}");
        }
        for d in [
            Dial::More(Tile::Energy),
            Dial::Light,
            Dial::Mute,
            Dial::Volume,
            Dial::Mixer,
            Dial::Media(Media::Previous),
            Dial::Media(Media::PlayPause),
            Dial::Media(Media::Next),
            Dial::Tasks,
            Dial::Battery,
            Dial::Settings,
        ] {
            assert!(has.contains(&d), "{d:?}");
        }
        assert!(!has.contains(&Dial::More(Tile::Dark)), "no tiene nada más");
        assert!(!has.contains(&Dial::Voice(0)) && !has.contains(&Dial::Back));
    }

    #[test]
    fn cada_cosa_lleva_su_dibujo_y_su_nombre() {
        let mut c = whole();
        let shows = |s: &Scene, what: &str, on: Dial| {
            let r = place(s, on);
            assert!(texts(s).iter().any(|t| t.0 == what && within(&t.1, &r)), "«{what}» en {on:?}");
        };
        let (_, s) = draw(&mut c);
        for b in c.buttons(0.0) {
            shows(&s, &glyph(b.icon), Dial::Tile(b.tile));
            shows(&s, &b.name, Dial::Tile(b.tile));
            if !b.state.is_empty() {
                shows(&s, &b.state, Dial::Tile(b.tile));
            }
            if b.more {
                shows(&s, &glyph("forward"), Dial::More(b.tile));
            }
        }
        for (icon, d) in [
            ("volume", Dial::Mute),
            ("forward", Dial::Mixer),
            ("previous", Dial::Media(Media::Previous)),
            ("next", Dial::Media(Media::Next)),
            ("battery", Dial::Battery),
            ("settings", Dial::Settings),
        ] {
            shows(&s, &glyph(icon), d);
        }
        assert!(says(&s, &glyph("brightness")) && says(&s, &glyph("music")));
        c.click(Dial::Mixer, 0.0);
        c.hear(Tell::Failed(Ask::Output("b".into())), 0.0);
        let (_, s) = draw(&mut c);
        for text in ["Salida", "Programas", "Micrófono"] {
            assert!(says(&s, text), "{text}");
        }
        for (what, d) in [
            (glyph("back"), Dial::Back),
            (glyph("speakers"), Dial::Output(1)),
            ("No se pudo".into(), Dial::Output(1)),
            (glyph("microphone"), Dial::Input(0)),
            (glyph("microphone"), Dial::HushMic),
            ("Más ajustes de sonido".into(), Dial::Sound),
            (glyph("settings"), Dial::Sound),
        ] {
            shows(&s, &what, d);
        }
        // Lo elegido, y lo que se pulsa abajo, van sobre una tarjeta.
        let card = |d: Dial| {
            let r = place(&s, d);
            s.ops.iter().any(|o| matches!(o, Op::Rect { rect, color, .. } if *rect == r && *color == paints().card))
        };
        assert!(card(Dial::Output(0)) && !card(Dial::Output(1)) && card(Dial::Sound));
    }

    #[test]
    fn lo_que_no_hay_no_ocupa_sitio() {
        let high = |c: &mut Center| draw(c).0.1;
        let mut c = whole();
        let all = high(&mut c);
        c.hear(Tell::Playing(None), 0.0);
        let (size, s) = draw(&mut c);
        assert!(size.1 < all && !dials(&s).contains(&Dial::Media(Media::Next)));
        tidy(size, &s);
        c.hear(Tell::Light(None), 0.0);
        let (next, s) = draw(&mut c);
        assert!(next.1 < size.1 && !dials(&s).contains(&Dial::Light));
        c.own.battery = None;
        let (last, s) = draw(&mut c);
        assert!(last == next && !dials(&s).contains(&Dial::Battery));
        tidy(last, &s);
        // Sin saber nada, con lo de serie, tampoco se rompe.
        let mut c = Center::new(false, Tile::USUAL.into());
        let (size, s) = draw(&mut c);
        tidy(size, &s);
        assert!(says(&s, "Dark mode") && says(&s, "–"));
    }

    #[test]
    fn los_botones_van_de_dos_en_dos() {
        let mut c = with(&Tile::USUAL);
        let (size, s) = draw(&mut c);
        let at: Vec<RectF> = Tile::USUAL.map(|t| place(&s, Dial::Tile(t))).to_vec();
        for (i, r) in at.iter().enumerate() {
            assert_eq!((r.w, r.h), (at[0].w, at[0].h));
            assert_eq!(r.x, at[i % 2].x);
            assert_eq!(r.y, at[0].y + (i / 2) as f32 * 62.0);
        }
        assert!((at[0].x - (size.0 - at[1].right())).abs() < 0.1, "centrados");
        // Si son impares, el último va de lado a lado.
        c.tiles.pop();
        let (_, s) = draw(&mut c);
        let last = place(&s, Dial::Tile(Tile::Capture));
        assert_eq!((last.x, last.right()), (at[0].x, at[1].right()));
        // Sin ninguno, el resto sube.
        c.tiles.clear();
        let (empty, s) = draw(&mut c);
        assert!(empty.1 < size.1 - 3.0 * 62.0);
        tidy(empty, &s);
    }

    #[test]
    fn en_una_pantalla_baja_se_desplazan_los_botones() {
        for room in [450.0, 500.0, 600.0, 700.0] {
            let mut c = whole();
            let (size, s) = draw_in(&mut c, room, 0.0);
            assert!(size.1 <= room, "{room}: {size:?}");
            inside(size, &s);
            // Lo de abajo se ve siempre, y los botones, por partes.
            for d in [Dial::Volume, Dial::Settings, Dial::Tasks] {
                let h = s.hits.iter().find(|h| h.command == Command::Dial(d)).unwrap();
                assert!(h.within.is_none(), "{d:?}");
            }
            let list = s.hits.iter().find(|h| h.command == Command::Dial(Dial::Tile(Tile::Dark))).unwrap();
            let list = list.within.expect("una lista");
            assert!(list.long > list.clip.h && list.clip.h >= 100.0);
        }
        // Con sitio no hay lista.
        let (_, s) = draw_in(&mut whole(), 2000.0, 0.0);
        assert!(s.hits.iter().all(|h| h.within.is_none()));
    }

    #[test]
    fn lo_encendido_se_distingue() {
        let mut c = with(&[Tile::Dark, Tile::Night]);
        let card = |s: &Scene, t| {
            let at = place(s, Dial::Tile(t));
            let is_it =
                |o: &Op| if let Op::Rect { rect, color, .. } = o { (*rect == at).then_some(*color) } else { None };
            s.ops.iter().find_map(is_it).unwrap()
        };
        let (_, s) = draw(&mut c);
        assert_ne!(card(&s, Tile::Dark), card(&s, Tile::Night));
        assert_eq!(card(&s, Tile::Night), paints().card);
        c.click(Dial::Tile(Tile::Night), 0.0);
        let (_, s) = draw(&mut c);
        assert_eq!(card(&s, Tile::Dark), card(&s, Tile::Night));
    }

    #[test]
    fn la_pagina_de_sonido_tiene_el_mismo_tamano() {
        let mut c = whole();
        let main = draw(&mut c).0;
        c.click(Dial::Mixer, 0.0);
        let (size, s) = draw(&mut c);
        assert_eq!(size, main);
        inside(size, &s);
        let has = dials(&s);
        for d in [
            Dial::Back,
            Dial::Output(0),
            Dial::Output(1),
            Dial::Voice(0),
            Dial::Hush(2),
            Dial::Input(1),
            Dial::Mic,
            Dial::HushMic,
            Dial::Sound,
        ] {
            assert!(has.contains(&d), "{d:?}");
        }
        assert!(!has.contains(&Dial::Volume) && !has.contains(&Dial::Tile(Tile::Dark)));
        for text in ["Sonido", "Equipo a", "Equipo n", "Programa dos", "50", "80"] {
            assert!(says(&s, text), "{text}");
        }
        // Lo elegido lleva su marca.
        let ticks = |s: &Scene| texts(s).into_iter().filter(|t| t.0 == glyph("check")).map(|t| t.1).collect::<Vec<_>>();
        let marks = ticks(&s);
        assert_eq!(marks.len(), 2);
        assert!(within(&marks[0], &place(&s, Dial::Output(0))) && within(&marks[1], &place(&s, Dial::Input(0))));
        // Sin nada, lo dice.
        c.hear(Tell::Sound(Sound::default()), 0.0);
        let (size, s) = draw(&mut c);
        tidy(size, &s);
        assert!(says(&s, "No hay ninguna salida de sonido") && says(&s, "Ningún programa usa el sonido"));
        // Con muchos, se desplaza.
        let mut many = noisy();
        many.voices =
            (0..30).map(|i| Voice { key: i.to_string(), name: format!("P{i}"), ..Default::default() }).collect();
        c.hear(Tell::Sound(many), 0.0);
        let (size, s) = draw(&mut c);
        assert_eq!(size, main);
        inside(size, &s);
        assert!(s.hits.iter().find(|h| h.command == Command::Dial(Dial::Voice(29))).unwrap().seen().is_none());
    }

    #[test]
    fn las_barras_llegan_hasta_donde_dicen() {
        let fill = |s: &Scene, d: Dial| {
            let at = place(s, d);
            let bar = |o: &Op| match o {
                Op::Rect { rect, color, .. } if *color == paints().accent && rect.h < 8.0 && rect.meets(&at) => {
                    Some((rect.x, rect.w))
                }
                _ => None,
            };
            let (x, w) = s.ops.iter().find_map(bar).unwrap_or((at.x, 0.0));
            assert_eq!(x, at.x, "lo que se pulsa es justo la barra");
            // Todo va centrado a lo alto, y la bola, en la punta.
            let middle = |r: &RectF| (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let round = |o: &Op| match o {
                Op::Rect { rect, radius, .. } if *radius == 8.0 && rect.w == 16.0 && rect.h == 16.0 => {
                    Some(middle(rect))
                }
                _ => None,
            };
            let ball = s.ops.iter().filter_map(round).find(|b| b.1 == middle(&at).1).unwrap();
            assert!((ball.0 - x - w).abs() < 0.01, "{ball:?} {x} {w}");
            assert!(s.ops.iter().any(|o| matches!(o, Op::Rect { rect, .. }
                if rect.h == 6.0 && middle(rect) == middle(&at) && rect.w == at.w)));
            w / at.w * 100.0
        };
        let mut c = whole();
        for level in [0.0, 1.0, 25.0, 60.0, 100.0] {
            c.own.volume = Some(Level { at: level, muted: false });
            c.hear(Tell::Light(Some(100.0 - level)), 0.0);
            let (_, s) = draw(&mut c);
            assert!((fill(&s, Dial::Volume) - level).abs() < 0.6, "{level}");
            assert!((fill(&s, Dial::Light) - 100.0 + level).abs() < 0.6, "{level}");
        }
        c.click(Dial::Mixer, 0.0);
        let (_, s) = draw(&mut c);
        assert!((fill(&s, Dial::Voice(1)) - 50.0).abs() < 0.6 && (fill(&s, Dial::Mic) - 80.0).abs() < 0.6);
    }

    #[test]
    fn lo_silenciado_se_ve() {
        let mut c = whole();
        assert!(!says(&draw(&mut c).1, &glyph("mute")));
        c.own.volume = Some(Level { at: 40.0, muted: true });
        assert!(says(&draw(&mut c).1, &glyph("mute")));
        c.click(Dial::Mixer, 0.0);
        assert!(!says(&draw(&mut c).1, &glyph("mute")));
        c.click(Dial::Hush(1), 0.0);
        let (_, s) = draw(&mut c);
        let mute = texts(&s).into_iter().find(|t| t.0 == glyph("mute")).unwrap().1;
        let row = place(&s, Dial::Voice(1));
        assert!(mute.y < row.bottom() && mute.bottom() > row.y, "en su renglón");
    }

    #[test]
    fn lo_que_suena_solo_ofrece_lo_que_se_puede() {
        let mut c = whole();
        let media = |c: &mut Center| {
            let s = draw(c).1;
            let is = |d: &Dial| matches!(d, Dial::Media(_));
            (dials(&s).into_iter().filter(is).count(), says(&s, &glyph("pause")), says(&s, &glyph("play")))
        };
        assert_eq!(media(&mut c), (3, true, false));
        c.hear(Tell::Playing(Some(Playing { on: false, next: false, previous: false, ..song() })), 0.0);
        assert_eq!(media(&mut c), (1, false, true));
        // Un título larguísimo no se sale.
        let long = "Una canción con un nombre que no se acaba nunca ".repeat(9);
        c.hear(Tell::Playing(Some(Playing { title: long.clone(), artist: long, ..song() })), 0.0);
        let (size, s) = draw(&mut c);
        tidy(size, &s);
    }

    // ------------------------------------------------------------------ teclado

    #[test]
    fn el_tabulador_pasa_por_todo() {
        let mut d = Desk::new(whole());
        assert_eq!((d.c.hand.on, d.ring()), (None, None));
        let all = dials(&d.s);
        let mut been = vec![];
        for _ in &all {
            assert_eq!(d.key(Key::Next), []);
            let on = d.c.hand.on.unwrap();
            assert!(d.ring().is_some(), "{on:?}");
            been.push(on);
        }
        assert_eq!(been, all);
        d.key(Key::Next);
        assert_eq!(d.c.hand.on, Some(all[0]));
        d.key(Key::Previous);
        assert_eq!(d.c.hand.on, all.last().copied());
        // Con el ratón deja de verse, y la próxima tecla empieza otra vez.
        assert!(d.c.hand.leave() && !d.c.hand.leave());
        d.draw();
        assert_eq!(d.ring(), None);
        d.key(Key::Previous);
        assert_eq!(d.c.hand.on, all.last().copied());
    }

    #[test]
    fn las_flechas_van_a_lo_que_hay_al_lado() {
        let mut d = Desk::new(whole());
        let mut go = |keys: &[Key]| {
            keys.iter().for_each(|k| assert_eq!(d.key(*k), []));
            d.c.hand.on.unwrap()
        };
        let (up, down, right) = (Key::Go(Dir::Up), Key::Go(Dir::Down), Key::Go(Dir::Right));
        assert_eq!(go(&[down]), Dial::Tile(Tile::Network), "la primera tecla marca lo primero");
        assert_eq!(go(&[right]), Dial::More(Tile::Network));
        assert_eq!(go(&[right]), Dial::Tile(Tile::Wifi));
        assert_eq!(go(&[down]), Dial::Tile(Tile::Airplane));
        assert_eq!(go(&[Key::End]), Dial::Settings);
        assert_eq!(go(&[up]), Dial::Tasks);
        assert_eq!(go(&[Key::Home]), Dial::Tile(Tile::Network));
        assert_eq!(go(&[up]), Dial::Tile(Tile::Network), "más arriba no hay nada");
    }

    #[test]
    fn con_el_teclado_se_pulsa_y_se_abren_los_menus() {
        let mut d = Desk::new(whole());
        assert_eq!(d.key(Key::Act), [], "sin nada marcado, marca lo primero");
        assert_eq!(d.c.hand.on, Some(Dial::Tile(Tile::Network)));
        d.c.hand.on = Some(Dial::Tile(Tile::Dark));
        assert_eq!(d.key(Key::Act), [Do::Run(Command::DarkMode)]);
        assert_eq!(d.key(Key::More), [Do::Menu(Dial::Tile(Tile::Dark))]);
        assert_eq!(d.c.hand.on, Some(Dial::Tile(Tile::Dark)));
        assert_eq!(d.key(Key::Escape), [Do::Close]);
        assert_eq!(d.key(Key::Back), []);
    }

    #[test]
    fn en_una_barra_las_flechas_cambian_el_valor() {
        let mut d = Desk::new(whole());
        let (left, right) = (Key::Go(Dir::Left), Key::Go(Dir::Right));
        d.c.hand.on = Some(Dial::Volume);
        d.c.own.volume = Some(Level { at: 40.4, muted: false });
        assert_eq!(d.key(right), [Do::Volume(42.0)]);
        assert_eq!(d.key(left), [Do::Volume(40.0)]);
        assert_eq!(d.key(Key::PageUp), [Do::Volume(50.0)]);
        assert_eq!(d.key(Key::PageDown), [Do::Volume(40.0)]);
        assert_eq!(d.key(Key::End), [Do::Volume(100.0)]);
        assert_eq!(d.key(right), []);
        assert_eq!(d.key(Key::Home), [Do::Volume(0.0)]);
        assert_eq!(d.c.hand.on, Some(Dial::Volume));
        d.key(Key::Go(Dir::Up));
        assert_eq!(d.c.hand.on, Some(Dial::Light));
        assert_eq!(d.key(left), [Do::Ask(Ask::Light(55.0))]);
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        d.c.hand.on = Some(Dial::Voice(1));
        assert_eq!(d.key(right), [Do::Ask(Ask::Level(Who::Voice("dos".into()), 52.0))]);
        d.c.hand.on = Some(Dial::Mic);
        assert_eq!(d.key(Key::PageDown), [Do::Ask(Ask::Level(Who::Mic, 70.0))]);
    }

    #[test]
    fn a_la_pagina_de_sonido_se_va_y_se_vuelve_con_el_teclado() {
        for back in [Key::Escape, Key::Back, Key::Act] {
            let mut d = Desk::new(whole());
            d.c.hand.on = Some(Dial::Mixer);
            assert_eq!(d.key(Key::Act), []);
            assert_eq!((d.c.page(), d.c.hand.on), (Page::Sound, Some(Dial::Back)));
            assert_eq!(d.key(back), [], "{back:?}");
            assert_eq!((d.c.page(), d.c.hand.on), (Page::Main, Some(Dial::Mixer)));
        }
        // Con el ratón no se marca nada.
        let mut d = Desk::new(whole());
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        assert_eq!((d.c.hand.on, d.ring()), (None, None));
        assert_eq!(d.key(Key::Escape), []);
        assert_eq!(d.c.page(), Page::Main);
    }

    #[test]
    fn lo_que_marca_el_teclado_siempre_se_ve() {
        for (room, page) in [(450.0, Page::Main), (450.0, Page::Sound), (900.0, Page::Sound)] {
            for moves in [false, true] {
                let mut d = Desk::new(whole());
                (d.room, d.moves) = (room, moves);
                d.draw();
                if page == Page::Sound {
                    d.c.click(Dial::Mixer, d.now);
                    d.draw();
                    d.wait(1.0);
                    d.draw();
                }
                let n = dials(&d.s).len();
                for key in [Key::Next, Key::Previous] {
                    for _ in 0..n + 3 {
                        d.key(key);
                        d.wait(1.0);
                        let on = d.c.hand.on.unwrap();
                        let (r, seen) = (place(&d.s, on), d.seen(on).unwrap_or_else(|| panic!("{room} {on:?}")));
                        assert_eq!((r.w, r.h), (seen.w, seen.h), "{room} {on:?}: entero");
                    }
                }
            }
        }
        // Lo primero se ve con su título.
        let mut d = Desk::new(whole());
        d.room = 450.0;
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        d.key(Key::End);
        d.key(Key::Previous);
        assert!(d.roll().is_some_and(|r| r.0 > 100.0));
        d.c.hand.on = Some(Dial::Output(1));
        d.key(Key::Go(Dir::Up));
        assert_eq!((d.c.hand.on, d.roll()), (Some(Dial::Output(0)), Some((0.0, false))));
    }

    #[test]
    fn la_marca_sigue_a_su_programa_aunque_cambie_la_lista() {
        let mut d = Desk::new(whole());
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        let mut s = noisy();
        s.voices.remove(0);
        s.outputs.insert(0, Device { id: "z".into(), name: "Z".into(), chosen: false });
        s.inputs.remove(0);
        for (was, is) in [
            (Dial::Voice(2), Some(Dial::Voice(1))),
            (Dial::Hush(1), Some(Dial::Hush(0))),
            (Dial::Voice(0), None),
            (Dial::Output(1), Some(Dial::Output(2))),
            (Dial::Input(1), Some(Dial::Input(0))),
            (Dial::Input(0), None),
            (Dial::Back, Some(Dial::Back)),
        ] {
            d.c.hear(Tell::Sound(noisy()), d.now);
            d.c.hand.on = Some(was);
            d.c.hear(Tell::Sound(s.clone()), d.now);
            assert_eq!(d.c.hand.on, is, "{was:?}");
        }
        // Si lo marcado ya no está, se empieza por lo primero.
        d.draw();
        d.c.hand.on = Some(Dial::Mic);
        d.c.hear(Tell::Sound(Sound::default()), d.now);
        d.draw();
        d.key(Key::Next);
        assert_eq!(d.c.hand.on, Some(Dial::Back));
    }

    // ------------------------------------------------------------ ratón y rueda

    #[test]
    fn la_rueda_cambia_el_volumen_o_el_brillo() {
        let mut d = Desk::new(whole());
        assert_eq!(d.wheel(1.0, Dial::Settings), [Do::Volume(42.0)]);
        assert_eq!(d.wheel(-2.0, Dial::Tile(Tile::Dark)), [Do::Volume(38.0)]);
        assert_eq!(d.wheel(-1.0, Dial::Light), [Do::Ask(Ask::Light(55.0))]);
        // Un panel táctil manda trozos pequeños.
        assert_eq!(d.wheel(0.25, Dial::Mute), [Do::Volume(38.5)]);
        assert_eq!(d.wheel(-99.0, Dial::Volume), [Do::Volume(0.0)]);
        assert_eq!(d.wheel(-1.0, Dial::Volume), []);
        d.c.own.volume = None;
        assert_eq!(d.wheel(1.0, Dial::Settings), []);
    }

    #[test]
    fn la_rueda_desplaza_lo_que_no_cabe() {
        let mut d = Desk::new(whole());
        d.room = 450.0;
        d.draw();
        // Sobre los botones, los mueve; sobre el volumen, no.
        assert_eq!(d.wheel(-1.0, Dial::Tile(Tile::Network)), []);
        assert_eq!(d.roll(), Some((102.0, false)));
        assert_eq!(d.roll(), None, "ya está dicho");
        assert_eq!(d.wheel(-1.0, Dial::Volume), [Do::Volume(38.0)]);
        // Donde entre dos botones no hay nada tampoco cambia el volumen.
        d.draw();
        let list = d.s.hits.iter().find_map(|h| h.within).unwrap().clip;
        assert_eq!(d.c.wheel(1.0, 3.0, &d.s, (list.x + 1.0, list.y + 1.0), d.now, false), []);
        assert_eq!(d.roll(), Some((0.0, false)));
        // En la página de sonido, siempre la lista, y no lo que haya debajo del puntero.
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        assert_eq!(d.wheel(-1.0, Dial::Voice(0)), []);
        assert_eq!(d.c.level(Dial::Voice(0), d.now).unwrap().at, 100.0);
        d.moves = true;
        assert_eq!(d.wheel(-1.0, Dial::Back), []);
        d.wait(0.05);
        let some = d.roll().unwrap();
        assert!(some.1 && some.0 > 102.0, "{some:?}");
    }

    #[test]
    fn se_arrastran_las_barras_y_la_marca_de_la_lista() {
        let mut d = Desk::new(whole());
        let middle = |r: RectF, along: f32| (r.x + r.w * along, r.y + r.h / 2.0);
        let r = place(&d.s, Dial::Volume);
        assert!(d.c.grab(&d.s, middle(r, 0.25), d.now, false));
        assert_eq!(d.c.step(d.now), [Do::Volume(25.0)]);
        // Se puede salir de la barra sin soltarla.
        d.c.drag(&d.s, (r.x + r.w * 0.5, 0.0), d.now);
        assert_eq!(d.c.step(d.now), [Do::Volume(50.0)]);
        d.c.release(d.now);
        d.c.drag(&d.s, (r.x, 0.0), d.now);
        assert_eq!(d.c.step(d.now), []);
        for on in [Dial::Mute, Dial::Tile(Tile::Dark)] {
            assert!(!d.c.grab(&d.s, middle(place(&d.s, on), 0.5), d.now, false), "{on:?}");
        }
        assert!(!d.c.grab(&d.s, (1.0, 1.0), d.now, false));
        // La marca de la lista.
        d.c.click(Dial::Mixer, d.now);
        d.room = 450.0;
        d.draw();
        let bar = d.s.hits.iter().find(|h| h.command == Command::Scrollbar).unwrap().rect;
        assert!(d.c.grab(&d.s, (bar.x + 2.0, bar.bottom() - 1.0), d.now, false));
        let most = d.c.stage.sound.most();
        assert_eq!(d.roll(), Some((most.round(), false)));
        d.c.drag(&d.s, (0.0, bar.y), d.now);
        assert_eq!(d.roll(), Some((0.0, false)));
        d.c.release(d.now);
        d.c.drag(&d.s, (0.0, bar.bottom()), d.now);
        assert_eq!(d.roll(), None);
    }

    // -------------------------------------------------------------- animaciones

    #[test]
    fn los_cambios_se_ven_poco_a_poco() {
        let mut d = Desk::new(with(&[Tile::Dark, Tile::Night]));
        let red = |d: &Desk<Center>| {
            let at = place(&d.s, Dial::Tile(Tile::Night));
            let is =
                |o: &Op| if let Op::Rect { rect, color, .. } = o { (*rect == at).then_some(color.r) } else { None };
            d.s.ops.iter().find_map(is).unwrap()
        };
        d.moves = true;
        d.draw();
        assert!(!d.c.stirs(), "lo primero sale en su sitio");
        let off = red(&d);
        d.c.click(Dial::Tile(Tile::Night), d.now);
        d.draw();
        assert!(d.c.stirs());
        d.wait(f64::from(LIGHT) / 6.0);
        d.draw();
        let half = red(&d);
        d.wait(1.0);
        d.draw();
        assert!(!d.c.stirs());
        let on = red(&d);
        assert!(off < half && half < on, "{off} {half} {on}");
        // Sin animaciones, de golpe.
        d.moves = false;
        d.c.click(Dial::Tile(Tile::Night), d.now);
        d.draw();
        assert!(!d.c.stirs() && red(&d) == off);
    }

    #[test]
    fn lo_que_aparece_y_se_va_empuja_a_lo_demas_sin_saltos() {
        let gone = |c: &mut Center| {
            c.hear(Tell::Playing(None), 0.0);
            c.hear(Tell::Light(None), 0.0);
        };
        let back = |c: &mut Center| {
            c.hear(Tell::Playing(Some(song())), 0.0);
            c.hear(Tell::Light(Some(60.0)), 0.0);
        };
        let mut d = Desk::new(whole());
        d.moves = true;
        let tall = d.draw().1;
        for (change, grows) in [(&gone as &dyn Fn(&mut Center), false), (&back, true)] {
            let start = d.draw().1;
            change(&mut d.c);
            let mut last = d.draw().1;
            assert_eq!(last, start, "empieza donde estaba");
            let (mut steps, mut seen) = (0, 0);
            while d.c.stirs() {
                d.wait(0.01);
                let size = d.draw();
                assert!(if grows { size.1 >= last } else { size.1 <= last });
                assert!((size.1 - last).abs() < 60.0, "un salto de {last} a {}", size.1);
                inside(size, &d.s);
                assert!(grows || !dials(&d.s).contains(&Dial::Light), "lo que se va no se puede pulsar");
                (last, steps, seen) = (size.1, steps + 1, seen + usize::from(says(&d.s, "Una canción")));
            }
            assert!(seen > 2 && seen < steps || grows, "se ve mientras se va: {seen} de {steps}");
            assert!(steps > 5);
            assert_eq!(says(&d.s, "Una canción"), grows);
            assert_eq!(dials(&d.s).contains(&Dial::Light), grows);
        }
        assert_eq!(d.draw().1, tall);
    }

    #[test]
    fn las_paginas_pasan_de_lado() {
        let mut d = Desk::new(whole());
        d.moves = true;
        let size = d.draw();
        let main = dials(&d.s);
        d.c.click(Dial::Mixer, d.now);
        d.draw();
        let sound = dials(&d.s);
        assert!(sound.contains(&Dial::Back) && !main.contains(&Dial::Back));
        assert!(sound.iter().all(|s| !main.contains(s)), "lo que se va no se puede pulsar");
        // A medias se ven las dos, y la que llega, corrida hacia el lado del que viene.
        let title = |d: &Desk<Center>| texts(&d.s).into_iter().find(|t| t.0 == "Sonido").map(|t| t.1.x);
        d.wait(f64::from(TURN) * 0.1);
        assert_eq!(d.draw(), size);
        let from = title(&d).unwrap();
        assert!(says(&d.s, "Una canción"));
        d.wait(1.0);
        d.draw();
        assert!(from > title(&d).unwrap() && !says(&d.s, "Una canción") && !d.c.stirs());
        d.c.click(Dial::Back, d.now);
        d.draw();
        assert!(d.c.stirs() && dials(&d.s) == main);
        d.wait(1.0);
        d.draw();
        assert_eq!(title(&d), None);
    }

    #[test]
    fn la_pagina_de_sonido_no_se_queda_en_nada() {
        let mut c = with(&[]);
        c.hear(Tell::Sound(noisy()), 0.0);
        let mut d = Desk::new(c);
        let small = d.draw().1;
        d.c.click(Dial::Mixer, d.now);
        let size = d.draw();
        assert!(size.1 > small + 100.0, "{small} {}", size.1);
        inside(size, &d.s);
        // Lo justo para lo que hay, y sin salirse de la pantalla.
        d.c.hear(Tell::Sound(Sound::default()), 0.0);
        assert!(d.draw().1 < size.1);
        d.c.hear(Tell::Sound(noisy()), 0.0);
        d.room = 300.0;
        assert!(d.draw().1 <= 300.0);
    }
}
