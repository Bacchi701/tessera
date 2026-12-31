//! Los documentos abiertos, que son pestañas: abrirlos, guardarlos, cerrarlos, lo que les haga otro
//! programa y lo que se recuerda de una vez para otra.
//!
//! Lo que solo sabe hacer Windows se le encarga a quien los usa, en [`Docs::asks`], y él contesta
//! cuando acabe. Mientras tanto se puede seguir escribiendo.

use crate::codec::{Code, Contents, Kind};
use crate::pad::Pad;
use crate::text::{Eol, Text};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// Cómo estaba un archivo: cuándo se cambió y lo que medía.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub time: u64,
    pub size: u64,
}

/// Cómo tiene que estar un archivo para escribir en él. Si no, es que lo ha cambiado otro programa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Was {
    Any,
    /// Como estaba, o que ya no esté.
    Same(Mark),
    Missing,
}

/// Por qué no se ha podido leer o escribir un archivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Missing,
    /// No es de texto.
    Binary,
    Folder,
    /// Es más grande de lo que se puede abrir.
    Big,
    /// Es de solo lectura.
    Locked,
    /// No está como tenía que estar.
    Changed,
    /// Tiene letras que no existen en esa codificación.
    Letters,
    /// Lo que diga Windows.
    Other(String),
}

/// Lo que hay que pedirle a Windows. Leer y escribir, en el orden en que se pide.
#[derive(Clone)]
pub enum Ask {
    /// Para [`Docs::read`]. Si no se dice cómo está escrito, hay que averiguarlo.
    Read { turn: u64, path: String, kind: Option<Kind> },
    /// Lo que se apuntó aparte con ese nombre, para [`Docs::recovered`].
    Recover { turn: u64, aside: String },
    /// Para [`Docs::written`].
    Write { turn: u64, path: String, code: Code, text: Text, was: Was },
    /// Preguntar dónde se guarda, con un nombre de partida, para [`Docs::named`].
    Name { id: u64, name: String },
    /// Cerrar la ventana. Si no se ha preguntado por lo que falta por guardar, antes hay que apuntarlo.
    Close { asked: bool },
}

/// Algo que hay que decir de un documento sin parar a quien escribe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Otro programa lo ha cambiado y aquí hay cambios sin guardar.
    Changed(Mark),
    /// El archivo ya no está.
    Gone,
    /// Tenía partes que no son texto en su codificación.
    Damaged,
}

/// Algo que hay que contestar antes de seguir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// Se cierra con cambios sin guardar.
    Unsaved,
    /// Al guardarlo se pierde lo que no se pudo leer.
    Damaged,
    NoRead(Trouble),
    /// Dónde y cómo se iba a escribir.
    NoWrite(Trouble, String, Code),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    SaveAs,
    /// En UTF-8, que tiene todas las letras.
    Utf8,
    /// Hacerlo de todas formas.
    Anyway,
    Create,
    /// Dejar lo de aquí y leer lo que hay ahora en el archivo.
    Reload,
    Discard,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: u64,
    pub doubt: Doubt,
}

impl Question {
    /// Lo que se puede contestar. La primera es la que vale con Intro.
    pub fn answers(&self) -> &'static [Answer] {
        use Answer::*;
        match &self.doubt {
            Doubt::Unsaved => &[Save, Discard, Cancel],
            Doubt::Damaged => &[SaveAs, Anyway, Cancel],
            Doubt::NoRead(Trouble::Missing) => &[Create, Cancel],
            Doubt::NoRead(Trouble::Binary) => &[Cancel, Anyway],
            Doubt::NoRead(_) => &[Cancel],
            Doubt::NoWrite(Trouble::Letters, ..) => &[Utf8, Cancel],
            Doubt::NoWrite(Trouble::Changed, ..) => &[Anyway, Reload, Cancel],
            Doubt::NoWrite(..) => &[SaveAs, Cancel],
        }
    }
}

enum Stage {
    /// Se leerá cuando se vea.
    Unread,
    Reading,
    Ready,
    /// Se está escribiendo ahí. `was` es la codificación que tenía al empezar, y `again`, que hay que
    /// volver a hacerlo con lo que se haya cambiado mientras.
    Saving {
        path: String,
        code: Code,
        was: Code,
        again: bool,
    },
}

/// Lo último que se encargó para un documento. Lo que conteste a algo de antes ya no vale.
#[derive(Default)]
struct Errand {
    turn: u64,
    /// Si es leer, cómo.
    kind: Option<Kind>,
    /// El texto que se ha dicho que se puede perder al leerlo otra vez.
    given: Option<u64>,
}

/// Lo no guardado, apuntado aparte.
struct Aside {
    name: String,
    /// De qué texto es, si está al día.
    stamp: Option<u64>,
}

pub struct Doc {
    pub id: u64,
    pub pad: Pad,
    pub path: Option<String>,
    /// Cómo se va a escribir, y cómo está escrito el archivo.
    pub code: Code,
    own: Code,
    /// Cómo estaba el archivo la última vez que se leyó o se escribió.
    mark: Option<Mark>,
    /// Tiene nombre, pero no hay ningún archivo que se llame así.
    is_missing: bool,
    is_damaged: bool,
    /// No es de texto, y se abre de todas formas.
    is_odd: bool,
    stage: Stage,
    errand: Errand,
    /// Se guardará en cuanto se haya leído.
    saves: bool,
    pub notice: Option<Notice>,
    /// Si se corrige, cuando se ha elegido solo para él.
    pub spell: Option<bool>,
    aside: Option<Aside>,
    /// Mientras no se ha leído, cómo se llama si no tiene archivo y dónde estaba el cursor.
    label: String,
    place: (usize, usize),
}

/// Una pestaña, para la próxima vez.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub path: Option<String>,
    /// Con qué nombre está aparte lo no guardado.
    pub aside: Option<String>,
    pub label: String,
    pub code: Code,
    pub own: Code,
    pub mark: Option<Mark>,
    /// No es de texto, y se abrió de todas formas.
    pub odd: bool,
    /// Desde dónde hasta dónde estaba elegido. El cursor, en el segundo.
    pub from: usize,
    pub head: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub at: usize,
    pub tabs: Vec<Tab>,
}

/// Lo que hay que escribir para no perder nada, en este orden.
#[derive(Default)]
pub struct Keep {
    pub texts: Vec<(String, Text)>,
    pub session: Session,
    /// Lo que estaba aparte y ya no hace falta.
    pub gone: Vec<String>,
}

/// Las que se pueden recuperar tras cerrarlas, y lo que pueden ocupar entre todas. La última, siempre.
const CLOSED: usize = 20;
const CLOSED_SIZE: usize = if cfg!(test) { 100 } else { 32 << 20 };
/// Lo que mide como mucho un nombre sacado de lo escrito, en letras.
const NAME: usize = 30;
/// Lo que Windows no deja poner en el nombre de un archivo.
const NOT_IN_NAMES: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

pub struct Docs {
    /// Nunca falta una.
    all: Vec<Doc>,
    at: usize,
    pub asks: Vec<Ask>,
    doubts: Vec<Question>,
    /// Los archivos que se han abierto o guardado, para la lista de recientes.
    pub used: Vec<String>,
    /// Las que se acaban de leer porque se han querido abrir, y no porque estuvieran abiertas.
    pub opened: Vec<u64>,
    /// Lo no guardado se recuerda de una vez para otra.
    pub keeps: bool,
    /// De las que hay que preguntar dónde se guardan. Se está preguntando por la primera.
    names: Vec<u64>,
    /// Las que se están cerrando.
    leaving: Vec<u64>,
    /// Se cierra la ventana, y si se recuerda lo que hay. Entonces no se quita ninguna: hasta el final
    /// se puede decir que no.
    quits: Option<bool>,
    /// Las cerradas, con el sitio en el que estaban.
    closed: Vec<(usize, Doc)>,
    /// Lo que se apuntó aparte y ya no hace falta.
    trash: Vec<String>,
    /// La lista tal como se recordó la última vez.
    listed: Vec<Item>,
    last: u64,
}

/// Lo que se recuerda de una sin contar el cursor: moverlo no es motivo para escribir en el disco.
type Item = (u64, Option<String>, Code, bool);

/// Windows no distingue mayúsculas en los nombres.
fn is_same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Los archivos que son para que los lea alguien.
const PROSE: [&str; 8] = ["txt", "text", "md", "markdown", "srt", "ass", "lrc", "lic"];

/// La carpeta de un archivo y su nombre.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once(['\\', '/']).unwrap_or(("", path))
}

/// Las primeras palabras de la primera línea que tenga alguna, sin las letras de `no`.
fn words(t: &Text, no: &[char]) -> String {
    let all = t.read(0..t.near(1024));
    let lines = all.lines().map(|l| l.chars().filter(|c| !c.is_control() && !no.contains(c)).collect::<String>());
    let line = lines.map(|l| l.trim().to_string()).find(|l| !l.is_empty()).unwrap_or_default();
    let Some((most, _)) = line.char_indices().nth(NAME) else { return line };
    // Una palabra a medias se deja fuera, salvo que sea la única.
    let is_whole = line[most..].starts_with(char::is_whitespace);
    let end = if is_whole { None } else { line[..most].rfind(char::is_whitespace) };
    line[..end.unwrap_or(most)].trim_end().into()
}

impl Doc {
    fn new(id: u64) -> Self {
        Self {
            id,
            pad: Pad::new(Text::default(), Eol::Crlf),
            path: None,
            code: Code::default(),
            own: Code::default(),
            mark: None,
            is_missing: false,
            is_damaged: false,
            is_odd: false,
            stage: Stage::Ready,
            errand: Errand::default(),
            saves: false,
            notice: None,
            spell: None,
            aside: None,
            label: String::new(),
            place: (0, 0),
        }
    }

    /// Con qué se la conoce: el nombre de su archivo o, si no tiene, sus primeras palabras.
    pub fn name(&self) -> String {
        match &self.path {
            Some(path) => split(path).1.into(),
            None if self.is_ready() => words(self.pad.writer.text(), &[]),
            None => self.label.clone(),
        }
    }

    /// Es para que lo lea alguien, y no un programa. Lo que aún no tiene nombre, también.
    pub fn is_prose(&self) -> bool {
        let name = self.path.as_ref().map_or("", |path| split(path).1);
        name.rsplit_once('.').is_none_or(|(_, kind)| PROSE.contains(&&*kind.to_lowercase()))
    }

    /// Ya se puede leer y escribir en él.
    pub fn is_ready(&self) -> bool {
        matches!(self.stage, Stage::Ready | Stage::Saving { .. })
    }

    /// Dice algo distinto de lo que se leyó o se guardó, o de otra manera.
    fn is_touched(&self) -> bool {
        !self.pad.writer.is_saved() || self.code != self.own
    }

    /// No hay nada que guardar.
    pub fn is_clean(&self) -> bool {
        match self.path {
            _ if !self.is_ready() => self.aside.is_none(),
            Some(_) => !self.is_touched() && !self.is_missing,
            None => self.pad.writer.text().is_empty(),
        }
    }

    /// Nadie la ha usado.
    fn is_blank(&self) -> bool {
        let w = &self.pad.writer;
        self.path.is_none() && self.is_ready() && w.text().is_empty() && !w.can_undo() && !w.can_redo()
    }

    /// Desde dónde está elegido y dónde está el cursor.
    fn place(&self) -> (usize, usize) {
        let (r, head) = (self.pad.writer.picked(), self.pad.writer.head());
        if self.is_ready() { (if head == r.end { r.start } else { r.end }, head) } else { self.place }
    }
}

