//! Centro de control: qué botones lleva, qué se sabe del equipo y qué hace cada tecla, cada clic y
//! cada arrastre. Cómo se ve está en [`crate::center_view`].
//!
//! Lo que carga componentes pesados de Windows lo hace otro proceso, mientras el panel está
//! abierto: se le pide con [`Ask`] y cuenta con [`Tell`] lo que hay y lo que cambia.

use crate::command::{Command, Media};
use crate::layout::Layout;
use crate::menu::Item;
use serde::{Deserialize, Serialize};

/// Un botón. En la configuración se escribe con su nombre en inglés.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tile {
    /// La red que da internet.
    Network,
    Wifi,
    Bluetooth,
    Airplane,
    Dark,
    /// El mosaico de ventanas.
    Tiling,
    /// El modo de energía.
    Energy,
    /// La luz nocturna.
    Night,
    /// «No molestar».
    Quiet,
    Capture,
    /// La barra de Windows.
    Taskbar,
    /// Qué se ve en cada pantalla.
    Project,
    /// Pantallas inalámbricas.
    Cast,
    /// Subtítulos en directo.
    Captions,
    Accessibility,
    Hotspot,
    /// Mandar archivos a equipos cercanos.
    Sharing,
    Vpn,
}

impl Tile {
    pub const ALL: [Tile; 18] = [
        Tile::Network,
        Tile::Wifi,
        Tile::Bluetooth,
        Tile::Airplane,
        Tile::Dark,
        Tile::Tiling,
        Tile::Energy,
        Tile::Night,
        Tile::Quiet,
        Tile::Capture,
        Tile::Taskbar,
        Tile::Project,
        Tile::Cast,
        Tile::Captions,
        Tile::Accessibility,
        Tile::Hotspot,
        Tile::Sharing,
        Tile::Vpn,
    ];
    /// Los de serie.
    pub const USUAL: [Tile; 8] = [
        Tile::Network,
        Tile::Bluetooth,
        Tile::Dark,
        Tile::Tiling,
        Tile::Energy,
        Tile::Night,
        Tile::Capture,
        Tile::Taskbar,
    ];

    fn name(self) -> (&'static str, &'static str) {
        match self {
            Tile::Network => ("Red", "Network"),
            Tile::Wifi => ("Wi-Fi", "Wi-Fi"),
            Tile::Bluetooth => ("Bluetooth", "Bluetooth"),
            Tile::Airplane => ("Modo avión", "Airplane mode"),
            Tile::Dark => ("Modo oscuro", "Dark mode"),
            Tile::Tiling => ("Mosaico", "Tiling"),
            Tile::Energy => ("Energía", "Power"),
            Tile::Night => ("Luz nocturna", "Night light"),
            Tile::Quiet => ("No molestar", "Do not disturb"),
            Tile::Capture => ("Capturar", "Screenshot"),
            Tile::Taskbar => ("Barra de Windows", "Windows taskbar"),
            Tile::Project => ("Proyectar", "Project"),
            Tile::Cast => ("Transmitir", "Cast"),
            Tile::Captions => ("Subtítulos", "Live captions"),
            Tile::Accessibility => ("Accesibilidad", "Accessibility"),
            Tile::Hotspot => ("Zona Wi-Fi", "Mobile hotspot"),
            Tile::Sharing => ("Compartir", "Nearby sharing"),
            Tile::Vpn => ("VPN", "VPN"),
        }
    }
}

/// Algo del centro de control que se pulsa o se arrastra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    Tile(Tile),
    /// Lo demás que puede hacer un botón.
    More(Tile),
    /// El brillo de la pantalla.
    Light,
    /// El volumen general.
    Volume,
    Mute,
    /// La página de sonido, y volver de ella.
    Mixer,
    Back,
    Output(usize),
    Input(usize),
    /// El volumen de un programa.
    Voice(usize),
    Hush(usize),
    /// El del micrófono.
    Mic,
    HushMic,
    Media(Media),
    /// Lo que ocupa el equipo: abre el Administrador de tareas.
    Tasks,
    Battery,
    /// La configuración de sonido y la de Windows.
    Sound,
    Settings,
}

/// El modo de energía de Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Energy {
    Saver,
    Balanced,
    Best,
}

impl Energy {
    const ALL: [Energy; 3] = [Energy::Best, Energy::Balanced, Energy::Saver];

    fn name(self) -> (&'static str, &'static str) {
        match self {
            Energy::Saver => ("Eficiencia", "Efficiency"),
            Energy::Balanced => ("Equilibrado", "Balanced"),
            Energy::Best => ("Rendimiento", "Performance"),
        }
    }
    fn next(self) -> Energy {
        match self {
            Energy::Balanced => Energy::Best,
            Energy::Best => Energy::Saver,
            Energy::Saver => Energy::Balanced,
        }
    }
}

