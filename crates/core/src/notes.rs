//! El bloc de notas: lo que hacen en él el teclado, el ratón y los menús. Lo que solo sabe hacer Windows
//! se le encarga a quien lo usa, en [`Notes::asks`] y en [`Docs::asks`].

use crate::docs::{Answer, Doc, Docs, Doubt, Question, Trouble};
use crate::keys::Chord;
use crate::notes_menu::{self, Act, Menu};
use crate::notes_view::{self, Parts};
use crate::pad::Pad;
use crate::page::{Move, Shape, Typist};
use crate::panels::Look;
use crate::paper::Paper;
use crate::seek::{LINE, Seek, Tool, WITH, only};
use crate::spell::{Mark, Spell};
use crate::strip::Strip;
use crate::ui::{Font, Measure, RectF};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Lo que se puede alejar y acercar, en %, y cuánto cada vez.
const ZOOM: (u16, u16) = (10, 500);
const STEP: u16 = 10;
/// Los archivos que se recuerdan.
const RECENT: usize = 10;
/// Los segundos sin hacer nada tras los que el cursor deja de parpadear, y los que tiene que tardar un
/// archivo en abrirse para decir que se está abriendo.
const REST: f64 = 5.0;
const SLOW: f64 = 0.3;
/// Una pregunta que sale sola no hace caso al teclado hasta que se deja de teclear este tiempo.
const RUSH: f64 = 0.5;
/// Lo no guardado se apunta aparte a los dos segundos, y si es mucho, a uno por cada tantos bytes: se
/// escribe entero cada vez.
const PAUSE: f64 = 2.0;
const PER_SECOND: f64 = 1e6;
/// Si no se ha podido, no se vuelve a intentar hasta que pasa este tiempo.
const AGAIN: f64 = 30.0;
/// Lo que puede haberse movido el ratón entre dos clics seguidos, en puntos.
const NEAR: f32 = 4.0;
/// Lo que tarda algo en llegar a su sitio, en segundos: una página o una pestaña, y lo que mueve la rueda.
const SLIDE: f32 = 0.2;
const GLIDE: f32 = 0.24;
/// Lo que corre la tira de pestañas con cada muesca de la rueda, en puntos.
const NOTCH: f32 = 80.0;
/// Lo que se mira, en bytes, buscando el hueco que hay antes de una palabra repetida.
const GAP: usize = 200;

/// Con qué se mide y se escribe, y qué hora es.
pub struct Kit<'a> {
    /// Quien coloca las letras de la hoja, y las de los campos.
    pub page: &'a dyn Typist,
    pub field: &'a dyn Typist,
    pub measure: &'a dyn Measure,
    pub look: &'a Look,
    pub scale: f32,
    /// Lo que mide la ventana, en puntos.
    pub room: (f32, f32),
    pub now: f64,
    /// Las cosas llegan a su sitio poco a poco.
    pub moves: bool,
}

impl Kit<'_> {
    fn seconds(&self, long: f32) -> f32 {
        if self.moves { long } else { 0.0 }
    }

    /// El píxel entero más cercano.
    pub(crate) fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
}

/// Cómo se hacen las cosas en este equipo.
pub struct Here {
    pub spanish: bool,
    /// La codificación de antes de Unicode.
    pub ansi: u16,
    /// Con qué se separan los miles.
    pub group: Option<char>,
    /// La hora y la fecha de ahora.
    pub date: fn() -> String,
    /// Lo más que puede pasar entre dos clics seguidos, y lo que tarda el cursor en apagarse o encenderse
    /// si parpadea, en segundos.
    pub double: f64,
    pub blink: Option<f64>,
}

/// Lo que se elige una vez y se recuerda.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Lo que no cabe a lo ancho sigue debajo.
    pub wrap: bool,
    pub status: bool,
    /// En %.
    pub zoom: u16,
    pub family: String,
    /// En puntos de imprenta.
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    /// Lo que no se guarda sigue ahí la próxima vez.
    pub keep: bool,
    /// Se recuerdan los archivos que se abren, y cuáles han sido, el último primero.
    pub recents: bool,
    pub recent: Vec<String>,
    /// Se subraya lo mal escrito, menos en los archivos que son para programas.
    pub spell: bool,
    pub paper: Paper,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            wrap: true,
            status: true,
            zoom: 100,
            family: "Consolas".into(),
            size: 11.0,
            weight: 400,
            italic: false,
            keep: true,
            recents: true,
            recent: vec![],
            spell: true,
            paper: Paper::default(),
        }
    }
}

impl Prefs {
    /// La letra de la hoja.
    pub fn font(&self) -> Font {
        let size = self.size * 4.0 / 3.0 * f32::from(self.zoom) / 100.0;
        Font { italic: self.italic, ..Font::new(&self.family, size, self.weight) }
    }

    /// Lo mismo con todo en su sitio: el archivo del que sale lo puede cambiar cualquiera.
    pub fn tidy(mut self) -> Self {
        let usual = Self::default();
        self.zoom = self.zoom.clamp(ZOOM.0, ZOOM.1);
        self.size = if self.size.is_finite() { self.size.clamp(1.0, 500.0) } else { usual.size };
        self.weight = self.weight.clamp(1, 1000);
        if self.family.trim().is_empty() {
            self.family = usual.family;
        }
        let recent = std::mem::take(&mut self.recent);
        if self.recents {
            recent.into_iter().rev().filter(|p| !p.is_empty()).for_each(|p| self.used(p));
        }
        self.paper = self.paper.tidy();
        self
    }

    /// Pone un archivo el primero de los que se han abierto.
    fn used(&mut self, path: String) {
        self.forget(&path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT);
    }

    /// Windows no distingue mayúsculas en los nombres.
    fn forget(&mut self, path: &str) {
        let path = path.to_lowercase();
        self.recent.retain(|p| p.to_lowercase() != path);
    }
}

/// Lo que hay que pedirle a Windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Copy(String),
    /// Lo mismo y, si se ha podido, [`Notes::cut`].
    Cut(String),
    /// Lo que haya copiado, para [`Notes::paste`].
    Paste,
    Menu(Menu),
    /// Preguntar qué archivos se abren, para [`Notes::open`].
    Open,
    /// Preguntar con qué letra se escribe, para [`Notes::adjust`].
    Font,
    Print,
    /// Preguntar cómo sale en papel, para [`Notes::adjust`].
    Setup,
    /// Abrir otra ventana.
    Window,
    /// Enseñar un archivo en su carpeta.
    Folder(String),
    /// Guardar los ajustes.
    Prefs,
    /// Escribir lo que dé [`Docs::keep`].
    Keep,
    /// Mirar cómo están escritos estos trozos, para [`Spell::answer`], o [`Spell::lose`] si no hay con qué.
    Check(Vec<String>),
    /// Con qué se podría cambiar esta palabra, para [`Notes::suggested`].
    Suggest(String),
    /// Añadirla al diccionario de Windows.
    Learn(String),
    /// Enseñar los idiomas de Windows.
    Tongues,
}

/// Lo que se tiene cogido con el ratón.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Grip {
    #[default]
    None,
    /// La hoja, o un campo.
    Pad(Option<usize>),
    /// La marca de una barra, y a cuánto de su principio se cogió.
    Down(f32),
    Across(f32),
    Tab,
}

/// Los clics que van seguidos.
#[derive(Default)]
struct Taps {
    on: Option<Act>,
    at: (f32, f32),
    when: f64,
    many: u8,
}

/// La palabra marcada a la que se ha apuntado para sacar su menú.
pub(crate) struct Aim {
    /// De qué texto es, y en qué parte.
    stamp: u64,
    pub mark: Mark,
    word: String,
    /// Con qué se puede cambiar, cuando se sabe.
    pub ideas: Option<Vec<String>>,
}

pub struct Notes {
    pub docs: Docs,
    pub seek: Seek,
    pub strip: Strip,
    pub spell: Spell,
    pub prefs: Prefs,
    pub here: Here,
    pub asks: Vec<Ask>,
    /// La ventana está delante de las demás.
    pub front: bool,
    pub(crate) keys: Vec<(Chord, Act)>,
    grip: Grip,
    taps: Taps,
    /// Lo que ha girado la rueda con Ctrl sin llegar a un paso.
    turned: f32,
    /// La pregunta que se ve, y cuál de sus respuestas vale con Intro.
    asked: Option<Question>,
    mark: usize,
    /// Cuándo se contestó a una con el ratón.
    replied: f64,
    /// Cuándo se hizo algo por última vez.
    awake: f64,
    /// Desde cuándo falta algo por apuntar aparte, y cuándo toca hacerlo.
    unkept: Option<(f64, f64)>,
    /// Desde cuándo se está leyendo lo que se ve.
    waits: Option<f64>,
    /// Qué documento se veía la última vez.
    shown: u64,
    aimed: Option<Aim>,
}

/// La carpeta en la que está un archivo, y su nombre.
pub(crate) fn name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

pub(crate) fn folder_of(path: &str) -> &str {
    let folder = path.strip_suffix(name_of(path)).unwrap_or_default();
    name_of(folder.trim_end_matches(['\\', '/']))
}

/// Como espera un texto copiado cualquier otro programa.
fn crlf(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut last = '\0';
    for c in t.chars() {
        match c {
            '\n' if last == '\r' => {}
            '\r' | '\n' => out.push_str("\r\n"),
            c => out.push(c),
        }
        last = c;
    }
    out
}

const BACK: u16 = 0x08;
const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const DELETE: u16 = 0x2E;
const PAGE_UP: u16 = 0x21;
const PAGE_DOWN: u16 = 0x22;
const LEFT: u16 = 0x25;
const UP: u16 = 0x26;
const RIGHT: u16 = 0x27;
const DOWN: u16 = 0x28;

/// A dónde lleva el cursor una tecla.
fn motion(vk: u16, ctrl: bool) -> Option<Move> {
    let (alone, with_ctrl) = match vk {
        LEFT => (Move::Left, Move::WordLeft),
        RIGHT => (Move::Right, Move::WordRight),
        UP => (Move::Rows(-1), Move::Above),
        DOWN => (Move::Rows(1), Move::Below),
        0x24 => (Move::Home, Move::Top),
        0x23 => (Move::End, Move::Bottom),
        _ => return None,
    };
    Some(if ctrl { with_ctrl } else { alone })
}

/// Un sitio de la ventana, contando desde la esquina de un hueco.
fn within(r: &RectF, at: (f32, f32)) -> (f32, f32) {
    (at.0 - r.x, at.1 - r.y)
}

impl Notes {
    /// `seed` es para [`Docs::new`].
    pub fn new(prefs: Prefs, here: Here, seed: u64) -> Self {
        let mut docs = Docs::new(seed);
        docs.keeps = prefs.keep;
        Self {
            shown: docs.now().id,
            docs,
            seek: Seek::default(),
            strip: Strip::default(),
            spell: Spell::default(),
            prefs,
            here,
            asks: vec![],
            front: false,
            keys: notes_menu::keys(),
            grip: Grip::None,
            taps: Taps::default(),
            turned: 0.0,
            asked: None,
            mark: 0,
            replied: f64::NEG_INFINITY,
            awake: 0.0,
            unkept: None,
            waits: None,
            aimed: None,
        }
    }

    pub fn say(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.here.spanish { es } else { en }
    }

    /// El documento que se ve.
    pub fn doc(&self) -> &Doc {
        &self.docs.all()[self.docs.at()]
    }

    /// El hueco en el que se escribe: la hoja, o un campo.
    pub fn pad(&self) -> &Pad {
        self.seek.focus.map_or(&self.doc().pad, |i| &self.seek.fields[i])
    }

    /// Cómo se llama un documento.
    pub fn name(&self, name: &str) -> String {
        if name.is_empty() { self.say("Sin título", "Untitled").into() } else { name.into() }
    }

    pub fn title(&self) -> String {
        let d = self.doc();
        let mark = if d.is_clean() { "" } else { "*" };
        format!("{mark}{} - {}", self.name(&d.name()), self.say("Bloc de notas", "Notepad"))
    }

    /// La pregunta que hay que contestar antes de seguir, y cuál de sus respuestas vale con Intro.
    pub fn asked(&self) -> Option<(&Question, usize)> {
        self.asked.as_ref().map(|q| (q, self.mark))
    }

    /// Unos ajustes nuevos: los que ha dejado otra ventana, o los que se acaban de elegir.
    pub fn adjust(&mut self, prefs: Prefs) {
        self.prefs = prefs.tidy();
        self.docs.keeps = self.prefs.keep;
    }

    /// Lo que se pidió con [`Ask::Keep`] no se ha podido escribir. `gone` es lo que sigue sobrando.
    pub fn not_kept(&mut self, gone: Vec<String>, now: f64) {
        self.docs.not_kept(gone);
        self.unkept = Some((now + AGAIN - PAUSE, now + AGAIN));
    }

    pub fn open(&mut self, paths: Vec<String>) {
        self.docs.open(paths);
        self.seek.focus = None;
    }

    fn place(&self, id: Option<u64>) -> Option<usize> {
        id.map_or(Some(self.docs.at()), |id| self.docs.place(id))
    }

    fn path(&self, id: Option<u64>) -> Option<String> {
        self.docs.all()[self.place(id)?].path.clone()
    }

    /// Dónde va cada cosa. Deja la hoja y los campos con lo que les cabe.
    pub fn fit(&mut self, kit: &Kit) -> Parts {
        let p = notes_view::parts(self, kit);
        let shape = |r: &RectF, t: &dyn Typist, wrap: bool, font: &Font| {
            let (row, letter) = t.size();
            let high = (r.h * kit.scale).round() as i32;
            Shape { wide: r.w, letter, high, row, scale: kit.scale, wrap, font: stamp(font) }
        };
        let [page, field] = self.fonts(kit.look);
        self.docs.now().pad.fit(shape(&p.sheet, kit.page, self.prefs.wrap, &page));
        for (f, r) in self.seek.fields.iter_mut().zip(&p.fields) {
            f.fit(shape(r, kit.field, false, &field));
        }
        p
    }

    /// La letra de la hoja y la de los campos.
    pub fn fonts(&self, k: &Look) -> [Font; 2] {
        [self.prefs.font(), k.font(13.0, 400)]
    }

    /// Se pone al día con lo que haya pasado.
    fn look_again(&mut self, kit: &Kit) {
        let now = kit.now;
        let used = std::mem::take(&mut self.docs.used);
        if self.prefs.recents && !used.is_empty() {
            used.into_iter().for_each(|path| self.prefs.used(path));
            self.asks.push(Ask::Prefs);
        }
        for id in std::mem::take(&mut self.docs.opened) {
            self.log(id);
        }
        let id = self.docs.now().id;
        if id != self.shown {
            // Cambiar de pestaña es para escribir en ella.
            self.let_go(kit);
            (self.shown, self.seek.focus, self.awake) = (id, None, now);
        }
        if self.asked.as_ref() != self.docs.question() {
            self.let_go(kit);
            (self.asked, self.mark, self.awake) = (self.docs.question().cloned(), 0, now);
        }
        self.waits = if self.docs.now().is_ready() { None } else { self.waits.or(Some(now)) };
        let Some(size) = self.docs.unkept() else { return self.unkept = None };
        let since = self.unkept.map_or(now, |u| u.0);
        let due = since + PAUSE.max(size as f64 / PER_SECOND);
        self.unkept = (now < due).then_some((since, due));
        if now >= due {
            self.asks.push(Ask::Keep);
        }
    }

    /// Un archivo que empieza por «.LOG» es un diario: al abrirlo se apunta la hora al final.
    fn log(&mut self, id: u64) {
        let date = format!("\r\n{}\r\n", (self.here.date)());
        let Some(d) = self.docs.get(id) else { return };
        let w = &mut d.pad.writer;
        if w.text().read(w.text().line(0)) == ".LOG" {
            let end = w.text().len();
            w.pick(end..end);
            w.put(&date);
        }
    }

