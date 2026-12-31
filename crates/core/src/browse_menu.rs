//! Lo que se le puede pedir al explorador: con qué teclas y en qué menús sale.

use crate::album::What;
use crate::browse::{Art, BIN, Browse, Piece};
use crate::browse_prefs::COLUMNS;
use crate::browse_view::icon;
use crate::deeds::Seed;
use crate::disk_view::amount;
use crate::folder::{By, Kind, turns};
use crate::keys::{Chord, MOD_ALT, MOD_CTRL, MOD_SHIFT, parse};
use crate::menu::{Does, Item};
use crate::route;
use crate::tab::{Place, Tab, View};
use serde::{Deserialize, Serialize};

/// Donde no se dice de qué, es de lo elegido.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    // Pestañas y ventanas.
    New,
    Window,
    Close(Option<u64>),
    CloseOthers(u64),
    /// Las que hay a su derecha.
    CloseAfter(u64),
    /// Otra igual al lado.
    Twin(u64),
    /// Llevársela a una ventana nueva.
    Pull(u64),
    Reopen,
    Quit,
    /// Ir a una, a la de al lado o a la que ocupa ese puesto.
    Tab(u64),
    Turn(bool),
    Nth(usize),

    // Ir a un sitio.
    Back,
    Forth,
    /// Varios de una vez, hacia atrás o hacia delante.
    Past(bool, usize),
    Up,
    Again,
    To(Place),
    /// En otra pestaña, o en otra ventana.
    Beside(Place),
    Apart(Place),
    /// A la carpeta en la que está eso, y elegirlo.
    Show(String),
    /// Abrir lo elegido, y lo mismo sin irse de aquí.
    Open,
    OpenBeside,
    OpenApart,
    /// Escribir a dónde se va.
    Address,
    /// Escribir lo que se busca, y dejar de buscarlo.
    Seek,
    Unseek,
    /// Lo que no se enseña aquí, en el explorador de Windows.
    Windows(String),

    // Con los archivos.
    Folder,
    Text,
    /// Crear uno de los de [`Fresh`], por su extensión.
    Fresh(String),
    /// Un acceso directo. A qué, lo pregunta Windows.
    Link,
    /// Sacar lo que llevan los comprimidos elegidos, y hacer uno con lo elegido.
    Unpack,
    Pack,
    Cut,
    Copy,
    Paste,
    /// En la carpeta elegida.
    PasteIn,
    Paths(Vec<String>),
    CopyPaths,
    Rename,
    /// A la Papelera, o para siempre.
    Bin,
    Erase,
    Undo,
    Redo,
    /// De eso, de lo elegido o, sin nada elegido, de la carpeta.
    Properties(Option<String>),
    /// Abrirlo con ese programa o, si no se dice, preguntar con cuál.
    OpenWith(Option<App>),
    /// Mandárselos a otra persona, a otro equipo o a otro programa.
    Share,
    /// El menú de Windows, con lo que añaden otros programas.
    More,
    /// Una consola ahí, y lo que ocupa.
    Console(Option<String>),
    Weigh(Option<String>),
    Pin(String, bool),
    /// Dejar una unidad lista para quitarla.
    Eject(String),
    /// Vaciar la Papelera.
    Empty,
    /// Que no salga más entre los recientes, o entre los favoritos.
    Forget,
    /// Ver lo que hay dentro sin abrirlo, o dejar de verlo. Y pasar al siguiente o al anterior.
    Peek,
    PeekOn(bool),
    /// Lo que se ha soltado con el botón derecho: moverlo, copiarlo o dejarlo estar.
    Land(Option<bool>),

    // Elegir.
    All,
    Unpick,
    Invert,

    // Cómo se ve.
    View(View),
    Zoom(i32),
    /// Por eso, o al revés si ya lo está.
    Sort(By),
    Rising(bool),
    Group(Option<By>),
    Column(By),
    /// Todas las carpetas como esta.
    Same,
    Hidden,
    Exts,
    /// Los archivos recientes, en el inicio.
    Recent,
    /// El panel de al lado, y el de detalles.
    Side,
    Facts,
    Full,

    Menu(Menu),
    /// Quitar el aviso.
    Hush,

    /// Los sitios en los que cuenta dónde se pulsa: la lista y lo que hay en ella, el borde de una columna y
    /// los de los paneles, las barras, el hueco que dejan las pestañas, el de la dirección y los campos.
    List,
    Item(usize),
    Edge(By),
    SideEdge,
    FactsEdge,
    Bar,
    SideBar,
    FactsBar,
    Strip,
    Blank,
    Field(Field),
    /// Una de las carpetas que completan lo escrito.
    Hint(usize),
    /// La vista rápida, donde no hay nada que pulsar.
    Peeked,
    PeekBar,
}

/// Un programa que sabe abrir un tipo de archivo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// Cómo lo distingue Windows de los demás.
    pub id: String,
    pub name: String,
    /// Dónde está su icono.
    pub icon: String,
}

/// Un tipo de archivo de los que se pueden crear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fresh {
    pub kind: Kind,
    /// Cómo se llama uno nuevo, con su extensión.
    pub name: String,
    /// Lo que lleva dentro.
    pub seed: Seed,
}

impl Fresh {
    /// Uno nuevo se llama como diga su programa o, si no lo dice, como el tipo.
    pub fn new(kind: Kind, called: Option<&str>, seed: Seed) -> Self {
        let ext = &kind.ext;
        let name = |text: &str| {
            let own = text.replace(turns, "").replace(route::is_sign, "-");
            let own = Some(route::tidy(&own)).filter(|own| !own.is_empty())?;
            let name = if route::ext(own) == *ext { own.into() } else { format!("{own}.{ext}") };
            route::wrong(&name).is_none().then_some(name)
        };
        let name = called.into_iter().chain([kind.name.as_str()]).find_map(name);
        Self { name: name.unwrap_or_else(|| format!("{ext}.{ext}")), kind, seed }
    }
}

/// Dónde se escribe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Address,
    Seek,
    Name,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    New,
    Sort,
    View,
    /// Lo demás.
    More,
    /// Por dónde se ha pasado, y las carpetas en las que está la que se ve.
    Past(bool),
    Path,
    /// Una pestaña, y todas las que hay.
    Tab(u64),
    Tabs,
    /// Un sitio del panel de al lado, del inicio o de la dirección.
    Place(Place),
    /// La Papelera.
    Bin,
    /// Lo elegido, o la carpeta.
    Items,
    Folder,
    Columns,
    Field(Field),
    /// Qué hacer con lo que se ha soltado.
    Land,
}

/// Lo que hay en el menú de Windows y hace también el explorador. Lo hace él, y así se ve como siempre y se deshace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verb {
    Open,
    Beside,
    Apart,
    Cut,
    Copy,
    Paste,
    Rename,
    Bin,
    Erase,
    Share,
}

impl Verb {
    /// Lo que Windows llama así. `folders` dice, de cada cosa elegida, si es una carpeta.
    pub fn of(name: &str, folders: &[bool], shift: bool) -> Option<Verb> {
        let only_folders = !folders.is_empty() && folders.iter().all(|f| *f);
        let all = [
            (Verb::Open, "open", only_folders),
            (Verb::Beside, "explore", only_folders),
            (Verb::Beside, "opennewtab", only_folders),
            (Verb::Apart, "opennewwindow", only_folders),
            (Verb::Apart, "opennewprocess", only_folders),
            (Verb::Cut, "cut", !folders.is_empty()),
            (Verb::Copy, "copy", !folders.is_empty()),
            (Verb::Paste, "paste", matches!(folders, [] | [true])),
            (Verb::Rename, "rename", !folders.is_empty()),
            (if shift { Verb::Erase } else { Verb::Bin }, "delete", !folders.is_empty()),
            (Verb::Share, "Windows.ModernShare", !folders.is_empty() && !folders.contains(&true)),
        ];
        all.into_iter().find(|(_, own, on)| *on && own.eq_ignore_ascii_case(name)).map(|v| v.0)
    }

    pub(crate) fn act(self, inside: bool) -> Act {
        match self {
            Verb::Open => Act::Open,
            Verb::Beside => Act::OpenBeside,
            Verb::Apart => Act::OpenApart,
            Verb::Cut => Act::Cut,
            Verb::Copy => Act::Copy,
            Verb::Paste if inside => Act::PasteIn,
            Verb::Paste => Act::Paste,
            Verb::Rename => Act::Rename,
            Verb::Bin => Act::Bin,
            Verb::Erase => Act::Erase,
            Verb::Share => Act::Share,
        }
    }
}

/// Las teclas que se pueden decir con palabras.
const PLAIN: [(&str, Act); 47] = [
    ("ctrl+t", Act::New),
    ("ctrl+n", Act::Window),
    ("ctrl+w", Act::Close(None)),
    ("ctrl+f4", Act::Close(None)),
    ("ctrl+shift+w", Act::Quit),
    ("ctrl+shift+t", Act::Reopen),
    ("ctrl+tab", Act::Turn(true)),
    ("ctrl+pagedown", Act::Turn(true)),
    ("ctrl+shift+tab", Act::Turn(false)),
    ("ctrl+pageup", Act::Turn(false)),
    ("alt+left", Act::Back),
    ("alt+right", Act::Forth),
    ("alt+up", Act::Up),
    ("alt+home", Act::To(Place::Home)),
    ("f5", Act::Again),
    ("ctrl+r", Act::Again),
    ("ctrl+l", Act::Address),
    ("alt+d", Act::Address),
    ("f4", Act::Address),
    // Las de buscar y elegirlo todo son otras en Windows en español: valen las dos.
    ("ctrl+f", Act::Seek),
    ("ctrl+b", Act::Seek),
    ("f3", Act::Seek),
    ("ctrl+enter", Act::OpenBeside),
    ("ctrl+shift+n", Act::Folder),
    ("ctrl+x", Act::Cut),
    ("ctrl+c", Act::Copy),
    ("ctrl+insert", Act::Copy),
    ("ctrl+v", Act::Paste),
    ("ctrl+shift+c", Act::CopyPaths),
    ("f2", Act::Rename),
    ("ctrl+d", Act::Bin),
    ("ctrl+z", Act::Undo),
    ("ctrl+y", Act::Redo),
    ("ctrl+shift+z", Act::Redo),
    ("alt+enter", Act::Properties(None)),
    ("shift+f10", Act::More),
    ("ctrl+a", Act::All),
    ("ctrl+e", Act::All),
    ("ctrl+plus", Act::Zoom(1)),
    ("ctrl+shift+plus", Act::Zoom(1)),
    ("ctrl+minus", Act::Zoom(-1)),
    ("ctrl+shift+b", Act::Side),
    // En el de Windows, una es la vista previa y la otra los detalles. Aquí van juntas.
    ("alt+p", Act::Facts),
    ("alt+shift+p", Act::Facts),
    ("ctrl+h", Act::Hidden),
    ("f11", Act::Full),
    ("f10", Act::Menu(Menu::More)),
];