/// Qué se ve en cada pantalla, como Windows+P.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Screens {
    First,
    Same,
    Extend,
    Second,
}

/// Por dónde llega internet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Link {
    /// No hay ninguna red.
    #[default]
    None,
    Wire,
    Wifi,
    Mobile,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Net {
    pub link: Link,
    pub name: String,
    pub internet: bool,
}

/// Las radios que tiene el equipo, y si están encendidas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub mobile: Option<bool>,
}

impl Radios {
    fn all(self) -> impl Iterator<Item = bool> {
        [self.wifi, self.bluetooth, self.mobile].into_iter().flatten()
    }
    /// Todas apagadas. Ninguno si no tiene ninguna.
    fn airplane(self) -> Option<bool> {
        self.all().next().map(|_| self.all().all(|on| !on))
    }
}

/// Lo que se le pide al otro proceso.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    Energy(Energy),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Night(bool),
    Project(Screens),
}

/// Lo que cuenta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tell {
    Net(Net),
    Radios(Radios),
    /// Ninguno si este equipo no deja elegirlo.
    Energy(Option<Energy>),
    /// Ninguno si Windows la guarda de una forma que no se conoce.
    Night(Option<bool>),
    /// Eso no se pudo hacer.
    Failed(Ask),
}

/// Lo último que se supo del equipo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub net: Option<Net>,
    pub radios: Radios,
    pub energy: Option<Energy>,
    pub night: Option<bool>,
}

/// Lo que sabe Tessera por su cuenta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own {
    /// De 0 a 100; negativo si está silenciado.
    pub volume: Option<f32>,
    pub dark: bool,
    /// Cómo coloca las ventanas. Ninguno si está en pausa.
    pub tiling: Option<Layout>,
    /// La barra de Windows está a la vista.
    pub taskbar: bool,
    pub battery: Option<f32>,
    /// Falta hasta que pasa el tiempo de la primera medida.
    pub cpu: Option<f32>,
    pub ram: f32,
    pub own_mb: f32,
}

/// Lo que hay que hacer con un clic o con una tecla.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Ask(Ask),
    Run(Command),
    /// Un programa de Windows, por su nombre.
    Tool(&'static str),
    /// Enseñar el menú de algo.
    Menu(Dial),
    /// Los botones que se quieren.
    Tiles(Vec<Tile>),
}

/// Cómo está un botón.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub tile: Tile,
    pub icon: &'static str,
    pub name: String,
    /// Lo que se lee debajo. Vacío si no hay nada que decir.
    pub state: String,
    pub on: bool,
    /// Tiene un menú con más cosas.
    pub more: bool,
    /// Lo último que se le pidió no se pudo hacer.
    pub failed: bool,
}

/// Lo que se espera a que Windows haga algo antes de enseñar otra vez lo que hay, en segundos, y lo
/// que se ve que no se pudo.
const PATIENCE: f64 = 5.0;

pub struct Center {
    pub spanish: bool,
    pub tiles: Vec<Tile>,
    pub own: Own,
    pub known: Known,
    /// Lo que se ha pedido y aún no ha contado, y desde cuándo.
    wishes: Vec<(Ask, f64)>,
    failed: Option<(Tile, f64)>,
}

/// Una página de la configuración de Windows, o lo que se abra con una dirección.
fn open(target: &str) -> Do {
    Do::Run(Command::Open(target.into()))
}

impl Center {
    pub fn new(spanish: bool, tiles: Vec<Tile>) -> Self {
        let (own, known) = (Own::default(), Known::default());
        Self { spanish, tiles, own, known, wishes: vec![], failed: None }
    }

    fn say(&self, es: &str, en: &str) -> String {
        if self.spanish { es.into() } else { en.into() }
    }

    fn named(&self, (es, en): (&str, &str)) -> String {
        self.say(es, en)
    }

    /// Lo que se ha pedido, mientras se espera a que Windows lo haga.
    fn wish<T>(&self, now: f64, of: impl Fn(&Ask) -> Option<T>) -> Option<T> {
        self.wishes.iter().filter(|(_, at)| now - at < PATIENCE).find_map(|(a, _)| of(a))
    }

    fn wifi(&self, now: f64) -> Option<bool> {
        let wish = self.wish(now, |a| if let Ask::Wifi(on) = a { Some(*on) } else { None });
        self.known.radios.wifi.map(|on| wish.unwrap_or(on))
    }

    fn bluetooth(&self, now: f64) -> Option<bool> {
        let wish = self.wish(now, |a| if let Ask::Bluetooth(on) = a { Some(*on) } else { None });
        self.known.radios.bluetooth.map(|on| wish.unwrap_or(on))
    }

