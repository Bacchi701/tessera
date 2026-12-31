//! Cómo se ve el bloc de notas y qué se puede pulsar en él, en puntos. Lo que hace cada cosa está en
//! [`crate::notes`].

use crate::command::Command;
use crate::docs::{Answer, Doubt, Notice, Question, Trouble};
use crate::notes::{Kit, Notes, name_of};
use crate::notes_menu::{self, Act, Menu};
use crate::pad::Ink;
use crate::panels::glyph;
use crate::seek::{Found, MOST, Tool, WHAT, WITH};
use crate::ui::{Align, Color, Font, Measure, RectF, Scene, Scroll};

/// Lo que mide la ventana, como mínimo y la primera vez.
pub const MIN: (f32, f32) = (420.0, 260.0);
pub const SIZE: (f32, f32) = (900.0, 640.0);

/// La fila de arriba, y lo que miden de alto sus botones y las pestañas.
const HEAD: f32 = 40.0;
const CAP: f32 = 30.0;
/// Lo que dejan las pestañas a su derecha: el botón de una nueva y el de verlas todas.
const ENDS: f32 = 72.0;
/// Lo que mide una pestaña además de su nombre: el punto de que falta por guardar y la «x».
const TAB: f32 = 46.0;
const DOT: f32 = 16.0;
const CROSS: f32 = 22.0;
const NOTE: f32 = 36.0;
/// Lo que queda libre alrededor del texto, y las barras para desplazarse.
const SIDE: f32 = 12.0;
const TOP: f32 = 6.0;
const BAR: f32 = 12.0;
const SHORT: f32 = 30.0;
/// La barra de buscar: una fila, la que lleva debajo la de cambiar, y lo que mide un campo.
const TOOL: f32 = 44.0;
const SECOND: f32 = 40.0;
const FIELD: (f32, f32) = (100.0, 480.0);
const COUNT: f32 = 96.0;
const STATUS: f32 = 28.0;
const GAP: f32 = 8.0;
const ROUND: f32 = 6.0;
/// Con este ancho caben los nombres enteros de cómo se busca.
const WIDE: f32 = 700.0;
/// Una pregunta: lo que mide de ancho y lo que deja alrededor de lo que dice.
const CARD: f32 = 420.0;
const EDGE: f32 = 20.0;

/// Dónde va cada cosa. Lo que no se ve no mide nada.
#[derive(Clone, Copy, Debug, Default)]
pub struct Parts {
    pub menus: [RectF; 3],
    pub strip: RectF,
    pub note: RectF,
    /// El hueco de la hoja, y dentro de él, lo que ocupa el texto.
    pub page: RectF,
    pub sheet: RectF,
    /// Las barras para bajar y para ir a los lados.
    pub down: RectF,
    pub across: RectF,
    pub tool: RectF,
    /// Los campos, y dentro de cada uno, su renglón.
    pub boxes: [RectF; 3],
    pub fields: [RectF; 3],
    pub status: RectF,
}

/// Los menús de arriba.
pub(crate) const MENUS: [(Menu, &str, &str); 3] =
    [(Menu::File, "Archivo", "File"), (Menu::Edit, "Edición", "Edit"), (Menu::View, "Ver", "View")];

/// Quita un trozo de arriba, o de abajo, y lo devuelve.
fn cut(r: &mut RectF, h: f32) -> RectF {
    let h = h.min(r.h);
    let top = RectF { h, ..*r };
    *r = RectF::new(r.x, r.y + h, r.w, r.h - h);
    top
}

fn cut_below(r: &mut RectF, h: f32) -> RectF {
    let h = h.min(r.h);
    r.h -= h;
    RectF::new(r.x, r.bottom(), r.w, h)
}

/// Lo que mide de ancho un botón con ese texto.
fn cap_wide(text: &str, kit: &Kit) -> f32 {
    (kit.measure.text(text, &kit.look.font(13.0, 400)).0 + 20.0).ceil()
}

/// Lo que dice un aviso, y lo que se puede hacer con él. El último, si no dice nada, es quitarlo.
fn notice(n: &Notes, what: Notice) -> (&'static str, [(&'static str, Act); 2]) {
    let leave = Act::Settle(false);
    match what {
        Notice::Changed(_) => (
            n.say("Otro programa ha cambiado este archivo", "Another program has changed this file"),
            [
                (n.say("Volver a leerlo", "Reload it"), Act::Settle(true)),
                (n.say("Seguir con lo mío", "Keep mine"), leave),
            ],
        ),
        Notice::Gone => (
            n.say("Este archivo ya no está donde estaba", "This file is no longer there"),
            [(n.say("Guardar", "Save"), Act::Save(None)), ("", leave)],
        ),
        Notice::Damaged => (
            n.say("Este archivo tiene partes que no son texto", "Parts of this file are not text"),
            [(n.say("Codificación", "Encoding"), Act::Menu(Menu::Code)), ("", leave)],
        ),
    }
}

pub fn parts(n: &Notes, kit: &Kit) -> Parts {
    let (w, h) = kit.room;
    let mut p = Parts::default();
    let mut x = 4.0;
    for (r, (_, es, en)) in p.menus.iter_mut().zip(MENUS) {
        *r = RectF::new(x, (HEAD - CAP) / 2.0, cap_wide(n.say(es, en), kit), CAP);
        x = r.right();
    }
    p.strip = RectF::new(x + GAP, (HEAD - CAP) / 2.0, (w - ENDS - x - GAP).max(0.0), CAP);
    let mut rest = RectF::new(0.0, HEAD.min(h), w, (h - HEAD).max(0.0));
    if let Some(what) = n.doc().notice {
        let (text, caps) = notice(n, what);
        let wide = cap_wide(text, kit) + caps.iter().map(|c| cap_wide(c.0, kit) + GAP).sum::<f32>();
        p.note = cut(&mut rest, if wide + GAP <= w { NOTE } else { 2.0 * NOTE - 4.0 });
    }
    if n.prefs.status {
        p.status = cut_below(&mut rest, STATUS);
    }
    if let Some(tool) = n.seek.tool {
        p.tool = cut_below(&mut rest, if tool == Tool::Replace { TOOL + SECOND } else { TOOL });
        let mut x = SIDE;
        let mut wide = w - SIDE - found_wide(kit) - how(n, kit).iter().map(|c| c.1 + 2.0).sum::<f32>();
        if tool == Tool::Line {
            x += label_wide(n, kit);
            wide = FIELD.0;
        }
        for (i, f) in tool.fields().iter().enumerate() {
            let y = p.tool.y + (TOOL - CAP) / 2.0 + SECOND * i as f32;
            let r = RectF::new(x, y, wide.clamp(FIELD.0, FIELD.1).floor(), CAP);
            let row = kit.field.size().0 as f32 / kit.scale;
            let (left, right) = (kit.snap(r.x + 10.0), kit.snap(r.right() - 10.0));
            p.boxes[*f] = r;
            p.fields[*f] = RectF::new(left, kit.snap(r.y + (CAP - row) / 2.0), right - left, row);
        }
    }
    p.page = rest;
    let low = if n.prefs.wrap { 0.0 } else { BAR.min(rest.h) };
    p.down = RectF::new((w - BAR).max(0.0), rest.y, BAR.min(w), rest.h - low);
    p.across = RectF::new(0.0, rest.bottom() - low, (w - BAR).max(0.0), low);
    let (left, top) = (kit.snap(SIDE), kit.snap(rest.y + TOP));
    // Por abajo, el píxel de antes: el texto no llega a la barra.
    let (right, bottom) = (kit.snap(w - BAR - SIDE / 2.0), kit.snap(rest.bottom() - low.max(TOP) - 0.5 / kit.scale));
    p.sheet = RectF::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0));
    p
}

/// Lo que hay entre el campo y los botones de cómo se busca, y a la derecha de ellos.
fn found_wide(_: &Kit) -> f32 {
    GAP + COUNT + 4.0 + 2.0 * (32.0 + 2.0) + 4.0 + 32.0 + GAP
}