/// Las teclas de todo. La primera de cada cosa es la que sale en los menús.
pub fn keys() -> Vec<(Chord, Act)> {
    let bare = |mods, vk| Chord { mods, vk };
    let mut all = vec![
        (bare(0, ENTER), Act::Open),
        (bare(MOD_SHIFT, ENTER), Act::OpenApart),
        (bare(0, DELETE), Act::Bin),
        (bare(MOD_SHIFT, DELETE), Act::Erase),
        (bare(0, SPACE), Act::Peek),
    ];
    all.extend(PLAIN.into_iter().filter_map(|(k, a)| Some((parse(k).ok()?, a))));
    all.extend([
        (bare(MOD_SHIFT, INSERT), Act::Paste),
        // Las que traen algunos teclados.
        (bare(0, 0xA6), Act::Back),
        (bare(0, 0xA7), Act::Forth),
        (bare(0, 0xA8), Act::Again),
        (bare(0, 0xAA), Act::Seek),
    ]);
    let ctrl_shift = |(n, v)| (bare(MOD_CTRL | MOD_SHIFT, 0x31 + n), Act::View(v));
    all.extend((0u32..).zip(SIZES).map(ctrl_shift));
    all.extend((0..9).map(|n| (bare(MOD_CTRL, 0x31 + n), Act::Nth(n as usize))));
    all
}

/// Lo que en Windows es Ctrl+Mayús+1 y siguientes: iconos cada vez más pequeños, la lista, los detalles, los
/// mosaicos y el contenido. Lo que aquí no hay se ve en detalles.
const SIZES: [View; 8] = [
    View::Icons(256),
    View::Icons(96),
    View::Icons(48),
    View::Rows,
    View::Rows,
    View::Rows,
    View::Icons(64),
    View::Rows,
];

const ENTER: u32 = 0x0D;
const DELETE: u32 = 0x2E;
const INSERT: u32 = 0x2D;
const SPACE: u32 = 0x20;

/// La tecla que se pulsa. Con Ctrl, las del teclado numérico son las de arriba.
pub fn chord(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Chord {
    let vk = match u32::from(vk) {
        n @ 0x60..=0x69 if ctrl => n - 0x30,
        0x6B if ctrl => 0xBB,
        0x6D if ctrl => 0xBD,
        vk => vk,
    };
    let mods = [(ctrl, MOD_CTRL), (shift, MOD_SHIFT), (alt, MOD_ALT)];
    Chord { mods: mods.into_iter().filter(|m| m.0).map(|m| m.1).sum(), vk }
}

/// Las pestañas y los sitios que se enseñan de una vez en un menú: con más no cabría.
const MANY: usize = 20;

/// El dibujo que le pone Windows al acceso directo en su menú.
const LINK: &str = "shell32.dll,-16769";

pub(crate) fn by_name(by: By, spanish: bool) -> &'static str {
    let (es, en) = match by {
        By::Name => ("Nombre", "Name"),
        By::Changed => ("Modificado", "Modified"),
        By::Kind => ("Tipo", "Type"),
        By::Size => ("Tamaño", "Size"),
        By::Made => ("Creado", "Created"),
    };
    if spanish { es } else { en }
}

/// Por lo que se puede ordenar y agrupar.
const ORDERS: [By; 5] = [By::Name, By::Changed, By::Kind, By::Size, By::Made];

/// Con qué número se dibuja algo en un menú, si ya se tiene.
fn image(art: &dyn Art, what: What, name: &str, kind: &Kind) -> Option<u64> {
    let own = Piece { folder: None, name, what, item: None, kind, side: 16.0 };
    art.of(&own).map(|p| p.image)
}

impl Browse {
    /// Con la tecla que hace lo mismo, si la hay. Si ahora no sirve, sale apagado.
    fn item(&self, icon: &'static str, text: impl Into<String>, act: Act) -> Item<Act> {
        let (key, on) = (self.keys.iter().find(|k| k.1 == act), self.can(&act));
        let label = key.map(|k| k.0.label(self.here.spanish)).unwrap_or_default();
        Item::new(icon, text, act).keys(label).only_if(on)
    }

    fn switch(&self, text: &'static str, on: bool, act: Act) -> Item<Act> {
        let can = self.can(&act);
        Item::switch("", text, on, act).only_if(can)
    }

    /// Lo que lleva un menú. Con `art`, los dibujos de lo que se puede crear y de los programas.
    pub fn menu(&self, m: &Menu, art: &dyn Art) -> Vec<Item<Act>> {
        let line = Item::line;
        let go = |place: &Place, act| Item::new(icon(self, place), self.called(place), act);
        match m {
            Menu::New => self.makes(art),
            Menu::Sort => self.sorts(),
            Menu::View => self.views(),
            Menu::Columns => self.columns(),
            Menu::More => {
                let mut all = vec![
                    self.deed(false),
                    self.deed(true),
                    line(),
                    self.item("", self.say("Seleccionar todo", "Select all"), Act::All),
                    self.item("", self.say("No seleccionar nada", "Select none"), Act::Unpick),
                    self.item("", self.say("Invertir la selección", "Invert selection"), Act::Invert),
                    line(),
                ];
                all.extend(self.tab().place.path().into_iter().flat_map(|path| self.folder(path)));
                all.extend([
                    line(),
                    self.item("window", self.say("Otra ventana", "New window"), Act::Window),
                    self.item(
                        "history",
                        self.say("Recuperar la última pestaña cerrada", "Reopen closed tab"),
                        Act::Reopen,
                    ),
                ]);
                all
            }
            Menu::Past(on) => {
                let all = self.tab().past(*on).take(MANY).enumerate();
                all.map(|(n, place)| go(place, Act::Past(*on, n))).collect()
            }
            Menu::Path => {
                let up = std::iter::successors(self.tab().place.up(), Place::up);
                up.map(|place| go(&place, Act::To(place.clone()))).collect()
            }
            Menu::Tab(id) => vec![
                self.item("add", self.say("Nueva pestaña", "New tab"), Act::New),
                Item::new("copy", self.say("Duplicar", "Duplicate"), Act::Twin(*id)),
                self.item("window", self.say("Mover a una ventana nueva", "Move to a new window"), Act::Pull(*id)),
                line(),
                Item::new("close", self.say("Cerrar", "Close"), Act::Close(Some(*id))),
                self.item("", self.say("Cerrar las demás", "Close the others"), Act::CloseOthers(*id)),
                self.item("", self.say("Cerrar las de la derecha", "Close those to the right"), Act::CloseAfter(*id)),
                line(),
                self.item("history", self.say("Recuperar la última cerrada", "Reopen closed tab"), Act::Reopen),
            ],
            Menu::Tabs => {
                let from = self.at().saturating_sub(MANY / 2).min(self.tabs().len().saturating_sub(MANY));
                let some = self.tabs().iter().enumerate().skip(from).take(MANY);
                let item = |(i, t): (usize, &Tab)| {
                    Item::switch(icon(self, &t.place), self.called(&t.place), i == self.at(), Act::Tab(t.id))
                };
                let mut all: Vec<_> = some.map(item).collect();
                all.extend([line(), self.item("add", self.say("Nueva pestaña", "New tab"), Act::New)]);
                all
            }
            Menu::Place(place) => {
                let mut all = vec![
                    self.item("", self.say("Abrir", "Open"), Act::To(place.clone())),
                    self.item("add", self.say("Abrir en otra pestaña", "Open in new tab"), Act::Beside(place.clone())),
                    self.item(
                        "window",
                        self.say("Abrir en otra ventana", "Open in new window"),
                        Act::Apart(place.clone()),
                    ),
                    line(),
                ];
                all.extend(place.path().into_iter().flat_map(|path| self.folder(path)));
                all
            }
            Menu::Bin => {
                let bytes = self.bin.filter(|(many, _)| *many > 0).map(|(_, bytes)| amount(bytes, self.here.spanish));
                let empty = self.item("delete", self.say("Vaciar la Papelera…", "Empty Recycle Bin…"), Act::Empty);
                vec![
                    self.item("", self.say("Abrir", "Open"), Act::Windows(BIN.into())),
                    line(),
                    empty.keys(bytes.unwrap_or_default()),
                ]
            }
            Menu::Items => self.items(art),
            // En el inicio no se crea nada, y cada cosa es de un sitio.
            Menu::Folder if self.is_home() => vec![
                Item::more("layout", self.say("Ver", "View"), self.views()),
                self.item("refresh", self.say("Actualizar", "Refresh"), Act::Again),
                line(),
                self.deed(false),
                self.deed(true),
            ],
            Menu::Folder => vec![
                Item::more("layout", self.say("Ver", "View"), self.views()),
                Item::more("swap", self.say("Ordenar", "Sort"), self.sorts()),
                self.item("refresh", self.say("Actualizar", "Refresh"), Act::Again),
                line(),
                Item::more("add", self.say("Nuevo", "New"), self.makes(art)).only_if(self.can(&Act::Folder)),
                self.item("paste", self.say("Pegar", "Paste"), Act::Paste),
                self.deed(false),
                self.deed(true),
                line(),
                self.item("terminal", self.say("Abrir una consola aquí", "Open a console here"), Act::Console(None)),
                line(),
                self.item("info", self.say("Propiedades", "Properties"), Act::Properties(None)),
                self.item("more", self.say("Más opciones", "More options"), Act::More),
            ],
            Menu::Field(field) => self.edits(*field),
            Menu::Land => vec![
                self.item("copy", self.say("Copiar aquí", "Copy here"), Act::Land(Some(false))),
                self.item("", self.say("Mover aquí", "Move here"), Act::Land(Some(true))),
                line(),
                self.item("", self.say("Cancelar", "Cancel"), Act::Land(None)),
            ],
        }
    }

