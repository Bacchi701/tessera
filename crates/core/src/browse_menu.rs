//! Lo que se le puede pedir al explorador: con qué teclas y en qué menús sale.

use crate::browse::Browse;
use crate::browse_prefs::COLUMNS;
use crate::browse_view::icon;
use crate::folder::By;
use crate::keys::{Chord, MOD_ALT, MOD_CTRL, MOD_SHIFT, parse};
use crate::menu::{Does, Item};
use crate::route;
use crate::tab::{Place, Tab, View};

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
    OpenWith,
    /// El menú de Windows, con lo que añaden otros programas.
    More,
    /// Una consola ahí, y lo que ocupa.
    Console(Option<String>),
    Weigh(Option<String>),
    Pin(String, bool),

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
    Side,
    Full,

    Menu(Menu),
    /// Quitar el aviso.
    Hush,

    /// Los sitios en los que cuenta dónde se pulsa: la lista y lo que hay en ella, el borde de una columna y
    /// el del panel, las barras, el hueco que dejan las pestañas, el de la dirección y los campos.
    List,
    Item(usize),
    Edge(By),
    SideEdge,
    Bar,
    SideBar,
    Strip,
    Blank,
    Field(Field),
    /// Una de las carpetas que completan lo escrito.
    Hint(usize),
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
    /// Lo elegido, o la carpeta.
    Items,
    Folder,
    Columns,
    Field(Field),
}