/// Cómo se busca: qué dice cada botón y lo que mide. Si no hay sitio, con sus iniciales.
fn how(n: &Notes, kit: &Kit) -> [(&'static str, f32); 2] {
    let names = if kit.room.0 >= WIDE {
        [n.say("Mayúsculas", "Match case"), n.say("Palabra entera", "Whole word")]
    } else {
        ["Aa", "[ab]"]
    };
    names.map(|t| (t, cap_wide(t, kit).max(32.0)))
}

fn label_wide(n: &Notes, kit: &Kit) -> f32 {
    cap_wide(n.say("Ir a la línea", "Go to line"), kit) - 20.0 + GAP
}

/// Las marcas de las dos barras. La que no haga falta no mide nada.
pub(crate) fn marks(p: &Parts, down: Option<(f32, f32)>, across: Option<(f32, f32)>) -> (RectF, RectF) {
    let place = |long: f32, (at, part): (f32, f32)| {
        let own = (long * part).max(SHORT).min(long);
        ((long - own) * at, own)
    };
    let down = down.map(|bar| {
        let (y, h) = place(p.down.h, bar);
        RectF::new(p.down.x, p.down.y + y, p.down.w, h)
    });
    let across = across.map(|bar| {
        let (x, w) = place(p.across.w, bar);
        RectF::new(p.across.x + x, p.across.y, w, p.across.h)
    });
    (down.unwrap_or_default(), across.unwrap_or_default())
}

/// Las pestañas, con lo que les gustaría medir.
pub(crate) fn tabs(n: &Notes, kit: &Kit) -> Vec<(u64, f32)> {
    let wide = |(name, folder): (String, Option<String>)| {
        let text = |t: &str| kit.measure.text(t, &kit.look.font(13.0, 400)).0;
        TAB + text(&n.name(&name)) + folder.map_or(0.0, |f| GAP + text(&f))
    };
    n.docs.all().iter().map(|d| d.id).zip(n.docs.labels().into_iter().map(wide)).collect()
}

/// Lo que dice el botón de una respuesta.
pub(crate) fn answer(a: Answer, d: &Doubt, spanish: bool) -> &'static str {
    let say = |es, en| if spanish { es } else { en };
    match (a, d) {
        (Answer::Save, _) => say("Guardar", "Save"),
        (Answer::SaveAs, _) => say("Guardar como…", "Save as…"),
        (Answer::Utf8, _) => say("Guardar en UTF-8", "Save in UTF-8"),
        (Answer::Anyway, Doubt::NoRead(_)) => say("Abrir igual", "Open anyway"),
        (Answer::Anyway, Doubt::NoWrite(..)) => say("Guardar lo mío", "Save mine"),
        (Answer::Anyway, _) => say("Guardar igual", "Save anyway"),
        (Answer::Create, _) => say("Crear", "Create"),
        (Answer::Reload, _) => say("Leer lo suyo", "Read theirs"),
        (Answer::Discard, _) => say("No guardar", "Don't save"),
        (Answer::Cancel, Doubt::NoRead(Trouble::Missing | Trouble::Binary)) => say("Cancelar", "Cancel"),
        // No hay otra cosa que hacer.
        (Answer::Cancel, Doubt::NoRead(_)) => say("Aceptar", "OK"),
        (Answer::Cancel, _) => say("Cancelar", "Cancel"),
    }
}

/// Lo que se pregunta: en grande y, debajo, lo que haga falta saber.
fn asked(d: &Doubt, name: &str, spanish: bool) -> (String, String) {
    let say = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
    let own = match d {
        Doubt::NoWrite(_, path, _) => name_of(path),
        _ => name,
    };
    let name = short(own);
    let why = |t: &Trouble| match t {
        Trouble::Other(why) => why.clone(),
        Trouble::Missing => say("Su carpeta ya no está.", "Its folder is gone."),
        Trouble::Folder => say("Es una carpeta.", "It is a folder."),
        Trouble::Big => say("Mide más de 1 GB.", "It is larger than 1 GB."),
        Trouble::Locked => say("Es de solo lectura.", "It is read-only."),
        Trouble::Binary | Trouble::Changed | Trouble::Letters => String::new(),
    };
    match d {
        Doubt::Unsaved => (
            say(&format!("¿Guardar los cambios de «{name}»?"), &format!("Save changes to “{name}”?")),
            say("Si no se guardan, se pierden.", "If you don't, they will be lost."),
        ),
        Doubt::Damaged => (
            say(&format!("Al guardar se perdería parte de «{name}»"), &format!("Saving would lose part of “{name}”")),
            say(
                "Tiene partes que no son texto y no se han podido leer. Con otro nombre, el original se queda como está.",
                "Parts of it are not text and could not be read. With another name, the original stays as it is.",
            ),
        ),
        Doubt::NoRead(Trouble::Missing) => {
            (say(&format!("No existe «{name}»"), &format!("“{name}” does not exist")), say("¿Crearlo?", "Create it?"))
        }
        Doubt::NoRead(Trouble::Binary) => (
            say(
                &format!("«{name}» no parece un archivo de texto"),
                &format!("“{name}” does not look like a text file"),
            ),
            say(
                "Se verían signos sin sentido. Mientras no se guarde, no cambia nada en él.",
                "You would see meaningless signs. Nothing changes in it unless you save.",
            ),
        ),
        Doubt::NoRead(t) => (say(&format!("No se puede abrir «{name}»"), &format!("Can't open “{name}”")), why(t)),
        Doubt::NoWrite(Trouble::Letters, _, code) => {
            let code = notes_menu::code_name(*code, spanish);
            (
                say(&format!("Hay letras que no existen en {code}"), &format!("Some letters don't exist in {code}")),
                say("En UTF-8 están todas.", "UTF-8 has them all."),
            )
        }
        Doubt::NoWrite(Trouble::Changed, ..) => (
            say(&format!("Otro programa ha cambiado «{name}»"), &format!("Another program has changed “{name}”")),
            say("Solo se puede conservar uno de los dos.", "Only one of the two can be kept."),
        ),
        Doubt::NoWrite(t, ..) => {
            (say(&format!("No se puede guardar «{name}»"), &format!("Can't save “{name}”")), why(t))
        }
    }
}

/// Lo que se enseña de un nombre en una pregunta, en letras. De lo que sobre se quita el medio: al final
/// está de qué tipo es.
const NAME: usize = 60;

fn short(name: &str) -> String {
    let all: Vec<char> = name.chars().collect();
    if all.len() <= NAME {
        return name.into();
    }
    let (start, end) = (&all[..NAME * 2 / 3], &all[all.len() - (NAME - NAME * 2 / 3 - 1)..]);
    start.iter().chain(['…'].iter()).chain(end).collect()
}

