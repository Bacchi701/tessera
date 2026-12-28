//! El explorador de archivos: lo que hacen en él el teclado y los menús. Lo del ratón está en
//! [`crate::browse_hand`]. Lo que solo sabe hacer Windows se le encarga a quien lo usa, en
//! [`Browse::asks`].

use crate::browse_hand::{Grip, Taps};
use crate::browse_menu::{self, Act, Field, Menu};
use crate::browse_prefs::{Known, Prefs, Usual, zoom};
use crate::browse_view::{self, Parts};
use crate::folder::{By, Clock, Item, Kind, Order, Show};
use crate::keys::Chord;
use crate::pad::Pad;
use crate::page::{Move, Shape, Typist};
use crate::panels::Look;
use crate::pick::{Letters, Pick};
use crate::roll::Roll;
use crate::route::{self, Typed, Wrong};
use crate::seek::only;
use crate::spread::Step;
use crate::strip::Strip;
use crate::tab::{Contents, Next, Place, Sight, Tab, Trouble};
use crate::text::{Eol, Text};
use crate::ui::{Measure, RectF};
use std::collections::{HashMap, HashSet};

/// Lo que se puede abrir de una vez: con más, lo normal es que se haya pulsado sin querer.
const OPEN: usize = 15;
/// Las pestañas cerradas que se recuerdan.
const CLOSED: usize = 20;
/// Las carpetas que se ofrecen para completar una dirección.
pub const HINTS: usize = 8;
/// Lo que se ve un aviso, en segundos.
const NOTE: f64 = 6.0;
/// Los segundos sin hacer nada tras los que el cursor deja de parpadear.
const REST: f64 = 5.0;
/// Lo que tarda una pestaña en llegar a su sitio, en segundos.
pub(crate) const SLIDE: f32 = 0.2;

/// Algo de lo que hace falta una imagen.
#[derive(Clone, Copy)]
pub struct Piece<'a> {
    /// La carpeta en la que está. Si no se dice, su nombre es la ruta entera.
    pub folder: Option<&'a str>,
    pub name: &'a str,
    pub is_folder: bool,
    pub item: &'a Item,
    pub kind: &'a Kind,
    /// Lo que mide de lado el hueco, en puntos.
    pub side: f32,
}

/// Una imagen, y lo que ocupa del hueco a lo ancho y a lo alto, de 0 a 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub image: u64,
    pub wide: f32,
    pub high: f32,
}

/// Quien tiene las imágenes. Las que le falten las pide, y al llegar hay que volver a dibujar.
pub trait Art {
    fn of(&self, p: &Piece) -> Option<Picture>;
}

/// Con qué se mide y se escribe, y qué hora es.
pub struct Kit<'a> {
    /// Quien coloca las letras de los campos.
    pub field: &'a dyn Typist,
    pub measure: &'a dyn Measure,
    pub look: &'a Look,
    pub art: &'a dyn Art,
    pub clock: Clock<'a>,
    /// La hora de una fecha o, con `true`, también el día, como las escribe Windows.
    pub date: &'a dyn Fn(i64, bool) -> String,
    pub scale: f32,
    /// Lo que mide la ventana, en puntos.
    pub room: (f32, f32),
    pub now: f64,
    /// Las cosas llegan a su sitio poco a poco.
    pub moves: bool,
}

impl Kit<'_> {
    pub(crate) fn seconds(&self, long: f32) -> f32 {
        if self.moves { long } else { 0.0 }
    }

    /// El píxel entero más cercano.
    pub(crate) fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
}

/// Cómo son las cosas en este equipo.
pub struct Here {
    pub spanish: bool,
    /// Con qué se separan los miles.
    pub group: Option<char>,
    /// Lo más que puede pasar entre dos clics seguidos, y lo que tarda el cursor en apagarse o encenderse
    /// si parpadea, en segundos.
    pub double: f64,
    pub blink: Option<f64>,
    /// Lo que enseña el explorador de Windows, y las carpetas que tiene ancladas.
    pub show: Show,
    pub pins: Vec<String>,
    /// Las carpetas de la persona, y la que se guarda en la nube.
    pub usual: Vec<Usual>,
    pub cloud: Option<String>,
    /// Lo que vale una variable.
    pub var: fn(&str) -> Option<String>,
}

/// Una unidad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub path: String,
    /// «Windows (C:)».
    pub name: String,
    pub used: u64,
    pub total: u64,
}

/// Lo que hay que pedirle a Windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Leer un sitio, para [`Browse::read`], y decir también lo que cambie en él hasta que se pida otro. Con
    /// `fresh`, sin fiarse de los iconos que ya haya.
    Read {
        turn: u64,
        place: Place,
        fresh: bool,
    },
    /// Abrir archivos con su programa, o preguntar con cuál.
    Open(Vec<String>),
    OpenWith(String),
    /// Otra ventana.
    Window(Place),
    /// Una consola en una carpeta: esa, o la de siempre.
    Console {
        kind: Option<&'static str>,
        folder: String,
    },
    /// En el explorador de Windows.
    Windows(String),
    /// Copiar un texto.
    Text(String),
    /// Lo mismo y, si se ha podido, [`Browse::cut`].
    CutText(String),
    /// El texto que haya copiado, para [`Browse::paste`].
    PasteText,
    /// Apuntar unos archivos para pegarlos en otro sitio.
    Files {
        paths: Vec<String>,
        cut: bool,
    },
    /// Pegar en una carpeta lo que haya.
    Paste(String),
    Rename {
        path: String,
        name: String,
    },
    /// Una carpeta, o un archivo vacío.
    Make {
        folder: String,
        name: String,
        is_folder: bool,
    },
    /// A la Papelera, o para siempre.
    Bin(Vec<String>),
    Erase(Vec<String>),
    Undo,
    Redo,
    Properties(Vec<String>),
    /// El menú de Windows: el de esos archivos o, si no hay ninguno, el de la carpeta.
    More {
        folder: String,
        paths: Vec<String>,
    },
    /// Ver qué ocupa una carpeta.
    Weigh(String),
    Menu(Menu),
    /// Guardar los ajustes.
    Prefs,
    /// Qué carpetas de una empiezan así, para [`Browse::completed`].
    Complete {
        turn: u64,
        folder: String,
        start: String,
    },
    /// El ratón se lleva unos archivos.
    Drag(Vec<String>),
    /// Ocupar toda la pantalla, o dejar de hacerlo.
    Full,
    Close,
}

/// Dónde cae lo que se teclea.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    List,
    /// El panel de al lado, en ese puesto.
    Side(usize),
    Field(Field),
}

/// Lo que se está escribiendo en la dirección.
pub(crate) struct Going {
    pub pad: Pad,
    /// Las carpetas que podrían ser, y cuál está puesta.
    pub hints: Vec<String>,
    pub mark: Option<usize>,
    /// Lo que se había escrito a mano, para volver a ello.
    own: String,
    turn: u64,
}

/// El nombre que se está cambiando.
pub(crate) struct Naming {
    /// El que tiene ahora, entero.
    pub name: String,
    pub pad: Pad,
    /// Su extensión, si no se enseña.
    tail: String,
}

/// Un aviso, y lo que se puede hacer con él.
pub(crate) struct Note {
    pub text: String,
    pub act: Option<(&'static str, Act)>,
    until: f64,
}

/// Un sitio del panel de al lado.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub icon: &'static str,
    pub name: String,
    pub act: Act,
    /// Lo que está ocupado de una unidad, de 0 a 1.
    pub used: Option<f32>,
    /// Lleva una raya encima.
    pub line: bool,
}

