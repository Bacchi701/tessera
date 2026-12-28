//! Lo que se le puede pedir al bloc de notas: con qué teclas y en qué menús sale.

use crate::codec::{Code, Kind};
use crate::docs::{Answer, Doc};
use crate::keys::{Chord, MOD_ALT, MOD_CTRL, MOD_SHIFT, parse};
use crate::menu::Item;
use crate::notes::{Notes, folder_of, name_of};
use crate::notes_view::MENUS;
use crate::seek::Tool;
use crate::text::Eol;

/// Donde se dice un documento, sin ninguno es el que se ve.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    New,
    /// Otra ventana.
    Window,
    Open,
    Recent(String),
    /// Vaciar la lista de los que se han abierto, y recordarlos o no.
    Forget,
    Recents,
    Save(Option<u64>),
    SaveAs,
    SaveAll,
    Print,
    /// Cómo sale en papel.
    Setup,
    /// Enseñar el archivo en su carpeta, o copiar su ruta.
    Folder(Option<u64>),
    Path(Option<u64>),
    Close(Option<u64>),
    CloseOthers(u64),
    /// Las que hay a su derecha.
    CloseAfter(u64),
    Reopen,
    Quit,

    /// Ir a una pestaña, a la de al lado o a la que ocupa ese puesto.
    Tab(u64),
    Turn(bool),
    Nth(usize),

    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Erase,
    All,
    Date,
    Tool(Tool),
    CloseTool,
    /// Buscar la que sigue, o la de antes.
    Seek(bool),
    Swap,
    SwapAll,
    /// Ir a la línea que está escrita.
    Go,
    Case,
    Whole,

    /// Un paso más o menos, o como siempre si es cero.
    Zoom(i32),
    ZoomTo(u16),
    Wrap,
    Status,
    Font,
    /// Recordar lo que no se guarde.
    Keep,

    /// Subrayar lo mal escrito.
    Spell,
    /// Cambiar por esto la palabra a la que se ha apuntado.
    Fix(String),
    /// Darla por buena: siempre y en todos los programas, o solo aquí.
    Learn,
    Skip,
    /// Los idiomas de Windows, que es donde se ponen los diccionarios.
    Tongues,

    Eol(Eol),
    Code(Code),
    ReadAs(Kind),
    /// Lo que se contesta a un aviso: volver a leer el archivo, o dejarlo como está.
    Settle(bool),
    Answer(Answer),
    Menu(Menu),

    /// Los sitios en los que cuenta dónde se pulsa: la hoja, un campo, las barras, el hueco que dejan las
    /// pestañas y lo que tapa una pregunta.
    Sheet,
    Field(usize),
    Down,
    Across,
    Strip,
    Veil,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    /// Todas las pestañas.
    Tabs,
    Tab(u64),
    Zoom,
    Eol,
    Code,
    /// Los del botón derecho en la hoja y en un campo.
    Text,
    Field,
}

impl Menu {
    /// El de al lado en la fila de arriba. Los que no están en ella no tienen.
    pub fn beside(self, right: bool) -> Option<Menu> {
        let all = MENUS.map(|m| m.0);
        let i = all.iter().position(|m| *m == self)?;
        Some(all[(i + if right { 1 } else { all.len() - 1 }) % all.len()])
    }
}