impl Docs {
    /// `seed` tiene que ser distinto en cada ventana y cada vez: de él salen los nombres de lo que se
    /// apunta aparte.
    pub fn new(seed: u64) -> Self {
        Self {
            all: vec![Doc::new(seed)],
            at: 0,
            asks: vec![],
            doubts: vec![],
            used: vec![],
            opened: vec![],
            keeps: true,
            names: vec![],
            leaving: vec![],
            quits: None,
            closed: vec![],
            trash: vec![],
            listed: vec![],
            last: seed,
        }
    }

    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    pub fn all(&self) -> &[Doc] {
        &self.all
    }

    /// Cuál se ve.
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn now(&mut self) -> &mut Doc {
        &mut self.all[self.at]
    }

    /// Lo que hay que contestar antes de seguir.
    pub fn question(&self) -> Option<&Question> {
        self.doubts.first()
    }

    /// El nombre de cada una y, si hay otra que se llame igual, el de su carpeta.
    pub fn labels(&self) -> Vec<(String, Option<String>)> {
        let names: Vec<_> = self.all.iter().map(|d| (d.name(), d.path.as_deref())).collect();
        let mut times = HashMap::new();
        for (name, _) in names.iter().filter(|n| n.1.is_some()) {
            *times.entry(name.to_lowercase()).or_insert(0) += 1;
        }
        let label = |(name, path): (String, Option<&str>)| {
            let path = path.filter(|_| times[&name.to_lowercase()] > 1);
            let folder = path.map(|p| split(split(p).0).1.to_string());
            (name, folder)
        };
        names.into_iter().map(label).collect()
    }

    pub fn get(&mut self, id: u64) -> Option<&mut Doc> {
        self.all.iter_mut().find(|d| d.id == id)
    }

    /// En qué puesto está una.
    pub fn place(&self, id: u64) -> Option<usize> {
        self.all.iter().position(|d| d.id == id)
    }

    /// La que espera la respuesta a ese encargo.
    fn waits(&self, turn: u64) -> Option<usize> {
        self.all.iter().position(|d| d.errand.turn == turn)
    }

    fn find(&self, path: &str) -> Option<usize> {
        self.all.iter().position(|d| d.path.as_deref().is_some_and(|p| is_same(p, path)))
    }

    fn doubt(&mut self, id: u64, doubt: Doubt) {
        self.doubts.retain(|q| q.id != id);
        self.doubts.push(Question { id, doubt });
    }

    /// Enseña una, y la lee si faltaba.
    pub fn show(&mut self, i: usize) {
        self.at = i;
        self.load(i);
    }

    fn load(&mut self, i: usize) {
        let d = &mut self.all[i];
        if !matches!(d.stage, Stage::Unread) {
            return;
        }
        d.stage = Stage::Reading;
        match d.aside.as_ref().map(|a| a.name.clone()) {
            Some(aside) => {
                let turn = self.next();
                self.all[i].errand = Errand { turn, ..Errand::default() };
                self.asks.push(Ask::Recover { turn, aside });
            }
            None => self.fetch(i, None, None),
        }
    }

    /// Pide leer su archivo. Si para entonces dice otra cosa que `given` y no está guardado, no se cambia.
    fn fetch(&mut self, i: usize, kind: Option<Kind>, given: Option<u64>) {
        let turn = self.next();
        let d = &mut self.all[i];
        d.errand = Errand { turn, kind, given };
        self.asks.push(Ask::Read { turn, path: d.path.clone().unwrap_or_default(), kind });
    }

    pub fn add(&mut self) {
        let d = Doc::new(self.next());
        self.all.push(d);
        self.at = self.all.len() - 1;
    }

    /// Enseña una sin usar, y si no la hay, la añade.
    pub fn blank(&mut self) {
        self.go_back();
        match self.all.iter().position(Doc::is_blank) {
            Some(i) => self.show(i),
            None => self.add(),
        }
    }

    /// Abre esos archivos. Los que ya lo están, se enseñan.
    pub fn open(&mut self, paths: Vec<String>) {
        self.go_back();
        for path in paths {
            if let Some(i) = self.find(&path) {
                self.at = i;
                continue;
            }
            let d = Doc { path: Some(path), stage: Stage::Unread, ..Doc::new(self.next()) };
            if self.all[self.at].is_blank() {
                self.all[self.at] = d;
            } else {
                self.all.push(d);
                self.at = self.all.len() - 1;
            }
        }
        self.show(self.at);
    }

    pub fn read(&mut self, turn: u64, got: Result<(Contents, Mark), Trouble>) {
        let Some(i) = self.waits(turn) else { return };
        let d = &mut self.all[i];
        let (id, is_first) = (d.id, !d.is_ready());
        let renews = d.errand.given == Some(d.pad.writer.text().stamp());
        let is_told = d.errand.kind.is_some();
        match got {
            Ok((c, _)) if is_first && !d.is_odd && !is_told && c.text.contains('\0') => {
                self.doubt(id, Doubt::NoRead(Trouble::Binary))
            }
            // El archivo es el de la otra vez, y entonces se leía de otra manera.
            Ok((c, mark)) if d.mark == Some(mark) && !is_told && c.code.kind != d.own.kind => {
                let kind = d.own.kind;
                self.fetch(i, Some(kind), None);
            }
            // Se ha escrito algo desde que se pidió.
            Ok((_, mark)) if !is_first && !renews && d.is_touched() => {
                d.notice = if d.mark == Some(mark) { d.notice } else { Some(Notice::Changed(mark)) };
            }
            Ok((c, mark)) => self.fill(i, c, mark),
            Err(Trouble::Missing) if !is_first => self.noticed(id, None),
            // Puede que el otro programa aún lo esté escribiendo: ya se mirará otra vez.
            Err(_) if !is_first && !renews => {}
            Err(t) => self.doubt(id, Doubt::NoRead(t)),
        }
        self.go_on();
    }

    /// Lo que se ha leído de su archivo.
    fn fill(&mut self, i: usize, c: Contents, mark: Mark) {
        let d = &mut self.all[i];
        // Lo que ya se está viendo no hay que volver a preguntarlo la próxima vez.
        d.is_odd |= c.text.contains('\0');
        let (text, is_first, is_new) = (Text::new(c.text), !d.is_ready(), d.mark.is_none());
        if is_first || d.errand.kind.is_some() {
            let place = d.place();
            d.pad.load(text);
            d.pad.recall(place.0, place.1);
        } else if !d.pad.writer.text().is_same(&text) {
            d.pad.renew(text);
        } else {
            d.pad.writer.send();
            d.pad.writer.sent(true);
        }
        (d.code, d.own, d.mark) = (c.code, c.code, Some(mark));
        (d.is_missing, d.is_damaged, d.stage) = (false, c.is_damaged, Stage::Ready);
        d.notice = c.is_damaged.then_some(Notice::Damaged);
        if is_first {
            self.used.extend(d.path.clone());
            self.opened.extend(is_new.then_some(d.id));
            self.save_now(i);
        }
    }

    /// Lo que estaba aparte, o nada si ya no está.
    pub fn recovered(&mut self, turn: u64, text: Option<String>) {
        let Some(i) = self.waits(turn) else { return };
        let d = &mut self.all[i];
        if let Some(text) = text {
            d.pad.load(Text::new(text));
            d.pad.writer.stray();
            d.pad.recall(d.place.0, d.place.1);
            d.stage = Stage::Ready;
            if let Some(a) = &mut d.aside {
                a.stamp = Some(d.pad.writer.text().stamp());
            }
            self.save_now(i);
        } else {
            (d.aside, d.stage) = (None, Stage::Unread);
            if d.path.is_some() { self.load(i) } else { drop(self.take(i)) }
        }
        self.go_on();
    }

    /// Lo que se pidió guardar antes de haberlo leído.
    fn save_now(&mut self, i: usize) {
        if std::mem::take(&mut self.all[i].saves) {
            self.save(i);
        }
    }

    pub fn save(&mut self, i: usize) {
        let d = &mut self.all[i];
        let (id, is_clean) = (d.id, d.is_clean());
        match &mut d.stage {
            Stage::Saving { again, .. } => *again = true,
            Stage::Unread | Stage::Reading => {
                d.saves = !is_clean;
                self.load(i);
            }
            Stage::Ready if d.path.is_none() => self.save_as(i),
            Stage::Ready if is_clean => {}
            Stage::Ready if d.is_damaged => self.doubt(id, Doubt::Damaged),
            Stage::Ready => {
                let was = if d.is_missing { Was::Missing } else { d.mark.map_or(Was::Any, Was::Same) };
                let (path, code) = (d.path.clone().unwrap_or_default(), d.code);
                self.write(i, path, code, was);
            }
        }
    }

    pub fn save_all(&mut self) {
        for i in 0..self.all.len() {
            if !self.all[i].is_clean() {
                self.save(i);
            }
        }
    }

    pub fn save_as(&mut self, i: usize) {
        let d = &self.all[i];
        if d.is_ready() {
            self.names.push(d.id);
            if self.names.len() == 1 {
                self.ask_name();
            }
        }
    }

    /// Pregunta dónde se guarda la primera de las que falta.
    fn ask_name(&mut self) {
        let Some(i) = self.names.first().and_then(|id| self.place(*id)) else { return };
        self.show(i);
        let d = &self.all[i];
        let words = || words(d.pad.writer.text(), NOT_IN_NAMES).trim_end_matches('.').into();
        let name = if d.path.is_some() { d.name() } else { words() };
        self.asks.push(Ask::Name { id: d.id, name });
    }

    /// Dónde se guarda, o nada si no se quiso decir.
    pub fn named(&mut self, id: u64, to: Option<(String, Code)>) {
        self.names.retain(|n| *n != id);
        match (self.place(id), to) {
            (Some(i), Some((path, code))) => self.write(i, path, code, Was::Any),
            _ => {
                self.names.clear();
                self.stay();
            }
        }
        self.ask_name();
        self.go_on();
    }

    fn write(&mut self, i: usize, path: String, code: Code, was: Was) {
        let turn = self.next();
        let d = &mut self.all[i];
        d.pad.writer.send();
        d.errand = Errand { turn, ..Errand::default() };
        d.stage = Stage::Saving { path: path.clone(), code, was: d.code, again: false };
        self.asks.push(Ask::Write { turn, path, code, text: d.pad.writer.text().clone(), was });
    }

    pub fn written(&mut self, turn: u64, done: Result<Mark, Trouble>) {
        let Some(i) = self.waits(turn) else { return };
        let d = &mut self.all[i];
        let Stage::Saving { path, code, was, again } = std::mem::replace(&mut d.stage, Stage::Ready) else { return };
        d.pad.writer.sent(done.is_ok());
        match done {
            Ok(mark) => {
                // La codificación se ha podido cambiar mientras se guardaba.
                d.code = if d.code == was { code } else { d.code };
                (d.own, d.path, d.mark) = (code, Some(path.clone()), Some(mark));
                (d.is_missing, d.is_damaged, d.notice) = (false, false, None);
                self.used.push(path);
                if again {
                    self.save(i);
                }
            }
            Err(t) => {
                let id = d.id;
                self.doubt(id, Doubt::NoWrite(t, path, code));
            }
        }
        self.go_on();
    }