    fn airplane(&self, now: f64) -> Option<bool> {
        let wish = self.wish(now, |a| if let Ask::Airplane(on) = a { Some(*on) } else { None });
        self.known.radios.airplane().map(|on| wish.unwrap_or(on))
    }

    fn energy(&self, now: f64) -> Option<Energy> {
        let wish = self.wish(now, |a| if let Ask::Energy(e) = a { Some(*e) } else { None });
        self.known.energy.map(|e| wish.unwrap_or(e))
    }

    fn night(&self, now: f64) -> Option<bool> {
        let wish = self.wish(now, |a| if let Ask::Night(on) = a { Some(*on) } else { None });
        self.known.night.map(|on| wish.unwrap_or(on))
    }

    /// Los botones que se ven, en su orden. Los que este equipo no tiene no están.
    pub fn buttons(&self, now: f64) -> Vec<Button> {
        self.tiles.iter().filter_map(|t| self.button(*t, now)).collect()
    }

    fn button(&self, tile: Tile, now: f64) -> Option<Button> {
        let mut name = self.named(tile.name());
        let male = |on: bool| (if on { self.say("Encendido", "On") } else { self.say("Apagado", "Off") }, on);
        let nothing = (String::new(), false);
        let (state, on) = match tile {
            Tile::Network => match &self.known.net {
                None => nothing,
                Some(Net { link: Link::None, .. }) => (self.say("Sin conexión", "Not connected"), false),
                Some(n) => {
                    if !n.name.is_empty() {
                        name = n.name.clone();
                    }
                    let state = if n.internet {
                        self.say("Conectada", "Connected")
                    } else {
                        self.say("Sin internet", "No internet")
                    };
                    (state, n.internet)
                }
            },
            Tile::Wifi => male(self.wifi(now)?),
            Tile::Bluetooth => male(self.bluetooth(now)?),
            Tile::Airplane => male(self.airplane(now)?),
            Tile::Dark => male(self.own.dark),
            Tile::Tiling => match self.own.tiling {
                Some(l) => (self.named(short(l)), true),
                None => (self.say("En pausa", "Paused"), false),
            },
            Tile::Energy => {
                let e = self.energy(now)?;
                (self.named(e.name()), e != Energy::Balanced)
            }
            Tile::Night => match self.night(now) {
                Some(true) => (self.say("Encendida", "On"), true),
                Some(false) => (self.say("Apagada", "Off"), false),
                None => nothing,
            },
            Tile::Taskbar => (String::new(), self.own.taskbar),
            _ => nothing,
        };
        let failed = self.failed.is_some_and(|(t, at)| t == tile && now - at < PATIENCE);
        let state = if failed { self.say("No se pudo", "Couldn't do it") } else { state };
        let more = matches!(
            tile,
            Tile::Network
                | Tile::Wifi
                | Tile::Bluetooth
                | Tile::Tiling
                | Tile::Energy
                | Tile::Project
                | Tile::Accessibility
        );
        Some(Button { tile, icon: self.icon(tile), name, state, on, more, failed })
    }