/// Las teclas de todo. La primera de cada cosa es la que sale en los menús.
pub fn keys() -> Vec<(Chord, Act)> {
    let plain = [
        ("ctrl+n", Act::New),
        ("ctrl+t", Act::New),
        ("ctrl+shift+n", Act::Window),
        ("ctrl+o", Act::Open),
        ("ctrl+s", Act::Save(None)),
        ("ctrl+shift+s", Act::SaveAs),
        ("ctrl+p", Act::Print),
        ("ctrl+w", Act::Close(None)),
        ("ctrl+f4", Act::Close(None)),
        ("ctrl+shift+w", Act::Quit),
        ("ctrl+shift+t", Act::Reopen),
        ("ctrl+tab", Act::Turn(true)),
        ("ctrl+pagedown", Act::Turn(true)),
        ("ctrl+shift+tab", Act::Turn(false)),
        ("ctrl+pageup", Act::Turn(false)),
        ("ctrl+z", Act::Undo),
        ("alt+backspace", Act::Undo),
        ("ctrl+y", Act::Redo),
        ("ctrl+shift+z", Act::Redo),
        ("ctrl+x", Act::Cut),
        ("ctrl+c", Act::Copy),
        ("ctrl+insert", Act::Copy),
        ("ctrl+v", Act::Paste),
        ("ctrl+a", Act::All),
        ("ctrl+e", Act::All),
        ("ctrl+f", Act::Tool(Tool::Find)),
        ("ctrl+b", Act::Tool(Tool::Find)),
        ("ctrl+h", Act::Tool(Tool::Replace)),
        ("ctrl+g", Act::Tool(Tool::Line)),
        ("f3", Act::Seek(true)),
        ("shift+f3", Act::Seek(false)),
        ("f5", Act::Date),
        ("ctrl+plus", Act::Zoom(1)),
        ("ctrl+shift+plus", Act::Zoom(1)),
        ("ctrl+minus", Act::Zoom(-1)),
        ("ctrl+0", Act::Zoom(0)),
        ("alt+z", Act::Wrap),
        ("f10", Act::Menu(Menu::File)),
        ("alt+f", Act::Menu(Menu::File)),
        ("alt+a", Act::Menu(Menu::File)),
        ("alt+e", Act::Menu(Menu::Edit)),
        ("alt+v", Act::Menu(Menu::View)),
    ];
    let mut all: Vec<_> = plain.into_iter().filter_map(|(k, a)| Some((parse(k).ok()?, a))).collect();
    let shift = |vk| Chord { mods: MOD_SHIFT, vk };
    all.extend([(shift(DELETE), Act::Cut), (shift(INSERT), Act::Paste)]);
    all.extend((0..9).map(|n| (Chord { mods: MOD_CTRL, vk: 0x31 + n }, Act::Nth(n as usize))));
    all
}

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

/// El nombre de una codificación. En los UTF-16 lo raro es que no lleven la marca.
pub fn code_name(c: Code, spanish: bool) -> String {
    let (name, more) = match (c.kind, c.mark) {
        (Kind::Utf8, false) => ("UTF-8", ""),
        (Kind::Utf8, true) => ("UTF-8", if spanish { " con BOM" } else { " with BOM" }),
        (Kind::Ansi(page), _) => return format!("ANSI ({page})"),
        (kind, mark) => {
            let more = if spanish { " sin BOM" } else { " without BOM" };
            (if kind == Kind::Utf16Le { "UTF-16 LE" } else { "UTF-16 BE" }, if mark { "" } else { more })
        }
    };
    format!("{name}{more}")
}

/// Las que se ofrecen para guardar: las de siempre y la que ya tenga.
pub fn codes(ansi: u16, own: Code) -> Vec<Code> {
    let usual = [
        (Kind::Utf8, false),
        (Kind::Utf8, true),
        (Kind::Utf16Le, true),
        (Kind::Utf16Be, true),
        (Kind::Ansi(ansi), false),
    ];
    let mut all = usual.map(|(kind, mark)| Code { kind, mark }).to_vec();
    if !all.contains(&own) {
        all.push(own);
    }
    all
}

/// El de una manera de acabar las líneas.
pub fn eol_name(e: Eol) -> &'static str {
    match e {
        Eol::Crlf => "Windows (CRLF)",
        Eol::Lf => "Unix (LF)",
        Eol::Cr => "Mac (CR)",
    }
}

/// Los tamaños que se ofrecen, en %.
const ZOOMS: [u16; 7] = [50, 75, 100, 125, 150, 200, 300];
/// Las pestañas que salen en su menú: con más no cabría en la pantalla.
const TABS: usize = 20;