    /// Hace algo en donde se está escribiendo.
    fn edit(&mut self, kit: &Kit, f: impl FnOnce(&mut Pad, &dyn Typist)) {
        self.fit(kit);
        self.awake = kit.now;
        let d = self.docs.now();
        match self.seek.focus {
            Some(i) => {
                f(&mut self.seek.fields[i], kit.field);
                self.seek.changed(&mut d.pad, kit.page);
            }
            None if d.is_ready() => f(&mut d.pad, kit.page),
            None => {}
        }
    }

    /// Lo mismo con la hoja, aunque se esté escribiendo en la barra de buscar.
    fn find(&mut self, kit: &Kit, f: impl FnOnce(&mut Seek, &mut Pad, &dyn Typist)) {
        self.fit(kit);
        let d = self.docs.now();
        if d.is_ready() {
            f(&mut self.seek, &mut d.pad, kit.page);
        }
    }

    pub fn act(&mut self, a: Act, kit: &Kit) {
        self.look_again(kit);
        if self.asked.is_some() && !matches!(a, Act::Answer(_)) {
            return;
        }
        self.awake = kit.now;
        let (at, len) = (self.docs.at(), self.docs.all().len());
        match a {
            Act::New => self.docs.add(),
            Act::Window => self.asks.push(Ask::Window),
            Act::Open => self.asks.push(Ask::Open),
            Act::Recent(path) => self.open(vec![path]),
            Act::Forget => self.set(|p| p.recent.clear()),
            Act::Recents => self.set(|p| {
                p.recents ^= true;
                p.recent.clear();
            }),
            Act::Save(id) => {
                if let Some(i) = self.place(id) {
                    self.docs.save(i);
                }
            }
            Act::SaveAs => self.docs.save_as(at),
            Act::SaveAll => self.docs.save_all(),
            Act::Print if !self.docs.now().is_ready() => {}
            Act::Print => self.asks.push(Ask::Print),
            Act::Setup => self.asks.push(Ask::Setup),
            Act::Folder(id) => self.asks.extend(self.path(id).map(Ask::Folder)),
            Act::Path(id) => self.asks.extend(self.path(id).map(Ask::Copy)),
            Act::Close(id) => {
                if let Some(i) = self.place(id) {
                    self.docs.close(i..i + 1, None);
                }
            }
            Act::CloseOthers(id) => self.docs.close(0..len, self.docs.place(id)),
            Act::CloseAfter(id) => self.docs.close(self.docs.place(id).map_or(len, |i| i + 1)..len, None),
            Act::Reopen => self.docs.reopen(),
            Act::Quit => self.docs.quit(self.docs.keeps),
            Act::Tab(id) => {
                if let Some(i) = self.docs.place(id) {
                    self.docs.show(i);
                }
            }
            Act::Turn(on) => self.docs.show((at + if on { 1 } else { len - 1 }) % len),
            Act::Nth(8) => self.docs.show(len - 1),
            Act::Nth(n) => self.docs.show(if n < len { n } else { at }),
            Act::Undo => self.edit(kit, Pad::undo),
            Act::Redo => self.edit(kit, Pad::redo),
            Act::Cut | Act::Copy => {
                let w = &self.pad().writer;
                let text = crlf(&w.text().read(w.picked()));
                if !text.is_empty() {
                    self.asks.push(if a == Act::Cut { Ask::Cut(text) } else { Ask::Copy(text) });
                }
            }
            Act::Paste => self.asks.push(Ask::Paste),
            Act::Erase => self.cut(kit),
            Act::All => self.edit(kit, |p, _| p.all()),
            Act::Date if self.seek.focus.is_none() => {
                let date = (self.here.date)();
                self.edit(kit, |p, t| p.put(&date, t));
            }
            Act::Tool(tool) => self.show_tool(tool, kit),
            Act::CloseTool => self.seek.close(),
            Act::Seek(_) if self.seek.is_idle() => self.show_tool(Tool::Find, kit),
            Act::Seek(on) => self.find(kit, |s, p, t| s.go(on, p, t)),
            Act::Swap => self.find(kit, Seek::swap),
            Act::SwapAll => self.find(kit, Seek::swap_all),
            Act::Go => self.find(kit, Seek::to_line),
            Act::Case | Act::Whole => {
                let s = &mut self.seek;
                *(if a == Act::Case { &mut s.case } else { &mut s.whole }) ^= true;
                self.find(kit, Seek::changed);
            }
            Act::Zoom(by) => {
                let now = self.prefs.zoom;
                self.zoom(match by {
                    0 => 100,
                    1.. => (now / STEP + 1) * STEP,
                    _ => now.div_ceil(STEP) * STEP - STEP,
                });
            }
            Act::ZoomTo(to) => self.zoom(to),
            Act::Wrap => self.set(|p| p.wrap ^= true),
            Act::Status => self.set(|p| p.status ^= true),
            Act::Font => self.asks.push(Ask::Font),
            Act::Keep => {
                self.set(|p| p.keep ^= true);
                self.docs.keeps = self.prefs.keep;
                self.asks.push(Ask::Keep);
            }
            Act::Eol(eol) => self.find(kit, |_, p, t| p.set_eol(eol, t)),
            Act::Code(code) => {
                let d = self.docs.now();
                d.code = if d.is_ready() { code } else { d.code };
            }
            Act::ReadAs(kind) => self.docs.read_as(kind),
            Act::Settle(reload) => self.docs.settle(reload),
            // Con dos clics seguidos se contestaría también a la siguiente, sin haberla leído.
            Act::Answer(a) if kit.now - self.replied >= self.here.double => {
                self.replied = kit.now;
                self.answer(a);
            }
            Act::Menu(m) => self.asks.push(Ask::Menu(m)),
            Act::Spell => {
                let is_on = !self.is_spelled();
                let d = self.docs.now();
                // En un texto se elige para todos; en lo que es para un programa, solo para él.
                d.spell = (!d.is_prose()).then_some(is_on);
                if d.spell.is_none() {
                    self.set(|p| p.spell = is_on);
                }
            }
            Act::Fix(new) => {
                if let Some(a) = self.take_aim() {
                    let text = self.docs.now().pad.writer.text();
                    let mut r = a.mark.at;
                    if a.mark.twice {
                        // Con el hueco que la separa de la de antes.
                        let before = text.read(text.near(r.start.saturating_sub(GAP))..r.start);
                        r.start -= before.len() - before.trim_end().len();
                    }
                    self.find(kit, |_, p, t| p.put_in(r, &new, t));
                }
            }
            Act::Learn | Act::Skip => {
                if let Some(aim) = self.take_aim() {
                    self.spell.accept(&aim.word, aim.mark.twice);
                    self.asks.extend((a == Act::Learn).then_some(Ask::Learn(aim.word)));
                }
            }
            Act::Tongues => self.asks.push(Ask::Tongues),
            Act::Date | Act::Answer(_) => {}
            Act::Sheet | Act::Field(_) | Act::Down | Act::Across | Act::Strip | Act::Veil => {}
        }
    }

    /// Cambia los ajustes.
    fn set(&mut self, f: impl FnOnce(&mut Prefs)) {
        f(&mut self.prefs);
        self.asks.push(Ask::Prefs);
    }

    fn zoom(&mut self, to: u16) {
        self.set(|p| p.zoom = to.clamp(ZOOM.0, ZOOM.1));
    }

    fn show_tool(&mut self, tool: Tool, kit: &Kit) {
        self.fit(kit);
        self.seek.open(tool, &self.docs.now().pad, kit.field);
    }

    /// Lo que se teclea.
    pub fn write(&mut self, text: &str, kit: &Kit) {
        self.look_again(kit);
        if self.asked.is_some() { self.initial(text, kit) } else { self.put(text, Pad::write, kit) }
    }

    pub fn paste(&mut self, text: &str, kit: &Kit) {
        self.look_again(kit);
        if self.asked.is_none() {
            self.put(text, Pad::put, kit);
        }
    }

    fn put(&mut self, text: &str, how: fn(&mut Pad, &str, &dyn Typist), kit: &Kit) {
        let text = self.seek.focus.map_or(Cow::Borrowed(text), |i| only(i, text).into());
        if !text.is_empty() {
            self.edit(kit, |p, t| how(p, &text, t));
        }
    }

    /// Quita lo elegido, que ya está copiado o no hace falta.
    pub fn cut(&mut self, kit: &Kit) {
        if !self.pad().writer.picked().is_empty() {
            self.edit(kit, |p, t| p.erase(Move::Right, t));
        }
    }

