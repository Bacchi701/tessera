//! Menús del clic derecho: qué se puede hacer con cada cosa y cómo se enseñan. Son
//! ventanas propias, como los paneles, para que sigan al tema y no paren el resto
//! mientras están abiertos.

use super::bars::{PATIENCE, What};
use super::panel::View;
use super::{App, NoGlass, T_MENU, moved_to};
use crate::programs::How;
use crate::surface::{self, Renderer, Surface};
use crate::win::{self, Screen, id};
use crate::{autostart, clipboard, helper, input, openers, paths, programs, replace, tweaks};
use tessera_core::bridge::State;
use tessera_core::catalog::Group;
use tessera_core::center::{Ask, Dial, Do, Tile};
use tessera_core::command::{Command, Panel, Power, WORKSPACES};
use tessera_core::config::{Edge, GlassStyle, Settings};
use tessera_core::edit::{self, Place};
use tessera_core::geom::Rect;
use tessera_core::layout::Layout;
use tessera_core::menu::{self, Does, Item};
use tessera_core::notices::Note;
use tessera_core::ui::Color;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPENING: f32 = 0.13;
const CLOSING: f32 = 0.09;
/// Lo que recorre al aparecer, en puntos.
const TRAVEL: f32 = 8.0;
/// Lo que se espera con el ratón parado para abrir o cerrar un submenú: da tiempo a
/// llegar hasta él en diagonal, pasando por encima de otros elementos.
const LINGER: u32 = 160;
/// Ventanas de un programa que caben en su menú.
const MAX_WINDOWS: usize = 12;

type Items = Vec<Item<Act>>;