impl Notes {
    /// Con la tecla que hace lo mismo, si la hay.
    fn item(&self, icon: &'static str, text: &'static str, act: Act) -> Item<Act> {
        let key = self.keys.iter().find(|k| k.1 == act).map(|k| k.0.label(self.here.spanish));
        Item::new(icon, text, act).keys(key.unwrap_or_default())
    }

    pub fn menu(&self, m: Menu) -> Vec<Item<Act>> {
        let line = Item::line;
        match m {
            Menu::File => vec![
                self.item("add", self.say("Nueva pestaña", "New tab"), Act::New),
                self.item("window", self.say("Nueva ventana", "New window"), Act::Window),
                self.item("file", self.say("Abrir…", "Open…"), Act::Open),
                self.recent(),
                line(),
                self.item("save", self.say("Guardar", "Save"), Act::Save(None)),
                self.item("", self.say("Guardar como…", "Save as…"), Act::SaveAs),
                self.item("", self.say("Guardar todo", "Save all"), Act::SaveAll),
                line(),
                self.item("print", self.say("Imprimir…", "Print…"), Act::Print),
                self.item("", self.say("Configurar página…", "Page setup…"), Act::Setup),
                self.folder(None),
                line(),
                self.reopen(),
                self.item("close", self.say("Cerrar la pestaña", "Close tab"), Act::Close(None)),
                self.item("exit", self.say("Cerrar la ventana", "Close window"), Act::Quit),
            ],
            Menu::Edit => {
                let all = [
                    self.edits(),
                    vec![
                        line(),
                        self.item("search", self.say("Buscar…", "Find…"), Act::Tool(Tool::Find)),
                        self.item("", self.say("Buscar la siguiente", "Find next"), Act::Seek(true)),
                        self.item("", self.say("Buscar la anterior", "Find previous"), Act::Seek(false)),
                        self.item("", self.say("Reemplazar…", "Replace…"), Act::Tool(Tool::Replace)),
                        self.item("", self.say("Ir a la línea…", "Go to line…"), Act::Tool(Tool::Line)),
                        line(),
                        self.all(),
                        self.item("clock", self.say("Fecha y hora", "Date and time"), Act::Date)
                            .only_if(self.doc().is_ready()),
                    ],
                ];
                all.concat()
            }
            Menu::View => vec![
                self.item("zoomin", self.say("Ampliar", "Zoom in"), Act::Zoom(1)),
                self.item("zoomout", self.say("Reducir", "Zoom out"), Act::Zoom(-1)),
                self.item("", self.say("Tamaño normal", "Normal size"), Act::Zoom(0)).only_if(self.prefs.zoom != 100),
                line(),
                Item::switch("", self.say("Ajuste de línea", "Word wrap"), self.prefs.wrap, Act::Wrap),
                Item::switch("", self.say("Barra de estado", "Status bar"), self.prefs.status, Act::Status),
                self.item("font", self.say("Fuente…", "Font…"), Act::Font),
                line(),
                self.spelling(),
                Item::switch(
                    "",
                    self.say("Recordar lo que no se guarde", "Remember unsaved text"),
                    self.prefs.keep,
                    Act::Keep,
                ),
            ],
            Menu::Text => [self.words(), self.edits(), vec![line(), self.all()]].concat(),
            Menu::Field => [self.edits(), vec![line(), self.all()]].concat(),
            Menu::Zoom => {
                let item = |z: u16| Item::switch("", format!("{z} %"), z == self.prefs.zoom, Act::ZoomTo(z));
                ZOOMS.map(item).to_vec()
            }
            Menu::Eol => {
                let eol = self.doc().pad.writer.eol();
                let item = |e| Item::switch("", eol_name(e), e == eol, Act::Eol(e)).only_if(self.doc().is_ready());
                [Eol::Crlf, Eol::Lf, Eol::Cr].map(item).to_vec()
            }
            Menu::Code => self.codes(),
            Menu::Tabs => {
                let (labels, at) = (self.docs.labels(), self.docs.at());
                let from = at.saturating_sub(TABS / 2).min(labels.len().saturating_sub(TABS));
                let some = self.docs.all().iter().zip(labels).enumerate().skip(from).take(TABS);
                let item = |(i, (d, (name, folder))): (usize, (&Doc, (String, Option<String>)))| {
                    let name = [Some(self.name(&name)), folder].into_iter().flatten().collect::<Vec<_>>();
                    Item::switch("", name.join("  ·  "), i == at, Act::Tab(d.id))
                };
                let mut all: Vec<_> = some.map(item).collect();
                all.extend([line(), self.item("add", self.say("Nueva pestaña", "New tab"), Act::New), self.reopen()]);
                all
            }
            Menu::Tab(id) => {
                let Some(i) = self.docs.place(id) else { return vec![] };
                let (n, d) = (self.docs.all().len(), &self.docs.all()[i]);
                vec![
                    Item::new("save", self.say("Guardar", "Save"), Act::Save(Some(id))).only_if(!d.is_clean()),
                    self.folder(Some(id)),
                    Item::new("copy", self.say("Copiar su ruta", "Copy its path"), Act::Path(Some(id)))
                        .only_if(d.path.is_some()),
                    line(),
                    Item::new("close", self.say("Cerrar", "Close"), Act::Close(Some(id))),
                    Item::new("", self.say("Cerrar las demás", "Close the others"), Act::CloseOthers(id))
                        .only_if(n > 1),
                    Item::new(
                        "",
                        self.say("Cerrar las de la derecha", "Close those to the right"),
                        Act::CloseAfter(id),
                    )
                    .only_if(i + 1 < n),
                    line(),
                    self.reopen(),
                ]
            }
        }
    }