    pub fn answer(&mut self, a: Answer) {
        if self.doubts.is_empty() {
            return;
        }
        let Question { id, doubt } = self.doubts.remove(0);
        let Some(i) = self.place(id) else { return self.go_on() };
        let d = &mut self.all[i];
        match (a, doubt) {
            (Answer::Save, _) => self.save(i),
            (Answer::SaveAs, _) => self.save_as(i),
            (Answer::Utf8, Doubt::NoWrite(_, path, _)) => {
                let same = d.mark.filter(|_| d.path.as_ref() == Some(&path));
                self.write(i, path, Code::default(), same.map_or(Was::Any, Was::Same));
            }
            (Answer::Anyway, Doubt::NoWrite(_, path, code)) => self.write(i, path, code, Was::Any),
            (Answer::Anyway, Doubt::Damaged) => {
                d.is_damaged = false;
                self.save(i);
            }
            (Answer::Anyway, _) => {
                (d.is_odd, d.stage) = (true, Stage::Unread);
                self.load(i);
            }
            (Answer::Create, _) => (d.is_missing, d.stage) = (true, Stage::Ready),
            (Answer::Discard, _) => {
                self.leaving.retain(|l| *l != id);
                if self.quits.is_none() {
                    self.remove(i);
                }
            }
            (Answer::Cancel, Doubt::NoRead(_)) => {
                if !d.is_ready() {
                    drop(self.take(i));
                }
            }
            (Answer::Reload, _) => {
                self.renew(i);
                self.stay();
            }
            (Answer::Cancel | Answer::Utf8, _) => self.stay(),
        }
        self.go_on();
    }

    /// Lee otra vez su archivo y deja los cambios que haya aquí.
    fn renew(&mut self, i: usize) {
        let stamp = self.all[i].pad.writer.text().stamp();
        self.fetch(i, None, Some(stamp));
    }

    /// Cierra unas pestañas menos una, preguntando por las que tengan algo sin guardar.
    pub fn close(&mut self, which: Range<usize>, but: Option<usize>) {
        let ids = which.filter(|i| Some(*i) != but).filter_map(|i| self.all.get(i)).map(|d| d.id);
        self.leaving.extend(ids);
        self.go_on();
    }

    /// Cierra la ventana. Si no se va a recordar lo que hay, o no se puede, pregunta antes.
    pub fn quit(&mut self, keeps: bool) {
        let stays = |d: &&Doc| self.is_busy(d) || !keeps && !d.is_clean();
        self.leaving = self.all.iter().filter(stays).map(|d| d.id).collect();
        self.quits = Some(keeps);
        self.go_on();
    }

    /// Se está guardando, o preguntando dónde.
    fn is_busy(&self, d: &Doc) -> bool {
        d.saves || matches!(d.stage, Stage::Saving { .. }) || self.names.contains(&d.id)
    }

    /// Ya no se cierra nada.
    fn stay(&mut self) {
        (self.leaving, self.quits) = (vec![], None);
    }

    /// Lo que se quiere ver ahora es de después de cerrar la ventana: ya no se cierra, ni hace falta que
    /// nadie conteste qué se guarda.
    fn go_back(&mut self) {
        if self.quits.is_some() {
            self.stay();
            self.doubts.retain(|q| q.doubt != Doubt::Unsaved);
        }
    }

    /// Sigue cerrando lo que faltaba, si no hay nada por contestar.
    fn go_on(&mut self) {
        for id in self.leaving.clone() {
            if !self.doubts.is_empty() {
                return;
            }
            let Some(i) = self.place(id) else {
                self.leaving.retain(|l| *l != id);
                continue;
            };
            let d = &self.all[i];
            if self.is_busy(d) {
                continue;
            }
            if !d.is_clean() && self.quits != Some(true) {
                self.show(i);
                self.doubt(id, Doubt::Unsaved);
                return;
            }
            self.leaving.retain(|l| *l != id);
            if self.quits.is_none() {
                self.remove(i);
            }
        }
        if self.leaving.is_empty()
            && self.doubts.is_empty()
            && let Some(keeps) = self.quits.take()
        {
            self.asks.push(Ask::Close { asked: !keeps });
        }
    }

    /// Quita una pestaña que se cierra. La última se lleva la ventana con ella.
    fn remove(&mut self, i: usize) {
        let is_last = self.all.len() == 1;
        let mut d = self.take(i);
        if d.is_clean() {
            // Se volverá a leer: no hace falta tenerlo en la memoria.
            (d.place, d.stage) = (d.place(), Stage::Unread);
            d.pad = Pad::new(Text::default(), Eol::Crlf);
        }
        if d.path.is_some() || d.is_ready() {
            self.closed.push((i, d));
            let size = |all: &[(usize, Doc)]| all.iter().map(|(_, d)| d.pad.writer.text().len()).sum::<usize>();
            while self.closed.len() > CLOSED || self.closed.len() > 1 && size(&self.closed) > CLOSED_SIZE {
                self.closed.remove(0);
            }
        }
        if is_last {
            self.asks.push(Ask::Close { asked: true });
        }
    }

    /// Quita una, sin más, y se ve la de al lado.
    fn take(&mut self, i: usize) -> Doc {
        let mut d = self.all.remove(i);
        self.doubts.retain(|q| q.id != d.id);
        self.names.retain(|n| *n != d.id);
        self.trash.extend(d.aside.take().map(|a| a.name));
        (d.errand, d.notice) = (Errand::default(), None);
        if self.all.is_empty() {
            let blank = Doc::new(self.next());
            self.all.push(blank);
        }
        let at = if i < self.at { self.at - 1 } else { self.at };
        self.show(at.min(self.all.len() - 1));
        d
    }