    /// Un menú lleva los tipos de archivo que se pueden crear: antes hay que saber cuáles son.
    pub fn offers(&self, m: &Menu) -> bool {
        matches!(m, Menu::New | Menu::Folder) && self.can(&Act::Text)
    }

    /// La extensión de los archivos que se abrirían con lo que se elija en un menú: antes hay que saber con qué se abren.
    pub fn ext_of(&self, m: &Menu) -> Option<String> {
        let t = self.tab();
        let mut all = t.pick.all().map(|i| t.list.kind(t.shown.all[i]).ext.as_str());
        // Las carpetas no llevan ninguna.
        let first = all.next().filter(|ext| *m == Menu::Items && !ext.is_empty())?;
        all.all(|ext| ext == first).then(|| first.into())
    }

    /// Lo que se puede crear, con qué se abre lo elegido, sus dibujos y lo que ocupa la Papelera pueden llegar con un menú
    /// ya abierto.
    pub fn awaits(&self, m: &Menu) -> bool {
        self.offers(m) || self.ext_of(m).is_some() || *m == Menu::Bin
    }

    /// Con qué se abre lo elegido.
    fn openers(&self, art: &dyn Art) -> Option<Item<Act>> {
        let ext = self.ext_of(&Menu::Items);
        let (text, is_one) = (self.say("Abrir con", "Open with"), self.can(&Act::OpenWith(None)));
        let apps = ext.as_ref().and_then(|ext| self.apps.get(ext)).filter(|apps| !apps.is_empty());
        let Some(apps) = apps else {
            // De varios, solo con los que se sepan.
            return match is_one {
                true => Some(self.item("", format!("{text}…"), Act::OpenWith(None))),
                false => ext.map(|_| Item::more("", text, vec![]).only_if(false)),
            };
        };
        let kind = Kind::default();
        let one = |app: &App| {
            let own = self.item("window", app.name.as_str(), Act::OpenWith(Some(app.clone())));
            own.image(image(art, What::App, &app.icon, &kind))
        };
        let mut all: Vec<_> = apps.iter().take(MANY).map(one).collect();
        if is_one {
            let other = self.say("Elegir otra aplicación…", "Choose another app…");
            all.extend([Item::line(), self.item("", other, Act::OpenWith(None))]);
        }
        Some(Item::more("", text, all))
    }

    /// Lo que se puede crear. Debajo de lo de siempre, lo que apuntan otros programas.
    fn makes(&self, art: &dyn Art) -> Vec<Item<Act>> {
        let image = |what, kind: &Kind| image(art, what, "", kind);
        let is_text = |f: &&Fresh| f.kind.ext == "txt";
        let text = self.fresh.iter().find(is_text).and_then(|f| image(What::Kind, &f.kind));
        let folder = image(What::Folder, &Kind::default());
        let link = self::image(art, What::App, LINK, &Kind::default());
        let mut all = vec![
            self.item("newfolder", self.say("Carpeta", "Folder"), Act::Folder).image(folder),
            self.item("file", self.say("Documento de texto", "Text document"), Act::Text).image(text),
            self.item("link", self.say("Acceso directo…", "Shortcut…"), Act::Link).image(link),
            Item::line(),
        ];
        let rest = self.fresh.iter().filter(|f| !is_text(f)).take(MANY);
        all.extend(rest.map(|f| {
            let own = self.item("file", f.kind.name.as_str(), Act::Fresh(f.kind.ext.clone()));
            own.image(image(What::Kind, &f.kind))
        }));
        all
    }

    fn columns(&self) -> Vec<Item<Act>> {
        let on = |by| self.prefs.columns.get(by).is_some_and(|c| c.on);
        COLUMNS.map(|by| self.switch(by_name(by, self.here.spanish), on(by), Act::Column(by))).to_vec()
    }

    fn sorts(&self) -> Vec<Item<Act>> {
        let (spanish, order) = (self.here.spanish, self.tab().form.order);
        let mut all: Vec<_> =
            ORDERS.map(|by| self.switch(by_name(by, spanish), order.by == by, Act::Sort(by))).to_vec();
        let mut groups = vec![self.switch(self.say("Nada", "Nothing"), order.group.is_none(), Act::Group(None))];
        let group = |by| self.switch(by_name(by, spanish), order.group == Some(by), Act::Group(Some(by)));
        groups.extend(ORDERS.map(group));
        all.extend([
            Item::line(),
            self.switch(self.say("De menos a más", "Ascending"), order.up, Act::Rising(true)),
            self.switch(self.say("De más a menos", "Descending"), !order.up, Act::Rising(false)),
            Item::line(),
            Item::more("", self.say("Agrupar por", "Group by"), groups).only_if(self.can(&Act::Group(None))),
        ]);
        all
    }

    fn is_home(&self) -> bool {
        self.tab().place == Place::Home
    }

    fn views(&self) -> Vec<Item<Act>> {
        let (form, show) = (self.tab().form, self.show());
        let side = self.switch(self.say("Panel de al lado", "Side panel"), self.prefs.side, Act::Side);
        let facts = self.switch(self.say("Panel de detalles", "Details panel"), self.prefs.facts, Act::Facts);
        let exts = self.switch(self.say("Extensiones de los nombres", "File name extensions"), show.exts, Act::Exts);
        let full = self.item("full", self.say("Pantalla completa", "Full screen"), Act::Full);
        if self.is_home() {
            let recent = self.switch(self.say("Archivos recientes", "Recent files"), self.has_recent(), Act::Recent);
            return vec![side, facts, exts, recent, Item::line(), full];
        }
        // Los tamaños que no salen se cuentan con el que más se les parece.
        let near = |least, most| matches!(form.view, View::Icons(side) if (least..=most).contains(&side));
        let icons = |es, en, side, on| self.switch(self.say(es, en), on, Act::View(View::Icons(side)));
        vec![
            self.switch(self.say("Detalles", "Details"), form.view == View::Rows, Act::View(View::Rows)),
            icons("Iconos medianos", "Medium icons", 48, near(0, 64)),
            icons("Iconos grandes", "Large icons", 96, near(65, 128)),
            icons("Iconos muy grandes", "Extra large icons", 256, near(129, u16::MAX)),
            Item::line(),
            side,
            facts,
            self.switch(self.say("Archivos ocultos", "Hidden files"), show.hidden, Act::Hidden),
            exts,
            Item::more("", self.say("Columnas", "Columns"), self.columns()),
            Item::line(),
            self.switch(
                self.say("Todas las carpetas así", "All folders like this"),
                self.prefs.is_same(form),
                Act::Same,
            ),
            full,
        ]
    }

    /// Deshacer lo último, o volver a hacerlo.
    fn deed(&self, redo: bool) -> Item<Act> {
        let (icon, text, act) = match redo {
            false => ("undo", self.say("Deshacer", "Undo"), Act::Undo),
            true => ("redo", self.say("Rehacer", "Redo"), Act::Redo),
        };
        let mut item = self.item(icon, text, act);
        if let Some(what) = self.deeds.name(redo) {
            item.text = format!("{text}: {what}");
        }
        item
    }

    /// Lo que se puede hacer con una carpeta sin entrar en ella.
    fn folder(&self, path: &str) -> Vec<Item<Act>> {
        let own = || Some(path.to_string());
        let is_pinned = self.prefs.is_pinned(path, &self.here.pins);
        let (sign, es, en) = match is_pinned {
            true => ("unpin", "Quitar del panel", "Unpin"),
            false => ("pin", "Poner en el panel", "Pin to the side panel"),
        };
        let ejects = self.drive(path).is_some_and(|d| d.ejects);
        let first = ejects.then(|| self.item("eject", self.say("Expulsar", "Eject"), Act::Eject(path.into())));
        let rest = [
            self.item(sign, self.say(es, en), Act::Pin(path.into(), !is_pinned)),
            self.item("copy", self.say("Copiar su ruta", "Copy its path"), Act::Paths(vec![path.into()])),
            self.item("terminal", self.say("Abrir una consola en ella", "Open a console in it"), Act::Console(own())),
            self.item("overview", self.say("Ver qué ocupa", "See what takes up space"), Act::Weigh(own())),
            self.item(
                "folder",
                self.say("Abrir con el Explorador de Windows", "Open with Windows File Explorer"),
                Act::Windows(path.into()),
            ),
            self.item("info", self.say("Propiedades", "Properties"), Act::Properties(own())),
        ];
        first.into_iter().chain(rest).collect()
    }