    /// Lo que se puede hacer con la palabra mal escrita a la que se ha apuntado, si es que hay una.
    fn words(&self) -> Vec<Item<Act>> {
        let Some(aim) = self.aimed() else { return vec![] };
        let nothing = |text| vec![Item::new("", text, Act::Skip).only_if(false)];
        let skip = Item::new("", self.say("Omitir", "Ignore"), Act::Skip);
        if aim.mark.twice {
            let text = self.say("Quitar la repetida", "Delete repeated word");
            return vec![Item::new("delete", text, Act::Fix(String::new())), skip, Item::line()];
        }
        let mut all = match &aim.ideas {
            None => nothing(self.say("Buscando sugerencias…", "Looking for suggestions…")),
            Some(ideas) if ideas.is_empty() => nothing(self.say("Sin sugerencias", "No suggestions")),
            Some(ideas) => ideas.iter().map(|t| Item::new("", t, Act::Fix(t.clone()))).collect(),
        };
        let learn = Item::new("add", self.say("Añadir al diccionario", "Add to dictionary"), Act::Learn);
        all.extend([Item::line(), learn, skip, Item::line()]);
        all
    }

    /// El interruptor del corrector. Sin ningún diccionario, lleva a donde se ponen.
    fn spelling(&self) -> Item<Act> {
        if self.spell.is_lost() {
            let text = self.say("Corrector ortográfico: poner un diccionario…", "Spell check: add a dictionary…");
            return Item::new("", text, Act::Tongues);
        }
        Item::switch("", self.say("Corrector ortográfico", "Spell check"), self.is_spelled(), Act::Spell)
    }

    /// Lo que se le puede hacer a lo escrito donde está el cursor.
    fn edits(&self) -> Vec<Item<Act>> {
        let w = &self.pad().writer;
        let is_ready = self.seek.focus.is_some() || self.doc().is_ready();
        let is_picked = is_ready && !w.picked().is_empty();
        vec![
            self.item("undo", self.say("Deshacer", "Undo"), Act::Undo).only_if(is_ready && w.can_undo()),
            self.item("redo", self.say("Rehacer", "Redo"), Act::Redo).only_if(is_ready && w.can_redo()),
            Item::line(),
            self.item("cut", self.say("Cortar", "Cut"), Act::Cut).only_if(is_picked),
            self.item("copy", self.say("Copiar", "Copy"), Act::Copy).only_if(is_picked),
            self.item("paste", self.say("Pegar", "Paste"), Act::Paste).only_if(is_ready),
            self.item("delete", self.say("Borrar", "Delete"), Act::Erase).only_if(is_picked),
        ]
    }