    fn icon(&self, tile: Tile) -> &'static str {
        match tile {
            Tile::Network => match self.known.net.as_ref().map(|n| n.link) {
                Some(Link::Wifi) => "wifi",
                Some(Link::Mobile) => "mobile",
                Some(Link::None) => "offline",
                _ => "network",
            },
            Tile::Wifi => "wifi",
            Tile::Bluetooth => "bluetooth",
            Tile::Airplane => "airplane",
            Tile::Dark => "dark",
            Tile::Tiling => "layout",
            Tile::Energy => "energy",
            Tile::Night => "night",
            Tile::Quiet => "quiet",
            Tile::Capture => "camera",
            Tile::Taskbar => "taskbar",
            Tile::Project => "project",
            Tile::Cast => "cast",
            Tile::Captions => "captions",
            Tile::Accessibility => "accessibility",
            Tile::Hotspot => "hotspot",
            Tile::Sharing => "share",
            Tile::Vpn => "vpn",
        }
    }

    /// Lo que se acaba de oír del otro proceso.
    pub fn hear(&mut self, t: Tell, now: f64) {
        match t {
            Tell::Net(n) => self.known.net = Some(n),
            Tell::Radios(r) => self.known.radios = r,
            Tell::Energy(e) => self.known.energy = e,
            Tell::Night(on) => self.known.night = on,
            Tell::Failed(a) => {
                self.wishes.retain(|(w, _)| std::mem::discriminant(w) != std::mem::discriminant(&a));
                self.failed = self.whose(&a).map(|t| (t, now));
            }
        }
        // Lo que ya está como se pidió deja de esperarse.
        let k = &self.known;
        self.wishes.retain(|(w, _)| match w {
            Ask::Wifi(on) => k.radios.wifi != Some(*on),
            Ask::Bluetooth(on) => k.radios.bluetooth != Some(*on),
            Ask::Airplane(on) => k.radios.airplane() != Some(*on),
            Ask::Energy(e) => k.energy != Some(*e),
            Ask::Night(on) => k.night != Some(*on),
            Ask::Project(_) => false,
        });
    }

    /// El botón en el que se cuenta cómo fue algo que se pidió. Lo de las radios, si no tienen el
    /// suyo, en el de la red, que es de donde sale su menú.
    fn whose(&self, a: &Ask) -> Option<Tile> {
        let own = match a {
            Ask::Energy(_) => Tile::Energy,
            Ask::Wifi(_) => Tile::Wifi,
            Ask::Bluetooth(_) => Tile::Bluetooth,
            Ask::Airplane(_) => Tile::Airplane,
            Ask::Night(_) => Tile::Night,
            Ask::Project(_) => Tile::Project,
        };
        let network = matches!(own, Tile::Wifi | Tile::Airplane).then_some(Tile::Network);
        [Some(own), network].into_iter().flatten().find(|t| self.tiles.contains(t))
    }

    /// Lo que hace un clic, o Intro.
    pub fn click(&mut self, d: Dial, now: f64) -> Vec<Do> {
        let does = self.does(d, now);
        self.choose(&does, now);
        vec![does]
    }

    /// Algo se va a pedir, desde aquí o desde un menú: se enseña como si ya estuviera hecho.
    pub fn choose(&mut self, d: &Do, now: f64) {
        let Do::Ask(a) = d else { return };
        self.wishes.retain(|(w, _)| std::mem::discriminant(w) != std::mem::discriminant(a));
        self.wishes.push((a.clone(), now));
        if self.failed.map(|f| f.0) == self.whose(a) {
            self.failed = None;
        }
    }

    fn does(&self, d: Dial, now: f64) -> Do {
        let Dial::Tile(tile) = d else { return Do::Menu(d) };
        match tile {
            Tile::Network => open("ms-availablenetworks:"),
            Tile::Wifi => Do::Ask(Ask::Wifi(self.wifi(now) != Some(true))),
            Tile::Bluetooth => Do::Ask(Ask::Bluetooth(self.bluetooth(now) != Some(true))),
            Tile::Airplane => Do::Ask(Ask::Airplane(self.airplane(now) != Some(true))),
            Tile::Dark => Do::Run(Command::DarkMode),
            Tile::Tiling => Do::Run(Command::TogglePause),
            Tile::Energy => Do::Ask(Ask::Energy(self.energy(now).unwrap_or(Energy::Balanced).next())),
            Tile::Night => self.night(now).map_or_else(|| open(NIGHT), |on| Do::Ask(Ask::Night(!on))),
            Tile::Quiet => open("ms-settings:notifications"),
            Tile::Capture => open("ms-screenclip:"),
            Tile::Taskbar => Do::Run(Command::PeekTaskbar),
            Tile::Project | Tile::Accessibility => Do::Menu(Dial::More(tile)),
            Tile::Cast => open("ms-settings-connectabledevices:devicediscovery"),
            Tile::Captions => Do::Tool(CAPTIONS),
            Tile::Hotspot => open("ms-settings:network-mobilehotspot"),
            Tile::Sharing => open("ms-settings:crossdevice"),
            Tile::Vpn => open("ms-settings:network-vpn"),
        }
    }

    /// Lo demás que se puede hacer con algo. Con el clic derecho en un botón, también elegir cuáles
    /// salen. Lo del mosaico lo pone Tessera, que es de quien es.
    pub fn menu(&self, d: Dial, now: f64) -> Vec<Item<Do>> {
        let (Dial::Tile(tile) | Dial::More(tile)) = d else { return vec![] };
        let page = |icon, es, en, target| Item::new(icon, self.say(es, en), open(target));
        let tool = |icon, es, en, name| Item::new(icon, self.say(es, en), Do::Tool(name));
        let captions = tool("captions", "Subtítulos en directo", "Live captions", CAPTIONS);
        let mut v = match tile {
            Tile::Network | Tile::Wifi | Tile::Airplane => {
                let wifi = self.wifi(now).map(|on| Item::switch("wifi", "Wi-Fi", on, Do::Ask(Ask::Wifi(!on))));
                let airplane = self.airplane(now).map(|on| {
                    let name = self.named(Tile::Airplane.name());
                    Item::switch("airplane", name, on, Do::Ask(Ask::Airplane(!on)))
                });
                let mut v: Vec<Item<Do>> = wifi.into_iter().chain(airplane).collect();
                v.extend([
                    Item::line(),
                    page("list", "Redes disponibles", "Available networks", "ms-availablenetworks:"),
                    page("vpn", "VPN", "VPN", "ms-settings:network-vpn"),
                    page("hotspot", "Zona con cobertura inalámbrica móvil", "Mobile hotspot", HOTSPOT),
                    Item::line(),
                    page("network", "Red e internet", "Network and internet", "ms-settings:network-status"),
                ]);
                v
            }
            Tile::Bluetooth => {
                let on = self.bluetooth(now) == Some(true);
                vec![
                    Item::switch("bluetooth", "Bluetooth", on, Do::Ask(Ask::Bluetooth(!on))),
                    Item::line(),
                    page("devices", "Bluetooth y dispositivos", "Bluetooth and devices", "ms-settings:bluetooth"),
                ]
            }
            Tile::Energy => {
                let is = self.energy(now);
                let mode = |e: Energy| Item::switch("", self.named(e.name()), is == Some(e), Do::Ask(Ask::Energy(e)));
                let mut v = Energy::ALL.map(mode).to_vec();
                v.push(Item::line());
                v.push(page("energy", "Energía y suspensión", "Power and sleep", "ms-settings:powersleep"));
                v
            }
            Tile::Night => {
                let name = self.named(tile.name());
                let on = self.night(now).map(|on| Item::switch("night", name, on, Do::Ask(Ask::Night(!on))));
                let own = page("settings", "Ajustar la luz nocturna", "Night light settings", NIGHT);
                on.into_iter().chain([own]).collect()
            }
            Tile::Dark => vec![
                Item::switch("dark", self.named(tile.name()), self.own.dark, Do::Run(Command::DarkMode)),
                Item::line(),
                page("brush", "Colores", "Colors", "ms-settings:colors"),
                page("photo", "Temas", "Themes", "ms-settings:themes"),
            ],
            Tile::Tiling => vec![],
            Tile::Quiet => vec![page("bell", "Notificaciones", "Notifications", "ms-settings:notifications")],
            Tile::Capture => vec![
                page("camera", "Capturar la pantalla", "Take a screenshot", "ms-screenclip:"),
                page("photo", "Abrir Recortes", "Open Snipping Tool", "ms-screensketch:"),
            ],
            Tile::Taskbar => vec![
                Item::new(
                    "taskbar",
                    self.say("Enseñar la barra de Windows", "Show the Windows taskbar"),
                    Do::Run(Command::PeekTaskbar),
                ),
                page("settings", "Elegir qué iconos salen", "Choose which icons appear", "ms-settings:taskbar"),
            ],
            Tile::Project => {
                let screen = |icon, es, en, s| Item::new(icon, self.say(es, en), Do::Ask(Ask::Project(s)));
                vec![
                    screen("desktop", "Solo pantalla de PC", "PC screen only", Screens::First),
                    screen("copy", "Duplicado", "Duplicate", Screens::Same),
                    screen("project", "Ampliar", "Extend", Screens::Extend),
                    screen("full", "Solo segunda pantalla", "Second screen only", Screens::Second),
                    Item::line(),
                    page("settings", "Pantalla", "Display", "ms-settings:display"),
                ]
            }
            Tile::Cast => {
                vec![page("project", "Proyectar en este equipo", "Projecting to this PC", "ms-settings:project")]
            }
            Tile::Captions => {
                let own = "ms-settings:easeofaccess-closedcaptioning";
                vec![captions, page("settings", "Ajustes de los subtítulos", "Caption settings", own)]
            }
            Tile::Accessibility => vec![
                tool("zoomin", "Lupa", "Magnifier", "Magnify.exe"),
                tool("narrator", "Narrador", "Narrator", "Narrator.exe"),
                tool("keyboard", "Teclado en pantalla", "On-screen keyboard", "osk.exe"),
                captions,
                Item::line(),
                page("dark", "Contraste", "Contrast themes", "ms-settings:easeofaccess-highcontrast"),
                page("brush", "Filtros de color", "Color filters", "ms-settings:easeofaccess-colorfilter"),
                page("accessibility", "Accesibilidad", "Accessibility", "ms-settings:easeofaccess"),
            ],
            Tile::Hotspot => {
                vec![page("hotspot", "Zona con cobertura inalámbrica móvil", "Mobile hotspot", HOTSPOT)]
            }
            Tile::Sharing => vec![page("share", "Uso compartido", "Nearby sharing", "ms-settings:crossdevice")],
            Tile::Vpn => vec![page("vpn", "VPN", "VPN", "ms-settings:network-vpn")],
        };
        if d == Dial::Tile(tile) {
            let choice = Tile::ALL.map(|t| {
                let on = self.tiles.contains(&t);
                let mut next: Vec<Tile> = self.tiles.iter().filter(|o| **o != t).copied().collect();
                if !on {
                    next.push(t);
                }
                Item::switch("", self.named(t.name()), on, Do::Tiles(next))
            });
            v.push(Item::line());
            v.push(Item::more("edit", self.say("Elegir los botones", "Choose the buttons"), choice.into()));
        }
        v
    }
}