pub struct Browse {
    tabs: Vec<Tab>,
    at: usize,
    pub strip: Strip,
    /// Las que se han cerrado, con el puesto que tenían.
    closed: Vec<(usize, Tab)>,
    pub prefs: Prefs,
    pub here: Here,
    pub asks: Vec<Ask>,
    /// La ventana está delante de las demás.
    pub front: bool,
    pub focus: Focus,
    pub(crate) keys: Vec<(Chord, Act)>,
    pub(crate) going: Option<Going>,
    pub(crate) seek: Pad,
    pub(crate) naming: Option<Naming>,
    letters: Letters,
    pub(crate) grip: Grip,
    pub(crate) taps: Taps,
    /// Lo que ha girado la rueda con Ctrl sin llegar a un paso.
    pub(crate) turned: f32,
    /// El último número que se ha dado.
    last: u64,
    pub(crate) drives: Vec<Drive>,
    /// Lo que se ha cortado, en mayúsculas, y si hay algo que pegar.
    cut: HashSet<String>,
    pastes: bool,
    /// Qué se desharía, y qué se volvería a hacer.
    pub(crate) deeds: [Option<String>; 2],
    pub(crate) side_roll: Roll,
    /// Las carpetas que Windows llama de otra manera, por su ruta en mayúsculas.
    names: HashMap<String, String>,
    pub(crate) note: Option<Note>,
    /// Lo que se acaba de crear: en cuanto esté, se le cambia el nombre.
    born: Option<String>,
    /// En qué pestaña se ha cambiado un nombre que aún no se ha vuelto a leer, cuál era y cuál es.
    renamed: Option<(u64, String, String)>,
    /// Lo que ha llegado mientras el ratón tenía algo cogido.
    pub(crate) held: Option<(u64, Result<Contents, Trouble>)>,
    /// Cuándo se hizo algo por última vez.
    pub(crate) awake: f64,
}

/// A dónde lleva el cursor una tecla.
fn motion(vk: u16, ctrl: bool) -> Option<Move> {
    let (alone, with_ctrl) = match vk {
        LEFT => (Move::Left, Move::WordLeft),
        RIGHT => (Move::Right, Move::WordRight),
        UP | HOME => (Move::Home, Move::Top),
        DOWN | END => (Move::End, Move::Bottom),
        _ => return None,
    };
    Some(if ctrl { with_ctrl } else { alone })
}

const BACK: u16 = 0x08;
const TAB: u16 = 0x09;
const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;
const SPACE: u16 = 0x20;
const PAGE_UP: u16 = 0x21;
const PAGE_DOWN: u16 = 0x22;
const END: u16 = 0x23;
const HOME: u16 = 0x24;
const LEFT: u16 = 0x25;
const UP: u16 = 0x26;
const RIGHT: u16 = 0x27;
const DOWN: u16 = 0x28;
const DELETE: u16 = 0x2E;
const F6: u16 = 0x75;

/// Lo que hay escrito en un campo.
pub(crate) fn said(pad: &Pad) -> String {
    let text = pad.writer.text();
    text.read(0..text.len()).into_owned()
}

/// Pone un texto en un campo, con el cursor detrás o, con `all`, todo elegido.
fn load(pad: &mut Pad, text: &str, all: bool, t: &dyn Typist) {
    pad.load(Text::new(text.into()));
    pad.pick(if all { 0 } else { text.len() }..text.len(), t);
}

fn blank() -> Pad {
    Pad::new(Text::default(), Eol::Lf)
}

/// Como pega Windows la ruta de cada archivo.
fn quoted(paths: &[String]) -> String {
    paths.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join("\r\n")
}

/// Dónde se abren las carpetas elegidas.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Here,
    Beside,
    Apart,
}

/// Dentro de un campo es de lo que hay escrito en él.
fn is_of_text(a: &Act) -> bool {
    matches!(a, Act::Cut | Act::Copy | Act::Paste | Act::All | Act::Undo | Act::Redo)
}

/// Es de los archivos elegidos: si se está en otra parte, sus teclas no hacen nada con ellos.
fn is_of_files(a: &Act) -> bool {
    use Act::*;
    matches!(
        a,
        Open | OpenBeside
            | OpenApart
            | Cut
            | Copy
            | Paste
            | PasteIn
            | CopyPaths
            | Rename
            | Bin
            | Erase
            | Properties(None)
            | OpenWith
            | More
            | All
            | Unpick
            | Invert
    )
}

impl Browse {
    /// Con una pestaña en cada sitio, o en el inicio.
    pub fn new(prefs: Prefs, here: Here, places: Vec<Place>, now: f64) -> Self {
        let mut b = Self {
            tabs: vec![],
            at: 0,
            strip: Strip::default(),
            closed: vec![],
            prefs: prefs.tidy(),
            here,
            asks: vec![],
            front: false,
            focus: Focus::List,
            keys: browse_menu::keys(),
            going: None,
            seek: blank(),
            naming: None,
            letters: Letters::default(),
            grip: Grip::None,
            taps: Taps::default(),
            turned: 0.0,
            last: 0,
            drives: vec![],
            cut: HashSet::new(),
            pastes: false,
            deeds: [None, None],
            side_roll: Roll::default(),
            names: HashMap::new(),
            note: None,
            born: None,
            renamed: None,
            held: None,
            awake: now,
        };
        let places = if places.is_empty() { vec![Place::Home] } else { places };
        for (i, place) in places.into_iter().enumerate() {
            b.add(i, place, now);
        }
        b.load(false);
        b
    }

    pub fn say(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.here.spanish { es } else { en }
    }