    /// Se pulsa una tecla. Devuelve si servía para algo: las letras llegan después, en [`Notes::write`].
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, kit: &Kit) -> bool {
        self.look_again(kit);
        if self.asked.is_some() {
            return self.reply(vk, shift, kit);
        }
        let chord = notes_menu::chord(vk, ctrl, shift, alt);
        if let Some(a) = self.keys.iter().find(|k| k.0 == chord).map(|k| k.1.clone()) {
            self.act(a, kit);
            return true;
        }
        if alt {
            return false;
        }
        match (vk, self.seek.focus) {
            (ESC, _) if self.grip != Grip::None => self.let_go(kit),
            (ESC, _) if self.seek.tool.is_some() => self.seek.close(),
            (ENTER, None) => self.put("\n", Pad::write, kit),
            (ENTER, Some(LINE)) => self.act(Act::Go, kit),
            (ENTER, Some(WITH)) => self.act(Act::Swap, kit),
            (ENTER, Some(_)) => self.act(Act::Seek(!shift), kit),
            (TAB, None) => self.put("\t", Pad::write, kit),
            (TAB, Some(_)) => self.seek.next(&self.docs.now().pad, kit.field),
            (BACK, _) => self.edit(kit, |p, t| p.erase(if ctrl { Move::WordLeft } else { Move::Left }, t)),
            (DELETE, _) => self.edit(kit, |p, t| p.erase(if ctrl { Move::WordRight } else { Move::Right }, t)),
            (PAGE_UP | PAGE_DOWN, None) => {
                let seconds = kit.seconds(SLIDE);
                self.edit(kit, |p, t| p.turn(vk == PAGE_DOWN, shift, kit.now, seconds, t));
            }
            _ => {
                let Some(m) = motion(vk, ctrl) else { return false };
                self.edit(kit, |p, t| p.go(m, shift, t));
            }
        }
        true
    }

    /// Las teclas con una pregunta delante.
    fn reply(&mut self, vk: u16, shift: bool, kit: &Kit) -> bool {
        let n = self.asked.as_ref().map_or(1, |q| q.answers().len());
        match vk {
            LEFT | UP => self.mark = (self.mark + n - 1) % n,
            TAB if shift => self.mark = (self.mark + n - 1) % n,
            RIGHT | DOWN | TAB => self.mark = (self.mark + 1) % n,
            ENTER => self.choose(self.mark, kit),
            ESC if !self.is_rushed(kit.now) => self.answer(Answer::Cancel),
            _ => return false,
        }
        true
    }

    /// Las letras, igual: la inicial de una respuesta, o un espacio para la que está marcada. Si hay varias
    /// que empiezan así, pasa de una a otra.
    fn initial(&mut self, text: &str, kit: &Kit) {
        let Some(q) = &self.asked else { return };
        let same = |i: &usize| {
            let first = notes_view::answer(q.answers()[*i], &q.doubt, self.here.spanish).chars().next();
            first.is_some_and(|c| c.to_lowercase().eq(text.chars().flat_map(char::to_lowercase)))
        };
        let n = q.answers().len();
        let all: Vec<_> = (1..=n).map(|i| (self.mark + i) % n).filter(same).collect();
        match all[..] {
            _ if text == " " => self.choose(self.mark, kit),
            [only] => self.choose(only, kit),
            [next, ..] => (self.mark, self.awake) = (next, kit.now),
            [] => self.awake = kit.now,
        }
    }

    fn choose(&mut self, i: usize, kit: &Kit) {
        let all = self.asked.as_ref().map_or(&[][..], Question::answers);
        if let Some(a) = all.get(i).filter(|_| !self.is_rushed(kit.now)) {
            self.answer(*a);
        }
    }

    /// Una pregunta que sale sola no se contesta con lo que se estuviera tecleando.
    fn is_rushed(&mut self, now: f64) -> bool {
        let doubt = self.asked.as_ref().map(|q| &q.doubt);
        let is_sudden = matches!(doubt, Some(Doubt::NoRead(_) | Doubt::NoWrite(..)));
        now - std::mem::replace(&mut self.awake, now) < RUSH && is_sudden
    }

    fn answer(&mut self, a: Answer) {
        // El que no está y no se quiere crear sobra en la lista.
        if let Some(Question { id, doubt: Doubt::NoRead(Trouble::Missing) }) = self.asked
            && a == Answer::Cancel
            && let Some(path) = self.path(Some(id))
        {
            self.set(|p| p.forget(&path));
        }
        self.docs.answer(a);
    }

    /// Suelta lo que se tuviera cogido con el ratón, sin hacer nada con ello.
    fn let_go(&mut self, kit: &Kit) {
        match std::mem::take(&mut self.grip) {
            Grip::Pad(Some(i)) => self.seek.fields[i].let_go(),
            Grip::Pad(None) => {
                if let Some(d) = self.docs.get(self.shown) {
                    d.pad.let_go();
                }
            }
            Grip::Tab => self.strip.release(kit.now, kit.seconds(SLIDE)),
            Grip::Down(_) | Grip::Across(_) | Grip::None => {}
        }
    }

    /// Cuántos clics van seguidos.
    fn tap(&mut self, on: &Act, at: (f32, f32), now: f64) -> u8 {
        let t = &self.taps;
        let is_near = (at.0 - t.at.0).hypot(at.1 - t.at.1) <= NEAR;
        let goes_on = t.on.as_ref() == Some(on) && is_near && now - t.when <= self.here.double;
        let many = if goes_on { t.many % 3 + 1 } else { 1 };
        self.taps = Taps { on: Some(on.clone()), at, when: now, many };
        many
    }

    /// Se aprieta el botón en un sitio de la ventana, encima de algo. Devuelve si lo que importa es dónde,
    /// y lo que venga hasta soltarlo es de [`Notes::moved`]. Si no, al soltarlo es un clic: [`Notes::act`].
    pub fn press(&mut self, on: &Act, at: (f32, f32), shift: bool, kit: &Kit) -> bool {
        self.look_again(kit);
        if self.asked.is_some() {
            return *on == Act::Veil;
        }
        let many = self.tap(on, at, kit.now);
        let p = self.fit(kit);
        self.awake = kit.now;
        match *on {
            Act::Sheet => {
                (self.seek.focus, self.grip) = (None, Grip::Pad(None));
                self.docs.now().pad.press(within(&p.sheet, at), many, shift, kit.page);
            }
            Act::Field(i) => {
                self.seek.enter(i, &self.docs.now().pad);
                self.seek.fields[i].press(within(&p.fields[i], at), many, shift, kit.field);
                self.grip = Grip::Pad(Some(i));
            }
            Act::Down => {
                let mark = self.marks(&p, kit).0;
                self.grip = Grip::Down(if mark.contains(mark.x, at.1) { at.1 - mark.y } else { mark.h / 2.0 });
                self.moved(at, kit);
            }
            Act::Across => {
                let mark = self.marks(&p, kit).1;
                self.grip = Grip::Across(if mark.contains(at.0, mark.y) { at.0 - mark.x } else { mark.w / 2.0 });
                self.moved(at, kit);
            }
            Act::Tab(id) => {
                self.act(Act::Tab(id), kit);
                self.look_again(kit);
                self.strip.grab(id, at.0 - p.strip.x, kit.now);
                self.grip = Grip::Tab;
            }
            Act::Strip => {
                if many == 2 {
                    self.docs.add();
                }
            }
            _ => return false,
        }
        true
    }

    /// Las marcas de las dos barras: la de abajo y la de los lados. Si no hacen falta, no miden nada.
    pub(crate) fn marks(&mut self, p: &Parts, kit: &Kit) -> (RectF, RectF) {
        let v = self.docs.now().pad.view(kit.page);
        notes_view::marks(p, v.bar(), v.across())
    }

    /// Se mueve el ratón con el botón apretado.
    pub fn moved(&mut self, at: (f32, f32), kit: &Kit) {
        if self.grip == Grip::None {
            return;
        }
        let p = self.fit(kit);
        match self.grip {
            Grip::Pad(Some(i)) => self.seek.fields[i].drag(within(&p.fields[i], at), kit.field),
            Grip::Pad(None) => self.docs.now().pad.drag(within(&p.sheet, at), kit.page),
            Grip::Down(hold) => {
                let to = (at.1 - hold - p.down.y) / (p.down.h - self.marks(&p, kit).0.h).max(1.0);
                self.docs.now().pad.jump(to, kit.page);
            }
            Grip::Across(hold) => {
                let to = (at.0 - hold - p.across.x) / (p.across.w - self.marks(&p, kit).1.w).max(1.0);
                self.docs.now().pad.view(kit.page).slide_to(to);
            }
            Grip::Tab => {
                if let Some((from, to)) = self.strip.drag(at.0 - p.strip.x, kit.now) {
                    self.docs.bring(from, to);
                    self.lay_tabs(&p, kit);
                }
            }
            Grip::None => {}
        }
    }

    /// Se suelta. Con `copy`, lo que se llevaba se queda también donde estaba.
    pub fn release(&mut self, copy: bool, kit: &Kit) {
        self.awake = kit.now;
        match self.grip {
            Grip::Pad(Some(i)) => {
                self.seek.fields[i].release(copy, kit.field);
                self.find(kit, Seek::changed);
            }
            Grip::Pad(None) => drop(self.docs.now().pad.release(copy, kit.page)),
            _ => {}
        }
        self.let_go(kit);
    }

    /// El botón del medio.
    pub fn middle(&mut self, on: &Act, kit: &Kit) {
        if let Act::Tab(id) | Act::Close(Some(id)) = on {
            self.act(Act::Close(Some(*id)), kit);
        }
    }

    /// El botón derecho: lleva el cursor ahí, salvo que se pulse en lo elegido. Devuelve qué menú sale.
    pub fn aim(&mut self, on: &Act, at: (f32, f32), kit: &Kit) -> Option<Menu> {
        self.look_again(kit);
        if self.asked.is_some() {
            return None;
        }
        let p = self.fit(kit);
        (self.awake, self.aimed) = (kit.now, None);
        match *on {
            Act::Sheet => {
                self.seek.focus = None;
                let at = within(&p.sheet, at);
                self.docs.now().pad.aim(at, kit.page);
                self.point_out(Some(at), kit);
                Some(Menu::Text)
            }
            Act::Field(i) => {
                self.seek.enter(i, &self.docs.now().pad);
                self.seek.fields[i].aim(within(&p.fields[i], at), kit.field);
                Some(Menu::Field)
            }
            Act::Tab(id) | Act::Close(Some(id)) => Some(Menu::Tab(id)),
            Act::Strip | Act::Menu(Menu::Tabs) => Some(Menu::Tabs),
            _ => None,
        }
    }

    /// Lo mismo con la tecla del menú, que es para donde está el cursor.
    pub fn aim_here(&mut self, kit: &Kit) -> Option<Menu> {
        self.look_again(kit);
        self.fit(kit);
        self.aimed = None;
        match self.seek.focus {
            _ if self.asked.is_some() => None,
            Some(_) => Some(Menu::Field),
            None => {
                self.point_out(None, kit);
                Some(Menu::Text)
            }
        }
    }

    /// Apunta a la palabra marcada que haya en un sitio de la hoja, o en el del cursor, y pregunta con qué
    /// se podría cambiar.
    fn point_out(&mut self, at: Option<(f32, f32)>, kit: &Kit) {
        let pad = &mut self.docs.now().pad;
        let Some(mark) = pad.flaw(&self.spell, at, kit.page) else { return };
        let text = pad.writer.text();
        let word = text.read(mark.at.clone()).into_owned();
        // La que está repetida solo se puede quitar.
        let ideas = mark.twice.then(Vec::new);
        self.asks.extend(ideas.is_none().then(|| Ask::Suggest(word.clone())));
        self.aimed = Some(Aim { stamp: text.stamp(), mark, word, ideas });
    }

    /// La palabra a la que se ha apuntado, si no ha cambiado nada desde entonces.
    pub(crate) fn aimed(&self) -> Option<&Aim> {
        let stamp = self.doc().pad.writer.text().stamp();
        self.aimed.as_ref().filter(|a| a.stamp == stamp)
    }

    fn take_aim(&mut self) -> Option<Aim> {
        self.aimed()?;
        self.aimed.take()
    }

    /// Lo que contestan a [`Ask::Suggest`].
    pub fn suggested(&mut self, word: &str, ideas: Vec<String>) {
        if let Some(a) = self.aimed.as_mut().filter(|a| a.word == word) {
            a.ideas = Some(ideas);
        }
    }

    /// Aún no han contestado a lo que va en el menú que se ha pedido.
    pub fn is_thinking(&self) -> bool {
        self.aimed().is_some_and(|a| a.ideas.is_none())
    }

    /// Si en lo que se ve se subraya lo mal escrito.
    pub fn is_spelled(&self) -> bool {
        let d = self.doc();
        !self.spell.is_lost() && d.spell.unwrap_or(self.prefs.spell && d.is_prose())
    }

    /// Si ahí el puntero es el de los textos: con él se pone el cursor, o se elige.
    pub fn is_text(&mut self, on: Option<&Act>, at: (f32, f32), kit: &Kit) -> bool {
        let field = match (self.grip, on) {
            _ if self.asked.is_some() => return false,
            (Grip::Pad(field), _) => field,
            (Grip::None, Some(Act::Sheet)) => None,
            (Grip::None, Some(Act::Field(i))) => Some(*i),
            _ => return false,
        };
        let p = self.fit(kit);
        let d = self.docs.now();
        match field {
            Some(i) => self.seek.fields[i].picks(within(&p.fields[i], at), kit.field),
            None => d.is_ready() && d.pad.picks(within(&p.sheet, at), kit.page),
        }
    }

    /// La rueda, hacia delante en positivo. `lines` son los renglones que mueve cada muesca.
    pub fn wheel(&mut self, turns: f32, lines: f32, ctrl: bool, shift: bool, at: (f32, f32), kit: &Kit) {
        self.look_again(kit);
        if self.asked.is_some() {
            return;
        }
        if ctrl {
            self.turned += turns;
            let steps = self.turned.trunc();
            self.turned -= steps;
            for _ in 0..steps.abs().min(50.0) as u32 {
                self.act(Act::Zoom(steps as i32), kit);
            }
            return;
        }
        let p = self.fit(kit);
        let seconds = kit.seconds(if turns.abs() < 1.0 { GLIDE / 4.0 } else { GLIDE });
        if p.strip.contains(at.0, at.1) {
            return self.strip.roll(-turns * NOTCH, kit.now, seconds);
        }
        let row = kit.page.size().0 as f32 / kit.scale;
        let by = -turns * (lines * row).min(p.sheet.h);
        let pad = &mut self.docs.now().pad;
        if shift { pad.view(kit.page).slide(by) } else { pad.wheel(by, kit.now, seconds) }
    }

    /// Cambia el orden y las medidas de las pestañas.
    fn lay_tabs(&mut self, p: &Parts, kit: &Kit) {
        let all = notes_view::tabs(self, kit);
        self.strip.set(&all, self.shown, p.strip.w, kit.now, kit.seconds(SLIDE));
    }

    /// Lo que se mueve en un cuadro. Devuelve si aún queda.
    pub fn step(&mut self, kit: &Kit) -> bool {
        self.look_again(kit);
        let p = self.fit(kit);
        let d = self.docs.now();
        let mut goes_on = d.pad.step(kit.now, kit.page);
        for i in self.seek.tool.map_or(&[][..], Tool::fields) {
            goes_on |= self.seek.fields[*i].step(kit.now, kit.field);
        }
        goes_on |= self.seek.count(d.pad.writer.text());
        self.lay_tabs(&p, kit);
        self.check(kit);
        goes_on || self.strip.moves(kit.now)
    }

    /// Pregunta cómo está escrito lo que se ve, si toca.
    fn check(&mut self, kit: &Kit) {
        let is_on = self.is_spelled();
        let d = self.docs.now();
        let all = if is_on { d.pad.pieces(kit.page) } else { vec![] };
        self.spell.see(&all, kit.now);
        let all = self.spell.ask(kit.now);
        self.asks.extend((!all.is_empty()).then_some(Ask::Check(all)));
    }

    fn has_caret(&self) -> bool {
        self.front && self.asked.is_none()
    }

    /// Si el cursor está encendido.
    pub fn is_lit(&self, now: f64) -> bool {
        let long = now - self.awake;
        let is_on = |b: f64| long >= REST || ((long / b) as u64).is_multiple_of(2);
        self.has_caret() && self.here.blink.is_none_or(is_on)
    }

    /// Lo que se ve aún se está abriendo, y ya se nota.
    pub fn is_slow(&self, now: f64) -> bool {
        self.waits.is_some_and(|since| now >= since + SLOW)
    }

    /// Cuándo hay que volver a mirar aunque no pase nada.
    pub fn due(&self, now: f64) -> Option<f64> {
        let long = now - self.awake;
        let blinks = self.here.blink.filter(|_| self.has_caret() && long < REST);
        let blink = blinks.map(|b| self.awake + (((long / b).floor() + 1.0) * b).min(REST));
        let slow = self.waits.map(|since| since + SLOW).filter(|t| *t > now);
        [blink, slow, self.unkept.map(|u| u.1), self.spell.due()].into_iter().flatten().min_by(f64::total_cmp)
    }

    /// Dónde está el cursor en la ventana, si se ve.
    pub fn caret(&mut self, kit: &Kit) -> Option<RectF> {
        let p = self.fit(kit);
        let (r, c) = match self.seek.focus {
            Some(i) => (p.fields[i], self.seek.fields[i].caret(kit.field)?),
            None => (p.sheet, self.docs.now().pad.caret(kit.page)?),
        };
        Some(RectF::new(r.x + c.x, r.y + c.y, c.w, c.h))
    }
}

