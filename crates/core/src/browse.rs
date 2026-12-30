//! El explorador de archivos: lo que hacen en él el teclado y los menús. Lo del ratón está en
//! [`crate::browse_hand`]. Lo que solo sabe hacer Windows se le encarga a quien lo usa, en
//! [`Browse::asks`].

use crate::album::{Disk, What};
use crate::browse_drag::{Landed, Over};
use crate::browse_hand::{Grip, Taps};
use crate::browse_menu::{self, Act, Field, Menu, Verb};
use crate::browse_prefs::{Known, Prefs, Usual, zoom};
use crate::browse_seek::{Hunt, Late, Search};
use crate::browse_view::{self, Parts};
use crate::browse_work::{No, Renamed, Work};
use crate::deeds::{Deeds, Job};
use crate::folder::{By, Clock, Draft, Group, Item, Kind, Order, Raw, Show};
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
use crate::tab::{Contents, Next, Place, Sight, Tab, Trouble, is_deep};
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
/// Los archivos del inicio: en cuál de sus grupos van. Antes van las carpetas ancladas y las unidades.
const STARS: usize = 2;
const RECENT: usize = 3;
/// Lo que tarda una pestaña en llegar a su sitio, en segundos.
pub(crate) const SLIDE: f32 = 0.2;
/// Como llama Windows a la Papelera.
pub(crate) const BIN: &str = "shell:RecycleBinFolder";

/// Algo de lo que hace falta una imagen.
#[derive(Clone, Copy)]
pub struct Piece<'a> {
    /// La carpeta en la que está. Si no se dice, su nombre es la ruta entera.
    pub folder: Option<&'a str>,
    pub name: &'a str,
    /// La que le toca si no tiene una suya.
    pub what: What,
    pub item: &'a Item,
    pub kind: &'a Kind,
    /// Lo que mide de lado el hueco, en puntos.
    pub side: f32,
}

/// Una imagen, que llena el hueco.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub image: u64,
    /// Lo que ocupa a lo ancho y a lo alto, de 0 a 1, si es una foto. Los iconos llevan su forma.
    pub photo: Option<(f32, f32)>,
    /// La que va encima: la flecha de los accesos directos.
    pub over: Option<u64>,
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
    /// Lo que enseña el explorador de Windows, las carpetas que tiene ancladas y si en su inicio salen los archivos
    /// que se han usado hace poco.
    pub show: Show,
    pub pins: Vec<String>,
    pub recent: bool,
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
    pub disk: Disk,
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
    /// Buscar en las carpetas que hay dentro de una y contar lo que se vaya encontrando, con [`Browse::found`]. Lo que
    /// se estuviera buscando antes ya no hace falta, y puede que ahora nada.
    Search(Option<Search>),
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
    /// Pegar en una carpeta lo que haya, con [`Browse::drop_in`] si son archivos.
    Paste(String),
    /// Un encargo, para [`Browse::ended`]. Los que se pidan antes tienen que empezar antes.
    Do(u64, Job),
    Properties(Vec<String>),
    /// La ventana de Windows con la que se comparten unos archivos, y cómo los llama.
    Share {
        paths: Vec<String>,
        title: String,
    },
    /// El menú de Windows: el de esos archivos o, si no hay ninguno, el de la carpeta.
    More {
        folder: String,
        paths: Vec<String>,
    },
    /// Ver qué ocupa una carpeta.
    Weigh(String),
    /// Quitar unos archivos de la lista de los recientes, o de la de los favoritos, que son de Windows.
    Forget {
        paths: Vec<String>,
        stars: bool,
    },
    Menu(Menu),
    /// Guardar los ajustes.
    Prefs,
    /// Qué carpetas de una empiezan así, para [`Browse::completed`].
    Complete {
        turn: u64,
        folder: String,
        start: String,
    },
    /// El ratón se lleva unos archivos. Si no se pueden mover, a donde lleguen se copian.
    Drag {
        paths: Vec<String>,
        moves: bool,
    },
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
    /// El que lleva en la lista, y el que tiene ahora. De uno de las carpetas de dentro, por dónde se va hasta él.
    pub name: String,
    pub old: String,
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
    pub(crate) tabs: Vec<Tab>,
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
    /// Lo que otro programa, o este mismo, lleva por encima de la ventana.
    pub(crate) over: Option<Over>,
    /// Lo que se acaba de soltar, si hay que preguntar qué se hace con ello.
    pub(crate) landed: Option<Landed>,
    /// Lo que ha girado la rueda con Ctrl sin llegar a un paso.
    pub(crate) turned: f32,
    /// El último número que se ha dado.
    last: u64,
    pub(crate) drives: Vec<Drive>,
    /// Lo que se ha cortado, en mayúsculas, y si hay algo que pegar.
    cut: HashSet<String>,
    pastes: bool,
    /// Lo que se le ha encargado a Windows, y lo que se puede deshacer.
    pub(crate) works: Vec<Work>,
    pub(crate) deeds: Deeds,
    pub(crate) side_roll: Roll,
    /// Las carpetas que Windows llama de otra manera, por su ruta en mayúsculas.
    names: HashMap<String, String>,
    pub(crate) note: Option<Note>,
    /// Lo que se acaba de crear: en cuanto esté, se le cambia el nombre.
    pub(crate) born: Option<String>,
    /// Los nombres que se han cambiado y aún no se han vuelto a leer.
    pub(crate) renamed: Vec<Renamed>,
    /// Lo que se está buscando en las carpetas de dentro.
    pub(crate) hunt: Option<Hunt>,
    /// Lo que se ha leído mientras el ratón tenía algo cogido o llevaba algo, y lo demás que ha pasado.
    pub(crate) held: Option<(u64, Result<Contents, Trouble>)>,
    pub(crate) late: Vec<Late>,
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