    /// Lo que se puede hacer con lo elegido.
    fn items(&self, art: &dyn Art) -> Vec<Item<Act>> {
        let (t, is_home) = (self.tab(), self.is_home());
        let line = Item::line;
        let is_folder = |i: usize| t.list.is_folder(t.shown.all[i]);
        let has_folder = t.pick.all().any(is_folder);
        // Si es uno solo, dónde está, y si es una carpeta.
        let one = t.pick.all().next().filter(|_| t.pick.many() == 1).and_then(|i| Some((self.path(i)?, is_folder(i))));
        let mut all = vec![self.item("", self.say("Abrir", "Open"), Act::Open)];
        if has_folder {
            all.extend([
                self.item("add", self.say("Abrir en otra pestaña", "Open in new tab"), Act::OpenBeside),
                self.item("window", self.say("Abrir en otra ventana", "Open in new window"), Act::OpenApart),
            ]);
        }
        all.extend(self.openers(art));
        if self.can(&Act::Unpack) {
            all.push(self.item("zip", self.say("Extraer", "Extract"), Act::Unpack));
        }
        all.push(self.item("", self.say("Vista rápida", "Quick view"), Act::Peek));
        if let Some((path, _)) = &one {
            // Lo que se ve está en más de una carpeta: en el inicio y al buscar.
            let is_deep = t.pick.all().any(|i| t.list.is_deep(t.shown.all[i]));
            if is_deep || is_home && !route::is_root(path) {
                all.push(self.item(
                    "folder",
                    self.say("Ver en su carpeta", "Show in its folder"),
                    Act::Show(path.clone()),
                ));
            }
        }
        all.push(line());
        if !is_home {
            all.push(self.item("cut", self.say("Cortar", "Cut"), Act::Cut));
        }
        all.push(self.item("copy", self.say("Copiar", "Copy"), Act::Copy));
        if let Some((_, true)) = one {
            all.push(self.item("paste", self.say("Pegar dentro", "Paste into it"), Act::PasteIn));
        }
        all.extend([line(), self.item("", self.say("Copiar la ruta", "Copy path"), Act::CopyPaths)]);
        if !has_folder {
            all.push(self.item("send", self.say("Compartir…", "Share…"), Act::Share));
        }
        if !is_home {
            all.push(self.item("zip", self.say("Comprimir en un zip", "Compress to a zip"), Act::Pack));
        }
        if let Some((path, true)) = &one {
            // Lo demás de una carpeta sola, sin lo que ya está en este menú. Con un nombre que Windows no entiende
            // sería de otra.
            let is_odd = t.pick.all().any(|i| self.is_odd(i));
            let is_here =
                |i: &Item<Act>| matches!(i.does, Does::Act(Act::Paths(_) | Act::Properties(_) | Act::Windows(_)));
            all.extend(self.folder(path).into_iter().filter(|i| !is_here(i)).map(|i| i.only_if(!is_odd)));
        }
        all.push(line());
        if !is_home {
            all.push(self.item("rename", self.say("Cambiar el nombre", "Rename"), Act::Rename));
            all.push(self.item("delete", self.say("Borrar", "Delete"), Act::Bin));
        } else if !has_folder {
            let from = match self.has_stars() {
                true => self.say("Quitar de los favoritos", "Remove from favorites"),
                false => self.say("Quitar de los recientes", "Remove from recent"),
            };
            all.push(self.item("", from, Act::Forget));
        }
        all.extend([
            line(),
            self.item("info", self.say("Propiedades", "Properties"), Act::Properties(None)),
            self.item("more", self.say("Más opciones", "More options"), Act::More),
        ]);
        all
    }

    /// Lo que se le puede hacer a lo escrito en un campo.
    fn edits(&self, field: Field) -> Vec<Item<Act>> {
        let Some(w) = self.pad(field).map(|p| &p.writer) else { return vec![] };
        let is_picked = !w.picked().is_empty();
        let item = |icon, text, act: Act, on| {
            let key = self.keys.iter().find(|k| k.1 == act).map(|k| k.0.label(self.here.spanish));
            Item::new(icon, text, act).keys(key.unwrap_or_default()).only_if(on)
        };
        vec![
            item("undo", self.say("Deshacer", "Undo"), Act::Undo, w.can_undo()),
            item("redo", self.say("Rehacer", "Redo"), Act::Redo, w.can_redo()),
            Item::line(),
            item("cut", self.say("Cortar", "Cut"), Act::Cut, is_picked),
            item("copy", self.say("Copiar", "Copy"), Act::Copy, is_picked),
            item("paste", self.say("Pegar", "Paste"), Act::Paste, true),
            Item::line(),
            item("", self.say("Seleccionar todo", "Select all"), Act::All, !w.text().is_empty()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album::Disk;
    use crate::browse::tests::{Desk, Thing, all, app, at, fresh};
    use crate::browse::{Ask, Drive, Picture};
    use crate::browse_prefs::Prefs;
    use crate::deeds::{Deeds, Job};
    use crate::menu::tidy;

    /// Un menú: lo apagado entre paréntesis, lo marcado con «✓» y lo que abre otro con «>». Detrás de cada
    /// cosa, su tecla.
    fn shows(all: Vec<Item<Act>>) -> String {
        let line = |i: Item<Act>| {
            let keys = if i.keys.is_empty() { String::new() } else { format!(" [{}]", i.keys) };
            match &i.does {
                Does::Line => "-".into(),
                Does::Nothing => format!("({}){keys}", i.text),
                Does::Switch(on, _) => format!("{} {}{keys}", if *on { "✓" } else { "·" }, i.text),
                Does::More(_) => format!("{} >", i.text),
                _ => format!("{}{keys}", i.text),
            }
        };
        tidy(all).into_iter().map(line).collect::<Vec<_>>().join("; ")
    }

    fn menu(d: &Desk, m: Menu) -> String {
        shows(d.menu(&m))
    }

    /// Los de un menú que se pueden pulsar, con lo que hacen, y los de los que salen de él.
    fn acts(all: Vec<Item<Act>>) -> Vec<(String, Act)> {
        let own = |i: Item<Act>| match i.does {
            Does::Act(a) | Does::Switch(_, a) => vec![(i.text, a)],
            Does::More(all) => acts(all),
            _ => vec![],
        };
        all.into_iter().flat_map(own).collect()
    }

    /// Lo que abre un elemento de un menú.
    fn inside(all: Vec<Item<Act>>, text: &str) -> String {
        let own = |i: Item<Act>| if let Does::More(all) = i.does { Some(shows(all)) } else { None };
        all.into_iter().find(|i| i.text == text).and_then(own).unwrap()
    }

    /// Hace lo que dice un elemento de un menú.
    fn choose(d: &mut Desk, m: Menu, text: &str) {
        let all = acts(d.menu(&m));
        let own = all.into_iter().find(|a| a.0 == text).unwrap_or_else(|| panic!("no está «{text}»"));
        d.act(own.1);
    }

    #[test]
    fn las_teclas_se_entienden_y_no_se_repiten() {
        assert!(PLAIN.iter().all(|k| parse(k.0).is_ok()));
        let all = keys();
        for (i, (k, a)) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| b.0 != *k), "{} está dos veces, para {a:?}", k.label(true));
        }
        let act = |c: Chord| all.iter().find(|k| k.0 == c).map(|k| k.1.clone());
        // Las que en Windows son de cada lengua valen siempre.
        for (key, then) in [("ctrl+a", Act::All), ("ctrl+e", Act::All), ("ctrl+f", Act::Seek), ("ctrl+b", Act::Seek)] {
            assert_eq!(act(parse(key).unwrap()), Some(then), "{key}");
        }
        // Los botones del ratón y los teclados que las traen.
        for (vk, then) in [(0xA6, Act::Back), (0xA7, Act::Forth), (0xA8, Act::Again), (0xAA, Act::Seek)] {
            assert_eq!(act(chord(vk, false, false, false)), Some(then), "{vk:x}");
        }
        // Las del teclado numérico, solo con Ctrl.
        assert_eq!(act(chord(0x6B, true, false, false)), Some(Act::Zoom(1)));
        assert_eq!(act(chord(0x6D, true, false, false)), Some(Act::Zoom(-1)));
        assert_eq!(act(chord(0x61, true, false, false)), Some(Act::Nth(0)));
        assert_eq!(act(chord(0x69, true, false, false)), Some(Act::Nth(8)));
        for vk in [0x60, 0x69, 0x6B, 0x6D] {
            assert_eq!(chord(vk, false, false, false), Chord { mods: 0, vk: vk.into() });
        }
        assert_eq!(chord(0x53, true, true, true).mods, MOD_CTRL | MOD_SHIFT | MOD_ALT);
        // Las de cómo se ve, en el orden de Windows.
        let views = (0x31..0x39).map(|vk| act(chord(vk, true, true, false)));
        assert!(views.eq(SIZES.map(|v| Some(Act::View(v)))));
        assert_eq!(act(chord(0x39, true, true, false)), None);
    }

    #[test]
    fn el_de_un_archivo() {
        let mut d = Desk::new(r"C:\uno", "a.txt b.txt");
        d.key("home");
        let own = "Abrir [Intro]; Abrir con…; Vista rápida [Espacio]; -; Cortar [Ctrl+X]; Copiar [Ctrl+C]; -; Copiar la ruta [Ctrl+Mayús+C]; \
                   Compartir…; Comprimir en un zip; -; Cambiar el nombre [F2]; Borrar [Supr]; -; Propiedades [Alt+Intro]; \
                   Más opciones [Mayús+F10]";
        assert_eq!(menu(&d, Menu::Items), own);
        // De varios, sin lo que es de uno.
        d.key("ctrl+a");
        assert_eq!(menu(&d, Menu::Items), own.replace("Abrir con…", "(Abrir con)"));
        // Mientras se va a otra carpeta, nada de esto vale.
        d.slow = true;
        d.go(r"C:\Users\yo");
        assert!(d.menu(&Menu::Items).iter().all(|i| !i.active()), "{}", menu(&d, Menu::Items));
    }