/// Parte un texto por las palabras o, si una no cabe entera, por donde toque. Lo que pase de `most`
/// renglones no se dice.
fn rows(text: &str, wide: f32, font: &Font, m: &dyn Measure, most: usize) -> Vec<String> {
    let fits = |t: &str| m.text(t, font).0 <= wide;
    let (mut out, mut now) = (vec![], String::new());
    for word in text.split_whitespace() {
        let gap = if now.is_empty() { "" } else { " " };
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
        }
    }
    if !now.is_empty() {
        out.push(now);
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

/// Un número con sus miles separados.
fn grouped(n: usize, group: Option<char>) -> String {
    let all = n.to_string();
    let mut out = String::new();
    for (i, c) in all.chars().enumerate() {
        if i > 0 && (all.len() - i).is_multiple_of(3) {
            out.extend(group);
        }
        out.push(c);
    }
    out
}

/// Una pregunta ya colocada.
struct Card {
    rect: RectF,
    title: Vec<String>,
    more: Vec<String>,
    /// Lo que dice cada botón, y su sitio.
    caps: Vec<(&'static str, RectF)>,
}

/// Lo que dice un botón: un texto o el nombre de un símbolo.
#[derive(Clone, Copy)]
enum Face<'a> {
    Text(&'a str),
    Symbol(&'a str),
}

struct View<'a> {
    kit: &'a Kit<'a>,
    s: Scene,
    acts: Vec<Act>,
}

pub fn draw(n: &mut Notes, kit: &Kit) -> (Scene, Vec<Act>) {
    let (p, k) = (n.fit(kit), kit.look);
    let [page, field] = n.fonts(k);
    let mut v = View { kit, s: Scene::default(), acts: vec![] };
    v.s.rect(RectF::new(0.0, 0.0, kit.room.0, kit.room.1), 0.0, k.background);
    v.area(p.page, Act::Sheet);
    let lit = n.is_lit(kit.now).then_some(k.text);
    let picked = k.accent.faded(0.38);
    if n.doc().is_ready() {
        let caret = lit.filter(|_| n.seek.focus.is_none());
        let found = n.seek.finder().map(|f| (f, k.accent.faded(0.22)));
        let wrong = Some((&n.spell, k.danger));
        let ink = Ink { font: &page, text: k.text, picked, caret, found, wrong };
        n.docs.now().pad.draw(&mut v.s, (p.sheet.x, p.sheet.y), &ink, kit.page);
    } else if n.is_slow(kit.now) {
        let name = short(&n.doc().name());
        let text = if n.here.spanish { format!("Abriendo «{name}»…") } else { format!("Opening “{name}”…") };
        v.text(RectF::new(SIDE, p.page.y, p.page.w - 2.0 * SIDE, p.page.h), &text, 13.0, k.dim, Align::Center);
    }
    let (down, across) = n.marks(&p, kit);
    v.bar(p.down, down, RectF::new(down.x + 3.0, down.y + 2.0, down.w - 6.0, down.h - 4.0), Act::Down);
    v.bar(p.across, across, RectF::new(across.x + 2.0, across.y + 3.0, across.w - 4.0, across.h - 6.0), Act::Across);
    v.head(n, &p);
    if let Some(what) = n.doc().notice {
        v.note(n, p.note, what);
    }
    if let Some(tool) = n.seek.tool {
        v.tool(n, &p, tool);
        for i in tool.fields() {
            let caret = lit.filter(|_| n.seek.focus == Some(*i));
            // Lo elegido solo se enseña en el campo en el que se escribe.
            let picked = if n.seek.focus == Some(*i) { picked } else { Color::default() };
            let ink = Ink { font: &field, text: k.text, picked, caret, found: None, wrong: None };
            n.seek.fields[*i].draw(&mut v.s, (p.fields[*i].x, p.fields[*i].y), &ink, kit.field);
        }
    }
    if n.prefs.status {
        v.status(n, p.status);
    }
    if let Some((q, mark)) = n.asked() {
        let name = n.docs.place(q.id).map(|i| n.name(&n.docs.all()[i].name())).unwrap_or_default();
        v.question(q, mark, &name, n.here.spanish);
    }
    (v.s, v.acts)
}

impl View<'_> {
    fn command(&mut self, act: Act) -> Command {
        self.acts.push(act);
        Command::Pick(self.acts.len() - 1)
    }

    fn click(&mut self, r: RectF, act: Act) {
        let c = self.command(act);
        self.s.click(r, ROUND, c);
    }

    fn area(&mut self, r: RectF, act: Act) {
        let c = self.command(act);
        self.s.area(r, c);
    }

    fn text(&mut self, r: RectF, text: &str, size: f32, color: Color, align: Align) {
        self.s.text(r, text, &self.kit.look.font(size, 400), color, align);
    }

    /// Un botón. Con `on`, está puesto.
    fn cap(&mut self, r: RectF, face: Face, act: Act, on: bool) {
        let k = self.kit.look;
        if on {
            self.s.rect(r, ROUND, k.accent.faded(0.28));
        } else if matches!(face, Face::Text(_)) {
            self.s.rect(r, ROUND, k.text.faded(0.055));
        }
        self.click(r, act);
        let color = if on { k.ink() } else { k.text };
        match face {
            Face::Text(t) => self.text(r, t, 13.0, color, Align::Center),
            Face::Symbol(name) => self.s.text(r, glyph(name), &k.symbols(12.0), color, Align::Center),
        }
    }

    /// Una barra para desplazarse. Se puede pulsar en toda ella.
    fn bar(&mut self, all: RectF, mark: RectF, seen: RectF, act: Act) {
        if mark.area() > 0.0 {
            self.area(all, act);
            self.s.rect(seen, seen.w.min(seen.h) / 2.0, self.kit.look.text.faded(0.25));
        }
    }

    fn head(&mut self, n: &Notes, p: &Parts) {
        let (k, now) = (self.kit.look, self.kit.now);
        for (r, (menu, es, en)) in p.menus.iter().zip(MENUS) {
            self.click(*r, Act::Menu(menu));
            self.text(*r, n.say(es, en), 13.0, k.text, Align::Center);
        }
        self.s.list(Scroll { clip: p.strip, by: 0.0, long: 0.0 });
        self.area(p.strip, Act::Strip);
        let labels = n.docs.labels();
        let mut places = n.strip.places(now);
        // La que se lleva se pinta la última, encima de las demás.
        places.sort_by_key(|t| Some(t.0) == n.strip.carried());
        for (id, x, w) in places {
            if let Some(i) = n.docs.place(id) {
                self.tab(n, RectF::new(p.strip.x + x, p.strip.y, w, p.strip.h), i, &labels[i]);
            }
        }
        self.s.end_list(k.dim);
        let x = p.strip.x + n.strip.end(now).clamp(0.0, p.strip.w) + 4.0;
        self.cap(RectF::new(x, p.strip.y, CAP, CAP), Face::Symbol("add"), Act::New, false);
        if n.strip.is_over() {
            let r = RectF::new(self.kit.room.0 - CAP - 4.0, p.strip.y, CAP, CAP);
            self.cap(r, Face::Symbol("down"), Act::Menu(Menu::Tabs), false);
        }
        self.s.rect(RectF::new(0.0, HEAD - 1.0, self.kit.room.0, 1.0), 0.0, k.text.faded(0.08));
    }

    fn tab(&mut self, n: &Notes, r: RectF, i: usize, (name, folder): &(String, Option<String>)) {
        let (k, d) = (self.kit.look, &n.docs.all()[i]);
        if n.strip.carried() == Some(d.id) {
            self.s.rect(r, ROUND, k.background);
        }
        let is_shown = i == n.docs.at();
        if is_shown {
            self.s.rect(r, ROUND, k.text.faded(0.1));
        }
        self.click(r, Act::Tab(d.id));
        let room = r.w - TAB;
        // Mientras se abre o se cierra no cabe nada.
        if room <= 0.0 {
            return;
        }
        if !d.is_clean() {
            self.s.rect(RectF::new(r.x + 6.0, r.y + (r.h - 6.0) / 2.0, 6.0, 6.0), 3.0, k.ink());
        }
        let name = n.name(name);
        let wide = self.kit.measure.text(&name, &k.font(13.0, 400)).0.ceil().min(room);
        let line = |x: f32, w: f32| RectF::new(r.x + DOT + x, r.y, w, r.h);
        self.text(line(0.0, wide), &name, 13.0, if is_shown { k.text } else { k.dim }, Align::Left);
        if let Some(folder) = folder.as_ref().filter(|_| room - wide > 3.0 * GAP) {
            self.text(line(wide + GAP, room - wide - GAP), folder, 13.0, k.dim.faded(0.7), Align::Left);
        }
        let close = RectF::new(r.right() - CROSS - 4.0, r.y + (r.h - CROSS) / 2.0, CROSS, CROSS);
        self.click(close, Act::Close(Some(d.id)));
        self.s.text(close, glyph("close"), &k.symbols(8.0), k.dim, Align::Center);
    }

    fn note(&mut self, n: &Notes, r: RectF, what: Notice) {
        let k = self.kit.look;
        let (text, caps) = notice(n, what);
        self.s.rect(r, 0.0, k.accent.faded(0.14));
        let last = RectF::new(r.x, r.bottom() - NOTE, r.w, NOTE);
        let mut right = r.right() - GAP;
        for (name, act) in caps.into_iter().rev() {
            let w = if name.is_empty() { CAP } else { cap_wide(name, self.kit) };
            right -= w;
            let at = RectF::new(right, last.y + (NOTE - 28.0) / 2.0, w, 28.0);
            self.cap(at, if name.is_empty() { Face::Symbol("close") } else { Face::Text(name) }, act, false);
            right -= GAP;
        }
        // Con poco sitio, el texto va en su propia fila.
        let own = if r.h > NOTE { RectF::new(r.x, r.y, r.w, NOTE) } else { RectF { w: right - r.x, ..last } };
        self.text(RectF::new(own.x + SIDE, own.y, own.w - SIDE, own.h), text, 13.0, k.text, Align::Left);
    }

    fn tool(&mut self, n: &Notes, p: &Parts, tool: Tool) {
        let (k, w) = (self.kit.look, self.kit.room.0);
        self.s.rect(RectF { h: 1.0, ..p.tool }, 0.0, k.text.faded(0.08));
        for i in tool.fields() {
            let (r, is_on) = (p.boxes[*i], n.seek.focus == Some(*i));
            self.s.rect(r, ROUND, if is_on { k.accent.faded(0.9) } else { k.text.faded(0.12) });
            self.s.rect(r.inset(1.0), ROUND - 1.0, k.background);
            self.s.rect(r.inset(1.0), ROUND - 1.0, k.card);
            self.area(r, Act::Field(*i));
            let hint = match *i {
                WHAT => n.say("Buscar", "Find"),
                WITH => n.say("Cambiar por", "Replace with"),
                _ => "",
            };
            if n.seek.fields[*i].writer.text().is_empty() && !hint.is_empty() {
                self.text(RectF { h: r.h, y: r.y, ..p.fields[*i] }, hint, 13.0, k.dim.faded(0.8), Align::Left);
            }
        }
        let first = p.boxes[tool.fields()[0]];
        let close = RectF::new(w - 32.0 - GAP, first.y, 32.0, CAP);
        self.cap(close, Face::Symbol("close"), Act::CloseTool, false);
        let group = |n: usize, by: Option<char>| grouped(n, by);
        let mut x = first.right() + GAP;
        if tool == Tool::Line {
            let label = RectF::new(SIDE, first.y, first.x - SIDE, first.h);
            self.text(label, n.say("Ir a la línea", "Go to line"), 13.0, k.dim, Align::Left);
            let all = group(n.doc().pad.writer.text().lines(), n.here.group);
            let all = if n.here.spanish { format!("de {all}") } else { format!("of {all}") };
            let wide = self.kit.measure.text(&all, &k.font(12.0, 400)).0.ceil();
            self.text(RectF::new(x, first.y, wide, first.h), &all, 12.0, k.dim, Align::Left);
            let go = n.say("Ir", "Go");
            let own = cap_wide(go, self.kit).max(44.0);
            return self.cap(RectF::new(x + wide + GAP, first.y, own, CAP), Face::Text(go), Act::Go, false);
        }
        let text = match n.seek.found(&n.doc().pad) {
            Found::Idle => String::new(),
            Found::None => n.say("No está", "Not found").into(),
            Found::Some { at: Some(at), all } => {
                let (at, all) = (group(at, n.here.group), group(all, n.here.group));
                if n.here.spanish { format!("{at} de {all}") } else { format!("{at} of {all}") }
            }
            Found::Some { at: None, all } => format!("{} {}", group(all, n.here.group), n.say("en total", "in all")),
            Found::Many => format!("{} {}", n.say("Más de", "Over"), group(MOST, n.here.group)),
            Found::Swapped(1) => n.say("1 cambiada", "1 replaced").into(),
            Found::Swapped(all) => format!("{} {}", group(all, n.here.group), n.say("cambiadas", "replaced")),
        };
        self.text(RectF::new(x, first.y, COUNT, first.h), &text, 12.0, k.dim, Align::Left);
        let start = x;
        x += COUNT + 4.0;
        for (name, act) in [("up", Act::Seek(false)), ("down", Act::Seek(true))] {
            self.cap(RectF::new(x, first.y, 32.0, CAP), Face::Symbol(name), act, false);
            x += 34.0;
        }
        for ((name, wide), (act, on)) in
            how(n, self.kit).into_iter().zip([(Act::Case, n.seek.case), (Act::Whole, n.seek.whole)])
        {
            self.cap(RectF::new(x, first.y, wide, CAP), Face::Text(name), act, on);
            x += wide + 2.0;
        }
        if tool == Tool::Replace {
            let mut x = start;
            let caps =
                [(n.say("Cambiar", "Replace"), Act::Swap), (n.say("Cambiar todas", "Replace all"), Act::SwapAll)];
            for (name, act) in caps {
                let wide = cap_wide(name, self.kit);
                self.cap(RectF::new(x, p.boxes[WITH].y, wide, CAP), Face::Text(name), act, false);
                x += wide + 4.0;
            }
        }
    }

    fn status(&mut self, n: &Notes, r: RectF) {
        let k = self.kit.look;
        let (w, group) = (&n.doc().pad.writer, |all: usize| grouped(all, n.here.group));
        let (t, head) = (w.text(), w.head());
        let (line, column) = (group(t.line_at(head) + 1), group(t.signs_in(t.start(head)..head) + 1));
        let place = match n.here.spanish {
            true => format!("Línea {line}, columna {column}"),
            false => format!("Line {line}, column {column}"),
        };
        let all = group(t.signs());
        let all = if t.signs() == 1 {
            n.say("1 carácter", "1 character").into()
        } else {
            format!("{all} {}", n.say("caracteres", "characters"))
        };
        let signs = match t.signs_in(w.picked()) {
            0 => all,
            some => format!("{} {} {all}", group(some), n.say("de", "of")),
        };
        let code = notes_menu::code_name(n.doc().code, n.here.spanish);
        // De izquierda a derecha, con el puesto en el que dejan de salir si no caben todas.
        let cells = [
            (place, Some(Act::Tool(Tool::Line)), 0),
            (signs, None, 4),
            (format!("{} %", n.prefs.zoom), Some(Act::Menu(Menu::Zoom)), 3),
            (notes_menu::eol_name(w.eol()).into(), Some(Act::Menu(Menu::Eol)), 2),
            (code, Some(Act::Menu(Menu::Code)), 1),
        ];
        let font = k.font(12.0, 400);
        let wide = |t: &str| (self.kit.measure.text(t, &font).0 + 20.0).ceil();
        let mut widths = cells.each_ref().map(|c| wide(&c.0));
        for last in (1..=4).rev() {
            if widths.iter().sum::<f32>() <= r.w {
                break;
            }
            let i = cells.iter().position(|c| c.2 == last).unwrap_or(0);
            widths[i] = 0.0;
        }
        self.s.rect(RectF { h: 1.0, ..r }, 0.0, k.text.faded(0.08));
        let mut right = r.right() - widths[2..].iter().sum::<f32>();
        let mut left = r.x;
        for (i, ((text, act, _), w)) in cells.into_iter().zip(widths).enumerate() {
            let x = if i < 2 { &mut left } else { &mut right };
            let own = RectF::new(*x, r.y + 2.0, w, r.h - 3.0);
            *x += w;
            if w == 0.0 {
                continue;
            }
            if let Some(act) = act {
                self.click(own, act);
            }
            self.text(own, &text, 12.0, k.dim, Align::Center);
        }
    }

    /// Coloca una pregunta en medio de la ventana.
    fn card(&self, q: &Question, name: &str, spanish: bool) -> Card {
        let (Kit { room, measure, look, .. }, n) = (self.kit, q.answers().len() as f32);
        let wide = (room.0 - 2.0 * SIDE).min(CARD);
        let inner = wide - 2.0 * EDGE;
        let (title, more) = asked(&q.doubt, name, spanish);
        let title = rows(&title, inner, &look.font(15.0, 600), *measure, 3);
        let more = rows(&more, inner, &look.font(13.0, 400), *measure, 4);
        let text = title.len() as f32 * 20.0 + if more.is_empty() { 0.0 } else { 6.0 + more.len() as f32 * 18.0 };
        let high = EDGE - 2.0 + text + 16.0 + CAP + EDGE - 4.0;
        let rect = RectF::new(((room.0 - wide) / 2.0).round(), ((room.1 - high) / 2.0).round(), wide, high);
        let names: Vec<_> = q.answers().iter().map(|a| answer(*a, &q.doubt, spanish)).collect();
        let widths: Vec<f32> = names.iter().map(|t| (cap_wide(t, self.kit) + 8.0).max(84.0)).collect();
        let mut x = rect.right() - EDGE - widths.iter().sum::<f32>() - GAP * (n - 1.0);
        let caps = names.into_iter().zip(widths).map(|(name, w)| {
            let r = RectF::new(x, rect.bottom() - EDGE + 4.0 - CAP, w, CAP);
            x += w + GAP;
            (name, r)
        });
        Card { rect, title, more, caps: caps.collect() }
    }

    /// Una pregunta tapa todo lo demás hasta que se contesta.
    fn question(&mut self, q: &Question, mark: usize, name: &str, spanish: bool) {
        let (k, room) = (self.kit.look, self.kit.room);
        let all = RectF::new(0.0, 0.0, room.0, room.1);
        self.s.rect(all, 0.0, k.background.faded(0.65));
        self.area(all, Act::Veil);
        let Card { rect, title, more, caps } = self.card(q, name, spanish);
        self.s.rect(rect, 12.0, k.text.faded(0.2));
        self.s.rect(rect.inset(1.0), 11.0, k.background);
        self.s.rect(rect.inset(1.0), 11.0, k.card);
        let mut y = rect.y + EDGE - 2.0;
        let mut line = |v: &mut Self, text: &str, h: f32, font: Font, color| {
            v.s.text(RectF::new(rect.x + EDGE, y, rect.w - 2.0 * EDGE, h), text, &font, color, Align::Left);
            y += h;
        };
        title.iter().for_each(|t| line(self, t, 20.0, k.font(15.0, 600), k.text));
        if !more.is_empty() {
            line(self, "", 6.0, k.font(13.0, 400), k.dim);
        }
        more.iter().for_each(|t| line(self, t, 18.0, k.font(13.0, 400), k.dim));
        for (i, ((name, r), a)) in caps.into_iter().zip(q.answers()).enumerate() {
            let is_first = i == mark;
            self.s.rect(r, ROUND, if is_first { Color { a: 255, ..k.accent } } else { k.text.faded(0.09) });
            self.click(r, Act::Answer(*a));
            let color = if is_first { Color { a: 255, ..k.background } } else { k.text };
            self.text(r, name, 13.0, color, Align::Center);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::codec::{Code, Kind};
    use crate::docs::{self, Mark};
    use crate::notes::Prefs;
    use crate::notes::tests::Desk;
    use crate::panels::tests::Mono;
    use crate::seek::LINE;
    use crate::text::Eol;
    use crate::ui::{Flow, Op};

    const ROOMS: [(f32, f32); 5] = [MIN, (460.0, 900.0), SIZE, (WIDE, 300.0), (1900.0, 1000.0)];

    /// Nada se sale de la ventana. Lo que va en una lista se corta por donde ella diga.
    pub fn inside(room: (f32, f32), s: &Scene) {
        let ok = |r: &RectF| r.x >= -0.1 && r.y >= -0.1 && r.right() <= room.0 + 0.1 && r.bottom() <= room.1 + 0.1;
        let mut within: Option<Scroll> = None;
        for o in &s.ops {
            match o {
                Op::Scroll(l) => {
                    assert!(l.is_none_or(|l| ok(&l.clip)), "{l:?} en {room:?}");
                    within = *l;
                }
                Op::Rect { rect, .. } | Op::Edge { rect, .. } | Op::Text { rect, .. } | Op::Wave { rect, .. } => {
                    assert!(within.is_some() || ok(rect), "{o:?} en {room:?}")
                }
                _ => panic!("{o:?}"),
            }
        }
        assert!(s.hits.iter().all(|h| h.seen().is_none_or(|r| ok(&r))), "{:?}", s.hits);
    }

    /// Los textos que se ven fuera de la hoja, y dónde.
    fn texts(s: &Scene) -> Vec<(String, RectF)> {
        let text = |o: &Op| match o {
            Op::Text { rect, text, flow: Flow::Line(_), .. } => Some((text.clone(), *rect)),
            _ => None,
        };
        s.ops.iter().filter_map(text).collect()
    }

    fn says(d: &mut Desk, what: &str) -> bool {
        texts(&d.draw().0).iter().any(|t| t.0 == what)
    }

    /// Pone un color distinto en cada cosa.
    fn paint(d: &mut Desk) {
        let c = |r| Color { r, g: 0, b: 0, a: 255 };
        d.look(|k| (k.background, k.text, k.dim, k.accent) = (c(10), c(200), c(90), c(150)));
    }

    /// Los recuadros de un color.
    fn boxes(d: &mut Desk, c: Color) -> Vec<RectF> {
        let is_it = |o: &Op| match o {
            Op::Rect { rect, color, .. } if *color == c => Some(*rect),
            _ => None,
        };
        d.draw().0.ops.iter().filter_map(is_it).collect()
    }

    /// De qué color sale un texto.
    fn color_of(d: &mut Desk, what: &str) -> Option<Color> {
        d.draw().0.ops.iter().find_map(|o| match o {
            Op::Text { text, color, .. } if text == what => Some(*color),
            _ => None,
        })
    }

    /// Lo que cabe de cada texto es todo: nada acaba en puntos suspensivos.
    fn fits(s: &Scene) {
        for o in &s.ops {
            if let Op::Text { rect, text, font, flow: Flow::Line(_), .. } = o {
                assert!(Mono.text(text, font).0 <= rect.w + 0.1, "«{text}» en {rect:?}");
            }
        }
    }

    /// Lo que tiene que poderse pulsar según lo que haya abierto.
    fn all(d: &mut Desk) -> Vec<Act> {
        let mut out = vec![Act::Menu(Menu::File), Act::Menu(Menu::Edit), Act::Menu(Menu::View), Act::New];
        let kit = d.kit();
        if d.n.docs.now().pad.view(kit.page).across().is_some() {
            out.push(Act::Across);
        }
        let n = &d.n;
        let now = n.doc();
        out.extend([Act::Tab(now.id), Act::Close(Some(now.id)), Act::Sheet, Act::Down]);
        if n.strip.is_over() {
            out.push(Act::Menu(Menu::Tabs));
        }
        match now.notice {
            Some(Notice::Changed(_)) => out.extend([Act::Settle(true), Act::Settle(false)]),
            Some(Notice::Gone) => out.extend([Act::Save(None), Act::Settle(false)]),
            Some(Notice::Damaged) => out.extend([Act::Menu(Menu::Code), Act::Settle(false)]),
            None => {}
        }
        out.extend(n.seek.tool.iter().flat_map(|t| t.fields()).map(|f| Act::Field(*f)));
        match n.seek.tool {
            Some(Tool::Line) => out.extend([Act::Go, Act::CloseTool]),
            Some(_) => {
                out.extend([Act::Seek(true), Act::Seek(false), Act::Case, Act::Whole, Act::CloseTool]);
            }
            None => {}
        }
        if n.seek.tool == Some(Tool::Replace) {
            out.extend([Act::Swap, Act::SwapAll]);
        }
        if n.prefs.status {
            out.extend([Act::Tool(Tool::Line), Act::Menu(Menu::Code)]);
        }
        out
    }

    #[test]
    fn todo_cabe_y_se_puede_pulsar() {
        let notices =
            [None, Some(Notice::Changed(Mark { time: 1, size: 1 })), Some(Notice::Gone), Some(Notice::Damaged)];
        for (room, spanish) in ROOMS.into_iter().flat_map(|r| [(r, true), (r, false)]) {
            for (i, notice) in notices.into_iter().enumerate() {
                for tool in [None, Some(Tool::Find), Some(Tool::Replace), Some(Tool::Line)] {
                    let mut d = Desk::new();
                    (d.room, d.n.here.spanish) = (room, spanish);
                    d.n.prefs.wrap = i % 2 == 0;
                    d.open("a.txt", &format!("{}{}", "b".repeat(300), "\r\nlínea".repeat(100)));
                    if i > 1 {
                        (0..12).for_each(|n| d.open(&format!("otro {n}.txt"), &"c".repeat(9000)));
                    }
                    d.n.docs.now().notice = notice;
                    if let Some(tool) = tool {
                        d.act(Act::Tool(tool));
                        d.write("1");
                    }
                    d.wait(1.0);
                    for a in all(&mut d) {
                        assert!(d.find(&a).is_some(), "{a:?} en {room:?}, {notice:?}, {tool:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn ni_la_ventana_mas_pequeña_lo_rompe() {
        for room in [(0.0, 0.0), (1.0, 300.0), (150.0, 90.0), (420.0, 41.0)] {
            let mut d = Desk::new();
            d.room = room;
            d.open("a.txt", &"línea\r\n".repeat(100));
            for tool in [Tool::Find, Tool::Replace, Tool::Line] {
                d.act(Act::Tool(tool));
                notes_draw(&mut d);
                d.n.docs.now().notice = Some(Notice::Gone);
                let p = parts(&d.n, &d.kit());
                for r in [p.strip, p.note, p.page, p.sheet, p.down, p.across, p.tool, p.status] {
                    assert!(r.w >= 0.0 && r.h >= 0.0, "{r:?} en {room:?}");
                    assert!(r.h == 0.0 || r.bottom() <= room.1.max(HEAD), "{r:?} en {room:?}");
                }
            }
            d.write("x");
            d.keys("down ctrl+w");
            notes_draw(&mut d);
        }
    }

    fn notes_draw(d: &mut Desk) -> (Scene, Vec<Act>) {
        let kit = d.kit();
        draw(&mut d.n, &kit)
    }

    #[test]
    fn la_hoja_va_en_pixeles_enteros() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for wrap in [true, false] {
                let mut d = Desk::with(Prefs { wrap, ..Prefs::default() });
                d.room = (733.0, 511.0);
                d.act(Act::Tool(Tool::Replace));
                let kit = Kit { scale, ..d.kit() };
                let p = parts(&d.n, &kit);
                for r in [p.sheet, p.fields[WHAT], p.fields[WITH]] {
                    for v in [r.x, r.y, r.bottom()] {
                        assert!((v * scale).fract().abs() < 0.01 || (v * scale).fract() > 0.99, "{v} a {scale}");
                    }
                }
                // Con sitio para las barras y para lo que asoma por los lados.
                assert!(p.sheet.right() + 4.0 <= p.down.x && p.sheet.x >= 4.0);
                assert!(p.sheet.bottom() <= if wrap { p.page.bottom() - TOP } else { p.across.y });
                // La de ir a los lados solo está si hace falta, y no se pisa con la otra.
                assert_eq!(
                    (p.across.h, p.down.bottom()),
                    if wrap { (0.0, p.page.bottom()) } else { (BAR, p.across.y) }
                );
            }
        }
    }

    #[test]
    fn lo_que_no_se_ve_deja_su_sitio() {
        let mut d = Desk::new();
        assert!(parts(&d.n, &d.kit()).page.bottom() < d.room.1);
        d.act(Act::Status);
        let p = parts(&d.n, &d.kit());
        assert_eq!((p.page.y, p.page.bottom(), p.status.h, p.tool.h, p.note.h), (HEAD, d.room.1, 0.0, 0.0, 0.0));
        assert!(!says(&mut d, "Línea 1, columna 1"));
        // Ni hay barras si cabe todo.
        assert!(d.find(&Act::Down).is_none() && d.find(&Act::Across).is_none());
    }

    #[test]
    fn los_avisos_se_leen_enteros() {
        let all = [Notice::Changed(Mark { time: 1, size: 1 }), Notice::Gone, Notice::Damaged];
        for (what, spanish) in all.into_iter().flat_map(|n| [(n, true), (n, false)]) {
            for room in ROOMS {
                let mut d = Desk::new();
                (d.room, d.n.here.spanish) = (room, spanish);
                d.n.docs.now().notice = Some(what);
                let text = notice(&d.n, what).0;
                let (_, r) = texts(&d.draw().0).into_iter().find(|t| t.0 == text).unwrap();
                assert!(Mono.text(text, &Font::new("", 13.0, 400)).0 <= r.w, "«{text}» en {r:?}");
                // En una sola fila, si hay sitio.
                let high = parts(&d.n, &d.kit()).note.h;
                assert!(high == NOTE || room.0 < WIDE, "{high} en {room:?}");
            }
        }
    }

    #[test]
    fn lo_que_miden_los_campos() {
        for (room, spanish) in ROOMS.into_iter().flat_map(|r| [(r, true), (r, false)]) {
            let mut d = Desk::new();
            (d.room, d.n.here.spanish) = (room, spanish);
            d.act(Act::Tool(Tool::Replace));
            let p = parts(&d.n, &d.kit());
            for r in [p.boxes[WHAT], p.boxes[WITH]] {
                assert!((FIELD.0..=FIELD.1).contains(&r.w), "{r:?} en {room:?}");
            }
            // Los nombres enteros de cómo se busca, si hay sitio.
            let whole = if spanish { "Palabra entera" } else { "Whole word" };
            assert_eq!(says(&mut d, whole), room.0 >= WIDE);
            // El de la línea es corto, y lo que dice para qué es cabe a su izquierda.
            d.act(Act::Tool(Tool::Line));
            let own = parts(&d.n, &d.kit()).boxes[LINE];
            let label = if spanish { "Ir a la línea" } else { "Go to line" };
            let (_, r) = texts(&d.draw().0).into_iter().find(|t| t.0 == label).unwrap();
            assert!(Mono.text(label, &Font::new("", 13.0, 400)).0 <= r.w && r.right() <= own.x, "{r:?} {own:?}");
            assert_eq!(own.w, FIELD.0);
        }
    }

    #[test]
    fn el_texto_va_lo_primero() {
        // Quien pinta mueve de sitio lo ya pintado de la primera lista.
        let mut d = Desk::new();
        d.write("uno");
        d.act(Act::Tool(Tool::Find));
        let (s, _) = d.draw();
        let first = s.ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None }).unwrap();
        let sheet = d.n.fit(&d.kit()).sheet;
        assert!(first.clip.contains(sheet.x, sheet.y) && first.clip.h == sheet.h);
        let whole = RectF::new(0.0, 0.0, d.room.0, d.room.1);
        assert!(matches!(s.ops[0], Op::Rect { rect, .. } if rect == whole), "la ventana no pone el fondo");
    }

    #[test]
    fn las_marcas_de_las_barras() {
        let down = RectF::new(100.0, 50.0, 12.0, 200.0);
        let p = Parts { down, across: RectF::new(0.0, 250.0, 100.0, 12.0), ..Parts::default() };
        let y = |bar| marks(&p, Some(bar), None).0;
        assert_eq!((y((0.0, 0.5)).y, y((0.0, 0.5)).h), (50.0, 100.0));
        assert_eq!(y((1.0, 0.5)).bottom(), 250.0);
        // Con mucho texto no encoge tanto que no se pueda coger.
        let small = y((1.0, 0.001));
        assert_eq!((small.h, small.bottom()), (30.0, 250.0));
        let side = marks(&p, None, Some((0.5, 0.5)));
        assert_eq!(side, (RectF::default(), RectF::new(25.0, 250.0, 50.0, 12.0)));
        // Ni en una barra más corta que eso.
        let p = Parts { down: RectF::new(0.0, 0.0, 12.0, 20.0), ..p };
        assert_eq!(marks(&p, Some((0.7, 0.1)), None).0, p.down);
    }

    #[test]
    fn la_barra_de_estado() {
        let mut d = Desk::new();
        assert!(says(&mut d, "Línea 1, columna 1") && says(&mut d, "0 caracteres"));
        assert!(says(&mut d, "100 %") && says(&mut d, "Windows (CRLF)") && says(&mut d, "UTF-8"));
        d.write("ñ");
        assert!(says(&mut d, "Línea 1, columna 2") && says(&mut d, "1 carácter"));
        d.n.paste(&"línea\n".repeat(1234), &d.kit());
        assert!(says(&mut d, "Línea 1.235, columna 1"));
        d.keys("ctrl+home shift+end");
        assert!(says(&mut d, "6 de 7.405 caracteres"), "{:?}", texts(&d.draw().0));
        d.act(Act::Eol(Eol::Lf));
        d.act(Act::Code(Code { kind: Kind::Ansi(1252), mark: false }));
        d.act(Act::ZoomTo(150));
        assert!(says(&mut d, "150 %") && says(&mut d, "Unix (LF)") && says(&mut d, "ANSI (1252)"));
        assert!(says(&mut d, "7.405 caracteres"));
        // Si no caben todos, sale lo que más se mira, y entero.
        d.room = MIN;
        d.act(Act::Code(Code { kind: Kind::Utf16Le, mark: false }));
        assert!(says(&mut d, "UTF-16 LE sin BOM") && says(&mut d, "Línea 1, columna 7"));
        assert!(!says(&mut d, "7.405 caracteres"));
        fits(&d.draw().0);
        d.act(Act::Status);
        assert!(!says(&mut d, "UTF-16 LE sin BOM") && !says(&mut d, "Línea 1, columna 7"));
    }

    #[test]
    fn las_pestañas_dicen_cual_es_cual() {
        let mut d = Desk::new();
        d.open("uno\\a.txt", "1");
        d.open("dos\\A.txt", "2");
        d.open("b.txt", "3");
        assert!(says(&mut d, "a.txt") && says(&mut d, "uno") && says(&mut d, "A.txt") && says(&mut d, "dos"));
        assert!(!says(&mut d, "notas"), "solo si hay otra que se llame igual");
        // Un punto en la que tiene algo sin guardar.
        let id = d.n.docs.now().id;
        let dots = |d: &mut Desk| {
            let r = d.find(&Act::Tab(id)).unwrap();
            let is_dot =
                |o: &&Op| matches!(o, Op::Rect { rect, radius, .. } if *radius == 3.0 && r.contains(rect.x, rect.y));
            d.draw().0.ops.iter().filter(is_dot).count()
        };
        assert_eq!(dots(&mut d), 0);
        d.write("x");
        assert_eq!(dots(&mut d), 1);
        d.act(Act::New);
        assert!(says(&mut d, "Sin título"));
        let wide = Mono.text("Sin título", &Font::new("", 13.0, 400)).0;
        assert_eq!(tabs(&d.n, &d.kit()).pop().map(|t| t.1), Some(TAB + wide));
        // El botón de una nueva va detrás de la última, y no se mueve de la ventana aunque haya muchas.
        d.wait(1.0);
        let last = d.n.docs.now().id;
        assert!(d.find(&Act::New).unwrap().x - d.find(&Act::Tab(last)).unwrap().right() < 10.0);
        assert!(d.find(&Act::Menu(Menu::Tabs)).is_none());
        (0..30).for_each(|_| d.act(Act::New));
        for i in [30, 0] {
            d.act(Act::Nth(i));
            d.wait(1.0);
            assert!(d.find(&Act::New).is_some() && d.find(&Act::Menu(Menu::Tabs)).is_some());
        }
    }

    #[test]
    fn cada_pestaña_por_dentro() {
        let mut d = Desk::new();
        paint(&mut d);
        d.moves = true;
        d.open("a.txt", "1");
        // Al ponerse aún no mide nada, y no lleva nada.
        d.act(Act::New);
        let id = d.n.docs.now().id;
        assert!(!says(&mut d, "Sin título") && d.find(&Act::Close(Some(id))).is_none());
        d.wait(1.0);
        assert!(d.find(&Act::Close(Some(id))).is_some());
        // La que se ve se distingue de las demás.
        let (text, dim) = (Some(d.look.text), Some(d.look.dim));
        assert_eq!((color_of(&mut d, "Sin título"), color_of(&mut d, "a.txt")), (text, dim));
        // Un nombre largo no llega a la «x».
        d.open(&"largo".repeat(20), "1");
        d.wait(1.0);
        let close = Act::Close(Some(d.n.docs.now().id));
        let (_, r) = texts(&d.draw().0).into_iter().find(|t| t.0.starts_with("largolargo")).unwrap();
        assert!(r.w > 50.0 && r.right() <= d.find(&close).unwrap().x);
        // Y si no hay sitio para la carpeta, no sale.
        (0..12).for_each(|i| d.open(&format!("carpeta {i}\\b.txt"), "1"));
        d.wait(1.0);
        assert!(says(&mut d, "b.txt") && !says(&mut d, "carpeta 11"));
    }

    #[test]
    fn un_boton_puesto_se_nota() {
        let mut d = Desk::new();
        paint(&mut d);
        d.act(Act::Tool(Tool::Find));
        let (on, off) = (d.look.accent.faded(0.28), d.look.text.faded(0.055));
        let (case, whole) = (d.find(&Act::Case).unwrap(), d.find(&Act::Whole).unwrap());
        // Con un símbolo no hace falta fondo.
        for (name, back) in [("up", false), ("down", true)] {
            let r = d.find(&Act::Seek(back)).unwrap();
            assert!(texts(&d.draw().0).contains(&(glyph(name), r)), "{name}");
        }
        assert_eq!((boxes(&mut d, on), boxes(&mut d, off)), (vec![], vec![case, whole]));
        d.act(Act::Case);
        assert_eq!((boxes(&mut d, on), boxes(&mut d, off)), (vec![case], vec![whole]));
        assert_eq!(color_of(&mut d, "Mayúsculas"), Some(d.look.ink()));
        assert_eq!(color_of(&mut d, "Palabra entera"), Some(d.look.text));
    }

    #[test]
    fn la_que_se_lleva_va_encima() {
        let mut d = Desk::new();
        paint(&mut d);
        (0..3).for_each(|i| d.open(&format!("{i}"), "x"));
        let ids: Vec<u64> = d.n.docs.all().iter().map(|d| d.id).collect();
        let r = d.find(&Act::Tab(ids[0])).unwrap();
        let at = (r.x + 5.0, r.y + 5.0);
        d.n.press(&Act::Tab(ids[0]), at, false, &d.kit());
        d.n.moved((at.0 + 40.0, at.1), &d.kit());
        let (s, acts) = d.draw();
        // Donde se pisan, que no es ahí donde lleva la «x».
        let over = s.at(at.0 + 126.0, r.y + 1.0).and_then(|i| match s.hits[i].command {
            Command::Pick(i) => Some(acts[i].clone()),
            _ => None,
        });
        assert_eq!(over, Some(Act::Tab(ids[0])));
        // Y no se ve la de debajo.
        let ground = d.look.background;
        assert!(boxes(&mut d, ground).contains(&RectF::new(r.x + 40.0, r.y, r.w, r.h)));
    }

    #[test]
    fn lo_que_se_busca() {
        let mut d = Desk::new();
        paint(&mut d);
        d.write("uno dos uno dos uno");
        d.act(Act::Tool(Tool::Find));
        assert!(says(&mut d, "Buscar"), "el campo dice para qué es");
        assert!(says(&mut d, ""), "aún no se busca nada");
        d.write("uno");
        d.wait(1.0);
        assert!(says(&mut d, "1 de 3"), "{:?}", texts(&d.draw().0));
        let found = d.look.accent.faded(0.22);
        assert_eq!(boxes(&mut d, found).len(), 3);
        assert!(!says(&mut d, "Buscar"));
        d.write("z");
        d.wait(1.0);
        assert!(says(&mut d, "No está"));
        d.key("backspace");
        d.act(Act::Tool(Tool::Replace));
        assert!(says(&mut d, "Cambiar por"));
        d.wait(1.0);
        d.act(Act::SwapAll);
        assert!(says(&mut d, "3 cambiadas"), "{:?}", texts(&d.draw().0));
        d.n.seek.focus = None;
        d.n.paste(&"uno ".repeat(MOST + 1), &d.kit());
        d.wait(1.0);
        assert!(says(&mut d, "Más de 20"), "{:?}", texts(&d.draw().0));
        d.act(Act::Tool(Tool::Line));
        assert!(says(&mut d, "de 1"));
        d.n.seek.focus = None;
        d.n.paste(&"\n".repeat(1234), &d.kit());
        assert!(says(&mut d, "de 1.235"));
    }

    #[test]
    fn lo_elegido_se_ve_donde_se_escribe() {
        let mut d = Desk::new();
        paint(&mut d);
        d.act(Act::Tool(Tool::Replace));
        d.write("abc");
        d.key("ctrl+a");
        let picked = d.look.accent.faded(0.38);
        let field = d.n.fit(&d.kit()).fields[WHAT];
        assert_eq!(boxes(&mut d, picked), [RectF::new(field.x, field.y, 24.0, 16.0)]);
        d.key("tab");
        assert_eq!((d.n.seek.focus, boxes(&mut d, picked)), (Some(WITH), vec![]));
    }

    /// Todo lo que se puede llegar a preguntar.
    fn doubts() -> Vec<Doubt> {
        let long = "El proceso no tiene acceso al archivo porque está siendo utilizado por otro proceso. ".repeat(9);
        let other = || Trouble::Other(long.clone());
        let ansi = Code { kind: Kind::Ansi(1252), mark: false };
        let no_write = |t| Doubt::NoWrite(t, "C:\\otra\\aquí.txt".into(), ansi);
        let mut all = vec![Doubt::Unsaved, Doubt::Damaged];
        let no_read = [Trouble::Missing, Trouble::Binary, Trouble::Folder, Trouble::Big, other()];
        all.extend(no_read.map(Doubt::NoRead));
        all.extend([Trouble::Missing, Trouble::Locked, Trouble::Changed, Trouble::Letters, other()].map(no_write));
        all
    }

    #[test]
    fn una_pregunta_tapa_lo_demas_y_cabe() {
        for (doubt, spanish) in doubts().into_iter().flat_map(|q| [(q.clone(), true), (q, false)]) {
            for name in ["a.txt", &"palabras largas y ".repeat(14), &"x".repeat(250)] {
                for room in ROOMS {
                    let mut d = Desk::new();
                    d.open(name, "uno");
                    (d.room, d.n.here.spanish) = (room, spanish);
                    let id = d.n.docs.now().id;
                    let q = Question { id, doubt: doubt.clone() };
                    let answers = q.answers();
                    let kit = d.kit();
                    let mut v = View { kit: &kit, s: Scene::default(), acts: vec![] };
                    v.question(&q, 0, name, spanish);
                    inside(room, &v.s);
                    fits(&v.s);
                    let card = v.card(&q, name, spanish).rect;
                    assert!(card.x >= SIDE && card.y >= SIDE, "{card:?} en {room:?}");
                    for (text, r) in texts(&v.s) {
                        assert!(
                            card.contains(r.x, r.y) && card.contains(r.right(), r.bottom()),
                            "{text} {r:?} {card:?}"
                        );
                    }
                    for a in answers {
                        let i = v.acts.iter().position(|b| *b == Act::Answer(*a)).unwrap();
                        let r = v.s.hits.iter().find(|h| h.command == Command::Pick(i)).unwrap().rect;
                        assert_eq!(v.s.at(r.x + 1.0, r.y + 1.0).map(|i| &v.s.hits[i].command), Some(&Command::Pick(i)));
                    }
                    assert_eq!(v.acts.len(), answers.len() + 1);
                    assert_eq!(v.acts[v.s.at(1.0, 1.0).unwrap()], Act::Veil);
                }
            }
        }
        // Y sale cuando toca, con el nombre del que se trata.
        let mut d = Desk::new();
        d.write("algo");
        d.key("ctrl+w");
        assert!(says(&mut d, "¿Guardar los cambios de «algo»?"));
        assert!(d.find(&Act::Menu(Menu::File)).is_none() && d.find(&Act::Sheet).is_none());
        let save = d.find(&Act::Answer(Answer::Save)).unwrap();
        d.click(Act::Answer(Answer::Cancel));
        assert!(d.answers().is_empty() && d.find(&Act::Sheet).is_some());
        // También si es de otra pestaña, y aunque no tenga nombre.
        let (id, unnamed) = (d.n.docs.now().id, "¿Guardar los cambios de «Sin título»?");
        d.act(Act::New);
        d.write("\n");
        let blank = d.n.docs.now().id;
        for (id, what) in [(id, "¿Guardar los cambios de «algo»?"), (blank, unnamed)] {
            d.act(Act::Nth(if id == blank { 0 } else { 1 }));
            d.act(Act::Close(Some(id)));
            assert!(says(&mut d, what), "{what} {:?}", texts(&d.draw().0));
            d.wait(1.0);
            d.act(Act::Answer(Answer::Cancel));
        }
        d.act(Act::Nth(0));
        // La que vale con Intro se distingue.
        let filled = |d: &mut Desk| {
            let is = |o: &Op| matches!(o, Op::Rect { rect, .. } if *rect == save);
            d.draw().0.ops.iter().find(|o| is(o)).cloned()
        };
        d.look(|k| k.accent = Color { r: 250, g: 0, b: 0, a: 255 });
        d.key("ctrl+w");
        let first = filled(&mut d);
        d.key("right");
        assert!(first.is_some() && first != filled(&mut d));
    }

    #[test]
    fn se_dice_por_que_no_se_puede() {
        for doubt in doubts() {
            let is_plain = matches!(doubt, Doubt::NoRead(_) | Doubt::NoWrite(..));
            for spanish in [true, false] {
                let (what, why) = asked(&doubt, "a.txt", spanish);
                assert!(!what.is_empty() && !why.is_empty(), "{doubt:?}");
                // Si no se puede hacer nada, no hay nada que cancelar.
                let answers = Question { id: 1, doubt: doubt.clone() }.answers();
                let cancel = if spanish { "Cancelar" } else { "Cancel" };
                assert_eq!(answer(Answer::Cancel, &doubt, spanish) == cancel, answers.len() > 1, "{doubt:?}");
                assert!(is_plain || answers.len() > 1);
            }
        }
        // Lo mismo se llama de otra manera según lo que se vaya a hacer.
        let anyway = |d: Doubt| answer(Answer::Anyway, &d, true);
        let write = Doubt::NoWrite(Trouble::Changed, "a".into(), Code::default());
        let read = Doubt::NoRead(Trouble::Binary);
        assert_eq!([read, write, Doubt::Damaged].map(anyway), ["Abrir igual", "Guardar lo mío", "Guardar igual"]);
        let why = |t| asked(&Doubt::NoRead(t), "a.txt", true).1;
        assert_eq!((why(Trouble::Folder), why(Trouble::Big)), ("Es una carpeta.".into(), "Mide más de 1 GB.".into()));
        let locked = Doubt::NoWrite(Trouble::Locked, "C:\\a.txt".into(), Code::default());
        assert_eq!(asked(&locked, "b.txt", true), ("No se puede guardar «a.txt»".into(), "Es de solo lectura.".into()));
    }

    #[test]
    fn cada_respuesta_se_llama_de_otra_manera() {
        for spanish in [true, false] {
            for doubt in doubts() {
                let q = Question { id: 1, doubt };
                let mut names: Vec<_> = q.answers().iter().map(|a| answer(*a, &q.doubt, spanish)).collect();
                let n = names.len();
                names.sort();
                names.dedup();
                assert_eq!(names.len(), n, "{names:?}");
                assert!(names.iter().all(|n| !n.is_empty()));
            }
        }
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
    }

    #[test]
    fn los_nombres_largos_se_acortan_por_el_medio() {
        assert_eq!(short("a.txt"), "a.txt");
        let name = short(&format!("{}fin.txt", "ñ".repeat(200)));
        assert_eq!(name.chars().count(), NAME);
        assert!(name.starts_with("ññññ") && name.contains('…') && name.ends_with("fin.txt"));
        for n in [NAME - 1, NAME, NAME + 1] {
            let (name, is_whole) = ("ñ".repeat(n), n <= NAME);
            assert_eq!((short(&name) == name, short(&name).chars().count()), (is_whole, n.min(NAME)));
        }
        // Así, en una pregunta se ve de qué tipo es.
        let what = asked(&Doubt::Unsaved, &format!("{}fin.txt", "ñ".repeat(200)), true).0;
        assert!(what.contains("…") && what.ends_with("fin.txt»?"), "{what}");
    }

    #[test]
    fn los_miles_van_separados() {
        let all = [0, 12, 123, 1234, 123456, 1234567].map(|n| grouped(n, Some('.')));
        assert_eq!(all, ["0", "12", "123", "1.234", "123.456", "1.234.567"]);
        assert_eq!(grouped(1234567, None), "1234567");
    }

    #[test]
    fn mientras_se_abre() {
        let mut d = Desk::new();
        d.n.open(vec!["C:\\grande.txt".into()]);
        d.step();
        assert!(!says(&mut d, "Abriendo «grande.txt»…"));
        d.now += 1.0;
        d.step();
        assert!(says(&mut d, "Abriendo «grande.txt»…"));
        assert!(d.find(&Act::Sheet).is_some());
        let docs::Ask::Read { turn, .. } = d.n.docs.asks.remove(0) else { panic!() };
        d.n.docs.read(turn, Err(Trouble::Other("Acceso denegado.".into())));
        d.step();
        assert!(says(&mut d, "No se puede abrir «grande.txt»") && says(&mut d, "Acceso denegado."));
        // De un nombre muy largo se ve de qué tipo es.
        let mut d = Desk::new();
        d.n.open(vec![format!("C:\\{}.log", "ñ".repeat(200))]);
        d.step();
        d.now += 1.0;
        d.step();
        let seen = texts(&d.draw().0);
        let what = seen.iter().find(|t| t.0.starts_with("Abriendo")).unwrap();
        assert!(what.0.chars().count() < 80 && what.0.ends_with(".log»…"), "{}", what.0);
    }

    #[test]
    fn el_cursor_esta_donde_se_escribe() {
        let mut d = Desk::new();
        d.look(|k| k.text = Color { r: 9, g: 9, b: 9, a: 255 });
        d.write("ab");
        d.key("enter");
        d.write("ab");
        let carets = |d: &mut Desk| {
            let is =
                |o: &&Op| matches!(o, Op::Rect { rect, color, .. } if rect.w == 1.0 && color.r == 9 && color.a == 255);
            let rect = |o: &Op| if let Op::Rect { rect, .. } = o { *rect } else { RectF::default() };
            d.draw().0.ops.iter().filter(is).map(rect).collect::<Vec<_>>()
        };
        let sheet = d.n.fit(&d.kit()).sheet;
        assert_eq!(carets(&mut d), [RectF::new(sheet.x + 20.0, sheet.y + 20.0, 1.0, 20.0)]);
        assert_eq!(d.n.caret(&d.kit()), Some(carets(&mut d)[0]));
        d.key("ctrl+f");
        d.write("abc");
        let field = d.n.fit(&d.kit()).fields[WHAT];
        assert_eq!(carets(&mut d), [RectF::new(field.x + 24.0, field.y, 1.0, 16.0)]);
        assert_eq!(d.n.caret(&d.kit()), Some(carets(&mut d)[0]));
        d.act(Act::Tool(Tool::Replace));
        assert_eq!(carets(&mut d).len(), 1);
        d.n.front = false;
        assert!(carets(&mut d).is_empty());
        d.n.front = true;
        d.keys("esc ctrl+w");
        assert!(carets(&mut d).is_empty(), "hay una pregunta delante");
    }
}