/// Qué hace un elemento.
#[derive(Clone)]
pub(super) enum Act {
    Run(Command),
    Open(How, String),
    /// Otra ventana de un programa que ya tiene alguna.
    Another(String),
    /// El programa de Windows que tiene uno de Tessera en su lugar.
    Original(String),
    /// Combinación de teclas de las que entiende Windows.
    Press(&'static [VIRTUAL_KEY]),
    Front(isize),
    Minimize(Vec<isize>),
    Close(Vec<isize>),
    /// Termina el proceso sin preguntarle.
    Kill(Vec<isize>),
    Send(isize, u8),
    Float(isize, bool),
    Layout(u8, Layout),
    Pin(String),
    /// Enciende los «Efectos de transparencia» de Windows.
    SeeThrough,
    Copy(String),
    /// Algo de un programa del inicio.
    Home(String, Tweak),
    /// Cambia la configuración.
    Set(Vec<(Place, String)>),
    Accent(&'static str),
    Autostart(bool),
    /// Instala, actualiza o quita el ayudante de administrador.
    Helper(&'static str),
    /// Pone o quita el reemplazo de las herramientas de Windows.
    Tools(bool),
    /// Algo del centro de control o de los avisos.
    Dial(Do),
    /// Salir sin dejar nada en Windows.
    Leave,
}

/// Cambios en el inicio.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tweak {
    Open,
    Pin(bool),
    First,
    Bar,
    Group(Group),
}

impl Act {
    /// Se puede querer probar varias veces seguidas: el menú sigue abierto.
    fn stays(&self) -> bool {
        match self {
            Act::Set(_) | Act::Accent(_) | Act::Layout(..) | Act::Autostart(_) | Act::SeeThrough => true,
            Act::Run(c) | Act::Dial(Do::Run(c)) => {
                matches!(c, Command::DarkMode | Command::TogglePause | Command::Mute)
            }
            // Cambiar de pantallas puede llevarse por delante la del menú.
            Act::Dial(Do::Ask(a)) => !matches!(a, Ask::Project(_)),
            Act::Dial(Do::Tiles(_)) => true,
            _ => false,
        }
    }
}

/// De qué es un menú. Se guarda para rehacerlo cuando cambia algo.
#[derive(Clone, PartialEq)]
pub(super) enum About {
    Bar,
    /// Un programa de la barra, por su identificador.
    App(String),
    Space(u8),
    /// Una ventana de la vista general.
    Window(isize),
    /// Lo del botón de inicio, como Win+X.
    Windows,
    /// Reloj y volumen.
    Status,
    Icons,
    Widget(usize),
    Tessera,
    /// Un programa del inicio.
    Installed(String),
    /// Un archivo o una carpeta del inicio.
    File(String),
    /// Algo del centro de control o de los avisos.
    Dial(Dial),
}

#[derive(Clone, Copy)]
pub(super) enum At {
    /// Centrado junto a algo de la barra.
    Bar(Rect),
    /// Debajo de algo de un panel, o encima si no cabe.
    Near(Rect),
    Point(i32, i32),
}

struct Level {
    surface: Surface,
    items: Items,
    selected: Option<usize>,
    /// De qué elemento del anterior salió.
    from: usize,
    since: f64,
    settled: bool,
    /// Hacia dónde se mueve al aparecer.
    slide: f32,
}

pub(super) struct Menu {
    about: About,
    renderer: Renderer,
    levels: Vec<Level>,
    /// Cuándo empezó a irse.
    closing: Option<f64>,
    /// Ventana que tenía el teclado.
    back: isize,
    /// El último en el que estuvo el puntero.
    over: usize,
    /// Dónde está el puntero.
    pointer: (i32, i32),
}

impl Menu {
    fn root(&self) -> isize {
        self.levels.first().map_or(0, |l| id(l.surface.hwnd))
    }
    /// En el que se mueve el teclado: el más hondo con algo elegido.
    fn current(&self) -> usize {
        self.levels.iter().rposition(|l| l.selected.is_some()).unwrap_or(0)
    }
    pub(super) fn surfaces(&self) -> impl Iterator<Item = &Surface> {
        self.levels.iter().map(|l| &l.surface)
    }
    pub(super) fn level(&self, h: HWND) -> Option<usize> {
        self.levels.iter().position(|l| l.surface.hwnd == h)
    }
}

const TOP_BAR: Place = Place { section: "bar", nth: 0, key: "position" };
const AUTOHIDE: Place = Place { section: "bar", nth: 0, key: "autohide" };
const BAR_SCALE: Place = Place { section: "bar", nth: 0, key: "scale" };
const COLORS: Place = Place { section: "theme", nth: 0, key: "colors" };

pub(super) fn one(section: &'static str, key: &'static str) -> Place {
    Place { section, nth: 0, key }
}

/// Un ajuste que está puesto o no.
fn flag(icon: &'static str, text: &str, on: bool, at: Place) -> Item<Act> {
    Item::switch(icon, text, on, Act::Set(vec![(at, (!on).to_string())]))
}

fn open(icon: &'static str, text: &str, target: impl Into<String>) -> Item<Act> {
    Item::new(icon, text, Act::Open(How::Normal, target.into()))
}

pub(super) fn tool(name: &str) -> String {
    win::windows_dir().join("System32").join(name).display().to_string()
}

/// Colores de acento que se ofrecen, con sus nombres.
const ACCENTS: [(&str, &str, &str); 9] = [
    ("#7AA2F7", "Azul", "Blue"),
    ("#7DCFFF", "Celeste", "Sky"),
    ("#73DACA", "Turquesa", "Teal"),
    ("#9ECE6A", "Verde", "Green"),
    ("#E0AF68", "Dorado", "Gold"),
    ("#FF9E64", "Naranja", "Orange"),
    ("#F7768E", "Coral", "Coral"),
    ("#F5A9D0", "Rosa", "Pink"),
    ("#BB9AF7", "Lila", "Lilac"),
];

// ------------------------------------------------------------ qué se puede hacer

impl App {
    fn tr(&self) -> impl Fn(&'static str, &'static str) -> &'static str + Copy + use<> {
        let es = self.settings.spanish;
        move |a, b| if es { a } else { b }
    }

    fn items(&self, about: &About) -> Items {
        menu::tidy(match about {
            About::Bar => self.about_bar(),
            About::App(key) => self.about_app(key),
            About::Space(n) => self.about_space(*n),
            About::Window(h) => self.about_window(*h),
            About::Windows => self.about_windows(),
            About::Status => self.about_status(),
            About::Icons => self.about_icons(),
            About::Widget(i) => self.about_widget(*i),
            About::Tessera => self.about_tessera(true),
            About::Installed(id) => self.about_installed(id),
            About::File(path) => self.about_file(path),
            About::Dial(d) => self.about_dial(*d),
        })
    }

    fn key(&self, c: Command) -> String {
        self.settings.shortcut(&c)
    }

    /// Lo que más se busca con el clic derecho en la barra de Windows.
    fn tools(&self) -> Items {
        let tr = self.tr();
        let mut v = vec![
            open("tasks", tr("Administrador de tareas", "Task Manager"), tool("Taskmgr.exe"))
                .keys(tr("Ctrl+Mayús+Esc", "Ctrl+Shift+Esc")),
            open("settings", tr("Configuración de Windows", "Windows settings"), "ms-settings:").keys("Win+I"),
            open(
                "folder",
                tr("Explorador de archivos", "File Explorer"),
                win::windows_dir().join("explorer.exe").display().to_string(),
            )
            .keys("Win+E"),
            open("terminal", "Terminal", self.terminal()),
        ];
        if let Some(path) = programs::DISK.path() {
            v.push(open("disk", tr(programs::DISK.name.0, programs::DISK.name.1), path.display().to_string()));
        }
        v
    }

    /// Con qué se abre la Terminal, o PowerShell si no está instalada.
    fn terminal(&self) -> String {
        const TERMINAL: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App";
        match self.index.by_id(TERMINAL) {
            Some(_) => programs::address(TERMINAL),
            None => tool(r"WindowsPowerShell\v1.0\powershell.exe"),
        }
    }

    fn about_bar(&self) -> Items {
        let tr = self.tr();
        let mut v = self.tools();
        v.extend([
            Item::line(),
            self.overview_item(),
            Item::new("desktop", tr("Mostrar el escritorio", "Show the desktop"), Act::Press(&[VK_LWIN, VK_D]))
                .keys("Win+D"),
            open("camera", tr("Capturar la pantalla", "Take a screenshot"), "ms-screenclip:")
                .keys(tr("Win+Mayús+S", "Win+Shift+S")),
            Item::line(),
            Item::more("layout", tr("Mosaico", "Tiling"), self.tiling()),
            Item::more("brush", tr("Personalizar", "Customize"), self.customize()),
            self.keys_item(),
            Item::more("start", "Tessera", self.about_tessera(false)),
        ]);
        v
    }

    fn keys_item(&self) -> Item<Act> {
        let sheet = Command::Panel(Panel::Keys);
        let keys = self.key(sheet.clone());
        Item::new("keyboard", self.tr()("Atajos de teclado", "Keyboard shortcuts"), Act::Run(sheet)).keys(keys)
    }

    fn overview_item(&self) -> Item<Act> {
        let text = self.tr()("Ver todas las ventanas", "Show all windows");
        Item::new("overview", text, Act::Run(Command::Overview)).keys(self.key(Command::Overview))
    }

    fn layouts(&self, n: u8) -> Items {
        let tr = self.tr();
        let now = self.wm.ws(n).layout;
        let name = |l| match l {
            Layout::Dwindle => tr("Espiral", "Spiral"),
            Layout::Master => tr("Una principal y las demás al lado", "Main window and stack"),
            Layout::Columns => tr("Columnas", "Columns"),
            Layout::Rows => tr("Filas", "Rows"),
            Layout::Grid => tr("Cuadrícula", "Grid"),
            Layout::Monocle => tr("Una a la vez", "One at a time"),
        };
        Layout::ALL.into_iter().map(|l| Item::switch("", name(l), l == now, Act::Layout(n, l))).collect()
    }

    fn tiling(&self) -> Items {
        let tr = self.tr();
        let on = !self.activity.paused && self.settings.tuning.tiling;
        let pause = Item::switch(
            "layout",
            tr("Colocar las ventanas solas", "Tile windows automatically"),
            on,
            Act::Run(Command::TogglePause),
        );
        let gap = self.settings.tuning.gap_inner;
        let gaps = [
            (0, tr("Ninguno", "None")),
            (4, tr("Pequeño", "Small")),
            (8, tr("Normal", "Normal")),
            (16, tr("Amplio", "Wide")),
            (28, tr("Muy amplio", "Very wide")),
        ];
        let gaps = gaps.map(|(n, text)| {
            let set = |key| (one("tiling", key), n.to_string());
            Item::switch("", text, n == gap, Act::Set(vec![set("gap_inner"), set("gap_outer")]))
        });
        let mut v = vec![pause.keys(self.key(Command::TogglePause)).only_if(self.settings.tuning.tiling), Item::line()];
        v.extend(self.layouts(self.wm.active()));
        v.extend([
            Item::line(),
            Item::new("", tr("Igualar los tamaños", "Even out sizes"), Act::Run(Command::Balance))
                .keys(self.key(Command::Balance)),
            Item::more("", tr("Espacio entre ventanas", "Space between windows"), gaps.into()),
        ]);
        v
    }

    fn customize(&self) -> Items {
        let tr = self.tr();
        let s = &self.settings;
        let accents = ACCENTS.map(|(color, a, b)| {
            let c = Color::parse(color).unwrap_or_default();
            Item::switch("", tr(a, b), c == s.look.accent, Act::Accent(color)).swatch(c)
        });
        let widgets = s.widget_names.iter().enumerate();
        let widgets: Items =
            widgets.map(|(nth, (name, on))| flag("", name, *on, Place { nth, ..one("widget", "enabled") })).collect();
        let mut v = vec![flag("", tr("Vidrio", "Glass"), s.glass.enabled, one("glass", "enabled"))];
        if self.glazier.glass.is_some() {
            let g = s.glass;
            let style = |text: &str, kind, value: &str| {
                let act = Act::Set(vec![(one("glass", "style"), format!("\"{value}\""))]);
                Item::switch("", text, g.style == kind, act)
            };
            let cover = |text: &str, bar: f32, panels: f32| {
                let values = vec![(one("glass", "bar"), bar.to_string()), (one("glass", "panels"), panels.to_string())];
                Item::switch("", text, (g.bar, g.panels) == (bar, panels), Act::Set(values))
            };
            let looks = vec![
                style(tr("Líquido", "Liquid"), GlassStyle::Liquid, "liquid"),
                style(tr("Esmerilado", "Frosted"), GlassStyle::Frosted, "frosted"),
                Item::line(),
                cover(tr("Más transparente", "Clearer"), 0.12, 0.2),
                cover(tr("Equilibrado", "Balanced"), 0.3, 0.4),
                cover(tr("Con más color", "More tinted"), 0.5, 0.6),
            ];
            v.push(Item::more("", tr("Aspecto del vidrio", "Glass look"), looks));
        }
        // Pedido y sin verse: lo que falta, con el sitio de Windows donde se cambia.
        if s.glass.enabled && self.glazier.glass.is_none() {
            v.push(match self.no_glass() {
                Some(NoGlass::Opaque) => Item::new(
                    "",
                    tr("Activar la transparencia de Windows", "Turn on transparency in Windows"),
                    Act::SeeThrough,
                ),
                Some(NoGlass::Saver) => open(
                    "",
                    tr("Lo apaga el ahorro de energía", "Turned off by energy saver"),
                    "ms-settings:powersleep",
                ),
                _ => {
                    let text = tr("La tarjeta gráfica no puede ahora", "The graphics card can't do it now");
                    Item::new("", text, Act::SeeThrough).only_if(false)
                }
            });
        }
        v.extend([
            flag("", tr("Animaciones", "Animations"), s.animations.enabled, one("animations", "enabled")),
            Item::switch("", tr("Modo oscuro", "Dark mode"), tweaks::is_dark(), Act::Run(Command::DarkMode)),
            flag(
                "",
                tr("Marco en la ventana activa", "Frame on the active window"),
                s.borders.enabled,
                one("borders", "enabled"),
            ),
            Item::more("", tr("Color", "Color"), accents.into()),
            Item::line(),
        ]);
        if let Some(b) = s.bars.first() {
            let top = b.edge == Edge::Top;
            let to = if top { "\"bottom\"" } else { "\"top\"" };
            let sizes = [
                (0.85, tr("Pequeña", "Small")),
                (1.0, tr("Normal", "Normal")),
                (1.15, tr("Grande", "Large")),
                (1.3, tr("Muy grande", "Very large")),
            ];
            let sizes = sizes
                .map(|(n, text)| Item::switch("", text, n == b.scale, Act::Set(vec![(BAR_SCALE, format!("{n:?}"))])));
            v.push(Item::more("", tr("Tamaño de la barra", "Bar size"), sizes.into()));
            v.push(flag(
                "",
                tr("Ocultar la barra automáticamente", "Automatically hide the bar"),
                b.autohide,
                AUTOHIDE,
            ));
            v.push(Item::switch("", tr("Barra arriba", "Bar at the top"), top, Act::Set(vec![(TOP_BAR, to.into())])));
        }
        if !widgets.is_empty() {
            v.push(Item::more("", "Widgets", widgets));
        }
        v.push(flag("", tr("Archivos en el inicio", "Files in Start"), s.launcher.files, one("launcher", "files")));
        let tools = self.own_tools();
        if !tools.is_empty() {
            v.push(Item::more("", tr("Herramientas de Tessera", "Tessera's own tools"), tools));
        }
        v.extend([
            Item::line(),
            open("", tr("Fondo de pantalla", "Wallpaper"), "ms-settings:personalization-background"),
            open("", tr("Editar la configuración", "Edit the configuration"), paths::config().display().to_string()),
        ]);
        v
    }

    /// Lo del icono de Tessera. `full` si no hay otro menú que ya tenga lo demás.
    fn about_tessera(&self, full: bool) -> Items {
        let tr = self.tr();
        let auto = autostart::enabled();
        let mut v = vec![Item::title(concat!("Tessera ", env!("CARGO_PKG_VERSION")))];
        if full {
            v.extend([
                Item::more("layout", tr("Mosaico", "Tiling"), self.tiling()),
                Item::more("brush", tr("Personalizar", "Customize"), self.customize()),
                self.keys_item(),
                Item::line(),
            ]);
        }
        let admin = helper::installed();
        v.extend([
            Item::switch("start", tr("Iniciar con Windows", "Start with Windows"), auto, Act::Autostart(!auto)),
            Item::switch(
                "shield",
                tr("Colocar también los programas de administrador", "Tile administrator apps too"),
                admin,
                Act::Helper(if admin { helper::REMOVE } else { helper::INSTALL }),
            ),
        ]);
        if helper::outdated() {
            let text = tr("Actualizar el ayudante de administrador", "Update the administrator helper");
            v.push(Item::new("shield", text, Act::Helper(helper::INSTALL)));
        }
        let tools = replace::state();
        let on = tools != State::Off;
        let text = tr("Ocupar el lugar de las herramientas de Windows", "Take the place of Windows' own tools");
        v.push(Item::switch("shield", text, on, Act::Tools(!on)));
        match tools {
            State::Old => {
                let text = tr(
                    "Actualizar el reemplazo de las herramientas de Windows",
                    "Update the replacement of Windows' own tools",
                );
                v.push(Item::new("shield", text, Act::Tools(true)));
            }
            State::Broken => {
                let text = tr("Dejar las herramientas de Windows como estaban", "Put Windows' own tools back");
                v.push(Item::new("undo", text, Act::Tools(false)));
            }
            _ => {}
        }
        v.extend([
            Item::line(),
            open(
                "edit",
                tr("Editar la configuración", "Edit the configuration"),
                paths::config().display().to_string(),
            ),
            Item::new("refresh", tr("Recargar", "Reload"), Act::Run(Command::Reload)).keys(self.key(Command::Reload)),
            Item::line(),
            Item::new("exit", tr("Salir de Tessera", "Quit Tessera"), Act::Run(Command::Quit)),
            Item::new("undo", tr("Salir y dejar Windows como estaba", "Quit and leave Windows as it was"), Act::Leave)
                .danger(),
        ]);
        v
    }

    /// Cuáles se usan en lugar de las de Windows, y con cuáles se abren los archivos.
    fn own_tools(&self) -> Items {
        let (tr, tools) = (self.tr(), &self.settings.tools);
        let there = programs::HERE.iter().filter(|o| o.path().is_some());
        let mut v: Items =
            there.map(|o| flag("", tr(o.name.0, o.name.1), (o.enabled)(tools), one("tools", o.setting))).collect();
        if openers::PHOTOS.path().is_some() {
            v.push(flag("", tr("Visor de fotos", "Photo viewer"), tools.photos, one("tools", "photos")));
        }
        let with = [
            (openers::PHOTOS, "Con qué se abren las fotos", "What opens your photos"),
            (openers::NOTES, "Con qué se abren los textos", "What opens your text files"),
        ];
        let mut with: Items = with
            .into_iter()
            .filter(|(o, ..)| o.path().is_some() && (o.enabled)(tools))
            .map(|(o, es, en)| open("", tr(es, en), o.screen()))
            .collect();
        if !with.is_empty() {
            v.push(Item::line());
            v.append(&mut with);
        }
        v
    }

    fn about_app(&self, key: &str) -> Items {
        let tr = self.tr();
        let Some(a) = self.apps.iter().find(|a| a.key == key) else { return vec![] };
        let mut v = vec![Item::title(a.name.clone())];
        if a.windows.len() > 1 {
            for h in a.windows.iter().take(MAX_WINDOWS) {
                v.push(Item::switch("window", win::title(win::hwnd(*h)), *h == self.foreground, Act::Front(*h)));
            }
            v.push(Item::line());
        }
        let first = a.windows.first().copied();
        v.push(match first {
            Some(_) => Item::new("new", tr("Nueva ventana", "New window"), Act::Another(a.launch.clone())),
            None => open("window", tr("Abrir", "Open"), a.launch.clone()),
        });
        v.extend(self.original_item(&a.launch));
        let path = self.program_path(key);
        if path.to_lowercase().ends_with(".exe") {
            v.push(Item::new(
                "shield",
                tr("Abrir como administrador", "Run as administrator"),
                Act::Open(How::Admin, a.launch.clone()),
            ));
        }
        if !path.is_empty() {
            v.push(Item::new("folder", tr("Abrir su ubicación", "Open file location"), Act::Open(How::Folder, path)));
        }
        v.push(Item::line());
        v.push(self.pin_item(&a.key));
        let Some(first) = first else { return v };
        v.extend(self.whereabouts(first));
        v.push(Item::line());
        let all = a.windows.clone();
        let down = |h: &isize| unsafe { IsIconic(win::hwnd(*h)) }.as_bool();
        if !all.iter().all(down) {
            v.push(Item::new("minimize", tr("Minimizar", "Minimize"), Act::Minimize(all.clone())));
        }
        let close = match all.len() {
            1 => tr("Cerrar la ventana", "Close window").to_string(),
            n => format!("{} {n} {}", tr("Cerrar las", "Close all"), tr("ventanas", "windows")),
        };
        v.push(Item::new("close", close, Act::Close(all.clone())));
        // Terminar el Explorador se llevaría por delante el escritorio.
        if all.iter().any(|h| win::app_pid(win::hwnd(*h)).is_some()) {
            v.push(Item::new("stop", tr("Finalizar tarea", "End task"), Act::Kill(all)).danger());
        }
        v
    }

    /// Para abrir el de Windows de verdad donde hay uno de Tessera en su lugar.
    fn original_item(&self, target: &str) -> Option<Item<Act>> {
        let (_, original) = self.stand_in(target)?;
        let text = self.tr()("Abrir la versión de Windows", "Open the Windows version");
        Some(Item::new("start", text, Act::Original(original.into())))
    }

    /// Dónde puede ir una ventana de las que se colocan.
    fn whereabouts(&self, h: isize) -> Items {
        let tr = self.tr();
        let Some(now) = self.wm.workspace_of(h) else { return vec![] };
        let to = (1..=WORKSPACES).map(|n| {
            let count = self.wm.ws(n).all().count();
            let text = match count {
                0 => format!("{} {n}", tr("Escritorio", "Desktop")),
                1 => format!("{} {n} · 1 {}", tr("Escritorio", "Desktop"), tr("ventana", "window")),
                _ => format!("{} {n} · {count} {}", tr("Escritorio", "Desktop"), tr("ventanas", "windows")),
            };
            Item::switch("", text, n == now, Act::Send(h, n))
        });
        let floats = self.wm.is_floating(h);
        let float = tr("Fuera del mosaico", "Float above the tiles");
        vec![
            Item::more("move", tr("Mover a otro escritorio", "Move to desktop"), to.collect()),
            Item::switch("float", float, floats, Act::Float(h, !floats)),
        ]
    }

    fn about_window(&self, h: isize) -> Items {
        let tr = self.tr();
        let mut v = vec![
            Item::title(win::title(win::hwnd(h))),
            Item::new("window", tr("Ir a esta ventana", "Go to this window"), Act::Front(h)),
            Item::line(),
        ];
        v.extend(self.whereabouts(h));
        v.extend([
            Item::line(),
            Item::new("minimize", tr("Minimizar", "Minimize"), Act::Minimize(vec![h])),
            Item::new("close", tr("Cerrar la ventana", "Close window"), Act::Close(vec![h])),
        ]);
        v
    }

    fn pin_item(&self, key: &str) -> Item<Act> {
        let tr = self.tr();
        let (icon, text) = if self.pins.iter().flatten().any(|p| p.eq_ignore_ascii_case(key)) {
            ("unpin", tr("Desanclar de la barra", "Unpin from the bar"))
        } else {
            ("pin", tr("Anclar a la barra", "Pin to the bar"))
        };
        Item::new(icon, text, Act::Pin(key.into()))
    }

    fn about_space(&self, n: u8) -> Items {
        let tr = self.tr();
        let (ws, fg) = (self.wm.ws(n), self.foreground);
        let bring = self.wm.workspace_of(fg).is_some_and(|w| w != n);
        vec![
            Item::title(format!("{} {n}", tr("Escritorio", "Desktop"))),
            Item::new("desktop", tr("Ir a este escritorio", "Go to this desktop"), Act::Run(Command::Workspace(n)))
                .keys(self.key(Command::Workspace(n)))
                .only_if(n != self.wm.active()),
            Item::new("move", tr("Traer la ventana activa", "Bring the active window"), Act::Send(fg, n))
                .keys(self.key(Command::Send(n)))
                .only_if(bring),
            self.overview_item().only_if(n == self.wm.active() && self.overview.is_none()),
            Item::more("layout", tr("Disposición", "Layout"), self.layouts(n)),
            Item::line(),
            Item::new("close", tr("Cerrar sus ventanas", "Close its windows"), Act::Close(ws.all().collect()))
                .danger()
                .only_if(!ws.is_empty()),
        ]
    }

    /// Lo mismo que Win+X en Windows, agrupado.
    fn about_windows(&self) -> Items {
        let tr = self.tr();
        let console = [
            ("devices", tr("Administrador de dispositivos", "Device Manager"), "devmgmt.msc"),
            ("disk", tr("Administración de discos", "Disk Management"), "diskmgmt.msc"),
            ("desktop", tr("Administración de equipos", "Computer Management"), "compmgmt.msc"),
            ("report", tr("Visor de eventos", "Event Viewer"), "eventvwr.msc"),
            ("settings", tr("Servicios", "Services"), "services.msc"),
        ];
        let power = [
            ("lock", tr("Bloquear", "Lock"), Power::Lock),
            ("sleep", tr("Suspender", "Sleep"), Power::Sleep),
            ("signout", tr("Cerrar sesión", "Sign out"), Power::SignOut),
            ("restart", tr("Reiniciar", "Restart"), Power::Restart),
            ("power", tr("Apagar", "Shut down"), Power::ShutDown),
        ];
        let mut v = vec![
            open("list", tr("Aplicaciones instaladas", "Installed apps"), "ms-settings:appsfeatures"),
            open("info", tr("Sistema", "System"), "ms-settings:about"),
            open("network", tr("Conexiones de red", "Network connections"), "ms-settings:network-status"),
            open("power", tr("Energía y suspensión", "Power and sleep"), "ms-settings:powersleep"),
            Item::more(
                "tasks",
                tr("Herramientas de Windows", "Windows tools"),
                console.map(|(icon, text, name)| open(icon, text, tool(name))).into(),
            ),
            Item::line(),
        ];
        v.extend(self.tools());
        v.extend([
            Item::new(
                "shield",
                tr("Terminal (administrador)", "Terminal (administrator)"),
                Act::Open(How::Admin, self.terminal()),
            ),
            Item::line(),
            Item::new("search", tr("Buscar", "Search"), Act::Run(Command::Panel(Panel::Launcher))),
            // El cuadro «Ejecutar» de siempre, por su identificador.
            open("run", tr("Ejecutar", "Run"), "shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}").keys("Win+R"),
            Item::line(),
            Item::more(
                "power",
                tr("Apagar o cerrar sesión", "Shut down or sign out"),
                power.map(|(icon, text, p)| Item::new(icon, text, Act::Run(Command::Power(p)))).into(),
            ),
        ]);
        v
    }

    fn sound(&self) -> Items {
        let tr = self.tr();
        let muted = self.data.snap.volume.is_some_and(|v| v < 0.0);
        vec![
            Item::switch("mute", tr("Silenciar", "Mute"), muted, Act::Run(Command::Mute))
                .only_if(self.data.snap.volume.is_some()),
            open("mixer", tr("Mezclador de volumen", "Volume mixer"), "ms-settings:apps-volume"),
            open("volume", tr("Configuración de sonido", "Sound settings"), "ms-settings:sound"),
        ]
    }

    fn about_status(&self) -> Items {
        let tr = self.tr();
        let mut v = self.sound();
        v.extend([
            Item::line(),
            open("bell", tr("Notificaciones", "Notifications"), "ms-settings:notifications"),
            open("network", tr("Red e internet", "Network and internet"), "ms-settings:network-status"),
            open("clock", tr("Fecha y hora", "Date and time"), "ms-settings:dateandtime"),
            Item::line(),
            Item::new("lock", tr("Bloquear", "Lock"), Act::Run(Command::Power(Power::Lock))).keys("Win+L"),
            Item::new("sleep", tr("Suspender", "Sleep"), Act::Run(Command::Power(Power::Sleep))),
        ]);
        v
    }

    fn about_icons(&self) -> Items {
        let tr = self.tr();
        vec![
            Item::new("up", tr("Ver los iconos ocultos", "Show hidden icons"), Act::Run(Command::Panel(Panel::Tray))),
            Item::new(
                "taskbar",
                tr("Enseñar la barra de Windows", "Show the Windows taskbar"),
                Act::Run(Command::PeekTaskbar),
            )
            .only_if(self.settings.taskbar.hide),
            open("settings", tr("Elegir qué iconos salen", "Choose which icons appear"), "ms-settings:taskbar"),
        ]
    }

    fn about_widget(&self, i: usize) -> Items {
        let tr = self.tr();
        let Some(w) = self.settings.widgets.get(i) else { return vec![] };
        // En la configuración también cuentan los apagados.
        let on = self.settings.widget_names.iter().enumerate().filter(|(_, (_, on))| *on);
        let Some(nth) = on.map(|(n, _)| n).nth(i) else { return vec![] };
        vec![
            Item::title(w.name.clone()),
            Item::new(
                "hide",
                tr("Quitar este widget", "Remove this widget"),
                Act::Set(vec![(Place { nth, ..one("widget", "enabled") }, "false".into())]),
            ),
            Item::more("brush", tr("Personalizar", "Customize"), self.customize()),
        ]
    }

    fn about_installed(&self, id: &str) -> Items {
        let tr = self.tr();
        let Some(app) = self.index.by_id(id).map(|i| &self.index.apps[i]) else { return vec![] };
        let Some((group, pinned)) = self.home_place(id) else { return vec![] };
        let home = |icon, text, what| Item::new(icon, text, Act::Home(app.id.clone(), what));
        let mut v = vec![Item::title(app.name.clone()), home("window", tr("Abrir", "Open"), Tweak::Open)];
        let address = programs::address(&app.id);
        v.extend(self.original_item(&address));
        if app.target.to_lowercase().ends_with(".exe") {
            v.push(Item::new(
                "shield",
                tr("Abrir como administrador", "Run as administrator"),
                Act::Open(How::Admin, address),
            ));
        }
        let path = self.program_path(id);
        if !path.is_empty() {
            v.push(Item::new("folder", tr("Abrir su ubicación", "Open file location"), Act::Open(How::Folder, path)));
        }
        v.push(Item::line());
        v.push(match pinned {
            Some(_) => home("unpin", tr("Quitar de fijados", "Unpin from start"), Tweak::Pin(false)),
            None => home("pin", tr("Fijar en el inicio", "Pin to start"), Tweak::Pin(true)),
        });
        if pinned.is_some_and(|i| i > 0) {
            v.push(home("first", tr("Poner el primero", "Move to front"), Tweak::First));
        }
        v.push(Item { does: Does::Act(Act::Home(app.id.clone(), Tweak::Bar)), ..self.pin_item(&app.id) });
        let groups = Group::ALL.into_iter().map(|g| {
            Item::switch("", g.title(self.settings.spanish), g == group, Act::Home(app.id.clone(), Tweak::Group(g)))
        });
        v.push(Item::more("move", tr("Mover al grupo", "Move to group"), groups.collect()));
        // Los de Tessera no se desinstalan por separado.
        if programs::Extra::by_id(id).is_none() {
            v.push(Item::line());
            v.push(open("delete", tr("Desinstalar", "Uninstall"), "ms-settings:appsfeatures"));
        }
        v
    }

    fn about_file(&self, path: &str) -> Items {
        let tr = self.tr();
        let name = path.rsplit('\\').next().unwrap_or(path);
        vec![
            Item::title(name),
            open("window", tr("Abrir", "Open"), path),
            Item::new("folder", tr("Abrir su ubicación", "Open file location"), Act::Open(How::Folder, path.into())),
            Item::new("copy", tr("Copiar la ruta", "Copy as path"), Act::Copy(path.into())),
        ]
    }

    fn about_dial(&self, d: Dial) -> Items {
        let Some(View::Dials(open)) = self.panel.as_ref().map(|p| &p.view) else { return vec![] };
        let own = menu::map(open.menu(d, self.now()), &mut Act::Dial);
        match d {
            // Cómo se colocan las ventanas es cosa de aquí.
            Dial::Tile(Tile::Tiling) => self.tiling().into_iter().chain(own).collect(),
            Dial::More(Tile::Tiling) => self.tiling(),
            _ => own,
        }
    }

    /// El ejecutable de un programa, si se conoce y se puede enseñar su carpeta.
    fn program_path(&self, key: &str) -> String {
        let known = self.index.by_id(key).map(|i| self.index.apps[i].target.clone()).filter(|t| !t.is_empty());
        let window = || {
            let a = self.apps.iter().find(|a| a.key.eq_ignore_ascii_case(key))?;
            a.windows.iter().find_map(|h| self.owners.get(h)).map(|o| o.path.clone())
        };
        let path =
            known.or_else(window).unwrap_or_else(|| if key.contains(r":\") { key.into() } else { String::new() });
        // Windows no deja entrar en las carpetas de las aplicaciones de la Tienda.
        let closed = [r"\windowsapps\", r"\systemapps\", r"\applicationframehost.exe"];
        let low = path.to_lowercase();
        if closed.iter().any(|c| low.contains(c)) { String::new() } else { path }
    }

    // ------------------------------------------------------------------- hacerlo

    fn act(&mut self, a: Act) {
        if matches!(a, Act::Open(..) | Act::Another(_) | Act::Original(_)) {
            self.close_panel(false);
        }
        match a {
            Act::Run(c) => self.run_command(&c),
            Act::Open(how, target) => self.report(self.open(how, &target)),
            Act::Another(target) => self.report(self.open_another(&target)),
            Act::Original(target) => self.report(programs::open_windows(&target)),
            Act::Press(keys) => input::press(keys),
            Act::Front(h) => self.activate(h),
            Act::Minimize(all) => all.into_iter().for_each(|h| self.show_window(h, SW_MINIMIZE)),
            Act::Close(all) => {
                for h in all {
                    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            Act::Kill(all) => {
                let mut pids: Vec<u32> = all.into_iter().filter_map(|h| win::app_pid(win::hwnd(h))).collect();
                pids.sort_unstable();
                pids.dedup();
                for pid in pids {
                    self.report(programs::kill(pid));
                }
            }
            Act::Send(h, n) => {
                // En la vista general, el teclado sigue siendo suyo.
                let active = h == self.foreground && self.overview_on().is_none();
                self.wm.send(h, n);
                if active {
                    let next = self.wm.focused();
                    self.focus(next);
                }
                self.arrange(true);
            }
            Act::Float(h, on) => {
                if self.overview_on().is_none() {
                    self.activate(h);
                }
                self.wm.float(h, on);
                self.arrange(true);
            }
            Act::Layout(n, l) => {
                self.wm.set_layout(n, l);
                self.retile_tries = 0;
                self.arrange(true);
            }
            Act::Pin(key) => self.toggle_pin(&key),
            Act::SeeThrough => self.report(tweaks::set_transparent(true)),
            Act::Copy(text) => {
                clipboard::copy(self.main, &text);
            }
            Act::Home(id, what) => self.tweak_home(&id, what),
            Act::Set(all) => self.configure(|text| {
                all.iter().try_fold(text.to_string(), |text, (at, value)| edit::set(&text, *at, value))
            }),
            Act::Accent(color) => {
                let name = self.settings.accent_name;
                self.configure(|text| edit::set_inside(text, COLORS, name, &format!("\"{color}\"")));
            }
            Act::Autostart(on) => self.report(autostart::set(on)),
            Act::Helper(what) => self.change_helper(what),
            Act::Tools(on) => self.change_tools(on),
            Act::Dial(d) => self.choose_dial(d),
            Act::Leave => (self.quit, self.traceless) = (true, true),
        }
    }

    /// Cambia el archivo de configuración, solo si el resultado vale, y lo aplica.
    pub(super) fn configure(&mut self, change: impl FnOnce(&str) -> Option<String>) {
        let file = paths::config();
        let done = paths::read_config(&file).and_then(|text| {
            let new = change(&text).ok_or("no se encontró dónde cambiarlo en la configuración")?;
            Settings::parse(&new)?;
            paths::write_atomic(&file, new.as_bytes()).map_err(|e| e.to_string())
        });
        match done {
            Ok(()) => self.reload(false),
            Err(e) => self.report(Err(format!("no se pudo cambiar la configuración: {e}"))),
        }
    }

    // ----------------------------------------------------------------- enseñarlo

    /// Clic derecho en la barra o en un widget.
    pub(super) fn surface_menu(&mut self, h: HWND, x: i32, y: i32) {
        let Some(p) = self.placed.iter().find(|p| p.surface.hwnd == h) else { return };
        let on = p.surface.hit(x, y).map(|h| h.command.clone());
        let (cx, cy) = (p.surface.rect.x + x, p.surface.rect.y + y);
        if let What::Widget(i) = p.what {
            return self.open_menu(About::Widget(i), At::Point(cx, cy));
        }
        let near = on.as_ref().and_then(|c| p.surface.place_of(c)).unwrap_or(Rect::new(cx, cy, 0, 0));
        let about = match on {
            Some(Command::App(i)) => match self.apps.get(i) {
                Some(a) => About::App(a.key.clone()),
                None => return,
            },
            Some(Command::Workspace(n)) => About::Space(n),
            Some(Command::Panel(Panel::Launcher)) => About::Windows,
            Some(Command::Panel(Panel::Controls | Panel::Notices)) => About::Status,
            Some(Command::Panel(Panel::Tray)) => About::Icons,
            _ => About::Bar,
        };
        self.open_menu(about, At::Bar(near));
    }

    /// El de Win+X, sobre el botón de inicio de la pantalla que se está usando.
    pub(super) fn windows_menu(&mut self) {
        if self.menu.as_ref().is_some_and(|m| m.about == About::Windows && m.closing.is_none()) {
            return self.close_menu(true);
        }
        let here = self.screens.get(self.wm.focused_monitor).or(self.screens.first()).copied();
        let Some(screen) = here else { return };
        self.reveal(screen.id);
        let start = Command::Panel(Panel::Launcher);
        let bars = self.placed.iter().filter(|p| p.surface.monitor == screen.id && p.surface.visible);
        let button = bars.filter_map(|p| p.surface.place_of(&start)).next();
        let corner = Rect::new(screen.work.x, screen.work.bottom(), 0, 0);
        self.open_menu(About::Windows, At::Bar(button.unwrap_or(corner)));
    }

    /// El de algo de un panel, junto a ello.
    pub(super) fn dial_menu(&mut self, d: Dial, keyboard: bool) {
        let Some(p) = self.panel.as_ref().filter(|p| !p.closing) else { return };
        // El de la flecha de un botón va con el botón entero.
        let of = if let Dial::More(t) = d { Dial::Tile(t) } else { d };
        let near = p.surface.place_of(&Command::Dial(of)).unwrap_or(p.surface.rect);
        self.open_menu(About::Dial(d), At::Near(near));
        if keyboard && self.menu_on().is_some() && self.menu_dial() == Some(d) {
            let items = self.menu.as_ref().and_then(|m| m.levels.first()).map(|l| &l.items);
            self.select(0, items.and_then(|i| menu::step(i, None, 1)));
        }
    }

    /// De qué parte de un panel es el menú que hay, aunque se esté yendo.
    pub(super) fn menu_dial(&self) -> Option<Dial> {
        self.menu.as_ref().and_then(|m| if let About::Dial(d) = m.about { Some(d) } else { None })
    }

    /// Lo que enseña un panel ha cambiado, y eso es ahora aquello de lo que era el menú. Si ya no está, se
    /// cierra.
    pub(super) fn follow_menu(&mut self, to: Option<Dial>) {
        let Some(to) = to else { return self.close_menu(true) };
        let items = self.items(&About::Dial(to));
        let Some(m) = self.menu.as_mut().filter(|m| m.closing.is_none()) else { return };
        m.about = About::Dial(to);
        // Lo que se está mirando no cambia de sitio.
        if m.levels.first().is_some_and(|l| menu::alike(&l.items, &items)) {
            self.refresh_menu();
        }
    }

    pub(super) fn open_menu(&mut self, about: About, at: At) {
        if matches!(about, About::Status | About::Dial(_)) {
            self.refresh_volume();
        }
        let items = self.items(&about);
        if items.is_empty() {
            return;
        }
        self.drop_preview();
        self.recheck_foreground();
        let (px, py) = match at {
            At::Bar(r) | At::Near(r) => r.center(),
            At::Point(x, y) => (x, y),
        };
        let near = self.screens.iter().find(|s| s.full.contains(px, py)).or(self.screens.first());
        let Some(screen) = near.copied() else { return };
        // El menú que hubiera se va sin más: este ocupa su lugar.
        let back = self.menu.take().map(|m| m.back);
        let active = id(unsafe { GetForegroundWindow() });
        let panel = self.panel.as_ref().filter(|p| !p.closing).map(|p| id(p.surface.hwnd));
        let view = self.overview.as_ref().filter(|o| !o.closing()).map(|o| id(o.surface.hwnd));
        let own = panel.filter(|h| *h == active).or(view.filter(|h| *h == active));
        let back = own.or(back).unwrap_or(self.foreground);
        let (Ok(surface), Ok(renderer)) = (Surface::panel(screen.id, screen.scale, true), Renderer::new()) else {
            return;
        };
        let hwnd = id(surface.hwnd);
        let area = self.menu_area(&screen);
        let pointer = win::pointer();
        self.menu = Some(Menu { about, renderer, levels: vec![], closing: None, back, over: 0, pointer });
        self.push_level(surface, items, 0, |(w, h)| match at {
            At::Bar(r) => {
                let x = (r.x + (r.w - w) / 2).min(area.right() - w).max(area.x);
                let below = py < area.y + area.h / 2;
                let y = if below { area.y } else { area.bottom() - h };
                (Rect::new(x, y, w, h), if below { -TRAVEL } else { TRAVEL })
            }
            At::Near(r) => {
                let (rect, above) = menu::beside(r, (w, h), area, (4.0 * screen.scale).round() as i32);
                (rect, if above { TRAVEL } else { -TRAVEL })
            }
            At::Point(x, y) => {
                let x = if x + w > area.right() { x - w } else { x };
                let up = y + h > area.bottom();
                let y = if up { y - h } else { y };
                let y = y.min(area.bottom() - h).max(area.y);
                (Rect::new(x.max(area.x), y, w, h), if up { TRAVEL } else { -TRAVEL })
            }
        });
        self.focus(Some(hwnd));
    }

    /// Donde caben los menús, con aire alrededor.
    fn menu_area(&self, s: &Screen) -> Rect {
        self.panel_area(s).inset((8.0 * s.scale).round() as i32)
    }

    /// Añade un nivel, donde diga `place` según lo que ocupe.
    fn push_level(
        &mut self,
        mut surface: Surface,
        items: Items,
        from: usize,
        place: impl FnOnce((i32, i32)) -> (Rect, f32),
    ) {
        let now = self.now();
        surface.glass = self.glazier.glass.clone();
        surface.animated = false;
        surface.alpha = 0;
        let Some(m) = &mut self.menu else { return };
        let ((w, h), _) = menu::draw(&items, None, &self.look, &m.renderer);
        let px = |v: f32| (v * surface.scale).round() as i32;
        let (rect, slide) = place((px(w), px(h)));
        surface.rect = rect;
        m.levels.push(Level { surface, items, selected: None, from, since: now, settled: false, slide });
        let last = m.levels.len() - 1;
        self.draw_level(last);
        self.step_menu();
        if let Some(l) = self.menu.as_mut().and_then(|m| m.levels.last_mut()) {
            l.surface.show(true);
        }
    }

    fn draw_level(&mut self, i: usize) {
        let now = self.now();
        let Some(screen) = self.screens.iter().find(|s| Some(s.id) == self.menu_on()) else { return };
        let area = self.menu_area(screen);
        let Some(m) = &mut self.menu else { return };
        let Some(l) = m.levels.get_mut(i) else { return };
        let ((w, h), scene) = menu::draw(&l.items, l.selected, &self.look, &m.renderer);
        let px = |v: f32| (v * l.surface.scale).round() as i32;
        let old = l.surface.rect;
        // Si cambia de alto, sigue apoyado en el mismo lado. Desde él se puede agrandar la
        // barra, que entonces lo empuja.
        let y = if l.slide > 0.0 { old.bottom() - px(h) } else { old.y };
        let y = y.min(area.bottom() - px(h)).max(area.y);
        let rect = Rect::new(old.x, y, px(w), px(h));
        if let Err(e) = l.surface.present(&m.renderer, rect, scene, now) {
            crate::log::line(&format!("menú: {}", e.message()));
        }
    }

    pub(super) fn menu_moving(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.closing.is_some() || m.levels.iter().any(|l| !l.settled))
    }

    /// Un cuadro de los menús que aparecen o se van.
    pub(super) fn step_menu(&mut self) {
        let (now, animated) = (self.now(), self.pace() > 0.0);
        let Some(m) = &mut self.menu else { return };
        let part = |since: f64, long: f32| if animated { ((now - since) as f32 / long).clamp(0.0, 1.0) } else { 1.0 };
        let closing = m.closing.map(|since| part(since, CLOSING));
        for l in &mut m.levels {
            if closing.is_none() && l.settled {
                continue;
            }
            let t = part(l.since, OPENING);
            // Rápido al principio y suave al llegar.
            let seen = (1.0 - (1.0 - t).powi(3)) * (1.0 - closing.unwrap_or(0.0));
            l.settled = t >= 1.0;
            l.surface.alpha = (seen * 255.0) as u8;
            l.surface.offset = if closing.is_none() { ((1.0 - seen) * l.slide * l.surface.scale) as i32 } else { 0 };
            let _ = l.surface.place();
        }
        if closing.is_some_and(|t| t >= 1.0) {
            self.menu = None;
            surface::give_back();
        }
    }

    /// `back` devuelve el teclado a la ventana que lo tenía.
    pub(super) fn close_menu(&mut self, back: bool) {
        self.stop_timer(T_MENU);
        let now = self.now();
        let Some(m) = self.menu.as_mut().filter(|m| m.closing.is_none()) else { return };
        m.closing = Some(now);
        self.tuck_soon(PATIENCE);
        let Some(m) = &self.menu else { return };
        let (to, had) = (m.back, id(unsafe { GetForegroundWindow() }) == m.root());
        if back && had {
            self.focus((to != 0).then_some(to));
        }
    }

    /// Pantalla en la que hay un menú.
    pub(super) fn menu_on(&self) -> Option<isize> {
        let m = self.menu.as_ref().filter(|m| m.closing.is_none())?;
        m.levels.first().map(|l| l.surface.monitor)
    }

    /// La ventana activada es un menú que salió de la superficie `from`, que sigue abierta
    /// mientras tanto.
    pub(super) fn menu_over(&self, from: isize, activated: isize) -> bool {
        self.menu.as_ref().is_some_and(|m| m.closing.is_none() && m.root() == activated && m.back == from)
    }

    /// Lo que ofrece el menú puede haber cambiado.
    pub(super) fn refresh_menu(&mut self) {
        let Some(m) = self.menu.as_ref().filter(|m| m.closing.is_none()) else { return };
        let mut items = self.items(&m.about);
        let glass = self.glazier.glass.clone();
        let mut i = 0;
        while let Some(m) = &mut self.menu {
            let next = m.levels.get(i + 1).map(|l| l.from);
            let Some(l) = m.levels.get_mut(i) else { return };
            let inner = next.and_then(|n| match items.get(n).map(|x| &x.does) {
                Some(Does::More(v)) => Some(v.clone()),
                _ => None,
            });
            l.items = std::mem::take(&mut items);
            l.selected = l.selected.filter(|n| l.items.get(*n).is_some_and(Item::active));
            l.surface.glass = glass.clone();
            self.draw_level(i);
            match inner {
                Some(v) => (items, i) = (v, i + 1),
                None => return self.keep_levels(i + 1),
            }
        }
    }

    fn keep_levels(&mut self, n: usize) {
        if let Some(m) = &mut self.menu {
            m.levels.truncate(n.max(1));
        }
    }

    fn select(&mut self, level: usize, n: Option<usize>) {
        let Some(l) = self.menu.as_mut().and_then(|m| m.levels.get_mut(level)) else { return };
        if l.selected != n {
            l.selected = n;
            self.draw_level(level);
        }
    }

    /// Abre el submenú de un elemento, si lo tiene, y cierra los que estorben.
    fn open_submenu(&mut self, level: usize, n: usize, keyboard: bool) {
        let Some(m) = &self.menu else { return };
        let open = m.levels.get(level + 1).is_some_and(|l| l.from == n);
        let Some(l) = m.levels.get(level) else { return };
        let Some(Does::More(items)) = l.items.get(n).map(|i| &i.does) else { return self.keep_levels(level + 1) };
        let items = menu::tidy(items.clone());
        if !open {
            let (parent, scale) = (l.surface.rect, l.surface.scale);
            let top = parent.y + ((menu::top_of(&l.items, n) - menu::top_of(&items, 0)) * scale).round() as i32;
            let Some(screen) = self.screens.iter().find(|s| s.id == l.surface.monitor).copied() else { return };
            self.keep_levels(level + 1);
            let Ok(surface) = Surface::panel(screen.id, scale, false) else { return };
            let area = self.menu_area(&screen);
            self.push_level(surface, items, n, |(w, h)| {
                let lap = (4.0 * scale).round() as i32;
                let right = parent.right() - lap;
                let x = if right + w > area.right() { parent.x - w + lap } else { right };
                (Rect::new(x.max(area.x), top.min(area.bottom() - h).max(area.y), w, h), 0.0)
            });
        }
        if keyboard {
            let first =
                self.menu.as_ref().and_then(|m| m.levels.get(level + 1)).and_then(|l| menu::step(&l.items, None, 1));
            self.select(level + 1, first);
        }
    }

    /// El puntero lleva un momento quieto: se abre o se cierra lo que toque.
    pub(super) fn menu_waited(&mut self) {
        self.stop_timer(T_MENU);
        let Some(m) = self.menu.as_ref().filter(|m| m.closing.is_none()) else { return };
        let level = m.over;
        match m.levels.get(level).and_then(|l| l.selected) {
            Some(n) => self.open_submenu(level, n, false),
            None => self.keep_levels(level + 1),
        }
    }

    fn choose_item(&mut self, level: usize, n: usize, keyboard: bool) {
        let item = self.menu.as_ref().and_then(|m| m.levels.get(level)).and_then(|l| l.items.get(n));
        let act = match item.map(|i| &i.does) {
            Some(Does::More(_)) => return self.open_submenu(level, n, keyboard),
            Some(Does::Act(a) | Does::Switch(_, a)) => a.clone(),
            _ => return,
        };
        if act.stays() {
            self.act(act);
            self.refresh_own();
            return self.refresh_menu();
        }
        // Lo que se abre o se trae delante ya se lleva el teclado.
        let takes = match act {
            Act::Front(_) => true,
            Act::Float(..) => self.overview_on().is_none(),
            _ => false,
        };
        self.close_menu(!takes);
        self.act(act);
    }

    pub(super) fn on_menu(&mut self, h: HWND, msg: u32, wp: usize, lp: isize) {
        let Some(m) = self.menu.as_mut().filter(|m| m.closing.is_none()) else { return };
        let Some(level) = m.level(h) else { return };
        // Un puntero quieto no elige nada, aunque le salga algo debajo.
        let to = moved_to(wp);
        if msg == WM_MOUSEMOVE && std::mem::replace(&mut m.pointer, to) == to {
            return;
        }
        let Some(m) = &self.menu else { return };
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let under = match m.levels[level].surface.hit(x, y).map(|h| &h.command) {
            Some(Command::Pick(n)) => Some(*n),
            _ => None,
        };
        match msg {
            WM_ACTIVATE if level == 0 && wp & 0xFFFF == WA_INACTIVE as usize => {
                let (to, panel) = (m.back, self.panel.as_ref().map(|p| id(p.surface.hwnd)));
                let view = self.overview.as_ref().map(|o| id(o.surface.hwnd));
                self.close_menu(false);
                // Aquello de lo que salió tampoco sobrevive a que se use otra ventana.
                if panel == Some(to) && lp != to {
                    self.close_panel(false);
                } else if view == Some(to) && lp != to {
                    self.close_overview(false);
                }
            }
            WM_CLOSE => self.close_menu(true),
            WM_MOUSEMOVE => {
                let deeper = m.levels.get(level + 1).map(|l| l.from);
                // Mientras haya un submenú abierto, su elemento sigue marcado.
                let to = under.or(deeper);
                if m.levels[level].selected != to || m.over != level {
                    let still = to == deeper;
                    if let Some(m) = &mut self.menu {
                        m.over = level;
                    }
                    self.select(level, to);
                    if still { self.stop_timer(T_MENU) } else { self.timer(T_MENU, LINGER) }
                }
            }
            WM_MOUSELEAVE => {
                let (deeper, here) = (m.levels.get(level + 1).map(|l| l.from), m.over == level);
                self.select(level, deeper);
                if here {
                    self.stop_timer(T_MENU);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some(n) = under {
                    self.stop_timer(T_MENU);
                    self.choose_item(level, n, false);
                }
            }
            WM_KEYDOWN => self.menu_key(VIRTUAL_KEY(wp as u16)),
            WM_CHAR => {
                let level = m.current();
                let letter = char::from_u32(wp as u32).filter(|c| !c.is_control() && *c != ' ');
                let l = &m.levels[level];
                if let Some((n, only)) = letter.and_then(|c| menu::by_letter(&l.items, l.selected, c)) {
                    self.select(level, Some(n));
                    if only {
                        self.choose_item(level, n, true);
                    }
                }
            }
            _ => {}
        }
    }

    fn menu_key(&mut self, key: VIRTUAL_KEY) {
        let Some(m) = &self.menu else { return };
        let level = m.current();
        let l = &m.levels[level];
        self.stop_timer(T_MENU);
        let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let to = match key {
            VK_DOWN => menu::step(&l.items, l.selected, 1),
            VK_UP => menu::step(&l.items, l.selected, -1),
            VK_TAB => menu::step(&l.items, l.selected, if back { -1 } else { 1 }),
            VK_HOME => menu::step(&l.items, None, 1),
            VK_END => menu::step(&l.items, None, -1),
            VK_RETURN | VK_SPACE => return l.selected.into_iter().for_each(|n| self.choose_item(level, n, true)),
            VK_RIGHT => {
                return match l.selected {
                    Some(n) if matches!(l.items[n].does, Does::More(_)) => self.open_submenu(level, n, true),
                    None => self.select(level, menu::step(&l.items, None, 1)),
                    _ => {}
                };
            }
            VK_LEFT | VK_ESCAPE if level > 0 => return self.keep_levels(level),
            VK_ESCAPE | VK_APPS => return self.close_menu(true),
            _ => return,
        };
        self.keep_levels(level + 1);
        self.select(level, to);
    }

    /// Lo que hay abierto, para las pruebas y `tesserac`.
    pub(super) fn describe_menu(&self) -> serde_json::Value {
        let Some(m) = self.menu.as_ref().filter(|m| m.closing.is_none()) else { return serde_json::Value::Null };
        let level = |l: &Level| {
            let item = |(n, i): (usize, &Item<Act>)| {
                let on = if let Does::Switch(on, _) = i.does { Some(on) } else { None };
                serde_json::json!({
                    "text": i.text, "keys": i.keys, "on": on, "active": i.active(),
                    "rect": l.surface.place_of(&Command::Pick(n)),
                })
            };
            serde_json::json!({
                "window": id(l.surface.hwnd),
                "selected": l.selected,
                "items": l.items.iter().enumerate().map(item).collect::<Vec<_>>(),
            })
        };
        m.levels.iter().map(level).collect()
    }

    /// Menú para lo que haya bajo el puntero en un panel, o para lo elegido con el teclado.
    pub(super) fn panel_menu(&mut self, x: i32, y: i32) {
        let Some(p) = self.panel.as_ref().filter(|p| !p.closing) else { return };
        let on = p.surface.hit(x, y).map(|h| h.command.clone());
        let at = At::Point(p.surface.rect.x + x, p.surface.rect.y + y);
        match (&p.view, on) {
            (View::Launcher(_), Some(Command::Pick(n))) => self.home_menu(n, Some(at)),
            (View::Dials(d), on) => {
                let on = if let Some(Command::Dial(d)) = on { Some(About::Dial(d)) } else { None };
                // Donde no hay nada, o nada más que hacer, el de todo el panel.
                let own = on.filter(|a| !self.items(a).is_empty());
                let all = || match d.is(Panel::Controls) {
                    true => About::Status,
                    false => About::Dial(Dial::Note(Note::Settings)),
                };
                let about = own.unwrap_or_else(all);
                self.open_menu(about, at);
            }
            _ => {}
        }
    }
}