    fn all(&self) -> Item<Act> {
        let is_empty = self.pad().writer.text().is_empty();
        self.item("", self.say("Seleccionar todo", "Select all"), Act::All).only_if(!is_empty)
    }

    fn folder(&self, id: Option<u64>) -> Item<Act> {
        let has = id.map_or(Some(self.docs.at()), |id| self.docs.place(id));
        let has = has.is_some_and(|i| self.docs.all()[i].path.is_some());
        self.item("folder", self.say("Abrir su carpeta", "Open its folder"), Act::Folder(id)).only_if(has)
    }

    fn reopen(&self) -> Item<Act> {
        let text = self.say("Recuperar la última cerrada", "Reopen closed tab");
        self.item("history", text, Act::Reopen).only_if(self.docs.can_reopen())
    }

    fn recent(&self) -> Item<Act> {
        let item = |path: &String| Item::new("", name_of(path), Act::Recent(path.clone())).keys(folder_of(path));
        let mut all: Vec<_> = self.prefs.recent.iter().map(item).collect();
        let clear = Item::new("", self.say("Vaciar la lista", "Clear the list"), Act::Forget);
        let text = self.say("Recordar los que se abren", "Remember opened files");
        let keep = Item::switch("", text, self.prefs.recents, Act::Recents);
        all.extend([Item::line(), clear.only_if(!self.prefs.recent.is_empty()), keep]);
        Item::more("history", self.say("Abiertos hace poco", "Recent"), all)
    }