    /// Hasta que se sabe qué programas lo abren, y si no hay ninguno, se pregunta.
    #[test]
    fn con_que_se_abre_uno() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.TXT c.jpg raro");
        let own = |d: &Desk| menu(d, Menu::Items).split("; ").find(|t| t.contains("Abrir con")).map(String::from);
        let opens = |d: &Desk| d.b.ext_of(&Menu::Items);
        d.key("home");
        assert_eq!((own(&d), opens(&d)), (None, None));
        d.key("down");
        assert_eq!((own(&d).unwrap(), opens(&d).unwrap()), ("Abrir con…".into(), "txt".into()));
        d.b.know("txt".into(), vec![]);
        assert_eq!(own(&d).unwrap(), "Abrir con…");
        let [notes, word] = ["Bloc de notas", "Word"].map(app);
        d.b.know("txt".into(), vec![notes.clone(), word.clone()]);
        assert_eq!(own(&d).unwrap(), "Abrir con >");
        assert_eq!(inside(d.menu(&Menu::Items), "Abrir con"), "Bloc de notas; Word; -; Elegir otra aplicación…");
        let a = || all(&[r"C:\uno\a.txt"]);
        choose(&mut d, Menu::Items, "Word");
        assert_eq!(d.asks(), [Ask::OpenWith(a(), Some(word))]);
        choose(&mut d, Menu::Items, "Elegir otra aplicación…");
        assert_eq!(d.asks(), [Ask::OpenWith(a(), None)]);
        // Los de otro tipo no son estos.
        d.keys("down down");
        assert_eq!((own(&d).unwrap(), opens(&d).unwrap()), ("Abrir con…".into(), "jpg".into()));
        // Sin extensión Windows no sabe de qué es.
        d.key("end");
        assert_eq!((own(&d).unwrap(), opens(&d)), ("Abrir con…".into(), None));
        // Con muchos, los que caben.
        d.b.know("jpg".into(), (0..=MANY).map(|i| app(&format!("Programa {i}"))).collect());
        d.key("up");
        let own = inside(d.menu(&Menu::Items), "Abrir con");
        assert!(own.ends_with(&format!("; Programa {}; -; Elegir otra aplicación…", MANY - 1)), "{own}");
    }

    /// Windows solo deja elegir otra aplicación de uno en uno. Con las que ya se saben, los abre todos.
    #[test]
    fn con_que_se_abren_varios() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt b.TXT c.jpg raro raro2");
        let opens = |d: &Desk| d.b.ext_of(&Menu::Items);
        let notes = app("Bloc de notas");
        d.keys("home down shift+down");
        assert_eq!(opens(&d).unwrap(), "txt");
        // Que esté apagado, y no que falte: si se sabe con el menú abierto, lo de debajo no cambia de sitio.
        assert!(
            menu(&d, Menu::Items).starts_with("Abrir [Intro]; (Abrir con); Vista rápida [Espacio]; -; "),
            "{}",
            menu(&d, Menu::Items)
        );
        d.b.know("txt".into(), vec![notes.clone()]);
        assert_eq!(inside(d.menu(&Menu::Items), "Abrir con"), "Bloc de notas");
        choose(&mut d, Menu::Items, "Bloc de notas");
        assert_eq!(d.asks(), [Ask::OpenWith(all(&[r"C:\uno\a.txt", r"C:\uno\b.TXT"]), Some(notes))]);
        // Si no son todos de lo mismo, o no son todos archivos, no hay con qué.
        for keys in ["shift+down", "ctrl+a", "home shift+down", "end shift+up"] {
            d.keys(keys);
            assert_eq!((opens(&d), menu(&d, Menu::Items).contains("Abrir con")), (None, false), "{keys}");
        }
    }

    #[test]
    fn el_de_una_carpeta() {
        let mut d = Desk::new(r"C:\uno", "dos/ tres/ a.txt");
        d.key("home");
        let open = "Abrir [Intro]; Abrir en otra pestaña [Ctrl+Intro]; Abrir en otra ventana [Mayús+Intro]; Vista rápida [Espacio]; -; \
                    Cortar [Ctrl+X]; Copiar [Ctrl+C]; ";
        let end = "-; Cambiar el nombre [F2]; Borrar [Supr]; -; Propiedades [Alt+Intro]; Más opciones [Mayús+F10]";
        let paths = "-; Copiar la ruta [Ctrl+Mayús+C]; Comprimir en un zip; ";
        let own = "Poner en el panel; Abrir una consola en ella; Ver qué ocupa; ";
        assert_eq!(menu(&d, Menu::Items), format!("{open}(Pegar dentro); {paths}{own}{end}"));
        d.b.set_copied(&[], true);
        assert_eq!(menu(&d, Menu::Items), format!("{open}Pegar dentro; {paths}{own}{end}"));
        // Con lo que hace cada cosa.
        let dos = || r"C:\uno\dos".to_string();
        for (text, ask) in [
            ("Pegar dentro", crate::browse::Ask::Paste(dos())),
            ("Abrir una consola en ella", crate::browse::Ask::Console { kind: None, folder: dos() }),
            ("Ver qué ocupa", crate::browse::Ask::Weigh(dos())),
        ] {
            choose(&mut d, Menu::Items, text);
            assert_eq!(d.asks(), [ask], "{text}");
        }
        choose(&mut d, Menu::Items, "Poner en el panel");
        let pinned = own.replace("Poner en", "Quitar d").replace("Quitar d el", "Quitar del");
        assert_eq!(menu(&d, Menu::Items), format!("{open}Pegar dentro; {paths}{pinned}{end}"));
        // Con varias, o con archivos de por medio, se abren las que haya.
        d.key("ctrl+a");
        assert_eq!(menu(&d, Menu::Items), format!("{open}{paths}{end}"));
    }

    /// Lo que se le pidiera se le haría a otra.
    #[test]
    fn el_de_una_carpeta_de_nombre_raro() {
        let mut d = Desk::new(r"C:\uno", "a");
        d.put(r"C:\uno\rara.", Thing { odd: true, is_folder: true, ..Thing::default() });
        d.arrive();
        d.key("home");
        assert_eq!(d.says(), "[rara.*] a");
        let own = menu(&d, Menu::Items);
        assert!(own.contains("(Poner en el panel); (Abrir una consola en ella); (Ver qué ocupa)"), "{own}");
    }

    /// Se puede sacar lo que llevan si todos son comprimidos.
    #[test]
    fn los_de_extraer_y_comprimir() {
        let own = |d: &Desk| {
            let all = menu(d, Menu::Items);
            let own = all.split("; ").filter(|i| i.contains("Extraer") || i.contains("Comprimir"));
            own.map(String::from).collect::<Vec<_>>().join("; ")
        };
        let mut d = Desk::new(r"C:\uno", "dos/ no.zip/ a.txt b.zip c.7z");
        for (keys, shows) in [
            ("end", "Extraer; Comprimir en un zip"),
            ("end shift+up", "Extraer; Comprimir en un zip"),
            ("end shift+up shift+up", "Comprimir en un zip"),
            // Una carpeta se puede llamar como sea.
            ("home down", "Comprimir en un zip"),
            ("ctrl+a", "Comprimir en un zip"),
        ] {
            d.keys(keys);
            assert_eq!(own(&d), shows, "{keys}");
        }
        d.key("end");
        let whole = menu(&d, Menu::Items);
        assert!(whole.starts_with("Abrir [Intro]; Abrir con…; Extraer; Vista rápida [Espacio]; -; "), "{whole}");
        d.key("shift+up");
        d.frozen = true;
        choose(&mut d, Menu::Items, "Extraer");
        choose(&mut d, Menu::Items, "Comprimir en un zip");
        let (b, c) = (r"C:\uno\b.zip", r"C:\uno\c.7z");
        assert_eq!(d.asks(), [Ask::Do(0, Job::Unpack(all(&[b, c]))), Ask::Do(0, Job::Pack(all(&[b, c])))]);
        // En el inicio cada cosa es de un sitio, y al buscar puede serlo: no hay dónde dejar uno con todas.
        let files = [(r"C:\uno", "dos/ b.zip"), (r"C:\uno\dos", "b.zip")];
        let mut d = Desk::with(Prefs::default(), &files, &[r"C:\uno"]);
        d.key("ctrl+f");
        d.write("b");
        d.wait(0.5);
        d.key("enter");
        for (key, shows) in [
            ("home", "Extraer; Comprimir en un zip"),
            ("end", "Extraer; (Comprimir en un zip)"),
            ("ctrl+a", "Extraer; (Comprimir en un zip)"),
        ] {
            d.key(key);
            assert_eq!((d.says().matches('[').count(), own(&d)), (1 + usize::from(key == "ctrl+a"), shows.into()));
        }
        d.recent = vec![b.into()];
        d.go("");
        d.key("end");
        assert_eq!(own(&d), "Extraer");
    }

    /// En el menú de Windows hay cosas que también hace el explorador, y las hace él: así se pueden deshacer.
    #[test]
    fn lo_que_no_se_le_deja_a_windows() {
        let all = ["open", "explore", "opennewtab", "opennewwindow", "opennewprocess"];
        let of = |name: &str, paths: &[bool]| Verb::of(name, paths, false);
        // De carpetas.
        let open = [Verb::Open, Verb::Beside, Verb::Beside, Verb::Apart, Verb::Apart].map(Some);
        assert_eq!(all.map(|v| of(v, &[true])), open);
        assert_eq!(all.map(|v| of(v, &[true, true])), open);
        // Un archivo puede tener otra manera de abrirse, y eso lo sabe Windows.
        assert_eq!(all.map(|v| of(v, &[false])), [None; 5]);
        assert_eq!(all.map(|v| of(v, &[true, false])), [None; 5]);
        assert_eq!(all.map(|v| of(v, &[])), [None; 5]);
        // De lo que sea.
        let any = ["cut", "copy", "delete", "rename"];
        let does = [Verb::Cut, Verb::Copy, Verb::Bin, Verb::Rename].map(Some);
        for paths in [&[true][..], &[false], &[true, false]] {
            assert_eq!(any.map(|v| of(v, paths)), does);
        }
        assert_eq!(any.map(|v| of(v, &[])), [None; 4]);
        // Con Mayús, para siempre.
        let shift = |name| Verb::of(name, &[false], true);
        assert_eq!([shift("delete"), shift("cut")], [Some(Verb::Erase), Some(Verb::Cut)]);
        // Se pega en la carpeta que se ve o en la elegida.
        assert_eq!([&[][..], &[true]].map(|p| of("paste", p)), [Some(Verb::Paste); 2]);
        assert_eq!([&[false][..], &[true, true]].map(|p| of("paste", p)), [None; 2]);
        // Compartir solo le sale bien a su explorador. Las carpetas no se comparten.
        let share = |paths: &[bool]| of("Windows.ModernShare", paths);
        assert_eq!([&[false][..], &[false, false]].map(share), [Some(Verb::Share); 2]);
        assert_eq!([&[][..], &[true], &[false, true]].map(share), [None; 3]);
        // Windows no los escribe siempre igual, y los demás son suyos.
        assert_eq!(of("Delete", &[false]), Some(Verb::Bin));
        for other in ["", "properties", "link", "copyaspath", "runas", "pastelink", "print", "borrar"] {
            assert_eq!(of(other, &[true]), None, "{other}");
        }
    }

    #[test]
    fn los_del_inicio() {
        let mut d = Desk::home();
        d.recent = vec![r"C:\uno\a.txt".into()];
        d.act(Act::Again);
        d.b.set_copied(&[], true);
        let end = "-; Propiedades [Alt+Intro]; Más opciones [Mayús+F10]";
        let folder = "Abrir [Intro]; Abrir en otra pestaña [Ctrl+Intro]; Abrir en otra ventana [Mayús+Intro]; Vista rápida [Espacio]; ";
        // Una anclada.
        d.key("home");
        let own = "Ver en su carpeta; -; Copiar [Ctrl+C]; Pegar dentro; -; \
                   Copiar la ruta [Ctrl+Mayús+C]; Quitar del panel; Abrir una consola en ella; Ver qué ocupa; ";
        assert_eq!(menu(&d, Menu::Items), format!("{folder}{own}{end}"));
        // Una unidad no está en ninguna carpeta, ni se copia entera.
        d.keys("right right");
        assert_eq!(d.b.tab().picked(), [r"C:\"]);
        let own = "-; (Copiar) [Ctrl+C]; Pegar dentro; -; Copiar la ruta [Ctrl+Mayús+C]; \
                   Poner en el panel; Abrir una consola en ella; Ver qué ocupa; ";
        assert_eq!(menu(&d, Menu::Items), format!("{folder}{own}{end}"));
        // Un archivo de los últimos.
        d.key("end");
        let own = "Abrir [Intro]; Abrir con…; Vista rápida [Espacio]; Ver en su carpeta; -; Copiar [Ctrl+C]; -; \
                   Copiar la ruta [Ctrl+Mayús+C]; Compartir…; -; Quitar de los recientes; ";
        assert_eq!(menu(&d, Menu::Items), format!("{own}{end}"));
        // De los favoritos, o de los dos sitios.
        d.stars = vec![r"C:\uno\b.txt".into()];
        d.arrive();
        d.key("shift+left");
        assert!(menu(&d, Menu::Items).contains("; -; (Quitar de los recientes); -; "), "{}", menu(&d, Menu::Items));
        d.keys("end left");
        let star = own.replace("los recientes", "los favoritos");
        assert_eq!(menu(&d, Menu::Items), format!("{star}{end}"));
        d.key("end");
        d.add(r"C:\uno", "a.txt b.txt");
        choose(&mut d, Menu::Items, "Ver en su carpeta");
        assert_eq!((d.path(), d.says()), (r"C:\uno".into(), "[a.txt*] b.txt".into()));
    }

    /// Lo que se encuentra en las carpetas de dentro se puede ir a ver a la suya.
    #[test]
    fn los_de_las_carpetas_de_dentro() {
        let files = [(r"C:\uno", "dos/ a.txt"), (r"C:\uno\dos", "tres/ a.txt b.txt")];
        let mut d = Desk::with(Prefs::default(), &files, &[r"C:\uno"]);
        d.key("ctrl+f");
        d.write("a.t");
        d.wait(0.3);
        d.key("enter");
        assert!(!menu(&d, Menu::Items).contains("Ver en su carpeta"));
        d.key("down");
        assert!(
            menu(&d, Menu::Items).starts_with(
                "Abrir [Intro]; Abrir con…; Vista rápida [Espacio]; Ver en su carpeta; -; Cortar [Ctrl+X]; "
            )
        );
        d.key("shift+up");
        assert!(!menu(&d, Menu::Items).contains("Ver en su carpeta"));
        d.key("end");
        choose(&mut d, Menu::Items, "Ver en su carpeta");
        assert_eq!((d.path(), d.says()), (r"C:\uno\dos".into(), "tres [a.txt*] b.txt".into()));
        // Al volver, lo encontrado sigue como estaba.
        d.key("alt+left");
        assert_eq!(d.says(), r"a.txt [dos\a.txt*]");
    }

    #[test]
    fn el_del_fondo_de_la_lista() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        let own = "Ver >; Ordenar >; Actualizar [F5]; -; Nuevo >; (Pegar) [Ctrl+V]; (Deshacer) [Ctrl+Z]; \
                   (Rehacer) [Ctrl+Y]; -; Abrir una consola aquí; -; Propiedades [Alt+Intro]; Más opciones [Mayús+F10]";
        assert_eq!(menu(&d, Menu::Folder), own);
        assert_eq!(menu(&d, Menu::New), "Carpeta [Ctrl+Mayús+N]; Documento de texto; Acceso directo…");
        assert_eq!(inside(d.menu(&Menu::Folder), "Nuevo"), menu(&d, Menu::New));
        assert_eq!(inside(d.menu(&Menu::Folder), "Ver"), menu(&d, Menu::View));
        assert_eq!(inside(d.menu(&Menu::Folder), "Ordenar"), menu(&d, Menu::Sort));
        d.b.set_copied(&[], true);
        d.b.deeds = Deeds::fake(["mover «a.txt»", "borrar 3"]);
        let then = own
            .replace("(Pegar)", "Pegar")
            .replace("(Deshacer)", "Deshacer: mover «a.txt»")
            .replace("(Rehacer)", "Rehacer: borrar 3");
        assert_eq!(menu(&d, Menu::Folder), then);
        // En el inicio no se crea ni se pega nada.
        d.go("");
        let own = "Ver >; Actualizar [F5]; -; Deshacer: mover «a.txt» [Ctrl+Z]; Rehacer: borrar 3 [Ctrl+Y]";
        assert_eq!(menu(&d, Menu::Folder), own);
        assert_eq!(inside(d.menu(&Menu::Folder), "Ver"), menu(&d, Menu::View));
    }

    #[test]
    fn como_se_llama_uno_nuevo() {
        let name = |ext, kind: &str, called| Fresh::new(Kind::of(ext, kind), called, Seed::Empty).name;
        assert_eq!(name("docx", "Documento de Word", None), "Documento de Word.docx");
        assert_eq!(name("bmp", "Archivo BMP", Some("Nueva imagen")), "Nueva imagen.bmp");
        // Si ya le pone la extensión su programa, no se repite.
        assert_eq!(name("bmp", "Archivo BMP", Some("Nueva.imagen.BMP")), "Nueva.imagen.BMP");
        // Lo que no puede llevar el nombre de un archivo, y lo que haría que se leyera otra cosa.
        assert_eq!(name("ts", "Uno/Dos: tres?", None), "Uno-Dos- tres-.ts");
        assert_eq!(name("ts", " Tipo\u{202e} raro. ", None), "Tipo raro.ts");
        // Los que no valen.
        let long = "x".repeat(253);
        for called in ["", " . ", "CON", &long] {
            assert_eq!(name("ts", "Tipo", Some(called)), "Tipo.ts", "{called}");
        }
        assert_eq!(name("ts", "Tipo", Some(&long[1..])), format!("{}.ts", &long[1..]));
        assert_eq!(name("ts", "aux", None), "ts.ts");
    }

    /// Debajo de los de siempre, los que apuntan otros programas.
    #[test]
    fn el_de_crear_algo() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        let own = "Carpeta [Ctrl+Mayús+N]; Documento de texto; Acceso directo…";
        assert_eq!(menu(&d, Menu::New), own);
        choose(&mut d, Menu::New, "Acceso directo…");
        assert_eq!(d.asks(), [Ask::Do(0, Job::Link(r"C:\uno".into()))]);
        let text = || fresh("txt", "Archivo de texto", "Nuevo.txt");
        d.b.offer(vec![fresh("bmp", "Imagen", "Nueva.bmp"), text(), fresh("xlsx", "Hoja de cálculo", "Hoja.xlsx")]);
        assert_eq!(menu(&d, Menu::New), format!("{own}; -; Imagen; Hoja de cálculo"));
        assert_eq!(inside(d.menu(&Menu::Folder), "Nuevo"), menu(&d, Menu::New));
        choose(&mut d, Menu::New, "Hoja de cálculo");
        assert_eq!(d.field(Field::Name), "[Hoja].xlsx");
        d.key("enter");
        // Con muchos programas, los que caben.
        let all = |n: usize| (0..n).map(|i| fresh(&format!("e{i}"), &format!("Tipo {i}"), "Nuevo"));
        d.b.offer(all(MANY + 1).collect());
        assert!(menu(&d, Menu::New).ends_with(&format!("; Tipo {}", MANY - 1)), "{}", menu(&d, Menu::New));
        // El de texto no ocupa el sitio de otro.
        d.b.offer([text()].into_iter().chain(all(MANY)).collect());
        assert!(menu(&d, Menu::New).ends_with(&format!("; Tipo {}", MANY - 1)), "{}", menu(&d, Menu::New));
        d.b.offer(vec![text()]);
        assert_eq!(menu(&d, Menu::New), own);
    }

    /// Los que se pueden crear se leen al abrir un menú que los lleve, y solo si sirven de algo.
    #[test]
    fn que_menus_llevan_los_de_crear() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        d.key("home");
        let has = |d: &Desk, m: Menu| {
            let new = |a: &(String, Act)| a.1 == Act::Text;
            assert_eq!(d.b.offers(&m), acts(d.menu(&m)).iter().any(new), "{m:?}");
            d.b.offers(&m)
        };
        assert!(has(&d, Menu::New) && has(&d, Menu::Folder));
        for m in [Menu::Items, Menu::View, Menu::Sort, Menu::More, Menu::Tab(d.id(0)), Menu::Place(at(r"D:\"))] {
            assert!(!has(&d, m));
        }
        d.go("");
        assert!(!has(&d, Menu::Folder));
    }

    /// Lo que se sabe de cada tipo puede llegar con el menú abierto.
    #[test]
    fn que_menus_pueden_cambiar_solos() {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.key("end");
        for m in [Menu::New, Menu::Folder, Menu::Items, Menu::Bin] {
            assert!(d.b.awaits(&m), "{m:?}");
        }
        for m in [Menu::View, Menu::Sort, Menu::More, Menu::Tab(d.id(0)), Menu::Place(at(r"D:\"))] {
            assert_eq!((d.b.awaits(&m), d.b.ext_of(&m)), (false, None), "{m:?}");
        }
        d.key("home");
        assert!(!d.b.awaits(&Menu::Items));
        d.go("");
        assert!(!d.b.awaits(&Menu::Folder));
    }

    #[test]
    fn los_programas_llevan_su_dibujo() {
        struct Own;
        impl Art for Own {
            fn of(&self, p: &Piece) -> Option<Picture> {
                assert!(p.what == What::App && p.item.is_none() && p.folder.is_none());
                let image = 100 + p.side as u64;
                (p.name == "Word.exe,0").then_some(Picture { image, photo: None, over: None })
            }
        }
        let mut d = Desk::new(r"C:\uno", "a.txt");
        d.art = &Own;
        d.key("home");
        d.b.know("txt".into(), vec![app("Word"), app("Bloc de notas")]);
        let all = d.menu(&Menu::Items);
        assert!(all.iter().all(|i| i.image.is_none()));
        let Some(Does::More(own)) = all.into_iter().find(|i| i.text == "Abrir con").map(|i| i.does) else { panic!() };
        assert_eq!(own.iter().map(|i| i.image).collect::<Vec<_>>(), [Some(116), None, None, None]);
        // Mientras no se tiene, su símbolo.
        assert!(!own[0].icon.is_empty() && !own[1].icon.is_empty());
    }

    #[test]
    fn los_de_crear_llevan_su_dibujo() {
        struct Own;
        impl Art for Own {
            fn of(&self, p: &Piece) -> Option<Picture> {
                let image = match (p.what, p.kind.ext.as_str(), p.kind.name.as_str()) {
                    (What::Folder, ..) => 100,
                    (What::Kind, "txt", "Archivo de texto") => 200,
                    (What::Kind, "bmp", "Imagen") => 300,
                    (What::App, ..) if p.name == LINK => 400,
                    _ => return None,
                };
                assert!(p.item.is_none() && p.folder.is_none() && (p.name.is_empty() || p.what == What::App));
                Some(Picture { image: image + p.side as u64, photo: None, over: None })
            }
        }
        let mut d = Desk::new(r"C:\uno", "");
        d.art = &Own;
        let images = |d: &Desk, m: Menu| tidy(d.menu(&m)).iter().map(|i| i.image).collect::<Vec<_>>();
        assert_eq!(images(&d, Menu::New), [Some(116), None, Some(416)]);
        let text = fresh("txt", "Archivo de texto", "Nuevo.txt");
        d.b.offer(vec![fresh("bmp", "Imagen", "Nueva.bmp"), text, fresh("xlsx", "Hoja de cálculo", "Hoja.xlsx")]);
        assert_eq!(images(&d, Menu::New), [Some(116), Some(216), Some(416), None, Some(316), None]);
        // Mientras no se tiene, y también si no llega nunca, su símbolo.
        assert!(d.menu(&Menu::New).iter().all(|i| i.does == Does::Line || !i.icon.is_empty()));
        // Los demás son como eran.
        assert!(images(&d, Menu::Folder).iter().all(Option::is_none));
    }

    #[test]
    fn como_se_ve_y_como_se_ordena() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        let own = "✓ Detalles; · Iconos medianos; · Iconos grandes; · Iconos muy grandes; -; ✓ Panel de al lado; \
                   · Panel de detalles; · Archivos ocultos; ✓ Extensiones de los nombres; Columnas >; -; · Todas las carpetas así; \
                   Pantalla completa [F11]";
        assert_eq!(menu(&d, Menu::View), own);
        // Los tamaños que no salen, con el que más se les parece.
        let marked = |d: &Desk| {
            let all = menu(d, Menu::View);
            all.split("; ").take(4).position(|t| t.starts_with('✓')).unwrap()
        };
        for (side, then) in [(48, 1), (64, 1), (96, 2), (128, 2), (192, 3), (256, 3)] {
            d.act(Act::View(View::Icons(side)));
            assert_eq!(marked(&d), then, "{side}");
        }
        let sizes = [("medianos", 48), ("grandes", 96), ("muy grandes", 256)];
        let sizes = sizes.map(|(own, side)| (format!("Iconos {own}"), View::Icons(side)));
        for (i, (text, view)) in [("Detalles".to_string(), View::Rows)].into_iter().chain(sizes).enumerate() {
            choose(&mut d, Menu::View, &text);
            assert_eq!((marked(&d), d.b.tab().form.view), (i, view), "{text}");
        }
        let turns = ["Panel de al lado", "Panel de detalles", "Archivos ocultos", "Extensiones de los nombres"];
        for text in turns.into_iter().chain(["Todas las carpetas así"]) {
            let is_on = |d: &Desk| menu(d, Menu::View).contains(&format!("✓ {text}"));
            let was = is_on(&d);
            choose(&mut d, Menu::View, text);
            assert_eq!(is_on(&d), !was, "{text}");
            choose(&mut d, Menu::View, text);
            assert_eq!(is_on(&d), was, "{text}");
        }

        let own = "✓ Nombre; · Modificado; · Tipo; · Tamaño; · Creado; -; ✓ De menos a más; · De más a menos; -; \
                   Agrupar por >";
        assert_eq!(menu(&d, Menu::Sort), own);
        let groups = "✓ Nada; · Nombre; · Modificado; · Tipo; · Tamaño; · Creado";
        assert_eq!(inside(d.menu(&Menu::Sort), "Agrupar por"), groups);
        choose(&mut d, Menu::Sort, "Tamaño");
        choose(&mut d, Menu::Sort, "De menos a más");
        d.act(Act::Group(Some(By::Kind)));
        assert!(menu(&d, Menu::Sort).starts_with("· Nombre; · Modificado; · Tipo; ✓ Tamaño; "));
        assert!(menu(&d, Menu::Sort).contains("✓ De menos a más; · De más a menos"));
        let groups = "· Nada; · Nombre; · Modificado; ✓ Tipo; · Tamaño; · Creado";
        assert_eq!(inside(d.menu(&Menu::Sort), "Agrupar por"), groups);
        choose(&mut d, Menu::Sort, "De más a menos");
        assert!(menu(&d, Menu::Sort).contains("· De menos a más; ✓ De más a menos"));

        assert_eq!(menu(&d, Menu::Columns), "✓ Modificado; ✓ Tipo; ✓ Tamaño; · Creado");
        assert_eq!(inside(d.menu(&Menu::View), "Columnas"), menu(&d, Menu::Columns));
        choose(&mut d, Menu::Columns, "Creado");
        choose(&mut d, Menu::Columns, "Tipo");
        assert_eq!(menu(&d, Menu::Columns), "✓ Modificado; · Tipo; ✓ Tamaño; ✓ Creado");
        // El inicio es como es: solo se elige lo que se ve en él.
        d.go("");
        let is_off = |m: Menu| d.menu(&m).iter().all(|i| !i.active() || matches!(i.does, Does::Line));
        assert!(is_off(Menu::Sort) && is_off(Menu::Columns), "{}", menu(&d, Menu::Sort));
        let own = "✓ Panel de al lado; · Panel de detalles; ✓ Extensiones de los nombres; ✓ Archivos recientes; -; \
                   Pantalla completa [F11]";
        assert_eq!(menu(&d, Menu::View), own);
        choose(&mut d, Menu::View, "Archivos recientes");
        assert_eq!(menu(&d, Menu::View), own.replace("✓ Archivos recientes", "· Archivos recientes"));
    }

    #[test]
    fn el_de_lo_demas() {
        let mut d = Desk::new(r"C:\Users\yo\Downloads", "a.txt");
        let own = "(Deshacer) [Ctrl+Z]; (Rehacer) [Ctrl+Y]; -; Seleccionar todo [Ctrl+A]; No seleccionar nada; \
                   Invertir la selección; -; Quitar del panel; Copiar su ruta; Abrir una consola en ella; \
                   Ver qué ocupa; Abrir con el Explorador de Windows; Propiedades; -; Otra ventana [Ctrl+N]; \
                   (Recuperar la última pestaña cerrada) [Ctrl+Mayús+T]";
        assert_eq!(menu(&d, Menu::More), own);
        d.keys("ctrl+t ctrl+w");
        d.go("");
        let own = "(Deshacer) [Ctrl+Z]; (Rehacer) [Ctrl+Y]; -; Seleccionar todo [Ctrl+A]; No seleccionar nada; \
                   Invertir la selección; -; Otra ventana [Ctrl+N]; \
                   Recuperar la última pestaña cerrada [Ctrl+Mayús+T]";
        assert_eq!(menu(&d, Menu::More), own);
    }

    #[test]
    fn los_de_ir_a_otro_sitio() {
        let mut d = Desk::new(r"C:\uno\dos\tres", "");
        assert_eq!(menu(&d, Menu::Path), "dos; uno; Windows (C:); Inicio");
        choose(&mut d, Menu::Path, "Windows (C:)");
        assert_eq!(menu(&d, Menu::Path), "Inicio");
        choose(&mut d, Menu::Path, "Inicio");
        assert_eq!((menu(&d, Menu::Path), menu(&d, Menu::Past(true))), ("".into(), "".into()));
        assert_eq!(menu(&d, Menu::Past(false)), "Windows (C:); tres");
        choose(&mut d, Menu::Past(false), "tres");
        assert_eq!((d.path(), menu(&d, Menu::Past(true))), (r"C:\uno\dos\tres".into(), "Windows (C:); Inicio".into()));
        choose(&mut d, Menu::Past(true), "Inicio");
        assert_eq!((d.path(), menu(&d, Menu::Past(false))), ("inicio".into(), "Windows (C:); tres".into()));
        // Como mucho, los últimos veinte.
        for i in 0..30 {
            d.add(&format!(r"C:\uno\{i}"), "");
            d.go(&format!(r"C:\uno\{i}"));
        }
        let past = menu(&d, Menu::Past(false));
        assert_eq!((past.split("; ").next(), past.split("; ").count()), (Some("28"), MANY));
    }

    #[test]
    fn el_de_un_sitio() {
        let d = Desk::home();
        let open = "Abrir; Abrir en otra pestaña; Abrir en otra ventana";
        let more = "Copiar su ruta; Abrir una consola en ella; Ver qué ocupa; Abrir con el Explorador de Windows; \
                    Propiedades";
        let place = |path| menu(&d, Menu::Place(at(path)));
        assert_eq!(place(r"C:\Users\yo\Documents"), format!("{open}; -; Quitar del panel; {more}"));
        assert_eq!(place(r"D:\"), format!("{open}; -; Poner en el panel; {more}"));
        assert_eq!(place(""), "Abrir [Alt+Inicio]; Abrir en otra pestaña; Abrir en otra ventana");
        let acts = acts(d.menu(&Menu::Place(at(r"D:\"))));
        let path = || r"D:\".to_string();
        let own = [
            Act::To(at(r"D:\")),
            Act::Beside(at(r"D:\")),
            Act::Apart(at(r"D:\")),
            Act::Pin(path(), true),
            Act::Paths(vec![path()]),
            Act::Console(Some(path())),
            Act::Weigh(Some(path())),
            Act::Windows(path()),
            Act::Properties(Some(path())),
        ];
        assert!(acts.iter().map(|a| &a.1).eq(&own), "{acts:?}");
    }

    /// Solo lo llevan las que se pueden quitar, y está lo primero.
    #[test]
    fn expulsar_una_unidad() {
        let mut d = Desk::home();
        let drive = |name: &str, ejects| Drive {
            path: format!(r"{name}:\"),
            name: name.into(),
            disk: Disk::Removable,
            used: 1,
            total: 2,
            ejects,
        };
        d.b.set_drives(vec![drive("C", false), drive("E", true)]);
        d.add(r"E:\", "fotos/");
        d.arrive();
        let ejects = |d: &Desk, m: Menu| menu(d, m).split("; ").position(|t| t == "Expulsar");
        let place = |path| Menu::Place(at(path));
        assert_eq!([r"C:\", r"E:\", r"E:\fotos", ""].map(|p| ejects(&d, place(p))), [None, Some(4), None, None]);
        assert!(menu(&d, place(r"E:\")).contains("; -; Expulsar; Poner en el panel; "));
        choose(&mut d, place(r"E:\"), "Expulsar");
        assert_eq!(d.asks(), [Ask::Eject(r"E:\".into())]);
        // La del inicio.
        d.b.choose().go(2, false, false);
        assert_eq!((d.b.tab().picked(), ejects(&d, Menu::Items)), (all(&[r"C:\"]), None));
        d.b.choose().go(3, false, false);
        assert_eq!(d.b.tab().picked(), [r"E:\"]);
        assert!(menu(&d, Menu::Items).contains("; Expulsar; Poner en el panel; "));
        choose(&mut d, Menu::Items, "Expulsar");
        assert_eq!(d.asks(), [Ask::Eject(r"E:\".into())]);
        // Y si se está en ella.
        assert_eq!(ejects(&d, Menu::More), None);
        d.go(r"E:\");
        choose(&mut d, Menu::More, "Expulsar");
        assert_eq!(d.asks(), [Ask::Eject(r"E:\".into())]);
        d.go(r"E:\fotos");
        assert_eq!(ejects(&d, Menu::More), None);
    }

    /// Hasta que se sabe lo que hay en ella se puede vaciar: ya pregunta Windows.
    #[test]
    fn el_de_la_papelera() {
        let mut d = Desk::new(r"C:\uno", "a.txt");
        assert_eq!(menu(&d, Menu::Bin), "Abrir; -; Vaciar la Papelera…");
        d.b.set_bin(3, 5 << 20);
        assert_eq!(menu(&d, Menu::Bin), "Abrir; -; Vaciar la Papelera… [5,0 MB]");
        choose(&mut d, Menu::Bin, "Vaciar la Papelera…");
        choose(&mut d, Menu::Bin, "Abrir");
        assert_eq!(d.asks(), [Ask::Empty, Ask::Windows("shell:RecycleBinFolder".into())]);
        // Lo que hay puede no ocupar nada.
        d.b.set_bin(1, 0);
        assert_eq!(menu(&d, Menu::Bin), "Abrir; -; Vaciar la Papelera… [0 KB]");
        d.b.set_bin(0, 0);
        assert_eq!(menu(&d, Menu::Bin), "Abrir; -; (Vaciar la Papelera…)");
    }

    #[test]
    fn los_de_las_pestanas() {
        let mut d = Desk::new(r"C:\uno", "");
        let id = d.id(0);
        let own = "Nueva pestaña [Ctrl+T]; Duplicar; (Mover a una ventana nueva); -; Cerrar; (Cerrar las demás); \
                   (Cerrar las de la derecha); -; (Recuperar la última cerrada) [Ctrl+Mayús+T]";
        assert_eq!(menu(&d, Menu::Tab(id)), own);
        choose(&mut d, Menu::Tab(id), "Duplicar");
        d.keys("ctrl+t ctrl+w");
        let own = "Nueva pestaña [Ctrl+T]; Duplicar; Mover a una ventana nueva; -; Cerrar; Cerrar las demás; \
                   Cerrar las de la derecha; -; Recuperar la última cerrada [Ctrl+Mayús+T]";
        assert_eq!(menu(&d, Menu::Tab(id)), own);
        assert!(menu(&d, Menu::Tab(d.id(1))).contains("(Cerrar las de la derecha)"));
        assert_eq!(menu(&d, Menu::Tabs), "· uno; ✓ uno; -; Nueva pestaña [Ctrl+T]");
        let all = acts(d.menu(&Menu::Tabs));
        assert_eq!([&all[0].1, &all[1].1], [&Act::Tab(d.id(0)), &Act::Tab(d.id(1))]);
        // Con muchas, las de alrededor de la que se ve.
        for i in 0..38 {
            d.add(&format!(r"C:\uno\{i}"), "");
            d.act(Act::New);
            d.go(&format!(r"C:\uno\{i}"));
        }
        let some = |d: &Desk| {
            let all = acts(d.menu(&Menu::Tabs));
            (all[0].0.clone(), all[all.len() - 2].0.clone(), all.len() - 1)
        };
        assert_eq!(some(&d), ("18".into(), "37".into(), MANY));
        d.act(Act::Nth(0));
        assert_eq!(some(&d), ("uno".into(), "17".into(), MANY));
        d.act(Act::Tab(d.id(20)));
        assert_eq!((d.names().contains("[18]"), some(&d)), (true, ("8".into(), "27".into(), MANY)));
    }

    #[test]
    fn el_de_un_campo() {
        let mut d = Desk::new(r"C:\uno", "a");
        assert_eq!(menu(&d, Menu::Field(Field::Address)), "");
        d.key("ctrl+f");
        let own = "(Deshacer) [Ctrl+Z]; (Rehacer) [Ctrl+Y]; -; (Cortar) [Ctrl+X]; (Copiar) [Ctrl+C]; Pegar [Ctrl+V]; \
                   -; (Seleccionar todo) [Ctrl+A]";
        assert_eq!(menu(&d, Menu::Field(Field::Seek)), own);
        d.write("uno");
        d.keys("ctrl+z ctrl+y ctrl+a");
        let on = "Deshacer [Ctrl+Z]; (Rehacer) [Ctrl+Y]; -; Cortar [Ctrl+X]; Copiar [Ctrl+C]; Pegar [Ctrl+V]; \
                  -; Seleccionar todo [Ctrl+A]";
        assert_eq!(menu(&d, Menu::Field(Field::Seek)), on);
        d.key("ctrl+z");
        assert_eq!(menu(&d, Menu::Field(Field::Seek)), own.replace("(Rehacer)", "Rehacer"));
    }

    /// Todos los menús que hay, con todo lo que se pueda encendido.
    fn every(spanish: bool) -> Vec<(Menu, Vec<Item<Act>>)> {
        let mut d = Desk::new(r"C:\uno", "dos/ a.txt");
        d.b.here.spanish = spanish;
        d.act(Act::Twin(d.id(0)));
        d.keys("ctrl+t ctrl+w");
        d.b.set_copied(&[], true);
        d.b.deeds = Deeds::fake(["x", "x"]);
        d.key("ctrl+f");
        d.write("d");
        d.keys("tab home");
        let (place, field) = (Menu::Place(at(r"C:\")), Menu::Field(Field::Seek));
        d.b.drives.iter_mut().for_each(|own| own.ejects = true);
        let all = [Menu::New, Menu::Sort, Menu::View, Menu::More, Menu::Tab(d.id(0)), place, Menu::Items, Menu::Bin];
        let rest = [Menu::Folder, Menu::Columns, field, Menu::Tabs, Menu::Past(false), Menu::Path];
        all.into_iter().chain(rest).map(|m| (m.clone(), tidy(d.menu(&m)))).collect()
    }

    #[test]
    fn cada_cosa_tiene_su_dibujo_y_esta_en_las_dos_lenguas() {
        fn same(a: &[Item<Act>], b: &[Item<Act>]) {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                assert!(a.icon.is_empty() || crate::panels::symbol(a.icon).is_some(), "{}", a.icon);
                assert_eq!((a.icon, a.active()), (b.icon, b.active()), "{}", a.text);
                // Los nombres de las carpetas son los que son.
                let is_name = matches!(a.does, Does::Act(Act::To(_) | Act::Past(..)) | Does::Switch(_, Act::Tab(_)));
                assert!(is_name || a.does == Does::Line || a.text != b.text, "«{}» no se ha traducido", a.text);
                if let (Does::More(a), Does::More(b)) = (&a.does, &b.does) {
                    same(a, b);
                }
            }
        }
        for ((m, a), (_, b)) in every(true).into_iter().zip(every(false)) {
            assert!(m == Menu::Past(false) || a.len() > 1, "{m:?}");
            same(&a, &b);
        }
        for by in ORDERS {
            assert_ne!(by_name(by, true), by_name(by, false));
        }
    }

    #[test]
    fn todo_se_puede_hacer_desde_un_menu() {
        let all: Vec<Act> = every(true).into_iter().flat_map(|m| acts(m.1)).map(|a| a.1).collect();
        // Lo que tiene tecla, salvo moverse, que son botones.
        let moves = |a: &Act| {
            use Act::*;
            matches!(a, Turn(_) | Nth(_) | Back | Forth | Up | Address | Seek | Zoom(_) | Menu(_) | Quit | Close(None))
        };
        for (k, a) in keys() {
            let is_there = all.contains(&a) || matches!(a, Act::Erase | Act::To(_) | Act::View(_)) || moves(&a);
            assert!(is_there, "{} no está en ningún menú", k.label(true));
        }
        for by in ORDERS {
            assert!(all.contains(&Act::Sort(by)) && all.contains(&Act::Group(Some(by))));
        }
    }
}