    /// La pestaña que se ve.
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.at]
    }

    pub(crate) fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.at]
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn at(&self) -> usize {
        self.at
    }

    fn place_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Lo que se enseña, y cómo se cuentan los días.
    pub(crate) fn sight<'a>(&self, kit: &Kit<'a>) -> Sight<'a> {
        Sight { show: self.show(), clock: kit.clock, spanish: self.here.spanish }
    }

    pub fn show(&self) -> Show {
        self.prefs.show(self.here.show)
    }

    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    // ---------------------------------------------------------------- lo que cuenta la ventana

    /// Las unidades que hay.
    pub fn set_drives(&mut self, drives: Vec<Drive>) {
        self.drives = drives;
    }

    /// Lo que se ha copiado: los archivos cortados, si los hay, y si se puede pegar.
    pub fn set_copied(&mut self, cut: &[String], pastes: bool) {
        self.cut = cut.iter().map(|p| p.to_uppercase()).collect();
        self.pastes = pastes;
    }

    /// Cómo se llama lo que se desharía y lo que se volvería a hacer.
    pub fn set_deeds(&mut self, deeds: [Option<String>; 2]) {
        self.deeds = deeds;
    }

    /// Unos ajustes nuevos: los que ha dejado otra ventana.
    pub fn adjust(&mut self, prefs: Prefs, kit: &Kit) {
        self.prefs = prefs.tidy();
        self.arrange(kit);
    }

    /// No se ha podido cambiar un nombre, o crear algo.
    pub fn refused(&mut self, why: String, now: f64) {
        (self.renamed, self.born) = (None, None);
        self.tab_mut().choose();
        self.tell(why, None, now);
    }

    /// Dice algo durante un rato, con algo que se puede hacer.
    pub fn tell(&mut self, text: String, act: Option<(&'static str, Act)>, now: f64) {
        self.note = Some(Note { text, act, until: now + NOTE });
    }

    pub(crate) fn is_cut(&self, i: usize) -> bool {
        !self.cut.is_empty() && self.tab().path(i).is_some_and(|p| self.cut.contains(&p.to_uppercase()))
    }

    // ---------------------------------------------------------------- cómo se llama cada sitio

    pub fn called(&self, place: &Place) -> String {
        let Some(path) = place.path() else { return self.say("Inicio", "Home").into() };
        let usual = self.here.usual.iter().find(|u| route::is_same(&u.path, path)).map(|u| &u.name);
        let drive = || self.drives.iter().find(|d| route::is_same(&d.path, path)).map(|d| &d.name);
        let name = usual.or_else(drive).or_else(|| self.names.get(&path.to_uppercase()));
        name.map_or_else(|| route::name(path).into(), String::clone)
    }

    pub fn title(&self) -> String {
        format!("{} - {}", self.called(&self.tab().place), self.say("Explorador de archivos", "File Explorer"))
    }

    /// El nombre que se lee de uno. El que se acaba de cambiar ya es el nuevo.
    pub(crate) fn label(&self, i: usize) -> &str {
        let t = self.tab();
        let new = self.renamed.as_ref().filter(|r| r.0 == t.id && r.1 == t.name(i));
        new.map_or_else(|| t.list.label(t.shown.all[i], self.show()), |r| &r.2)
    }

    /// Los sitios del panel de al lado.
    pub fn spots(&self) -> Vec<Spot> {
        let spot = |icon, name: String, act| Spot { icon, name, act, used: None, line: false };
        let to = |path: &str| {
            let place = Place::Folder(path.into());
            spot(browse_view::icon(self, &place), self.called(&place), Act::To(place))
        };
        let mut all = vec![spot("home", self.called(&Place::Home), Act::To(Place::Home))];
        let pins = self.prefs.pins(&self.here.pins);
        all.extend(pins.iter().map(|path| to(path)));
        let first = all.len();
        all.extend(self.here.cloud.iter().map(|path| to(path)));
        all.extend(
            self.drives
                .iter()
                .map(|d| Spot { used: (d.total > 0).then(|| d.used as f32 / d.total as f32), ..to(&d.path) }),
        );
        let second = all.len();
        let windows = |icon, es, en, what: &str| spot(icon, self.say(es, en).into(), Act::Windows(what.into()));
        all.extend([
            windows("network", "Red", "Network", "shell:NetworkPlacesFolder"),
            windows("delete", "Papelera", "Recycle Bin", "shell:RecycleBinFolder"),
        ]);
        [first, second].iter().for_each(|i| all[*i].line = true);
        all
    }

    /// Cuál de las carpetas de la persona es.
    pub(crate) fn known(&self, path: &str) -> Option<Known> {
        self.here.usual.iter().find(|u| route::is_same(&u.path, path)).map(|u| u.what)
    }

    // ---------------------------------------------------------------- pestañas

    /// Una más en ese puesto, sin enseñarla.
    fn add(&mut self, i: usize, place: Place, now: f64) {
        let (id, form) = (self.number(), self.prefs.form(&place, &self.here.usual));
        self.tabs.insert(i, Tab::new(id, place, form, now));
    }

    /// Enseña otra. Se ve como estaba, y se vuelve a leer.
    pub(crate) fn turn_to(&mut self, i: usize, kit: &Kit) {
        if i != self.at && i < self.tabs.len() {
            self.leave(kit);
            self.let_go(kit);
            (self.at, self.focus, self.born) = (i, Focus::List, None);
            self.tabs[i].wait(kit.now);
            self.load(false);
            self.sync(kit);
        }
    }

    /// Abre un sitio que piden desde fuera, con esos elegidos. Si ya hay una pestaña en él, la enseña.
    pub fn open(&mut self, place: Place, names: Vec<String>, kit: &Kit) {
        match self.tabs.iter().position(|t| t.place.is(&place)) {
            Some(i) => self.turn_to(i, kit),
            None => {
                self.add(self.tabs.len(), place, kit.now);
                self.turn_to(self.tabs.len() - 1, kit);
            }
        }
        if !names.is_empty() {
            self.tab_mut().want(names, kit.now);
        }
    }

    /// En otra pestaña al lado de la que se ve, que sigue siendo esta.
    fn beside(&mut self, places: impl Iterator<Item = Place>, now: f64) {
        for (n, place) in places.enumerate() {
            self.add(self.at + 1 + n, place, now);
        }
    }

    /// Cierra las que diga. Si no queda ninguna, la ventana.
    fn close(&mut self, which: impl Fn(usize, &Tab) -> bool, kit: &Kit) {
        let shown = self.tab().id;
        let gone: Vec<usize> = (0..self.tabs.len()).filter(|i| which(*i, &self.tabs[*i])).collect();
        if gone.len() == self.tabs.len() {
            return self.asks.push(Ask::Close);
        }
        self.let_go(kit);
        for i in gone.into_iter().rev() {
            let mut t = self.tabs.remove(i);
            t.sleep(kit.now);
            self.closed.push((i, t));
            // Se queda en la de su derecha.
            self.at = if i < self.at { self.at - 1 } else { self.at.min(self.tabs.len() - 1) };
        }
        let more = self.closed.len().saturating_sub(CLOSED);
        self.closed.drain(..more);
        match self.place_of(shown) {
            Some(i) => self.at = i,
            None => {
                (self.focus, self.born) = (Focus::List, None);
                self.tab_mut().wait(kit.now);
                self.load(false);
                self.sync(kit);
            }
        }
    }

    /// Lleva una pestaña a otro puesto. Se sigue viendo la misma.
    pub(crate) fn bring_tab(&mut self, from: usize, to: usize) {
        let shown = self.tab().id;
        if from < self.tabs.len() && to < self.tabs.len() {
            let t = self.tabs.remove(from);
            self.tabs.insert(to, t);
        }
        self.at = self.place_of(shown).unwrap_or(0);
    }

    // ---------------------------------------------------------------- ir y leer

    /// Pide leer lo que se ve.
    fn load(&mut self, fresh: bool) {
        let turn = self.number();
        let t = self.tab_mut();
        t.turn = turn;
        let place = t.place.clone();
        // Lo que no se haya empezado a leer ya no hace falta.
        self.asks.retain(|a| !matches!(a, Ask::Read { .. }));
        self.asks.push(Ask::Read { turn, place, fresh });
    }

    /// Va a un sitio en la pestaña que se ve.
    pub(crate) fn go(&mut self, place: Place, kit: &Kit) {
        self.leave(kit);
        self.let_go(kit);
        let form = self.prefs.form(&place, &self.here.usual);
        if self.tab_mut().go(place, form, kit.now) {
            self.moved_on(kit);
        } else if self.tab().trouble.is_some() {
            self.load(true);
        }
    }

    fn back(&mut self, on: bool, times: usize, kit: &Kit) {
        self.leave(kit);
        self.let_go(kit);
        let (prefs, usual) = (&self.prefs, &self.here.usual);
        let t = &mut self.tabs[self.at];
        let went = (0..times).filter(|_| t.back(on, |p| prefs.form(p, usual), kit.now)).count();
        if went > 0 {
            self.moved_on(kit);
        }
    }

    fn moved_on(&mut self, kit: &Kit) {
        self.born = None;
        self.load(false);
        self.sync(kit);
    }

    /// Lo que se ha leído, o por qué no se ha podido.
    pub fn read(&mut self, turn: u64, got: Result<Contents, Trouble>, kit: &Kit) {
        let Some(i) = self.tabs.iter().position(|t| t.turn == turn) else { return };
        if self.grip.holds_list() && i == self.at {
            // Mientras se eligen o se cogen con el ratón, no se mueven de su sitio.
            return self.held = Some((turn, got));
        }
        if let Ok(got) = &got {
            self.names.extend(got.given.iter().map(|(path, name)| (path.to_uppercase(), name.clone())));
        }
        let sight = self.sight(kit);
        let t = &mut self.tabs[i];
        if self.renamed.as_ref().is_some_and(|r| r.0 == t.id) {
            self.renamed = None;
        }
        match t.read(got, &sight, kit.now) {
            Next::Nothing => {}
            Next::Fall(place) => {
                let form = self.prefs.form(&place, &self.here.usual);
                t.fall(place, form, kit.now);
            }
            Next::File(path) => {
                if !t.undo(kit.now) {
                    // En una pestaña nueva no hay dónde quedarse: se enseña su carpeta.
                    let folder = route::parent(&path).map_or(Place::Home, |p| Place::Folder(p.into()));
                    let form = self.prefs.form(&folder, &self.here.usual);
                    t.fall(folder, form, kit.now);
                    t.want(vec![route::name(&path).into()], kit.now);
                } else {
                    self.asks.push(Ask::Open(vec![path]));
                }
                if i == self.at {
                    self.load(false);
                }
            }
        }
        if i == self.at {
            if self.tab().turn == turn && self.tab().is_stale() {
                self.load(false);
            }
            self.arrived(kit);
        }
    }

    /// La lista que se ve es otra.
    fn arrived(&mut self, kit: &Kit) {
        self.sync(kit);
        if let Some(n) = &self.naming {
            match self.find(&n.name) {
                // Puede haber cambiado de sitio.
                Some(i) => self.tab_mut().reveal(i, kit.now, false),
                None => (self.naming, self.focus) = (None, Focus::List),
            }
        }
        if let Some(name) = self.born.take() {
            if self.find(&name).is_some_and(|i| self.tab().pick.has(i)) {
                self.rename(kit);
            } else {
                self.born = Some(name);
            }
        }
    }

    /// Pone en el campo de buscar lo que se busca en la pestaña que se ve.
    fn sync(&mut self, kit: &Kit) {
        let filter = self.tabs[self.at].sought();
        if said(&self.seek) != filter {
            load(&mut self.seek, filter, false, kit.field);
        }
    }

    /// Dónde está uno por su nombre de verdad.
    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        let t = self.tab();
        (0..t.shown.all.len()).find(|i| t.name(*i) == name)
    }

    // ---------------------------------------------------------------- lo que se puede hacer

    /// Si ahora sirve de algo. Mientras se lee otra carpeta, lo que hay a la vista ya no se toca.
    pub fn can(&self, a: &Act) -> bool {
        use Act::*;
        let t = self.tab();
        let is_ready = !t.is_stale();
        let is_folder = t.place.path().is_some();
        let inside = is_folder && is_ready && t.trouble.is_none();
        let many = if is_ready { t.pick.many() } else { 0 };
        let one = || t.pick.all().next().filter(|_| many == 1).map(|i| t.list.is_folder(t.shown.all[i]));
        match a {
            Back => t.can(false),
            Forth => t.can(true),
            Up => is_folder,
            Reopen => !self.closed.is_empty(),
            CloseOthers(_) => self.tabs.len() > 1,
            CloseAfter(id) => self.tabs.last().is_some_and(|t| t.id != *id),
            Open | OpenBeside | OpenApart | CopyPaths => many > 0,
            // Una unidad entera no se copia de aquí a otro sitio.
            Copy => many > 0 && !t.pick.all().any(|i| route::is_root(t.name(i))),
            Cut | Rename | Bin | Erase => inside && many > 0,
            Folder | Text => inside,
            Paste => inside && self.pastes,
            PasteIn => self.pastes && one() == Some(true),
            Undo => self.deeds[0].is_some(),
            Redo => self.deeds[1].is_some(),
            Properties(None) => many > 0 || inside,
            OpenWith => one() == Some(false),
            More | Console(None) | Weigh(None) => inside,
            All | Unpick | Invert => is_ready,
            View(_) | Zoom(_) | Sort(_) | Rising(_) | Group(_) | Same => inside,
            Column(_) => is_folder,
            _ => true,
        }
    }

    pub fn act(&mut self, a: Act, kit: &Kit) {
        self.awake = kit.now;
        match (self.focus, &a) {
            (Focus::Field(_), a) if is_of_text(a) => return self.act_on_text(a, kit),
            _ if !self.can(&a) => return,
            (_, Act::Hint(_)) => {}
            // En el de buscar se sigue escribiendo, salvo que se abra un menú.
            (Focus::Field(Field::Name | Field::Address), _) | (_, Act::Menu(_)) => self.leave(kit),
            _ => {}
        }
        if self.note.as_ref().is_some_and(|n| n.act.as_ref().is_some_and(|own| own.1 == a)) {
            self.note = None;
        }
        let here = self.tab().place.clone();
        let folder = || here.path().map(String::from);
        match a {
            Act::New => {
                self.add(self.tabs.len(), Place::Home, kit.now);
                self.turn_to(self.tabs.len() - 1, kit);
            }
            Act::Window => self.asks.push(Ask::Window(here)),
            Act::Close(id) => {
                let id = id.unwrap_or(self.tab().id);
                self.close(|_, t| t.id == id, kit);
            }
            Act::CloseOthers(id) if self.place_of(id).is_some() => self.close(|_, t| t.id != id, kit),
            Act::CloseAfter(id) => {
                if let Some(own) = self.place_of(id) {
                    self.close(|i, _| i > own, kit);
                }
            }
            Act::Twin(id) => {
                if let Some(i) = self.place_of(id) {
                    self.add(i + 1, self.tabs[i].place.clone(), kit.now);
                    self.at += usize::from(self.at > i);
                    self.turn_to(i + 1, kit);
                }
            }
            Act::Reopen => {
                if let Some((i, t)) = self.closed.pop() {
                    let i = i.min(self.tabs.len());
                    self.tabs.insert(i, t);
                    self.at += usize::from(self.at >= i);
                    self.turn_to(i, kit);
                }
            }
            Act::Quit => self.asks.push(Ask::Close),
            Act::Tab(id) => {
                if let Some(i) = self.place_of(id) {
                    self.turn_to(i, kit);
                }
            }
            Act::Turn(on) => {
                let n = self.tabs.len();
                self.turn_to((self.at + if on { 1 } else { n - 1 }) % n, kit);
            }
            Act::Nth(8) => self.turn_to(self.tabs.len() - 1, kit),
            Act::Nth(n) => self.turn_to(n, kit),

            Act::Back => self.back(false, 1, kit),
            Act::Forth => self.back(true, 1, kit),
            Act::Past(on, n) => self.back(on, n + 1, kit),
            Act::Up => {
                if let Some(up) = here.up() {
                    self.go(up, kit);
                }
            }
            Act::Again => self.load(true),
            Act::To(place) => self.go(place, kit),
            Act::Show(path) => {
                if let Some(folder) = route::parent(&path) {
                    self.go(Place::Folder(folder.into()), kit);
                    self.tab_mut().want(vec![route::name(&path).into()], kit.now);
                }
            }
            Act::Beside(place) => self.beside(std::iter::once(place), kit.now),
            Act::Apart(place) => self.asks.push(Ask::Window(place)),
            Act::Open => self.open_picked(How::Here, kit),
            Act::OpenBeside => self.open_picked(How::Beside, kit),
            Act::OpenApart => self.open_picked(How::Apart, kit),
            Act::Address => self.write_address(kit),
            Act::Seek => {
                self.leave(kit);
                self.focus = Focus::Field(Field::Seek);
                self.seek.all();
            }
            Act::Unseek => {
                load(&mut self.seek, "", false, kit.field);
                self.sift(kit);
                self.focus = Focus::List;
            }
            Act::Windows(what) => self.asks.push(Ask::Windows(what)),

            Act::Folder => self.make(true, kit),
            Act::Text => self.make(false, kit),
            Act::Cut => self.with_picked(|paths| Ask::Files { paths, cut: true }, kit),
            Act::Copy => self.with_picked(|paths| Ask::Files { paths, cut: false }, kit),
            Act::Paste => self.asks.extend(folder().map(Ask::Paste)),
            Act::PasteIn => {
                if let Some([into]) = self.usable(kit.now).as_deref() {
                    self.asks.push(Ask::Paste(into.clone()));
                }
            }
            Act::Paths(paths) => self.asks.push(Ask::Text(quoted(&paths))),
            Act::CopyPaths => self.asks.push(Ask::Text(quoted(&self.tab().picked()))),
            Act::Rename => self.rename(kit),
            Act::Bin => self.with_picked(Ask::Bin, kit),
            Act::Erase => self.with_picked(Ask::Erase, kit),
            Act::Undo => self.asks.push(Ask::Undo),
            Act::Redo => self.asks.push(Ask::Redo),
            Act::Properties(Some(path)) => self.asks.push(Ask::Properties(vec![path])),
            Act::Properties(None) if self.tab().pick.many() == 0 => {
                self.asks.extend(folder().map(|f| Ask::Properties(vec![f])));
            }
            Act::Properties(None) => self.with_picked(Ask::Properties, kit),
            Act::OpenWith => {
                if let Some([path]) = self.usable(kit.now).as_deref() {
                    self.asks.push(Ask::OpenWith(path.clone()));
                }
            }
            Act::More => {
                let paths = if self.tab().pick.many() > 0 { self.usable(kit.now) } else { Some(vec![]) };
                self.asks.extend(folder().zip(paths).map(|(folder, paths)| Ask::More { folder, paths }));
            }
            Act::Console(path) => {
                self.asks.extend(path.or_else(folder).map(|folder| Ask::Console { kind: None, folder }));
            }
            Act::Weigh(path) => self.asks.extend(path.or_else(folder).map(Ask::Weigh)),
            Act::Pin(path, on) => {
                self.prefs.pin(&path, on, &self.here.pins);
                self.asks.push(Ask::Prefs);
                if here == Place::Home {
                    self.load(false);
                }
            }

            Act::All => self.choose().every(),
            Act::Unpick => self.choose().none(),
            Act::Invert => self.choose().invert(),

            Act::View(view) => self.look(view, kit),
            Act::Zoom(by) => self.look(zoom(self.tab().form.view, by > 0), kit),
            Act::Sort(by) => {
                let now = self.tab().form.order;
                // Lo último y lo más grande suele ser lo que se busca.
                let up = if now.by == by { !now.up } else { matches!(by, By::Name | By::Kind) };
                self.order(Order { by, up, ..now }, kit);
            }
            Act::Rising(up) => self.order(Order { up, ..self.tab().form.order }, kit),
            Act::Group(group) => self.order(Order { group, ..self.tab().form.order }, kit),
            Act::Column(by) => {
                self.prefs.columns.change(by, |c| c.on ^= true);
                self.asks.push(Ask::Prefs);
            }
            Act::Same => {
                self.prefs.same(self.tab().form);
                self.asks.push(Ask::Prefs);
            }
            Act::Hidden | Act::Exts => {
                let windows = self.here.show;
                if a == Act::Hidden {
                    self.prefs.turn_hidden(windows)
                } else {
                    self.prefs.turn_exts(windows)
                }
                self.asks.push(Ask::Prefs);
                self.arrange(kit);
            }
            Act::Side => {
                self.prefs.side ^= true;
                self.asks.push(Ask::Prefs);
            }
            Act::Full => self.asks.push(Ask::Full),

            Act::Menu(m) => self.asks.push(Ask::Menu(m)),
            Act::Hush => self.note = None,
            Act::Hint(i) => {
                let hint = self.going.as_ref().and_then(|g| g.hints.get(i).cloned());
                if let Some(path) = hint {
                    self.go(Place::Folder(path), kit);
                }
            }
            Act::CloseOthers(_) => {}
            Act::List | Act::Item(_) | Act::Edge(_) | Act::SideEdge | Act::Bar | Act::SideBar => {}
            Act::Strip | Act::Blank | Act::Field(_) => {}
        }
    }

    /// Lo elegido, para cambiarlo a mano. Lo que se fuera a elegir solo ya no hace falta.
    pub(crate) fn choose(&mut self) -> &mut Pick {
        self.born = None;
        self.tab_mut().choose()
    }

    /// Las rutas de lo elegido. Si hay algún nombre que Windows no entiende tal cual, ninguna: lo que se pidiera
    /// se le haría a otro archivo.
    pub(crate) fn usable(&mut self, now: f64) -> Option<Vec<String>> {
        let t = self.tab();
        let odd = t.pick.all().find(|i| t.list.at(t.shown.all[*i]).odd);
        if let Some(name) = odd.map(|i| t.name(i)) {
            let text = match self.here.spanish {
                true => format!("Windows no admite el nombre de «{name}», y no se puede hacer nada con él"),
                false => format!("Windows does not accept the name “{name}”, so nothing can be done with it"),
            };
            self.tell(text, None, now);
            return None;
        }
        Some(t.picked()).filter(|all| !all.is_empty())
    }

    /// Pide algo para lo elegido.
    fn with_picked(&mut self, ask: impl FnOnce(Vec<String>) -> Ask, kit: &Kit) {
        let paths = self.usable(kit.now);
        self.asks.extend(paths.map(ask));
    }

    /// Abre lo elegido: las carpetas, donde se diga, y lo demás con su programa.
    fn open_picked(&mut self, how: How, kit: &Kit) {
        let many = self.tab().pick.many();
        if many > OPEN {
            let text = match self.here.spanish {
                true => format!("Son {many}, y de una vez se pueden abrir {OPEN}"),
                false => format!("That is {many}, and only {OPEN} can be opened at once"),
            };
            return self.tell(text, None, kit.now);
        }
        let Some(paths) = self.usable(kit.now) else { return };
        let t = self.tab();
        let is_folder = t.pick.all().map(|i| t.list.is_folder(t.shown.all[i]));
        let (folders, files): (Vec<_>, Vec<_>) = paths.into_iter().zip(is_folder).partition(|p| p.1);
        if !files.is_empty() {
            self.asks.push(Ask::Open(files.into_iter().map(|f| f.0).collect()));
        }
        let mut folders = folders.into_iter().map(|f| Place::Folder(f.0));
        match how {
            How::Here => {
                let first = folders.next();
                self.beside(folders, kit.now);
                if let Some(first) = first {
                    self.go(first, kit);
                }
            }
            How::Beside => self.beside(folders, kit.now),
            How::Apart => self.asks.extend(folders.map(Ask::Window)),
        }
    }

    // ---------------------------------------------------------------- cómo se ve

    /// Lo mismo con otras opciones.
    fn arrange(&mut self, kit: &Kit) {
        let sight = self.sight(kit);
        self.tab_mut().arrange(&sight, kit.now);
    }

    fn look(&mut self, view: crate::tab::View, kit: &Kit) {
        self.tab_mut().look(view, kit.now);
        self.remember();
    }

    fn order(&mut self, order: Order, kit: &Kit) {
        let sight = self.sight(kit);
        self.tab_mut().sort(order, &sight, kit.now);
        self.remember();
    }

    /// La próxima vez se verá como ahora.
    fn remember(&mut self) {
        let t = &self.tabs[self.at];
        if self.prefs.set_form(&t.place, t.form, &self.here.usual) {
            self.asks.push(Ask::Prefs);
        }
    }

    /// Dónde va cada cosa. Deja la lista y los campos con lo que les cabe.
    pub fn fit(&mut self, kit: &Kit) -> Parts {
        let p = browse_view::parts(self, kit);
        self.tab_mut().fit((p.list.w, p.list.h), kit.now);
        self.side_roll.fit(browse_view::side_long(self), p.side.h);
        if p.side.w == 0.0
            && let Focus::Side(_) = self.focus
        {
            self.focus = Focus::List;
        }
        let (row, letter) = kit.field.size();
        let shape = |r: &RectF| {
            let high = (r.h * kit.scale).round() as i32;
            Shape { wide: r.w, letter, high, row, scale: kit.scale, wrap: false, font: 0 }
        };
        if let Some(g) = &mut self.going {
            g.pad.fit(shape(&p.address));
        }
        self.seek.fit(shape(&p.seek));
        let name = browse_view::name_line(self, &p, kit);
        if let (Some(n), Some(r)) = (&mut self.naming, name) {
            n.pad.fit(shape(&r));
        }
        p
    }

    /// Cambia el orden y las medidas de las pestañas.
    pub(crate) fn lay_tabs(&mut self, p: &Parts, kit: &Kit) {
        let all = browse_view::tabs(self, kit);
        self.strip.set(&all, self.tab().id, p.strip.w, kit.now, kit.seconds(SLIDE));
    }

    /// Lo que se mueve en un cuadro. Devuelve si aún queda.
    pub fn step(&mut self, kit: &Kit) -> bool {
        let p = self.fit(kit);
        let mut goes_on = self.stretch(&p, kit);
        self.lay_tabs(&p, kit);
        let mut roll = |r: &mut Roll| goes_on |= r.step(kit.now, kit.scale).is_some_and(|s| s.1);
        roll(&mut self.side_roll);
        roll(&mut self.tabs[self.at].roll);
        let pads = [self.going.as_mut().map(|g| &mut g.pad), Some(&mut self.seek)];
        for pad in pads.into_iter().flatten().chain(self.naming.as_mut().map(|n| &mut n.pad)) {
            goes_on |= pad.step(kit.now, kit.field);
        }
        if self.note.as_ref().is_some_and(|n| kit.now >= n.until) {
            self.note = None;
        }
        goes_on || self.strip.moves(kit.now)
    }

    /// Si el cursor está encendido.
    pub fn is_lit(&self, now: f64) -> bool {
        let long = now - self.awake;
        let is_on = |b: f64| long >= REST || ((long / b) as u64).is_multiple_of(2);
        self.has_caret() && self.here.blink.is_none_or(is_on)
    }

    fn has_caret(&self) -> bool {
        self.front && matches!(self.focus, Focus::Field(_))
    }

    /// Cuándo hay que volver a mirar aunque no pase nada.
    pub fn due(&self, now: f64) -> Option<f64> {
        let long = now - self.awake;
        let blinks = self.here.blink.filter(|_| self.has_caret() && long < REST);
        let blink = blinks.map(|b| self.awake + (((long / b).floor() + 1.0) * b).min(REST));
        [blink, self.tab().due(now), self.note.as_ref().map(|n| n.until)].into_iter().flatten().min_by(f64::total_cmp)
    }

    // ---------------------------------------------------------------- escribir

    pub(crate) fn pad_mut(&mut self, field: Field) -> Option<&mut Pad> {
        match field {
            Field::Address => self.going.as_mut().map(|g| &mut g.pad),
            Field::Seek => Some(&mut self.seek),
            Field::Name => self.naming.as_mut().map(|n| &mut n.pad),
        }
    }

    pub fn pad(&self, field: Field) -> Option<&Pad> {
        match field {
            Field::Address => self.going.as_ref().map(|g| &g.pad),
            Field::Seek => Some(&self.seek),
            Field::Name => self.naming.as_ref().map(|n| &n.pad),
        }
    }

    /// Hace algo en el campo en el que se está escribiendo.
    pub(crate) fn edit(&mut self, kit: &Kit, f: impl FnOnce(&mut Pad, &dyn Typist)) {
        self.fit(kit);
        self.awake = kit.now;
        let Focus::Field(field) = self.focus else { return };
        let Some(pad) = self.pad_mut(field) else { return };
        let before = pad.writer.text().stamp();
        f(pad, kit.field);
        if pad.writer.text().stamp() != before {
            match field {
                Field::Address => self.guess(),
                Field::Seek => self.sift(kit),
                Field::Name => {}
            }
        }
    }

    fn act_on_text(&mut self, a: &Act, kit: &Kit) {
        match a {
            Act::Cut | Act::Copy => {
                let Focus::Field(field) = self.focus else { return };
                let Some(w) = self.pad(field).map(|p| &p.writer) else { return };
                let text = w.text().read(w.picked()).into_owned();
                if !text.is_empty() {
                    self.asks.push(if *a == Act::Cut { Ask::CutText(text) } else { Ask::Text(text) });
                }
            }
            Act::Paste => self.asks.push(Ask::PasteText),
            Act::All => self.edit(kit, |p, _| p.all()),
            Act::Undo => self.edit(kit, Pad::undo),
            Act::Redo => self.edit(kit, Pad::redo),
            _ => {}
        }
    }

    /// Lo que se teclea.
    pub fn write(&mut self, text: &str, kit: &Kit) {
        match self.focus {
            Focus::Field(_) => self.put(text, Pad::write, kit),
            // Ya lo ha hecho su tecla.
            _ if text == " " => {}
            _ => self.letter(text, kit),
        }
    }

    /// Lo que había copiado, si era un texto.
    pub fn paste(&mut self, text: &str, kit: &Kit) {
        self.put(text, Pad::put, kit);
    }

    /// Quita lo elegido en un campo, que ya está copiado.
    pub fn cut(&mut self, kit: &Kit) {
        self.edit(kit, |p, t| {
            if !p.writer.picked().is_empty() {
                p.erase(Move::Right, t);
            }
        });
    }

    fn put(&mut self, text: &str, how: fn(&mut Pad, &str, &dyn Typist), kit: &Kit) {
        let mut text = only(0, text);
        if self.focus == Focus::Field(Field::Name) {
            let all = text.len();
            text.retain(|c| !route::is_sign(c));
            if text.len() < all {
                let say = self.say("Un nombre no puede llevar", "A name can't contain");
                self.tell(format!("{say} \\ / : * ? \" < > |"), None, kit.now);
            }
        }
        if !text.is_empty() {
            self.edit(kit, |p, t| how(p, &text, t));
        }
    }

    /// Una letra más del nombre al que se quiere ir.
    fn letter(&mut self, text: &str, kit: &Kit) {
        self.awake = kit.now;
        if let Focus::Side(at) = self.focus {
            let all = self.spots();
            let to = self.letters.typed(text, kit.now, Some(at), all.len(), |i| &all[i].name);
            self.focus = Focus::Side(to.unwrap_or(at));
            return;
        }
        let (show, t) = (self.show(), &self.tabs[self.at]);
        if t.is_stale() {
            return;
        }
        let name = |i: usize| t.list.label(t.shown.all[i], show);
        let to = self.letters.typed(text, kit.now, t.pick.focus(), t.shown.all.len(), name);
        if let Some(to) = to {
            self.choose().go(to, false, false);
            self.tab_mut().reveal(to, kit.now, kit.moves);
        }
    }

    /// Vuelve a la lista. Un nombre a medio cambiar se da por bueno.
    pub(crate) fn leave(&mut self, kit: &Kit) {
        self.settle(false, kit);
        (self.going, self.focus) = (None, Focus::List);
    }

    // ---------------------------------------------------------------- buscar

    /// Enseña solo lo que lleve en el nombre lo que se ha escrito.
    fn sift(&mut self, kit: &Kit) {
        let (text, sight) = (said(&self.seek), self.sight(kit));
        let t = self.tab_mut();
        if t.sought() != text {
            t.sift(&text, &sight, kit.now);
        }
    }

    /// De buscar se pasa a lo que se ha encontrado.
    fn enter_list(&mut self, kit: &Kit) {
        self.focus = Focus::List;
        let t = self.tab();
        if !t.is_stale() && t.pick.many() == 0 && !t.shown.all.is_empty() {
            self.choose().go(0, false, false);
            self.tab_mut().reveal(0, kit.now, kit.moves);
        }
    }

    // ---------------------------------------------------------------- la dirección

    pub(crate) fn write_address(&mut self, kit: &Kit) {
        if self.focus == Focus::Field(Field::Address) {
            return self.edit(kit, |p, _| p.all());
        }
        self.leave(kit);
        let mut pad = blank();
        load(&mut pad, self.tab().place.path().unwrap_or_default(), true, kit.field);
        self.going = Some(Going { pad, hints: vec![], mark: None, own: String::new(), turn: 0 });
        self.focus = Focus::Field(Field::Address);
    }

    /// Pide las carpetas que empiezan por lo que se ha escrito.
    fn guess(&mut self) {
        let here = self.tab().place.path();
        let turn = self.last + 1;
        let Some(g) = &self.going else { return };
        let text = said(&g.pad);
        let ask = match route::typed(&text, here, self.here.var) {
            Some(Typed::Path(path)) => {
                let is_whole = text.trim_end().ends_with(['\\', '/']) || route::is_root(&path);
                let folder = if is_whole { Some(path.as_str()) } else { route::parent(&path) };
                let start = if is_whole { "" } else { route::name(&path) };
                // A otro equipo no se le pregunta por un nombre a medio escribir.
                let near = |f: &&str| !f.starts_with(r"\\") || here.is_some_and(|h| route::is_same_root(f, h));
                folder.filter(near).map(|f| (f.to_string(), start.to_string()))
            }
            _ => None,
        };
        let Some(g) = &mut self.going else { return };
        (g.mark, g.turn) = (None, turn);
        self.last = turn;
        match ask {
            Some((folder, start)) => self.asks.push(Ask::Complete { turn, folder, start }),
            None => g.hints.clear(),
        }
    }

    /// Las carpetas que se habían pedido, con su ruta entera.
    pub fn completed(&mut self, turn: u64, mut paths: Vec<String>) {
        if let Some(g) = self.going.as_mut().filter(|g| g.turn == turn && g.mark.is_none()) {
            paths.truncate(HINTS);
            g.hints = paths;
        }
    }

    /// Pasa por las que se ofrecen. Entre la última y la primera está lo escrito a mano.
    fn hint(&mut self, down: bool, kit: &Kit) {
        self.fit(kit);
        let Some(g) = self.going.as_mut().filter(|g| !g.hints.is_empty()) else { return };
        if g.mark.is_none() {
            g.own = said(&g.pad);
        }
        let n = g.hints.len() + 1;
        let at = (g.mark.map_or(0, |m| m + 1) + if down { 1 } else { n - 1 }) % n;
        g.mark = at.checked_sub(1);
        let text = g.mark.map_or(&g.own, |m| &g.hints[m]).clone();
        load(&mut g.pad, &text, false, kit.field);
        self.awake = kit.now;
    }

    /// Pone la que está marcada, o la primera, y ofrece las que tenga dentro.
    fn complete(&mut self, kit: &Kit) {
        self.fit(kit);
        let Some(g) = &mut self.going else { return };
        if let Some(path) = g.hints.get(g.mark.unwrap_or(0)) {
            let text = route::join(path, "");
            load(&mut g.pad, &text, false, kit.field);
            self.awake = kit.now;
            self.guess();
        }
    }

    /// Va a donde dice lo escrito.
    fn travel(&mut self, kit: &Kit) {
        let Some(g) = self.going.take() else { return };
        self.focus = Focus::List;
        let here = self.tab().place.path().map(String::from);
        match route::typed(&said(&g.pad), here.as_deref(), self.here.var) {
            Some(Typed::Path(path)) if here.as_ref().is_some_and(|h| route::is_same(h, &path)) => self.load(true),
            Some(Typed::Path(path)) => self.go(Place::Folder(path), kit),
            Some(Typed::Windows(what)) => self.asks.push(Ask::Windows(what)),
            Some(Typed::Console(kind)) => {
                let folder = here.or_else(|| (self.here.var)("USERPROFILE"));
                self.asks.extend(folder.map(|folder| Ask::Console { kind: Some(kind), folder }));
            }
            None => {}
        }
    }

    // ---------------------------------------------------------------- nombres

    /// Empieza a cambiar el nombre de lo elegido.
    fn rename(&mut self, kit: &Kit) {
        let show = self.show();
        let t = self.tab();
        let on = t.pick.focus().filter(|i| t.pick.has(*i)).or_else(|| t.pick.all().next());
        let Some(i) = on else { return };
        if t.list.at(t.shown.all[i]).odd {
            _ = self.usable(kit.now);
            return;
        }
        let (n, name) = (t.shown.all[i], t.name(i));
        // Si no se le ve la extensión, se queda la que tiene.
        let own = if t.list.hides(n, show) { route::stem(name) } else { name.len() };
        let (text, tail) = name.split_at(own);
        let picked = if t.list.is_folder(n) { text.len() } else { route::stem(text) };
        let mut pad = blank();
        pad.load(Text::new(text.into()));
        pad.pick(0..picked, kit.field);
        self.naming = Some(Naming { name: name.into(), pad, tail: tail.into() });
        self.focus = Focus::Field(Field::Name);
        self.tab_mut().reveal(i, kit.now, false);
    }

    /// Da por bueno el nombre que se ha escrito. Si no vale se dice por qué y, con `stays`, se sigue
    /// escribiendo. Devuelve si se ha acabado.
    pub(crate) fn settle(&mut self, stays: bool, kit: &Kit) -> bool {
        let Some(n) = self.naming.take() else { return true };
        self.focus = Focus::List;
        let t = self.tab();
        let own = said(&n.pad);
        let new = format!("{}{}", route::tidy(&own), n.tail);
        if route::tidy(&own).is_empty() || new == n.name {
            return true;
        }
        let is_taken = !route::is_same(&new, &n.name) && t.list.find(&new).is_some();
        let why = match (route::wrong(&new), self.here.spanish) {
            (Some(Wrong::Taken), true) => format!("Windows se reserva el nombre «{new}»"),
            (Some(Wrong::Taken), false) => format!("Windows keeps the name “{new}” for itself"),
            (Some(_), true) => "El nombre es demasiado largo".into(),
            (Some(_), false) => "The name is too long".into(),
            (None, true) if is_taken => format!("Aquí ya hay uno que se llama «{new}»"),
            (None, false) if is_taken => format!("There is already one called “{new}” here"),
            (None, _) => String::new(),
        };
        if !why.is_empty() {
            self.tell(why, None, kit.now);
            if stays {
                (self.naming, self.focus) = (Some(n), Focus::Field(Field::Name));
            }
            return !stays;
        }
        let Some(folder) = t.place.path() else { return true };
        let path = route::join(folder, &n.name);
        self.renamed = Some((t.id, n.name, new.clone()));
        self.tab_mut().want(vec![new.clone()], kit.now);
        self.asks.push(Ask::Rename { path, name: new });
        true
    }

    /// Lo da por bueno y pasa a cambiar el del siguiente, o el del anterior.
    fn next_name(&mut self, on: bool, kit: &Kit) {
        let at = self.naming.as_ref().and_then(|n| self.find(&n.name));
        if !self.settle(true, kit) {
            return;
        }
        let len = self.tab().shown.all.len();
        let to = at.and_then(|at| if on { at.checked_add(1) } else { at.checked_sub(1) }).filter(|i| *i < len);
        if let Some(to) = to {
            self.choose().go(to, false, false);
            self.rename(kit);
        }
    }

    /// Crea una carpeta, o un archivo vacío, y deja que se le ponga nombre.
    fn make(&mut self, is_folder: bool, kit: &Kit) {
        let name = match is_folder {
            true => self.say("Nueva carpeta", "New folder"),
            false => self.say("Nuevo documento de texto.txt", "New Text Document.txt"),
        };
        if !self.tab().filter.is_empty() {
            // Con lo que se busca no se vería.
            self.act(Act::Unseek, kit);
        }
        let t = self.tab();
        let Some(folder) = t.place.path().map(String::from) else { return };
        let name = route::free(name, is_folder, |n| t.list.find(n).is_some());
        self.tab_mut().want(vec![name.clone()], kit.now);
        self.born = Some(name.clone());
        self.asks.push(Ask::Make { folder, name, is_folder });
    }

    // ---------------------------------------------------------------- el teclado

    /// Se pulsa una tecla. Devuelve si servía para algo: las letras llegan después, en [`Browse::write`].
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, kit: &Kit) -> bool {
        self.awake = kit.now;
        let own = if alt {
            None
        } else {
            match self.focus {
                Focus::Field(field) => self.key_in_field(field, vk, ctrl, shift, kit),
                Focus::Side(at) => self.key_in_side(at, vk, ctrl, kit),
                Focus::List => self.key_in_list(vk, ctrl, shift, kit),
            }
        };
        if let Some(done) = own {
            return done;
        }
        let chord = browse_menu::chord(vk, ctrl, shift, alt);
        let Some(act) = self.keys.iter().find(|k| k.0 == chord).map(|k| k.1.clone()) else { return false };
        // Lo de los archivos, solo si se está en ellos.
        let is_away = match self.focus {
            Focus::List => false,
            Focus::Side(_) => is_of_files(&act),
            Focus::Field(_) => is_of_files(&act) && !is_of_text(&act),
        };
        if !is_away {
            self.act(act, kit);
        }
        true
    }

    /// Ninguna si no es para el campo.
    fn key_in_field(&mut self, field: Field, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> Option<bool> {
        let erase = |alone, with_ctrl| if ctrl { with_ctrl } else { alone };
        match (field, vk) {
            (_, TAB) if ctrl => return None,
            (_, ESC) if self.grip != Grip::None => self.cancel(kit),
            (Field::Address, ESC) => (self.going, self.focus) = (None, Focus::List),
            (Field::Name, ESC) => (self.naming, self.focus) = (None, Focus::List),
            (Field::Seek, ESC) => self.act(Act::Unseek, kit),
            (Field::Address, ENTER) => self.travel(kit),
            (Field::Address, TAB) => self.complete(kit),
            (Field::Address, UP | DOWN) => self.hint(vk == DOWN, kit),
            (Field::Name, ENTER) => _ = self.settle(true, kit),
            (Field::Name, TAB) => self.next_name(!shift, kit),
            (Field::Seek, ENTER | DOWN | TAB) => self.enter_list(kit),
            (_, BACK) => self.edit(kit, |p, t| p.erase(erase(Move::Left, Move::WordLeft), t)),
            (_, DELETE) if shift && !ctrl => self.act(Act::Cut, kit),
            (_, DELETE) => self.edit(kit, |p, t| p.erase(erase(Move::Right, Move::WordRight), t)),
            _ => {
                let m = motion(vk, ctrl)?;
                self.edit(kit, |p, t| p.go(m, shift, t));
            }
        }
        Some(true)
    }

    fn key_in_side(&mut self, at: usize, vk: u16, ctrl: bool, kit: &Kit) -> Option<bool> {
        let all = self.spots();
        let last = all.len() - 1;
        let to = match vk {
            UP => at.saturating_sub(1),
            DOWN => (at + 1).min(last),
            HOME | PAGE_UP => 0,
            END | PAGE_DOWN => last,
            ENTER | SPACE => {
                self.act(all[at.min(last)].act.clone(), kit);
                return Some(true);
            }
            TAB if ctrl => return None,
            TAB | F6 | ESC => {
                self.focus = Focus::List;
                return Some(true);
            }
            _ => return None,
        };
        self.focus = Focus::Side(to.min(last));
        browse_view::reveal_spot(self, to.min(last), kit);
        Some(true)
    }

    fn key_in_list(&mut self, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> Option<bool> {
        let high = self.fit(kit).list.h;
        let step = match vk {
            UP => Step::Up,
            DOWN => Step::Down,
            LEFT => Step::Left,
            RIGHT => Step::Right,
            HOME => Step::Home,
            END => Step::End,
            // Con Ctrl se pasa de pestaña.
            PAGE_UP if !ctrl => Step::PageUp(high),
            PAGE_DOWN if !ctrl => Step::PageDown(high),
            SPACE if self.letters.going(kit.now) && !ctrl => {
                self.letter(" ", kit);
                return Some(true);
            }
            SPACE => {
                self.point(ctrl, shift);
                return Some(true);
            }
            BACK if !ctrl => {
                self.act(Act::Back, kit);
                return Some(true);
            }
            ESC => return Some(self.escape(kit)),
            TAB | F6 if !ctrl => {
                if self.fit(kit).side.w > 0.0 {
                    let place = Act::To(self.tab().place.clone());
                    let at = self.spots().iter().position(|s| s.act == place).unwrap_or(0);
                    self.focus = Focus::Side(at);
                    browse_view::reveal_spot(self, at, kit);
                }
                return Some(true);
            }
            _ => return None,
        };
        let t = self.tab();
        let Some(last) = t.shown.all.len().checked_sub(1).filter(|_| !t.is_stale()) else { return Some(true) };
        let to = match t.pick.focus() {
            Some(from) => t.spread.step(from, step),
            None if step == Step::End => last,
            None => 0,
        };
        let pick = self.choose();
        if ctrl && !shift {
            pick.look(to)
        } else {
            pick.go(to, ctrl, shift)
        }
        self.tab_mut().reveal(to, kit.now, kit.moves);
        Some(true)
    }

    /// Elige al que se ha ido con las flechas o, con Ctrl, le cambia si lo está.
    fn point(&mut self, ctrl: bool, shift: bool) {
        let t = self.tab();
        if let Some(at) = t.pick.focus().filter(|_| !t.is_stale()) {
            let pick = self.choose();
            if ctrl { pick.turn(at) } else { pick.go(at, false, shift) }
        }
    }

    /// Deja lo que haya a medias, de lo más nuevo a lo más viejo.
    fn escape(&mut self, kit: &Kit) -> bool {
        if self.grip != Grip::None {
            self.cancel(kit);
        } else if self.note.is_some() {
            self.note = None;
        } else if !self.tab().filter.is_empty() {
            self.act(Act::Unseek, kit);
        } else {
            return false;
        }
        true
    }
}