    /// Vuelve a abrir la última que se cerró.
    pub fn reopen(&mut self) {
        let Some((i, d)) = self.closed.pop() else { return };
        if let Some(i) = d.path.as_deref().and_then(|p| self.find(p)).filter(|_| d.is_clean()) {
            return self.show(i);
        }
        if self.all.len() == 1 && self.all[0].is_blank() {
            self.all.clear();
        }
        let i = i.min(self.all.len());
        self.all.insert(i, d);
        self.show(i);
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Lleva una pestaña a otro sitio.
    pub fn bring(&mut self, from: usize, to: usize) {
        let now = self.all[self.at].id;
        let d = self.all.remove(from);
        self.all.insert(to, d);
        self.at = self.place(now).unwrap_or(0);
    }

    /// Los archivos abiertos, para mirar si otro programa los ha cambiado.
    pub fn watched(&self) -> Vec<(u64, String)> {
        let ready = self.all.iter().filter(|d| matches!(d.stage, Stage::Ready));
        ready.filter_map(|d| Some((d.id, d.path.clone()?))).collect()
    }

    /// Cómo está ahora un archivo, o nada si ya no está.
    pub fn noticed(&mut self, id: u64, now: Option<Mark>) {
        let Some(i) = self.place(id) else { return };
        let d = &mut self.all[i];
        if !matches!(d.stage, Stage::Ready) || d.path.is_none() {
            return;
        }
        match now {
            None if d.is_missing => {}
            None => (d.is_missing, d.notice) = (true, Some(Notice::Gone)),
            Some(mark) if d.mark == Some(mark) => {
                (d.is_missing, d.notice) = (false, d.notice.filter(|n| *n == Notice::Damaged));
            }
            Some(_) if !d.is_touched() => self.fetch(i, None, None),
            Some(mark) => (d.is_missing, d.notice) = (false, Some(Notice::Changed(mark))),
        }
    }

    /// Lo que se contesta al aviso de la que se ve: volver a leer el archivo, o dejarlo como está.
    pub fn settle(&mut self, reload: bool) {
        let at = self.at;
        let d = &mut self.all[at];
        if let Some(Notice::Changed(mark)) = d.notice.take() {
            if reload {
                return self.renew(at);
            }
            d.mark = Some(mark);
        }
    }

    /// Lee otra vez el archivo de la que se ve como si estuviera escrito de otra manera, salvo que tenga
    /// cambios sin guardar.
    pub fn read_as(&mut self, kind: Kind) {
        let d = &self.all[self.at];
        if matches!(d.stage, Stage::Ready) && d.path.is_some() {
            self.fetch(self.at, Some(kind), None);
        }
    }

    /// Lo que se recordaría de cada una. Si no se quiere recordar nada, lo que aún no se ha leído y solo
    /// está aparte.
    fn list(&self) -> Vec<Item> {
        let has = |d: &&Doc| match self.keeps {
            true => !d.is_ready() || d.path.is_some() || !d.is_clean(),
            false => !d.is_ready() && d.aside.is_some(),
        };
        self.all.iter().filter(has).map(|d| (d.id, d.path.clone(), d.code, d.is_clean())).collect()
    }

    /// Lo que ocupa lo que falta por apuntar aparte, si falta algo.
    pub fn unkept(&self) -> Option<usize> {
        let is_new = |d: &&Doc| {
            let stamp = d.aside.as_ref().and_then(|a| a.stamp);
            self.keeps && d.is_ready() && !d.is_clean() && stamp != Some(d.pad.writer.text().stamp())
        };
        let mut texts = self.all.iter().filter(is_new).map(|d| d.pad.writer.text().len()).peekable();
        let is_some = texts.peek().is_some() || self.list() != self.listed || !self.trash.is_empty();
        is_some.then(|| texts.sum())
    }

    pub fn keep(&mut self) -> Keep {
        let mut texts = vec![];
        for i in 0..self.all.len() {
            let next = self.next();
            let d = &mut self.all[i];
            if !d.is_ready() {
                continue;
            }
            if d.is_clean() || !self.keeps {
                self.trash.extend(d.aside.take().map(|a| a.name));
                continue;
            }
            let t = d.pad.writer.text();
            let a = d.aside.get_or_insert_with(|| Aside { name: format!("{next:x}.txt"), stamp: None });
            if a.stamp.replace(t.stamp()) != Some(t.stamp()) {
                texts.push((a.name.clone(), t.clone()));
            }
        }
        self.listed = self.list();
        Keep { texts, session: self.session(), gone: std::mem::take(&mut self.trash) }
    }

    /// Lo último que se dio en [`Docs::keep`] no se ha podido escribir, y esto sigue sobrando.
    pub fn not_kept(&mut self, gone: Vec<String>) {
        self.trash.extend(gone);
        self.listed.clear();
        for d in self.all.iter_mut().filter(|d| d.is_ready()) {
            if let Some(a) = &mut d.aside {
                a.stamp = None;
            }
        }
    }

    fn session(&self) -> Session {
        let known: Vec<_> = self.list().into_iter().map(|item| item.0).collect();
        let tab = |d: &Doc| {
            let (from, head) = d.place();
            Tab {
                path: d.path.clone(),
                aside: d.aside.as_ref().map(|a| a.name.clone()),
                label: if d.path.is_none() { d.name() } else { String::new() },
                code: d.code,
                own: d.own,
                mark: d.mark,
                odd: d.is_odd,
                from,
                head,
            }
        };
        let all = self.all.iter().filter(|d| known.contains(&d.id));
        let at = self.all[..self.at].iter().filter(|d| known.contains(&d.id)).count();
        Session { at, tabs: all.map(tab).collect() }
    }

    /// Añade lo que había en otra ventana, o la vez anterior. Si aquí no había nada, se ve la que se veía
    /// allí.
    pub fn adopt(&mut self, s: Session) {
        self.go_back();
        let was = if self.all.len() == 1 && self.all[0].is_blank() { 0 } else { self.all.len() };
        self.all.truncate(was);
        for (i, t) in s.tabs.into_iter().enumerate() {
            let is_open = t.path.as_deref().and_then(|p| self.find(p)).is_some();
            let is_here = |a: &str| self.all.iter().any(|d| d.aside.as_ref().is_some_and(|b| b.name == a));
            if t.aside.as_deref().map_or(is_open || t.path.is_none(), is_here) {
                continue;
            }
            let d = Doc {
                is_missing: t.path.is_some() && t.mark.is_none(),
                path: t.path,
                code: t.code,
                own: t.own,
                mark: t.mark,
                is_odd: t.odd,
                stage: Stage::Unread,
                aside: t.aside.map(|name| Aside { name, stamp: None }),
                label: t.label,
                place: (t.from, t.head),
                ..Doc::new(self.next())
            };
            self.all.push(d);
            if was == 0 && i <= s.at {
                self.at = self.all.len() - 1;
            }
        }
        if self.all.is_empty() {
            let blank = Doc::new(self.next());
            self.all.push(blank);
        }
        self.show(self.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{self, Kind, Pages, WESTERN};
    use crate::page::Move;
    use crate::page::Shape;
    use crate::page::tests::Tens;
    use crate::text::tests::Dice;
    use std::collections::BTreeMap;

    const T: &Tens = &Tens;
    const UTF8: Code = Code { kind: Kind::Utf8, mark: false };
    const ANSI: Code = Code { kind: Kind::Ansi(WESTERN), mark: false };
    const UTF16: Code = Code { kind: Kind::Utf16Le, mark: true };

    struct Here;

    impl Pages for Here {
        fn own(&self) -> u16 {
            WESTERN
        }
        fn read(&self, _: u16, _: &[u8]) -> Option<String> {
            None
        }
        fn write(&self, _: u16, _: &str) -> Option<Vec<u8>> {
            None
        }
    }

    /// Lo que contesta.
    enum Reply {
        Read(u64, Result<(Contents, Mark), Trouble>),
        Recovered(u64, Option<String>),
        Written(u64, Result<Mark, Trouble>),
        Named(u64, Option<(String, Code)>),
        Closed(bool),
    }

    /// Un Windows de mentira, con sus archivos.
    struct World {
        d: Docs,
        files: BTreeMap<String, (Vec<u8>, u64)>,
        asides: BTreeMap<String, String>,
        clock: u64,
        /// Lo ya hecho que aún no se ha contestado.
        late: Vec<Reply>,
        /// Lo que se contesta al preguntar dónde se guarda. Al acabarse, nada.
        names: Vec<(&'static str, Code)>,
        /// Lo que falla al leer y al escribir.
        broken: Option<Trouble>,
        reads: usize,
        closed: bool,
        /// Al cerrarla, si se había preguntado por lo que faltaba por guardar.
        asked: bool,
        /// Lo que decían los archivos sobre los que se ha escrito a propósito.
        over: String,
    }

    impl World {
        fn new(files: &[(&str, &str)]) -> World {
            let files = files.iter().map(|(p, t)| (p.to_string(), (t.as_bytes().to_vec(), 1))).collect();
            let mut d = Docs::new(1000);
            d.now().pad.fit(shape());
            World {
                d,
                files,
                asides: BTreeMap::new(),
                clock: 1,
                late: vec![],
                names: vec![],
                broken: None,
                reads: 0,
                closed: false,
                asked: false,
                over: String::new(),
            }
        }

        fn mark(&self, path: &str) -> Option<Mark> {
            self.files.get(path).map(|(b, time)| Mark { time: *time, size: b.len() as u64 })
        }

        /// Hace lo primero que se le haya encargado.
        fn run(&mut self) {
            let reply = match self.d.asks.remove(0) {
                Ask::Read { turn, path, kind } => {
                    self.reads += 1;
                    let got = self.files.get(&path).map(|(b, _)| match kind {
                        None => codec::read(b.clone(), &Here),
                        Some(kind) => codec::read_as(b.clone(), kind, &Here),
                    });
                    let got = got.ok_or(Trouble::Missing).map(|c| (c, self.mark(&path).unwrap()));
                    Reply::Read(turn, self.broken.clone().map_or(got, Err))
                }
                Ask::Recover { turn, aside } => Reply::Recovered(turn, self.asides.get(&aside).cloned()),
                Ask::Write { turn, path, code, text, was } => Reply::Written(turn, self.write(&path, code, &text, was)),
                Ask::Name { id, .. } => {
                    let to = (!self.names.is_empty()).then(|| self.names.remove(0));
                    Reply::Named(id, to.map(|(p, c)| (p.to_string(), c)))
                }
                Ask::Close { asked } => Reply::Closed(asked),
            };
            self.late.push(reply);
        }

        /// Y contesta lo primero que haya hecho.
        fn tell(&mut self) {
            match self.late.remove(0) {
                Reply::Read(turn, got) => self.d.read(turn, got),
                Reply::Recovered(turn, text) => self.d.recovered(turn, text),
                Reply::Written(turn, done) => self.d.written(turn, done),
                Reply::Named(id, to) => self.d.named(id, to),
                Reply::Closed(asked) => (self.closed, self.asked) = (true, asked),
            }
        }

        fn serve(&mut self) {
            while !self.d.asks.is_empty() || !self.late.is_empty() {
                if self.late.is_empty() { self.run() } else { self.tell() }
            }
        }

        fn write(&mut self, path: &str, code: Code, text: &Text, was: Was) -> Result<Mark, Trouble> {
            if let Some(t) = &self.broken {
                return Err(t.clone());
            }
            let parts: Option<Vec<_>> = codec::write(text, code, &Here).collect();
            let all = parts.ok_or(Trouble::Letters)?.concat();
            let is_right = self.mark(path).is_none_or(|now| match was {
                Was::Any => true,
                Was::Same(mark) => mark == now,
                Was::Missing => false,
            });
            if !is_right {
                return Err(Trouble::Changed);
            }
            if was == Was::Any {
                self.over += &self.holds(path);
            }
            self.put(path, &all);
            Ok(self.mark(path).unwrap())
        }

        /// Lo que dice un archivo leído así.
        fn says(&self, path: &str, kind: Kind) -> String {
            self.files.get(path).map(|(b, _)| codec::read_as(b.clone(), kind, &Here).text).unwrap_or_default()
        }

        /// Y de todas las maneras.
        fn holds(&self, path: &str) -> String {
            [Kind::Utf8, UTF16.kind, ANSI.kind].map(|k| self.says(path, k)).concat()
        }

        /// Otro programa escribe un archivo.
        fn put(&mut self, path: &str, all: &[u8]) {
            self.clock += 1;
            self.files.insert(path.into(), (all.to_vec(), self.clock));
        }

        /// Se vuelve a la ventana, que mira si algo ha cambiado.
        fn look(&mut self) {
            for (id, path) in self.d.watched() {
                self.d.noticed(id, self.mark(&path));
            }
            self.serve();
        }

        fn open(&mut self, paths: &[&str]) {
            self.d.open(paths.iter().map(|p| p.to_string()).collect());
            self.serve();
        }

        fn save(&mut self) {
            self.d.save(self.d.at());
            self.serve();
        }

        fn close(&mut self, i: usize) {
            self.d.close(i..i + 1, None);
            self.serve();
        }

        fn answer(&mut self, a: Answer) {
            let q = self.d.question().cloned().expect("nadie pregunta");
            assert!(q.answers().contains(&a), "{q:?} no admite {a:?}");
            self.d.answer(a);
            self.serve();
        }

        fn doubt(&self) -> Option<Doubt> {
            self.d.question().map(|q| q.doubt.clone())
        }

        fn write_in(&mut self, t: &str) {
            let doc = self.d.now();
            doc.pad.fit(shape());
            doc.pad.go(Move::Bottom, false, T);
            doc.pad.write(t, T);
        }

        fn text(&mut self) -> String {
            text(self.d.now())
        }

        fn file(&self, path: &str) -> &str {
            std::str::from_utf8(&self.files[path].0).unwrap()
        }

        fn tabs(&self) -> Vec<String> {
            self.d.all().iter().map(|d| format!("{}{}", if d.is_clean() { "" } else { "*" }, d.name())).collect()
        }

        /// Apunta aparte lo que haga falta, y dice cuántos textos ha escrito.
        fn keep(&mut self) -> (Session, usize) {
            let Keep { texts, session, gone } = self.d.keep();
            let n = texts.len();
            self.asides.extend(texts.into_iter().map(|(name, t)| (name, t.read(0..t.len()).into_owned())));
            for name in gone {
                assert!(self.asides.remove(&name).is_some(), "{name} no estaba");
            }
            (session, n)
        }

        fn quit(&mut self, keeps: bool) {
            self.d.keeps = keeps;
            self.d.quit(keeps);
        }

        /// Se cierra de golpe y se vuelve a abrir.
        fn again(&mut self) {
            self.d.keeps = true;
            let (session, _) = self.keep();
            self.late.clear();
            self.clock += 1;
            self.d = Docs::new(1_000_000 * self.clock);
            self.d.adopt(session);
            self.serve();
        }
    }

    fn text(d: &Doc) -> String {
        let t = d.pad.writer.text();
        t.read(0..t.len()).into_owned()
    }

    fn shape() -> Shape {
        Shape { wide: 200.0, letter: 10.0, high: 200, row: 20, scale: 1.0, wrap: true, font: 0 }
    }

    const FILES: &[(&str, &str)] = &[
        ("C:\\a\\uno.txt", "uno\r\nuno"),
        ("C:\\a\\dos.txt", "dos\ndos"),
        ("C:\\b\\Dos.txt", "otro dos"),
        ("C:\\b\\tres.md", "tres"),
    ];
    const UNO: &str = FILES[0].0;
    const DOS: &str = FILES[1].0;
    const OTRO: &str = FILES[2].0;
    const TRES: &str = FILES[3].0;

    #[test]
    fn un_archivo_ocupa_la_hoja_en_blanco() {
        let mut w = World::new(FILES);
        assert_eq!((w.tabs(), w.d.at()), (vec!["".into()], 0));
        w.open(&[UNO]);
        assert_eq!((w.tabs(), w.text().as_str()), (vec!["uno.txt".into()], "uno\r\nuno"));
        w.open(&[DOS]);
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "dos.txt".into()], 1));
        // El que ya está abierto no se abre dos veces, se escriba como se escriba.
        w.open(&["c:\\A\\UNO.TXT"]);
        assert_eq!((w.d.all().len(), w.d.at()), (2, 0));
        w.d.add();
        assert_eq!((w.d.all().len(), w.d.at()), (3, 2));
        w.write_in("algo");
        w.open(&[TRES]);
        assert_eq!(w.tabs(), ["uno.txt", "dos.txt", "*algo", "tres.md"]);
        // Una hoja en la que se escribió y se borró no está en blanco: se puede deshacer.
        w.d.add();
        w.write_in("x");
        w.d.now().pad.erase(Move::Left, T);
        assert!(w.d.now().is_clean());
        w.open(&[OTRO]);
        assert_eq!(w.d.all().len(), 6);
    }

    #[test]
    fn la_que_nadie_ha_usado_vale_de_nueva() {
        let mut w = World::new(FILES);
        w.d.blank();
        assert_eq!((w.tabs(), w.d.at()), (vec!["".into()], 0));
        w.open(&[UNO]);
        w.d.blank();
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "".into()], 1));
        w.d.show(0);
        w.d.blank();
        assert_eq!((w.d.all().len(), w.d.at()), (2, 1));
        w.write_in("algo");
        w.d.blank();
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "*algo".into(), "".into()], 2));
    }

    #[test]
    fn de_varios_a_la_vez_solo_se_lee_el_que_se_ve() {
        let mut w = World::new(FILES);
        w.open(&[UNO, DOS, OTRO]);
        assert_eq!((w.d.at(), w.reads, w.d.all().len()), (2, 1, 3));
        assert_eq!(w.text(), "otro dos");
        assert_eq!((w.d.used.as_slice(), w.d.watched().len()), (&[OTRO.to_string()][..], 1));
        w.d.show(0);
        assert!(!w.d.now().is_ready());
        w.serve();
        assert!(w.d.now().is_ready());
        assert_eq!((w.text().as_str(), w.reads), ("uno\r\nuno", 2));
        w.d.show(2);
        w.d.show(0);
        w.serve();
        assert_eq!((w.reads, w.d.used.as_slice()), (2, &[OTRO.to_string(), UNO.into()][..]));
    }

    #[test]
    fn guardar() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.write_in("\n!");
        assert_eq!(w.tabs(), ["*uno.txt"]);
        w.d.save(0);
        // Lo que se escribe mientras se guarda queda para la próxima.
        w.write_in("?");
        w.serve();
        assert_eq!((w.file(UNO), w.tabs()), ("uno\r\nuno\r\n!", vec!["*uno.txt".into()]));
        w.d.now().pad.undo(T);
        assert_eq!(w.tabs(), ["uno.txt"]);
        // Sin cambios no se escribe.
        let was = w.mark(UNO);
        w.save();
        assert_eq!(w.mark(UNO), was);
        // Pedirlo otra vez antes de que acabe vale para lo escrito mientras tanto.
        w.write_in("1");
        w.d.save(0);
        w.write_in("2");
        w.d.save(0);
        w.serve();
        assert_eq!((w.file(UNO), w.tabs()), ("uno\r\nuno\r\n!12", vec!["uno.txt".into()]));
    }

    #[test]
    fn guardar_por_primera_vez() {
        let mut w = World::new(FILES);
        w.write_in("  \n  Lista: ¿pan o leche? <y> algo más que no cabe en el nombre\n");
        w.d.save(0);
        let Some(Ask::Name { name, .. }) = w.d.asks.first() else { panic!("no pregunta") };
        assert_eq!(name, "Lista ¿pan o leche y algo más");
        // Un punto al final no se puede poner en un nombre.
        let named = |t: &str| {
            let mut w = World::new(FILES);
            w.write_in(t);
            w.d.save(0);
            let Some(Ask::Name { name, .. }) = w.d.asks.pop() else { panic!("no pregunta") };
            name
        };
        assert_eq!(
            (named("Hola..."), named("."), named("x".repeat(40).as_str())),
            ("Hola".into(), "".into(), "x".repeat(30))
        );
        // Si no se dice dónde, sigue sin guardar.
        w.serve();
        assert!(!w.d.now().is_clean());
        assert_eq!(w.d.now().path, None);
        w.names = vec![("C:\\b\\lista.txt", UTF8)];
        w.save();
        assert_eq!(w.tabs(), ["lista.txt"]);
        assert!(w.file("C:\\b\\lista.txt").starts_with("  \r\n  Lista"));
        // Con otro nombre, el de antes se queda como estaba.
        w.write_in("x");
        w.names = vec![("C:\\b\\copia.txt", UTF16)];
        w.d.save_as(0);
        assert!(matches!(&w.d.asks[0], Ask::Name { name, .. } if name == "lista.txt"));
        w.serve();
        assert_eq!((w.tabs(), w.d.now().code), (vec!["copia.txt".into()], UTF16));
        assert!(w.file("C:\\b\\lista.txt").ends_with('\n'));
        assert_eq!(w.files["C:\\b\\copia.txt"].0[..2], [0xFF, 0xFE]);
    }

    #[test]
    fn si_no_se_puede_guardar_no_se_pierde_nada() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.write_in("!");
        w.broken = Some(Trouble::Other("No hay sitio.".into()));
        w.save();
        assert_eq!(w.doubt(), Some(Doubt::NoWrite(Trouble::Other("No hay sitio.".into()), UNO.into(), UTF8)));
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["*uno.txt".into()], "uno\r\nuno"));
        // Guardarlo en otro sitio que tampoco vale no le cambia el nombre.
        w.names = vec![("D:\\x.txt", UTF8)];
        w.answer(Answer::SaveAs);
        assert_eq!((w.tabs(), w.doubt().is_some()), (vec!["*uno.txt".into()], true));
        w.broken = None;
        w.answer(Answer::Cancel);
        w.save();
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["uno.txt".into()], "uno\r\nuno!"));
    }

    #[test]
    fn se_guarda_como_estaba_escrito() {
        let mut w = World::new(&[]);
        w.put("C:\\u.txt", &[0xFF, 0xFE, b'a', 0]);
        w.put("C:\\a.txt", &[0xF1]);
        w.open(&["C:\\u.txt"]);
        assert_eq!((w.text().as_str(), w.d.now().code), ("a", UTF16));
        w.write_in("b");
        w.save();
        assert_eq!(w.files["C:\\u.txt"].0, [0xFF, 0xFE, b'a', 0, b'b', 0]);
        // Cambiar la codificación es un cambio por guardar, hasta que se deja como estaba.
        w.d.now().code = UTF8;
        assert_eq!(w.tabs(), ["*u.txt"]);
        w.d.now().code = UTF16;
        assert_eq!(w.tabs(), ["u.txt"]);
        w.d.now().code = UTF8;
        w.save();
        assert_eq!((w.tabs(), w.files["C:\\u.txt"].0.as_slice()), (vec!["u.txt".into()], &b"ab"[..]));
        // También si se cambia mientras se está guardando.
        w.write_in("c");
        w.d.save(0);
        w.d.now().code = UTF16;
        w.serve();
        assert_eq!((w.tabs(), w.d.now().code, w.file("C:\\u.txt")), (vec!["*u.txt".into()], UTF16, "abc"));
        w.save();
        // Con letras que no existen en la suya se pregunta, y se puede pasar a otra que las tenga.
        w.open(&["C:\\a.txt"]);
        assert_eq!((w.text().as_str(), w.d.now().code), ("ñ", ANSI));
        // Al guardarlo en otro sitio, también, y da igual lo que hubiera allí.
        w.put("C:\\otro.txt", b"otro");
        w.write_in("中");
        w.names = vec![("C:\\otro.txt", ANSI)];
        w.d.save_as(1);
        w.serve();
        assert_eq!((w.tabs()[1].as_str(), w.file("C:\\otro.txt")), ("*a.txt", "otro"));
        w.answer(Answer::Utf8);
        assert_eq!((w.tabs()[1].as_str(), w.file("C:\\otro.txt")), ("otro.txt", "ñ中"));
        w.close(1);
        w.open(&["C:\\a.txt"]);
        w.write_in("中");
        w.save();
        assert_eq!(w.doubt(), Some(Doubt::NoWrite(Trouble::Letters, "C:\\a.txt".into(), ANSI)));
        assert_eq!(w.files["C:\\a.txt"].0, [0xF1]);
        w.answer(Answer::Utf8);
        assert_eq!((w.d.now().code, w.d.now().is_clean()), (UTF8, true));
        assert_eq!(w.file("C:\\a.txt"), "ñ中");
        // Leído de otra manera, sale otra cosa; y sin guardarlo el archivo no cambia.
        w.d.read_as(ANSI.kind);
        w.serve();
        assert_eq!((w.text().as_str(), w.d.now().code), ("Ã±ä¸\u{AD}", ANSI));
        assert!(w.d.now().is_clean());
        // Y así se sigue leyendo la próxima vez, mientras no lo cambie nadie.
        w.again();
        assert_eq!((w.text().as_str(), w.d.now().code), ("Ã±ä¸\u{AD}", ANSI));
        w.put("C:\\a.txt", "ñ".as_bytes());
        w.look();
        assert_eq!((w.text().as_str(), w.d.now().code), ("ñ", UTF8));
        // Lo que se escriba antes de que llegue no se pierde, y no hay nada que avisar.
        w.d.read_as(ANSI.kind);
        w.write_in("?");
        w.serve();
        assert_eq!((w.text().as_str(), w.d.now().code, w.d.now().notice), ("ñ?", UTF8, None));
        w.d.now().pad.undo(T);
        // Con cambios sin guardar no se puede: se perderían.
        w.write_in("!");
        w.d.read_as(ANSI.kind);
        w.serve();
        assert_eq!((w.text().as_str(), w.d.now().code), ("ñ!", UTF8));
        // Y sin archivo no hay nada que leer.
        w.d.add();
        w.d.read_as(ANSI.kind);
        assert!(w.d.asks.is_empty());
    }

    #[test]
    fn cerrar_con_cambios_pregunta() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.open(&[DOS]);
        w.write_in("!");
        w.d.show(0);
        w.close(1);
        // Se ve la que se cierra, para saber qué se contesta.
        assert_eq!((w.doubt(), w.d.at(), w.d.all().len()), (Some(Doubt::Unsaved), 1, 2));
        w.answer(Answer::Cancel);
        assert_eq!((w.doubt(), w.tabs()), (None, vec!["uno.txt".into(), "*dos.txt".into()]));
        w.close(1);
        w.answer(Answer::Save);
        assert_eq!((w.tabs(), w.file(DOS)), (vec!["uno.txt".into()], "dos\ndos!"));
        w.write_in("?");
        w.d.add();
        w.close(0);
        w.answer(Answer::Discard);
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["".into()], "uno\r\nuno"));
        // Si al guardar no se dice dónde, no se cierra.
        w.write_in("nota");
        w.close(0);
        w.answer(Answer::Save);
        assert_eq!((w.tabs(), w.doubt(), w.closed), (vec!["*nota".into()], None, false));
        // La última se lleva la ventana con ella.
        w.close(0);
        w.names = vec![("C:\\nota.txt", UTF8)];
        w.answer(Answer::Save);
        assert_eq!((w.file("C:\\nota.txt"), w.closed), ("nota", true));
    }

    #[test]
    fn cerrar_las_demas() {
        let mut w = World::new(FILES);
        for f in FILES {
            w.open(&[f.0]);
        }
        w.d.show(1);
        w.write_in("!");
        w.d.show(3);
        w.write_in("!");
        w.d.close(0..4, Some(2));
        w.serve();
        assert_eq!((w.tabs(), w.d.at()), (vec!["*dos.txt".into(), "Dos.txt".into(), "*tres.md".into()], 0));
        w.answer(Answer::Discard);
        assert_eq!((w.tabs(), w.d.at()), (vec!["Dos.txt".into(), "*tres.md".into()], 1));
        // Al decir que no, se deja también lo que quedaba por cerrar.
        w.answer(Answer::Cancel);
        assert_eq!((w.tabs(), w.doubt()), (vec!["Dos.txt".into(), "*tres.md".into()], None));
        w.d.close(1..2, None);
        w.serve();
        w.answer(Answer::Save);
        assert_eq!((w.tabs(), w.file(TRES)), (vec!["Dos.txt".into()], "tres!"));
    }

    #[test]
    fn al_cerrar_una_se_ve_la_de_al_lado() {
        let mut w = World::new(FILES);
        for f in FILES {
            w.open(&[f.0]);
        }
        w.d.show(1);
        w.close(1);
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "Dos.txt".into(), "tres.md".into()], 1));
        w.d.show(2);
        w.close(2);
        assert_eq!(w.d.at(), 1);
        // Cerrar otra no cambia la que se ve.
        w.open(&[TRES]);
        w.d.show(1);
        w.close(0);
        assert_eq!((w.tabs(), w.d.at()), (vec!["Dos.txt".into(), "tres.md".into()], 0));
        w.close(1);
        assert_eq!((w.tabs(), w.d.at()), (vec!["Dos.txt".into()], 0));
    }

    #[test]
    fn se_recupera_la_ultima_cerrada() {
        let mut w = World::new(FILES);
        assert!(!w.d.can_reopen());
        w.open(&[UNO]);
        w.d.now().pad.fit(shape());
        w.d.now().pad.go(Move::Below, false, T);
        w.open(&[DOS]);
        w.write_in("!");
        w.close(0);
        w.close(0);
        w.answer(Answer::Discard);
        assert!(w.closed && w.d.can_reopen());
        w.closed = false;
        // Con los cambios que se dejaron sin guardar, y en su sitio.
        w.d.reopen();
        w.serve();
        assert_eq!((w.tabs(), w.text().as_str()), (vec!["*dos.txt".into()], "dos\ndos!"));
        w.d.reopen();
        w.serve();
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "*dos.txt".into()], 0));
        assert_eq!(w.d.now().pad.writer.head(), 5);
        assert!(!w.d.can_reopen());
        // Con cambios, también si su archivo se ha vuelto a abrir; sin ellos basta con ir a él.
        w.close(1);
        w.answer(Answer::Discard);
        w.open(&[DOS]);
        w.d.show(0);
        w.d.reopen();
        w.serve();
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "*dos.txt".into(), "dos.txt".into()], 1));
        w.close(0);
        w.open(&[UNO]);
        w.d.show(0);
        w.d.reopen();
        assert_eq!((w.d.all().len(), w.d.at()), (3, 2));
        // Una hoja en blanco no se recupera.
        w.d.add();
        w.close(3);
        assert!(!w.d.can_reopen());
    }

    #[test]
    fn cerrar_la_ventana() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.write_in("!");
        w.quit(true);
        w.serve();
        assert!(w.closed && w.doubt().is_none(), "se recuerda: no hace falta preguntar");
        assert!(!w.asked, "y hay que recordarlo");
        w.closed = false;
        w.d.add();
        w.write_in("nota");
        w.open(&[DOS]);
        w.quit(false);
        w.serve();
        assert_eq!((w.doubt(), w.d.at()), (Some(Doubt::Unsaved), 0));
        w.answer(Answer::Discard);
        assert_eq!((w.doubt(), w.d.at()), (Some(Doubt::Unsaved), 1));
        // Si al final no se cierra, no se ha perdido nada de lo que se iba a dejar.
        w.answer(Answer::Cancel);
        assert_eq!((w.tabs(), w.closed), (vec!["*uno.txt".into(), "*nota".into(), "dos.txt".into()], false));
        w.quit(false);
        w.serve();
        w.answer(Answer::Discard);
        w.names = vec![("C:\\nota.txt", UTF8)];
        w.answer(Answer::Save);
        assert_eq!((w.file(UNO), w.file("C:\\nota.txt"), w.closed), ("uno\r\nuno", "nota", true));
        assert!(w.asked);

        // Se quería recordar y no se ha podido escribir: también se pregunta.
        let mut w = World::new(FILES);
        w.write_in("nota");
        w.d.quit(false);
        w.serve();
        assert_eq!(w.doubt(), Some(Doubt::Unsaved));
        w.answer(Answer::Cancel);
        assert!(!w.closed && w.d.keeps && w.d.unkept().is_some());
        w.d.quit(true);
        w.serve();
        assert!(w.closed && !w.asked);
    }

    #[test]
    fn abrir_algo_es_no_querer_cerrar() {
        let open = |d: &mut Docs| d.open(vec![DOS.into()]);
        let adopt =
            |d: &mut Docs| d.adopt(Session { at: 0, tabs: vec![Tab { path: Some(DOS.into()), ..Tab::default() }] });
        for (then, tabs) in [
            (&open as &dyn Fn(&mut Docs), ["*uno.txt", "dos.txt"]),
            (&adopt, ["*uno.txt", "dos.txt"]),
            (&Docs::blank, ["*uno.txt", ""]),
        ] {
            // Con la pregunta delante.
            let mut w = World::new(FILES);
            w.open(&[UNO]);
            w.write_in("!");
            w.quit(false);
            assert_eq!(w.doubt(), Some(Doubt::Unsaved));
            then(&mut w.d);
            assert_eq!(w.doubt(), None);
            w.serve();
            w.d.save(0);
            // Y mientras se guarda algo.
            w.quit(true);
            then(&mut w.d);
            w.serve();
            assert_eq!((w.closed, w.file(UNO)), (false, "uno\r\nuno!"));
            assert_eq!(w.tabs().len(), 2);
            assert_eq!(w.tabs()[1], tabs[1]);
            // Las preguntas de otra cosa siguen ahí.
            w.broken = Some(Trouble::Locked);
            w.d.show(0);
            w.write_in("!");
            w.d.save(0);
            w.quit(true);
            w.serve();
            then(&mut w.d);
            assert!(matches!(w.doubt(), Some(Doubt::NoWrite(..))));
        }
    }

    #[test]
    fn otro_programa_cambia_un_archivo() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.d.now().pad.fit(shape());
        w.d.now().pad.go(Move::Below, false, T);
        w.put(UNO, b"uno\r\nuno y dos");
        w.look();
        // Sin cambios de aquí se lee otra vez y el cursor se queda donde estaba.
        assert_eq!((w.text().as_str(), w.d.now().pad.writer.head()), ("uno\r\nuno y dos", 5));
        assert!(w.d.now().is_clean() && w.d.now().notice.is_none());
        w.look();
        assert_eq!(w.reads, 2);
        // Si dice lo mismo, se puede seguir deshaciendo.
        w.write_in("!");
        w.save();
        let same = w.files[UNO].0.clone();
        w.put(UNO, &same);
        w.look();
        assert!(w.d.now().is_clean());
        w.d.now().pad.undo(T);
        assert_eq!(w.text(), "uno\r\nuno y dos");
        w.d.now().pad.redo(T);
        // Aunque aquí se dudara de ello.
        w.write_in("x");
        w.d.now().pad.erase(Move::Left, T);
        w.put(UNO, &same);
        w.look();
        assert!(!w.d.now().is_clean());
        w.d.settle(true);
        w.serve();
        assert!(w.d.now().is_clean() && w.d.now().notice.is_none());
        // Con cambios de aquí se avisa y no se toca nada.
        w.write_in("?");
        w.put(UNO, b"de otro");
        w.look();
        assert!(matches!(w.d.now().notice, Some(Notice::Changed(_))));
        assert_eq!(w.text(), "uno\r\nuno y dos!?");
        w.save();
        assert_eq!((w.doubt(), w.file(UNO)), (Some(Doubt::NoWrite(Trouble::Changed, UNO.into(), UTF8)), "de otro"));
        w.answer(Answer::Cancel);
        // Quedarse con lo de aquí vale también para guardar.
        w.d.settle(false);
        assert_eq!((w.d.now().notice, w.d.now().is_clean()), (None, false));
        w.save();
        assert_eq!((w.doubt(), w.file(UNO)), (None, "uno\r\nuno y dos!?"));
        // Y también se puede leer lo suyo.
        w.write_in("?");
        w.put(UNO, b"de otro");
        w.look();
        w.d.settle(true);
        w.serve();
        assert_eq!((w.text().as_str(), w.d.now().is_clean(), w.d.now().notice), ("de otro", true, None));
        for a in [Answer::Reload, Answer::Anyway] {
            w.write_in("!");
            w.put(UNO, b"otra vez");
            w.save();
            w.answer(a);
            assert!(w.d.now().is_clean());
        }
        assert_eq!((w.text().as_str(), w.file(UNO)), ("otra vez!", "otra vez!"));
        // Si se estaba cerrando, se queda para ver lo que ha cambiado.
        w.open(&[DOS]);
        w.d.show(0);
        w.write_in("?");
        w.put(UNO, b"y otra");
        w.close(0);
        w.answer(Answer::Save);
        w.answer(Answer::Reload);
        assert_eq!(
            (w.text().as_str(), w.tabs(), w.doubt()),
            ("y otra", vec!["uno.txt".into(), "dos.txt".into()], None)
        );
    }

    #[test]
    fn otro_programa_lo_tiene_cogido() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        // Al ir a leerlo otra vez no se puede: ya se podrá.
        w.put(UNO, b"de otro");
        w.broken = Some(Trouble::Other("Lo está usando otro programa.".into()));
        w.look();
        assert_eq!((w.text().as_str(), w.doubt(), w.d.now().notice), ("uno\r\nuno", None, None));
        // Si es porque se ha pedido, se dice, y no pasa nada más.
        w.write_in("!");
        w.look();
        w.d.settle(true);
        w.serve();
        assert!(matches!(w.doubt(), Some(Doubt::NoRead(Trouble::Other(_)))));
        w.answer(Answer::Cancel);
        assert_eq!((w.tabs(), w.text().as_str()), (vec!["*uno.txt".into()], "uno\r\nuno!"));
        w.d.now().pad.undo(T);
        w.broken = None;
        w.look();
        assert_eq!(w.text(), "de otro");
        // Ya no estaba al ir a leerlo.
        w.put(UNO, b"de otro!");
        let mark = w.mark(UNO);
        w.d.noticed(w.d.all()[0].id, mark);
        w.files.remove(UNO);
        w.serve();
        assert_eq!((w.text().as_str(), w.doubt(), w.d.now().notice), ("de otro", None, Some(Notice::Gone)));
        // Y si cambia mientras se guarda en otro sitio, da igual.
        w.save();
        w.names = vec![(OTRO, UTF8)];
        w.d.save_as(0);
        w.run();
        w.tell();
        w.put(UNO, b"otra vez");
        let mark = w.mark(UNO);
        w.d.noticed(w.d.all()[0].id, mark);
        w.serve();
        assert_eq!((w.tabs(), w.file(OTRO)), (vec!["Dos.txt".into()], "de otro"));
    }

    #[test]
    fn el_archivo_desaparece() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.files.remove(UNO);
        w.look();
        assert_eq!((w.tabs(), w.d.now().notice), (vec!["*uno.txt".into()], Some(Notice::Gone)));
        w.d.settle(false);
        w.look();
        assert_eq!((w.tabs(), w.d.now().notice), (vec!["*uno.txt".into()], None), "se avisa una vez");
        w.save();
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["uno.txt".into()], "uno\r\nuno"));
        // Si vuelve a estar como estaba, no ha pasado nada.
        let was = w.files.remove(UNO).unwrap();
        w.look();
        w.files.insert(UNO.into(), was);
        w.look();
        assert_eq!((w.tabs(), w.d.now().notice), (vec!["uno.txt".into()], None));
    }

    #[test]
    fn lo_que_no_se_puede_abrir() {
        let mut w = World::new(FILES);
        w.put("C:\\foto.png", b"\x89PNG\0\0\xFF");
        w.open(&[UNO]);
        w.open(&["C:\\foto.png"]);
        assert_eq!(w.doubt(), Some(Doubt::NoRead(Trouble::Binary)));
        w.answer(Answer::Cancel);
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into()], 0));
        // Aun así se puede abrir, y guardarlo no lo estropea.
        w.open(&["C:\\foto.png"]);
        w.answer(Answer::Anyway);
        assert_eq!((w.tabs(), w.doubt()), (vec!["uno.txt".into(), "foto.png".into()], None));
        w.write_in("!");
        w.save();
        assert_eq!(w.files["C:\\foto.png"].0, b"\x89PNG\0\0\xFF!");
        // Uno que no existe se puede crear.
        w.open(&["C:\\nuevo.txt"]);
        assert_eq!(w.doubt(), Some(Doubt::NoRead(Trouble::Missing)));
        w.answer(Answer::Create);
        assert_eq!((w.tabs()[2].as_str(), w.text().as_str()), ("*nuevo.txt", ""));
        w.save();
        assert_eq!((w.tabs()[2].as_str(), w.file("C:\\nuevo.txt")), ("nuevo.txt", ""));
        // Si entre tanto lo crea otro programa, no se escribe encima sin preguntar.
        w.open(&["C:\\otro.txt"]);
        w.answer(Answer::Create);
        w.write_in("mío");
        w.put("C:\\otro.txt", b"suyo");
        w.save();
        assert!(matches!(w.doubt(), Some(Doubt::NoWrite(Trouble::Changed, ..))));
        w.answer(Answer::Reload);
        assert_eq!((w.text().as_str(), w.file("C:\\otro.txt")), ("suyo", "suyo"));
        // El único que había era ese: queda una hoja en blanco.
        let mut w = World::new(&[]);
        w.open(&["C:\\nada.txt"]);
        w.answer(Answer::Cancel);
        assert_eq!((w.tabs(), w.d.now().is_ready(), w.closed), (vec!["".into()], true, false));
    }

    #[test]
    fn lo_estropeado_no_se_pierde_sin_avisar() {
        let mut w = World::new(&[]);
        let odd = [0xFF, 0xFE, b'a', 0, 0x00, 0xD8, b'b', 0];
        w.put("C:\\u.txt", &odd);
        w.open(&["C:\\u.txt"]);
        assert_eq!((w.d.now().notice, w.d.now().is_clean()), (Some(Notice::Damaged), true));
        w.write_in("c");
        w.save();
        assert_eq!((w.doubt(), w.files["C:\\u.txt"].0.as_slice()), (Some(Doubt::Damaged), &odd[..]));
        w.answer(Answer::Anyway);
        assert_eq!((w.d.now().notice, w.d.now().is_clean()), (None, true));
        assert_eq!(w.files["C:\\u.txt"].0.len(), 10);
    }

    #[test]
    fn se_recuerda_lo_que_habia() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.write_in("!");
        w.open(&[DOS]);
        w.d.now().pad.fit(shape());
        w.d.now().pad.go(Move::Below, false, T);
        w.d.now().pad.go(Move::Right, true, T);
        w.d.add();
        w.write_in("una nota");
        w.d.now().code = UTF16;
        w.d.show(1);
        w.again();
        // Solo se ha leído la que se ve, y las demás ya tienen su nombre.
        assert_eq!((w.tabs(), w.d.at()), (vec!["*uno.txt".into(), "dos.txt".into(), "*una nota".into()], 1));
        assert_eq!((w.text().as_str(), w.d.now().pad.writer.picked()), ("dos\ndos", 4..5));
        assert_eq!(w.d.all().iter().filter(|d| d.is_ready()).count(), 1);
        w.d.show(2);
        w.serve();
        assert_eq!((w.text().as_str(), w.d.now().code, w.tabs()[2].as_str()), ("una nota", UTF16, "*una nota"));
        w.d.show(0);
        w.serve();
        assert_eq!((w.text().as_str(), w.file(UNO)), ("uno\r\nuno!", "uno\r\nuno"));
        // Lo recuperado se guarda como siempre.
        w.save();
        assert_eq!((w.file(UNO), w.tabs()[0].as_str()), ("uno\r\nuno!", "uno.txt"));
        // También sin haberla visto.
        w.write_in("+");
        w.d.show(1);
        w.again();
        assert!(!w.d.all()[0].is_ready());
        w.names = vec![("C:\\una nota.txt", UTF8)];
        w.d.save_all();
        w.serve();
        assert_eq!(w.tabs(), ["uno.txt", "dos.txt", "una nota.txt"]);
        assert_eq!((w.file(UNO), w.file("C:\\una nota.txt")), ("uno\r\nuno!+", "una nota"));
        w.d.show(0);
        w.serve();
        // Mientras no estaba abierto, otro programa pudo cambiar el archivo.
        w.write_in("?");
        w.keep();
        w.put(UNO, b"de otro");
        w.again();
        w.look();
        assert!(matches!(w.d.now().notice, Some(Notice::Changed(_))));
        assert_eq!(w.text(), "uno\r\nuno!+?");
    }

    #[test]
    fn cada_texto_se_apunta_una_vez() {
        let mut w = World::new(FILES);
        assert_eq!(w.d.unkept(), None);
        w.open(&[UNO]);
        assert_eq!(w.d.unkept(), Some(0), "solo ha cambiado la lista");
        assert_eq!((w.keep().1, w.d.unkept()), (0, None));
        w.write_in("!");
        assert_eq!(w.d.unkept(), Some(9));
        assert_eq!((w.keep().1, w.asides.len(), w.d.unkept()), (1, 1, None));
        assert_eq!(w.keep().1, 0);
        w.again();
        assert_eq!((w.text().as_str(), w.keep().1), ("uno\r\nuno!", 0), "lo que se acaba de leer ya está escrito");
        w.write_in("?");
        assert_eq!((w.keep().1, w.asides.values().next().unwrap().as_str()), (1, "uno\r\nuno!?"));
        // Si no se pudo escribir, sigue pendiente.
        w.write_in(".");
        let gone = w.d.keep().gone;
        w.d.not_kept(gone);
        assert_eq!(w.d.unkept(), Some(11));
        assert_eq!(w.keep().1, 1);
        // Al guardarlo en su archivo, lo de aparte sobra.
        w.save();
        assert_eq!(w.d.unkept(), Some(0));
        assert_eq!((w.keep().1, w.asides.len()), (0, 0));
        // Y al cerrarlo sin guardar, también.
        w.write_in("x");
        w.d.add();
        w.keep();
        w.close(0);
        w.answer(Answer::Discard);
        w.keep();
        assert_eq!(w.asides.len(), 0);
        // Una hoja en blanco no se recuerda.
        assert_eq!(w.keep().0.tabs, []);
        // Lo que sobra y no se pudo borrar, tampoco se olvida.
        w.write_in("x");
        w.keep();
        w.d.now().pad.undo(T);
        let gone = w.d.keep().gone;
        assert_eq!((gone.len(), w.d.unkept()), (1, None));
        w.d.not_kept(gone);
        assert_eq!(w.d.unkept(), Some(0));
        w.keep();
        assert_eq!((w.asides.len(), w.d.unkept()), (0, None));
        // Ni la lista, aunque sea lo único que haya cambiado.
        w.open(&[UNO]);
        let gone = w.d.keep().gone;
        assert_eq!(w.d.unkept(), None);
        w.d.not_kept(gone);
        assert_eq!(w.d.unkept(), Some(0));
    }

    #[test]
    fn si_no_se_quiere_recordar_no_queda_nada_aparte() {
        let mut w = World::new(FILES);
        w.write_in("nota");
        w.open(&[UNO]);
        w.write_in("!");
        assert_eq!(w.keep().1, 2);
        w.d.keeps = false;
        assert_eq!(w.d.unkept(), Some(0), "hay algo que borrar");
        assert_eq!((w.keep().0.tabs, w.asides.len(), w.d.unkept()), (vec![], 0, None));
        w.write_in("?");
        assert_eq!(w.d.unkept(), None);
        // Al volver a quererlo se apunta entero.
        w.d.keeps = true;
        assert_eq!((w.d.unkept(), w.keep().1, w.asides.len()), (Some(14), 2, 2));
        // Lo que no se ha llegado a leer solo está aparte: se queda hasta que se vea. Un archivo, no.
        w.open(&[DOS]);
        w.d.show(1);
        w.again();
        w.d.keeps = false;
        assert_eq!((w.keep().0.tabs.len(), w.asides.len(), w.d.unkept()), (1, 1, None));
        w.d.show(0);
        w.serve();
        assert_eq!((w.text().as_str(), w.keep().0.tabs, w.asides.len()), ("nota", vec![], 0));
    }

    #[test]
    fn se_sabe_cuales_se_acaban_de_abrir() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        let id = w.d.now().id;
        assert_eq!(std::mem::take(&mut w.d.opened), [id]);
        // Las que ya estaban, no, ni aunque se vuelvan a leer.
        w.open(&[UNO]);
        w.d.read_as(ANSI.kind);
        w.put(UNO, b"otra cosa");
        w.look();
        assert_eq!((w.text().as_str(), w.d.opened.as_slice()), ("otra cosa", &[][..]));
        w.again();
        assert_eq!((w.text().as_str(), w.d.opened.as_slice()), ("otra cosa", &[][..]));
        // Ni la que se crea porque no estaba.
        w.open(&["C:\\nueva.txt"]);
        w.answer(Answer::Create);
        assert_eq!(w.d.opened, []);
    }

    #[test]
    fn se_junta_lo_de_varias_ventanas() {
        let mut a = World::new(FILES);
        a.open(&[UNO]);
        a.write_in("!");
        a.d.show(0);
        let (first, _) = a.keep();
        let mut b = World::new(FILES);
        b.d = Docs::new(5000);
        b.open(&[UNO]);
        b.open(&[DOS]);
        b.d.add();
        b.write_in("nota");
        let (second, _) = b.keep();
        a.asides.extend(b.asides);
        a.d = Docs::new(9000);
        a.d.adopt(first);
        a.d.adopt(second);
        a.serve();
        assert_eq!((a.tabs(), a.d.at()), (vec!["*uno.txt".into(), "dos.txt".into(), "*nota".into()], 0));
        // Lo que se quedó aparte sin que nadie lo apuntara.
        a.asides.insert("suelto".into(), "perdido".into());
        a.d.adopt(Session { at: 0, tabs: vec![Tab { aside: Some("suelto".into()), ..Tab::default() }] });
        a.d.show(3);
        a.serve();
        assert_eq!((a.text().as_str(), a.tabs()[3].as_str()), ("perdido", "*perdido"));
        // Lo de aparte puede no estar: entonces vale el archivo, y sin él no hay nada que enseñar.
        a.asides.clear();
        a.again();
        a.asides.clear();
        a.d.adopt(Session { at: 0, tabs: vec![Tab { aside: Some("nada".into()), ..Tab::default() }] });
        let last = a.d.all().len() - 1;
        a.d.show(last);
        a.serve();
        assert_eq!(a.d.all().len(), last);
        // Aunque se estuviera preguntando por ello.
        a.d.adopt(Session { at: 0, tabs: vec![Tab { aside: Some("nada".into()), ..Tab::default() }] });
        a.d.close(last..last + 1, None);
        assert_eq!(a.doubt(), Some(Doubt::Unsaved));
        a.serve();
        assert_eq!((a.d.all().len(), a.doubt()), (last, None));
        // Si la otra ventana se cerró a medias, lo mismo puede estar apuntado dos veces.
        let mut a = World::new(FILES);
        a.write_in("nota");
        let (session, _) = a.keep();
        a.d = Docs::new(5000);
        a.d.adopt(session.clone());
        a.d.adopt(session);
        a.serve();
        assert_eq!(a.tabs(), ["*nota"]);
    }

    #[test]
    fn se_recuerda_cual_se_veia_y_lo_que_no_existia() {
        let mut w = World::new(FILES);
        w.d.now().pad.write("x", T);
        w.d.now().pad.undo(T);
        w.open(&[UNO]);
        w.open(&["C:\\nuevo.txt"]);
        w.answer(Answer::Create);
        w.open(&[DOS]);
        w.d.show(2);
        assert_eq!(w.tabs(), ["", "uno.txt", "*nuevo.txt", "dos.txt"]);
        w.again();
        w.look();
        assert_eq!((w.tabs(), w.d.at()), (vec!["uno.txt".into(), "*nuevo.txt".into(), "dos.txt".into()], 1));
        assert_eq!(w.d.now().notice, None, "que no existe ya se sabía");
    }

    #[test]
    fn lo_que_llega_tarde_no_pisa_lo_guardado() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.put(UNO, b"de otro");
        let mark = w.mark(UNO);
        w.d.noticed(w.d.all()[0].id, mark);
        w.run();
        // Ya se ha leído, pero antes de saberlo se guarda con otro contenido.
        w.write_in("!");
        w.names = vec![(UNO, UTF8)];
        w.d.save_as(0);
        let read = w.late.remove(0);
        w.serve();
        w.late.push(read);
        w.serve();
        assert_eq!((w.text().as_str(), w.file(UNO)), ("uno\r\nuno!", "uno\r\nuno!"));
        assert!(w.d.now().is_clean());
        // Y si aún no se ha guardado, se avisa.
        w.put(UNO, b"de otro");
        let mark = w.mark(UNO);
        w.d.noticed(w.d.all()[0].id, mark);
        w.write_in("?");
        w.serve();
        assert_eq!(w.text(), "uno\r\nuno!?");
        assert_eq!(w.d.now().notice, Some(Notice::Changed(mark.unwrap())));
        w.save();
        assert!(matches!(w.doubt(), Some(Doubt::NoWrite(Trouble::Changed, ..))));
        // Guardarlo con otro nombre no espera a que acabe lo que se estaba guardando.
        w.answer(Answer::Anyway);
        w.write_in("1");
        w.d.save(0);
        w.run();
        w.names = vec![("C:\\copia.txt", UTF8)];
        w.write_in("2");
        w.d.save_as(0);
        w.run();
        let named = w.late.pop().unwrap();
        w.late.insert(0, named);
        w.serve();
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["copia.txt".into()], "uno\r\nuno!?1"));
        assert_eq!(w.file("C:\\copia.txt"), "uno\r\nuno!?12");
    }

    #[test]
    fn guardar_todo_pregunta_de_uno_en_uno() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.write_in("!");
        for t in ["una", "otra", "más"] {
            w.d.add();
            w.write_in(t);
        }
        w.d.add();
        w.d.save_all();
        w.d.close(4..5, None);
        let asked = |w: &World| w.d.asks.iter().filter(|a| matches!(a, Ask::Name { .. })).count();
        assert_eq!((asked(&w), w.d.at()), (1, 1), "y se ve de cuál se pregunta");
        w.d.save(1);
        assert_eq!(asked(&w), 1, "aunque se repita");
        w.names = vec![("C:\\una.txt", UTF8), ("C:\\otra.txt", UTF8)];
        w.serve();
        assert_eq!(w.tabs(), ["uno.txt", "una.txt", "otra.txt", "*más"]);
        // Decir que no a una deja también las que quedaban.
        w.write_in("");
        w.d.add();
        w.write_in("y más");
        w.d.save_all();
        w.serve();
        assert_eq!((w.d.at(), &w.tabs()[3..]), (3, &["*más".into(), "*y más".into()][..]));
        w.d.show(4);
        w.names = vec![("C:\\y más.txt", UTF8)];
        w.save();
        assert_eq!(w.tabs()[3..], ["*más", "y más.txt"]);
    }

    #[test]
    fn cerrar_espera_a_que_se_guarde() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.open(&[DOS]);
        w.d.show(0);
        w.write_in("!");
        w.d.save(0);
        w.d.close(0..1, None);
        assert_eq!((w.d.all().len(), w.doubt()), (2, None));
        w.serve();
        assert_eq!((w.tabs(), w.file(UNO)), (vec!["dos.txt".into()], "uno\r\nuno!"));
        // Y la ventana, aunque se recuerde lo que hay.
        w.write_in("!");
        w.d.save(0);
        w.quit(true);
        w.run();
        assert!(w.d.asks.is_empty() && !w.closed);
        w.write_in("?");
        w.serve();
        assert_eq!((w.closed, w.doubt(), w.file(DOS)), (true, None, "dos\ndos!"));
        // Si no se pudo guardar, no se cierra sin decirlo.
        w.closed = false;
        w.broken = Some(Trouble::Other("No hay sitio.".into()));
        w.d.save(0);
        w.quit(true);
        w.serve();
        assert!(!w.closed && w.doubt().is_some());
        w.answer(Answer::Cancel);
        assert!(!w.closed);
        // Cerrar una mientras se guarda otra no la deja abierta.
        w.broken = None;
        w.open(&[UNO]);
        w.write_in("?");
        w.d.save(1);
        w.d.close(1..2, None);
        w.d.add();
        w.d.close(2..3, None);
        assert_eq!(w.tabs(), ["*dos.txt", "*uno.txt"]);
        w.serve();
        assert_eq!(w.tabs(), ["*dos.txt"]);
    }

    #[test]
    fn las_cerradas_no_ocupan_sin_limite() {
        let mut w = World::new(FILES);
        for i in 0..5 {
            w.d.add();
            w.write_in(&i.to_string().repeat(40));
            w.close(1);
            w.answer(Answer::Discard);
        }
        let mut back = vec![];
        while w.d.can_reopen() {
            w.d.reopen();
            back.push(w.text()[..1].to_string());
        }
        assert_eq!(back, ["4", "3"]);
        w.d.add();
        w.write_in(&"x".repeat(1000));
        w.close(2);
        w.answer(Answer::Discard);
        assert!(w.d.can_reopen(), "la última, siempre");
    }

    #[test]
    fn que_documentos_son_para_leer() {
        let mut d = Doc::new(1);
        assert!(d.is_prose(), "aún no tiene nombre");
        let mut is = |path: &str| {
            d.path = Some(path.into());
            d.is_prose()
        };
        for path in
            [r"C:\a.txt", r"C:\con.puntos\LEEME", r"C:\a.b.TXT", r"C:\a.md", r"\\casa\subs.srt", "C:/a/nota.markdown"]
        {
            assert!(is(path), "{path}");
        }
        for path in [r"C:\a.rs", r"C:\a.txt.json", r"C:\a.log", r"C:\.gitignore", r"C:\a.INI", r"C:\a.txt\b.py"] {
            assert!(!is(path), "{path}");
        }
    }

    #[test]
    fn dos_con_el_mismo_nombre_dicen_su_carpeta() {
        let mut w = World::new(FILES);
        w.open(&[UNO]);
        w.open(&[DOS]);
        w.open(&[OTRO]);
        let is = |name: &str, folder: Option<&str>| (name.to_string(), folder.map(String::from));
        assert_eq!(w.d.labels(), [is("uno.txt", None), is("dos.txt", Some("a")), is("Dos.txt", Some("b"))]);
        w.close(1);
        assert_eq!(w.d.labels(), [is("uno.txt", None), is("Dos.txt", None)]);
    }

    #[test]
    fn mover_las_pestañas() {
        let mut w = World::new(FILES);
        for f in FILES {
            w.open(&[f.0]);
        }
        w.d.show(1);
        w.d.bring(1, 3);
        assert_eq!((w.tabs(), w.d.at()), (["uno.txt", "Dos.txt", "tres.md", "dos.txt"].map(String::from).into(), 3));
        w.d.bring(0, 2);
        assert_eq!((w.tabs(), w.d.at()), (["Dos.txt", "tres.md", "uno.txt", "dos.txt"].map(String::from).into(), 3));
        w.d.bring(3, 0);
        assert_eq!((w.tabs()[0].as_str(), w.d.at()), ("dos.txt", 0));
        w.d.show(2);
        w.d.bring(0, 3);
        assert_eq!((w.tabs()[1].as_str(), w.d.at()), ("tres.md", 1));
    }

    /// Una cosa cualquiera de las que se pueden hacer. Lo que se escribe lleva su número.
    fn hit(w: &mut World, d: &mut Dice, n: usize) {
        const PATHS: &[&str] = &[UNO, DOS, OTRO, TRES, "C:\\no está.txt", "C:\\foto.png"];
        let (i, path) = (d.below(w.d.all().len()), PATHS[d.below(PATHS.len())]);
        let codes = [UTF8, ANSI, UTF16];
        w.names = vec![(PATHS[d.below(PATHS.len())], codes[d.below(3)]); d.below(3)];
        let what = d.below(26);
        match what {
            0 | 1 => w.d.open(vec![path.into()]),
            2 => w.d.add(),
            3 | 4 => w.d.close(i..i + 1, None),
            5 => w.d.close(0..w.d.all().len(), Some(i)),
            6 => w.d.reopen(),
            7 => w.d.show(i),
            8 | 9 => w.d.save(i),
            10 => w.d.save_all(),
            11 => w.d.save_as(i),
            12 => {
                w.over += &w.holds(path);
                w.put(path, format!("otro {n}").as_bytes());
            }
            13 => {
                w.over += &w.holds(path);
                w.files.remove(path);
            }
            14 => {
                for (id, path) in w.d.watched() {
                    w.d.noticed(id, w.mark(&path));
                }
            }
            15 | 16 => {
                // Se elige entre lo de aquí y lo del archivo.
                if let (Some(Notice::Changed(_)), Some(path)) = (w.d.now().notice, w.d.now().path.clone()) {
                    let gone = if what == 16 { w.text() } else { w.holds(&path) };
                    w.over += &gone;
                }
                w.d.settle(what == 16);
            }
            17 => {
                let to = d.below(w.d.all().len());
                w.d.bring(i, to);
            }
            18 => w.broken = [None, Some(Trouble::Other("No".into()))][d.below(2)].clone(),
            19 => w.again(),
            20 => w.d.quit(w.d.keeps),
            21 => w.d.keeps = d.below(3) > 0,
            22 => w.d.read_as([Kind::Utf8, Kind::Ansi(WESTERN)][d.below(2)]),
            23 => w.d.blank(),
            _ if w.d.now().is_ready() => w.write_in(&format!("<{n}>")),
            _ => {}
        }
    }

    #[test]
    fn a_golpes_no_se_pierde_nada() {
        for seed in 1..=1500 {
            let mut d = Dice::new(seed);
            let mut w = World::new(FILES);
            w.put("C:\\foto.png", b"\x89PNG\0\0\xFF");
            let mut typed = vec![];
            for n in 0..80 {
                if let Some(q) = w.d.question().cloned() {
                    let answers = q.answers();
                    let a = answers[d.below(answers.len())];
                    if matches!(a, Answer::Discard | Answer::Reload) {
                        // Se deja a propósito, aunque aún no se haya leído.
                        let doc = w.d.all().iter().find(|d| d.id == q.id).unwrap();
                        let aside = doc.aside.as_ref().filter(|_| !doc.is_ready());
                        w.over += &aside.map_or_else(|| text(doc), |a| w.asides[&a.name].clone());
                    }
                    w.d.answer(a);
                } else {
                    let before = w.text();
                    hit(&mut w, &mut d, n);
                    let new = format!("<{n}>");
                    typed.extend((!before.contains(&new) && w.text().contains(&new)).then_some(new));
                }
                // Windows tarda lo que quiere.
                match d.below(4) {
                    0 if !w.d.asks.is_empty() => w.run(),
                    1 if !w.late.is_empty() => w.tell(),
                    2 => w.serve(),
                    _ => {}
                }
                assert!(w.d.at() < w.d.all().len());
                w.closed = false;
            }
            w.broken = None;
            let settle = |w: &mut World| {
                w.serve();
                while w.d.question().is_some() {
                    w.answer(Answer::Cancel);
                }
            };
            settle(&mut w);
            w.look();
            settle(&mut w);
            let every = |w: &mut World| {
                let mut i = 0;
                while i < w.d.all().len() {
                    let id = w.d.all()[i].id;
                    w.d.show(i);
                    settle(w);
                    // Una que no se puede leer se quita.
                    i += w.d.all().get(i).is_some_and(|d| d.id == id) as usize;
                }
            };
            every(&mut w);
            // Lo que se da por guardado está en su archivo.
            for doc in w.d.all().iter().filter(|d| d.is_clean() && d.path.is_some()) {
                let there = w.says(doc.path.as_ref().unwrap(), doc.code.kind);
                assert_eq!(text(doc), there, "{:?}, con {seed}", doc.path);
            }
            // Y todo lo que se escribió está en alguna parte, salvo lo que se dejó a propósito.
            let all = |w: &World| {
                let files: String = w.files.keys().map(|p| w.holds(p)).collect();
                files + &w.over + &w.d.all().iter().map(text).collect::<String>()
            };
            let there = all(&w);
            for t in &typed {
                assert!(there.contains(t), "falta {t}, con {seed}");
            }
            // También después de cerrarlo de golpe y volverlo a abrir, y cada cosa donde estaba.
            let known = |w: &World| {
                let mut out = vec![];
                for (i, d) in w.d.all().iter().enumerate() {
                    // El mismo archivo dos veces y sin cambios vuelve una sola.
                    let is_twice = w.d.all()[..i].iter().any(|b| b.path == d.path);
                    if !d.is_clean() || d.path.is_some() && !is_twice {
                        out.push((d.name(), text(d), d.is_clean(), d.code));
                    }
                }
                out
            };
            let before = known(&w);
            w.again();
            every(&mut w);
            assert_eq!(known(&w), before, "con {seed}");
        }
    }
}