/// Las teclas de todo. La primera de cada cosa es la que sale en los menús.
pub fn keys() -> Vec<(Chord, Act)> {
    let plain = [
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
        ("ctrl+f", Act::Seek),
        ("ctrl+e", Act::Seek),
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
        ("ctrl+plus", Act::Zoom(1)),
        ("ctrl+shift+plus", Act::Zoom(1)),
        ("ctrl+minus", Act::Zoom(-1)),
        ("ctrl+b", Act::Side),
        ("ctrl+h", Act::Hidden),
        ("f11", Act::Full),
        ("f10", Act::Menu(Menu::More)),
    ];
    let mut all: Vec<_> = plain.into_iter().filter_map(|(k, a)| Some((parse(k).ok()?, a))).collect();
    let bare = |mods, vk| Chord { mods, vk };
    all.extend([
        (bare(0, ENTER), Act::Open),
        (bare(0, DELETE), Act::Bin),
        (bare(MOD_SHIFT, DELETE), Act::Erase),
        (bare(MOD_SHIFT, INSERT), Act::Paste),
        (bare(MOD_SHIFT, ENTER), Act::OpenApart),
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

impl Browse {
    /// Con la tecla que hace lo mismo, si la hay. Si ahora no sirve, sale apagado.
    fn item(&self, icon: &'static str, text: &'static str, act: Act) -> Item<Act> {
        let (key, on) = (self.keys.iter().find(|k| k.1 == act), self.can(&act));
        let label = key.map(|k| k.0.label(self.here.spanish)).unwrap_or_default();
        Item::new(icon, text, act).keys(label).only_if(on)
    }

    fn switch(&self, text: &'static str, on: bool, act: Act) -> Item<Act> {
        let can = self.can(&act);
        Item::switch("", text, on, act).only_if(can)
    }

    pub fn menu(&self, m: &Menu) -> Vec<Item<Act>> {
        let line = Item::line;
        let go = |place: &Place, act| Item::new(icon(self, place), self.called(place), act);
        match m {
            Menu::New => vec![
                self.item("newfolder", self.say("Carpeta", "Folder"), Act::Folder),
                self.item("file", self.say("Documento de texto", "Text document"), Act::Text),
            ],
            Menu::Sort => self.sorts(),
            Menu::View => self.views(),
            Menu::Columns => {
                let on = |by| self.prefs.columns.get(by).is_some_and(|c| c.on);
                let column = |by| self.switch(by_name(by, self.here.spanish), on(by), Act::Column(by));
                COLUMNS.map(column).to_vec()
            }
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
            Menu::Items => self.items(),
            Menu::Folder => vec![
                Item::more("layout", self.say("Ver", "View"), self.views()),
                Item::more("swap", self.say("Ordenar", "Sort"), self.sorts()),
                self.item("refresh", self.say("Actualizar", "Refresh"), Act::Again),
                line(),
                Item::more("add", self.say("Nuevo", "New"), self.menu(&Menu::New)).only_if(self.can(&Act::Folder)),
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
        }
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

    fn views(&self) -> Vec<Item<Act>> {
        let (form, show) = (self.tab().form, self.show());
        // Los tamaños que no salen se cuentan con el que más se les parece.
        let near = |least, most| matches!(form.view, View::Icons(side) if (least..=most).contains(&side));
        let icons = |es, en, side, on| self.switch(self.say(es, en), on, Act::View(View::Icons(side)));
        vec![
            self.switch(self.say("Detalles", "Details"), form.view == View::Rows, Act::View(View::Rows)),
            icons("Iconos medianos", "Medium icons", 48, near(0, 64)),
            icons("Iconos grandes", "Large icons", 96, near(65, 128)),
            icons("Iconos muy grandes", "Extra large icons", 256, near(129, u16::MAX)),
            Item::line(),
            self.switch(self.say("Panel de al lado", "Side panel"), self.prefs.side, Act::Side),
            self.switch(self.say("Archivos ocultos", "Hidden files"), show.hidden, Act::Hidden),
            self.switch(self.say("Extensiones de los nombres", "File name extensions"), show.exts, Act::Exts),
            Item::more("", self.say("Columnas", "Columns"), self.menu(&Menu::Columns)),
            Item::line(),
            self.switch(
                self.say("Todas las carpetas así", "All folders like this"),
                self.prefs.is_same(form),
                Act::Same,
            ),
            self.item("full", self.say("Pantalla completa", "Full screen"), Act::Full),
        ]
    }

    /// Deshacer lo último, o volver a hacerlo.
    fn deed(&self, redo: bool) -> Item<Act> {
        let (icon, text, act) = match redo {
            false => ("undo", self.say("Deshacer", "Undo"), Act::Undo),
            true => ("redo", self.say("Rehacer", "Redo"), Act::Redo),
        };
        let mut item = self.item(icon, text, act);
        if let Some(what) = self.deeds[usize::from(redo)].as_ref() {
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
        vec![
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
        ]
    }

    /// Lo que se puede hacer con lo elegido.
    fn items(&self) -> Vec<Item<Act>> {
        let t = self.tab();
        let line = Item::line;
        let is_folder = |i: usize| t.list.is_folder(t.shown.all[i]);
        let has_folder = t.pick.all().any(is_folder);
        // Si es uno solo, dónde está, y si es una carpeta.
        let one = t.pick.all().next().filter(|_| t.pick.many() == 1).and_then(|i| Some((t.path(i)?, is_folder(i))));
        let mut all = vec![self.item("", self.say("Abrir", "Open"), Act::Open)];
        if has_folder {
            all.extend([
                self.item("add", self.say("Abrir en otra pestaña", "Open in new tab"), Act::OpenBeside),
                self.item("window", self.say("Abrir en otra ventana", "Open in new window"), Act::OpenApart),
            ]);
        }
        if let Some((path, is_folder)) = &one {
            if !is_folder {
                all.push(self.item("", self.say("Abrir con…", "Open with…"), Act::OpenWith));
            }
            if t.place == Place::Home && !route::is_root(path) {
                all.push(self.item(
                    "folder",
                    self.say("Ver en su carpeta", "Show in its folder"),
                    Act::Show(path.clone()),
                ));
            }
        }
        all.extend([
            line(),
            self.item("cut", self.say("Cortar", "Cut"), Act::Cut),
            self.item("copy", self.say("Copiar", "Copy"), Act::Copy),
        ]);
        if let Some((_, true)) = one {
            all.push(self.item("paste", self.say("Pegar dentro", "Paste into it"), Act::PasteIn));
        }
        all.extend([line(), self.item("", self.say("Copiar la ruta", "Copy path"), Act::CopyPaths)]);
        if let Some((path, true)) = &one {
            // Lo demás de una carpeta sola, sin lo que ya está en este menú. Con un nombre que Windows no entiende
            // sería de otra.
            let is_odd = t.pick.all().any(|i| t.list.at(t.shown.all[i]).odd);
            let is_here =
                |i: &Item<Act>| matches!(i.does, Does::Act(Act::Paths(_) | Act::Properties(_) | Act::Windows(_)));
            all.extend(self.folder(path).into_iter().filter(|i| !is_here(i)).map(|i| i.only_if(!is_odd)));
        }
        all.extend([
            line(),
            self.item("rename", self.say("Cambiar el nombre", "Rename"), Act::Rename),
            self.item("delete", self.say("Borrar", "Delete"), Act::Bin),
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