/// Se ha podido leer entero.
fn is_whole(name: &str) -> bool {
    !name.contains(char::REPLACEMENT_CHARACTER)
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
            over: None,
            landed: None,
            turned: 0.0,
            last: 0,
            drives: vec![],
            cut: HashSet::new(),
            pastes: false,
            works: vec![],
            deeds: Deeds::default(),
            side_roll: Roll::default(),
            names: HashMap::new(),
            note: None,
            born: None,
            renamed: vec![],
            hunt: None,
            held: None,
            late: vec![],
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

    pub(crate) fn number(&mut self) -> u64 {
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
        self.cut = cut.iter().map(|p| route::key(p)).collect();
        self.pastes = pastes;
    }

    /// Unos ajustes nuevos: los que ha dejado otra ventana.
    pub fn adjust(&mut self, prefs: Prefs, kit: &Kit) {
        self.let_go(kit);
        self.prefs = prefs.tidy();
        self.arrange(kit);
    }

    /// Dice algo durante un rato, con algo que se puede hacer.
    pub fn tell(&mut self, text: String, act: Option<(&'static str, Act)>, now: f64) {
        self.note = Some(Note { text, act, until: now + NOTE });
    }

    /// Lo que se está diciendo, si se dice algo.
    pub fn told(&self) -> Option<&str> {
        self.note.as_ref().map(|n| n.text.as_str())
    }

    /// Va a dejar de estar ahí: está cortado, o ya se lo están llevando.
    pub fn is_cut(&self, i: usize) -> bool {
        let is_any = !self.cut.is_empty() || !self.works.is_empty();
        is_any && self.path(i).is_some_and(|p| self.cut.contains(&route::key(&p)) || self.is_going(&p))
    }

    // ---------------------------------------------------------------- cómo se llama cada sitio

    pub fn called(&self, place: &Place) -> String {
        let Some(path) = place.path() else { return self.say("Inicio", "Home").into() };
        let usual = self.here.usual.iter().find(|u| route::is_same(&u.path, path)).map(|u| &u.name);
        let drive = || self.drives.iter().find(|d| route::is_same(&d.path, path)).map(|d| &d.name);
        let name = usual.or_else(drive).or_else(|| self.names.get(&route::key(path)));
        name.map_or_else(|| route::name(path).into(), String::clone)
    }

    pub fn title(&self) -> String {
        format!("{} - {}", self.called(&self.tab().place), self.say("Explorador de archivos", "File Explorer"))
    }

    /// Ese de la lista se sigue llamando así.
    fn is_as_read(&self, name: &str) -> bool {
        !self.renamed.iter().any(|r| r.tab == self.tab().id && r.old == name)
    }

    /// El nombre que se le acaba de poner a uno, mientras no se vuelva a leer.
    fn new_name(&self, i: usize) -> Option<&str> {
        let t = self.tab();
        self.renamed.iter().find(|r| r.tab == t.id && r.old == t.name(i)).map(|r| r.new.as_str())
    }

    /// El que se lee de uno.
    pub(crate) fn label(&self, i: usize) -> &str {
        let (n, show, list) = (self.tab().shown.all[i], self.show(), &self.tab().list);
        match self.new_name(i) {
            Some(new) => {
                let new = route::last(new);
                if list.hides(n, show) { &new[..route::stem(new)] } else { new }
            }
            None => list.label(n, show),
        }
    }

    pub(crate) fn path(&self, i: usize) -> Option<String> {
        let folder = self.tab().source().path();
        let new = self.new_name(i).and_then(|new| Some(route::join(folder?, new)));
        new.or_else(|| self.tab().path(i))
    }

    /// Las rutas de lo elegido.
    fn picked(&self) -> Vec<String> {
        self.tab().pick.all().filter_map(|i| self.path(i)).collect()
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
            windows("delete", "Papelera", "Recycle Bin", BIN),
        ]);
        [first, second].iter().for_each(|i| all[*i].line = true);
        all
    }

    /// Si en el inicio salen los archivos que se han usado hace poco.
    pub fn has_recent(&self) -> bool {
        self.prefs.has_recent(self.here.recent)
    }

    /// Lo que hay en el inicio: las carpetas ancladas, las unidades, los archivos favoritos y, si salen, los que se han
    /// usado hace poco. Los archivos llevan como nombre su ruta. `folder` es cómo se llama el tipo de las carpetas.
    pub fn home(
        &self,
        stars: &[Raw],
        recent: &[Raw],
        folder: &str,
        named: impl Fn(&str) -> (String, bool),
    ) -> Contents {
        let recent = if self.has_recent() { recent } else { &[] };
        let mut d = Draft::new(folder);
        let pins = self.prefs.pins(&self.here.pins);
        let mut add = |name: &str, r| d.add(Raw { given: Some(name), ..r });
        let at = |path| Raw { name: path, folder: true, ..Raw::default() };
        pins.iter().for_each(|path| add(&self.called(&Place::Folder(path.clone())), at(path)));
        self.drives.iter().for_each(|own| add(&own.name, at(&own.path)));
        stars.iter().chain(recent).for_each(|r| add(route::name(r.name), *r));
        // Salen todos los grupos, aunque no tengan nada: por el puesto se sabe cuál es cada uno.
        let mut from = 0;
        let mut part = |es, en, many| {
            from += many;
            Group { title: self.say(es, en).into(), from: from - many }
        };
        let parts = vec![
            part("Ancladas", "Pinned", pins.len()),
            part("Unidades", "Drives", self.drives.len()),
            part("Favoritos", "Favorites", stars.len()),
            part("Recientes", "Recent", recent.len()),
        ];
        Contents { list: d.as_is(named), parts, given: vec![] }
    }

    /// Todo lo elegido son archivos favoritos, en el inicio.
    pub(crate) fn has_stars(&self) -> bool {
        self.is_all_of(STARS)
    }

    /// Todo lo elegido está en ese grupo del inicio.
    fn is_all_of(&self, part: usize) -> bool {
        let t = self.tab();
        t.pick.all().all(|i| t.part(i) == Some(part))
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
    fn turn_to(&mut self, i: usize, kit: &Kit) {
        if i != self.at && i < self.tabs.len() {
            self.at = i;
            self.begin(kit);
        }
    }

    /// Se está en otro sitio: hay que leerlo, y las teclas son para su lista.
    fn begin(&mut self, kit: &Kit) {
        (self.focus, self.born) = (Focus::List, None);
        self.tab_mut().wait(kit.now);
        self.load(false);
        self.sync(kit);
        self.hunt(false, kit);
    }

    /// Abre un sitio que piden desde fuera, con esos elegidos. Si ya hay una pestaña en él, la enseña.
    pub fn open(&mut self, place: Place, names: Vec<String>, kit: &Kit) {
        self.leave(kit);
        self.let_go(kit);
        match self.tabs.iter().position(|t| t.place.is(&place)) {
            Some(i) => self.turn_to(i, kit),
            None => {
                self.add(self.tabs.len(), place, kit.now);
                self.turn_to(self.tabs.len() - 1, kit);
            }
        }
        if !names.is_empty() {
            self.want(names, kit);
        }
    }

    /// Elige estos en cuanto estén.
    fn want(&mut self, names: Vec<String>, kit: &Kit) {
        if !self.tab().sought().is_empty() {
            // Con lo que se busca puede que no se vieran.
            self.act(Act::Unseek, kit);
        }
        self.tab_mut().want(names, kit.now);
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
            None => self.begin(kit),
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
    pub(crate) fn load(&mut self, fresh: bool) {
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
        let form = self.prefs.form(&place, &self.here.usual);
        if self.tab_mut().go(place, form, kit.now) {
            self.begin(kit);
        } else if self.tab().trouble.is_some() {
            self.load(true);
        }
    }

    fn back(&mut self, on: bool, times: usize, kit: &Kit) {
        let (prefs, usual) = (&self.prefs, &self.here.usual);
        let t = &mut self.tabs[self.at];
        let went = (0..times).filter(|_| t.back(on, |p| prefs.form(p, usual), kit.now)).count();
        if went > 0 {
            self.begin(kit);
        }
    }

    /// Mientras se eligen o se llevan con el ratón, los de la lista no se mueven de su sitio.
    pub(crate) fn is_held(&self) -> bool {
        self.grip.holds_list() || self.over.is_some() && !self.tab().is_stale()
    }

    /// Lo que se ha leído, o por qué no se ha podido.
    pub fn read(&mut self, turn: u64, got: Result<Contents, Trouble>, kit: &Kit) {
        let Some(i) = self.tabs.iter().position(|t| t.turn == turn) else { return };
        if i == self.at && self.is_held() {
            return self.held = Some((turn, got));
        }
        if let Ok(got) = &got {
            self.names.extend(got.given.iter().map(|(path, name)| (route::key(path), name.clone())));
        }
        let sight = self.sight(kit);
        let t = &mut self.tabs[i];
        // Los nombres nuevos ya están en lo que se ha leído, salvo los que Windows aún esté poniendo.
        let has = |name: &str| got.as_ref().is_ok_and(|c| c.list.find(name).is_some_and(|n| c.list.name(n) == name));
        let is_same = !t.is_stale();
        let named = self.naming.as_mut().filter(|n| i == self.at && !has(&n.name));
        let follows = named.and_then(|n| {
            let r = self.renamed.iter().find(|r| r.tab == t.id && r.old == n.name && has(&r.new))?;
            n.name.clone_from(&r.new);
            Some(r.new.clone())
        });
        let is_there = |r: &Renamed| r.work.is_some() && (is_deep(&r.old) || has(&r.old));
        self.renamed.retain(|r| r.tab != t.id || is_same && is_there(r));
        if let Some(new) = follows {
            t.expect(vec![new]);
        }
        let next = t.read(got, &sight, kit.now);
        let is_there = next == Next::Nothing;
        match next {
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
            }
        }
        if i == self.at {
            if !is_there {
                self.load(false);
            }
            self.arrived(kit);
        }
    }

    /// La lista que se ve es otra.
    pub(crate) fn arrived(&mut self, kit: &Kit) {
        self.sync(kit);
        let is_stale = self.tab().is_stale();
        if is_stale {
            // La que se veía ya no está, y se va a otra: lo que se fuera a nombrar era de aquella.
            self.born = None;
        }
        if self.naming.as_ref().is_some_and(|n| is_stale || self.find(&n.name).is_none()) {
            (self.naming, self.focus) = (None, Focus::List);
        }
        // Si mientras tanto se ha ido a escribir a otra parte, no se le quita de allí.
        if let Some(name) = self.born.take().filter(|_| self.focus == Focus::List) {
            if self.find(&name).is_some_and(|i| self.tab().pick.has(i)) {
                self.rename(kit);
            } else {
                self.born = Some(name);
            }
        }
        self.hunt(false, kit);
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
        self.could(a, !self.tab().is_stale())
    }

    /// Si se enseña como algo que se puede hacer. Mientras sigue a la vista la carpeta de antes, como estaba: así los
    /// botones no parpadean al ir de una a otra.
    pub fn seems(&self, a: &Act, now: f64) -> bool {
        self.could(a, !self.tab().is_blank(now))
    }

    fn could(&self, a: &Act, is_ready: bool) -> bool {
        use Act::*;
        let t = self.tab();
        let is_folder = t.source().path().is_some();
        let inside = is_folder && is_ready && t.trouble.is_none();
        let many = if is_ready { t.pick.many() } else { 0 };
        let one = || t.pick.all().next().filter(|_| many == 1).map(|i| t.list.is_folder(t.shown.all[i]));
        match a {
            Back => t.can(false),
            Forth => t.can(true),
            Up => t.place.path().is_some(),
            Reopen => !self.closed.is_empty(),
            CloseOthers(_) => self.tabs.len() > 1,
            CloseAfter(id) => self.tabs.last().is_some_and(|t| t.id != *id),
            Open | OpenBeside | OpenApart | CopyPaths => many > 0,
            // Una unidad entera no se copia de aquí a otro sitio. Solo las hay en el inicio, con toda su ruta.
            Copy => many > 0 && (is_folder || !t.pick.all().any(|i| route::is_root(t.name(i)))),
            Cut | Rename | Bin | Erase => inside && many > 0,
            Folder | Text => inside,
            Paste => inside && self.pastes,
            PasteIn => self.pastes && one() == Some(true),
            Undo | Redo => self.deeds.has(*a == Redo),
            Properties(None) => many > 0 || inside,
            OpenWith => one() == Some(false),
            Share => many > 0 && !t.pick.all().any(|i| t.list.is_folder(t.shown.all[i])),
            Forget => many > 0 && (self.is_all_of(STARS) || self.is_all_of(RECENT)),
            // En el inicio cada cosa es de un sitio: el de Windows sale para una sola.
            More => inside || many == 1,
            Console(None) | Weigh(None) => inside,
            All | Unpick | Invert => is_ready,
            View(_) | Zoom(_) | Sort(_) | Rising(_) | Group(_) | Same => inside,
            Column(_) => is_folder,
            Land(Some(moves)) => self.landed.as_ref().is_some_and(|l| l.can(*moves)),
            _ => true,
        }
    }

    pub fn act(&mut self, a: Act, kit: &Kit) {
        self.awake = kit.now;
        if !matches!(a, Act::Land(_)) {
            self.forget();
        }
        match (self.focus, &a) {
            (Focus::Field(_), a) if is_of_text(a) => return self.act_on_text(a, kit),
            // Lo que se acaba de pedir se puede deshacer aunque no haya acabado.
            _ if !self.can(&a) && !(a == Act::Undo && self.deeds.is_soon(kit.now)) => return,
            (_, Act::Hint(_)) | (Focus::Field(Field::Address), Act::Address) => {}
            // En el de buscar se sigue escribiendo, salvo que se abra un menú.
            (Focus::Field(Field::Name | Field::Address), _) | (_, Act::Menu(_)) => self.leave(kit),
            _ => {}
        }
        self.let_go(kit);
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
                    self.at = i + 1;
                    self.begin(kit);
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
            Act::Again => self.again(),
            Act::To(place) => self.go(place, kit),
            Act::Show(path) => {
                if let Some(folder) = route::parent(&path) {
                    self.go(Place::Folder(folder.into()), kit);
                    self.want(vec![route::name(&path).into()], kit);
                }
            }
            Act::Beside(place) => self.beside(std::iter::once(place), kit.now),
            Act::Apart(place) => self.asks.push(Ask::Window(place)),
            Act::Open => self.open_picked(How::Here, kit),
            Act::OpenBeside => self.open_picked(How::Beside, kit),
            Act::OpenApart => self.open_picked(How::Apart, kit),
            Act::Address => self.write_address(kit),
            Act::Seek => {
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
            Act::CopyPaths => self.asks.push(Ask::Text(quoted(&self.picked()))),
            Act::Rename => self.rename(kit),
            Act::Bin | Act::Erase => self.toss(a == Act::Erase, kit),
            Act::Undo | Act::Redo => self.deeds.ask(a == Act::Redo),
            Act::Properties(Some(path)) => self.asks.push(Ask::Properties(vec![path])),
            Act::Properties(None) if self.tab().pick.many() == 0 => {
                self.asks.extend(folder().map(|f| Ask::Properties(vec![f])));
            }
            Act::Properties(None) => self.with_picked(Ask::Properties, kit),
            Act::Share => {
                let many = self.say("archivos", "files");
                let title = |paths: &[String]| match paths {
                    [one] => route::name(one).into(),
                    _ => format!("{} {many}", paths.len()),
                };
                self.with_picked(|paths| Ask::Share { title: title(&paths), paths }, kit);
            }
            Act::OpenWith => {
                if let Some([path]) = self.usable(kit.now).as_deref() {
                    self.asks.push(Ask::OpenWith(path.clone()));
                }
            }
            Act::More => {
                let paths = if self.tab().pick.many() > 0 { self.usable(kit.now) } else { Some(vec![]) };
                let own = |p: &String| route::parent(p).unwrap_or(p).to_string();
                self.asks.extend(paths.and_then(|paths| {
                    let folder = folder().or_else(|| paths.first().map(own))?;
                    Some(Ask::More { folder, paths })
                }));
            }
            Act::Console(path) => {
                self.asks.extend(path.or_else(folder).map(|folder| Ask::Console { kind: None, folder }));
            }
            Act::Weigh(path) => self.asks.extend(path.or_else(folder).map(Ask::Weigh)),
            Act::Forget => {
                let stars = self.has_stars();
                self.with_picked(|paths| Ask::Forget { paths, stars }, kit);
            }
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
            Act::Recent => {
                self.prefs.turn_recent(self.here.recent);
                self.asks.push(Ask::Prefs);
                if here == Place::Home {
                    self.load(false);
                }
            }
            Act::Side => {
                self.prefs.side ^= true;
                self.asks.push(Ask::Prefs);
            }
            Act::Full => self.asks.push(Ask::Full),

            Act::Menu(m) => self.asks.push(Ask::Menu(m)),
            Act::Hush => self.note = None,
            Act::Land(how) => self.settle_landed(how, kit),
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

    /// Hace lo que se ha elegido en el menú de Windows de [`Ask::More`]. Si ya no es lo que hay elegido, nada.
    pub fn chosen(&mut self, v: Verb, folder: &str, paths: &[String], kit: &Kit) {
        let is_same = match paths {
            [] => self.tab().place.path().is_some_and(|own| route::is_same(own, folder)),
            _ => self.picked() == paths,
        };
        if is_same {
            self.act(v.act(!paths.is_empty()), kit);
        }
    }

    /// Lo elegido, para cambiarlo a mano. Lo que se fuera a elegir solo ya no hace falta.
    pub(crate) fn choose(&mut self) -> &mut Pick {
        self.born = None;
        self.tab_mut().choose()
    }

    /// Windows no entiende tal cual el nombre de ese: lo que se pidiera se le haría a otro archivo.
    pub(crate) fn is_odd(&self, i: usize) -> bool {
        let t = self.tab();
        t.list.at(t.shown.all[i]).odd && self.is_as_read(t.name(i))
    }

    /// Si es de esos, lo dice.
    pub(crate) fn refuses(&mut self, i: usize, now: f64) -> bool {
        if !self.is_odd(i) {
            return false;
        }
        let name = route::last(self.tab().name(i));
        let text = match (is_whole(name), self.here.spanish) {
            (true, true) => format!("Windows no admite el nombre de «{name}». Cámbiaselo para poder usarlo"),
            (true, false) => format!("Windows does not accept the name “{name}”. Rename it to use it"),
            (false, true) => format!("Windows no admite el nombre de «{name}», y no se puede hacer nada con él"),
            (false, false) => format!("Windows does not accept the name “{name}”, so nothing can be done with it"),
        };
        self.tell(text, None, now);
        true
    }

    /// Las rutas de lo elegido, o ninguna si hay algún nombre de esos.
    pub(crate) fn usable(&mut self, now: f64) -> Option<Vec<String>> {
        let odd = self.tab().pick.all().find(|i| self.is_odd(*i));
        if odd.is_some_and(|i| self.refuses(i, now)) {
            return None;
        }
        Some(self.picked())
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
        let is_folder = |i| t.list.is_folder(t.shown.all[i]) && !route::is_object(t.name(i));
        let (folders, files): (Vec<_>, Vec<_>) = paths.into_iter().zip(t.pick.all().map(is_folder)).partition(|p| p.1);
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
        self.hunt(false, kit);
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
        if let Some(r) = browse_view::name_spot(self, &p) {
            // Aunque cambie de sitio, se ve lo que se escribe.
            self.tab_mut().roll.reveal(r.y, r.bottom(), kit.now, false);
        }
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

    /// Corre la lista o el panel de al lado.
    pub fn slides(&self) -> bool {
        self.tab().roll.slides() || self.side_roll.slides()
    }

    /// Lo que se mueve en un cuadro. Devuelve si aún queda.
    pub fn step(&mut self, kit: &Kit) -> bool {
        self.go_back(kit.now);
        self.set_off(kit.now);
        self.spring(kit);
        let p = self.fit(kit);
        let mut goes_on = self.stretch(&p, kit) | self.drift(&p, kit);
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
        let undo = self.deeds.due().filter(|t| *t > now);
        let note = self.note.as_ref().map(|n| n.until);
        let all = [blink, self.tab().due(now), self.due_hunt(), note, undo, self.due_over(now)];
        all.into_iter().flatten().min_by(f64::total_cmp)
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
            self.hunt(true, kit);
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
    }

    /// Pone la que está marcada, o la primera, y ofrece las que tenga dentro.
    fn complete(&mut self, kit: &Kit) {
        self.fit(kit);
        let Some(g) = &mut self.going else { return };
        if let Some(path) = g.hints.get(g.mark.unwrap_or(0)) {
            let text = route::join(path, "");
            load(&mut g.pad, &text, false, kit.field);
            self.guess();
        }
    }

    /// Va a donde dice lo escrito.
    fn travel(&mut self, kit: &Kit) {
        let Some(g) = self.going.take() else { return };
        self.focus = Focus::List;
        self.let_go(kit);
        let here = self.tab().place.path().map(String::from);
        match route::typed(&said(&g.pad), here.as_deref(), self.here.var) {
            Some(Typed::Path(path)) if here.as_ref().is_some_and(|h| route::is_same(h, &path)) => self.again(),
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
        // Los raros se pueden cambiar, salvo si no se han podido leer enteros.
        if !is_whole(self.tab().name(i)) && self.refuses(i, kit.now) {
            return;
        }
        self.choose();
        let t = self.tab();
        let (n, old) = (t.shown.all[i], self.new_name(i).unwrap_or(t.name(i)));
        let name = route::last(old);
        // Si no se le ve la extensión, se queda la que tiene.
        let own = if t.list.hides(n, show) { route::stem(name) } else { name.len() };
        let (text, tail) = name.split_at(own);
        let picked = if t.list.is_folder(n) { text.len() } else { route::stem(text) };
        let mut pad = blank();
        pad.load(Text::new(text.into()));
        pad.pick(0..picked, kit.field);
        self.naming = Some(Naming { name: t.name(i).into(), old: old.into(), pad, tail: tail.into() });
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
        let (old, new) = (route::last(&n.old), format!("{}{}", route::tidy(&own), n.tail));
        if route::tidy(&own).is_empty() || new == old || format!("{own}{}", n.tail) == old {
            return true;
        }
        let to = route::beside(&n.old, &new);
        let is_taken = self.is_taken(&to, &n.name);
        let why = match (route::wrong(&new), self.here.spanish) {
            (Some(Wrong::Taken), true) => Some(format!("Windows se reserva el nombre «{new}»")),
            (Some(Wrong::Taken), false) => Some(format!("Windows keeps the name “{new}” for itself")),
            (Some(_), _) => Some(self.why_not(No::Long, &new)),
            (None, _) => is_taken.then(|| self.why_not(No::There, &new)),
        };
        if let Some(why) = why {
            self.tell(why, None, kit.now);
            if stays {
                (self.naming, self.focus) = (Some(n), Focus::Field(Field::Name));
            }
            return !stays;
        }
        let Some(folder) = t.place.path() else { return true };
        let (tab, step) = (t.id, (route::join(folder, &n.old), route::join(folder, &to)));
        self.renamed.retain(|r| r.tab != tab || r.old != n.name);
        self.tab_mut().want(vec![to.clone()], kit.now);
        let work = self.start(Job::Put(vec![step]), kit.now);
        self.renamed.push(Renamed { tab, old: n.name, new: to, work });
        true
    }

    /// Si ya hay otro con ese nombre. `own` es el que lleva en la lista el que se quiere llamar así.
    fn is_taken(&self, new: &str, own: &str) -> bool {
        let t = self.tab();
        let mut changed = self.renamed.iter().filter(|r| r.tab == t.id && r.old != own);
        let is_there = t.list.find(new).map(|n| t.list.name(n)).is_some_and(|n| n != own && self.is_as_read(n));
        is_there || changed.any(|r| route::is_same(&r.new, new))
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
        let t = self.tab();
        let Some(folder) = t.place.path().map(String::from) else { return };
        let is_taken = |n: &str| self.is_taken(n, "") || self.is_coming(&route::join(&folder, n));
        let name = route::free(name, is_folder, is_taken);
        self.focus = Focus::List;
        self.want(vec![name.clone()], kit);
        let path = route::join(&folder, &name);
        self.born = Some(name);
        self.start(Job::Make { path, is_folder }, kit.now);
    }

    // ---------------------------------------------------------------- el teclado

    /// Se pulsa una tecla. Las letras llegan después, en [`Browse::write`].
    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, kit: &Kit) {
        self.forget();
        let is_own = !alt
            && match self.focus {
                Focus::Field(field) => self.key_in_field(field, vk, ctrl, shift, kit),
                Focus::Side(at) => self.key_in_side(at, vk, ctrl, shift, kit),
                Focus::List => self.key_in_list(vk, ctrl, shift, kit),
            };
        if is_own {
            return;
        }
        let chord = browse_menu::chord(vk, ctrl, shift, alt);
        let Some(act) = self.keys.iter().find(|k| k.0 == chord).map(|k| k.1.clone()) else { return };
        // Lo de los archivos, solo si se está en ellos.
        let is_away = match self.focus {
            Focus::List => false,
            Focus::Side(_) => is_of_files(&act),
            Focus::Field(_) => is_of_files(&act) && !is_of_text(&act),
        };
        if !is_away {
            self.act(act, kit);
        }
    }

    /// Falso si no es para el campo.
    fn key_in_field(&mut self, field: Field, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> bool {
        let erase = |alone, with_ctrl| if ctrl { with_ctrl } else { alone };
        match (field, vk) {
            (_, TAB) if ctrl => return false,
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
                let Some(m) = motion(vk, ctrl) else { return false };
                self.edit(kit, |p, t| p.go(m, shift, t));
            }
        }
        true
    }

    fn key_in_side(&mut self, at: usize, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> bool {
        let all = self.spots();
        let last = all.len() - 1;
        let to = match vk {
            UP => at.saturating_sub(1),
            DOWN => (at + 1).min(last),
            HOME | PAGE_UP => 0,
            END | PAGE_DOWN => last,
            ENTER | SPACE => {
                // Como en la lista: con Ctrl, en otra pestaña; con Mayús, en otra ventana.
                let act = match all[at.min(last)].act.clone() {
                    Act::To(place) if vk == ENTER && ctrl => Act::Beside(place),
                    Act::To(place) if vk == ENTER && shift => Act::Apart(place),
                    act => act,
                };
                self.act(act, kit);
                return true;
            }
            TAB if ctrl => return false,
            TAB | F6 | ESC => {
                self.focus = Focus::List;
                return true;
            }
            _ => return false,
        };
        self.focus = Focus::Side(to.min(last));
        browse_view::reveal_spot(self, to.min(last), kit);
        true
    }

    fn key_in_list(&mut self, vk: u16, ctrl: bool, shift: bool, kit: &Kit) -> bool {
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
                return true;
            }
            SPACE => {
                self.point(ctrl, shift);
                return true;
            }
            BACK if !ctrl => {
                self.act(Act::Back, kit);
                return true;
            }
            ESC => {
                self.escape(kit);
                return true;
            }
            TAB | F6 if !ctrl => {
                if self.fit(kit).side.w > 0.0 {
                    let place = Act::To(self.tab().place.clone());
                    let at = self.spots().iter().position(|s| s.act == place).unwrap_or(0);
                    self.focus = Focus::Side(at);
                    browse_view::reveal_spot(self, at, kit);
                }
                return true;
            }
            _ => return false,
        };
        let t = self.tab();
        let Some(last) = t.shown.all.len().checked_sub(1).filter(|_| !t.is_stale()) else { return true };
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
        true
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
    fn escape(&mut self, kit: &Kit) {
        if self.grip != Grip::None {
            self.cancel(kit);
        } else if self.note.is_some() {
            self.note = None;
        } else if !self.tab().filter.is_empty() {
            self.act(Act::Unseek, kit);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::browse_prefs::tests::known;
    use crate::command::Command;
    use crate::deeds::Outcome;
    use crate::drag::{Held, Load};
    use crate::folder::tests::{clock, file, key, named};
    use crate::folder::{HIDDEN, SYSTEM, Wanted};
    use crate::keys;
    use crate::menu::Does;
    use crate::notes_view::tests::inside;
    use crate::page::tests::Eights;
    use crate::panels::tests::{Mono, look};
    use crate::tab::{self, Sought, Stage, View};
    use crate::text::tests::Dice;
    use crate::ui::Scene;
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    /// Algo que hay en un disco.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Thing {
        pub is_folder: bool,
        pub bits: u32,
        pub size: u64,
        pub changed: i64,
        /// Windows no entiende su nombre tal cual.
        pub odd: bool,
    }

    /// Nadie tiene imágenes: de cada cosa sale su símbolo.
    pub struct Bare;

    impl Art for Bare {
        fn of(&self, _: &Piece) -> Option<Picture> {
            None
        }
    }

    pub fn date(at: i64, day: bool) -> String {
        let t = (clock().local)(at);
        let hour = format!("{}:{:02}", t.hour, t.minute);
        if day { format!("{}/{}/{} {hour}", t.day, t.month, t.year) } else { hour }
    }

    pub fn at(path: &str) -> Place {
        if path.is_empty() { Place::Home } else { Place::Folder(path.into()) }
    }

    pub fn here() -> Here {
        Here {
            spanish: true,
            group: Some('.'),
            double: 0.5,
            blink: Some(0.5),
            show: Show { hidden: false, guarded: false, exts: true },
            pins: vec![r"C:\Users\yo\Downloads".into(), r"C:\Users\yo\Documents".into()],
            recent: true,
            usual: known(),
            cloud: Some(r"C:\Users\yo\OneDrive".into()),
            var: |name| (name == "USERPROFILE").then(|| r"C:\Users\yo".into()),
        }
    }

    /// El explorador con un equipo de mentira alrededor.
    pub struct Desk {
        pub b: Browse,
        pub now: f64,
        pub room: (f32, f32),
        pub scale: f32,
        pub moves: bool,
        pub look: &'static Look,
        pub art: &'static dyn Art,
        /// Lo que hay en los discos, por su ruta, y lo que no se deja leer.
        pub files: BTreeMap<String, Thing>,
        pub broken: BTreeMap<String, Trouble>,
        pub stars: Vec<String>,
        pub recent: Vec<String>,
        /// Las carpetas tardan en leerse: hay que llamar a [`Desk::arrive`].
        pub slow: bool,
        /// Lo que se encarga no se hace hasta llamar a [`Desk::finish`].
        pub frozen: bool,
        pending: VecDeque<(u64, Job)>,
        /// Lo próximo que se encargue no se podrá hacer.
        pub refuses: bool,
        /// Lo siguiente se para cuando ya se ha hecho algo.
        pub stops: bool,
        /// Los archivos que hay copiados, y si se han cortado.
        pub clip: Option<(Vec<String>, bool)>,
        /// Lo que da otro programa sin que sean archivos: al soltarlo o, si no hay ninguno copiado, al pegarlo.
        pub loose: Vec<String>,
        /// El encargo que se lleva los cortados.
        cut: Option<u64>,
        /// Lo que ha ido a la Papelera.
        binned: usize,
        /// Lo último que se ha pedido leer, y si aún no se ha contado.
        pub watched: Option<(u64, Place)>,
        is_reading: bool,
        reads: Vec<String>,
        /// Lo que se ha pedido buscar en las carpetas de dentro, y lo que aún se busca.
        hunts: Vec<Option<Search>>,
        pub hunted: Option<Search>,
        done: Vec<Ask>,
        /// Lo que se ha pedido hacer con algo que no está, sin contar lo que ya no está donde estaba.
        pub lost: Vec<Ask>,
        gone: BTreeSet<String>,
        /// Lo que ha quitado otro, y a dónde ha ido después la carpeta en la que estaba.
        vanished: BTreeSet<String>,
    }

    impl Desk {
        /// En el inicio.
        pub fn home() -> Self {
            Self::with(Prefs::default(), &[], &[])
        }

        /// En una carpeta con eso dentro. Lo que acaba en «/» son carpetas.
        pub fn new(path: &str, names: &str) -> Self {
            Self::with(Prefs::default(), &[(path, names)], &[path])
        }

        pub fn with(prefs: Prefs, files: &[(&str, &str)], places: &[&str]) -> Self {
            let places = places.iter().map(|p| at(p)).collect();
            let mut d = Self {
                b: Browse::new(prefs, here(), places, 0.0),
                now: 0.0,
                room: (1000.0, 640.0),
                scale: 1.0,
                moves: false,
                look: Box::leak(Box::new(look())),
                art: &Bare,
                files: BTreeMap::new(),
                broken: BTreeMap::new(),
                stars: vec![],
                recent: vec![],
                slow: false,
                frozen: false,
                pending: VecDeque::new(),
                refuses: false,
                stops: false,
                clip: None,
                loose: vec![],
                cut: None,
                binned: 0,
                watched: None,
                is_reading: false,
                reads: vec![],
                hunts: vec![],
                hunted: None,
                done: vec![],
                lost: vec![],
                gone: BTreeSet::new(),
                vanished: BTreeSet::new(),
            };
            d.add(r"C:\Users\yo", "Downloads/ Documents/ Pictures/ Videos/ OneDrive/");
            d.add(r"D:\", "");
            files.iter().for_each(|(path, names)| d.add(path, names));
            let drive = |path: &str, name: &str, used: u64| Drive {
                path: path.into(),
                name: name.into(),
                disk: if path.starts_with('C') { Disk::Windows } else { Disk::Fixed },
                used: used << 30,
                total: 100 << 30,
            };
            d.b.set_drives(vec![drive(r"C:\", "Windows (C:)", 60), drive(r"D:\", "Datos (D:)", 95)]);
            d.b.front = true;
            d.serve();
            d
        }

        pub fn put(&mut self, path: &str, thing: Thing) {
            if let Some(up) = route::parent(path).filter(|up| self.get(up).is_none()) {
                self.put(up, Thing { is_folder: true, ..Thing::default() });
            }
            self.files.insert(path.into(), thing);
        }

        pub fn add(&mut self, folder: &str, names: &str) {
            if self.get(folder).is_none() {
                self.put(folder, Thing { is_folder: true, ..Thing::default() });
            }
            for name in names.split_whitespace() {
                let (name, is_folder) = name.strip_suffix('/').map_or((name, false), |n| (n, true));
                self.put(&route::join(folder, name), Thing { is_folder, ..Thing::default() });
            }
        }

        pub fn get(&self, path: &str) -> Option<Thing> {
            self.files.iter().find(|f| route::is_same(f.0, path)).map(|f| *f.1)
        }

        /// Quita algo y lo que tenga dentro. Devuelve lo que era.
        pub fn take(&mut self, path: &str) -> Vec<(String, Thing)> {
            self.files.extract_if(.., |p, _| route::is_in(p, path) || route::is_same(p, path)).collect()
        }

        /// Lo borra. Puede que en la lista aún se vea.
        pub fn drop(&mut self, path: &str) {
            let gone = self.take(path);
            self.vanished.extend(gone.iter().map(|f| f.0.clone()));
            self.gone.extend(gone.into_iter().map(|f| f.0));
        }

        fn list_of(&self, place: &Place) -> Result<Contents, Trouble> {
            let Some(path) = place.path() else {
                let [stars, recent] =
                    [&self.stars, &self.recent].map(|l| l.iter().map(|p| file(p)).collect::<Vec<_>>());
                return Ok(self.b.home(&stars, &recent, "Carpeta de archivos", named));
            };
            if let Some(why) = self.broken.iter().find(|b| route::is_same(b.0, path)) {
                return Err(why.1.clone());
            }
            if !self.get(path).ok_or(Trouble::Missing)?.is_folder {
                return Err(Trouble::File);
            }
            let mut d = Draft::new("Carpeta de archivos");
            for (p, t) in &self.files {
                if route::parent(p).is_some_and(|up| route::is_same(up, path)) {
                    let Thing { is_folder: folder, bits, size, changed, odd } = *t;
                    d.add(Raw { odd, folder, bits, size, changed, made: changed, ..file(route::name(p)) });
                }
            }
            Ok(d.finish(named, key).into())
        }

        pub fn kit(&self) -> Kit<'static> {
            let Self { look, art, room, scale, now, moves, .. } = *self;
            let (field, measure, date) = (&Eights, &Mono, &date);
            Kit { field, measure, look, art, clock: clock(), date, scale, room, now, moves }
        }

        pub fn step(&mut self) -> bool {
            self.b.step(&self.kit())
        }

        /// Hace lo que se le haya encargado a Windows.
        pub fn serve(&mut self) {
            self.step();
            while !self.b.asks.is_empty() {
                std::mem::take(&mut self.b.asks).into_iter().for_each(|a| self.do_ask(a));
                self.step();
            }
        }

        fn do_ask(&mut self, a: Ask) {
            let on = match &a {
                Ask::Open(all) | Ask::More { paths: all, .. } => all.clone(),
                Ask::Files { paths, .. } | Ask::Drag { paths, .. } => paths.clone(),
                Ask::OpenWith(path) => vec![path.clone()],
                // Lo que se pega o se deshace puede ser de hace mucho.
                Ask::Do(id, _) if self.b.deeds.goes_back(*id) => vec![],
                Ask::Do(_, Job::Bin(all) | Job::Erase(all)) => all.clone(),
                Ask::Do(_, Job::Put(all)) => all.iter().map(|(from, _)| from.clone()).collect(),
                _ => vec![],
            };
            if on.iter().any(|p| self.get(p).is_none() && !self.gone.contains(p) && !self.is_coming(p)) {
                self.lost.push(a.clone());
            }
            match a.clone() {
                Ask::Read { turn, place, fresh } => {
                    self.reads.push(format!("{}{}", place.path().unwrap_or("inicio"), if fresh { "!" } else { "" }));
                    (self.watched, self.is_reading) = (Some((turn, place)), true);
                    if !self.slow {
                        self.answer();
                    }
                    return;
                }
                Ask::Search(what) => {
                    // El número da igual.
                    self.hunts.push(what.clone().map(|s| Search { turn: 0, ..s }));
                    self.hunted = what;
                    if !self.slow {
                        self.seek();
                    }
                    return;
                }
                Ask::Complete { turn, folder, start } => {
                    let is_it = |(p, t): &(&String, &Thing)| {
                        let name = route::name(p).to_lowercase();
                        let is_seen = t.is_folder && t.bits & HIDDEN == 0 && name.starts_with(&start.to_lowercase());
                        is_seen && route::parent(p).is_some_and(|up| route::is_same(up, &folder))
                    };
                    let all = self.files.iter().filter(is_it).map(|f| f.0.clone()).collect();
                    self.b.completed(turn, all);
                }
                Ask::Do(id, job) => {
                    // El número da igual.
                    self.done.push(Ask::Do(0, job.clone()));
                    self.pending.push_back((id, job));
                    if !self.frozen {
                        self.end_one(0, None);
                    }
                    return;
                }
                Ask::Files { paths, cut } => {
                    self.b.set_copied(if cut { &paths } else { &[] }, true);
                    self.clip = Some((paths, cut));
                }
                Ask::Forget { ref paths, stars } => {
                    let list = if stars { &mut self.stars } else { &mut self.recent };
                    list.retain(|p| !paths.contains(p));
                    self.done.push(a);
                    return self.answer();
                }
                Ask::Paste(to) => {
                    if let Some((paths, cut)) = self.clip.clone() {
                        let id = self.b.drop_in(to, paths, cut, &self.kit());
                        self.cut = id.filter(|_| cut);
                        if cut && id.is_none() {
                            self.empty();
                        }
                    } else if !self.loose.is_empty() {
                        self.b.bring_in(to, false, Some(7), &self.kit());
                    }
                }
                _ => {}
            }
            self.done.push(a);
        }

        /// Ya no hay nada que pegar.
        fn empty(&mut self) {
            self.clip = None;
            self.b.set_copied(&[], false);
        }

        /// Algo que se ha encargado lo dejará ahí.
        fn is_coming(&self, path: &str) -> bool {
            let into = |to: &String| route::is_in(path, to) || route::is_same(path, to);
            self.pending.iter().any(|(_, job)| matches!(job, Job::Put(all) if all.iter().any(|(_, to)| into(to))))
        }

        /// Hace uno de los encargos que esperan o, con `why`, dice que no se puede poner ese nombre.
        pub fn end_one(&mut self, which: usize, why: Option<No>) {
            let (id, job) = self.pending.remove(which).unwrap();
            let refuses = std::mem::take(&mut self.refuses) || why.is_some();
            let why = why.or(Some(No::Name)).filter(|_| refuses && job.new_name().is_some());
            let mut out = match &job {
                Job::Take { .. } if refuses => Outcome { left: self.loose.clone(), ..Outcome::default() },
                Job::Take { to, moves, .. } => self.take_in(to, *moves),
                _ if refuses => job.nothing(),
                _ => self.obey(&job, self.b.deeds.goes_back(id)),
            };
            out.stopped = std::mem::take(&mut self.stops);
            self.b.ended(id, &out, why, &self.kit());
            if self.cut == Some(id) && self.clip.as_ref().is_some_and(|c| c.1) {
                self.empty();
            }
            if !self.slow {
                self.answer();
            }
        }

        /// Hace el más antiguo de los encargos que esperan.
        pub fn finish(&mut self) {
            self.end_one(0, None);
            self.serve();
        }

        /// Windows dice que no se puede poner ese nombre.
        pub fn refuse(&mut self, why: No) {
            self.end_one(0, Some(why));
            self.serve();
        }

        /// Lleva algo a otro sitio, con lo que tenga dentro. `renames` es que se le ha cambiado el nombre.
        fn shift(&mut self, from: &str, to: &str, renames: bool) {
            let went = self.vanished.extract_if(.., |p| route::is_in(p, from) && !route::is_same(p, from));
            let went: Vec<_> = went.map(|p| format!("{to}{}", &p[from.len()..])).collect();
            self.vanished.extend(went);
            for (p, t) in self.take(from) {
                self.put(&format!("{to}{}", &p[from.len()..]), t);
                // Con un nombre recién cambiado nadie tiene que preguntar por el de antes. Lo que lleva dentro se
                // puede estar viendo en otra pestaña.
                self.gone.extend(Some(p).filter(|p| !renames || p != from));
            }
        }

        fn is_folder(&self, path: &str) -> bool {
            self.get(path).is_some_and(|t| t.is_folder)
        }

        /// Lleva a una carpeta lo que da otro programa. Si solo se puede mover, estaba en la Papelera.
        fn take_in(&mut self, to: &str, moves: bool) -> Outcome {
            let from = if moves { r"C:\$Recycle.Bin\S-1" } else { r"C:\Temp\suelto" };
            let paths: Vec<_> = self.loose.iter().map(|n| route::join(from, n)).collect();
            paths.iter().for_each(|p| self.put(p, Thing::default()));
            let to = to.to_string();
            let job = if moves { Job::Move { paths, to } } else { Job::Copy { paths, to } };
            let out = self.obey(&job, false);
            self.take(r"C:\Temp\suelto");
            out
        }

        /// Como Windows, pero sin preguntar nada: lo que no se pueda hacer se queda como está.
        fn obey(&mut self, job: &Job, goes_back: bool) -> Outcome {
            let mut out = Outcome::default();
            let into = |p: &String, to: &str| (p.clone(), route::join(to, route::name(p)));
            let all: Vec<(String, String)> = match job {
                Job::Make { path, is_folder } => {
                    let folder = route::parent(path).unwrap().to_string();
                    if !self.is_folder(&folder) {
                        return job.nothing();
                    }
                    let is_taken = |n: &str| self.get(&route::join(&folder, n)).is_some();
                    let new = route::join(&folder, &route::free(route::name(path), *is_folder, is_taken));
                    self.put(&new, Thing { is_folder: *is_folder, ..Thing::default() });
                    out.steps.push((String::new(), new));
                    return out;
                }
                Job::Copy { paths, to } | Job::Move { paths, to } if self.is_folder(to) => {
                    paths.iter().map(|p| into(p, to)).collect()
                }
                Job::Copy { .. } | Job::Move { .. } => return job.nothing(),
                Job::Put(all) => all.clone(),
                Job::Bin(paths) | Job::Erase(paths) => paths.iter().map(|p| (p.clone(), String::new())).collect(),
                Job::Take { .. } => unreachable!(),
            };
            for (from, mut to) in all {
                if from.is_empty() {
                    if self.get(&to).is_none() {
                        self.put(&to, Thing { is_folder: true, ..Thing::default() });
                        out.steps.push((from, to));
                    }
                    continue;
                }
                let Some(own) = self.get(&from) else {
                    out.gone.push(from);
                    continue;
                };
                match job {
                    Job::Erase(_) => {
                        self.drop(&from);
                        continue;
                    }
                    Job::Put(_) if to.is_empty() => {
                        if !self.files.keys().any(|p| route::is_in(p, &from) && !route::is_same(p, &from)) {
                            self.drop(&from);
                            out.steps.push((from, to));
                        }
                        continue;
                    }
                    Job::Bin(_) => {
                        self.binned += 1;
                        let ext = route::ext(route::name(&from));
                        to = format!(
                            r"C:\$Recycle.Bin\S-1\$R{}{}{ext}",
                            self.binned,
                            if ext.is_empty() { "" } else { "." }
                        );
                        for up in [r"C:\$Recycle.Bin", r"C:\$Recycle.Bin\S-1"] {
                            self.put(up, Thing { is_folder: true, bits: HIDDEN | SYSTEM, ..Thing::default() });
                        }
                    }
                    Job::Copy { to: folder, .. } if route::is_same(&from, &to) => {
                        let is_taken = |n: &str| self.get(&route::join(folder, n)).is_some();
                        to = route::join(folder, &route::free(route::name(&from), own.is_folder, is_taken));
                    }
                    _ => {}
                }
                let there = self.get(&to).filter(|_| !route::is_same(&from, &to));
                if there.is_some_and(|t| t.is_folder || own.is_folder) || route::is_in(&to, &from) && own.is_folder {
                    out.left.push(from);
                    continue;
                }
                if there.is_some() {
                    // Encima del que había.
                    self.take(&to);
                }
                if matches!(job, Job::Copy { .. }) {
                    let is_own = |p: &String| route::is_in(p, &from) || route::is_same(p, &from);
                    let kept: Vec<_> = self.files.iter().filter(|f| is_own(f.0)).map(|f| (f.0.clone(), *f.1)).collect();
                    kept.into_iter().for_each(|(p, t)| self.put(&format!("{to}{}", &p[from.len()..]), t));
                } else {
                    self.shift(&from, &to, matches!(job, Job::Put(_)) && !goes_back);
                }
                match there {
                    Some(_) if matches!(job, Job::Copy { .. }) => out.over.push(to),
                    _ => out.steps.push((from, to)),
                }
            }
            out
        }

        /// Cuenta lo que hay ahora en lo último que se ha pedido leer.
        pub fn answer(&mut self) {
            if let Some((turn, place)) = self.watched.clone() {
                self.is_reading = false;
                let got = self.list_of(&place);
                self.b.read(turn, got, &self.kit());
            }
        }

        pub fn arrive(&mut self) {
            self.answer();
            self.serve();
        }

        /// Las rutas de lo que hay ahora en las carpetas de dentro que es lo que se busca, desde la carpeta en la que se
        /// busca.
        pub fn sought(&self, s: &Search) -> Vec<String> {
            let is_seen = |t: &Thing| t.bits & HIDDEN == 0 || s.what.hidden && (t.bits & SYSTEM == 0 || s.what.guarded);
            let fits = |p: &str| {
                let rest = route::below(p, &s.folder).filter(|rest| rest.contains('\\'))?;
                // En las que no se ven, o las que Windows no entiende, no se entra.
                let mut ups = std::iter::successors(route::parent(p), |up| route::parent(up));
                let mut ups = ups.by_ref().take_while(|up| !route::is_same(up, &s.folder));
                let is_open = ups.all(|up| self.get(up).is_some_and(|t| is_seen(&t) && !t.odd));
                (is_open && s.what.text.fits(route::last(p))).then(|| rest.to_string())
            };
            self.files.iter().filter(|f| is_seen(f.1)).filter_map(|f| fits(f.0)).collect()
        }

        /// Cuenta lo que se busca, y acaba.
        pub fn seek(&mut self) {
            if let Some(s) = self.hunted.clone() {
                self.finds(&self.sought(&s), Stage::Done);
            }
        }

        /// Cuenta que en las carpetas de dentro ha encontrado esos, que pueden no estar.
        pub fn finds(&mut self, names: &[String], stage: Stage) {
            let Some(s) = self.hunted.clone() else { return };
            if stage != Stage::Going {
                self.hunted = None;
            }
            let mut d = Draft::new("Carpeta de archivos");
            for name in names {
                let Thing { is_folder: folder, bits, size, changed, odd } =
                    self.get(&route::join(&s.folder, name)).unwrap_or_default();
                d.add(Raw { odd, folder, bits, size, changed, made: changed, ..file(name) });
            }
            self.b.found(s.turn, d.found(named, key), stage, &self.kit());
            self.serve();
        }

        /// Lo que se ha pedido buscar en las carpetas de dentro desde la última vez.
        pub fn hunts(&mut self) -> Vec<Option<Search>> {
            std::mem::take(&mut self.hunts)
        }

        /// Deja pasar un rato, y todo lo que se mueva mientras.
        pub fn wait(&mut self, seconds: f64) {
            let end = self.now + seconds;
            while self.now < end {
                self.now = (self.now + 0.05).min(end);
                self.serve();
            }
        }

        pub fn act(&mut self, a: Act) {
            self.b.act(a, &self.kit());
            self.serve();
        }

        pub fn go(&mut self, path: &str) {
            self.act(Act::To(at(path)));
        }

        /// Pulsa una tecla.
        pub fn key(&mut self, name: &str) {
            let has = |m: &str| name.split('+').any(|p| p == m);
            let c = keys::parse(&format!("ctrl+{}", name.replace("ctrl+", ""))).unwrap();
            self.b.key(c.vk as u16, has("ctrl"), has("shift"), has("alt"), &self.kit());
            if c.vk as u16 == SPACE && !has("ctrl") && !has("alt") {
                // Windows manda también la letra, haya servido la tecla o no.
                self.b.write(" ", &self.kit());
            }
            self.serve();
        }

        pub fn keys(&mut self, names: &str) {
            names.split(' ').for_each(|name| self.key(name));
        }

        /// Una tecla de las que no tienen nombre.
        pub fn vk(&mut self, vk: u16) {
            self.b.key(vk, false, false, false, &self.kit());
            self.serve();
        }

        pub fn write(&mut self, t: &str) {
            for c in t.chars() {
                self.now += 0.01;
                let vk = if c.is_ascii_alphanumeric() || c == ' ' { c.to_ascii_uppercase() as u16 } else { 0 };
                self.b.key(vk, false, c.is_ascii_uppercase(), false, &self.kit());
                self.b.write(&c.to_string(), &self.kit());
                self.serve();
            }
        }

        /// Dibuja, y comprueba que nada se sale de la ventana.
        pub fn draw(&mut self) -> (Scene, Vec<Act>) {
            let kit = self.kit();
            let (s, acts) = browse_view::draw(&mut self.b, &kit);
            // Más pequeña no se puede poner: mientras no se rompa, da igual.
            if self.room.0 >= browse_view::MIN.0 && self.room.1 >= browse_view::MIN.1 {
                inside(self.room, &s);
            }
            (s, acts)
        }

        /// Lo que hay en un sitio de la ventana.
        pub fn on(&mut self, at: (f32, f32)) -> Option<Act> {
            let (s, acts) = self.draw();
            let Command::Pick(n) = s.hits[s.at(at.0, at.1)?].command else { return None };
            Some(acts[n].clone())
        }

        /// Dónde se pulsa para eso, si se ve.
        pub fn find(&mut self, a: &Act) -> Option<RectF> {
            let (s, acts) = self.draw();
            let is_it = |c: &Command| matches!(c, Command::Pick(n) if acts[*n] == *a);
            let r = s.hits.iter().find(|h| is_it(&h.command))?.seen()?;
            let top = s.at(r.x + r.w / 2.0, r.y + r.h / 2.0)?;
            is_it(&s.hits[top].command).then_some(r)
        }

        pub fn place(&mut self, a: &Act) -> (f32, f32) {
            let r = self.find(a).unwrap_or_else(|| panic!("no se ve {a:?}"));
            (r.x + r.w / 2.0, r.y + r.h / 2.0)
        }

        /// Aprieta el botón en un sitio de la ventana. Devuelve lo que habrá que hacer si se suelta ahí.
        pub fn down(&mut self, at: (f32, f32), ctrl: bool, shift: bool) -> Option<Act> {
            let on = self.on(at)?;
            let is_press = self.b.press(&on, at, ctrl, shift, &self.kit());
            self.serve();
            (!is_press).then_some(on)
        }

        pub fn to(&mut self, at: (f32, f32)) {
            self.b.moved(at, &self.kit());
            self.serve();
        }

        pub fn up(&mut self) {
            self.b.release(false, &self.kit());
            self.serve();
        }

        pub fn click_at(&mut self, at: (f32, f32), ctrl: bool, shift: bool) {
            match self.down(at, ctrl, shift) {
                Some(a) => self.act(a),
                None => self.up(),
            }
        }

        /// Pulsa en medio de lo que hace eso.
        pub fn click(&mut self, a: Act) {
            let at = self.place(&a);
            self.click_at(at, false, false);
        }

        /// La lista de lo que se ve, con lo elegido entre corchetes y el borde con un asterisco.
        pub fn says(&self) -> String {
            tab::tests::says(self.b.tab())
        }

        /// Dónde se está.
        pub fn path(&self) -> String {
            self.b.tab().place.path().unwrap_or("inicio").into()
        }

        /// Las pestañas, con la que se ve entre corchetes.
        pub fn names(&self) -> String {
            let name = |(i, t): (usize, &Tab)| {
                let name = self.b.called(&t.place);
                if i == self.b.at() { format!("[{name}]") } else { name }
            };
            self.b.tabs().iter().enumerate().map(name).collect::<Vec<_>>().join(" ")
        }

        pub fn id(&self, i: usize) -> u64 {
            self.b.tabs()[i].id
        }

        /// Lo que hay escrito en un campo, con lo elegido entre corchetes. Una raya si no está.
        pub fn field(&self, field: Field) -> String {
            let Some(w) = self.b.pad(field).map(|p| &p.writer) else { return "-".into() };
            let (t, r) = (w.text(), w.picked());
            if r.is_empty() {
                return said(self.b.pad(field).unwrap());
            }
            format!("{}[{}]{}", t.read(0..r.start), t.read(r.clone()), t.read(r.end..t.len()))
        }

        /// Lo que se ha leído desde la última vez. Con «!», sin fiarse de los iconos.
        pub fn reads(&mut self) -> Vec<String> {
            std::mem::take(&mut self.reads)
        }

        /// Lo demás que se ha pedido.
        pub fn asks(&mut self) -> Vec<Ask> {
            std::mem::take(&mut self.done)
        }

        pub fn note(&self) -> &str {
            self.b.told().unwrap_or_default()
        }

        /// Lo que se dice, con lo que se puede hacer con ello.
        pub fn told(&self) -> String {
            let act = self.b.note.as_ref().and_then(|n| n.act.as_ref()).map(|a| format!(" | {}", a.0));
            format!("{}{}", self.note(), act.unwrap_or_default())
        }

        pub fn hints(&self) -> Vec<&str> {
            self.b.going.iter().flat_map(|g| g.hints.iter().map(String::as_str)).collect()
        }
    }

    pub fn all(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    // ---------------------------------------------------------------- ir y leer

    #[test]
    fn al_abrir_se_lee_solo_lo_que_se_ve() {
        let files = [(r"C:\uno", "a"), (r"C:\dos", "b")];
        let mut d = Desk::with(Prefs::default(), &files, &[r"C:\uno", r"C:\dos"]);
        assert_eq!((d.names(), d.says(), d.reads()), ("[uno] dos".into(), "a".into(), all(&[r"C:\uno"])));
        d.key("ctrl+tab");
        assert_eq!((d.names(), d.says(), d.reads()), ("uno [dos]".into(), "b".into(), all(&[r"C:\dos"])));
        // Al volver se lee otra vez: puede haber cambiado.
        d.add(r"C:\uno", "z");
        d.key("ctrl+tab");
        assert_eq!((d.says(), d.reads()), ("a z".into(), all(&[r"C:\uno"])));
        assert_eq!(d.b.title(), "uno - Explorador de archivos");
        // Y a mano, sin fiarse de lo que se sabía.
        for key in ["f5", "ctrl+r"] {
            d.key(key);
            assert_eq!(d.reads(), [r"C:\uno!"]);
        }
        // Sin decir dónde, en el inicio.
        let mut d = Desk::home();
        assert_eq!((d.names(), d.reads()), ("[Inicio]".into(), all(&["inicio"])));
        assert_eq!(d.says(), r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\ D:\");
        assert_eq!((d.b.title(), d.asks()), ("Inicio - Explorador de archivos".into(), vec![]));
    }

    #[test]
    fn lo_que_llega_tarde_no_cuenta() {
        let mut d = Desk::new(r"C:\", "");
        d.add(r"C:\uno", "a");
        d.add(r"C:\dos", "b");
        d.slow = true;
        d.go(r"C:\uno");
        let late = d.watched.clone();
        d.go(r"C:\dos");
        let last = std::mem::replace(&mut d.watched, late.clone());
        d.arrive();
        assert_eq!((d.path(), d.b.tab().is_stale()), (r"C:\dos".into(), true));
        d.watched = last;
        d.arrive();
        assert_eq!((d.says(), d.b.tab().is_stale()), ("b".into(), false));
        d.watched = late;
        d.arrive();
        assert_eq!(d.says(), "b");
        // Lo que cambia después también se cuenta, sin que se mueva nada.
        d.go(r"C:\uno");
        d.arrive();
        d.key("down");
        d.add(r"C:\uno", "0");
        d.arrive();
        assert_eq!(d.says(), "0 [a*]");
    }

    #[test]
    fn va_y_vuelve_y_todo_sigue_como_estaba() {
        let mut d = Desk::new(r"C:\uno", "dos/ a b c");
        d.add(r"C:\uno\dos", "tres/ x y");
        d.add(r"C:\uno\dos\tres", "z");
        d.keys("down enter");
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), "tres x y".into()));
        d.keys("down enter");
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos\tres".into(), "z".into()));
        assert!(!d.b.can(&Act::Forth) && d.b.can(&Act::Back));
        d.key("alt+left");
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), "[tres*] x y".into()));
        d.key("backspace");
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "[dos*] a b c".into()));
        assert!(d.b.can(&Act::Forth) && !d.b.can(&Act::Back));
        d.key("alt+right");
        d.vk(0xA7);
        assert_eq!(d.path(), r"C:\uno\dos\tres");
        d.vk(0xA6);
        assert_eq!(d.path(), r"C:\uno\dos");
        // Varios de una vez, hasta donde los haya.
        d.act(Act::Past(true, 0));
        assert_eq!(d.path(), r"C:\uno\dos\tres");
        d.reads();
        d.act(Act::Past(false, 1));
        assert_eq!((d.path(), d.reads()), (r"C:\uno".into(), all(&[r"C:\uno"])));
        d.act(Act::Past(true, 7));
        assert_eq!(d.path(), r"C:\uno\dos\tres");
        // Subir es ir a otro sitio, y queda elegida la carpeta de la que se viene.
        d.key("alt+up");
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), "[tres*] x y".into()));
        assert!(!d.b.can(&Act::Forth));
        d.keys("alt+up alt+up alt+up");
        assert_eq!((d.path(), d.b.can(&Act::Up)), ("inicio".into(), false));
        d.reads();
        d.key("alt+up");
        assert_eq!((d.path(), d.reads()), ("inicio".into(), vec![]));
        d.go(r"C:\uno");
        d.key("alt+home");
        assert_eq!(d.path(), "inicio");
        // Ir a donde ya se está no hace nada.
        d.reads();
        d.go("");
        assert_eq!(d.reads(), all(&[]));
    }

    #[test]
    fn mientras_se_lee_no_se_toca_nada() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        d.b.set_copied(&[], true);
        d.slow = true;
        d.keys("down enter");
        // Lo de antes aún se ve, pero ya no es de aquí.
        let still = "[dos*] a.txt b.txt";
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), still.into()));
        d.asks();
        let keys = "delete shift+delete ctrl+d f2 ctrl+x ctrl+c ctrl+v shift+insert ctrl+a enter ctrl+enter \
                    shift+enter alt+enter shift+f10 ctrl+shift+c ctrl+shift+n down shift+down end pagedown space \
                    ctrl+space ctrl+plus ctrl+shift+1 ctrl+shift+2";
        d.keys(keys);
        d.write("a");
        let order = [Act::Sort(By::Size), Act::Rising(false), Act::Group(Some(By::Kind)), Act::Same];
        order.into_iter().for_each(|a| d.act(a));
        let more = [Act::Folder, Act::Text, Act::PasteIn, Act::OpenWith, Act::Unpick, Act::Invert];
        more.into_iter().for_each(|a| d.act(a));
        assert_eq!((d.path(), d.says(), d.asks()), (r"C:\uno\dos".into(), still.into(), vec![]));
        assert_eq!((d.names(), d.note()), ("[dos]".into(), ""));
        // Tampoco con el ratón.
        for i in 0..2 {
            let on = d.place(&Act::Item(i));
            for _ in 0..2 {
                d.click_at(on, false, false);
            }
            d.click_at(on, true, false);
            assert_eq!(d.b.aim(&Act::Item(i), on, &d.kit()), None);
            d.b.middle(&Act::Item(i), &d.kit());
        }
        assert_eq!(d.b.aim(&Act::List, (500.0, 400.0), &d.kit()), None);
        assert_eq!(d.b.aim_here(), None);
        assert_eq!((d.says(), d.asks(), d.names()), (still.into(), vec![], "[dos]".into()));
        d.arrive();
        assert_eq!((d.says(), d.b.tab().form), ("".into(), tab::Form::default()));
    }

    /// Lo que se espera se cuenta desde que se enseña, y no desde que se pidió.
    #[test]
    fn una_que_se_ensena_acaba_de_empezar() {
        for key in ["ctrl+tab", "ctrl+w"] {
            let mut d = Desk::new(r"C:\uno", "dos/ a");
            d.b.middle(&Act::Item(0), &d.kit());
            d.slow = true;
            d.wait(5.0);
            d.key(key);
            let (t, now) = (d.b.tab(), d.now);
            assert_eq!((d.path(), t.is_slow(now), t.is_slow(now + 0.5)), (r"C:\uno\dos".into(), false, true), "{key}");
        }
    }

    /// Lo que no se ha empezado a leer, si ya se está en otra parte, no se lee.
    #[test]
    fn solo_se_lee_lo_ultimo() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.reads();
        for act in [Act::Again, Act::To(at(r"D:\")), Act::To(at(r"C:\uno"))] {
            d.b.act(act, &d.kit());
        }
        d.serve();
        assert_eq!(d.reads(), all(&[r"C:\uno"]));
    }

    #[test]
    fn varios_sitios_de_una_vez() {
        let mut d = Desk::new(r"C:\uno\dos\tres\cuatro", "a");
        (0..3).for_each(|_| d.key("alt+up"));
        d.act(Act::Past(false, 1));
        assert_eq!(d.path(), r"C:\uno\dos\tres");
        d.key("alt+right");
        assert_eq!(d.path(), r"C:\uno\dos");
        d.key("alt+left");
        d.act(Act::Past(true, 1));
        assert_eq!((d.path(), d.b.can(&Act::Forth)), (r"C:\uno".into(), false));
    }

    /// Se vaya como se vaya, las teclas pasan a ser para la lista del sitio al que se va.
    #[test]
    fn al_ir_a_otro_sitio_se_esta_en_su_lista() {
        for from in ["ctrl+f", "tab"] {
            for key in ["alt+left", "alt+up", "ctrl+tab", "ctrl+t", "ctrl+w"] {
                let mut d = Desk::with(Prefs::default(), &[(r"C:\uno", "a")], &[r"D:\", r"D:\"]);
                d.go(r"C:\uno");
                d.key(from);
                assert_ne!(d.b.focus, Focus::List);
                d.key(key);
                assert_eq!((d.b.focus, d.path() == r"C:\uno"), (Focus::List, false), "{from} {key}");
            }
        }
    }

    /// Windows llama a algunas carpetas de otra manera, y se sabe al leerlas.
    #[test]
    fn las_que_windows_llama_de_otra_manera() {
        let mut d = Desk::new(r"C:\Users", "yo/");
        let (turn, given) = (d.b.tab().turn, vec![(r"c:\users".into(), "Usuarios".into())]);
        d.b.read(turn, Ok(Contents { given, ..Contents::default() }), &d.kit());
        assert_eq!((d.names(), d.b.title()), ("[Usuarios]".into(), "Usuarios - Explorador de archivos".into()));
    }

    /// «ß» en mayúscula son dos letras, pero Windows no confunde «straße» con «STRASSE».
    #[test]
    fn dos_que_solo_parecen_la_misma() {
        let mut d = Desk::new(r"C:\a", "straße/ STRASSE/");
        let (turn, given) = (d.b.tab().turn, vec![(r"C:\A\STRAßE".into(), "Calle".into())]);
        let list = d.list_of(&at(r"C:\a")).unwrap();
        d.b.read(turn, Ok(Contents { given, ..list }), &d.kit());
        assert_eq!([r"C:\a\straße", r"C:\a\STRASSE"].map(|p| d.b.called(&at(p))), ["Calle", "STRASSE"]);
        d.b.set_copied(&[r"C:\A\STRAßE".into()], true);
        let cut = (0..2).filter(|i| d.b.is_cut(*i)).filter_map(|i| d.b.path(i));
        assert_eq!(cut.collect::<Vec<_>>(), [r"C:\a\straße"]);
    }

    /// Cuando la pide otra ventana, lo que se tuviera cogido con el ratón se suelta.
    #[test]
    fn si_la_piden_desde_fuera_se_suelta_lo_cogido() {
        let mut d = Desk::with(Prefs::default(), &[(r"C:\uno", "a b c")], &[r"C:\uno", r"D:\"]);
        for place in [r"C:\uno", r"D:\"] {
            let r = d.find(&Act::Item(2)).unwrap();
            d.down((r.x + 200.0, r.bottom() + 20.0), false, false);
            assert_ne!(d.b.grip, Grip::None);
            d.b.open(at(place), vec![], &d.kit());
            assert_eq!(d.b.grip, Grip::None, "{place}");
            d.serve();
        }
    }

    // ---------------------------------------------------------------- pestañas

    /// Cuatro pestañas, cada una en una carpeta con un archivo.
    fn four() -> Desk {
        let files = [(r"C:\a", "a1"), (r"C:\b", "b1"), (r"C:\c", "c1"), (r"C:\d", "d1")];
        Desk::with(Prefs::default(), &files, &files.map(|f| f.0))
    }

    #[test]
    fn se_pasa_de_una_pestana_a_otra() {
        let mut d = four();
        let moves = [
            ("ctrl+tab", "a [b] c d"),
            ("ctrl+pagedown", "a b [c] d"),
            ("ctrl+shift+tab", "a [b] c d"),
            ("ctrl+pageup", "[a] b c d"),
            ("ctrl+shift+tab", "a b c [d]"),
            ("ctrl+tab", "[a] b c d"),
            ("ctrl+3", "a b [c] d"),
            ("ctrl+9", "a b c [d]"),
            ("ctrl+7", "a b c [d]"),
            ("ctrl+1", "[a] b c d"),
            ("ctrl+t", "a b c d [Inicio]"),
        ];
        for (key, then) in moves {
            d.key(key);
            assert_eq!(d.names(), then, "{key}");
        }
        d.reads();
        d.act(Act::Tab(d.id(1)));
        assert_eq!((d.names(), d.says(), d.reads()), ("a [b] c d Inicio".into(), "b1".into(), all(&[r"C:\b"])));
        // La que ya se ve no se vuelve a leer.
        d.act(Act::Tab(d.id(1)));
        assert_eq!((d.names(), d.reads()), ("a [b] c d Inicio".into(), all(&[])));
        d.act(Act::Tab(999));
        assert_eq!(d.names(), "a [b] c d Inicio");
        // A un puesto que no hay no se lleva ninguna.
        d.b.bring_tab(5, 0);
        d.b.bring_tab(0, 5);
        assert_eq!(d.names(), "a [b] c d Inicio");
    }

    #[test]
    fn se_cierran_y_se_recuperan() {
        let mut d = four();
        // Al cerrar la que se ve se queda en la de su derecha o, si era la última, en la de al lado.
        d.keys("ctrl+4 down ctrl+w");
        assert_eq!((d.names(), d.says()), ("a b [c]".into(), "c1".into()));
        d.keys("ctrl+1 ctrl+f4");
        assert_eq!((d.names(), d.says()), ("[b] c".into(), "b1".into()));
        d.act(Act::Close(Some(d.id(1))));
        assert_eq!(d.names(), "[b]");
        // Cada una vuelve a su puesto y como estaba, la última primero.
        d.reads();
        d.key("ctrl+shift+t");
        assert_eq!((d.names(), d.reads()), ("b [c]".into(), all(&[r"C:\c"])));
        d.key("ctrl+shift+t");
        assert_eq!(d.names(), "[a] b c");
        d.key("ctrl+shift+t");
        assert_eq!((d.names(), d.says()), ("a b c [d]".into(), "[d1*]".into()));
        assert!(!d.b.can(&Act::Reopen));
        d.key("ctrl+shift+t");
        assert_eq!(d.names(), "a b c [d]");

        // Las demás, y las de la derecha. Lo que se veía se sigue viendo si no se cierra.
        d.reads();
        d.act(Act::CloseAfter(d.id(1)));
        assert_eq!((d.names(), d.reads()), ("a [b]".into(), all(&[r"C:\b"])));
        d.keys("ctrl+shift+t ctrl+shift+t ctrl+2");
        assert_eq!(d.names(), "a [b] c d");
        d.reads();
        d.act(Act::CloseAfter(d.id(2)));
        assert_eq!((d.names(), d.reads()), ("a [b] c".into(), all(&[])));
        assert!(!d.b.can(&Act::CloseAfter(d.id(2))) && d.b.can(&Act::CloseAfter(d.id(1))));
        d.act(Act::CloseOthers(d.id(2)));
        assert_eq!((d.names(), d.says()), ("[c]".into(), "c1".into()));
        assert!(!d.b.can(&Act::CloseOthers(d.id(0))));
        d.act(Act::CloseOthers(999));
        d.act(Act::CloseAfter(999));
        assert_eq!((d.names(), d.asks()), ("[c]".into(), vec![]));

        // Con la última se cierra la ventana.
        for key in ["ctrl+w", "ctrl+shift+w"] {
            d.key(key);
            assert_eq!((d.names(), d.asks()), ("[c]".into(), vec![Ask::Close]));
        }
    }

    #[test]
    fn se_recuerdan_las_veinte_ultimas_cerradas() {
        let files: Vec<_> = (0..25).map(|i| format!(r"C:\c{i}")).collect();
        let files: Vec<_> = files.iter().map(|f| (f.as_str(), "")).collect();
        let places: Vec<_> = files.iter().map(|f| f.0).collect();
        let mut d = Desk::with(Prefs::default(), &files, &places);
        (0..24).for_each(|_| d.key("ctrl+w"));
        assert_eq!(d.names(), "[c24]");
        (0..30).for_each(|_| d.key("ctrl+shift+t"));
        assert_eq!(d.names(), format!("[c4] {}", (5..25).map(|i| format!("c{i}")).collect::<Vec<_>>().join(" ")));
    }

    #[test]
    fn duplicar_y_otra_ventana() {
        let mut d = four();
        d.act(Act::Twin(d.id(1)));
        assert_eq!((d.names(), d.says()), ("a b [b] c d".into(), "b1".into()));
        // Una que no se ve, delante de la que se ve o detrás.
        d.act(Act::Twin(d.id(0)));
        assert_eq!(d.names(), "a [a] b b c d");
        d.act(Act::Twin(d.id(4)));
        assert_eq!(d.names(), "a a b b c [c] d");
        d.keys("ctrl+1 ctrl+n");
        assert_eq!((d.names(), d.asks()), ("[a] a b b c c d".into(), vec![Ask::Window(at(r"C:\a"))]));
        d.act(Act::Apart(at(r"C:\d")));
        d.act(Act::Beside(at(r"C:\d")));
        assert_eq!((d.names(), d.asks()), ("[a] d a b b c c d".into(), vec![Ask::Window(at(r"C:\d"))]));
    }

    #[test]
    fn duplicar_una_que_no_se_ve() {
        let mut d = four();
        d.key("ctrl+tab");
        let (first, shown) = (d.id(0), d.path());
        d.reads();
        let was = d.names();
        d.act(Act::Twin(first));
        let first = d.b.called(&d.b.tabs()[0].place);
        assert_eq!(d.names(), format!("{first} [{first}] {}", was.split_once(' ').unwrap().1.replace(['[', ']'], "")));
        assert_eq!((d.reads().len(), d.path() == shown), (1, false));
    }

    /// Una pestaña cerrada no ocupa lo que ocupaba, y al recuperarla está como se dejó.
    #[test]
    fn la_que_se_recupera_queda_como_estaba() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.keys("end up ctrl+up");
        let at = |d: &Desk| (d.b.tab().roll.goal(), d.b.tab().pick.focus(), d.b.tab().pick.many());
        let was = at(&d);
        assert_eq!((was.0 > 1000.0, was.1, was.2), (true, Some(197), 1));
        d.keys("ctrl+t ctrl+tab ctrl+w");
        assert_eq!((d.names(), d.b.closed[0].1.list.len()), ("[Inicio]".into(), 0));
        d.key("ctrl+shift+t");
        assert_eq!((d.path(), at(&d)), (r"C:\uno".into(), was));
    }

    #[test]
    fn lo_que_piden_desde_fuera() {
        let mut d = four();
        let open = |d: &mut Desk, path: &str, names: &[&str]| {
            d.b.open(at(path), all(names), &d.kit());
            d.serve();
        };
        d.add(r"C:\b", "b2 b3");
        // Si ya hay una pestaña ahí se ve esa, y si no, otra más.
        open(&mut d, r"c:\B", &["b3"]);
        assert_eq!((d.names(), d.says()), ("a [b] c d".into(), "b1 b2 [b3*]".into()));
        d.add(r"C:\e", "e1 e2");
        open(&mut d, r"C:\e", &["E1", "e2"]);
        assert_eq!((d.names(), d.says()), ("a b c d [e]".into(), "[e1*] [e2]".into()));
        // Sin decir cuáles, lo que hubiera.
        open(&mut d, r"C:\b", &[]);
        assert_eq!((d.names(), d.says()), ("a [b] c d e".into(), "b1 b2 [b3*]".into()));
        // La que se ve también vale, y lo que se estuviera buscando en ella puede taparlos.
        d.key("ctrl+f");
        d.write("2");
        assert_eq!(d.says(), "b2*");
        open(&mut d, r"C:\b", &["b1"]);
        assert_eq!((d.says(), d.field(Field::Seek)), ("[b1*] b2 b3".into(), "".into()));
        // En otra que se esté buscando algo, igual.
        d.key("ctrl+f");
        d.write("2");
        d.key("ctrl+1");
        open(&mut d, r"C:\b", &["b3"]);
        assert_eq!((d.says(), d.field(Field::Seek)), ("b1 b2 [b3*]".into(), "".into()));
        // Y si aún no están, cuando lleguen. Lo que se estuviera escribiendo se deja.
        d.keys("ctrl+5 ctrl+l");
        open(&mut d, r"C:\e", &["e3"]);
        assert_eq!((d.b.focus, d.field(Field::Address)), (Focus::List, "-".into()));
        assert_eq!(d.says(), "[e1*] [e2]");
        d.add(r"C:\e", "e3");
        d.arrive();
        assert_eq!(d.says(), "e1 e2 [e3*]");
    }

    // ---------------------------------------------------------------- moverse por la lista

    #[test]
    fn las_flechas_y_lo_elegido() {
        let mut d = Desk::new(r"C:\uno", "a b c d e");
        let moves = [
            ("down", "[a*] b c d e"),
            ("up", "[a*] b c d e"),
            ("down", "a [b*] c d e"),
            ("shift+down", "a [b] [c*] d e"),
            ("shift+down", "a [b] [c] [d*] e"),
            ("shift+up", "a [b] [c*] d e"),
            ("ctrl+down", "a [b] [c] d* e"),
            ("ctrl+space", "a [b] [c] [d*] e"),
            ("ctrl+space", "a [b] [c] d* e"),
            ("space", "a b c [d*] e"),
            ("shift+home", "[a*] [b] [c] [d] e"),
            ("end", "a b c d [e*]"),
            ("ctrl+home", "a* b c d [e]"),
            // Se cuenta desde el último que se eligió.
            ("ctrl+shift+down", "a [b*] [c] [d] [e]"),
            ("ctrl+a", "[a] [b*] [c] [d] [e]"),
            ("home", "[a*] b c d e"),
            ("right", "[a*] b c d e"),
            ("pagedown", "a b c d [e*]"),
            ("shift+pageup", "[a*] [b] [c] [d] [e]"),
        ];
        for (key, then) in moves {
            d.key(key);
            assert_eq!(d.says(), then, "{key}");
        }
        d.act(Act::Unpick);
        assert_eq!(d.says(), "a* b c d e");
        d.keys("ctrl+down space");
        d.act(Act::Invert);
        assert_eq!(d.says(), "[a] b* [c] [d] [e]");
        // Al principio no se está en ninguno: con Fin se va al último.
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.key("space");
        assert_eq!(d.says(), "a b c");
        d.key("end");
        assert_eq!(d.says(), "a b [c*]");
        // En una vacía no hay a dónde ir.
        let mut d = Desk::new(r"C:\uno", "");
        d.keys("down end space enter");
        assert_eq!((d.says(), d.asks()), ("".into(), vec![]));
    }

    #[test]
    fn con_las_letras_se_va_al_que_empieza_asi() {
        let mut d = Desk::new(r"C:\uno", "alfa beta bola casa");
        d.put(r"C:\uno\hola mundo", Thing::default());
        d.put(r"C:\uno\hola otra vez", Thing::default());
        d.arrive();
        d.write("bo");
        assert_eq!(d.says(), "alfa beta [bola*] casa hola mundo hola otra vez");
        d.wait(2.0);
        // El espacio también es del nombre que se está escribiendo.
        d.write("hola o");
        assert_eq!(d.says(), "alfa beta bola casa hola mundo [hola otra vez*]");
        d.wait(2.0);
        d.write("zz");
        assert_eq!(d.says(), "alfa beta bola casa hola mundo [hola otra vez*]");
        // Con las extensiones escondidas se busca lo que se lee.
        let mut d = Desk::new(r"C:\uno", "uno.txt dos.txt");
        d.key("ctrl+h");
        d.write("d");
        assert_eq!(d.says(), "[dos.txt*] uno.txt");
    }

    #[test]
    fn la_lista_corre_hasta_lo_que_se_elige() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        let seen = |d: &mut Desk| {
            let t = d.b.tab();
            let (i, by) = (t.pick.focus().unwrap(), t.roll.at(d.now, 1.0));
            let r = t.spread.place(i);
            let high = d.b.fit(&d.kit()).list.h;
            (i, r.y >= by && r.bottom() <= by + high)
        };
        for (key, then) in [("end", 199), ("home", 0), ("ctrl+end", 199), ("up", 198), ("ctrl+home", 0)] {
            d.key(key);
            assert_eq!(seen(&mut d), (then, true), "{key}");
        }
        d.write("a15");
        assert_eq!(seen(&mut d), (15, true));
        d.key("pagedown");
        let far = seen(&mut d);
        assert!(far.1 && far.0 > 25 && far.0 < 40, "{far:?}");
        // Si se mueven las cosas, llega poco a poco.
        d.moves = true;
        d.key("end");
        let first = seen(&mut d);
        d.wait(1.0);
        assert_eq!((first, seen(&mut d)), ((199, false), (199, true)));
    }

    // ---------------------------------------------------------------- abrir

    #[test]
    fn abrir_lo_elegido() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/ a.txt b.txt");
        d.write("a");
        d.key("enter");
        assert_eq!(d.asks(), [Ask::Open(all(&[r"C:\uno\a.txt"]))]);
        d.keys("shift+down enter");
        assert_eq!(d.asks(), [Ask::Open(all(&[r"C:\uno\a.txt", r"C:\uno\b.txt"]))]);
        // De varias carpetas, una aquí y las demás al lado, sin leerlas aún.
        d.reads();
        d.keys("ctrl+a enter");
        assert_eq!((d.names(), d.reads()), ("[dos] tres".into(), all(&[r"C:\uno\dos"])));
        assert_eq!(d.asks(), [Ask::Open(all(&[r"C:\uno\a.txt", r"C:\uno\b.txt"]))]);
        // Todas al lado, y en otra ventana.
        d.keys("alt+left ctrl+enter");
        assert_eq!((d.names(), d.path(), d.asks().len()), ("[uno] dos tres tres".into(), r"C:\uno".into(), 1));
        assert_eq!(d.says(), "[dos] [tres] [a.txt] [b.txt*]");
        d.keys("home shift+down shift+enter");
        assert_eq!(d.asks(), [Ask::Window(at(r"C:\uno\dos")), Ask::Window(at(r"C:\uno\tres"))]);
        d.wait(2.0);
        d.write("b");
        d.act(Act::OpenWith);
        assert_eq!(d.asks(), [Ask::OpenWith(r"C:\uno\b.txt".into())]);
        // La que para Windows es otra cosa la abre él.
        let odd = "Todo.{ED7BA470-8E54-465E-825C-99712043E01C}";
        let mut own = Desk::new(r"C:\uno", &format!("{odd}/ dos/"));
        for keys in ["ctrl+a enter", "ctrl+a ctrl+enter", "ctrl+a shift+enter"] {
            own.keys(keys);
            assert_eq!(own.asks()[0], Ask::Open(all(&[&format!(r"C:\uno\{odd}")])), "{keys}");
            own.key("alt+left");
        }
        // Sin nada elegido, nada. Con qué abrir, solo un archivo.
        d.act(Act::Unpick);
        d.key("enter");
        d.act(Act::OpenWith);
        d.keys("home");
        d.act(Act::OpenWith);
        d.key("ctrl+a");
        d.act(Act::OpenWith);
        assert_eq!((d.asks(), d.note()), (vec![], ""));
    }

    /// Lo que se elige en el menú de Windows es para lo que lo tenía abierto.
    #[test]
    fn lo_elegido_en_el_menu_de_windows() {
        let new = |pick: &str| {
            let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
            d.b.set_copied(&[], true);
            d.frozen = true;
            d.key(pick);
            d
        };
        let ends = |mut d: Desk| {
            d.serve();
            (d.names(), d.path(), d.says(), d.b.focus, d.asks())
        };
        let nothing = |pick| ends(new(pick));
        let with = |pick, a| {
            let mut d = new(pick);
            d.act(a);
            ends(d)
        };
        let chosen = |pick, v, folder: &str, names: &[&str]| {
            let (mut d, paths) = (new(pick), names.iter().map(|n| route::join(folder, n)).collect::<Vec<_>>());
            d.b.chosen(v, folder, &paths, &d.kit());
            ends(d)
        };
        let uno = r"C:\uno";
        for (pick, name, v, a) in [
            ("end", "b.txt", Verb::Cut, Act::Cut),
            ("end", "b.txt", Verb::Copy, Act::Copy),
            ("end", "b.txt", Verb::Rename, Act::Rename),
            ("end", "b.txt", Verb::Bin, Act::Bin),
            ("end", "b.txt", Verb::Erase, Act::Erase),
            ("end", "b.txt", Verb::Share, Act::Share),
            ("home", "dos", Verb::Open, Act::Open),
            ("home", "dos", Verb::Beside, Act::OpenBeside),
            ("home", "dos", Verb::Apart, Act::OpenApart),
            ("home", "dos", Verb::Paste, Act::PasteIn),
        ] {
            let done = chosen(pick, v, uno, &[name]);
            assert_eq!(done, with(pick, a), "{v:?}");
            assert_ne!(done, nothing(pick), "{v:?}");
            // Si entretanto ha cambiado lo elegido, nada.
            assert_eq!(chosen(pick, v, uno, &["a.txt"]), nothing(pick), "{v:?}");
            assert_eq!(chosen(pick, v, uno, &["a.txt", name]), nothing(pick), "{v:?}");
        }
        // Y en la carpeta, si es la misma.
        let done = chosen("end", Verb::Paste, uno, &[]);
        assert_eq!(done, with("end", Act::Paste));
        assert_ne!(done, nothing("end"));
        assert_eq!(chosen("end", Verb::Paste, r"C:\otra", &[]), nothing("end"));
    }

    #[test]
    fn muchos_a_la_vez_no_se_abren() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..16).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        for key in ["enter", "ctrl+enter", "shift+enter"] {
            d.keys("ctrl+a");
            d.key(key);
            assert_eq!(d.asks(), [], "{key}");
            assert_eq!(d.note(), "Son 16, y de una vez se pueden abrir 15", "{key}");
            d.key("esc");
            assert_eq!(d.note(), "");
        }
        d.keys("ctrl+home ctrl+space enter");
        let asks = d.asks();
        assert!(matches!(&asks[..], [Ask::Open(all)] if all.len() == 15), "{asks:?}");
    }

    #[test]
    fn con_un_nombre_que_windows_no_entiende_no_se_hace_nada() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        d.put(r"C:\uno\raro.", Thing { odd: true, ..Thing::default() });
        d.b.set_copied(&[], true);
        d.arrive();
        let keys = "enter ctrl+enter shift+enter ctrl+x ctrl+c delete shift+delete alt+enter shift+f10";
        // Ni aunque sea uno entre varios.
        for (key, pick) in keys.split(' ').flat_map(|key| [(key, "end"), (key, "ctrl+a")]) {
            d.keys("esc");
            d.keys(pick);
            d.key(key);
            let why = "Windows no admite el nombre de «raro.». Cámbiaselo para poder usarlo";
            assert_eq!((d.asks(), d.note()), (vec![], why), "{pick} {key}");
        }
        d.keys("esc end");
        d.act(Act::OpenWith);
        assert_eq!((d.asks(), d.note().is_empty()), (vec![], false));
        // Su ruta sí se copia, y a la carpeta se la puede seguir mirando.
        d.keys("esc ctrl+shift+c");
        assert_eq!((d.asks(), d.note()), (vec![Ask::Text("\"C:\\uno\\raro.\"".into())], ""));
        d.keys("ctrl+space shift+f10");
        assert_eq!(d.asks(), [Ask::More { folder: r"C:\uno".into(), paths: vec![] }]);
        // Y si es una carpeta, no se entra ni se pega en ella.
        d.take(r"C:\uno\raro.");
        d.put(r"C:\uno\rara.", Thing { odd: true, is_folder: true, ..Thing::default() });
        d.arrive();
        d.keys("home enter");
        assert_eq!((d.path(), d.note().is_empty()), (r"C:\uno".into(), false));
        d.key("esc");
        d.act(Act::PasteIn);
        assert_eq!((d.asks(), d.note().is_empty()), (vec![], false));
    }

    // ---------------------------------------------------------------- la dirección

    #[test]
    fn se_escribe_a_donde_se_va() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.add(r"C:\otra carpeta", "x");
        for key in ["ctrl+l", "alt+d", "f4"] {
            d.key(key);
            assert_eq!((d.field(Field::Address), d.b.focus), (r"[C:\uno]".into(), Focus::Field(Field::Address)));
            d.key("esc");
            assert_eq!((d.field(Field::Address), d.b.focus), ("-".into(), Focus::List));
        }
        let mut to = |text: &str| {
            d.key("ctrl+l");
            d.write(text);
            d.key("enter");
            assert_eq!((d.field(Field::Address), d.b.focus), ("-".into(), Focus::List), "{text}");
            (d.path(), d.asks())
        };
        let asked = |path: &str, ask: Ask| (path.to_string(), vec![ask]);
        let own = |mut to: (String, Vec<Ask>)| {
            to.1.retain(|a| !matches!(a, Ask::Complete { .. }));
            to
        };
        assert_eq!(own(to("dos")).0, r"C:\uno\dos");
        assert_eq!(own(to("..")).0, r"C:\uno");
        assert_eq!(own(to("\"C:/otra carpeta/\"")).0, r"C:\otra carpeta");
        assert_eq!(own(to("%USERPROFILE%")).0, r"C:\Users\yo");
        assert_eq!(own(to(r"\")).0, r"C:\");
        let console = Ask::Console { kind: Some("cmd"), folder: r"C:\".into() };
        assert_eq!(own(to("cmd")), asked(r"C:\", console));
        let odd = Ask::Windows("shell:Downloads".into());
        assert_eq!(own(to("shell:Downloads")), asked(r"C:\", odd));
        // A un archivo no se va: se abre.
        assert_eq!(own(to(r"C:\uno\a.txt")), asked(r"C:\", Ask::Open(all(&[r"C:\uno\a.txt"]))));
        assert_eq!(own(to("   ")).0, r"C:\");
        // En el inicio, una consola se abre donde siempre.
        d.go("");
        d.key("ctrl+l");
        assert_eq!(d.field(Field::Address), "");
        d.write("wt");
        d.key("enter");
        assert_eq!(d.asks(), [Ask::Console { kind: Some("wt"), folder: r"C:\Users\yo".into() }]);
        // La misma, para volver a leerla.
        d.go(r"C:\uno");
        d.reads();
        d.keys("ctrl+l enter");
        assert_eq!(d.reads(), [r"C:\uno!"]);
        // Otra vez Ctrl+L lo elige todo sin borrarlo.
        d.key("ctrl+l");
        d.write("abc");
        d.key("ctrl+l");
        assert_eq!(d.field(Field::Address), "[abc]");
    }

    #[test]
    fn una_direccion_que_no_se_puede_ver() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.broken.insert(r"C:\no".into(), Trouble::Denied);
        d.broken.insert(r"\\pc\cosas".into(), Trouble::Away);
        let bad = [(r"C:\nada", Trouble::Missing), (r"C:\no", Trouble::Denied), (r"\\pc\cosas", Trouble::Away)];
        for (path, why) in bad {
            d.go(path);
            assert_eq!((d.path(), d.b.tab().trouble.clone()), (path.into(), Some(why)));
            assert_eq!((d.says(), d.b.can(&Act::Folder), d.b.can(&Act::Sort(By::Size))), ("".into(), false, false));
            // Ir otra vez a ella es volver a intentarlo.
            d.reads();
            d.go(path);
            assert_eq!(d.reads(), [format!("{path}!")]);
            d.key("alt+left");
            assert_eq!((d.path(), d.says(), d.b.tab().trouble.clone()), (r"C:\uno".into(), "a".into(), None));
        }
        // Si acaba estando, se ve sola.
        d.go(r"C:\nada");
        d.add(r"C:\nada", "algo");
        d.arrive();
        assert_eq!((d.says(), d.b.tab().trouble.clone()), ("algo".into(), None));
    }

    #[test]
    fn las_carpetas_que_podrian_ser() {
        let mut d = Desk::new(r"C:\uno", "dos/ doce/ dado/ duna.txt");
        d.put(r"C:\uno\dosis", Thing { is_folder: true, bits: HIDDEN, ..Thing::default() });
        d.key("ctrl+l");
        assert_eq!(d.hints(), [""; 0]);
        d.write(r"C:\uno\do");
        assert_eq!(d.hints(), [r"C:\uno\doce", r"C:\uno\dos"]);
        let asks = d.asks();
        let last = asks.last().unwrap();
        assert!(
            matches!(last, Ask::Complete { folder, start, .. } if folder == r"C:\uno" && start == "do"),
            "{last:?}"
        );
        // Se pasa por ellas y por lo que se había escrito.
        let around = [
            ("down", r"C:\uno\doce"),
            ("down", r"C:\uno\dos"),
            ("down", r"C:\uno\do"),
            ("up", r"C:\uno\dos"),
            ("up", r"C:\uno\doce"),
            ("up", r"C:\uno\do"),
        ];
        for (key, then) in around {
            d.key(key);
            assert_eq!((d.field(Field::Address), d.hints().len()), (then.into(), 2), "{key}");
        }
        assert_eq!(d.asks(), []);
        // Tab pone la marcada, o la primera, y ofrece lo que tiene dentro.
        d.add(r"C:\uno\dos", "mas/ menos/");
        d.keys("down down tab");
        assert_eq!((d.field(Field::Address), d.hints().len()), (r"C:\uno\dos\".into(), 2));
        d.key("tab");
        assert_eq!((d.field(Field::Address), d.hints()), (r"C:\uno\dos\mas\".into(), vec![]));
        d.key("tab");
        assert_eq!(d.field(Field::Address), r"C:\uno\dos\mas\");
        // Al ir con una marcada se va a ella.
        d.key("ctrl+l");
        d.write("d");
        assert_eq!(d.hints().len(), 3);
        d.keys("up enter");
        assert_eq!(d.path(), r"C:\uno\dos");
        // Y pulsando en ella.
        d.keys("alt+up ctrl+l");
        d.write("do");
        d.click(Act::Hint(0));
        assert_eq!((d.path(), d.b.focus, d.hints().len()), (r"C:\uno\doce".into(), Focus::List, 0));
        // Lo que se borra no deja las de antes.
        d.keys("alt+up ctrl+l");
        d.write("do");
        d.keys("ctrl+a delete");
        assert_eq!((d.field(Field::Address), d.hints().len()), ("".into(), 0));
        // Desde una unidad, lo que tiene.
        d.write(r"D:\");
        assert_eq!(d.hints().len(), 0);
        d.key("ctrl+a");
        d.write(r"C:");
        assert_eq!(d.hints(), [r"C:\Users", r"C:\uno"]);
    }

    #[test]
    fn no_mas_de_ocho_carpetas_y_solo_las_ultimas_que_se_piden() {
        let mut d = Desk::new(r"C:\uno", "a0/ a1/ a2/ a3/ a4/ a5/ a6/ a7/ a8/ a9/");
        d.key("ctrl+l");
        d.write("a");
        assert_eq!(d.hints().len(), HINTS);
        let turns = |d: &mut Desk| {
            let turn = |a: &Ask| if let Ask::Complete { turn, .. } = a { Some(*turn) } else { None };
            d.asks().iter().filter_map(turn).collect::<Vec<_>>()
        };
        let old = turns(&mut d)[0];
        d.write("1");
        assert_eq!(d.hints(), [r"C:\uno\a1"]);
        d.b.completed(old, all(&[r"C:\tarde"]));
        assert_eq!(d.hints(), [r"C:\uno\a1"]);
        // Las que lleguen con una marcada ya no se ponen.
        let now = turns(&mut d)[0];
        d.key("down");
        d.b.completed(now, all(&[r"C:\tarde"]));
        assert_eq!((d.hints(), d.field(Field::Address)), (vec![r"C:\uno\a1"], r"C:\uno\a1".into()));
        d.key("esc");
        d.b.completed(now, all(&[r"C:\tarde"]));
        assert_eq!(d.hints().len(), 0);
    }

    #[test]
    fn a_otro_equipo_no_se_le_pregunta_por_lo_que_se_escribe() {
        let mut d = Desk::new(r"C:\uno", "");
        d.add(r"\\pc\cosas", "fotos/ musica/");
        d.key("ctrl+l");
        d.write(r"\\pc\cosas\f");
        let is_far = |a: &Ask| matches!(a, Ask::Complete { folder, .. } if folder.starts_with(r"\\"));
        assert_eq!((d.asks().iter().any(is_far), d.hints().len()), (false, 0));
        d.key("enter");
        d.asks();
        // Estando en esa carpeta suya, sí.
        d.go(r"\\pc\cosas");
        d.key("ctrl+l");
        d.write(r"\\pc\cosas\f");
        assert_eq!(d.hints(), [r"\\pc\cosas\fotos"]);
        d.key("ctrl+a");
        d.asks();
        d.write(r"\\pc\otras\f");
        let asks = d.asks();
        assert!(asks.iter().all(|a| matches!(a, Ask::Complete { folder, .. } if folder == r"\\pc\cosas")), "{asks:?}");
        assert_eq!(d.hints().len(), 0);
    }

    #[test]
    fn se_escribe_desde_el_inicio() {
        let mut d = Desk::home();
        d.add(r"C:\uno", "a");
        d.key("ctrl+l");
        d.write(r"C:\uno");
        d.key("enter");
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "a".into()));
        // Tampoco desde aquí se le pregunta a otro equipo por un nombre a medio escribir.
        d.go("");
        d.key("ctrl+l");
        d.asks();
        d.write(r"\\equipo\car");
        assert_eq!(d.asks(), []);
    }

    /// Sin nada que ofrecer, las flechas no hacen nada.
    #[test]
    fn las_flechas_sin_carpetas_que_ofrecer() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.key("ctrl+l");
        d.write("zz");
        d.keys("home down up tab");
        assert!(d.hints().is_empty());
        d.write("X");
        assert_eq!(d.field(Field::Address), "Xzz");
    }

    /// Se va con Intro mientras se elige el texto con el ratón: el ratón ya no tiene nada cogido.
    #[test]
    fn al_irse_se_suelta_el_texto() {
        let mut d = Desk::new(r"C:\uno", "dos/ a");
        d.key("ctrl+l");
        d.write("dos");
        let on = d.place(&Act::Field(Field::Address));
        d.down(on, false, false);
        assert_ne!(d.b.grip, Grip::None);
        d.key("enter");
        assert_eq!((d.path(), &d.b.grip), (r"C:\uno\dos".into(), &Grip::None));
    }

    // ---------------------------------------------------------------- buscar

    #[test]
    fn buscar_en_la_carpeta() {
        let mut d = Desk::new(r"C:\uno", "pan/ canto.txt cosa.txt manta");
        for key in ["ctrl+f", "ctrl+b", "f3"] {
            d.key(key);
            assert_eq!(d.b.focus, Focus::Field(Field::Seek), "{key}");
            d.key("esc");
            assert_eq!(d.b.focus, Focus::List, "{key}");
        }
        d.vk(0xAA);
        d.write("an");
        assert_eq!((d.says(), d.field(Field::Seek)), ("pan canto.txt manta".into(), "an".into()));
        // Intro, Tab o la flecha llevan a lo que se ha encontrado.
        for key in ["enter", "tab", "down"] {
            d.key(key);
            assert_eq!((d.says(), d.b.focus), ("[pan*] canto.txt manta".into(), Focus::List), "{key}");
            d.key("ctrl+f");
            assert_eq!(d.field(Field::Seek), "[an]");
        }
        // Lo que ya estaba elegido no se cambia.
        d.keys("enter down ctrl+f enter");
        assert_eq!(d.says(), "pan [canto.txt*] manta");
        // Esc lo quita, y lo elegido sigue.
        d.key("esc");
        assert_eq!((d.says(), d.field(Field::Seek)), ("pan [canto.txt*] cosa.txt manta".into(), "".into()));
        // Y desde el propio campo.
        d.key("ctrl+f");
        d.write("cosa");
        assert_eq!(d.says(), "cosa.txt*");
        d.key("esc");
        assert_eq!((d.says(), d.b.focus), ("pan canto.txt cosa.txt* manta".into(), Focus::List));
        // Con nada encontrado no hay a dónde ir.
        d.key("ctrl+f");
        d.write("zzz");
        d.key("enter");
        assert_eq!((d.says(), d.b.focus), ("".into(), Focus::List));
    }

    #[test]
    fn lo_que_se_busca_es_de_cada_sitio() {
        let mut d = Desk::new(r"C:\uno", "pan/ vino");
        d.add(r"C:\uno\pan", "miga corteza");
        d.key("ctrl+f");
        d.write("pa");
        d.keys("enter enter");
        assert_eq!(
            (d.path(), d.says(), d.field(Field::Seek)),
            (r"C:\uno\pan".into(), "corteza miga".into(), "".into())
        );
        d.key("ctrl+f");
        d.write("mi");
        d.key("ctrl+t");
        assert_eq!(d.field(Field::Seek), "");
        d.key("ctrl+tab");
        assert_eq!((d.says(), d.field(Field::Seek)), ("miga".into(), "mi".into()));
        d.key("alt+left");
        assert_eq!((d.says(), d.field(Field::Seek)), ("[pan*]".into(), "pa".into()));
        d.key("alt+right");
        assert_eq!((d.says(), d.field(Field::Seek)), ("miga".into(), "mi".into()));
    }

    #[test]
    fn se_busca_mientras_se_abre() {
        let mut d = Desk::new(r"C:\uno", "dos/ das");
        d.add(r"C:\uno\dos", "mar monte mesa");
        d.slow = true;
        d.keys("home enter ctrl+f");
        d.write("m");
        d.write("o");
        // Lo que se ve es aún lo de antes, y no se toca.
        assert_eq!((d.says(), d.field(Field::Seek)), ("[dos*] das".into(), "mo".into()));
        d.key("enter");
        assert_eq!((d.says(), d.b.focus), ("[dos*] das".into(), Focus::List));
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Seek)), ("monte".into(), "mo".into()));
    }

    /// Mientras se busca se puede haber bajado la lista con la rueda.
    #[test]
    fn de_buscar_se_pasa_a_lo_primero_que_hay() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.key("ctrl+f");
        d.write("a");
        d.b.wheel(-20.0, 3.0, false, (500.0, 300.0), &d.kit());
        assert!(d.b.tab().roll.goal() > 1000.0);
        d.key("enter");
        assert_eq!((d.b.tab().pick.focus(), d.b.tab().roll.goal()), (Some(0), 0.0));
    }

    // ---------------------------------------------------------------- nombres

    pub fn renamed(from: &str, to: &str) -> Ask {
        Ask::Do(0, Job::Put(vec![(from.into(), route::join(route::parent(from).unwrap(), to))]))
    }

    pub fn made(folder: &str, name: &str, is_folder: bool) -> Ask {
        Ask::Do(0, Job::Make { path: route::join(folder, name), is_folder })
    }

    pub fn binned(paths: &[&str]) -> Ask {
        Ask::Do(0, Job::Bin(all(paths)))
    }

    #[test]
    fn cambiar_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "dos.x/ a.txt b.tar.gz c");
        // Se elige sin la extensión. Una carpeta no tiene.
        for (letter, then) in [("a", "[a].txt"), ("b", "[b.tar].gz"), ("c", "[c]"), ("d", "[dos.x]")] {
            d.wait(2.0);
            d.write(letter);
            d.key("f2");
            assert_eq!((d.field(Field::Name), d.b.focus), (then.into(), Focus::Field(Field::Name)));
            // Sin tocarlo no se hace nada.
            d.key("enter");
            assert_eq!((d.asks(), d.b.focus, d.field(Field::Name)), (vec![], Focus::List, "-".into()));
        }
        d.wait(2.0);
        d.write("a");
        d.key("f2");
        d.write("nuevo");
        assert_eq!(d.field(Field::Name), "nuevo.txt");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "nuevo.txt")]);
        assert_eq!((d.says(), d.b.focus), ("dos.x b.tar.gz c [nuevo.txt*]".into(), Focus::List));
        // Con Esc se deja como estaba, y borrándolo todo, también.
        for keys in ["delete esc", "ctrl+a delete enter", "ctrl+a space enter"] {
            d.key("f2");
            d.keys(keys);
            assert_eq!((d.asks(), d.says()), (vec![], "dos.x b.tar.gz c [nuevo.txt*]".into()), "{keys}");
        }
        // Los puntos y los espacios de detrás no cuentan. Solo cambiar las mayúsculas vale.
        d.key("f2");
        d.key("ctrl+a");
        d.write(" NUEVO.txt. ");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\nuevo.txt", "NUEVO.txt")]);
        // Sin nada elegido no hay a qué cambiárselo.
        d.act(Act::Unpick);
        d.key("f2");
        assert_eq!(d.b.focus, Focus::List);
    }

    #[test]
    fn de_varios_se_cambia_el_que_tiene_el_borde() {
        let mut d = Desk::new(r"C:\uno", "a b c d");
        d.keys("down shift+down shift+down f2");
        assert_eq!(d.field(Field::Name), "[c]");
        // Si no está elegido, el primero de los que sí.
        d.keys("esc ctrl+down f2");
        assert_eq!(d.field(Field::Name), "[a]");
    }

    #[test]
    fn el_nombre_nuevo_se_ve_al_momento() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("down f2");
        d.write("z");
        d.key("enter");
        // Windows aún no lo ha hecho.
        assert_eq!((d.b.label(0), d.b.label(1), d.says().as_str()), ("z", "b", "[a*] b c"));
        d.refuse(No::Name);
        assert_eq!((d.b.label(0), d.note()), ("a", "Windows no admite el nombre «z»"));
        // Ni se elige si acaba saliendo uno con ese nombre.
        d.key("down");
        d.add(r"C:\uno", "z");
        d.arrive();
        assert_eq!(d.says(), "a [b*] c z");

        // En otra pestaña con la misma carpeta sigue el de antes hasta que se lea.
        d.keys("home f2");
        d.write("y");
        d.key("enter");
        assert_eq!(d.b.label(0), "y");
        d.act(Act::Twin(d.id(0)));
        assert_eq!((d.b.at(), d.b.label(0)), (1, "a"));
        // Al volver a leer se ve lo que haya, si Windows ya ha acabado.
        d.key("ctrl+1");
        assert_eq!(d.b.label(0), "y");
        d.finish();
        assert_eq!(d.says(), "b c [y*] z");
    }

    /// Se le está cambiando otra vez cuando llega la lista con los nombres nuevos: se le sigue a él, y no a otro.
    #[test]
    fn a_cada_uno_se_le_sigue_por_su_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.slow = true;
        d.keys("home f2");
        d.write("x");
        d.keys("enter down f2");
        d.write("y");
        d.keys("enter f2");
        assert_eq!(d.field(Field::Name), "[y]");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("[y]".into(), "c x [y*]".into()));
        d.key("tab");
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
    }

    /// Mientras no se vuelve a leer la carpeta, lo que se pida de él va con el nombre nuevo.
    #[test]
    fn lo_que_se_pide_de_uno_recien_cambiado() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt c/");
        d.slow = true;
        d.keys("end f2");
        d.write("z");
        d.keys("enter ctrl+c");
        d.act(Act::CopyPaths);
        let z = || all(&[r"C:\uno\z.txt"]);
        let copied = Ask::Files { paths: z(), cut: false };
        assert_eq!(d.asks(), [renamed(r"C:\uno\b.txt", "z.txt"), copied, Ask::Text("\"C:\\uno\\z.txt\"".into())]);
        // Otra vez, sin esperar.
        d.key("f2");
        assert_eq!(d.field(Field::Name), "[z].txt");
        d.write("y");
        d.key("enter");
        d.act(Act::Exts);
        assert_eq!((d.asks(), d.b.label(2)), (vec![renamed(r"C:\uno\z.txt", "y.txt"), Ask::Prefs], "y"));
        // De varios seguidos, cada uno con el suyo. El que se acaba de poner a uno ya está cogido.
        d.keys("up f2");
        d.write("y");
        d.key("tab");
        assert_eq!((d.asks(), d.note()), (vec![], "Ya hay otro que se llama «y.txt» en la misma carpeta"));
        d.write("x");
        d.key("tab");
        d.key("esc");
        d.keys("ctrl+a delete");
        let gone = binned(&[r"C:\uno\c", r"C:\uno\yx.txt", r"C:\uno\y.txt"]);
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "yx.txt"), gone]);
        // Se puede volver al de antes, y ponerle a otro el que se ha quedado libre.
        let mut d = Desk::new(r"C:\uno", "a b");
        d.slow = true;
        for (key, name, then) in [
            ("home", "c", Some(renamed(r"C:\uno\a", "c"))),
            ("home", "A", Some(renamed(r"C:\uno\c", "A"))),
            ("home", "c", Some(renamed(r"C:\uno\A", "c"))),
            ("end", "a", Some(renamed(r"C:\uno\b", "a"))),
            ("end", "C", None),
        ] {
            d.keys(key);
            d.key("f2");
            d.write(name);
            d.key("enter");
            assert_eq!(d.asks(), then.into_iter().collect::<Vec<_>>(), "{name}");
        }
        assert_eq!(d.note(), "Ya hay otro que se llama «C» en la misma carpeta");
        // Una carpeta se abre por el nuevo.
        let mut d = Desk::new(r"C:\uno", "c/");
        d.slow = true;
        d.keys("home f2");
        d.write("d");
        d.keys("enter enter");
        assert_eq!((d.path(), d.lost.len()), (r"C:\uno\d".into(), 0));
    }

    #[test]
    fn los_nombres_que_no_valen() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.keys("down f2 ctrl+a");
        d.write("b");
        assert_eq!((d.field(Field::Name), d.note()), ("b".into(), ""));
        // Los signos que Windows no admite no se llegan a escribir.
        d.write(":");
        assert_eq!(d.field(Field::Name), "b");
        assert_eq!(d.note(), "Un nombre no puede llevar \\ / : * ? \" < > |");
        d.b.paste("?.t<x>t\n", &d.kit());
        assert_eq!(d.field(Field::Name), "b.txt");
        // Uno que ya está, uno de los de Windows y uno demasiado largo: se dice, y se sigue escribiendo.
        let long = "x".repeat(300);
        let bad = [
            ("B.TXT", "Ya hay otro que se llama «B.TXT» en la misma carpeta"),
            ("con", "Windows se reserva el nombre «con»"),
            (&long, "El nombre es demasiado largo"),
        ];
        for (name, why) in bad {
            d.key("ctrl+a");
            d.write(name);
            d.key("enter");
            assert_eq!((d.asks(), d.note(), d.b.focus), (vec![], why, Focus::Field(Field::Name)), "{name}");
            assert_eq!(d.field(Field::Name), name);
            d.key("tab");
            assert_eq!((d.asks(), d.b.focus), (vec![], Focus::Field(Field::Name)));
        }
        // Si se va a otra parte se queda el de antes.
        d.key("ctrl+a");
        d.write("nul");
        d.key("ctrl+f");
        assert_eq!((d.asks(), d.says(), d.field(Field::Name)), (vec![], "[a.txt*] b.txt".into(), "-".into()));
        assert_eq!(d.note(), "Windows se reserva el nombre «nul»");
    }

    #[test]
    fn irse_a_otra_parte_lo_da_por_bueno() {
        let ways: [fn(&mut Desk); 8] = [
            |d| d.key("ctrl+l"),
            |d| d.key("ctrl+f"),
            |d| d.key("ctrl+t"),
            |d| d.key("f10"),
            |d| d.go(r"C:\"),
            |d| d.click(Act::Item(1)),
            |d| d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit()),
            |d| d.act(Act::Properties(None)),
        ];
        for (n, way) in ways.into_iter().enumerate() {
            let mut d = Desk::new(r"C:\uno", "a b");
            d.keys("down f2");
            d.write("z");
            way(&mut d);
            d.serve();
            assert!(d.asks().contains(&renamed(r"C:\uno\a", "z")), "{n}");
            assert_eq!(d.field(Field::Name), "-", "{n}");
        }
    }

    #[test]
    fn con_la_extension_escondida_se_queda_la_que_tiene() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt c.jpg");
        d.key("ctrl+h");
        d.act(Act::Exts);
        assert_eq!((d.b.label(0), d.b.label(2)), ("a", "c"));
        d.asks();
        d.keys("down f2");
        assert_eq!(d.field(Field::Name), "[a]");
        d.write("b");
        d.key("enter");
        assert_eq!((d.asks(), d.note()), (vec![], "Ya hay otro que se llama «b.txt» en la misma carpeta"));
        d.key("ctrl+a");
        d.write("c.jpg");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\a.txt", "c.jpg.txt")]);
        assert_eq!(d.says(), "b.txt c.jpg [c.jpg.txt*]");
    }

    #[test]
    fn con_tab_se_pasa_al_siguiente() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("down f2");
        d.write("a1");
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name)), (vec![renamed(r"C:\uno\a", "a1")], "[b]".into()));
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name), d.says()), (vec![], "[c]".into(), "a1 b [c*]".into()));
        d.key("shift+tab");
        assert_eq!(d.field(Field::Name), "[b]");
        // En los extremos se acaba.
        d.keys("tab tab");
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.keys("home f2 shift+tab");
        assert_eq!((d.field(Field::Name), d.b.focus, d.asks()), ("-".into(), Focus::List, vec![]));
        // Si ese nombre lo cambia de puesto, el siguiente es el que lo era.
        d.keys("home f2");
        d.write("z");
        d.key("tab");
        assert_eq!((d.field(Field::Name), d.says()), ("[b]".into(), "[b*] c z".into()));
    }

    /// Borrarlo entero y dar a Entrar no hace nada, y tampoco es para quejarse.
    #[test]
    fn sin_ningun_nombre_se_queda_el_que_tenia() {
        for hides in [false, true] {
            let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
            if hides {
                d.act(Act::Exts);
                d.asks();
            }
            for name in ["", "  "] {
                d.keys("home f2 ctrl+a delete");
                d.write(name);
                d.key("enter");
                let now = (d.asks(), d.note().to_string(), d.says(), d.b.focus);
                assert_eq!(now, (vec![], String::new(), "[a.txt*] b.txt".into(), Focus::List), "{hides} «{name}»");
            }
        }
    }

    /// La lista con el nombre nuevo puede llegar antes de que Windows diga que ha acabado.
    #[test]
    fn el_del_nombre_nuevo_sigue_elegido() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("home f2");
        d.write("z");
        d.key("enter");
        d.drop(r"C:\uno\a");
        d.add(r"C:\uno", "z");
        d.arrive();
        assert_eq!(d.says(), "b c [z*]");
    }

    /// Lo que estaba a punto de quedar elegido no quita del que se está nombrando.
    #[test]
    fn mientras_se_nombra_uno_no_se_elige_otro() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.key("home");
        d.b.open(at(r"C:\uno"), vec!["c".into()], &d.kit());
        d.serve();
        d.key("f2");
        d.add(r"C:\uno", "c");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("[a]".into(), "[a*] b c".into()));
    }

    /// El que se está poniendo en otra pestaña no está cogido aquí.
    #[test]
    fn el_mismo_nombre_en_dos_pestanas() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.add(r"C:\dos", "b");
        d.frozen = true;
        d.keys("home f2");
        d.write("x");
        d.keys("enter ctrl+t");
        d.go(r"C:\dos");
        d.keys("home f2");
        d.write("x");
        d.key("enter");
        assert_eq!((d.asks(), d.note()), (vec![renamed(r"C:\uno\a", "x"), renamed(r"C:\dos\b", "x")], ""));
    }

    /// Lo que se lea para la de al lado no cambia el nombre que se está escribiendo en esta.
    #[test]
    fn un_nombre_cambia_en_otra_pestana() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.add(r"C:\dos", "a");
        d.slow = true;
        d.keys("home f2");
        d.write("x");
        d.key("enter");
        let (turn, place) = d.watched.clone().unwrap();
        d.slow = false;
        d.key("ctrl+t");
        d.go(r"C:\dos");
        d.keys("home f2");
        d.write("n");
        d.asks();
        d.b.read(turn, d.list_of(&place), &d.kit());
        d.arrive();
        assert_eq!(d.field(Field::Name), "n");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\dos\a", "n")]);
    }

    /// Con varios cambiados sin que se hayan vuelto a leer, los demás siguen contando.
    #[test]
    fn dos_no_se_llaman_igual_aunque_otro_haya_cambiado() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.slow = true;
        d.keys("home f2");
        d.write("z");
        d.keys("enter down f2");
        d.write("c");
        d.key("enter");
        assert_eq!(
            (d.asks(), d.note()),
            (vec![renamed(r"C:\uno\a", "z")], "Ya hay otro que se llama «c» en la misma carpeta")
        );
    }

    #[test]
    fn con_tab_en_el_ultimo_se_acaba() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.keys("end f2");
        d.write("c");
        d.key("tab");
        assert_eq!((d.asks(), d.field(Field::Name)), (vec![renamed(r"C:\uno\b", "c")], "-".into()));
        assert_eq!((d.says(), d.b.focus), ("a [c*]".into(), Focus::List));
    }

    /// En iconos se ve entero, y no solo el renglón en el que se escribe.
    #[test]
    fn el_que_se_nombra_se_ve_entero() {
        let mut d = Desk::new(r"C:\uno", "");
        (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.keys("ctrl+shift+1 home");
        d.b.wheel(-1.0, 3.0, false, (500.0, 300.0), &d.kit());
        assert!(d.b.tab().roll.goal() > 0.0);
        d.moves = true;
        d.key("f2");
        // De una vez: ya se está escribiendo en él.
        let roll = &d.b.tab().roll;
        assert_eq!((roll.goal(), roll.moves(d.now)), (0.0, false));
    }

    #[test]
    fn la_carpeta_cambia_mientras_se_escribe_un_nombre() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.keys("end f2");
        d.write("nue");
        d.add(r"C:\uno", "0 1 2");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.says()), ("nue".into(), "0 1 2 a b [c*]".into()));
        d.write("vo");
        d.key("enter");
        assert_eq!(d.asks(), [renamed(r"C:\uno\c", "nuevo")]);
        // Si lo borran, no hay nada que cambiar.
        d.keys("home f2");
        d.write("x");
        d.take(r"C:\uno\0");
        d.arrive();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.key("enter");
        assert!(!d.asks().iter().any(|a| matches!(a, Ask::Do(_, Job::Put(_)))));
        // Tampoco si se va la carpeta entera: el nombre no es para nada de la de encima.
        d.keys("home f2");
        d.write("x");
        d.slow = true;
        d.take(r"C:\uno");
        d.answer();
        assert_eq!((d.field(Field::Name), d.b.focus), ("-".into(), Focus::List));
        d.serve();
        assert_eq!(d.path(), r"C:\");
        d.key("enter");
        d.arrive();
        assert_eq!((d.asks(), d.path()), (vec![], r"C:\".into()));
    }

    // ---------------------------------------------------------------- crear

    #[test]
    fn crear_y_ponerle_nombre() {
        let mut d = Desk::new(r"C:\uno", "a z");
        d.key("ctrl+shift+n");
        assert_eq!(d.asks(), [made(r"C:\uno", "Nueva carpeta", true)]);
        assert_eq!((d.says(), d.field(Field::Name)), ("[Nueva carpeta*] a z".into(), "[Nueva carpeta]".into()));
        d.write("fotos");
        d.key("enter");
        assert_eq!((d.asks(), d.says()), (vec![renamed(r"C:\uno\Nueva carpeta", "fotos")], "[fotos*] a z".into()));
        // Si ya la hay, con un número.
        d.keys("ctrl+shift+n enter ctrl+shift+n enter");
        let name = "Nueva carpeta (2)";
        assert_eq!(d.asks(), [made(r"C:\uno", "Nueva carpeta", true), made(r"C:\uno", name, true)]);
        d.act(Act::Text);
        assert_eq!(d.asks(), [made(r"C:\uno", "Nuevo documento de texto.txt", false)]);
        assert_eq!(d.field(Field::Name), "[Nuevo documento de texto].txt");
        // Aunque se esté buscando otra cosa: si no, no se vería.
        d.keys("esc ctrl+f");
        d.write("z");
        d.keys("enter ctrl+shift+n");
        assert_eq!((d.field(Field::Name), d.field(Field::Seek)), ("[Nueva carpeta (3)]".into(), "".into()));
    }

    /// El que Windows no deja cambiar se sigue llamando como antes de pedirlo, y los demás, como estén.
    #[test]
    fn el_que_no_se_puede_cambiar_sigue_como_estaba() {
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.slow = true;
        let call = |d: &mut Desk, key: &str, name: &str| {
            d.keys(&format!("{key} f2"));
            d.write(name);
            d.key("enter");
            (0..3).map(|i| d.b.label(i).to_string()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(call(&mut d, "home", "x"), "x b c");
        assert_eq!(call(&mut d, "down", "y"), "x y c");
        d.refuses = true;
        assert_eq!((call(&mut d, "home", "z"), d.note()), ("x y c".into(), "Windows no admite el nombre «z»"));
        d.refuses = true;
        assert_eq!(call(&mut d, "end", "z"), "x y c");
        d.asks();
        d.keys("ctrl+a ctrl+c");
        assert_eq!(d.asks(), [Ask::Files { paths: all(&[r"C:\uno\x", r"C:\uno\y", r"C:\uno\c"]), cut: false }]);
    }

    #[test]
    fn si_no_se_puede_crear() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.frozen = true;
        d.keys("down ctrl+shift+n");
        assert_eq!((d.says(), d.field(Field::Name)), ("[a*] b".into(), "-".into()));
        d.refuse(No::Name);
        assert_eq!(d.note(), "Windows no admite el nombre «Nueva carpeta»");
        d.put(r"C:\uno\Nueva carpeta", Thing { is_folder: true, ..Thing::default() });
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("Nueva carpeta [a*] b".into(), "-".into()));
        // Si mientras tanto se elige otra cosa, se respeta.
        d.key("ctrl+shift+n");
        d.key("down");
        d.put(r"C:\uno\Nueva carpeta (2)", Thing { is_folder: true, ..Thing::default() });
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("Nueva carpeta Nueva carpeta (2) a [b*]".into(), "-".into()));
        // Si se ha puesto a escribir en otra parte, tampoco se le quita de allí.
        for (key, focus) in [
            ("ctrl+l", Focus::Field(Field::Address)),
            ("ctrl+f", Focus::Field(Field::Seek)),
            ("shift+tab", Focus::Side(0)),
        ] {
            let mut d = Desk::new(r"C:\uno", "a b");
            d.frozen = true;
            d.key("ctrl+shift+n");
            d.keys(key);
            d.put(r"C:\uno\Nueva carpeta", Thing { is_folder: true, ..Thing::default() });
            d.arrive();
            assert_eq!((d.b.focus, d.field(Field::Name)), (focus, "-".into()), "{key}");
            assert_eq!(d.says(), "[Nueva carpeta*] a b");
        }
        // Y si se va a otra pestaña, no se le pone nombre a nada de ella.
        d.key("ctrl+shift+n");
        d.key("ctrl+t");
        d.put(r"C:\uno\Nueva carpeta (3)", Thing { is_folder: true, ..Thing::default() });
        d.key("ctrl+w");
        assert_eq!((d.path(), d.field(Field::Name)), (r"C:\uno".into(), "-".into()));
    }

    /// Lo que se crea puede tardar en verse. Mientras, no se le cambia el nombre a otro.
    #[test]
    fn lo_creado_se_espera() {
        let mut d = Desk::new(r"C:\uno", "a b");
        let new = |d: &mut Desk| d.put(r"C:\uno\Nueva carpeta", Thing { is_folder: true, ..Thing::default() });
        d.frozen = true;
        d.keys("home ctrl+shift+n");
        d.add(r"C:\uno", "c");
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("[a*] b c".into(), "-".into()));
        new(&mut d);
        d.arrive();
        assert_eq!(d.field(Field::Name), "[Nueva carpeta]");
        // Si mientras se elige otra cosa, ya no, aunque después se elija.
        let mut d = Desk::new(r"C:\uno", "a b c");
        d.frozen = true;
        d.keys("ctrl+shift+n end");
        new(&mut d);
        d.arrive();
        d.key("home");
        d.add(r"C:\uno", "d");
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("[Nueva carpeta*] a b c d".into(), "-".into()));
    }

    /// Ni a la que se llama igual en otra parte.
    #[test]
    fn lo_creado_es_de_su_carpeta() {
        let mut d = Desk::new(r"C:\uno\Nueva carpeta", "a");
        d.slow = true;
        d.keys("ctrl+shift+n alt+up");
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("[Nueva carpeta*]".into(), "-".into()));
        // Ni aunque desaparezca, y en la de encima haya otra que se llame como la que se iba a crear.
        let mut d = Desk::new(r"C:\uno\dos", "a");
        d.put(r"C:\uno\Nueva carpeta", Thing { is_folder: true, ..Thing::default() });
        (d.slow, d.frozen) = (true, true);
        d.key("ctrl+shift+n");
        d.take(r"C:\uno\dos");
        d.act(Act::Again);
        (0..3).for_each(|_| d.arrive());
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "Nueva carpeta".into()));
        d.b.open(at(r"C:\uno"), vec!["Nueva carpeta".into()], &d.kit());
        d.arrive();
        assert_eq!((d.says(), d.field(Field::Name)), ("[Nueva carpeta*]".into(), "-".into()));
    }

    #[test]
    fn se_crea_y_se_nombra_desde_cualquier_parte() {
        for from in ["ctrl+f", "ctrl+l", "tab"] {
            let mut d = Desk::new(r"C:\uno", "a");
            d.keys(from);
            d.key("ctrl+shift+n");
            assert_eq!(d.field(Field::Name), "[Nueva carpeta]", "{from}");
        }
    }

    // ---------------------------------------------------------------- lo que ya no está

    #[test]
    fn si_se_borra_la_carpeta_que_se_ve() {
        let mut d = Desk::new(r"C:\uno\dos\tres", "a");
        d.add(r"C:\uno", "x");
        d.act(Act::Beside(at(r"C:\uno\dos")));
        d.take(r"C:\uno\dos");
        d.reads();
        d.arrive();
        // La de encima más cercana que se deje ver.
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "x".into()));
        assert_eq!(d.reads(), [r"C:\uno\dos", r"C:\uno"]);
        assert!(!d.b.can(&Act::Back), "no es un sitio al que volver");
        // En la que estaba detrás se dice, porque a ella se quiere ir.
        d.key("ctrl+tab");
        assert_eq!((d.path(), d.b.tab().trouble.clone()), (r"C:\uno\dos".into(), Some(Trouble::Missing)));
        // Si se va la unidad, el inicio.
        let mut d = Desk::new(r"D:\cosas", "a");
        d.take(r"D:\");
        d.arrive();
        assert_eq!((d.path(), d.b.tab().trouble.clone()), ("inicio".into(), None));
    }

    #[test]
    fn a_un_archivo_no_se_va() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.key("end");
        d.go(r"C:\uno\a.txt");
        assert_eq!((d.asks(), d.path()), (vec![Ask::Open(all(&[r"C:\uno\a.txt"]))], r"C:\uno".into()));
        assert_eq!((d.says(), d.b.can(&Act::Back)), ("a.txt [b.txt*]".into(), false));
        // En una pestaña nueva no hay dónde quedarse: su carpeta, con él elegido.
        d.act(Act::Beside(at(r"C:\uno\a.txt")));
        d.key("ctrl+tab");
        assert_eq!((d.asks(), d.path(), d.says()), (vec![], r"C:\uno".into(), "[a.txt*] b.txt".into()));
        let d = Desk::with(Prefs::default(), &[(r"C:\uno", "a.txt b.txt")], &[r"C:\uno\b.txt"]);
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "a.txt [b.txt*]".into()));
    }

    /// Tras abrir un archivo desde la dirección, se sigue pendiente de la carpeta en la que se está.
    #[test]
    fn despues_de_abrir_un_archivo_todo_sigue() {
        let mut d = Desk::new(r"C:\uno", "a.txt b");
        d.key("ctrl+f");
        d.write("a");
        d.key("ctrl+l");
        d.write("a.txt");
        d.key("enter");
        assert_eq!((d.path(), d.says(), d.field(Field::Seek)), (r"C:\uno".into(), "a.txt".into(), "a".into()));
        d.add(r"C:\uno", "ala");
        d.arrive();
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "a.txt ala".into()));
    }

    // ---------------------------------------------------------------- cómo se ve

    fn sizes() -> Desk {
        let mut d = Desk::new(r"C:\uno", "");
        for (name, size) in [("a.txt", 30), ("b.jpg", 10), ("c.txt", 20)] {
            d.put(&format!(r"C:\uno\{name}"), Thing { size, ..Thing::default() });
        }
        d.arrive();
        d
    }

    #[test]
    fn ordenar_por_una_columna() {
        let mut d = sizes();
        d.key("end");
        let clicks = [
            // La fecha y el tamaño, de más a menos; el nombre y el tipo, al revés. Otra vez, dar la vuelta.
            (Act::Sort(By::Size), "a.txt [c.txt*] b.jpg"),
            (Act::Sort(By::Size), "b.jpg [c.txt*] a.txt"),
            (Act::Sort(By::Name), "a.txt b.jpg [c.txt*]"),
            (Act::Sort(By::Name), "[c.txt*] b.jpg a.txt"),
            (Act::Sort(By::Kind), "b.jpg a.txt [c.txt*]"),
            (Act::Sort(By::Changed), "a.txt b.jpg [c.txt*]"),
            (Act::Rising(true), "a.txt b.jpg [c.txt*]"),
            (Act::Group(Some(By::Kind)), "b.jpg a.txt [c.txt*]"),
            (Act::Group(None), "a.txt b.jpg [c.txt*]"),
        ];
        for (act, then) in clicks {
            d.act(act.clone());
            assert_eq!((d.says().as_str(), d.asks()), (then, vec![Ask::Prefs]), "{act:?}");
        }
        let form = d.b.tab().form;
        assert_eq!(form.order, Order { by: By::Changed, up: true, group: None });
        // Se recuerda, y solo de esa carpeta.
        d.go(r"C:\");
        assert_eq!(d.b.tab().form, tab::Form::default());
        d.key("alt+left");
        assert_eq!(d.b.tab().form, form);
        assert_eq!(d.asks(), []);
        // Lo que no cambia nada no se vuelve a guardar.
        d.act(Act::Rising(true));
        assert_eq!(d.asks(), []);
    }

    #[test]
    fn ver_en_iconos_y_en_filas() {
        let mut d = sizes();
        let views = [
            ("ctrl+shift+1", View::Icons(256)),
            ("ctrl+shift+2", View::Icons(96)),
            ("ctrl+shift+3", View::Icons(48)),
            ("ctrl+shift+4", View::Rows),
            ("ctrl+shift+7", View::Icons(64)),
            ("ctrl+shift+5", View::Rows),
            ("ctrl+plus", View::Icons(48)),
            ("ctrl+plus", View::Icons(64)),
            ("ctrl+shift+plus", View::Icons(96)),
            ("ctrl+minus", View::Icons(64)),
            ("ctrl+shift+8", View::Rows),
        ];
        for (key, then) in views {
            d.key(key);
            assert_eq!((d.b.tab().form.view, d.asks()), (then, vec![Ask::Prefs]), "{key}");
        }
        d.key("ctrl+minus");
        assert_eq!((d.b.tab().form.view, d.asks()), (View::Rows, vec![]));
        // En iconos, a los lados se pasa de uno a otro.
        d.keys("ctrl+shift+2 down right");
        assert_eq!(d.says(), "a.txt [b.jpg*] c.txt");
        d.key("left");
        assert_eq!(d.says(), "[a.txt*] b.jpg c.txt");
        // Todas como esta.
        d.act(Act::Same);
        d.go(r"D:\");
        assert_eq!(d.b.tab().form.view, View::Icons(96));
    }

    #[test]
    fn lo_oculto_las_extensiones_y_las_columnas() {
        let mut d = sizes();
        d.put(r"C:\uno\.git", Thing { is_folder: true, bits: HIDDEN, ..Thing::default() });
        d.arrive();
        d.key("down");
        assert_eq!(d.says(), "[a.txt*] b.jpg c.txt");
        d.key("ctrl+h");
        assert_eq!((d.says(), d.asks()), (".git [a.txt*] b.jpg c.txt".into(), vec![Ask::Prefs]));
        d.key("ctrl+h");
        assert_eq!((d.says(), d.asks()), ("[a.txt*] b.jpg c.txt".into(), vec![Ask::Prefs]));
        d.act(Act::Exts);
        assert_eq!((d.asks(), d.b.label(0)), (vec![Ask::Prefs], "a"));
        d.act(Act::Exts);
        assert_eq!(d.b.label(0), "a.txt");
        d.asks();
        let on = |d: &Desk| d.b.prefs.columns.get(By::Size).unwrap().on;
        d.act(Act::Column(By::Size));
        assert_eq!((on(&d), d.asks()), (false, vec![Ask::Prefs]));
        d.act(Act::Column(By::Size));
        assert!(on(&d));
        // Lo que cambia otra ventana se ve en esta.
        let mut prefs = Prefs::default();
        prefs.turn_hidden(d.b.here.show);
        d.b.adjust(prefs, &d.kit());
        assert_eq!(d.says(), ".git [a.txt*] b.jpg c.txt");
        d.asks();
        d.key("f11");
        assert_eq!(d.asks(), [Ask::Full]);
    }

    #[test]
    fn todas_las_carpetas_asi_se_guarda() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.act(Act::Same);
        assert_eq!(d.asks(), [Ask::Prefs]);
    }

    // ---------------------------------------------------------------- el panel de al lado

    #[test]
    fn el_panel_con_el_teclado() {
        let mut d = Desk::new(r"C:\Users\yo\Documents", "a b");
        let spot = |d: &Desk| match d.b.focus {
            Focus::Side(n) => d.b.spots()[n].name.clone(),
            _ => "-".into(),
        };
        let names: Vec<_> = d.b.spots().iter().map(|s| s.name.clone()).collect();
        let want = "Inicio Descargas Documentos OneDrive Windows_(C:) Datos_(D:) Red Papelera";
        assert_eq!(names.iter().map(|n| n.replace(' ', "_")).collect::<Vec<_>>().join(" "), want);
        // Se empieza por el sitio en el que se está.
        for key in ["tab", "f6"] {
            d.key(key);
            assert_eq!(spot(&d), "Documentos", "{key}");
            d.key(key);
            assert_eq!(spot(&d), "-", "{key}");
        }
        d.key("tab");
        let moves = [
            ("down", "OneDrive"),
            ("up", "Documentos"),
            ("home", "Inicio"),
            ("up", "Inicio"),
            ("end", "Papelera"),
            ("down", "Papelera"),
            ("pageup", "Inicio"),
            ("pagedown", "Papelera"),
        ];
        for (key, then) in moves {
            d.key(key);
            assert_eq!(spot(&d), then, "{key}");
        }
        d.write("des");
        assert_eq!(spot(&d), "Descargas");
        d.key("enter");
        assert_eq!((d.path(), spot(&d)), (r"C:\Users\yo\Downloads".into(), "-".into()));
        // Lo que no es una carpeta lo abre Windows, y se sigue donde se estaba.
        d.key("tab");
        assert_eq!(d.b.aim_here(), Some(Menu::Place(at(r"C:\Users\yo\Downloads"))));
        d.keys("end space");
        assert_eq!((d.asks(), spot(&d)), (vec![Ask::Windows("shell:RecycleBinFolder".into())], "Papelera".into()));
        assert_eq!(d.b.aim_here(), None);
        d.key("esc");
        assert_eq!(spot(&d), "-");
        // Con Ctrl, en otra pestaña; con Mayús, en otra ventana.
        d.keys("tab down ctrl+enter shift+enter");
        assert_eq!((d.names(), spot(&d)), ("[Descargas] Documentos".into(), "Documentos".into()));
        assert_eq!(d.asks(), [Ask::Window(at(r"C:\Users\yo\Documents"))]);
        d.key("esc");
        // Escondido no se puede ir a él.
        d.keys("tab ctrl+shift+b");
        assert_eq!((spot(&d), d.asks()), ("-".into(), vec![Ask::Prefs]));
        d.key("tab");
        assert_eq!(spot(&d), "-");
        // Ni si no cabe.
        d.key("ctrl+shift+b");
        d.key("tab");
        d.room.0 = 500.0;
        d.step();
        assert_eq!(spot(&d), "-");
    }

    #[test]
    fn el_panel_con_una_unidad_menos() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.keys("tab end");
        d.b.set_drives(vec![]);
        // El sitio en el que se estaba ya no es de los que hay.
        assert_eq!(d.b.aim_here(), None);
        d.draw();
        d.key("up");
        assert_eq!(d.b.focus, Focus::Side(5));
        d.keys("end enter");
        assert_eq!(d.asks(), [Ask::Windows("shell:RecycleBinFolder".into())]);
    }

    #[test]
    fn poner_y_quitar_del_panel() {
        let mut d = Desk::home();
        d.add(r"C:\uno", "a");
        d.reads();
        d.act(Act::Pin(r"C:\uno".into(), true));
        assert_eq!((d.asks(), d.reads()), (vec![Ask::Prefs], all(&["inicio"])));
        assert_eq!(d.says(), r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\uno C:\ D:\");
        assert_eq!(d.b.spots()[3].name, "uno");
        d.go(r"C:\uno");
        d.reads();
        d.act(Act::Pin(r"C:\Users\yo\Downloads".into(), false));
        assert_eq!((d.asks(), d.reads()), (vec![Ask::Prefs], all(&[])));
        assert_eq!(d.b.spots()[1].name, "Documentos");
    }

    #[test]
    fn sus_teclas_no_son_para_los_archivos() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.b.set_copied(&[], true);
        d.keys("ctrl+a tab");
        let keys = "delete shift+delete ctrl+d f2 ctrl+x ctrl+c ctrl+v ctrl+a alt+enter shift+f10 ctrl+shift+c \
                    shift+insert";
        d.keys(keys);
        assert_eq!((d.asks(), d.says()), (vec![], "[a.txt] [b.txt]".into()));
        assert!(matches!(d.b.focus, Focus::Side(_)));
        // Ni las letras.
        d.write("b");
        assert_eq!(d.says(), "[a.txt] [b.txt]");
        // Lo demás, sí.
        d.key("ctrl+t");
        assert_eq!(d.names(), "uno [Inicio]");
    }

    /// Un lector de tarjetas vacío no mide nada.
    #[test]
    fn una_unidad_que_no_mide_nada() {
        let mut d = Desk::home();
        let drive = |total| Drive { path: r"E:\".into(), name: "E".into(), disk: Disk::Disc, used: 0, total };
        d.b.set_drives(vec![drive(0), drive(1)]);
        let used: Vec<_> = d.b.spots().iter().filter(|s| s.name == "E").map(|s| s.used).collect();
        assert_eq!(used, [None, Some(0.0)]);
    }

    /// En un panel que no cabe, el sitio al que se va con las teclas siempre se ve.
    #[test]
    fn el_panel_corre_hasta_donde_se_esta() {
        let mut d = Desk::new(r"D:\", "a");
        d.room.1 = 320.0;
        d.step();
        let is_seen = |d: &mut Desk| {
            let Focus::Side(at) = d.b.focus else { panic!("{:?}", d.b.focus) };
            let act = d.b.spots()[at].act.clone();
            d.find(&act).is_some_and(|r| r.h > 29.0)
        };
        for key in ["tab", "home", "end", "up", "pageup", "end"] {
            d.key(key);
            assert!(is_seen(&mut d), "{key}");
        }
    }

    /// Dos teclas pueden llegar juntas, antes de que se vuelva a colocar nada.
    #[test]
    fn a_un_panel_que_no_esta_no_se_va() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.key("ctrl+shift+b");
        d.b.key(TAB, false, false, false, &d.kit());
        d.b.key(DOWN, false, false, false, &d.kit());
        assert_eq!(d.says(), "[a*] b");
    }

    // ---------------------------------------------------------------- el inicio

    #[test]
    fn en_el_inicio_no_se_toca_nada() {
        let mut d = Desk::home();
        d.recent = all(&[r"C:\cosas\a.txt"]);
        d.add(r"C:\cosas", "a.txt b.txt");
        d.b.set_copied(&[], true);
        d.arrive();
        assert_eq!(d.says(), r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\ D:\ C:\cosas\a.txt");
        let form = d.b.tab().form;
        d.key("ctrl+a");
        let no = "delete shift+delete ctrl+d f2 ctrl+x ctrl+c ctrl+v ctrl+shift+n ctrl+plus ctrl+shift+1 shift+f10";
        d.keys(no);
        let acts = [Act::Sort(By::Size), Act::Group(None), Act::Same, Act::Column(By::Size), Act::Console(None)];
        acts.into_iter().for_each(|a| d.act(a));
        assert_eq!((d.asks(), d.b.tab().form, d.field(Field::Name)), (vec![], form, "-".into()));
        // Copiar vale, pero no una unidad entera.
        d.keys("end ctrl+c");
        assert_eq!(d.asks(), [Ask::Files { paths: all(&[r"C:\cosas\a.txt"]), cut: false }]);
        d.keys("enter alt+enter ctrl+shift+c");
        let path = r"C:\cosas\a.txt";
        let want = [Ask::Open(all(&[path])), Ask::Properties(all(&[path])), Ask::Text(format!("\"{path}\""))];
        assert_eq!(d.asks(), want);
        // De lo último que se ha usado se puede ver su carpeta.
        d.act(Act::Show(path.into()));
        assert_eq!((d.path(), d.says()), (r"C:\cosas".into(), "[a.txt*] b.txt".into()));
        d.key("alt+left");
        d.keys("home enter");
        assert_eq!(d.path(), r"C:\Users\yo\Downloads");
    }

    #[test]
    fn los_archivos_recientes() {
        let mut d = Desk::home();
        let none = r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\ D:\";
        d.recent = all(&[r"C:\cosas\a.txt", r"C:\cosas\b.txt", r"C:\cosas\c.txt"]);
        d.arrive();
        let titles = |d: &Desk| d.b.tab().shown.groups.iter().map(|g| g.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&d), ["Ancladas", "Unidades", "Recientes"]);
        // Se quitan de ahí, y nada más. De lo que no es uno de ellos no hay nada que quitar.
        assert!(!d.b.can(&Act::Forget));
        d.keys("end shift+left");
        d.act(Act::Forget);
        let paths = all(&[r"C:\cosas\b.txt", r"C:\cosas\c.txt"]);
        assert_eq!(d.asks(), [Ask::Forget { paths, stars: false }]);
        assert_eq!(d.says(), format!(r"{none} C:\cosas\a.txt*"));
        d.key("ctrl+a");
        assert!(!d.b.can(&Act::Forget));
        d.go(r"C:\Users\yo");
        d.key("home");
        assert!(!d.b.can(&Act::Forget));
        // Se pueden dejar de ver, y así no sale ni su título.
        d.go("");
        d.reads();
        d.act(Act::Recent);
        assert_eq!((d.asks(), d.reads(), d.says()), (vec![Ask::Prefs], all(&["inicio"]), none.into()));
        assert_eq!(titles(&d), ["Ancladas", "Unidades"]);
        d.act(Act::Recent);
        assert_eq!((d.asks(), d.says()), (vec![Ask::Prefs], format!(r"{none} C:\cosas\a.txt")));
        // Mientras no se toque, como en Windows.
        d.b.here.recent = false;
        d.arrive();
        assert_eq!(d.says(), none);
        d.act(Act::Recent);
        assert_eq!(d.says(), format!(r"{none} C:\cosas\a.txt"));
    }

    /// Los archivos que se han puesto entre los favoritos en el explorador de Windows.
    #[test]
    fn los_archivos_favoritos() {
        let mut d = Desk::home();
        let none = r"C:\Users\yo\Downloads C:\Users\yo\Documents C:\ D:\";
        d.stars = all(&[r"C:\cosas\z.txt", r"C:\cosas\b.txt"]);
        d.recent = all(&[r"C:\cosas\a.txt"]);
        d.arrive();
        assert_eq!(d.says(), format!(r"{none} C:\cosas\z.txt C:\cosas\b.txt C:\cosas\a.txt"));
        let titles: Vec<_> = d.b.tab().shown.groups.iter().map(|g| (g.title.as_str(), g.from)).collect();
        assert_eq!(titles, [("Ancladas", 0), ("Unidades", 2), ("Favoritos", 4), ("Recientes", 6)]);
        // No se quitan a la vez de una lista y de la otra.
        d.keys("end shift+left");
        assert!(!d.b.can(&Act::Forget));
        d.keys("end left shift+left");
        assert_eq!(d.b.tab().picked(), [r"C:\cosas\z.txt", r"C:\cosas\b.txt"]);
        d.act(Act::Forget);
        let paths = all(&[r"C:\cosas\z.txt", r"C:\cosas\b.txt"]);
        assert_eq!((d.asks(), d.stars.len()), (vec![Ask::Forget { paths, stars: true }], 0));
        // Los que se ponen se ven aunque no salgan los recientes.
        d.stars = all(&[r"C:\cosas\b.txt"]);
        d.act(Act::Recent);
        assert_eq!(d.says(), format!(r"{none}* C:\cosas\b.txt"));
    }

    /// De lo que no hay nada no sale tampoco el título.
    #[test]
    fn el_inicio_sin_nada_anclado() {
        let mut d = Desk::home();
        for path in d.b.here.pins.clone() {
            d.act(Act::Pin(path, false));
        }
        let titles: Vec<_> = d.b.tab().shown.groups.iter().map(|g| (g.title.as_str(), g.from)).collect();
        assert_eq!((d.says().as_str(), titles), (r"C:\ D:\", vec![("Unidades", 0)]));
    }

    // ---------------------------------------------------------------- pedirle cosas a Windows

    #[test]
    fn el_menu_de_windows_en_el_inicio() {
        let mut d = Desk::home();
        d.recent = vec![r"C:\uno\a.txt".into()];
        d.act(Act::Again);
        d.key("shift+f10");
        assert_eq!(d.asks(), [], "el inicio no es una carpeta");
        // En el de una unidad están «Expulsar» y «Formatear».
        d.keys("home right right shift+f10");
        assert_eq!(d.asks(), [Ask::More { folder: r"C:\".into(), paths: all(&[r"C:\"]) }]);
        d.keys("end shift+f10");
        assert_eq!(d.asks(), [Ask::More { folder: r"C:\uno".into(), paths: all(&[r"C:\uno\a.txt"]) }]);
        // De varias a la vez, no: cada una es de un sitio.
        d.keys("ctrl+a shift+f10");
        assert_eq!(d.asks(), []);
    }

    #[test]
    fn con_los_archivos_elegidos() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.txt");
        let (one, two) = (all(&[r"C:\uno\a.txt"]), all(&[r"C:\uno\a.txt", r"C:\uno\b.txt"]));
        d.write("a");
        let mut key = |key: &str| {
            d.key(key);
            d.asks()
        };
        assert_eq!(key("ctrl+v"), [], "no hay nada que pegar");
        assert_eq!(key("ctrl+c"), [Ask::Files { paths: one.clone(), cut: false }]);
        assert_eq!(key("ctrl+insert"), [Ask::Files { paths: one.clone(), cut: false }]);
        key("shift+down");
        assert_eq!(key("ctrl+x"), [Ask::Files { paths: two.clone(), cut: true }]);
        assert_eq!(key("ctrl+shift+c"), [Ask::Text("\"C:\\uno\\a.txt\"\r\n\"C:\\uno\\b.txt\"".into())]);
        assert_eq!(key("alt+enter"), [Ask::Properties(two.clone())]);
        assert_eq!(key("shift+f10"), [Ask::More { folder: r"C:\uno".into(), paths: two.clone() }]);
        assert_eq!(key("ctrl+z"), [], "no hay nada que deshacer");
        assert_eq!(key("ctrl+n"), [Ask::Window(at(r"C:\uno"))]);
        assert_eq!(key("f10"), [Ask::Menu(Menu::More)]);
        for (spanish, title) in [(true, "2 archivos"), (false, "2 files")] {
            d.b.here.spanish = spanish;
            d.act(Act::Share);
            assert_eq!(d.asks(), [Ask::Share { paths: two.clone(), title: title.into() }]);
        }
        d.b.here.spanish = true;
        d.clip = None;
        let mut key = |key: &str| {
            d.key(key);
            d.asks()
        };
        assert_eq!(key("ctrl+v"), [Ask::Paste(r"C:\uno".into())]);
        assert_eq!(key("shift+insert"), [Ask::Paste(r"C:\uno".into())]);
        for redo in ["ctrl+y", "ctrl+shift+z"] {
            d.b.deeds = Deeds::fake(["mover", "copiar"]);
            let mut key = |key: &str| {
                d.key(key);
                d.asks()
            };
            let back = |what: &str| [binned(&[&format!(r"C:\nada\{what}")])];
            assert_eq!((key(redo), key("ctrl+z")), (back("copiar").into(), back("mover").into()));
        }
        d.write("a");
        d.key("shift+down");
        d.asks();
        let mut key = |key: &str| {
            d.key(key);
            d.asks()
        };
        assert_eq!(key("shift+delete"), [Ask::Do(0, Job::Erase(two))]);
        d.put(r"C:\uno\a.txt", Thing::default());
        d.arrive();
        assert_eq!(d.says(), "dos* a.txt");
        d.keys("end delete");
        assert_eq!((d.asks(), d.says()), (vec![Ask::Do(0, Job::Bin(one))], "dos*".into()));
        d.key("ctrl+d");
        assert_eq!(d.asks(), []);
        // Sin nada elegido, de la carpeta.
        d.keys("alt+enter shift+f10");
        let here = || r"C:\uno".to_string();
        assert_eq!(d.asks(), [Ask::Properties(vec![here()]), Ask::More { folder: here(), paths: vec![] }]);
        let dos = || r"C:\uno\dos".to_string();
        let acts = [
            (Act::Console(None), Ask::Console { kind: None, folder: here() }),
            (Act::Console(Some(dos())), Ask::Console { kind: None, folder: dos() }),
            (Act::Weigh(None), Ask::Weigh(here())),
            (Act::Weigh(Some(dos())), Ask::Weigh(dos())),
            (Act::Properties(Some(dos())), Ask::Properties(vec![dos()])),
            (Act::Windows(dos()), Ask::Windows(dos())),
            (Act::Paths(vec![dos()]), Ask::Text("\"C:\\uno\\dos\"".into())),
        ];
        for (act, ask) in acts {
            d.act(act);
            assert_eq!(d.asks(), [ask]);
        }
        // Pegar dentro de una carpeta, si es una sola.
        d.key("home");
        d.act(Act::PasteIn);
        assert_eq!(d.asks(), [Ask::Paste(dos())]);
        d.add(r"C:\uno", "c.txt");
        d.arrive();
        for key in ["end", "ctrl+a"] {
            d.key(key);
            d.act(Act::PasteIn);
            assert_eq!(d.asks(), [], "{key}");
        }
        // Con una carpeta de por medio no hay nada que compartir.
        assert!(!d.b.can(&Act::Share));
        d.key("home");
        assert!(!d.b.can(&Act::Share));
        d.key("end");
        d.act(Act::Share);
        assert_eq!(d.asks(), [Ask::Share { paths: all(&[r"C:\uno\c.txt"]), title: "c.txt".into() }]);
    }

    /// Un nombre corto no se toma por una unidad.
    #[test]
    fn se_copia_lo_que_se_llame_como_sea() {
        for name in ["b", "src", "C:x", "año"] {
            let mut d = Desk::new(r"C:\uno", name);
            d.keys("ctrl+a ctrl+c");
            assert_eq!(d.asks(), [Ask::Files { paths: vec![format!(r"C:\uno\{name}")], cut: false }]);
        }
    }

    #[test]
    fn lo_cortado_se_ve_apagado() {
        let mut d = Desk::new(r"C:\uno", "a b");
        let cut = |d: &Desk| (0..2).map(|i| d.b.is_cut(i)).collect::<Vec<_>>();
        assert_eq!(cut(&d), [false, false]);
        d.b.set_copied(&all(&[r"c:\UNO\b", r"C:\dos\a"]), true);
        assert_eq!((cut(&d), d.b.can(&Act::Paste)), (vec![false, true], true));
        d.b.set_copied(&[], false);
        assert_eq!((cut(&d), d.b.can(&Act::Paste)), (vec![false, false], false));
    }

    // ---------------------------------------------------------------- los campos

    #[test]
    fn escribir_en_un_campo() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.key("ctrl+f");
        d.write("uno dos tres");
        let keys = [
            ("left", "uno dos tres"),
            ("shift+left", "uno dos tr[e]s"),
            ("ctrl+shift+left", "uno dos [tre]s"),
            ("ctrl+left", "uno dos tres"),
            ("shift+home", "[uno ]dos tres"),
            ("end", "uno dos tres"),
            ("ctrl+backspace", "uno dos "),
            ("home", "uno dos "),
            ("delete", "no dos "),
            ("ctrl+delete", "dos "),
            ("ctrl+a", "[dos ]"),
            // Lo que se borra seguido se deshace de una vez.
            ("ctrl+z", "uno dos "),
            ("ctrl+y", "dos "),
            ("shift+end", "[dos ]"),
            ("backspace", ""),
        ];
        for (key, then) in keys {
            d.key(key);
            assert_eq!(d.field(Field::Seek), then, "{key}");
        }
        assert_eq!(d.asks(), []);
        // El portapapeles lo tiene la ventana.
        d.write("uno dos");
        d.keys("ctrl+c ctrl+x shift+delete");
        assert_eq!(d.asks(), [], "no hay nada elegido");
        d.keys("ctrl+shift+left ctrl+c");
        assert_eq!((d.asks(), d.field(Field::Seek)), (vec![Ask::Text("dos".into())], "uno [dos]".into()));
        d.key("ctrl+x");
        assert_eq!((d.asks(), d.field(Field::Seek)), (vec![Ask::CutText("dos".into())], "uno [dos]".into()));
        d.b.cut(&d.kit());
        assert_eq!(d.field(Field::Seek), "uno ");
        // Sin nada elegido no quita nada.
        d.b.cut(&d.kit());
        assert_eq!(d.field(Field::Seek), "uno ");
        d.key("ctrl+v");
        assert_eq!(d.asks(), [Ask::PasteText]);
        d.b.paste("más\r\nde una línea", &d.kit());
        assert_eq!(d.field(Field::Seek), "uno más");
        // Fuera de un campo, un texto no se pega en ningún sitio.
        d.keys("esc down ctrl+t");
        d.b.paste("nada", &d.kit());
        assert_eq!((d.field(Field::Seek), d.path()), ("".into(), "inicio".into()));
    }

    /// Con el cursor en un campo, o en el panel de al lado, ninguna tecla borra, mueve ni abre lo que haya elegido
    /// en la lista.
    #[test]
    fn en_un_campo_no_se_toca_ningun_archivo() {
        let places = ["f2", "ctrl+l", "ctrl+f", "tab"];
        let codes: std::collections::BTreeSet<u16> =
            browse_menu::keys().iter().map(|k| k.0.vk as u16).chain([SPACE, BACK, TAB, ESC, UP, DOWN]).collect();
        for place in places {
            let start = || {
                let mut d = Desk::new(r"C:\uno", "a.txt b.txt dos/");
                d.b.set_copied(&[], true);
                d.b.deeds = Deeds::fake(["algo", "algo"]);
                d.keys("ctrl+a");
                d.key(place);
                assert_ne!(d.b.focus, Focus::List);
                d.asks();
                d
            };
            let mut d = start();
            for vk in &codes {
                for mods in 0..8 {
                    let [ctrl, shift, alt] = [1, 2, 4].map(|m| mods & m != 0);
                    d.b.key(*vk, ctrl, shift, alt, &d.kit());
                    d.b.write("x", &d.kit());
                    d.serve();
                    let of_files = |a: &Ask| {
                        use Ask::*;
                        !matches!(
                            a,
                            Text(_)
                                | CutText(_)
                                | PasteText
                                | Window(_)
                                | Menu(_)
                                | Prefs
                                | Full
                                | Close
                                | Complete { .. }
                        )
                    };
                    let bad: Vec<_> = d.asks().into_iter().filter(of_files).collect();
                    // Crear una carpeta no le hace nada a ninguno. Desde el panel se puede deshacer, y el nombre
                    // que se está cambiando se cambia.
                    let is_fine = |a: &Ask| match a {
                        Ask::Do(_, Job::Make { .. }) => true,
                        Ask::Do(_, Job::Bin(all)) => place == "tab" && *all == [r"C:\nada\algo"],
                        Ask::Do(_, Job::Put(all)) => place == "f2" && all[0].0 == r"C:\uno\dos",
                        _ => false,
                    };
                    assert!(bad.iter().all(is_fine), "{place}: {vk:#x} {mods}: {bad:?}");
                    if d.b.focus == Focus::List || d.names() != "[uno]" || !bad.is_empty() {
                        d = start();
                    }
                }
            }
        }
    }

    #[test]
    fn el_cursor_parpadea_un_rato() {
        let mut d = Desk::new(r"C:\uno", "a");
        assert_eq!((d.b.is_lit(d.now), d.b.due(d.now)), (false, None));
        d.key("ctrl+f");
        for (long, on, next) in [(0.0, true, 0.5), (0.4, true, 0.5), (0.6, false, 1.0), (1.1, true, 1.5)] {
            assert_eq!((d.b.is_lit(long), d.b.due(long)), (on, Some(next)), "{long}");
        }
        // Al cabo de un rato se queda encendido, y no hay nada más que hacer.
        assert_eq!((d.b.is_lit(4.6), d.b.due(4.6)), (false, Some(5.0)));
        assert_eq!((d.b.is_lit(5.0), d.b.due(5.0)), (true, None));
        // Si se escribe, vuelve a empezar.
        d.now = 10.7;
        d.key("ctrl+l");
        d.write("a");
        let now = d.now;
        assert_eq!((d.b.is_lit(now), d.b.due(now)), (true, Some(now + 0.5)));
        // Con otra ventana delante no se ve.
        d.b.front = false;
        assert_eq!((d.b.is_lit(now), d.b.due(now)), (false, None));
        d.b.front = true;
        d.b.here.blink = None;
        assert_eq!((d.b.is_lit(now + 0.6), d.b.due(now)), (true, None));
    }

    /// Se haga lo que se haga para ponerse a escribir, el cursor empieza encendido.
    #[test]
    fn el_cursor_empieza_encendido() {
        let ways: [fn(&mut Desk); 5] = [
            |d| d.key("ctrl+l"),
            |d| d.act(Act::Rename),
            |d| d.act(Act::Seek),
            |d| d.click(Act::Blank),
            |d| {
                let at = d.place(&Act::Field(Field::Seek));
                d.b.press(&Act::Field(Field::Seek), at, false, false, &d.kit());
            },
        ];
        for (n, way) in ways.into_iter().enumerate() {
            let mut d = Desk::new(r"C:\uno", "a");
            d.key("home");
            d.now = 10.7;
            way(&mut d);
            let lit = [0.0, 0.4, 0.6, 1.1, 4.6, 5.0].map(|long| d.b.is_lit(10.7 + long));
            assert_eq!(lit, [true, true, false, true, false, true], "{n}");
            // Lo que se escribe o se pega lo vuelve a encender.
            d.now += 0.7;
            d.b.write("x", &d.kit());
            assert!(d.b.is_lit(d.now), "{n}");
        }
    }

    #[test]
    fn mayusculas_y_suprimir_corta() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.key("ctrl+f");
        d.write("uno dos");
        d.keys("ctrl+shift+left shift+delete");
        assert_eq!((d.asks(), d.field(Field::Seek)), (vec![Ask::CutText("dos".into())], "uno [dos]".into()));
        // Con Ctrl también, borra hasta el final de la palabra.
        d.keys("home ctrl+shift+delete");
        assert_eq!((d.asks(), d.field(Field::Seek)), (vec![], "dos".into()));
    }

    /// Sin animaciones, todo está ya donde va a estar.
    #[test]
    fn lo_que_se_mueve_y_lo_que_no() {
        for moves in [false, true] {
            let mut d = Desk::new(r"C:\uno", "");
            (0..200).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
            d.arrive();
            d.room.1 = 320.0;
            d.wait(2.0);
            d.moves = moves;
            assert_eq!(d.kit().seconds(0.3), if moves { 0.3 } else { 0.0 });
            assert!(!d.step());
            for x in [500.0, 50.0] {
                d.b.wheel(-1.0, 3.0, false, (x, 200.0), &d.kit());
                let mut frames = 0;
                while d.step() {
                    d.now += 0.01;
                    frames += 1;
                }
                let is_fine = if moves { (10..40).contains(&frames) } else { frames < 2 };
                assert!(is_fine, "{moves} {x}: {frames}");
            }
        }
    }

    // ---------------------------------------------------------------- los avisos

    #[test]
    fn un_aviso_dura_un_rato() {
        let mut d = Desk::new(r"C:\uno", "a b");
        d.b.tell("Hecho".into(), None, d.now);
        assert_eq!((d.note(), d.b.due(d.now)), ("Hecho", Some(NOTE)));
        d.act(Act::Unpick);
        d.wait(5.9);
        assert_eq!(d.note(), "Hecho");
        // En cuanto llega su hora: si no, se volvería a mirar sin parar.
        d.now = NOTE;
        d.step();
        assert_eq!((d.note(), d.b.due(d.now)), ("", None));
        // Se quita con Esc, antes que lo que se busca, o pulsándolo.
        d.key("ctrl+f");
        d.write("a");
        d.key("enter");
        let now = d.now;
        d.b.tell("Otro".into(), None, now);
        d.key("esc");
        assert_eq!((d.note(), d.says()), ("", "[a*]".into()));
        d.b.tell("Otro".into(), None, now);
        d.click(Act::Hush);
        assert_eq!((d.note(), d.says()), ("", "[a*]".into()));
        // Lo que se puede hacer con él, y al hacerlo se quita.
        d.b.deeds = Deeds::fake(["borrar", "nada"]);
        d.frozen = true;
        d.b.tell("Borrado".into(), Some(("Deshacer", Act::Undo)), now);
        d.click(Act::Undo);
        assert_eq!((d.asks(), d.note()), (vec![binned(&[r"C:\nada\borrar"])], ""));
        // Hacer otra cosa no lo quita.
        d.b.tell("Deshecho".into(), Some(("Rehacer", Act::Redo)), now);
        d.key("ctrl+a");
        assert_eq!(d.note(), "Deshecho");
        d.key("ctrl+y");
        assert_eq!(d.note(), "");
    }

    #[test]
    fn con_otra_lengua() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.b.here.spanish = false;
        d.key("ctrl+shift+n");
        assert_eq!(d.asks(), [made(r"C:\uno", "New folder", true)]);
        assert_eq!(d.b.title(), "uno - File Explorer");
        d.keys("esc end f2 ctrl+a");
        let bad = [
            ("a.txt", "There is already another one called “a.txt” in the same folder"),
            ("aux", "Windows keeps the name “aux” for itself"),
            (&"x".repeat(300), "The name is too long"),
        ];
        for (name, why) in bad {
            d.key("ctrl+a");
            d.write(name);
            d.key("enter");
            assert_eq!(d.note(), why);
        }
        d.write("?");
        assert_eq!(d.note(), "A name can't contain \\ / : * ? \" < > |");
        d.key("esc");
        (0..16).for_each(|i| d.put(&format!(r"C:\uno\{i}"), Thing::default()));
        d.arrive();
        d.keys("ctrl+a enter");
        assert_eq!(d.note(), "That is 19, and only 15 can be opened at once");
        d.put(r"C:\uno\0odd.", Thing { odd: true, ..Thing::default() });
        d.arrive();
        d.act(Act::Unpick);
        d.write("0o");
        d.key("delete");
        assert_eq!(d.note(), "Windows does not accept the name “0odd.”. Rename it to use it");
        d.go("");
        assert_eq!((d.b.title(), d.names()), ("Home - File Explorer".into(), "[Home]".into()));
    }

    // ---------------------------------------------------------------- todo junto, al azar

    /// Una persona que lo toca todo sin mirar, con un disco que cambia por su cuenta y tarda en contarlo.
    struct Monkey {
        d: Desk,
        dice: Dice,
        /// El botón del ratón está bajado.
        held: bool,
        /// Cómo se llamaba lo que se ha cambiado de nombre. En otra pestaña puede seguir con el de antes.
        old: Vec<String>,
        /// Los números de lo que se ha soltado.
        landed: Vec<u64>,
        /// Lo que ya se ha contado de una búsqueda.
        told: (u64, BTreeSet<String>),
        /// Lo que se ha ido haciendo, para contarlo si algo falla.
        log: Vec<String>,
    }

    impl Drop for Monkey {
        fn drop(&mut self) {
            if std::thread::panicking() {
                self.log.iter().for_each(|l| eprintln!("{l}"));
            }
        }
    }

    const WORLD: [(&str, &str); 7] = [
        (r"C:\a", "b/ c/ 1.txt 2.txt 10.txt Ñu.pdf x ab.txt ba.txt oculto.txt"),
        (r"C:\a\b", "d/ 1.txt 3.jpg"),
        (r"C:\a\b\d", ""),
        (r"C:\a\c", "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30/ 31/ 32/"),
        (r"D:\e", "f/ g/ h.txt"),
        (r"\\nas\fotos", "1.jpg 2.jpg viaje/"),
        (r"C:\Users\yo\Pictures", "1.jpg 2.jpg 3.png 4.png 5.png 6.png 7.png"),
    ];

    impl Monkey {
        fn new(seed: u64) -> Self {
            let mut d = Desk::with(Prefs::default(), &WORLD, &[r"C:\a", r"C:\a\c"]);
            d.put(r"C:\a\oculto.txt", Thing { bits: HIDDEN, ..Thing::default() });
            d.put(r"C:\a\raro.", Thing { odd: true, ..Thing::default() });
            d.stars = vec![r"C:\a\ab.txt".into()];
            d.recent = vec![r"C:\a\1.txt".into(), r"C:\a\b\3.jpg".into()];
            d.moves = seed.is_multiple_of(3);
            d.arrive();
            let log = vec![format!("vuelta {seed}")];
            let told = (0, BTreeSet::new());
            Self { d, dice: Dice::new(seed), held: false, old: vec![], landed: vec![], told, log }
        }

        fn of<T: Clone>(&mut self, all: &[T]) -> T {
            all[self.dice.below(all.len())].clone()
        }

        /// Uno de cada tantas veces.
        fn is(&mut self, times: usize) -> bool {
            self.dice.below(times) == 0
        }

        /// Un sitio de la ventana, casi siempre con algo que se puede pulsar.
        fn point(&mut self) -> (f32, f32) {
            let (w, h) = self.d.room;
            let mut r = RectF::new(-20.0, -20.0, w + 40.0, h + 40.0);
            if !self.is(4) {
                let all: Vec<_> = self.d.draw().0.hits.iter().filter_map(|h| h.seen()).collect();
                r = self.of(&all);
            }
            let mut part = |long: f32| long * self.dice.below(100) as f32 / 100.0;
            (r.x + part(r.w), r.y + part(r.h))
        }

        fn a_folder(&mut self) -> String {
            let all: Vec<_> = self.d.files.iter().filter(|f| f.1.is_folder).map(|f| f.0.clone()).collect();
            self.of(&all)
        }

        /// Lo que se busca en la carpeta que se ve.
        fn seeks(&self, path: &str) -> Search {
            let (show, text) = (self.d.b.show(), Wanted::new(self.d.b.tab().sought()));
            let what = Sought { text, hidden: show.hidden, guarded: show.guarded };
            Search { turn: 0, folder: path.into(), what }
        }

        /// Se ve lo que hay en el disco, menos lo oculto y lo que no lleve lo que se busca. Lo que otros hayan cambiado
        /// en las de dentro, solo si `is_new`: si se acaba de volver a mirar.
        fn sees_all(&self, path: &str, is_new: bool) -> bool {
            let (t, s) = (self.d.b.tab(), self.seeks(path));
            let is_in = |p: &str| route::parent(p).is_some_and(|up| route::is_same(up, path));
            let is_seen = |bits: u32| bits & HIDDEN == 0 || s.what.hidden && (s.what.guarded || bits & SYSTEM == 0);
            let fits = |p: &str| s.what.text.fits(route::name(p));
            let own = self.d.files.iter().filter(|(p, t)| is_in(p) && is_seen(t.bits) && fits(p));
            let own: BTreeSet<_> = own.map(|f| route::name(f.0).to_string()).collect();
            let deep = if s.what.text.is_nothing() { vec![] } else { self.d.sought(&s) };
            let (seen_deep, seen): (BTreeSet<_>, BTreeSet<_>) =
                (0..t.shown.all.len()).map(|i| t.name(i).to_string()).partition(|name| tab::is_deep(name));
            let is_gone = |name: &String| self.d.vanished.contains(&route::join(path, name));
            let is_right = if is_new {
                seen_deep == deep.into_iter().collect()
            } else {
                seen_deep.iter().all(|name| deep.contains(name) || is_gone(name))
            };
            seen == own && is_right
        }

        /// Cuenta algo más de lo que se busca en las carpetas de dentro.
        fn tell(&mut self, stage: Stage) {
            let Some(s) = self.d.hunted.clone() else { return };
            if self.told.0 != s.turn {
                self.told = (s.turn, BTreeSet::new());
            }
            let mut all = self.d.sought(&s);
            all.retain(|name| !self.told.1.contains(name) && (stage == Stage::Done || self.is(2)));
            self.log.push(format!("se encuentra {all:?}: {stage:?}"));
            self.told.1.extend(all.iter().cloned());
            self.d.finds(&all, stage);
        }

        fn one(&mut self) {
            const KEYS: [&str; 70] = [
                "up",
                "down",
                "left",
                "right",
                "home",
                "end",
                "pageup",
                "pagedown",
                "shift+up",
                "shift+down",
                "shift+end",
                "shift+home",
                "ctrl+down",
                "ctrl+space",
                "space",
                "enter",
                "enter",
                "ctrl+enter",
                "shift+enter",
                "backspace",
                "delete",
                "shift+delete",
                "escape",
                "escape",
                "tab",
                "tab",
                "shift+tab",
                "f2",
                "f2",
                "f2",
                "f3",
                "f4",
                "f5",
                "f6",
                "f10",
                "f11",
                "alt+left",
                "alt+right",
                "alt+up",
                "ctrl+a",
                "ctrl+e",
                "ctrl+c",
                "ctrl+x",
                "ctrl+v",
                "ctrl+z",
                "ctrl+y",
                "ctrl+t",
                "ctrl+w",
                "ctrl+n",
                "ctrl+l",
                "ctrl+f",
                "ctrl+f",
                "ctrl+b",
                "ctrl+shift+t",
                "ctrl+shift+n",
                "ctrl+shift+n",
                "ctrl+shift+b",
                "ctrl+tab",
                "ctrl+shift+tab",
                "ctrl+1",
                "ctrl+2",
                "ctrl+9",
                "ctrl+shift+1",
                "ctrl+shift+3",
                "ctrl+shift+6",
                "alt+home",
                "alt+enter",
                "ctrl+left",
                "ctrl+backspace",
                "ctrl+shift+c",
            ];
            match self.dice.below(110) {
                0..28 => {
                    let key = self.of(&KEYS);
                    self.log.push(format!("tecla {key}"));
                    self.d.key(key);
                }
                28..42 => {
                    let text = self.of(&["a", "b", "1", "ñ", " ", ".", "\\", ":", "*", "?", "txt", r"C:\a", "nuevo"]);
                    self.log.push(format!("escribe «{text}»"));
                    self.d.write(text);
                }
                42..66 => self.mouse(),
                66..74 => {
                    let at = self.point();
                    let Some(on) = self.d.on(at) else { return };
                    let is_key = self.is(4);
                    let menu = if is_key { self.d.b.aim_here() } else { self.d.b.aim(&on, at, &self.d.kit()) };
                    self.log.push(format!("botón derecho en {on:?}: {menu:?}"));
                    self.d.serve();
                    if !is_key {
                        if self.is(3) {
                            self.log.push("no suelta".into());
                            return self.held = true;
                        }
                        self.d.up();
                    }
                    self.choose(menu);
                }
                74..78 => {
                    let (at, turns, ctrl) = (self.point(), self.of(&[-3.0, -1.0, -0.25, 1.0, 4.0]), self.is(4));
                    self.log.push(format!("rueda {turns} en {at:?}, ctrl {ctrl}"));
                    self.d.b.wheel(turns, 3.0, ctrl, at, &self.d.kit());
                    self.d.serve();
                }
                78..88 => self.outside(),
                88..92 => {
                    let long = self.of(&[0.02, 0.2, 0.6, 3.0, 7.0]);
                    self.log.push(format!("espera {long}"));
                    self.d.wait(long);
                }
                92..94 => {
                    self.d.room = self.of(&[(420.0, 300.0), (600.0, 900.0), (1000.0, 640.0), (1920.0, 1040.0)]);
                    self.d.scale = self.of(&[1.0, 1.0, 1.25, 1.5]);
                    self.log.push(format!("mide {:?} a {}", self.d.room, self.d.scale));
                }
                94..95 => self.d.b.front ^= true,
                95..97 => {
                    let (place, mut names) = (at(&self.a_folder()), vec![]);
                    if self.is(2) {
                        names = vec![self.of(&["1.txt", "2.txt", "no está", "oculto.txt"]).to_string()];
                    }
                    self.log.push(format!("abre desde fuera {place:?} con {names:?}"));
                    self.d.b.open(place, names, &self.d.kit());
                    self.d.serve();
                }
                97 => {
                    self.log.push("otros ajustes".into());
                    // Los ajustes que ha dejado otra ventana.
                    let mut prefs = self.d.b.prefs.clone();
                    prefs.side ^= self.is(2);
                    prefs.columns.change(By::Made, |c| c.on ^= true);
                    prefs.turn_hidden(self.d.b.here.show);
                    self.d.b.adjust(prefs, &self.d.kit());
                    self.d.serve();
                }
                98 => {
                    self.log.push("otra unidad".into());
                    let mut all = self.d.b.drives.clone();
                    match all.iter().position(|d| d.path == r"E:\") {
                        Some(i) => _ = all.remove(i),
                        None => {
                            let (path, name) = (r"E:\".into(), "USB (E:)".into());
                            all.push(Drive { path, name, disk: Disk::Removable, used: 1, total: 2 });
                        }
                    }
                    self.d.b.set_drives(all);
                    self.d.serve();
                }
                100.. => self.carry(),
                _ => match self.dice.below(3) {
                    0 => {
                        self.log.push("lo próximo no se podrá".into());
                        self.d.refuses = true;
                    }
                    1 if self.is(3) => {
                        self.d.loose = self.names();
                        self.log.push(format!("en otro programa, copia {:?}, que no son archivos", self.d.loose));
                        self.d.b.set_copied(&[], true);
                        self.d.clip = None;
                    }
                    1 => {
                        let own: Vec<_> = self.d.files.keys().filter(|p| !route::is_root(p)).cloned().collect();
                        let (paths, cut) = (vec![self.of(&own), self.of(&own)], self.is(2));
                        self.log.push(format!("en otro programa, copia {paths:?}, corta {cut}"));
                        self.d.b.set_copied(if cut { &paths } else { &[] }, true);
                        self.d.clip = Some((paths, cut));
                    }
                    _ => {
                        self.d.frozen ^= true;
                        self.log.push(format!("los encargos esperan: {}", self.d.frozen));
                    }
                },
            }
        }

        fn mouse(&mut self) {
            let at = self.point();
            let (ctrl, shift) = (self.is(5), self.is(5));
            if self.held {
                match self.dice.below(4) {
                    0 => {
                        self.log.push("suelta".into());
                        self.held = false;
                        self.d.up();
                    }
                    _ => {
                        self.log.push(format!("mueve a {at:?}"));
                        self.d.to(at);
                        let on = self.d.on(at);
                        self.d.b.hover(on.as_ref(), at, &self.d.kit());
                    }
                }
                return;
            }
            if self.is(8) {
                let Some(on) = self.d.on(at) else { return };
                self.log.push(format!("botón del medio en {on:?}"));
                self.d.b.middle(&on, &self.d.kit());
                return self.d.serve();
            }
            for _ in 0..1 + self.dice.below(2) {
                let on = self.d.on(at);
                self.log.push(format!("pulsa en {at:?}, {on:?}, ctrl {ctrl}, mayús {shift}"));
                match self.d.down(at, ctrl, shift) {
                    // Al soltar, si no se ha ido a otro sitio.
                    Some(a) if !self.is(6) => self.d.act(a),
                    Some(_) => {}
                    None if self.is(3) => {
                        self.log.push("no suelta".into());
                        return self.held = true;
                    }
                    None => self.d.up(),
                }
            }
        }

        /// Trae unos archivos o, si ya los trae, pasa con ellos por la ventana, los suelta o se va.
        fn carry(&mut self) {
            let own: Vec<_> = self.d.files.keys().cloned().collect();
            let Some(carried) = self.d.b.over.as_ref().map(|o| o.load.paths.clone()) else {
                let paths = (0..1 + self.dice.below(3)).map(|_| self.of(&own)).collect();
                let load = Load { copies: !self.is(6), moves: !self.is(6), asks: self.is(3), ..Load::default() };
                let is_loose = self.is(4);
                if is_loose {
                    self.d.loose = self.names();
                }
                return self.bring(Load { is_loose, paths: if is_loose { vec![] } else { paths }, ..load });
            };
            let at = self.point();
            let (on, held) = (self.d.on(at), Held { ctrl: self.is(4), shift: self.is(4), alt: self.is(8) });
            match self.dice.below(8) {
                0 => {
                    self.log.push("se van sin soltarlos".into());
                    self.d.b.off(&self.d.kit());
                }
                1..4 => {
                    // Al soltarlos pueden ser otros.
                    let paths = if self.is(6) { vec![self.of(&own)] } else { carried };
                    self.log.push(format!("suelta {paths:?} en {at:?}, {on:?}, con {held:?}"));
                    let n = self.d.b.land(paths, on.as_ref(), at, held, &self.d.kit());
                    self.landed.extend(n);
                    if let Some(Ask::Do(_, Job::Move { paths, to } | Job::Copy { paths, to })) = self.d.b.asks.last() {
                        assert!(!paths.iter().any(|p| route::is_in(to, p)), "{paths:?} en {to}");
                    }
                }
                _ => {
                    let fate = self.d.b.over(on.as_ref(), at, held, &self.d.kit());
                    self.log.push(format!("los pasa por {at:?}, {on:?}, con {held:?}: {fate:?}"));
                }
            }
            self.d.serve();
        }

        /// Lo que da otro programa sin que sean archivos.
        fn names(&mut self) -> Vec<String> {
            ["1.txt", "foto.png", "a"].iter().filter(|_| self.is(2)).map(|n| n.to_string()).collect()
        }

        fn bring(&mut self, load: Load) {
            self.log.push(format!("trae {load:?}"));
            self.d.b.enter(load);
        }

        /// Elige una cosa de un menú, o de los que salen de él.
        fn choose(&mut self, menu: Option<Menu>) {
            let Some(mut all) = menu.map(|m| self.d.b.menu(&m)) else { return };
            while !self.is(6) && !all.is_empty() {
                let n = self.dice.below(all.len());
                match all.swap_remove(n).does {
                    Does::Act(a) | Does::Switch(_, a) => {
                        self.log.push(format!("elige {a:?}"));
                        return self.d.act(a);
                    }
                    Does::More(own) => all = own,
                    _ => {}
                }
            }
        }

        /// Algo cambia en los discos, y a veces se cuenta.
        fn outside(&mut self) {
            let folder = self.a_folder();
            match self.dice.below(14) {
                0..4 => {
                    let own = self.of(&["1.txt", "nuevo.txt", "a/", "zeta/", "B", "Nueva", "7.png"]);
                    self.log.push(format!("aparece {own} en {folder}"));
                    self.d.add(&folder, own);
                }
                4..7 => {
                    let mut all: Vec<_> = self.d.files.keys().filter(|p| !route::is_root(p)).cloned().collect();
                    all.push(r"C:\nada".into());
                    let own = self.of(&all);
                    self.log.push(format!("desaparece {own}"));
                    self.d.drop(&own);
                }
                7 => {
                    let why = self.of(&[Trouble::Denied, Trouble::Away, Trouble::Other("x".into())]);
                    self.log.push(format!("{folder} da {why:?}"));
                    self.d.broken.insert(folder, why);
                }
                8 => self.d.broken.clear(),
                9 => {
                    self.d.slow ^= true;
                    self.log.push(format!("lento: {}", self.d.slow));
                }
                // Lo que se encarga después puede acabar antes.
                _ if !self.d.pending.is_empty() => {
                    let which = self.dice.below(self.d.pending.len());
                    self.log.push(format!("acaba {:?}", self.d.pending[which]));
                    self.d.end_one(which, None);
                    self.d.serve();
                }
                _ => {}
            }
            if self.is(2) {
                self.log.push("llega".into());
                self.d.arrive();
            }
            if self.is(2) {
                let stage = self.of(&[Stage::Going, Stage::Going, Stage::Done, Stage::Full]);
                self.tell(stage);
            }
        }

        /// Lo que tiene que ser verdad siempre.
        fn check(&mut self) {
            let (is_open, _) = (!self.d.b.tabs().is_empty(), self.d.draw());
            assert!(is_open);
            let b = &self.d.b;
            let (t, focus) = (b.tab(), b.focus);
            assert_eq!(b.naming.is_some(), focus == Focus::Field(Field::Name), "{focus:?}");
            assert_eq!(b.going.is_some(), focus == Focus::Field(Field::Address), "{focus:?}");
            let len = t.shown.all.len();
            assert!(t.pick.all().chain(t.pick.focus()).all(|i| i < len), "{} de {len}", self.d.says());
            assert_eq!(t.pick.all().count(), t.pick.many());
            assert_eq!(said(&b.seek), t.sought());
            // Se busca solo para lo que se ve, y si no se busca es que no hace falta.
            let hunt = b.hunt.as_ref();
            assert!(hunt.is_none_or(|h| h.tab == t.id));
            // Con el ratón ocupado, puede que haya acabado y aún no se vea.
            let is_over = |h: &&Hunt| {
                let is_end = |l: &Late| matches!(l, Late::Found(n, _, s) if *n == h.search.turn && *s != Stage::Going);
                b.late.iter().any(is_end)
            };
            let goes_on = hunt.filter(|h| h.at.is_none() && !is_over(h)).map(|h| &h.search);
            assert_eq!(goes_on, self.d.hunted.as_ref());
            assert_eq!(hunt.is_some(), matches!(t.stage(self.d.now), Stage::Begun | Stage::Going));
            // Hasta que no se lee la carpeta no se vuelve a buscar.
            let waits = t.is_stale() || self.d.is_reading || b.held.is_some();
            if let (Some(path), false) = (t.place.path(), waits || t.trouble.is_some()) {
                let what = self.seeks(path).what;
                assert!(what.text.is_nothing() && !t.list.has_deep() || t.covers(&what), "{}", t.sought());
            }
            let ids: Vec<_> = b.tabs().iter().map(|t| t.id).collect();
            assert_eq!(
                b.strip.places(self.d.now).iter().map(|p| p.0).collect::<BTreeSet<_>>(),
                ids.into_iter().collect()
            );
            b.title();
        }

        /// Se suelta todo y se deja un rato: se ve lo que hay en el disco y no queda nada que hacer.
        fn calm(&mut self) {
            self.log.push("calma".into());
            self.d.up();
            self.d.b.off(&self.d.kit());
            self.d.b.forget();
            (self.held, self.d.slow, self.d.frozen) = (false, false, false);
            while !self.d.pending.is_empty() {
                self.d.finish();
            }
            self.d.arrive();
            self.tell(Stage::Done);
            self.d.wait(8.0);
            self.look(false);
            self.log.push("vuelve a mirar".into());
            self.d.act(Act::Again);
            self.d.wait(8.0);
            self.look(true);
        }

        /// Se ve lo que hay, y no queda nada a medias.
        fn look(&mut self, is_new: bool) {
            self.check();
            assert!(!self.d.step());
            let b = &self.d.b;
            assert_eq!(b.due(self.d.now), None);
            let t = b.tab();
            assert!(b.works.is_empty() && !b.renamed.iter().any(|r| r.tab == t.id || r.work.is_some()));
            assert!(!self.landed.iter().any(|n| b.is_landing(*n)));
            assert!(!t.is_stale(), "{:?} y se ve {:?}", t.place, t.source());
            let Some(path) = t.place.path() else { return };
            let why = self.d.broken.iter().find(|b| route::is_same(b.0, path)).map(|b| b.1.clone());
            match (why, self.d.get(path)) {
                (None, Some(Thing { is_folder: true, .. })) => {
                    let is_right = t.trouble.is_none() && self.sees_all(path, is_new);
                    assert!(is_right, "{path}: {:?}, {}, {is_new}", t.trouble, self.d.says());
                }
                (None, Some(_)) => assert_eq!(t.trouble, Some(Trouble::File), "{path}"),
                (None, None) => assert_eq!(t.trouble, Some(Trouble::Missing), "{path}"),
                (why, _) => assert_eq!(t.trouble, why, "{path}"),
            }
        }
    }

    /// Se hace de todo, en cualquier orden, y nada se rompe ni se le hace a un archivo lo que se pidió para
    /// otro.
    #[test]
    fn vueltas_al_azar() {
        let number = |name| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
        let (from, many) = (number("DESDE").unwrap_or(1), number("VUELTAS").unwrap_or(12));
        for seed in from..from + many {
            let mut m = Monkey::new(seed);
            for step in 0..120 {
                let (was_home, was_on) = (*m.d.b.tab().source() == Place::Home, m.d.b.tab().id);
                m.one();
                let asks = m.d.asks();
                let lost = std::mem::take(&mut m.d.lost);
                // Lo del inicio puede no estar: nadie avisa.
                assert!(was_home || lost.is_empty(), "{lost:?}");
                let old = asks.iter().filter_map(|a| match a {
                    Ask::Do(_, Job::Put(all)) => Some(all[0].0.clone()),
                    _ => None,
                });
                m.old.extend(old);
                if m.d.b.tab().id != was_on {
                    m.d.gone.extend(m.old.drain(..));
                }
                if asks.contains(&Ask::Close) {
                    break;
                }
                for a in asks {
                    match a {
                        Ask::Menu(menu) => {
                            m.log.push(format!("sale {menu:?}"));
                            m.choose(Some(menu));
                        }
                        Ask::PasteText => {
                            m.d.b.paste("pegado", &m.d.kit());
                            m.d.serve();
                        }
                        Ask::CutText(_) => {
                            m.d.b.cut(&m.d.kit());
                            m.d.serve();
                        }
                        // Lo que se lleva con el ratón puede no salir de la ventana.
                        Ask::Drag { paths, moves } => {
                            m.held = false;
                            m.d.up();
                            if m.is(2) {
                                let asks = m.is(3);
                                m.bring(Load { paths, copies: true, moves, asks, ..Load::default() });
                            }
                        }
                        _ => {}
                    }
                }
                if m.d.asks().contains(&Ask::Close) {
                    break;
                }
                let (b, d) = (&m.d.b, &m.d);
                m.log.push(format!(
                    "    {step}: {} {:?} {:?} «{}» {}",
                    d.path(),
                    b.focus,
                    b.grip,
                    b.tab().sought(),
                    d.says()
                ));
                m.check();
                if step % 30 == 29 {
                    m.calm();
                }
            }
        }
    }
}