/// Un número distinto para cada letra.
fn stamp(f: &Font) -> u64 {
    let mut h = DefaultHasher::new();
    (&f.family, f.size.to_bits(), f.weight, f.italic).hash(&mut h);
    h.finish()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::codec::{Code, Contents, Kind};
    use crate::command::Command;
    use crate::docs::{self, Mark};
    use crate::keys;
    use crate::menu::{Does, Item};
    use crate::page::tests::{Eights, Tens};
    use crate::panels::tests::{Mono, look};
    use crate::seek::WHAT;
    use crate::spell::tests::check;
    use crate::text::{Eol, tests::Dice};
    use crate::ui::{Op, Scene};
    use std::collections::BTreeMap;

    /// El bloc de notas con un equipo de mentira alrededor.
    pub struct Desk {
        pub n: Notes,
        pub now: f64,
        pub room: (f32, f32),
        pub scale: f32,
        pub moves: bool,
        pub look: &'static Look,
        /// Lo que hay en el disco, y cuántas veces ha cambiado cada archivo.
        pub files: BTreeMap<String, (String, u64)>,
        pub is_closed: bool,
    }

    pub fn here() -> Here {
        let date = || "10:32 27/12/2026".into();
        Here { spanish: true, ansi: 1252, group: Some('.'), date, double: 0.5, blink: Some(0.5) }
    }

    impl Desk {
        /// Sin corrector, que para lo demás estorba.
        pub fn new() -> Self {
            Self::with(Prefs { spell: false, ..Prefs::default() })
        }

        pub fn with(prefs: Prefs) -> Self {
            let look = Box::leak(Box::new(look()));
            let n = Notes::new(prefs, here(), 100);
            let mut d = Self {
                n,
                now: 0.0,
                room: (900.0, 600.0),
                scale: 1.0,
                moves: false,
                look,
                files: BTreeMap::new(),
                is_closed: false,
            };
            d.n.front = true;
            d.step();
            d
        }

        pub fn kit(&self) -> Kit<'static> {
            let (page, field, measure) = (&Tens, &Eights, &Mono);
            let Self { look, room, scale, now, moves, .. } = *self;
            Kit { page, field, measure, look, scale, room, now, moves }
        }

        pub fn step(&mut self) -> bool {
            self.n.step(&self.kit())
        }

        /// Deja pasar un rato, y todo lo que se mueva mientras.
        pub fn wait(&mut self, seconds: f64) {
            let end = self.now + seconds;
            while self.now < end {
                self.now = (self.now + 0.05).min(end);
                self.step();
            }
        }

        /// Pulsa una tecla. Devuelve si ha servido para algo.
        pub fn key(&mut self, name: &str) -> bool {
            let has = |m: &str| name.split('+').any(|p| p == m);
            let c = keys::parse(&format!("ctrl+{}", name.replace("ctrl+", ""))).unwrap();
            let done = self.n.key(c.vk as u16, has("ctrl"), has("shift"), has("alt"), &self.kit());
            self.step();
            done
        }

        pub fn keys(&mut self, names: &str) {
            for name in names.split(' ') {
                self.key(name);
            }
        }

        pub fn write(&mut self, t: &str) {
            for c in t.chars() {
                self.now += 0.01;
                self.n.write(&c.to_string(), &self.kit());
                self.step();
            }
        }

        pub fn act(&mut self, a: Act) {
            self.n.act(a, &self.kit());
            self.step();
        }

        /// Abre un archivo que dice eso.
        pub fn open(&mut self, name: &str, says: &str) {
            let path = format!("C:\\notas\\{name}");
            self.files.insert(path.clone(), (says.into(), 1));
            self.n.open(vec![path]);
            self.serve();
        }

        /// Hace lo que se le haya encargado a Windows.
        pub fn serve(&mut self) {
            self.step();
            while !self.n.docs.asks.is_empty() {
                for a in std::mem::take(&mut self.n.docs.asks) {
                    self.do_ask(a);
                }
                self.step();
            }
        }

        fn do_ask(&mut self, a: docs::Ask) {
            let mark = |t: &(String, u64)| Mark { time: t.1, size: t.0.len() as u64 };
            match a {
                docs::Ask::Read { turn, path, .. } => {
                    let got =
                        self.files.get(&path).ok_or(Trouble::Missing).map(|f| {
                            (Contents { text: f.0.clone(), code: Code::default(), is_damaged: false }, mark(f))
                        });
                    self.n.docs.read(turn, got);
                }
                docs::Ask::Write { turn, path, text, .. } => {
                    let f = self.files.entry(path).or_default();
                    *f = (text.read(0..text.len()).into_owned(), f.1 + 1);
                    let mark = mark(f);
                    self.n.docs.written(turn, Ok(mark));
                }
                docs::Ask::Name { id, name } => {
                    self.n.docs.named(id, Some((format!("C:\\notas\\{name}.txt"), Code::default())))
                }
                docs::Ask::Recover { turn, .. } => self.n.docs.recovered(turn, None),
                docs::Ask::Close { .. } => self.is_closed = true,
            }
        }

        /// Windows mira lo que se le haya preguntado de cómo está escrito. Devuelve qué trozos eran.
        pub fn check(&mut self) -> Vec<String> {
            let is_it = |a: &mut Ask| matches!(a, Ask::Check(_));
            let asks: Vec<_> = self.n.asks.extract_if(.., is_it).collect();
            let all = asks.into_iter().flat_map(|a| if let Ask::Check(all) = a { all } else { vec![] });
            let all: Vec<String> = all.collect();
            if !all.is_empty() {
                self.n.spell.answer(all.iter().map(|t| (t.clone(), check(t))).collect());
                self.step();
            }
            all
        }

        /// Las palabras que se ven subrayadas.
        pub fn waves(&mut self) -> Vec<String> {
            let size = self.n.prefs.font().size;
            let (s, _) = self.draw();
            let color = self.look.danger;
            let waves: Vec<RectF> = s
                .ops
                .iter()
                .filter_map(|o| match o {
                    Op::Wave { rect, color: c } if *c == color => Some(*rect),
                    Op::Wave { .. } => panic!("{o:?}"),
                    _ => None,
                })
                .collect();
            assert!(size > 0.0);
            let p = self.n.fit(&self.kit());
            let lines: Vec<String> = self.text().lines().map(String::from).collect();
            let word = |r: RectF| {
                let (row, from) = (((r.y - p.sheet.y) / 20.0) as usize, ((r.x - p.sheet.x) / 10.0) as usize);
                lines[row].chars().skip(from).take((r.w / 10.0) as usize).collect()
            };
            waves.into_iter().map(word).collect()
        }

        /// Apunta aparte lo no guardado, si toca.
        pub fn keep(&mut self) {
            if self.asks().contains(&Ask::Keep) {
                self.n.docs.keep();
            }
        }

        /// Cambia los colores.
        pub fn look(&mut self, change: impl FnOnce(&mut Look)) {
            let mut k = self.look.clone();
            change(&mut k);
            self.look = Box::leak(Box::new(k));
        }

        /// Dibuja, y comprueba que nada se sale de la ventana.
        pub fn draw(&mut self) -> (Scene, Vec<Act>) {
            let kit = self.kit();
            let (s, acts) = notes_view::draw(&mut self.n, &kit);
            // Más pequeña no se puede poner: mientras no se rompa, da igual.
            if self.room.0 >= notes_view::MIN.0 && self.room.1 >= notes_view::MIN.1 {
                notes_view::tests::inside(self.room, &s);
            }
            (s, acts)
        }

        /// Dónde se pulsa para eso, si se ve.
        pub fn find(&mut self, a: &Act) -> Option<RectF> {
            let (s, acts) = self.draw();
            let r = s.hits.iter().find(|h| matches!(h.command, Command::Pick(i) if acts[i] == *a))?.seen()?;
            let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let top = &s.hits[s.at(at.0, at.1)?];
            (matches!(top.command, Command::Pick(i) if acts[i] == *a)).then_some(r)
        }

        /// Pulsa en medio de lo que hace eso.
        pub fn click(&mut self, a: Act) {
            let r = self.find(&a).unwrap_or_else(|| panic!("no se ve {a:?}"));
            let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            if self.n.press(&a, at, false, &self.kit()) {
                self.n.release(false, &self.kit());
            } else {
                self.n.act(a, &self.kit());
            }
            self.step();
        }

        /// Aprieta el botón en un sitio de la hoja, en letras y renglones.
        pub fn press(&mut self, column: f32, row: f32, shift: bool) {
            let at = self.at(column, row);
            assert!(self.n.press(&Act::Sheet, at, shift, &self.kit()));
            self.step();
        }

        pub fn at(&mut self, column: f32, row: f32) -> (f32, f32) {
            let p = self.n.fit(&self.kit());
            (p.sheet.x + column * 10.0, p.sheet.y + row * 20.0 + 10.0)
        }

        pub fn text(&mut self) -> String {
            all(&self.n.docs.now().pad)
        }

        pub fn picked(&mut self) -> String {
            let w = &self.n.docs.now().pad.writer;
            w.text().read(w.picked()).into_owned()
        }

        pub fn head(&mut self) -> usize {
            self.n.docs.now().pad.writer.head()
        }

        pub fn field(&self, i: usize) -> String {
            all(&self.n.seek.fields[i])
        }

        pub fn names(&self) -> Vec<String> {
            self.n.docs.all().iter().map(|d| d.name()).collect()
        }

        pub fn asks(&mut self) -> Vec<Ask> {
            std::mem::take(&mut self.n.asks)
        }

        /// Las respuestas de la pregunta que haya.
        pub fn answers(&self) -> Vec<Answer> {
            self.n.docs.question().map_or(vec![], |q| q.answers().to_vec())
        }
    }

    fn all(p: &Pad) -> String {
        let t = p.writer.text();
        t.read(0..t.len()).into_owned()
    }

    #[test]
    fn se_escribe_en_la_hoja_o_en_un_campo() {
        let mut d = Desk::new();
        d.write("hola mundo, hola");
        assert_eq!(d.text(), "hola mundo, hola");
        d.key("ctrl+home");
        d.key("ctrl+f");
        d.write("la");
        assert_eq!((d.field(WHAT), d.picked(), d.head()), ("la".into(), "la".into(), 4));
        assert_eq!(d.text(), "hola mundo, hola");
        d.keys("enter");
        assert_eq!(d.head(), 16);
        d.key("shift+enter");
        assert_eq!(d.head(), 4);
        // Distinguir mayúsculas, o buscar palabras enteras, vuelve a buscar.
        d.key("ctrl+home");
        d.key("ctrl+f");
        d.write("L");
        assert_eq!(d.head(), 3);
        d.act(Act::Case);
        assert_eq!((d.picked().as_str(), d.head()), ("", 2));
        d.act(Act::Case);
        assert_eq!((d.picked().as_str(), d.head()), ("l", 3));
        d.key("ctrl+a");
        d.write("la");
        // Al cerrarla se sigue escribiendo en la hoja, encima de lo encontrado.
        d.key("esc");
        d.write("y");
        assert_eq!(d.text(), "hoy mundo, hola");
        // Con el ratón se va y se vuelve.
        d.key("ctrl+f");
        d.press(3.0, 0.0, false);
        d.write("!");
        assert_eq!((d.text().as_str(), d.field(WHAT)), ("hoy! mundo, hola", "la".into()));
        d.click(Act::Field(WHAT));
        d.write("?");
        assert_eq!(d.field(WHAT).len(), 3);
        assert_eq!(d.text(), "hoy! mundo, hola");
    }

    #[test]
    fn buscar_el_siguiente_sin_haber_buscado_nada() {
        let mut d = Desk::new();
        for key in ["f3", "shift+f3"] {
            d.key(key);
            assert_eq!((d.n.seek.tool, d.n.seek.focus), (Some(Tool::Find), Some(WHAT)));
            d.key("esc");
        }
        // Después, la que sigue, aunque la barra esté cerrada.
        d.write("a b a");
        d.keys("ctrl+home ctrl+f");
        d.write("a");
        d.keys("esc f3");
        assert_eq!((d.head(), d.n.seek.tool), (5, None));
    }

    #[test]
    fn lo_elegido_se_busca_y_se_ve_el_final() {
        let mut d = Desk::new();
        d.write(&"largo".repeat(12));
        d.keys("ctrl+a ctrl+f");
        let r = d.n.fit(&d.kit()).fields[WHAT];
        let c = d.n.caret(&d.kit()).unwrap();
        assert!(c.x > r.right() - 20.0 && c.x <= r.right(), "{c:?} en {r:?}");
    }

    #[test]
    fn se_puede_empezar_por_ir_a_una_linea() {
        let mut n = Notes::new(Prefs::default(), here(), 100);
        let d = Desk::new();
        n.act(Act::Tool(Tool::Line), &d.kit());
        let r = n.fit(&d.kit()).fields[LINE];
        assert_eq!(n.caret(&d.kit()).map(|c| (c.x, c.y)), Some((r.x + 8.0, r.y)));
    }

    #[test]
    fn moverse_y_borrar_con_el_teclado() {
        let mut d = Desk::new();
        d.write("uno dos");
        d.key("enter");
        d.write("tres");
        d.key("tab");
        assert_eq!(d.text(), "uno dos\r\ntres\t");
        d.keys("ctrl+home shift+ctrl+right");
        assert_eq!(d.picked(), "uno ");
        d.keys("shift+end");
        assert_eq!(d.picked(), "uno dos");
        d.keys("down home right right shift+left");
        assert_eq!(d.picked(), "r");
        d.keys("delete backspace");
        assert_eq!(d.text(), "uno dos\r\nes\t");
        d.keys("ctrl+end ctrl+backspace");
        assert_eq!(d.text(), "uno dos\r\n");
        d.keys("ctrl+up ctrl+delete");
        assert_eq!(d.text(), "dos\r\n");
        d.keys("ctrl+z ctrl+z");
        assert_eq!(d.text(), "uno dos\r\nes\t");
        d.keys("ctrl+shift+z ctrl+y");
        assert_eq!(d.text(), "dos\r\n");
        // Las que no son de nadie se dejan pasar.
        for k in ["ctrl+k", "alt+q", "f8"] {
            assert!(!d.key(k), "{k}");
        }
    }

    #[test]
    fn las_teclas_en_un_campo() {
        let mut d = Desk::new();
        d.write("a1 a2 a3 a4");
        d.keys("ctrl+home ctrl+h");
        d.write("a");
        // Intro busca la que sigue y, con Mayús, la de antes.
        d.keys("enter enter");
        assert_eq!(d.head(), 7);
        d.key("shift+enter");
        assert_eq!(d.head(), 4);
        // El tabulador pasa al otro campo y, en él, Intro cambia esa.
        d.key("tab");
        assert_eq!(d.n.seek.focus, Some(WITH));
        d.write("b");
        d.key("enter");
        assert_eq!((d.text().as_str(), d.head()), ("a1 b2 a3 a4", 7));
        d.key("tab");
        assert_eq!((d.n.seek.focus, d.field(WHAT).as_str()), (Some(WHAT), "a"));
        // Pasar página es de la hoja.
        assert!(!d.key("pagedown") && !d.key("shift+pageup"));
        assert_eq!(d.head(), 7);
    }

    #[test]
    fn pasar_pagina() {
        let mut d = Desk::new();
        d.open("a.txt", &"uno\n".repeat(200));
        let rows = (d.n.fit(&d.kit()).sheet.h / 20.0) as usize;
        let line = |d: &mut Desk| d.head() / 4;
        d.keys("pagedown pagedown pageup");
        assert_eq!(line(&mut d), rows - 1);
        d.key("shift+pagedown");
        assert_eq!((line(&mut d), d.picked().len()), (2 * (rows - 1), 4 * (rows - 1)));
        // Llega poco a poco.
        d.moves = true;
        d.key("pagedown");
        assert!(d.step());
        d.wait(1.0);
        assert!(!d.step());
    }

    #[test]
    fn quitar_sin_nada_elegido_no_quita_nada() {
        let mut d = Desk::new();
        d.write("uno");
        d.key("home");
        d.n.cut(&d.kit());
        d.act(Act::Erase);
        assert_eq!(d.text(), "uno");
        d.key("shift+right");
        d.act(Act::Erase);
        assert_eq!(d.text(), "no");
    }

    #[test]
    fn altgr_escribe_y_el_teclado_numerico_cuenta() {
        let mut d = Desk::new();
        let mut press = |vk, ctrl, alt| d.n.key(vk, ctrl, false, alt, &d.kit());
        // AltGr+E es «€», y no elegir todo.
        assert!(!press(0x45, true, true) && !press(0x30, true, true));
        assert!(press(0x6B, true, false) && press(0x6B, true, false));
        assert_eq!(d.n.prefs.zoom, 120);
        assert!(d.n.key(0x6D, true, false, false, &d.kit()));
        assert_eq!(d.n.prefs.zoom, 110);
        d.n.key(0x60, true, false, false, &d.kit());
        assert_eq!(d.n.prefs.zoom, 100);
        // Sin Ctrl son letras, que llegan aparte.
        assert!(!d.n.key(0x60, false, false, false, &d.kit()));
        // Con Alt no se borra ni se mueve nada, salvo deshacer como se hacía antes.
        d.write("uno dos");
        for vk in [BACK, DELETE, LEFT, ENTER, TAB] {
            assert!(!d.n.key(vk, true, false, true, &d.kit()), "{vk}");
        }
        assert_eq!((d.text().as_str(), d.head()), ("uno dos", 7));
        assert!(d.key("alt+backspace"));
        assert_eq!(d.text(), "uno ");
    }

    #[test]
    fn copiar_cortar_y_pegar() {
        let mut d = Desk::new();
        d.open("a.txt", "uno\ndos\ntres");
        d.keys("shift+down ctrl+c");
        assert_eq!(d.asks(), [Ask::Prefs, Ask::Copy("uno\r\n".into())], "como lo esperan los demás programas");
        d.keys("ctrl+x");
        assert_eq!((d.asks(), d.text()), (vec![Ask::Cut("uno\r\n".into())], "uno\ndos\ntres".into()));
        d.n.cut(&d.kit());
        assert_eq!(d.text(), "dos\ntres", "solo cuando ya está copiado");
        d.key("ctrl+v");
        assert_eq!(d.asks(), [Ask::Paste]);
        d.n.paste("x\r\ny\r\n", &d.kit());
        assert_eq!(d.text(), "x\ny\ndos\ntres");
        d.key("ctrl+z");
        assert_eq!(d.text(), "dos\ntres");
        // Sin nada elegido no se toca lo que hubiera copiado.
        d.keys("ctrl+home ctrl+c ctrl+x shift+delete");
        assert_eq!(d.asks(), []);
        // En un campo, solo la primera línea y, en el de ir a una, solo cifras.
        d.key("ctrl+f");
        d.n.paste("dos\r\ntres", &d.kit());
        assert_eq!((d.field(WHAT), d.picked()), ("dos".into(), "dos".into()));
        d.key("ctrl+a");
        d.key("ctrl+x");
        assert_eq!(d.asks(), [Ask::Cut("dos".into())]);
        d.key("ctrl+g");
        d.n.paste("línea 2", &d.kit());
        assert_eq!(d.field(LINE), "2");
        d.key("enter");
        assert_eq!((d.head(), d.n.seek.tool), (4, None));
    }

    #[test]
    fn las_pestañas_con_el_teclado() {
        let mut d = Desk::new();
        for (name, says) in [("a", "1"), ("b", "2"), ("c", "3")] {
            d.open(name, says);
        }
        assert_eq!((d.names(), d.n.docs.at()), (vec!["a".into(), "b".into(), "c".into()], 2));
        let mut at = |keys: &str| {
            d.keys(keys);
            d.n.docs.at()
        };
        assert_eq!([at("ctrl+tab"), at("ctrl+shift+tab"), at("ctrl+pageup")], [0, 2, 1]);
        assert_eq!([at("ctrl+1"), at("ctrl+9"), at("ctrl+2"), at("ctrl+7")], [0, 2, 1, 1]);
        d.keys("ctrl+w");
        assert_eq!((d.names(), d.n.docs.at()), (vec!["a".into(), "c".into()], 1));
        d.keys("ctrl+shift+t");
        d.serve();
        assert_eq!((d.names().len(), d.n.docs.at(), d.text()), (3, 1, "2".into()));
        // Una nueva, o cambiar de pestaña, deja el campo en el que se estuviera.
        d.key("ctrl+f");
        assert!(d.n.seek.focus.is_some());
        d.key("ctrl+t");
        assert_eq!((d.n.seek.focus, d.names().len()), (None, 4));
        d.key("ctrl+f");
        d.key("ctrl+1");
        assert_eq!((d.n.seek.focus, d.n.seek.tool), (None, Some(Tool::Find)));
        d.keys("ctrl+shift+w");
        d.serve();
        assert!(d.is_closed);
    }

    #[test]
    fn cerrar_las_de_la_derecha_deja_esa() {
        let mut d = Desk::new();
        ["a", "b", "c", "d"].iter().for_each(|name| d.open(name, name));
        let id = d.n.docs.all()[1].id;
        d.act(Act::CloseAfter(id));
        assert_eq!(d.names(), ["a", "b"]);
        // Si ya no está, ninguna.
        d.act(Act::CloseAfter(9999));
        assert_eq!(d.names(), ["a", "b"]);
    }

    #[test]
    fn guardar() {
        let mut d = Desk::new();
        d.write("la compra: pan");
        d.key("ctrl+s");
        d.serve();
        assert_eq!(d.files["C:\\notas\\la compra pan.txt"].0, "la compra: pan");
        assert_eq!(d.n.title(), "la compra pan.txt - Bloc de notas");
        d.write("!");
        assert_eq!(d.n.title(), "*la compra pan.txt - Bloc de notas");
        d.key("ctrl+t");
        assert_eq!(d.n.title(), "Sin título - Bloc de notas");
        d.write("otra");
        assert_eq!(d.n.title(), "*otra - Bloc de notas");
        d.act(Act::SaveAll);
        d.serve();
        assert_eq!(d.files["C:\\notas\\la compra pan.txt"].0, "la compra: pan!");
        assert_eq!(d.files["C:\\notas\\otra.txt"].0, "otra");
        // Lo que se hace desde el menú de otra pestaña es en ella.
        let ids: Vec<u64> = d.n.docs.all().iter().map(|d| d.id).collect();
        d.asks();
        d.act(Act::Path(Some(ids[0])));
        d.act(Act::Folder(None));
        let path = |n: &str| format!("C:\\notas\\{n}.txt");
        assert_eq!(d.asks(), [Ask::Copy(path("la compra pan")), Ask::Folder(path("otra"))]);
        d.act(Act::CloseOthers(ids[0]));
        assert_eq!(d.names(), ["la compra pan.txt"]);
    }

    #[test]
    fn no_se_imprime_lo_que_aun_se_esta_abriendo() {
        let mut d = Desk::new();
        d.act(Act::Print);
        assert_eq!(d.asks(), [Ask::Print]);
        d.n.open(vec!["C:\\a.txt".into()]);
        d.step();
        d.asks();
        d.act(Act::Print);
        assert_eq!(d.asks(), []);
        // Las hojas son las mismas para todos.
        d.act(Act::Setup);
        assert_eq!(d.asks(), [Ask::Setup]);
    }

    #[test]
    fn una_pregunta_manda() {
        let mut d = Desk::new();
        d.write("algo");
        d.key("ctrl+w");
        assert_eq!(d.answers(), [Answer::Save, Answer::Discard, Answer::Cancel]);
        // Mientras tanto no se escribe ni se hace nada más.
        d.keys("ctrl+t delete backspace ctrl+a");
        d.write("xyz");
        d.act(Act::New);
        d.n.paste("nada", &d.kit());
        assert_eq!((d.text(), d.names().len()), ("algo".into(), 1));
        d.key("esc");
        assert!(d.answers().is_empty());
        assert_eq!(d.text(), "algo");
        // Con las flechas y con Intro.
        d.keys("ctrl+w right enter");
        assert_eq!((d.answers(), d.text()), (vec![], String::new()));
        assert!(d.n.docs.asks.iter().any(|a| matches!(a, docs::Ask::Close { .. })), "era la última");
        // Con la inicial, que no se escribe en la que queda.
        let mut d = Desk::new();
        d.write("uno");
        d.key("ctrl+t");
        d.write("dos");
        d.key("ctrl+w");
        d.write("n");
        assert_eq!((d.names(), d.text()), (vec!["uno".into()], "uno".into()));
        // Da la vuelta por los dos lados, y al salir otra se empieza por la primera.
        d.keys("ctrl+w left");
        d.write(" ");
        assert_eq!(d.text(), "uno", "la última es cancelar");
        d.keys("ctrl+w shift+tab tab enter");
        assert!(d.n.docs.asks.iter().any(|a| matches!(a, docs::Ask::Name { .. })), "la primera es guardar");
    }

    #[test]
    fn dos_respuestas_que_empiezan_igual() {
        let mut d = Desk::with(Prefs { recent: vec!["C:\\no está.txt".into()], ..Prefs::default() });
        d.n.open(vec!["C:\\no está.txt".into()]);
        d.now += 9.0;
        d.serve();
        // Sale sola: con Intro o Esc a la vez no se contesta.
        for key in ["enter", "esc"] {
            d.now += 0.1;
            d.key(key);
            assert_eq!(d.answers().len(), 2, "{key}");
        }
        d.now += 1.0;
        // Crear y Cancelar: de una a otra, sin contestar ninguna.
        assert_eq!(d.answers(), [Answer::Create, Answer::Cancel]);
        for mark in [1, 0, 1, 0] {
            d.write("C");
            assert_eq!(d.n.asked().map(|a| a.1), Some(mark));
        }
        d.write("x");
        assert_eq!(d.n.asked().map(|a| a.1), Some(0));
        d.now += 1.0;
        // Ninguna de las dos cosas deja contestar enseguida: se estaba tecleando.
        for t in ["C", "C", "x"] {
            d.now += 0.6;
            d.write(t);
            d.now += 0.2;
            d.key("enter");
            assert_eq!(d.answers().len(), 2, "{t}");
        }
        d.now += 1.0;
        d.key("enter");
        assert_eq!((d.answers(), d.names()), (vec![], vec!["no está.txt".to_string()]));
        // Al crearlo sigue entre los recientes, si estaba.
        assert_eq!(d.n.prefs.recent, ["C:\\no está.txt"]);
    }

    #[test]
    fn los_saltos_de_linea_son_los_de_la_hoja_aunque_se_este_buscando() {
        let mut d = Desk::new();
        d.write("uno");
        d.key("ctrl+f");
        let own = d.n.pad().writer.eol();
        d.act(Act::Eol(Eol::Cr));
        assert_eq!((d.n.doc().pad.writer.eol(), d.n.pad().writer.eol()), (Eol::Cr, own));
    }

    #[test]
    fn una_pregunta_que_sale_sola_no_se_contesta_sin_querer() {
        let mut d = Desk::new();
        d.open("a.txt", "uno");
        d.write("x");
        d.key("ctrl+s");
        let Some(docs::Ask::Write { turn, .. }) = d.n.docs.asks.pop() else { panic!() };
        d.now += 9.0;
        d.n.docs.written(turn, Err(Trouble::Changed));
        d.step();
        assert_eq!(d.answers(), [Answer::Anyway, Answer::Reload, Answer::Cancel]);
        // Se estaba quieto, y justo entonces se pulsa algo.
        let since = d.now;
        d.now += 0.1;
        d.key("enter");
        assert_eq!((d.answers().len(), d.n.awake), (3, since + 0.1));
        // Se seguía escribiendo.
        for _ in 0..20 {
            d.now += 0.2;
            d.write("g ");
            d.key("enter");
        }
        assert_eq!(d.answers().len(), 3);
        d.now += 1.0;
        d.key("enter");
        assert!(d.answers().is_empty() && !d.n.docs.asks.is_empty());
    }

    #[test]
    fn se_recuerdan_los_que_se_abren() {
        let mut d = Desk::new();
        d.open("a.txt", "1");
        d.open("b.txt", "2");
        assert_eq!(d.n.prefs.recent, ["C:\\notas\\b.txt", "C:\\notas\\a.txt"]);
        assert!(d.asks().contains(&Ask::Prefs));
        // Otra vez el mismo, aunque se escriba de otra manera, pasa a ser el primero.
        d.keys("ctrl+1 ctrl+w");
        d.n.open(vec!["c:\\NOTAS\\A.txt".into()]);
        d.files.insert("c:\\NOTAS\\A.txt".into(), ("1".into(), 1));
        d.serve();
        assert_eq!(d.n.prefs.recent, ["c:\\NOTAS\\A.txt", "C:\\notas\\b.txt"]);
        (0..20).for_each(|i| d.open(&format!("{i}"), ""));
        assert_eq!((d.n.prefs.recent.len(), d.n.prefs.recent[0].as_str()), (RECENT, "C:\\notas\\19"));
        // El que ya no está se quita, si no se quiere crear.
        d.files.remove("C:\\notas\\19");
        d.act(Act::Close(None));
        d.act(Act::Recent("C:\\notas\\19".into()));
        d.serve();
        assert_eq!(d.answers(), [Answer::Create, Answer::Cancel]);
        d.now += 9.0;
        d.key("esc");
        assert_eq!(d.n.prefs.recent[0], "C:\\notas\\18");
        d.asks();
        d.act(Act::Forget);
        assert!(d.n.prefs.recent.is_empty() && d.asks() == [Ask::Prefs]);
    }

    #[test]
    fn un_diario_apunta_la_hora_al_abrirlo() {
        let mut d = Desk::new();
        d.open("a.txt", ".LOG\r\nuno");
        assert_eq!(d.text(), ".LOG\r\nuno\r\n10:32 27/12/2026\r\n");
        assert_eq!(d.head(), d.text().len());
        // Solo si es lo primero, y solo eso.
        for says in [" .LOG", ".LOGO", ".log", "a\r\n.LOG", ""] {
            d.open("b.txt", says);
            assert_eq!(d.text(), says);
            d.act(Act::Close(None));
        }
        d.key("f5");
        assert!(d.text().ends_with("\r\n10:32 27/12/2026"));
        // En un campo no se escribe.
        d.keys("ctrl+f f5");
        assert_eq!(d.field(WHAT), "");
        // Si es largo, se ve el final, que es donde se escribe.
        d.open("c.txt", &format!(".LOG{}", "\r\nuno".repeat(100)));
        assert!(d.n.caret(&d.kit()).is_some());
    }

    #[test]
    fn dos_y_tres_clics_seguidos() {
        let mut d = Desk::new();
        d.open("a.txt", "uno dos tres\r\ncuatro");
        let mut tap = |wait: f64, column: f32| {
            d.now += wait;
            d.press(column, 0.0, false);
            d.n.release(false, &d.kit());
            d.picked()
        };
        assert_eq!([tap(1.0, 5.0), tap(0.1, 5.1), tap(0.1, 5.0)], ["", "dos", "uno dos tres\r\n"]);
        // Otro más vuelve a empezar, y también si se tarda o es en otro sitio.
        assert_eq!([tap(0.1, 5.0), tap(0.1, 5.0)], ["", "dos"]);
        assert_eq!([tap(0.6, 5.0), tap(0.1, 5.0), tap(0.1, 9.0)], ["", "dos", ""]);
        // Con el botón pulsado se elige por el camino.
        d.now += 1.0;
        d.press(4.0, 0.0, false);
        let to = d.at(2.0, 1.0);
        d.n.moved(to, &d.kit());
        d.step();
        assert_eq!(d.picked(), "dos tres\r\ncu");
        d.n.release(false, &d.kit());
        let to = d.at(0.0, 0.0);
        d.n.moved(to, &d.kit());
        assert_eq!(d.picked(), "dos tres\r\ncu");
        d.press(0.0, 0.0, true);
        assert_eq!(d.picked(), "uno ");
    }

    #[test]
    fn el_boton_derecho_lleva_el_cursor() {
        let mut d = Desk::new();
        d.open("a.txt", "uno dos tres");
        let at = d.at(5.0, 0.0);
        assert_eq!(d.n.aim(&Act::Sheet, at, &d.kit()), Some(Menu::Text));
        assert_eq!(d.head(), 5);
        d.key("ctrl+f");
        assert_eq!(d.n.aim(&Act::Field(WHAT), (0.0, 0.0), &d.kit()), Some(Menu::Field));
        assert_eq!(d.n.seek.focus, Some(WHAT));
        d.n.aim(&Act::Sheet, at, &d.kit());
        assert_eq!(d.n.seek.focus, None);
        let id = d.n.docs.now().id;
        assert_eq!(d.n.aim(&Act::Tab(id), (0.0, 0.0), &d.kit()), Some(Menu::Tab(id)));
        assert_eq!(d.n.aim(&Act::Close(Some(id)), (0.0, 0.0), &d.kit()), Some(Menu::Tab(id)));
        assert_eq!(d.n.aim(&Act::New, (0.0, 0.0), &d.kit()), None);
        for on in [Act::Strip, Act::Menu(Menu::Tabs)] {
            assert_eq!(d.n.aim(&on, (0.0, 0.0), &d.kit()), Some(Menu::Tabs));
        }
        // En un campo, lo mismo.
        d.key("ctrl+f");
        d.write("largo");
        let r = d.n.fit(&d.kit()).fields[WHAT];
        d.n.aim(&Act::Field(WHAT), (r.x + 17.0, r.y + 5.0), &d.kit());
        d.write("-");
        assert_eq!(d.field(WHAT), "la-rgo");
    }

    #[test]
    fn cambiar_de_pestaña_suelta_lo_cogido_con_el_raton() {
        let mut d = Desk::new();
        ["a", "b"].iter().for_each(|name| d.open(name, &format!("uno dos {name}")));
        // Se estaba eligiendo en una: ni ella ni la otra siguen al ratón.
        d.press(0.0, 0.0, false);
        d.key("ctrl+tab");
        let to = d.at(5.0, 0.0);
        d.n.moved(to, &d.kit());
        d.step();
        assert_eq!((d.text().as_str(), d.picked().as_str()), ("uno dos a", ""));
        d.key("ctrl+tab");
        d.n.moved(to, &d.kit());
        d.step();
        assert_eq!((d.text().as_str(), d.picked().as_str()), ("uno dos b", ""));
        // Tampoco una pestaña, que vuelve a su sitio.
        let id = d.n.docs.now().id;
        let r = d.find(&Act::Tab(id)).unwrap();
        let at = (r.x + 9.0, r.y + 9.0);
        d.n.press(&Act::Tab(id), at, false, &d.kit());
        d.n.moved((at.0 - 30.0, at.1), &d.kit());
        d.step();
        assert_eq!(d.find(&Act::Tab(id)).map(|r| r.x), Some(r.x - 30.0));
        d.key("ctrl+tab");
        d.n.moved((r.x - 300.0, r.y), &d.kit());
        assert_eq!((d.names(), d.find(&Act::Tab(id)).map(|r| r.x)), (vec!["a".into(), "b".into()], Some(r.x)));
    }

    #[test]
    fn esc_suelta_lo_que_lleve_el_raton() {
        let mut d = Desk::new();
        d.open("a.txt", &"uno dos\n".repeat(100));
        // Un trozo que se estaba llevando se queda donde estaba.
        d.keys("shift+ctrl+right");
        d.press(1.0, 0.0, false);
        let to = d.at(6.0, 3.0);
        d.n.moved(to, &d.kit());
        assert!(d.key("esc"));
        d.n.release(false, &d.kit());
        assert!(d.n.doc().is_clean());
        // Y lo que se elige tirando hacia abajo deja de correr.
        d.press(1.0, 0.0, false);
        let to = d.at(1.0, 50.0);
        d.n.moved(to, &d.kit());
        assert!(d.step());
        d.key("esc");
        assert!(!d.step());
        // También en un campo.
        d.keys("ctrl+f");
        d.write(&"largo".repeat(12));
        let r = d.n.fit(&d.kit()).fields[WHAT];
        assert!(d.n.press(&Act::Field(WHAT), (r.x + 1.0, r.y + 1.0), false, &d.kit()));
        d.n.moved((r.right() + 200.0, r.y), &d.kit());
        assert!(d.step());
        d.key("esc");
        // Aún queda contar lo que se busca.
        d.wait(5.0);
        assert!(!d.step() && !d.step() && d.n.seek.tool.is_some());
        // Otra vez, y se cierra la barra.
        d.key("esc");
        assert!(d.n.seek.tool.is_none());
    }

    #[test]
    fn llevarse_un_trozo_o_una_copia() {
        let mut d = Desk::new();
        d.write("uno dos");
        for copy in [true, false] {
            d.now += 1.0;
            d.key("ctrl+a");
            d.n.paste("uno dos", &d.kit());
            d.keys("home shift+ctrl+right");
            d.press(1.0, 0.0, false);
            let to = d.at(7.0, 0.0);
            d.n.moved(to, &d.kit());
            d.n.release(copy, &d.kit());
            let says = if copy { "uno dosuno " } else { "dosuno " };
            assert_eq!(d.text(), says);
        }
        // En el campo de buscar, además, se busca lo que queda.
        d.key("ctrl+a");
        d.n.paste("ab ba", &d.kit());
        d.keys("home ctrl+f");
        d.write("ab");
        assert_eq!(d.picked(), "ab");
        d.keys("home shift+right");
        let r = d.n.fit(&d.kit()).fields[WHAT];
        d.n.press(&Act::Field(WHAT), (r.x + 3.0, r.y + 9.0), false, &d.kit());
        d.n.moved((r.x + 20.0, r.y + 9.0), &d.kit());
        d.n.release(false, &d.kit());
        assert_eq!((d.field(WHAT).as_str(), d.picked().as_str()), ("ba", "ba"));
    }

    #[test]
    fn dos_clics_en_cosas_distintas_no_son_dobles() {
        let mut d = Desk::new();
        let p = d.n.fit(&d.kit());
        let at = (p.strip.right() - 5.0, p.strip.bottom());
        let mut press = |on: Act| {
            d.n.press(&on, at, false, &d.kit());
            d.n.release(false, &d.kit());
            d.step();
            d.names().len()
        };
        assert_eq!([Act::Sheet, Act::Strip].map(&mut press), [1, 1]);
        // Tres seguidos son dos y otro más.
        assert_eq!([Act::Strip, Act::Strip].map(&mut press), [2, 2]);
    }

    #[test]
    fn lo_que_tapa_una_pregunta_no_se_pulsa() {
        let mut d = Desk::new();
        d.write("uno");
        d.key("ctrl+w");
        assert!(d.n.press(&Act::Veil, (9.0, 9.0), false, &d.kit()));
        d.n.release(false, &d.kit());
        assert_eq!(d.answers().len(), 3);
        d.click(Act::Answer(Answer::Discard));
        assert!(d.answers().is_empty());
    }

    #[test]
    fn dos_clics_no_contestan_a_dos_preguntas() {
        let mut d = Desk::new();
        for t in ["uno", "dos", "tres"] {
            d.write(t);
            d.key("ctrl+n");
        }
        let last = d.n.doc().id;
        d.act(Act::CloseOthers(last));
        let now = |d: &mut Desk, wait: f64| {
            d.now += wait;
            d.click(Act::Answer(Answer::Discard));
            d.names().join(" ")
        };
        assert_eq!(now(&mut d, 0.0), "dos tres ");
        assert_eq!(now(&mut d, 0.2), "dos tres ");
        assert_eq!(now(&mut d, 0.4), "tres ");
        // Con el teclado cada respuesta es una pulsación.
        d.keys("right enter");
        assert_eq!(d.names(), [""]);
    }

    #[test]
    fn el_puntero_de_los_textos_solo_sale_donde_se_escribe() {
        let mut d = Desk::new();
        d.write("hola mundo");
        d.key("ctrl+f");
        let is = |d: &mut Desk, on: Act, at| d.n.is_text(Some(&on), at, &d.kit());
        let (in_text, in_field) = (d.at(2.5, 0.0), d.n.fit(&d.kit()).fields[WHAT]);
        let in_field = (in_field.x + 12.0, in_field.y + 5.0);
        assert!(is(&mut d, Act::Sheet, in_text) && is(&mut d, Act::Field(WHAT), in_field));
        for on in [Act::Down, Act::Strip, Act::New] {
            assert!(!is(&mut d, on, in_text));
        }
        assert!(!d.n.is_text(None, in_text, &d.kit()));
        // En lo elegido, no: desde ahí se lleva a otro sitio.
        d.write("la");
        assert!(!is(&mut d, Act::Field(WHAT), in_field) || d.picked() == "la");
        assert_eq!(d.picked(), "la");
        assert!(!is(&mut d, Act::Sheet, in_text));
        d.key("shift+home");
        assert!(!is(&mut d, Act::Field(WHAT), in_field));
        // Mientras se elige sigue saliendo aunque se pase por encima de otra cosa.
        d.press(6.5, 0.0, false);
        assert!(is(&mut d, Act::Down, in_text) && d.n.is_text(None, in_text, &d.kit()));
        d.n.release(false, &d.kit());
        assert!(!is(&mut d, Act::Down, in_text));
        let bar = (895.0, 100.0);
        d.n.press(&Act::Down, bar, false, &d.kit());
        assert!(!is(&mut d, Act::Sheet, in_text));
        d.n.release(false, &d.kit());
        // Con una pregunta delante no hay donde escribir, ni mientras se abre un archivo.
        assert!(is(&mut d, Act::Sheet, in_text));
        d.key("ctrl+w");
        assert!(!is(&mut d, Act::Sheet, in_text));
        d.key("right");
        d.key("enter");
        d.n.open(vec!["C:\\a.txt".into()]);
        d.step();
        assert!(!is(&mut d, Act::Sheet, in_text));
    }

    #[test]
    fn mientras_se_abre_no_se_toca() {
        let mut d = Desk::new();
        d.files.insert("C:\\a.txt".into(), ("uno\nuno".into(), 1));
        d.n.open(vec!["C:\\a.txt".into()]);
        d.step();
        let (code, eol) = (d.n.doc().code, d.n.doc().pad.writer.eol());
        d.write("x");
        d.n.paste("y", &d.kit());
        d.act(Act::Eol(Eol::Cr));
        d.act(Act::Code(Code { kind: Kind::Utf16Be, mark: true }));
        assert_eq!((d.text().as_str(), d.n.doc().code, d.n.doc().pad.writer.eol()), ("", code, eol));
        d.serve();
        assert_eq!((d.text().as_str(), d.n.title().as_str()), ("uno\nuno", "a.txt - Bloc de notas"));
    }

    #[test]
    fn las_barras_se_arrastran() {
        let mut d = Desk::new();
        d.open("a.txt", &"línea\r\n".repeat(1000));
        let line = |d: &mut Desk| {
            let kit = d.kit();
            let at = d.n.docs.now().pad.view(kit.page).seen()[0].piece.at.start;
            d.n.docs.now().pad.writer.text().line_at(at)
        };
        let bar = d.find(&Act::Down).unwrap();
        let x = bar.x + 5.0;
        // Fuera de la marca, la lleva ahí; y desde entonces va con el ratón.
        assert!(d.n.press(&Act::Down, (x, bar.y + bar.h / 2.0), false, &d.kit()));
        assert!((480..500).contains(&line(&mut d)), "{}", line(&mut d));
        d.n.moved((x, bar.bottom() + 50.0), &d.kit());
        let last = line(&mut d);
        assert!((960..1000).contains(&last), "{last}");
        d.n.moved((x, bar.y - 50.0), &d.kit());
        assert_eq!(line(&mut d), 0);
        d.n.release(false, &d.kit());
        d.n.moved((x, bar.bottom()), &d.kit());
        assert_eq!(line(&mut d), 0);
        // Cogiendo la marca, no salta, sea por donde sea.
        d.n.press(&Act::Down, (x, bar.y + 200.0), false, &d.kit());
        d.n.release(false, &d.kit());
        let was = line(&mut d);
        let mark = {
            let p = d.n.fit(&d.kit());
            d.n.marks(&p, &d.kit()).0
        };
        for y in [mark.y + 2.0, mark.bottom() - 2.0] {
            d.n.press(&Act::Down, (x, y), false, &d.kit());
            assert!(line(&mut d).abs_diff(was) <= 1, "{} y era {was}", line(&mut d));
            d.n.release(false, &d.kit());
        }
        // Hacia los lados.
        assert!(d.find(&Act::Across).is_none());
        d.room.0 = 420.0;
        d.act(Act::Wrap);
        d.write(&"a".repeat(60));
        let bar = d.find(&Act::Across).unwrap();
        assert!(d.n.press(&Act::Across, (bar.x, bar.y + 5.0), false, &d.kit()));
        let kit = d.kit();
        assert_eq!(d.n.docs.now().pad.view(kit.page).left(), 0.0);
        d.n.moved((bar.right(), 0.0), &d.kit());
        assert!(d.n.docs.now().pad.view(kit.page).left() > 200.0);
        d.n.moved((bar.x + bar.w / 2.0, 0.0), &d.kit());
        d.n.release(false, &d.kit());
        let left = |d: &mut Desk| {
            let kit = d.kit();
            d.n.docs.now().pad.view(kit.page).left()
        };
        let was = left(&mut d);
        let mark = {
            let p = d.n.fit(&d.kit());
            d.n.marks(&p, &d.kit()).1
        };
        for x in [mark.x + 2.0, mark.right() - 2.0] {
            d.n.press(&Act::Across, (x, mark.y + 5.0), false, &d.kit());
            assert!((left(&mut d) - was).abs() <= 2.0, "{} y era {was}", left(&mut d));
            d.n.release(false, &d.kit());
        }
    }

    #[test]
    fn las_pestañas_se_arrastran_y_se_cierran() {
        let mut d = Desk::new();
        for name in ["a", "b", "c"] {
            d.open(name, name);
        }
        let ids: Vec<u64> = d.n.docs.all().iter().map(|d| d.id).collect();
        let r = d.find(&Act::Tab(ids[0])).unwrap();
        let at = (r.x + 30.0, r.y + 10.0);
        assert!(d.n.press(&Act::Tab(ids[0]), at, false, &d.kit()));
        assert_eq!(d.n.docs.at(), 0, "se ve al pulsarla");
        for x in 0..250 {
            d.n.moved((at.0 + x as f32, at.1), &d.kit());
            d.step();
        }
        assert_eq!(d.names(), ["b", "c", "a"]);
        assert_eq!(d.n.docs.at(), 2);
        // El ratón avisa muchas veces entre un cuadro y otro.
        for _ in 0..4 {
            d.n.moved(at, &d.kit());
        }
        assert_eq!(d.names(), ["a", "b", "c"]);
        for _ in 0..4 {
            d.n.moved((at.0 + 250.0, at.1), &d.kit());
        }
        assert_eq!(d.names(), ["b", "c", "a"]);
        d.step();
        d.n.release(false, &d.kit());
        // La del medio del ratón y la «x».
        d.open("d", "d");
        let last = d.n.docs.now().id;
        for (on, left) in [(Act::Tab(ids[1]), 3), (Act::Close(Some(last)), 2), (Act::New, 2), (Act::Sheet, 2)] {
            d.n.middle(&on, &d.kit());
            d.step();
            assert_eq!(d.names().len(), left, "{on:?}");
        }
        assert_eq!(d.names(), ["c", "a"]);
        d.click(Act::Close(Some(ids[2])));
        assert_eq!(d.names(), ["a"]);
        // Dos clics en el hueco, una nueva.
        d.click(Act::Strip);
        d.click(Act::Strip);
        assert_eq!(d.names().len(), 2);
    }

    #[test]
    fn la_rueda() {
        let mut d = Desk::new();
        d.open("a.txt", &"línea\r\n".repeat(1000));
        let top = |d: &mut Desk| {
            let kit = d.kit();
            let v = d.n.docs.now().pad.view(kit.page);
            let s = &v.seen()[0];
            s.piece.at.start as i32 / 8 * 20 - s.y
        };
        let at = d.at(1.0, 1.0);
        d.n.wheel(-1.0, 3.0, false, false, at, &d.kit());
        d.step();
        assert_eq!(top(&mut d), 60);
        d.moves = true;
        d.n.wheel(-1.0, 3.0, false, false, at, &d.kit());
        assert!(d.step());
        d.now += 0.05;
        d.step();
        assert!((61..120).contains(&top(&mut d)), "poco a poco");
        d.wait(1.0);
        assert_eq!(top(&mut d), 120);
        assert_eq!(d.head(), 0, "el cursor se queda donde está");
        // Con Ctrl cambia el tamaño, y de poco en poco también suma.
        d.n.wheel(1.0, 3.0, true, false, at, &d.kit());
        (0..4).for_each(|_| d.n.wheel(0.25, 3.0, true, false, at, &d.kit()));
        assert_eq!(d.n.prefs.zoom, 120);
        d.n.wheel(-3.0, 3.0, true, false, at, &d.kit());
        assert_eq!((d.n.prefs.zoom, top(&mut d)), (90, 120));
        // Con Mayús, a los lados.
        d.room.0 = 420.0;
        d.act(Act::Wrap);
        d.write(&"a".repeat(60));
        d.key("home");
        d.n.wheel(-1.0, 3.0, false, true, at, &d.kit());
        let kit = d.kit();
        assert!(d.n.docs.now().pad.view(kit.page).left() > 20.0);
    }

    #[test]
    fn la_rueda_avanza_segun_lo_que_se_ve() {
        let mut d = Desk::new();
        d.open("a.txt", &"línea\r\n".repeat(1000));
        let seen = |d: &mut Desk| {
            let kit = d.kit();
            d.n.docs.now().pad.view(kit.page).seen().iter().map(|s| (s.piece.at.start / 8, s.y)).collect::<Vec<_>>()
        };
        // Lo mismo a doble tamaño, donde caben la mitad.
        for scale in [1.0, 2.0] {
            d.scale = scale;
            let at = d.at(1.0, 1.0);
            d.n.wheel(-1.0, 4.0, false, false, at, &d.kit());
            d.step();
            let (rows, high) = (seen(&mut d), d.n.fit(&d.kit()).sheet.h * scale);
            assert_eq!(rows[0], (4, 0), "a {scale}");
            let end = rows[rows.len() - 1].1 as f32;
            assert!(end < high && end + 20.0 >= high, "{end} de {high}");
            // Nunca más de lo que se ve, por muchos renglones que avance en este equipo.
            d.n.wheel(-1.0, 1000.0, false, false, at, &d.kit());
            d.step();
            let (line, y) = seen(&mut d)[0];
            assert_eq!(line as i32 * 20 - y, 80 + high as i32);
            d.key("ctrl+home");
        }
        // Los empujones pequeños de un panel táctil no dan tiempo a moverse despacio.
        (d.scale, d.moves) = (1.0, true);
        let at = d.at(1.0, 1.0);
        for (turns, goes_on) in [(-0.3, false), (-1.0, true)] {
            d.wait(1.0);
            d.n.wheel(turns, 3.0, false, false, at, &d.kit());
            d.now += 0.07;
            assert_eq!(d.step(), goes_on, "{turns}");
        }
    }

    #[test]
    fn la_rueda_en_la_tira() {
        let mut d = Desk::new();
        (0..14).for_each(|i| d.open(&format!("{i}"), ""));
        d.key("ctrl+1");
        let p = d.n.fit(&d.kit());
        let at = (p.strip.x + 20.0, p.strip.y + 5.0);
        let mut roll = |turns: f32| {
            d.n.wheel(turns, 3.0, false, false, at, &d.kit());
            d.step();
            d.n.strip.places(d.now)[0].1
        };
        assert_eq!([0.0, -1.0, 0.5, 9.0].map(&mut roll), [0.0, -80.0, -40.0, 0.0]);
    }

    #[test]
    fn elegir_en_un_campo_corre_con_el_raton() {
        let mut d = Desk::new();
        d.keys("ctrl+f");
        d.write(&"largo".repeat(12));
        d.key("home");
        let r = d.n.fit(&d.kit()).fields[WHAT];
        d.n.press(&Act::Field(WHAT), (r.x + 1.0, r.y + 1.0), false, &d.kit());
        d.n.moved((r.right() + 50.0, r.y), &d.kit());
        let left = |d: &mut Desk| {
            let kit = d.kit();
            d.n.seek.fields[WHAT].view(kit.field).left()
        };
        d.wait(9.0);
        assert!(left(&mut d) + r.w >= 60.0 * 8.0, "{} de {}", left(&mut d), r.w);
        d.n.release(false, &d.kit());
        assert_eq!(d.n.seek.fields[WHAT].writer.picked(), 0..60);
    }

    #[test]
    fn el_cursor_parpadea_un_rato() {
        let mut d = Desk::new();
        d.now = 100.0;
        d.write("a");
        let lit = |d: &mut Desk| d.n.is_lit(d.now);
        assert!(lit(&mut d));
        // Al soltar el ratón vuelve a empezar.
        d.press(0.0, 0.0, false);
        d.now += 0.7;
        assert!(!lit(&mut d));
        d.n.release(false, &d.kit());
        assert!(lit(&mut d));
        let since = d.now;
        let mut changes = vec![];
        while let Some(next) = d.n.due(d.now).filter(|_| changes.len() < 50) {
            assert!(next > d.now);
            let was = lit(&mut d);
            d.now = next + 1e-6;
            d.step();
            if lit(&mut d) != was {
                changes.push(((d.now - since) * 10.0).round() / 10.0);
            }
            d.keep();
        }
        assert_eq!(changes, [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0]);
        for _ in 0..20 {
            assert!(lit(&mut d), "se queda encendido");
            d.now += 0.25;
        }
        // El botón derecho también lo enciende. Y lo último que se espera es que acabe, sea cuando sea.
        d.key("home");
        d.n.here.blink = Some(0.53);
        d.now += 0.6;
        assert!(!lit(&mut d));
        let at = d.at(0.0, 0.0);
        d.n.aim(&Act::Sheet, at, &d.kit());
        assert!(lit(&mut d));
        d.now += 4.9;
        assert_eq!(d.n.due(d.now).map(|t| (t - d.now) as f32), Some(0.1));
        // Con otra ventana delante no hay cursor, ni nada que esperar.
        d.write("b");
        d.act(Act::Keep);
        d.keep();
        d.step();
        d.n.front = false;
        assert!(!lit(&mut d));
        assert_eq!(d.n.due(d.now), None);
        // Si en este equipo no parpadea, tampoco aquí.
        d.n.front = true;
        d.n.here.blink = None;
        d.write("c");
        assert!(lit(&mut d) && d.n.due(d.now).is_none());
    }

    #[test]
    fn lo_no_guardado_se_apunta_tras_un_rato() {
        let mut d = Desk::new();
        d.n.here.blink = None;
        d.write("a");
        let since = d.now;
        assert_eq!(d.asks(), []);
        // Seguir escribiendo no lo va dejando para luego.
        d.now += 1.5;
        d.write("b");
        assert_eq!(d.n.due(d.now).map(|t| (t - since) as f32), Some(2.0));
        d.now = since + 2.0;
        d.step();
        assert_eq!(d.asks(), [Ask::Keep]);
        assert_eq!(d.n.docs.keep().texts.len(), 1);
        d.step();
        assert_eq!((d.asks(), d.n.due(d.now)), (vec![], None));
        // Un texto grande, más de tarde en tarde: se escribe entero cada vez.
        d.n.paste(&"a".repeat(9_999_998), &d.kit());
        d.step();
        let since = d.now;
        assert_eq!(d.n.due(d.now).map(|t| (t - since) as f32), Some(10.0));
        // Si no se quiere recordar, no se apunta. Quitar lo que hubiera es enseguida.
        d.act(Act::Keep);
        assert_eq!(d.asks(), [Ask::Prefs, Ask::Keep]);
        assert!(!d.n.docs.keeps && !d.n.prefs.keep);
        d.n.docs.keep();
        d.write("c");
        assert_eq!(d.n.due(d.now), None);
    }

    #[test]
    fn lo_que_no_se_pudo_apuntar_se_intenta_mas_tarde() {
        let mut d = Desk::new();
        d.n.here.blink = None;
        d.write("a");
        d.wait(2.0);
        assert_eq!(d.asks(), [Ask::Keep]);
        let k = d.n.docs.keep();
        d.n.not_kept(k.gone, d.now);
        // Seguir escribiendo no lo adelanta.
        let since = d.now;
        d.wait(20.0);
        d.write("b");
        assert_eq!((d.asks(), d.n.due(d.now).map(|t| (t - since) as f32)), (vec![], Some(30.0)));
        d.now = since + 30.0;
        d.step();
        assert_eq!(d.asks(), [Ask::Keep]);
        let k = d.n.docs.keep();
        assert_eq!((k.texts.len(), k.session.tabs.len()), (1, 1));
        d.step();
        assert_eq!((d.asks(), d.n.due(d.now)), (vec![], None));
    }

    #[test]
    fn se_puede_no_recordar_lo_que_se_abre() {
        let mut d = Desk::new();
        d.open("a.txt", "1");
        d.asks();
        d.act(Act::Recents);
        assert!(d.n.prefs.recent.is_empty() && !d.n.prefs.recents && d.asks() == [Ask::Prefs]);
        d.open("b.txt", "2");
        assert_eq!((d.n.prefs.recent.len(), d.asks()), (0, vec![]));
        // Los ajustes de otra ventana que aún no lo sabía.
        d.n.adjust(Prefs { recents: false, recent: vec!["C:\\c.txt".into()], ..Prefs::default() });
        assert!(d.n.prefs.recent.is_empty());
        d.act(Act::Recents);
        d.open("c.txt", "3");
        assert_eq!(d.n.prefs.recent, ["C:\\notas\\c.txt"]);
    }

    #[test]
    fn se_dice_que_se_esta_abriendo_si_tarda() {
        let mut d = Desk::new();
        d.n.here.blink = None;
        d.n.open(vec!["C:\\a.txt".into()]);
        d.step();
        assert!(!d.n.is_slow(d.now));
        assert_eq!(d.n.due(d.now), Some(d.now + SLOW));
        d.now += SLOW;
        d.step();
        assert!(d.n.is_slow(d.now));
        d.files.insert("C:\\a.txt".into(), ("uno".into(), 1));
        d.serve();
        assert!(!d.n.is_slow(d.now));
        assert_eq!(d.text(), "uno");
    }

    #[test]
    fn los_ajustes_de_otra_ventana_valen_aqui() {
        let mut d = Desk::new();
        d.write("a");
        d.n.adjust(Prefs { keep: false, size: -3.0, ..Prefs::default() });
        assert!(!d.n.docs.keeps && d.n.prefs.size > 0.0);
        d.act(Act::Quit);
        d.serve();
        assert_eq!(d.answers(), [Answer::Save, Answer::Discard, Answer::Cancel]);
    }

    #[test]
    fn abrir_uno_es_para_escribir_en_el() {
        let mut d = Desk::new();
        d.open("a.txt", "1");
        d.key("ctrl+f");
        // Aunque ya esté abierto, y sea el que se ve.
        d.open("a.txt", "1");
        d.write("2");
        assert_eq!((d.names().len(), d.text().as_str()), (1, "21"));
    }

    #[test]
    fn cada_letra_tiene_su_numero() {
        let f = Font::new("Consolas", 14.0, 400);
        let all = [
            f.clone(),
            Font { family: "Arial".into(), ..f.clone() },
            Font { size: 14.5, ..f.clone() },
            Font { weight: 700, ..f.clone() },
            Font { italic: true, ..f.clone() },
        ];
        let stamps: std::collections::BTreeSet<u64> = all.iter().map(stamp).collect();
        assert_eq!((stamps.len(), stamp(&f) == stamp(&f.clone())), (all.len(), true));
    }

    #[test]
    fn el_nombre_y_la_carpeta_de_un_archivo() {
        for path in ["C:\\uno\\dos\\a.txt", "C:/uno/dos/a.txt", "\\\\equipo\\dos\\a.txt"] {
            assert_eq!((name_of(path), folder_of(path)), ("a.txt", "dos"));
        }
        assert_eq!((name_of("C:\\a.txt"), folder_of("C:\\a.txt")), ("a.txt", "C:"));
        assert_eq!((name_of("a.txt"), folder_of("a.txt")), ("a.txt", ""));
    }

    #[test]
    fn lo_copiado_lleva_los_saltos_de_windows() {
        assert_eq!(crlf("a\r\nb\nc\rd\n\ne\r\r\n"), "a\r\nb\r\nc\r\nd\r\n\r\ne\r\n\r\n");
    }

    #[test]
    fn los_ajustes_del_archivo_pueden_decir_cualquier_cosa() {
        let read = |t: &str| toml::from_str::<Prefs>(t).unwrap().tidy();
        assert_eq!(read(""), Prefs::default());
        let p = read("zoom = 7\nsize = 0.0\nweight = 5000\nfamily = '  '\notra = 1");
        assert_eq!((p.zoom, p.size, p.weight, p.family.as_str()), (10, 1.0, 1000, "Consolas"));
        let p = read("zoom = 9999\nsize = 5000\nweight = 0\nrecent = ['a', 'A', '', 'b']");
        assert_eq!((p.zoom, p.size, p.weight), (500, 500.0, 1));
        assert_eq!(p.recent, ["a", "b"]);
        let p = Prefs { size: f32::NAN, recent: (0..99).map(|i| i.to_string()).collect(), ..Prefs::default() }.tidy();
        assert_eq!((p.size, p.recent.len()), (11.0, RECENT));
        let p = Prefs { size: 12.0, zoom: 150, italic: true, weight: 700, ..Prefs::default() };
        assert_eq!(p.font(), Font { italic: true, ..Font::new("Consolas", 24.0, 700) });
        let p = read("[paper]\nkind = -4\nmargins = [-1.0, nan, 5000.0, 12.5]\nheader = '&f'");
        assert_eq!((p.paper.kind, p.paper.margins), (0, [0.0, 25.0, 200.0, 12.5]));
        assert_eq!((p.paper.header.as_str(), p.paper.footer.as_str()), ("&f", "&p"));
    }

    /// Lo que hay debajo del ratón.
    fn under(d: &mut Desk, at: (f32, f32)) -> Option<Act> {
        let (s, acts) = d.draw();
        s.at(at.0, at.1).map(|i| match s.hits[i].command {
            Command::Pick(i) => acts[i].clone(),
            _ => panic!("{:?}", s.hits[i]),
        })
    }

    /// Una cosa cualquiera de un menú.
    fn some(items: &[Item<Act>], dice: &mut Dice) -> Option<Act> {
        match &items.get(dice.below(items.len().max(1)))?.does {
            Does::Act(a) | Does::Switch(_, a) => Some(a.clone()),
            Does::More(items) => some(items, dice),
            _ => None,
        }
    }

    fn some_path(dice: &mut Dice) -> String {
        format!(
            "C:\\{}\\{}.txt",
            ["uno", "dos"][dice.below(2)],
            ["a", "B", "b", "largo ".repeat(9).trim()][dice.below(4)]
        )
    }

    /// Hace una cosa cualquiera. Devuelve si la ventana sigue abierta.
    fn wild(d: &mut Desk, dice: &mut Dice, clip: &mut String, is_held: &mut bool) -> bool {
        const WORDS: [&str; 10] = ["a", "é", "\u{301}", "👍🏽", " ", "\t", "una frase ", "malx y y ", "ש", "1"];
        const KEYS: [u16; 33] = [
            BACK, TAB, ENTER, ESC, DELETE, PAGE_UP, PAGE_DOWN, 0x23, 0x24, LEFT, UP, RIGHT, DOWN, 0x41, 0x43, 0x46,
            0x47, 0x48, 0x4E, 0x4F, 0x50, 0x53, 0x54, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x31, 0x39, 0x72, 0x74, 0xBB,
        ];
        let is = |dice: &mut Dice, n: usize| dice.below(n) == 0;
        let at = |dice: &mut Dice, long: f32| dice.below(long as usize + 40) as f32 - 20.0;
        let at = (at(dice, d.room.0), at(dice, d.room.1));
        match dice.below(32) {
            0..=6 => d.n.write(WORDS[dice.below(WORDS.len())], &d.kit()),
            7..=13 => {
                let (vk, ctrl, shift, alt) = (KEYS[dice.below(KEYS.len())], is(dice, 2), is(dice, 3), is(dice, 20));
                d.n.key(vk, ctrl, shift, alt, &d.kit());
            }
            14..=19 if *is_held && is(dice, 2) => d.n.moved(at, &d.kit()),
            14..=19 if *is_held => {
                d.n.release(is(dice, 2), &d.kit());
                *is_held = false;
            }
            14..=19 => {
                if let Some(a) = under(d, at) {
                    *is_held = d.n.press(&a, at, is(dice, 4), &d.kit());
                    if !*is_held {
                        d.n.act(a, &d.kit());
                    }
                }
            }
            20 => {
                let on = under(d, at);
                let menu =
                    if is(dice, 3) { d.n.aim_here(&d.kit()) } else { on.and_then(|a| d.n.aim(&a, at, &d.kit())) };
                d.n.asks.extend(menu.map(Ask::Menu));
            }
            21 => {
                if let Some(a) = under(d, at) {
                    d.n.middle(&a, &d.kit());
                }
            }
            22 => d.n.wheel([1.0, -1.0, -0.3, 9.0][dice.below(4)], 3.0, is(dice, 4), is(dice, 4), at, &d.kit()),
            23 => {
                d.room = [(900.0, 600.0), (420.0, 260.0), (733.0, 1200.0), (90.0, 30.0)][dice.below(4)];
                (d.scale, d.moves, d.n.front) = ([1.0, 1.25, 1.5][dice.below(3)], is(dice, 2), !is(dice, 4));
            }
            24 => {
                let path = some_path(dice);
                if is(dice, 3) {
                    d.files.remove(&path);
                } else {
                    let f = d.files.entry(path).or_default();
                    *f = ("otra cosa\n".repeat(dice.below(50)), f.1 + 1);
                }
                for (id, path) in d.n.docs.watched() {
                    let now = d.files.get(&path).map(|f| Mark { time: f.1, size: f.0.len() as u64 });
                    d.n.docs.noticed(id, now);
                }
            }
            25 => d.n.open(vec![some_path(dice)]),
            26 => d.n.asks.push(Ask::Menu([Menu::File, Menu::Edit, Menu::View][dice.below(3)])),
            27 => {
                let on = under(d, at);
                d.n.is_text(on.as_ref(), at, &d.kit());
            }
            _ if d.n.docs.asks.is_empty() => {}
            _ => {
                let bad = |dice: &mut Dice| {
                    let other = Trouble::Other("No se puede.".into());
                    [other, Trouble::Changed, Trouble::Binary, Trouble::Letters, Trouble::Missing][dice.below(5)]
                        .clone()
                };
                match d.n.docs.asks.remove(0) {
                    docs::Ask::Close { .. } => return false,
                    docs::Ask::Read { turn, .. } if is(dice, 4) => d.n.docs.read(turn, Err(bad(dice))),
                    docs::Ask::Write { turn, .. } if is(dice, 4) => d.n.docs.written(turn, Err(bad(dice))),
                    docs::Ask::Name { id, .. } if is(dice, 2) => d.n.docs.named(id, None),
                    a => d.do_ask(a),
                }
            }
        }
        for a in d.asks() {
            match a {
                Ask::Copy(text) => *clip = text,
                Ask::Cut(text) => {
                    *clip = text;
                    d.n.cut(&d.kit());
                }
                Ask::Paste => d.n.paste(clip, &d.kit()),
                Ask::Menu(m) => {
                    if let Some(a) = some(&d.n.menu(m), dice) {
                        d.n.act(a, &d.kit());
                    }
                }
                Ask::Keep => drop(d.n.docs.keep()),
                Ask::Open => d.n.open(vec![some_path(dice), some_path(dice)]),
                Ask::Font => d.n.adjust(Prefs { size: 20.0, ..d.n.prefs.clone() }),
                // Windows contesta cuando quiere.
                a @ (Ask::Check(_) | Ask::Suggest(_)) if is(dice, 2) => d.n.asks.push(a),
                Ask::Check(all) => {
                    d.n.spell.answer(all.into_iter().map(|t| (check(&t), t)).map(|(m, t)| (t, m)).collect());
                }
                Ask::Suggest(word) => d.n.suggested(&word, vec![word.replace('x', ""), "dos palabras".into()]),
                Ask::Learn(_) | Ask::Tongues => {}
                Ask::Print | Ask::Setup | Ask::Window | Ask::Folder(_) | Ask::Prefs => {}
            }
        }
        true
    }

    /// Dos dibujos iguales. Si no, dice lo primero en que se diferencian.
    fn same(a: &(Scene, Vec<Act>), b: &(Scene, Vec<Act>), when: &str) {
        for (a, b) in a.0.ops.iter().zip(&b.0.ops) {
            assert_eq!(a, b, "{when}");
        }
        assert!(a == b, "{when}");
    }

    #[test]
    fn a_golpes_no_se_rompe_y_quieto_no_cambia() {
        for seed in 1..=100 {
            let prefs = Prefs { spell: seed % 2 == 0, ..Prefs::default() };
            let (mut d, mut dice) = (Desk::with(prefs), Dice::new(seed));
            let (mut clip, mut is_held) = (String::from("uno\r\ndos"), false);
            for n in 0..60 {
                if !wild(&mut d, &mut dice, &mut clip, &mut is_held) {
                    break;
                }
                // Mientras el ratón tira del texto no se para.
                let mut frames = 0;
                while d.step() && frames < 300 {
                    d.now += 0.02;
                    frames += 1;
                }
                assert!(frames < 300 || is_held, "no se para nunca: partida {seed}, {n}");
                if frames == 300 {
                    continue;
                }
                // Si dice que no se mueve nada, se ve lo mismo hasta la hora que diga.
                let (seen, due) = (d.draw(), d.n.due(d.now));
                assert!(due.is_none_or(|t| t > d.now), "{due:?} a las {}: partida {seed}, {n}", d.now);
                let wait = due.map_or(10.0, |t| t - d.now);
                if wait < 1e-6 {
                    continue;
                }
                d.now += wait * 0.9;
                same(&d.draw(), &seen, &format!("cambia solo: partida {seed}, {n}"));
                assert!(!d.step() || is_held, "se mueve solo: partida {seed}, {n}");
                same(&d.draw(), &seen, &format!("cambia al mirarlo: partida {seed}, {n}"));
                assert_eq!(d.n.asked().map(|a| a.0), d.n.docs.question());
            }
        }
    }

    /// Con el corrector, como viene de serie.
    fn speller(name: &str, says: &str) -> Desk {
        let mut d = Desk::with(Prefs::default());
        d.n.here.blink = None;
        if name.is_empty() {
            d.write(says)
        } else {
            d.open(name, says)
        }
        d.wait(1.0);
        d.check();
        d.asks();
        d
    }

    /// Lo que se puede hacer con un menú, hasta donde empieza lo de siempre. Lo que está apagado, entre paréntesis.
    fn labels(menu: &[Item<Act>]) -> Vec<String> {
        let own = menu.iter().take_while(|i| i.text != "Deshacer");
        let text = |i: &Item<Act>| match i.does {
            Does::Line => "-".into(),
            Does::Title | Does::Nothing => format!("({})", i.text),
            _ => i.text.clone(),
        };
        own.map(text).collect()
    }

    /// El menú que saca el botón derecho en una letra de la hoja.
    fn right(d: &mut Desk, column: f32, row: f32) -> Vec<Item<Act>> {
        let at = d.at(column, row);
        let m = d.n.aim(&Act::Sheet, at, &d.kit()).unwrap();
        d.step();
        d.n.menu(m)
    }

    #[test]
    fn se_subraya_lo_mal_escrito_al_dejar_de_escribir() {
        let mut d = Desk::with(Prefs::default());
        d.n.here.blink = None;
        d.write("una malx y ");
        // Hay que volver a mirar aunque no pase nada.
        assert_eq!(d.n.due(d.now).map(|t| (t - d.now) as f32), Some(0.4));
        d.wait(0.39);
        assert_eq!((d.asks(), d.waves()), (vec![], vec![]));
        d.wait(0.02);
        assert_eq!(d.asks(), [Ask::Check(vec!["una malx y ".into()])]);
        assert_eq!(d.waves(), [""; 0]);
        d.n.spell.answer(vec![("una malx y ".into(), check("una malx y "))]);
        assert_eq!(d.waves(), ["malx"]);
        // Lo que se ve al bajar se pregunta una vez, y lo que ya se sabe, no.
        d.keys("enter enter");
        d.write("otra");
        d.wait(0.5);
        assert_eq!((d.check(), d.waves()), (vec!["otra".into()], vec!["malx".into()]));
        // En la barra de buscar no se corrige nada.
        d.act(Act::Tool(Tool::Find));
        d.write("pex ");
        d.wait(1.0);
        assert_eq!((d.check(), d.waves()), (vec![], vec!["malx".to_string()]));
    }

    #[test]
    fn se_corrige_lo_que_es_para_leer() {
        let mut d = speller("a.txt", "malx");
        assert!(d.n.is_spelled() && d.waves() == ["malx"]);
        d.open("b.rs", "pex");
        d.wait(1.0);
        assert!(!d.n.is_spelled() && d.check().is_empty() && d.waves().is_empty());
        let has = |d: &Desk, on| d.n.menu(Menu::View).iter().any(|i| i.does == Does::Switch(on, Act::Spell));
        assert!(has(&d, false) && !has(&d, true));
        d.asks();
        // Ahí se enciende solo para él, y no se recuerda.
        d.act(Act::Spell);
        d.wait(1.0);
        assert_eq!((d.check(), d.waves()), (vec!["pex".to_string()], vec!["pex".to_string()]));
        assert!(d.n.prefs.spell && d.asks().is_empty());
        d.open("c.rs", "pex");
        d.asks();
        assert!(!d.n.is_spelled());
        d.act(Act::Turn(false));
        assert!(d.n.is_spelled());
        d.act(Act::Spell);
        assert!(!d.n.is_spelled() && d.n.prefs.spell && d.waves().is_empty() && d.asks().is_empty());
        // En los demás, para todos.
        d.act(Act::Turn(false));
        assert!(d.n.is_spelled() && d.waves() == ["malx"]);
        d.act(Act::Spell);
        assert!(!d.n.is_spelled() && !d.n.prefs.spell && d.waves().is_empty());
        assert_eq!(d.asks(), [Ask::Prefs]);
        d.act(Act::New);
        assert!(!d.n.is_spelled());
        d.act(Act::Spell);
        assert!(d.n.is_spelled() && d.n.prefs.spell && d.asks() == [Ask::Prefs]);
        // Si se había encendido para uno y se guarda como texto, manda lo de ahora.
        d.open("d.rs", "malx");
        d.act(Act::Spell);
        d.n.docs.now().path = Some("C:\\notas\\d.txt".into());
        d.asks();
        d.act(Act::Spell);
        assert!(!d.n.is_spelled() && !d.n.prefs.spell && d.asks() == [Ask::Prefs]);
        d.act(Act::Spell);
        assert!(d.n.is_spelled() && d.n.prefs.spell);
    }

    #[test]
    fn con_el_boton_derecho_salen_las_sugerencias() {
        let mut d = speller("", "una malx y ");
        // En lo que está bien, lo de siempre.
        assert_eq!(labels(&right(&mut d, 1.5, 0.0)), [""; 0]);
        assert!(!d.n.is_thinking() && d.asks().is_empty());
        let menu = right(&mut d, 5.5, 0.0);
        assert_eq!(d.asks(), [Ask::Suggest("malx".into())]);
        // Mientras no contestan se dice, y se puede hacer lo demás.
        assert!(d.n.is_thinking());
        assert_eq!(labels(&menu), ["(Buscando sugerencias…)", "-", "Añadir al diccionario", "Omitir", "-"]);
        d.n.suggested("otra", vec!["nada".into()]);
        assert!(d.n.is_thinking(), "es de otra palabra");
        d.n.suggested("malx", vec!["mal".into(), "mala".into()]);
        assert!(!d.n.is_thinking());
        let menu = d.n.menu(Menu::Text);
        assert_eq!(labels(&menu), ["mal", "mala", "-", "Añadir al diccionario", "Omitir", "-"]);
        assert_eq!(menu[0].does, Does::Act(Act::Fix("mal".into())));
        // Si se apunta a otro sitio, ya no son para ese menú.
        assert_eq!(labels(&right(&mut d, 1.5, 0.0)), [""; 0]);
        right(&mut d, 5.5, 0.0);
        d.act(Act::Fix("mal".into()));
        // El cursor queda detrás, y se deshace de una vez.
        assert_eq!((d.text().as_str(), d.head(), d.picked().as_str()), ("una mal y ", 7, ""));
        assert_eq!(labels(&d.n.menu(Menu::Text)), [""; 0]);
        d.act(Act::Undo);
        assert_eq!(d.text(), "una malx y ");
        // De una palabra de la que no se sabe nada.
        right(&mut d, 5.5, 0.0);
        d.n.suggested("malx", vec![]);
        assert_eq!(labels(&d.n.menu(Menu::Text)), ["(Sin sugerencias)", "-", "Añadir al diccionario", "Omitir", "-"]);
        // En un campo no sale nada de esto.
        d.act(Act::Tool(Tool::Find));
        assert_eq!(labels(&d.n.menu(Menu::Field)), [""; 0]);
        assert_eq!(d.n.aim_here(&d.kit()), Some(Menu::Field));
        assert!(!d.n.is_thinking());
    }

    #[test]
    fn con_la_tecla_del_menu_tambien() {
        let mut d = speller("a.txt", "una malx");
        // Con el ratón hay que tocar la palabra, aunque el cursor quede pegado a ella.
        assert_eq!(labels(&right(&mut d, 12.5, 0.0)), [""; 0]);
        assert_eq!(d.head(), 8);
        d.keys("home");
        assert_eq!(d.n.aim_here(&d.kit()), Some(Menu::Text));
        assert!(!d.n.is_thinking());
        d.keys("ctrl+end");
        assert_eq!(d.n.aim_here(&d.kit()), Some(Menu::Text));
        assert_eq!(d.asks(), [Ask::Suggest("malx".into())]);
        d.n.suggested("malx", vec!["mal".into()]);
        // Lo de antes no vale para otro sitio.
        d.keys("home");
        d.n.aim_here(&d.kit());
        assert_eq!(labels(&d.n.menu(Menu::Text)), [""; 0]);
        d.keys("end");
        d.n.aim_here(&d.kit());
        d.act(Act::Fix("mal".into()));
        assert_eq!(d.text(), "una mal");
        // Con una pregunta delante, nada, aunque acabe de salir.
        d.n.docs.quit(false);
        assert_eq!(d.n.aim_here(&d.kit()), None);
    }

    #[test]
    fn lo_que_sobra_por_repetido_se_quita() {
        let mut d = speller("a.txt", "es la  la casa");
        assert_eq!(d.waves(), ["la"]);
        let menu = right(&mut d, 7.5, 0.0);
        assert_eq!(labels(&menu), ["Quitar la repetida", "Omitir", "-"]);
        assert!(!d.n.is_thinking() && d.asks().is_empty());
        assert_eq!(menu[0].does, Does::Act(Act::Fix(String::new())));
        d.act(Act::Fix(String::new()));
        assert_eq!((d.text().as_str(), d.head()), ("es la casa", 5));
        d.act(Act::Undo);
        right(&mut d, 7.5, 0.0);
        d.act(Act::Skip);
        assert_eq!((d.waves(), d.asks()), (vec![], vec![]));
        // Lo que se mira hacia atrás no empieza a media letra.
        let long = "ñ".repeat(GAP * 3 / 4);
        for before in ["", "a"] {
            let mut d = speller("a.txt", &format!("{before} la la {long}{before} la la"));
            d.keys("ctrl+end");
            d.n.aim_here(&d.kit());
            d.act(Act::Fix(String::new()));
            assert_eq!(d.text(), format!("{before} la la {long}{before} la"));
        }
    }

    #[test]
    fn una_palabra_se_puede_dar_por_buena() {
        let mut d = speller("a.txt", "malx pex\r\nMalx");
        assert_eq!(d.waves(), ["malx", "pex", "Malx"]);
        right(&mut d, 5.5, 0.0);
        d.asks();
        d.act(Act::Skip);
        assert_eq!((d.waves(), d.asks()), (vec!["malx".to_string(), "Malx".into()], vec![]));
        right(&mut d, 0.5, 1.0);
        d.asks();
        d.act(Act::Learn);
        assert_eq!((d.waves(), d.asks()), (vec![], vec![Ask::Learn("Malx".into())]));
        assert_eq!(d.text(), "malx pex\r\nMalx");
        // Ya no se apunta a nada.
        [Act::Learn, Act::Skip, Act::Fix("a".into())].into_iter().for_each(|a| d.act(a));
        assert!(d.asks().is_empty() && d.text() == "malx pex\r\nMalx");
    }

    #[test]
    fn si_mientras_cambia_el_texto_no_se_toca_nada() {
        let mut d = speller("a.txt", "una malx");
        right(&mut d, 5.5, 0.0);
        d.n.suggested("malx", vec!["mal".into()]);
        d.write("y");
        assert_eq!(labels(&d.n.menu(Menu::Text)), [""; 0]);
        [Act::Fix("mal".into()), Act::Learn, Act::Skip].into_iter().for_each(|a| d.act(a));
        assert_eq!(d.text(), "una maylx");
        // Tampoco en otro documento.
        d.act(Act::Undo);
        right(&mut d, 5.5, 0.0);
        d.open("b.txt", "una malx");
        d.asks();
        d.act(Act::Fix("mal".into()));
        d.act(Act::Learn);
        assert_eq!((d.text().as_str(), d.asks()), ("una malx", vec![]));
        assert!(!d.n.is_thinking());
    }

    #[test]
    fn sin_diccionario_se_dice_donde_se_ponen() {
        let mut d = speller("a.txt", "una malx");
        let item = |d: &Desk| d.n.menu(Menu::View).into_iter().find(|i| i.text.contains("ortográfic")).unwrap();
        assert_eq!(item(&d).does, Does::Switch(true, Act::Spell));
        d.act(Act::Spell);
        assert_eq!(item(&d).does, Does::Switch(false, Act::Spell));
        d.act(Act::Spell);
        d.wait(1.0);
        d.n.spell.lose();
        d.asks();
        d.wait(1.0);
        assert!(d.asks().is_empty() && d.waves().is_empty() && !d.n.is_spelled());
        assert_eq!(item(&d).does, Does::Act(Act::Tongues));
        d.act(Act::Tongues);
        assert_eq!(d.asks(), [Ask::Tongues]);
        // Ya hay uno.
        d.n.spell.forget(d.now);
        d.wait(1.0);
        assert_eq!((d.check(), d.waves()), (vec!["una malx".to_string()], vec!["malx".to_string()]));
    }

    #[test]
    fn acercar_y_alejar() {
        let mut d = Desk::new();
        d.keys("ctrl+plus ctrl+plus ctrl+minus");
        assert_eq!((d.n.prefs.zoom, d.asks()), (110, vec![Ask::Prefs; 3]));
        d.act(Act::ZoomTo(495));
        d.keys("ctrl+plus ctrl+plus");
        assert_eq!(d.n.prefs.zoom, 500);
        // A la decena que toque.
        for (from, key, to) in
            [(25, "ctrl+minus", 20), (25, "ctrl+plus", 30), (30, "ctrl+minus", 20), (15, "ctrl+minus", 10)]
        {
            d.act(Act::ZoomTo(from));
            d.key(key);
            assert_eq!(d.n.prefs.zoom, to, "{from}, {key}");
        }
        d.key("ctrl+minus");
        assert_eq!(d.n.prefs.zoom, 10);
        d.key("ctrl+0");
        assert_eq!(d.n.prefs.zoom, 100);
    }
}