const NIGHT: &str = "ms-settings:nightlight";
const HOTSPOT: &str = "ms-settings:network-mobilehotspot";
const CAPTIONS: &str = "LiveCaptions.exe";

/// Cómo se llama una forma de colocar las ventanas donde solo caben dos palabras.
fn short(l: Layout) -> (&'static str, &'static str) {
    match l {
        Layout::Dwindle => ("Espiral", "Spiral"),
        Layout::Master => ("Una principal", "Main and stack"),
        Layout::Columns => ("Columnas", "Columns"),
        Layout::Rows => ("Filas", "Rows"),
        Layout::Grid => ("Cuadrícula", "Grid"),
        Layout::Monocle => ("Una a la vez", "One at a time"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::menu;

    fn center() -> Center {
        Center::new(true, Tile::ALL.into())
    }

    /// El equipo de una prueba, con de todo.
    fn full() -> Center {
        let mut c = center();
        c.own = Own { volume: Some(40.0), dark: true, tiling: Some(Layout::Grid), ..Default::default() };
        c.hear(Tell::Net(Net { link: Link::Wifi, name: "Casa".into(), internet: true }), 0.0);
        c.hear(Tell::Radios(Radios { wifi: Some(true), bluetooth: Some(false), mobile: None }), 0.0);
        c.hear(Tell::Energy(Some(Energy::Balanced)), 0.0);
        c.hear(Tell::Night(Some(false)), 0.0);
        c
    }

    fn button(c: &Center, t: Tile) -> Button {
        c.buttons(0.0).into_iter().find(|b| b.tile == t).unwrap()
    }

    fn says(c: &Center, t: Tile, now: f64) -> (String, bool) {
        let b = c.buttons(now).into_iter().find(|b| b.tile == t).unwrap();
        (b.state, b.on)
    }

    #[test]
    fn lo_que_este_equipo_no_tiene_no_sale() {
        let c = center();
        let tiles: Vec<Tile> = c.buttons(0.0).iter().map(|b| b.tile).collect();
        for gone in [Tile::Wifi, Tile::Bluetooth, Tile::Airplane, Tile::Energy] {
            assert!(!tiles.contains(&gone), "{gone:?}");
        }
        assert_eq!(tiles.len(), Tile::ALL.len() - 4);
        // En el orden de cada uno.
        let all = full().buttons(0.0);
        assert_eq!(all.iter().map(|b| b.tile).collect::<Vec<_>>(), Tile::ALL);
        let some = Center { tiles: vec![Tile::Night, Tile::Dark], ..full() };
        assert_eq!(some.buttons(0.0).iter().map(|b| b.tile).collect::<Vec<_>>(), [Tile::Night, Tile::Dark]);
        // Con una sola radio también hay modo avión.
        let mut c = center();
        c.hear(Tell::Radios(Radios { bluetooth: Some(false), ..Default::default() }), 0.0);
        assert!(button(&c, Tile::Airplane).on && !button(&c, Tile::Bluetooth).on);
        assert!(!c.buttons(0.0).iter().any(|b| b.tile == Tile::Wifi));
    }

    #[test]
    fn cada_boton_dice_como_esta() {
        let mut c = full();
        for (tile, state, on) in [
            (Tile::Network, "Conectada", true),
            (Tile::Wifi, "Encendido", true),
            (Tile::Bluetooth, "Apagado", false),
            (Tile::Airplane, "Apagado", false),
            (Tile::Dark, "Encendido", true),
            (Tile::Tiling, "Cuadrícula", true),
            (Tile::Energy, "Equilibrado", false),
            (Tile::Night, "Apagada", false),
            (Tile::Capture, "", false),
        ] {
            assert_eq!(says(&c, tile, 0.0), (state.to_string(), on), "{tile:?}");
        }
        assert_eq!(button(&c, Tile::Network).name, "Casa");
        c.own.tiling = None;
        assert_eq!(says(&c, Tile::Tiling, 0.0), ("En pausa".into(), false));
        c.hear(Tell::Net(Net { link: Link::Wire, name: String::new(), internet: false }), 0.0);
        assert_eq!(
            (button(&c, Tile::Network).name, says(&c, Tile::Network, 0.0).0),
            ("Red".into(), "Sin internet".into())
        );
        c.hear(Tell::Net(Net::default()), 0.0);
        assert_eq!(says(&c, Tile::Network, 0.0), ("Sin conexión".into(), false));
        c.hear(Tell::Energy(Some(Energy::Saver)), 0.0);
        assert_eq!(says(&c, Tile::Energy, 0.0), ("Eficiencia".into(), true));
        // Sin saber cómo está no se dice nada, y en otro idioma se dice en el suyo.
        c.hear(Tell::Night(None), 0.0);
        assert_eq!(says(&c, Tile::Night, 0.0), (String::new(), false));
        c.spanish = false;
        assert_eq!(says(&c, Tile::Dark, 0.0).0, "On");
        assert_eq!(button(&c, Tile::Night).name, "Night light");
    }

    #[test]
    fn el_clic_hace_lo_principal() {
        let mut c = full();
        let open = |t: &str| vec![Do::Run(Command::Open(t.into()))];
        for (tile, does) in [
            (Tile::Network, open("ms-availablenetworks:")),
            (Tile::Dark, vec![Do::Run(Command::DarkMode)]),
            (Tile::Tiling, vec![Do::Run(Command::TogglePause)]),
            (Tile::Taskbar, vec![Do::Run(Command::PeekTaskbar)]),
            (Tile::Capture, open("ms-screenclip:")),
            (Tile::Quiet, open("ms-settings:notifications")),
            (Tile::Captions, vec![Do::Tool("LiveCaptions.exe")]),
            (Tile::Wifi, vec![Do::Ask(Ask::Wifi(false))]),
            (Tile::Bluetooth, vec![Do::Ask(Ask::Bluetooth(true))]),
            (Tile::Airplane, vec![Do::Ask(Ask::Airplane(true))]),
            (Tile::Energy, vec![Do::Ask(Ask::Energy(Energy::Best))]),
            (Tile::Night, vec![Do::Ask(Ask::Night(true))]),
            // Lo que puede dejar sin pantalla se elige con su nombre delante.
            (Tile::Project, vec![Do::Menu(Dial::More(Tile::Project))]),
            (Tile::Accessibility, vec![Do::Menu(Dial::More(Tile::Accessibility))]),
        ] {
            assert_eq!(c.click(Dial::Tile(tile), 0.0), does, "{tile:?}");
        }
        for tile in Tile::ALL {
            assert_eq!(full().click(Dial::Tile(tile), 0.0).len(), 1, "{tile:?}");
            assert_eq!(c.click(Dial::More(tile), 0.0), [Do::Menu(Dial::More(tile))]);
        }
        // Sin saber cómo la guarda Windows no se toca: se abre su página.
        c.hear(Tell::Night(None), 0.0);
        assert_eq!(c.click(Dial::Tile(Tile::Night), 0.0), open("ms-settings:nightlight"));
    }

    #[test]
    fn se_ve_lo_que_se_pide_hasta_que_windows_diga_lo_que_hay() {
        let mut c = full();
        let radios = |on| Tell::Radios(Radios { wifi: Some(true), bluetooth: Some(on), mobile: None });
        let bluetooth = |c: &Center, now| says(c, Tile::Bluetooth, now).1;
        c.click(Dial::Tile(Tile::Bluetooth), 10.0);
        assert!(bluetooth(&c, 10.0));
        // Lo que ya venía de camino no lo devuelve a como estaba, y al pulsar otra vez se pide apagarlo.
        c.hear(radios(false), 10.1);
        assert!(bluetooth(&c, 10.1));
        assert_eq!(c.click(Dial::Tile(Tile::Bluetooth), 10.2), [Do::Ask(Ask::Bluetooth(false))]);
        assert!(!bluetooth(&c, 10.2));
        c.click(Dial::Tile(Tile::Bluetooth), 10.3);
        c.hear(radios(true), 11.0);
        assert!(bluetooth(&c, 11.0));
        // Hecho lo que se pidió, lo que cuente después manda.
        c.hear(radios(false), 11.1);
        assert!(!bluetooth(&c, 11.1));
        // Si no contesta, vuelve a su sitio.
        c.click(Dial::Tile(Tile::Bluetooth), 20.0);
        assert!(bluetooth(&c, 20.0 + PATIENCE - 0.1) && !bluetooth(&c, 20.0 + PATIENCE + 0.1));
    }

    #[test]
    fn si_no_se_pudo_se_dice() {
        let mut c = full();
        for (tile, ask) in [
            (Tile::Bluetooth, Ask::Bluetooth(true)),
            (Tile::Wifi, Ask::Wifi(false)),
            (Tile::Airplane, Ask::Airplane(true)),
            (Tile::Energy, Ask::Energy(Energy::Best)),
            (Tile::Night, Ask::Night(true)),
        ] {
            let before = says(&c, tile, 0.0);
            c.click(Dial::Tile(tile), 1.0);
            assert_ne!(says(&c, tile, 1.0), before, "{tile:?}");
            c.hear(Tell::Failed(ask), 1.5);
            assert_eq!(says(&c, tile, 1.5), ("No se pudo".into(), before.1), "{tile:?}");
            assert!(c.buttons(1.5).iter().all(|b| b.failed == (b.tile == tile)));
            assert_eq!(says(&c, tile, 1.6 + PATIENCE), before, "{tile:?}");
            // Al intentarlo otra vez deja de decirse.
            c.click(Dial::Tile(tile), 2.0);
            assert!(!c.buttons(2.0).iter().any(|b| b.failed));
            c.wishes.clear();
        }
    }

    /// Lo que hay en un menú, sin los submenús: el texto y lo que hace, y si está puesto.
    fn items(c: &Center, d: Dial) -> Vec<(String, Option<Do>, bool)> {
        use menu::Does;
        let of = |i: Item<Do>| match i.does {
            Does::Act(a) => (i.text, Some(a), false),
            Does::Switch(on, a) => (i.text, Some(a), on),
            _ => (i.text, None, false),
        };
        menu::tidy(c.menu(d, 0.0)).into_iter().map(of).collect()
    }

    #[test]
    fn cada_menu_tiene_lo_demas() {
        let c = full();
        let find = |d, text: &str| items(&c, d).into_iter().find(|i| i.0 == text).unwrap_or_else(|| panic!("{text}"));
        let open = |t: &str| Some(Do::Run(Command::Open(t.into())));
        for d in [Dial::More(Tile::Network), Dial::More(Tile::Wifi)] {
            assert_eq!(find(d, "Wi-Fi"), ("Wi-Fi".into(), Some(Do::Ask(Ask::Wifi(false))), true));
            assert_eq!(find(d, "Modo avión").1, Some(Do::Ask(Ask::Airplane(true))));
            assert_eq!(find(d, "Red e internet").1, open("ms-settings:network-status"));
        }
        // Sin radios no hay nada que encender.
        let wired = center();
        assert!(!items(&wired, Dial::More(Tile::Network)).iter().any(|i| i.0 == "Wi-Fi" || i.0 == "Modo avión"));
        let energy = |c: &Center| -> Vec<(String, bool)> {
            items(c, Dial::More(Tile::Energy)).into_iter().take(3).map(|i| (i.0, i.2)).collect()
        };
        let modes = [("Rendimiento", false), ("Equilibrado", true), ("Eficiencia", false)];
        assert_eq!(energy(&c), modes.map(|(t, on)| (t.to_string(), on)));
        let screens: Vec<Option<Do>> = items(&c, Dial::More(Tile::Project)).into_iter().take(4).map(|i| i.1).collect();
        let all = [Screens::First, Screens::Same, Screens::Extend, Screens::Second];
        assert_eq!(screens, all.map(|s| Some(Do::Ask(Ask::Project(s)))));
        assert_eq!(find(Dial::More(Tile::Accessibility), "Lupa").1, Some(Do::Tool("Magnify.exe")));
        // Lo que elija el usuario en el menú también se ve al momento.
        let mut c = full();
        c.choose(&Do::Ask(Ask::Energy(Energy::Saver)), 0.0);
        assert_eq!(energy(&c)[2], ("Eficiencia".into(), true));
    }

    #[test]
    fn todos_los_dibujos_existen() {
        let has = |name: &str| crate::panels::symbol(name).is_some();
        let mut c = full();
        for net in [Link::None, Link::Wire, Link::Wifi, Link::Mobile] {
            c.hear(Tell::Net(Net { link: net, ..Default::default() }), 0.0);
            for b in c.buttons(0.0) {
                assert!(has(b.icon), "{:?}: {}", b.tile, b.icon);
            }
        }
        for tile in Tile::ALL {
            for i in c.menu(Dial::Tile(tile), 0.0) {
                assert!(i.icon.is_empty() || has(i.icon), "{tile:?}: {}", i.icon);
            }
        }
    }

    #[test]
    fn los_botones_se_eligen_con_el_clic_derecho() {
        let mut c = full();
        c.tiles = vec![Tile::Night, Tile::Dark];
        // Todos los botones tienen un menú, y al final siempre está el de elegirlos.
        for tile in Tile::ALL {
            let mut all = c.menu(Dial::Tile(tile), 0.0);
            let last = all.pop().unwrap();
            assert_eq!(last.text, "Elegir los botones", "{tile:?}");
            let menu::Does::More(all) = last.does else { panic!("{last:?}") };
            assert_eq!(all.len(), Tile::ALL.len());
            for (i, t) in all.iter().zip(Tile::ALL) {
                let menu::Does::Switch(on, Do::Tiles(next)) = &i.does else { panic!("{i:?}") };
                assert_eq!((i.text.as_str(), *on), (t.name().0, c.tiles.contains(&t)));
                let expect = match t {
                    Tile::Night => vec![Tile::Dark],
                    Tile::Dark => vec![Tile::Night],
                    _ => vec![Tile::Night, Tile::Dark, t],
                };
                assert_eq!(*next, expect);
            }
        }
    }
}