    /// Con qué se guarda y, si no hay cambios que perder, como qué se vuelve a leer.
    fn codes(&self) -> Vec<Item<Act>> {
        let d = self.doc();
        let spanish = self.here.spanish;
        let save = |c| Item::switch("", code_name(c, spanish), c == d.code, Act::Code(c)).only_if(d.is_ready());
        let read = |kind| {
            let mark = matches!(kind, Kind::Utf16Le | Kind::Utf16Be);
            Item::new("", code_name(Code { kind, mark }, spanish), Act::ReadAs(kind))
        };
        let mut all = vec![Item::title(self.say("Guardar en", "Save in"))];
        all.extend(codes(self.here.ansi, d.code).into_iter().map(save));
        let reads = [Kind::Utf8, Kind::Utf16Le, Kind::Utf16Be, Kind::Ansi(self.here.ansi)].map(read).to_vec();
        let text = self.say("Volver a leerlo como", "Read again as");
        all.extend([Item::line(), Item::more("", text, reads).only_if(d.path.is_some() && d.is_clean())]);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Does;
    use crate::notes::tests::Desk;

    fn find<'a>(items: &'a [Item<Act>], a: &Act) -> Option<&'a Item<Act>> {
        items.iter().find_map(|i| match &i.does {
            Does::Act(b) | Does::Switch(_, b) => (a == b).then_some(i),
            Does::More(v) => find(v, a),
            _ => None,
        })
    }

    fn on(items: &[Item<Act>]) -> Vec<&str> {
        items.iter().filter(|i| matches!(i.does, Does::Switch(true, _))).map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn las_teclas_se_entienden_y_no_se_repiten() {
        let all = keys();
        assert_eq!(all.len(), 42 + 2 + 9, "alguna no se ha entendido");
        for (i, (k, a)) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| b.0 != *k), "{} está dos veces", k.label(true));
            assert!(!k.label(true).is_empty() && *a != Act::Veil);
        }
        // Las del teclado numérico, con Ctrl.
        assert_eq!(chord(0x6B, true, false, false), parse("ctrl+plus").unwrap());
        assert_eq!(chord(0x6D, true, false, false), parse("ctrl+minus").unwrap());
        assert_eq!(chord(0x69, true, false, false), parse("ctrl+9").unwrap());
        for vk in [0x69, 0x6B, 0x6D] {
            assert_eq!(chord(vk, false, false, false), Chord { mods: 0, vk: vk.into() });
        }
        // Las de cortar y pegar de toda la vida.
        let act = |vk, ctrl, shift| all.iter().find(|k| k.0 == chord(vk, ctrl, shift, false)).map(|k| k.1.clone());
        let (delete, insert) = (DELETE as u16, INSERT as u16);
        assert_eq!([act(delete, false, true), act(insert, false, true)], [Some(Act::Cut), Some(Act::Paste)]);
        assert_eq!(act(insert, true, false), Some(Act::Copy));
        assert_eq!(chord(0x53, true, true, true).mods, MOD_CTRL | MOD_SHIFT | MOD_ALT);
    }

    #[test]
    fn todo_se_puede_hacer_desde_un_menu() {
        let mut d = Desk::new();
        d.open("a.txt", "uno");
        d.open("b.txt", "dos");
        d.act(Act::Close(None));
        d.write("x");
        d.act(Act::Undo);
        d.act(Act::All);
        // Para que haya algo que deshacer y algo que rehacer.
        d.write("yz");
        d.key("enter");
        d.act(Act::Undo);
        d.act(Act::All);
        d.act(Act::Zoom(1));
        let all: Vec<Item<Act>> = [Menu::File, Menu::Edit, Menu::View].into_iter().flat_map(|m| d.n.menu(m)).collect();
        let known = keys();
        #[rustfmt::skip]
        let wanted = [
            Act::New, Act::Window, Act::Open, Act::Save(None), Act::SaveAs, Act::SaveAll, Act::Print, Act::Setup,
            Act::Recents, Act::Folder(None), Act::Reopen, Act::Close(None), Act::Quit, Act::Forget,
            Act::Undo, Act::Redo, Act::Cut, Act::Copy, Act::Paste, Act::Erase, Act::All, Act::Date,
            Act::Tool(Tool::Find), Act::Tool(Tool::Replace), Act::Tool(Tool::Line), Act::Seek(true), Act::Seek(false),
            Act::Zoom(1), Act::Zoom(-1), Act::Zoom(0), Act::Wrap, Act::Status, Act::Font, Act::Keep, Act::Spell,
        ];
        for a in wanted {
            let i = find(&all, &a).unwrap_or_else(|| panic!("falta {a:?}, o está apagado"));
            // Con la tecla que hace lo mismo, si la hay.
            let key = known.iter().find(|k| k.1 == a).map(|k| k.0.label(true));
            if !matches!(i.does, Does::Switch(..)) {
                assert_eq!(i.keys, key.unwrap_or_default(), "{a:?}");
            }
        }
        assert_eq!(find(&all, &Act::Save(None)).unwrap().keys, "Ctrl+S");
        assert_eq!(find(&all, &Act::Seek(false)).unwrap().keys, "Mayús+F3");
        assert!(all.iter().all(|i| !i.text.is_empty() || i.does == Does::Line));
        assert!(all.iter().all(|i| i.icon.is_empty() || crate::panels::symbol(i.icon).is_some()));
    }

    #[test]
    fn de_un_menu_se_pasa_al_de_al_lado() {
        let top = [Menu::File, Menu::Edit, Menu::View];
        for (i, m) in top.into_iter().enumerate() {
            let next = top[(i + 1) % 3];
            assert_eq!((m.beside(true), next.beside(false)), (Some(next), Some(m)));
        }
        for m in [Menu::Tabs, Menu::Tab(1), Menu::Zoom, Menu::Eol, Menu::Code, Menu::Text, Menu::Field] {
            assert_eq!((m.beside(true), m.beside(false)), (None, None));
        }
    }

    #[test]
    fn lo_que_ahora_no_sirve_sale_apagado() {
        let d = Desk::new();
        let has = |d: &Desk, m, a: Act| find(&d.n.menu(m), &a).is_some();
        let edit = [Act::Undo, Act::Redo, Act::Cut, Act::Copy, Act::Erase, Act::All];
        assert!(edit.iter().all(|a| !has(&d, Menu::Edit, a.clone()) && !has(&d, Menu::Text, a.clone())));
        assert!(has(&d, Menu::Edit, Act::Paste) && has(&d, Menu::Text, Act::Paste));
        assert!(!has(&d, Menu::File, Act::Folder(None)) && !has(&d, Menu::File, Act::Reopen));
        assert!(!has(&d, Menu::File, Act::Forget), "aún no se ha abierto ninguno");
        assert!(has(&d, Menu::File, Act::Recents));
        assert!(!has(&d, Menu::View, Act::Zoom(0)), "ya está así");
        // En un campo, los suyos.
        let mut d = Desk::new();
        d.act(Act::Tool(Tool::Find));
        d.write("ab");
        assert!(has(&d, Menu::Field, Act::Undo) && has(&d, Menu::Field, Act::All) && !has(&d, Menu::Field, Act::Cut));
        d.key("ctrl+a");
        assert!(has(&d, Menu::Field, Act::Cut));
        // Mientras se abre un archivo no se puede escribir en él.
        d.n.open(vec!["C:\\a.txt".into()]);
        d.step();
        assert!(!has(&d, Menu::Text, Act::Paste) && !has(&d, Menu::Edit, Act::Date));
        assert!(!has(&d, Menu::Code, Act::Code(Code::default())) && !has(&d, Menu::Eol, Act::Eol(Eol::Lf)));
        // En la barra de buscar, sí.
        d.click(Act::Field(crate::seek::WHAT));
        assert!(has(&d, Menu::Field, Act::Paste));
        d.files.insert("C:\\a.txt".into(), ("uno".into(), 1));
        d.serve();
        assert!(has(&d, Menu::Code, Act::Code(Code::default())) && has(&d, Menu::Eol, Act::Eol(Eol::Lf)));
    }

    #[test]
    fn los_abiertos_hace_poco() {
        let mut d = Desk::new();
        d.open("uno\\a.txt", "1");
        d.open("b.txt", "2");
        let menu = d.n.menu(Menu::File);
        let Some(Does::More(all)) = menu.iter().find(|i| i.text == "Abiertos hace poco").map(|i| &i.does) else {
            panic!("{menu:?}")
        };
        let lines: Vec<_> = all.iter().map(|i| (i.text.as_str(), i.keys.as_str())).collect();
        let last = [("", ""), ("Vaciar la lista", ""), ("Recordar los que se abren", "")];
        assert_eq!(lines, [&[("b.txt", "notas"), ("a.txt", "uno")][..], &last].concat());
        assert!(matches!(all[4].does, Does::Switch(true, Act::Recents)));
        assert_eq!(all[1].does, Does::Act(Act::Recent("C:\\notas\\uno\\a.txt".into())));
    }

    #[test]
    fn las_codificaciones_y_los_saltos_de_linea() {
        let mut d = Desk::new();
        let code = |kind, mark| Code { kind, mark };
        assert_eq!(on(&d.n.menu(Menu::Code)), ["UTF-8"]);
        assert!(find(&d.n.menu(Menu::Code), &Act::ReadAs(Kind::Utf8)).is_none(), "no hay archivo");
        d.act(Act::Code(code(Kind::Utf16Be, false)));
        let menu = d.n.menu(Menu::Code);
        assert_eq!(on(&menu), ["UTF-16 BE sin BOM"], "aunque sea rara");
        for c in [code(Kind::Utf8, true), code(Kind::Utf16Le, true), code(Kind::Ansi(1252), false)] {
            assert!(find(&menu, &Act::Code(c)).is_some(), "{c:?}");
        }
        d.open("a.txt", "uno");
        for kind in [Kind::Utf8, Kind::Utf16Le, Kind::Utf16Be, Kind::Ansi(1252)] {
            assert!(find(&d.n.menu(Menu::Code), &Act::ReadAs(kind)).is_some());
        }
        d.write("x");
        assert!(find(&d.n.menu(Menu::Code), &Act::ReadAs(Kind::Utf8)).is_none(), "se perdería");
        assert_eq!(on(&d.n.menu(Menu::Eol)), ["Windows (CRLF)"]);
        d.act(Act::Eol(Eol::Cr));
        assert_eq!(on(&d.n.menu(Menu::Eol)), ["Mac (CR)"]);
        assert_eq!(code_name(code(Kind::Ansi(1251), false), true), "ANSI (1251)");
        assert_eq!(code_name(code(Kind::Utf8, true), false), "UTF-8 with BOM");
        assert_eq!(code_name(code(Kind::Utf16Le, true), true), "UTF-16 LE");
        d.act(Act::ZoomTo(200));
        assert_eq!(on(&d.n.menu(Menu::Zoom)), ["200 %"]);
        d.act(Act::ZoomTo(40));
        assert_eq!(on(&d.n.menu(Menu::Zoom)), Vec::<&str>::new());
    }

    #[test]
    fn los_de_las_pestañas() {
        let mut d = Desk::new();
        (0..3).for_each(|i| d.open(&format!("{i}.txt"), "x"));
        let ids: Vec<u64> = d.n.docs.all().iter().map(|d| d.id).collect();
        let menu = d.n.menu(Menu::Tab(ids[1]));
        #[rustfmt::skip]
        let wanted = [
            Act::Folder(Some(ids[1])), Act::Path(Some(ids[1])), Act::Close(Some(ids[1])),
            Act::CloseOthers(ids[1]), Act::CloseAfter(ids[1]),
        ];
        assert!(wanted.iter().all(|a| find(&menu, a).is_some()), "{menu:?}");
        assert!(find(&menu, &Act::Save(Some(ids[1]))).is_none(), "no tiene cambios");
        assert!(find(&d.n.menu(Menu::Tab(ids[2])), &Act::CloseAfter(ids[2])).is_none(), "es la última");
        assert_eq!(on(&d.n.menu(Menu::Tabs)), ["2.txt"]);
        assert!(find(&d.n.menu(Menu::Tabs), &Act::Tab(ids[0])).is_some());
        // Una sin archivo no tiene carpeta ni ruta, aunque no sea la que se ve.
        d.act(Act::New);
        let blank = d.n.docs.now().id;
        for shown in [ids[2], blank] {
            d.act(Act::Tab(shown));
            for (id, has) in [(ids[0], true), (blank, false)] {
                let menu = d.n.menu(Menu::Tab(id));
                let all = [Act::Folder(Some(id)), Act::Path(Some(id))];
                assert_eq!(all.map(|a| find(&menu, &a).is_some()), [has; 2]);
            }
        }
        d.act(Act::CloseOthers(ids[0]));
        assert!(find(&d.n.menu(Menu::Tab(ids[0])), &Act::CloseOthers(ids[0])).is_none(), "no hay más");
        // Una que ya no está no tiene menú.
        assert!(d.n.menu(Menu::Tab(ids[1])).is_empty());
        // Con muchas, las de alrededor de la que se ve: caben en la pantalla.
        (0..99).for_each(|_| d.act(Act::New));
        d.act(Act::Nth(8));
        let menu = d.n.menu(Menu::Tabs);
        assert!(menu.len() < 25 && on(&menu).len() == 1);
        d.act(Act::Nth(0));
        assert_eq!(on(&d.n.menu(Menu::Tabs)), ["0.txt"]);
        // Viendo la última salen las últimas, y no solo las que tiene delante.
        d.key("ctrl+9");
        let menu = d.n.menu(Menu::Tabs);
        let tabs = menu.iter().filter(|i| matches!(i.does, Does::Switch(..))).collect::<Vec<_>>();
        assert!(tabs.len() == TABS && matches!(tabs[TABS - 1].does, Does::Switch(true, _)));
    }
}
