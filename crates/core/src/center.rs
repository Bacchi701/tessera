//! Centro de control: qué botones lleva, qué se sabe del equipo y qué hace cada tecla, cada clic y
//! cada arrastre. Cómo se ve está en [`crate::center_view`].
//!
//! Lo que carga componentes pesados de Windows lo hace otro proceso, mientras el panel está
//! abierto: se le pide con [`Ask`] y cuenta con [`Tell`] lo que hay y lo que cambia.

use crate::center_view::Stage;
use crate::command::{Command, Media};
use crate::geom::Dir;
use crate::layout::Layout;
use crate::menu::Item;
use crate::notices::{Note, Notice};
use crate::panels::{Board, Kit};
use crate::reach::{Hand, Key};
use crate::roll::Roll;
use crate::ui::Scene;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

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

    /// Unos cuantos, como se escriben en la configuración.
    pub fn written(all: &[Tile]) -> String {
        format!("{:?}", all.iter().map(|t| format!("{t:?}").to_lowercase()).collect::<Vec<_>>())
    }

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
    /// Lo del panel de los avisos.
    Note(Note),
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

/// Un volumen: de 0 a 100, y si está silenciado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub at: f32,
    pub muted: bool,
}

/// Por dónde sale o entra el sonido.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub chosen: bool,
}

/// Un programa que suena o puede sonar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    /// Lo que lo distingue de los demás. Vacío, los sonidos del sistema.
    pub key: String,
    pub name: String,
    /// De dónde sale su icono.
    pub path: String,
    pub level: Level,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub outputs: Vec<Device>,
    pub voices: Vec<Voice>,
    pub inputs: Vec<Device>,
    /// El micrófono elegido.
    pub mic: Option<Level>,
}

/// Lo que suena, según lo cuenta el programa que lo pone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    /// Cómo se llama el programa.
    pub name: String,
    /// Suena ahora mismo, y no está en pausa.
    pub on: bool,
    /// Se puede pasar a lo siguiente y a lo anterior.
    pub next: bool,
    pub previous: bool,
}

/// De quién es un volumen que no es el general.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Who {
    Mic,
    /// Un programa, por su [`Voice::key`].
    Voice(String),
}

/// Para qué se ha arrancado.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Watch {
    /// Los avisos, y los que ya se sabían: así solo se lee lo que dicen los demás.
    Notices(Vec<Notice>),
    /// El centro de control: el nombre de la pantalla de la que se quiere el brillo, si se quiere, y los
    /// píxeles que mide la carátula.
    Center { screen: Option<String>, cover: u32 },
    /// Solo si queda algún aviso de los que llegaron después de esa hora, contada como lo hace Windows.
    News(i64),
}

/// Lo que se le pide al otro proceso.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// Lo primero: qué tiene que contar.
    Watch(Watch),
    Energy(Energy),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Night(bool),
    Project(Screens),
    /// El brillo de la pantalla, de 0 a 100.
    Light(f32),
    Level(Who, f32),
    /// Silenciar o dejar de silenciar.
    Hush(Who, bool),
    /// La salida o el micrófono que se usan, por su [`Device::id`].
    Output(String),
    Input(String),
    /// A lo que suena.
    Media(Media),
    /// Quitar esos avisos.
    Dismiss(Vec<u32>),
}

/// Lo que hace falta hacer de lo que se ha pedido mientras se hacía otra cosa. De una barra que se
/// arrastra, solo hasta dónde ha llegado.
pub fn latest(asks: Vec<Ask>) -> Vec<Ask> {
    let mut all: Vec<Ask> = vec![];
    for a in asks {
        // Pasar dos canciones son dos, y cada aviso es uno.
        if !matches!(a, Ask::Media(_) | Ask::Dismiss(_)) {
            all.retain(|b| !alike(b, &a));
        }
        all.push(a);
    }
    all
}

/// Lo que mide la carátula en el panel, y lo redondas que lleva las esquinas.
pub const COVER: (f32, f32) = (48.0, 6.0);
/// Lo que mide el icono de un programa que suena.
pub const ICON: f32 = 24.0;

/// La carátula de lo que suena, cuadrada: cuatro bytes por punto, como los quiere Windows, escritos en
/// hexadecimal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    pub side: u32,
    dots: String,
}

/// Los programas por orden, para que no cambien de sitio, y los sonidos del sistema al final.
pub fn in_order(voices: &mut [Voice]) {
    voices.sort_by_cached_key(|v| (v.key.is_empty(), v.name.to_lowercase(), v.key.clone()));
}

impl Cover {
    /// Con las esquinas redondas.
    pub fn new(side: u32, dots: &[u8]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let round = side as f32 * COVER.1 / COVER.0;
        // Lo que se ve de un punto, según lo que le falta hasta el borde más cercano de cada lado.
        let seen = |i: usize| {
            let far = |at: u32| round - 0.5 - at.min(side - 1 - at) as f32;
            let (x, y) = (far(i as u32 % side), far(i as u32 / side));
            if x > 0.0 && y > 0.0 { (round + 0.5 - x.hypot(y)).clamp(0.0, 1.0) } else { 1.0 }
        };
        let all = dots.as_chunks::<4>().0.iter().take((side as usize).pow(2)).enumerate();
        let digits = all.flat_map(|(i, dot)| {
            let seen = seen(i);
            dot.map(|c| (c as f32 * seen).round() as u8)
        });
        let digits = digits.flat_map(|b| [b >> 4, b & 15]);
        Self { side, dots: digits.map(|d| HEX[d as usize] as char).collect() }
    }

    /// Ninguno si no están todos los puntos.
    pub fn dots(&self) -> Option<Vec<u8>> {
        let digit = |c: &u8| (*c as char).to_digit(16);
        let byte = |[high, low]: &[u8; 2]| Some((digit(high)? << 4 | digit(low)?) as u8);
        let long = u64::from(self.side).pow(2).checked_mul(8)?;
        if long == 0 || self.dots.len() as u64 != long {
            return None;
        }
        self.dots.as_bytes().as_chunks().0.iter().map(byte).collect()
    }
}

/// Las veces seguidas que se intenta algo que falla, y lo que se espera tras la primera: tras cada una, el doble.
const TRIES: u32 = 5;
const SOON: Duration = Duration::from_millis(100);

/// Lo que ya se ha contado de lo que suena. La carátula cuesta más que todo lo demás, y solo se abre cuando puede
/// ser otra o cuando falta: puede llegar más tarde que el título.
pub struct Sleeve {
    turned: Arc<AtomicBool>,
    /// De qué es la última que se ha contado, y las veces que queda por intentar abrirla.
    song: Option<[String; 3]>,
    left: u32,
    /// Las veces seguidas que no se ha podido saber lo que suena.
    failed: u32,
}

impl Default for Sleeve {
    fn default() -> Self {
        Self { turned: Arc::new(AtomicBool::new(true)), song: None, left: 0, failed: 0 }
    }
}

impl Sleeve {
    /// Donde se apunta que el programa ha dicho que suena otra cosa.
    pub fn turned(&self) -> Arc<AtomicBool> {
        self.turned.clone()
    }

    /// Lee lo que suena con `read` y lo cuenta; y si hace falta, abre su carátula con `open`. Da por qué falla lo que
    /// ya no se va a volver a intentar.
    pub fn look<T, E>(
        &mut self,
        read: impl FnOnce() -> Result<Option<(Playing, Option<T>)>, E>,
        open: impl FnOnce(T) -> Result<Cover, E>,
        say: &mut dyn FnMut(Tell),
    ) -> Option<E> {
        // Antes de leer: de lo que cambie mientras se lee hay que ocuparse la próxima vez.
        let turned = self.turned.swap(false, Relaxed);
        let now = match read() {
            Ok(now) => now,
            // No por eso ha dejado de sonar: mientras quede alguna vez, sigue lo de antes.
            Err(e) => {
                if turned {
                    self.turned.store(true, Relaxed);
                }
                let is_last = self.failed + 1 == TRIES;
                self.failed = TRIES.min(self.failed + 1);
                if self.failed == TRIES {
                    (self.song, self.left) = (None, 0);
                    say(Tell::Playing(None));
                    say(Tell::Cover(None));
                }
                return is_last.then_some(e);
            }
        };
        self.failed = 0;
        let (playing, picture) = now.unzip();
        let song = playing.as_ref().map(|p| [&p.title, &p.artist, &p.name].map(String::clone));
        let picture = picture.flatten();
        say(Tell::Playing(playing));
        if turned || song != self.song {
            (self.song, self.left) = (song, TRIES);
        } else if self.left == 0 || picture.is_none() {
            return None;
        }
        let Some(picture) = picture else {
            say(Tell::Cover(None));
            return None;
        };
        self.left -= 1;
        match open(picture) {
            Ok(cover) => {
                self.left = 0;
                say(Tell::Cover(Some(cover)));
                None
            }
            Err(e) => {
                say(Tell::Cover(None));
                (self.left == 0).then_some(e)
            }
        }
    }

    /// Dentro de cuánto hay que volver a mirar aunque nadie avise, si algo ha fallado.
    pub fn again(&self) -> Option<Duration> {
        let tried = if self.failed > 0 { self.failed } else { TRIES - self.left };
        (1..TRIES).contains(&tried).then(|| SOON * 2u32.pow(tried - 1))
    }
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
    /// Ninguno si la pantalla no deja cambiarlo.
    Light(Option<f32>),
    Sound(Sound),
    Playing(Option<Playing>),
    /// Aparte, porque llega después y ocupa mucho más.
    Cover(Option<Cover>),
    /// Los avisos que hay. Ninguno si Windows no deja leerlos.
    Notices(Option<Vec<Notice>>),
    /// Queda alguno de los nuevos. Falso también si Windows no deja leerlos.
    News(bool),
    /// Eso no se pudo hacer.
    Failed(Ask),
}

/// Lo último que se supo del equipo. Se guarda lo que casi nunca cambia, y nada de lo que hace quien lo
/// usa.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    #[serde(skip)]
    pub net: Option<Net>,
    pub radios: Radios,
    pub energy: Option<Energy>,
    pub night: Option<bool>,
    pub light: Option<f32>,
    #[serde(skip)]
    pub sound: Sound,
    #[serde(skip)]
    pub playing: Option<Playing>,
}

impl Known {
    /// Lo que sirve para la próxima vez que se abra el panel, hasta que se sepa cómo está todo.
    pub fn kept(&self) -> Known {
        let playing = self.playing.clone().filter(|p| p.on);
        Known { net: self.net.clone(), playing, sound: Sound::default(), ..*self }
    }
}

/// Lo que sabe Tessera por su cuenta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own {
    pub volume: Option<Level>,
    pub dark: bool,
    /// Cómo coloca las ventanas, o que está en pausa. Ninguno si la configuración lo apaga.
    pub tiling: Option<Option<Layout>>,
    /// La barra de Windows está a la vista. Ninguno si Tessera no la esconde.
    pub taskbar: Option<bool>,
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
    /// Lo mismo que pulsar eso en los avisos.
    Note(Note),
    /// El volumen general, de 0 a 100.
    Volume(f32),
    /// Cerrar el panel.
    Close,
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
/// Lo que se tarda en hacer caso otra vez a lo que se cuenta de una barra después de moverla: lo que
/// llega antes es de cuando aún se movía.
const SETTLING: f64 = 0.5;

/// Lo que se ve en el panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Main,
    Sound,
}

/// Una barra, por lo que mueve y no por el sitio en el que está.
#[derive(Clone, Debug, PartialEq)]
enum Bar {
    Volume,
    Light,
    Of(Who),
}

pub struct Center {
    pub spanish: bool,
    pub tiles: Vec<Tile>,
    pub own: Own,
    pub known: Known,
    /// Lo que se ha pedido y aún no ha contado, y desde cuándo.
    wishes: Vec<(Ask, f64)>,
    failed: Option<(Ask, f64)>,
    pub(crate) page: Page,
    /// La barra que se arrastra, y hasta dónde se ha llevado desde el último cuadro, de 0 a 1.
    held: Option<Bar>,
    pulled: Option<(Bar, f32)>,
    /// Dónde empieza y lo que mide esa barra.
    track: (f32, f32),
    /// La carátula de lo que suena, si se tiene ya.
    pub cover: Option<u64>,
    /// Los programas de los que ya se ha buscado el icono, por [`image_of`] su [`Voice::path`], y si lo
    /// tienen.
    pub images: BTreeMap<u64, bool>,
    /// Lo que tiene marcado el teclado.
    pub hand: Hand,
    pub(crate) stage: Stage,
}

/// Con qué nombre se guarda el icono de un programa mientras el panel está abierto.
pub fn image_of(path: &str) -> u64 {
    let mut h = DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    h.finish()
}

/// Los dos piden lo mismo, aunque sea con otro valor.
fn alike(a: &Ask, b: &Ask) -> bool {
    match (a, b) {
        (Ask::Level(a, _), Ask::Level(b, _)) | (Ask::Hush(a, _), Ask::Hush(b, _)) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// La lista con uno elegido, mientras se espera a que Windows cambie.
fn chosen(all: &[Device], wish: Option<String>) -> Vec<Device> {
    let mut all = all.to_vec();
    if let Some(id) = wish.filter(|id| all.iter().any(|d| d.id == *id)) {
        all.iter_mut().for_each(|d| d.chosen = d.id == id);
    }
    all
}

/// Lo mismo cuando cambia lo que suena, si sigue estando.
pub fn follow(d: Dial, was: &Sound, is: &Sound) -> Option<Dial> {
    let device =
        |was: &[Device], is: &[Device], i: usize| is.iter().position(|d| Some(&d.id) == was.get(i).map(|d| &d.id));
    let voice = |i: usize| is.voices.iter().position(|v| Some(&v.key) == was.voices.get(i).map(|v| &v.key));
    Some(match d {
        Dial::Output(i) => Dial::Output(device(&was.outputs, &is.outputs, i)?),
        Dial::Input(i) => Dial::Input(device(&was.inputs, &is.inputs, i)?),
        Dial::Voice(i) => Dial::Voice(voice(i)?),
        Dial::Hush(i) => Dial::Hush(voice(i)?),
        _ => d,
    })
}

/// Una página de la configuración de Windows, o lo que se abra con una dirección.
fn open(target: &str) -> Do {
    Do::Run(Command::Open(target.into()))
}

impl Center {
    pub fn new(spanish: bool, tiles: Vec<Tile>) -> Self {
        let (own, known) = (Own::default(), Known::default());
        Self {
            spanish,
            tiles,
            own,
            known,
            wishes: vec![],
            failed: None,
            page: Page::Main,
            held: None,
            pulled: None,
            track: (0.0, 1.0),
            cover: None,
            images: BTreeMap::new(),
            hand: Hand::default(),
            stage: Stage::default(),
        }
    }

    fn say(&self, es: &str, en: &str) -> String {
        if self.spanish { es.into() } else { en.into() }
    }

    fn named(&self, (es, en): (&str, &str)) -> String {
        self.say(es, en)
    }

    /// Lo que se ha pedido, mientras se espera a que Windows lo haga.
    fn wish<T>(&self, now: f64, of: impl Fn(&Ask) -> Option<T>) -> Option<T> {
        let waits = |a: &Ask, at: f64| match a {
            Ask::Light(_) => self.held == Some(Bar::Light) || now - at < SETTLING,
            Ask::Level(who, _) => self.held == Some(Bar::Of(who.clone())) || now - at < SETTLING,
            _ => now - at < PATIENCE,
        };
        self.wishes.iter().filter(|(a, at)| waits(a, *at)).find_map(|(a, _)| of(a))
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

    /// Lo que se le ha pedido no se pudo hacer, y aún hay que decirlo.
    pub fn refused(&self, a: &Ask, now: f64) -> bool {
        self.failed.as_ref().is_some_and(|(f, at)| f == a && now - at < PATIENCE)
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// De dónde sale el icono que falta, si se ve uno de un programa que aún no lo tiene.
    pub fn lacks(&self) -> Option<&str> {
        let mut all = self.known.sound.voices.iter().map(|v| v.path.as_str());
        all.find(|p| self.page == Page::Sound && !p.is_empty() && !self.images.contains_key(&image_of(p)))
    }

    /// Las salidas de sonido y los micrófonos, con el elegido.
    pub fn outputs(&self, now: f64) -> Vec<Device> {
        let wish = self.wish(now, |a| if let Ask::Output(id) = a { Some(id.clone()) } else { None });
        chosen(&self.known.sound.outputs, wish)
    }

    pub fn inputs(&self, now: f64) -> Vec<Device> {
        let wish = self.wish(now, |a| if let Ask::Input(id) = a { Some(id.clone()) } else { None });
        chosen(&self.known.sound.inputs, wish)
    }

    /// La barra que hay ahora en ese sitio.
    fn bar(&self, d: Dial) -> Option<Bar> {
        Some(match d {
            Dial::Volume => Bar::Volume,
            Dial::Light => Bar::Light,
            Dial::Mic | Dial::HushMic => Bar::Of(Who::Mic),
            Dial::Voice(i) | Dial::Hush(i) => Bar::Of(Who::Voice(self.known.sound.voices.get(i)?.key.clone())),
            _ => return None,
        })
    }

    /// Lo que enseña una barra, si la hay.
    pub fn level(&self, d: Dial, now: f64) -> Option<Level> {
        self.shows(&self.bar(d)?, now)
    }

    fn shows(&self, b: &Bar, now: f64) -> Option<Level> {
        let who = match b {
            Bar::Volume => return self.own.volume,
            Bar::Light => {
                let wish = self.wish(now, |a| if let Ask::Light(v) = a { Some(*v) } else { None });
                return self.known.light.map(|at| Level { at: wish.unwrap_or(at), muted: false });
            }
            Bar::Of(who) => who,
        };
        let sound = &self.known.sound;
        let is = match who {
            Who::Mic => sound.mic?,
            Who::Voice(key) => sound.voices.iter().find(|v| v.key == *key)?.level,
        };
        let at = self.wish(now, |a| if let Ask::Level(w, v) = a { (w == who).then_some(*v) } else { None });
        let muted = self.wish(now, |a| if let Ask::Hush(w, on) = a { (w == who).then_some(*on) } else { None });
        Some(Level { at: at.unwrap_or(is.at), muted: muted.unwrap_or(is.muted && at.is_none()) })
    }

    /// Lleva una barra a un sitio, si no está ya en él. Mover el volumen quita el silencio.
    fn turn(&mut self, b: &Bar, to: f32, now: f64) -> Vec<Do> {
        let to = (to.clamp(0.0, 100.0) * 10.0).round() / 10.0;
        let next = Level { at: to, muted: false };
        if self.shows(b, now).is_none_or(|is| is == next) {
            return vec![];
        }
        let does = match b {
            Bar::Volume => {
                self.own.volume = Some(next);
                Do::Volume(to)
            }
            Bar::Light => Do::Ask(Ask::Light(to)),
            Bar::Of(who) => {
                self.wishes.retain(|(a, _)| !matches!(a, Ask::Hush(w, _) if w == who));
                Do::Ask(Ask::Level(who.clone(), to))
            }
        };
        self.choose(&does, now);
        vec![does]
    }

    /// Se pulsa a esa altura de algo, de 0 a 1. Devuelve si es una barra y se va a arrastrar.
    pub fn press(&mut self, d: Dial, along: f32, now: f64) -> bool {
        let bar = matches!(d, Dial::Volume | Dial::Light | Dial::Mic | Dial::Voice(_)).then(|| self.bar(d)).flatten();
        let Some(bar) = bar.filter(|b| self.shows(b, now).is_some()) else { return false };
        (self.held, self.pulled) = (Some(bar.clone()), Some((bar, along)));
        true
    }

    /// El puntero ha llevado la barra hasta ahí.
    pub fn pull(&mut self, along: f32) {
        self.pulled = self.held.clone().map(|b| (b, along)).or(self.pulled.take());
    }

    /// Se está arrastrando una barra.
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Con una barra marcada, lo que cambian las teclas.
    fn nudge(&mut self, d: Dial, k: Key, now: f64) -> Option<Vec<Do>> {
        let bar = matches!(d, Dial::Volume | Dial::Light | Dial::Mic | Dial::Voice(_)).then(|| self.bar(d))??;
        let at = self.shows(&bar, now)?.at;
        let small = if bar == Bar::Light { 5.0 } else { 2.0 };
        let to = match k {
            Key::Go(Dir::Left) => at - small,
            Key::Go(Dir::Right) => at + small,
            Key::PageUp => at + 10.0,
            Key::PageDown => at - 10.0,
            Key::Home => 0.0,
            Key::End => 100.0,
            _ => return None,
        };
        Some(self.turn(&bar, to.round(), now))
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
            Tile::Tiling => match self.own.tiling? {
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
            Tile::Taskbar => (String::new(), self.own.taskbar?),
            _ => nothing,
        };
        let failed = self.failed.as_ref().filter(|(_, at)| now - at < PATIENCE);
        let failed = failed.is_some_and(|(a, _)| self.whose(a) == Some(tile));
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
            _ => return None,
        };
        let network = matches!(own, Tile::Wifi | Tile::Airplane).then_some(Tile::Network);
        [Some(own), network].into_iter().flatten().find(|t| self.tiles.contains(t))
    }

    fn does(&self, tile: Tile, now: f64) -> Do {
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

    /// El menú de lo que no es un botón.
    fn extras(&self, d: Dial, now: f64) -> Vec<Item<Do>> {
        let page = |icon, es, en, target| Item::new(icon, self.say(es, en), open(target));
        let mute = |on, does| Item::switch("mute", self.say("Silenciar", "Mute"), on, does);
        let sound = page("volume", "Configuración de sonido", "Sound settings", "ms-settings:sound");
        let mixer = page("mixer", "Mezclador de volumen", "Volume mixer", "ms-settings:apps-volume");
        let is = self.level(d, now);
        let own = match self.bar(d) {
            Some(Bar::Of(who)) => is.map(|l| mute(l.muted, Do::Ask(Ask::Hush(who, !l.muted)))),
            _ => None,
        };
        match d {
            Dial::Volume | Dial::Mute | Dial::Mixer => {
                let own = self.own.volume.map(|l| mute(l.muted, Do::Run(Command::Mute)));
                own.into_iter().chain([mixer, sound]).collect()
            }
            Dial::Output(_) => vec![mixer, sound],
            Dial::Voice(_) | Dial::Hush(_) => own.into_iter().chain([mixer, sound]).collect(),
            Dial::Mic | Dial::HushMic | Dial::Input(_) => {
                let privacy = "ms-settings:privacy-microphone";
                let who = page("microphone", "Qué programas lo usan", "Which apps can use it", privacy);
                own.into_iter().chain([who, sound]).collect()
            }
            Dial::Light => vec![page("desktop", "Pantalla", "Display", "ms-settings:display")],
            Dial::Battery => vec![page("battery", "Energía y batería", "Power and battery", "ms-settings:powersleep")],
            Dial::Tasks => {
                vec![Item::new("tasks", self.say("Administrador de tareas", "Task Manager"), Do::Tool(TASKS))]
            }
            _ => vec![],
        }
    }
}

impl Board for Center {
    fn draw(&mut self, k: &Kit) -> ((f32, f32), Scene) {
        self.show(k)
    }

    fn hand(&mut self) -> &mut Hand {
        &mut self.hand
    }

    /// La lista de la página que se ve.
    fn list(&mut self) -> &mut Roll {
        match self.page {
            Page::Main => &mut self.stage.tiles,
            Page::Sound => &mut self.stage.sound,
        }
    }

    fn hear(&mut self, t: Tell, now: f64) {
        match t {
            Tell::Net(n) => self.known.net = Some(n),
            Tell::Radios(r) => self.known.radios = r,
            Tell::Energy(e) => self.known.energy = e,
            Tell::Night(on) => self.known.night = on,
            Tell::Light(at) => self.known.light = at,
            Tell::Sound(mut s) => {
                // Los del sistema no son de ningún programa.
                let name = self.say("Sonidos del sistema", "System sounds");
                s.voices.iter_mut().filter(|v| v.key.is_empty()).for_each(|v| v.name.clone_from(&name));
                self.hand.follow(|d| follow(d, &self.known.sound, &s));
                self.known.sound = s;
            }
            Tell::Playing(p) => self.known.playing = p,
            Tell::Notices(_) | Tell::News(_) | Tell::Cover(_) => return,
            Tell::Failed(a) => {
                self.wishes.retain(|(w, _)| !alike(w, &a));
                self.failed = Some((a, now));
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
            Ask::Output(id) => k.sound.outputs.iter().any(|d| d.id == *id && !d.chosen),
            Ask::Input(id) => k.sound.inputs.iter().any(|d| d.id == *id && !d.chosen),
            Ask::Hush(Who::Mic, on) => k.sound.mic.is_some_and(|m| m.muted != *on),
            Ask::Hush(Who::Voice(key), on) => k.sound.voices.iter().any(|v| v.key == *key && v.level.muted != *on),
            // Lo que cuentan de una barra puede ser de por donde ha pasado: se espera un rato.
            Ask::Light(_) | Ask::Level(..) => true,
            Ask::Watch(_) | Ask::Project(_) | Ask::Media(_) | Ask::Dismiss(_) => false,
        });
    }

    fn click(&mut self, d: Dial, now: f64) -> Vec<Do> {
        let does = match d {
            Dial::Tile(tile) => self.does(tile, now),
            Dial::More(_) => Do::Menu(d),
            Dial::Mixer | Dial::Back => {
                self.page = if d == Dial::Mixer { Page::Sound } else { Page::Main };
                return vec![];
            }
            Dial::Mute => Do::Run(Command::Mute),
            Dial::Hush(_) | Dial::HushMic => match (self.bar(d), self.level(d, now)) {
                (Some(Bar::Of(who)), Some(is)) => Do::Ask(Ask::Hush(who, !is.muted)),
                _ => return vec![],
            },
            Dial::Output(i) => match self.outputs(now).get(i).filter(|d| !d.chosen) {
                Some(d) => Do::Ask(Ask::Output(d.id.clone())),
                None => return vec![],
            },
            Dial::Input(i) => match self.inputs(now).get(i).filter(|d| !d.chosen) {
                Some(d) => Do::Ask(Ask::Input(d.id.clone())),
                None => return vec![],
            },
            Dial::Media(what) => Do::Ask(Ask::Media(what)),
            Dial::Tasks => Do::Tool(TASKS),
            Dial::Battery => open("ms-settings:powersleep"),
            Dial::Sound => open("ms-settings:sound"),
            Dial::Settings => open("ms-settings:"),
            Dial::Volume | Dial::Light | Dial::Voice(_) | Dial::Mic | Dial::Note(_) => return vec![],
        };
        self.choose(&does, now);
        vec![does]
    }

    /// Se enseña como si ya estuviera hecho.
    fn choose(&mut self, d: &Do, now: f64) {
        let Do::Ask(a) = d else { return };
        self.wishes.retain(|(w, _)| !alike(w, a));
        self.wishes.push((a.clone(), now));
        // Al intentarlo otra vez, o al pedir otra cosa al mismo botón, deja de decirse que no se pudo.
        let same = |f: &Ask| alike(f, a) || self.whose(f).is_some_and(|t| Some(t) == self.whose(a));
        if self.failed.as_ref().is_some_and(|(f, _)| same(f)) {
            self.failed = None;
        }
    }

    /// Con el clic derecho en un botón, también elegir cuáles salen. Lo del mosaico lo pone Tessera,
    /// que es de quien es.
    fn menu(&self, d: Dial, now: f64) -> Vec<Item<Do>> {
        let (Dial::Tile(tile) | Dial::More(tile)) = d else { return self.extras(d, now) };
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

    fn there(&self, d: Dial, now: f64) -> bool {
        match d {
            Dial::Tile(t) | Dial::More(t) => self.button(t, now).is_some(),
            Dial::Light | Dial::Mic | Dial::HushMic | Dial::Voice(_) | Dial::Hush(_) => self.level(d, now).is_some(),
            _ => true,
        }
    }

    /// Moverse por lo que hay, pulsarlo o cambiar la barra que esté marcada.
    fn key(&mut self, k: Key, now: f64, moves: bool) -> Vec<Do> {
        let sound = self.page == Page::Sound;
        match (k, self.hand.on) {
            (Key::Escape | Key::Back, _) if sound => {
                (self.page, self.hand.on) = (Page::Main, Some(Dial::Mixer));
                return vec![];
            }
            (Key::Escape, _) => return vec![Do::Close],
            (Key::Back, _) => return vec![],
            (Key::More, Some(d)) => return vec![Do::Menu(d)],
            (Key::Act, Some(d)) => {
                let does = self.click(d, now);
                if sound != (self.page == Page::Sound) {
                    self.hand.on = Some(if sound { Dial::Mixer } else { Dial::Back });
                }
                return does;
            }
            _ => {}
        }
        if let Some(does) = self.hand.on.and_then(|d| self.nudge(d, k, now)) {
            return does;
        }
        if let Some((top, bottom)) = self.hand.go(k) {
            self.list().reveal(top, bottom, now, moves);
        }
        vec![]
    }

    /// Desplaza la lista que tenga debajo y, si no hay ninguna, cambia el brillo o el volumen.
    fn wheel(&mut self, turns: f32, lines: f32, s: &Scene, at: (f32, f32), now: f64, moves: bool) -> Vec<Do> {
        let list = s.hits.iter().find_map(|h| h.within).filter(|l| l.long > l.clip.h);
        if self.page == Page::Sound || list.is_some_and(|l| l.clip.contains(at.0, at.1)) {
            self.list().wheel(turns, lines, now, moves);
            return vec![];
        }
        let over = s.at(at.0, at.1).map(|i| &s.hits[i].command);
        let light = over == Some(&Command::Dial(Dial::Light));
        let (bar, by) = if light { (Bar::Light, 5.0) } else { (Bar::Volume, 2.0) };
        let Some(is) = self.shows(&bar, now) else { return vec![] };
        self.turn(&bar, is.at + turns * by, now)
    }

    /// Para arrastrar una barra o la marca de la lista.
    fn grab(&mut self, s: &Scene, at: (f32, f32), now: f64, moves: bool) -> bool {
        if let Some((d, r)) = s.at(at.0, at.1).map(|i| &s.hits[i]).and_then(|h| Some((h.dial()?, h.rect))) {
            self.track = (r.x, r.w.max(1.0));
            return self.press(d, (at.0 - r.x) / self.track.1, now);
        }
        self.list().grab(s, at, now, moves)
    }

    fn drag(&mut self, s: &Scene, at: (f32, f32), now: f64) {
        if self.held() {
            self.pull((at.0 - self.track.0) / self.track.1);
        }
        self.list().drag(s, at, now);
    }

    fn release(&mut self, now: f64) {
        self.stage.tiles.release();
        self.stage.sound.release();
        let Some(b) = self.held.take() else { return };
        // Desde ahora cuenta lo que tarda en hacerse caso a lo que llega.
        for (a, at) in &mut self.wishes {
            let same = match a {
                Ask::Light(_) => b == Bar::Light,
                Ask::Level(who, _) => b == Bar::Of(who.clone()),
                _ => false,
            };
            if same {
                *at = now;
            }
        }
    }

    /// Lo que se arrastra se pide una vez en cada cuadro y no con cada aviso del ratón, que con
    /// algunos son mil por segundo.
    fn step(&mut self, now: f64) -> Vec<Do> {
        match self.pulled.take() {
            Some((b, along)) => self.turn(&b, along * 100.0, now),
            None => vec![],
        }
    }

    fn stirs(&self) -> bool {
        self.pulled.is_some() || self.stage.moving
    }

    fn rolls(&self) -> bool {
        match self.page {
            Page::Main => self.stage.tiles.slides(),
            Page::Sound => self.stage.sound.slides(),
        }
    }
}

const NIGHT: &str = "ms-settings:nightlight";
const HOTSPOT: &str = "ms-settings:network-mobilehotspot";
const CAPTIONS: &str = "LiveCaptions.exe";
const TASKS: &str = "Taskmgr.exe";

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
    pub fn full() -> Center {
        let mut c = center();
        c.own = Own {
            volume: Some(Level { at: 40.0, muted: false }),
            dark: true,
            tiling: Some(Some(Layout::Grid)),
            taskbar: Some(false),
            ..Default::default()
        };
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
    fn de_lo_que_se_pide_muchas_veces_vale_lo_ultimo() {
        let voice = |key: &str, at| Ask::Level(Who::Voice(key.into()), at);
        let asks = vec![
            Ask::Light(10.0),
            voice("a", 1.0),
            Ask::Media(Media::Next),
            Ask::Light(20.0),
            Ask::Dismiss(vec![1]),
            voice("b", 2.0),
            voice("a", 3.0),
            Ask::Wifi(false),
            Ask::Hush(Who::Mic, true),
            Ask::Media(Media::Next),
            Ask::Dismiss(vec![2]),
            Ask::Hush(Who::Mic, false),
            Ask::Level(Who::Mic, 4.0),
        ];
        // Pasar dos canciones son dos, y cada aviso es uno.
        let want = [
            Ask::Media(Media::Next),
            Ask::Light(20.0),
            Ask::Dismiss(vec![1]),
            voice("b", 2.0),
            voice("a", 3.0),
            Ask::Wifi(false),
            Ask::Media(Media::Next),
            Ask::Dismiss(vec![2]),
            Ask::Hush(Who::Mic, false),
            Ask::Level(Who::Mic, 4.0),
        ];
        assert_eq!(latest(asks), want);
        assert_eq!(latest(vec![]), []);
        // Ajustar el volumen quita el silencio: el orden entre los dos cuenta.
        let both = [Ask::Level(Who::Mic, 4.0), Ask::Hush(Who::Mic, true)];
        assert_eq!(latest(both.to_vec()), both);
    }

    /// Lo que suena, de mentira: el título y el número de su carátula. Las que pasan de 90 no se dejan abrir.
    #[derive(Default)]
    struct Disc {
        sleeve: Sleeve,
        opened: usize,
        /// Lo que ha dado por perdido la última vez.
        lost: Option<&'static str>,
    }

    type Now<'a> = Option<(&'a str, Option<u32>)>;

    impl Disc {
        /// El programa dice que suena otra cosa.
        fn turn(&self) {
            self.sleeve.turned().store(true, Relaxed);
        }

        /// Lo que cuenta: el título, y detrás la carátula si dice algo de ella.
        fn look(&mut self, now: Now) -> String {
            self.look_and(Ok(now), |_| {})
        }

        /// Windows no contesta.
        fn fails(&mut self) -> String {
            self.look_and(Err("no contesta"), |_| {})
        }

        /// Cuándo hay que volver a mirar, en milésimas.
        fn again(&self) -> Option<u128> {
            self.sleeve.again().map(|t| t.as_millis())
        }

        /// Lo mismo, y `f` pasa después de leer y antes de contarlo.
        fn look_and(&mut self, now: Result<Now, &'static str>, f: impl FnOnce(&AtomicBool)) -> String {
            let (mut said, turned) = (String::new(), self.sleeve.turned());
            let read = || {
                f(&turned);
                let song = |title: &str| Playing { title: title.into(), ..Default::default() };
                now.map(|n| n.map(|(title, picture)| (song(title), picture)))
            };
            let open = |side| {
                self.opened += 1;
                if side <= 90 { Ok(Cover { side, ..Default::default() }) } else { Err("no se abre") }
            };
            self.lost = self.sleeve.look(read, open, &mut |t| match t {
                Tell::Playing(p) => said += &p.map_or("-".into(), |p| p.title),
                Tell::Cover(c) => said += &c.map_or(" -".into(), |c| format!(" {}", c.side)),
                t => panic!("{t:?}"),
            });
            said
        }
    }

    #[test]
    fn la_caratula_solo_se_abre_cuando_puede_ser_otra() {
        let mut d = Disc::default();
        assert_eq!(d.look(None), "- -", "al empezar no se sabe ni que no hay");
        assert_eq!((d.look(None).as_str(), d.again()), ("-", None));
        let one = Some(("Una", Some(1)));
        assert_eq!([d.look(one), d.look(one)], ["Una 1", "Una"]);
        assert_eq!(d.again(), None);
        assert_eq!([d.look(Some(("Otra", None))), d.look(Some(("Otra", None)))], ["Otra -", "Otra"]);
        assert_eq!(d.again(), None, "la que no tiene no falta");
        // La misma canción con otra imagen: avisa el programa.
        let changed = Some(("Una", Some(2)));
        assert_eq!([d.look(one), d.look(changed)], ["Una 1", "Una"]);
        d.turn();
        assert_eq!([d.look(changed), d.look(changed), d.look(None)], ["Una 2", "Una", "- -"]);
        assert_eq!(d.opened, 3);
    }

    /// Los navegadores dicen primero el título, y la carátula un instante después: puede ser justo entonces.
    #[test]
    fn la_caratula_que_llega_mientras_se_mira() {
        let mut d = Disc::default();
        d.look(None);
        let turn = |turned: &AtomicBool| turned.store(true, Relaxed);
        assert_eq!(d.look_and(Ok(Some(("Una", None))), turn), "Una -");
        assert_eq!(d.look(Some(("Una", Some(1)))), "Una 1");
        // O seguir un momento la de antes.
        assert_eq!(d.look_and(Ok(Some(("Otra", Some(1)))), turn), "Otra 1");
        assert_eq!(d.look(Some(("Otra", Some(2)))), "Otra 2");
    }

    #[test]
    fn la_caratula_que_falta_se_vuelve_a_buscar() {
        let mut d = Disc::default();
        d.look(None);
        // Aunque nadie avise de que ya está.
        assert_eq!([d.look(Some(("Una", None))), d.look(Some(("Una", Some(1))))], ["Una -", "Una 1"]);
        // La que no se deja abrir, unas cuantas veces, cada vez más tarde; y no más hasta que cambie algo.
        let broken = Some(("Rota", Some(91)));
        d.opened = 0;
        for again in [Some(100), Some(200), Some(400), Some(800), None] {
            assert_eq!((d.look(broken).as_str(), d.again()), ("Rota -", again));
            assert_eq!(d.lost, again.is_none().then_some("no se abre"), "se dice una vez, cuando ya no hay más");
        }
        assert_eq!((d.look(broken).as_str(), d.opened, d.again(), d.lost), ("Rota", 5, None, None));
        d.turn();
        assert_eq!((d.look(broken).as_str(), d.again()), ("Rota -", Some(100)));
        assert_eq!((d.look(Some(("Rota", Some(3)))).as_str(), d.again()), ("Rota 3", None));
    }

    /// Windows puede no contestar a la primera, y no por eso ha dejado de sonar.
    #[test]
    fn lo_que_suena_y_no_se_puede_leer() {
        let (mut d, one) = (Disc::default(), Some(("Una", Some(1))));
        assert_eq!((d.again(), d.fails().as_str(), d.again()), (None, "", Some(100)), "tampoco al empezar");
        assert_eq!((d.look(one).as_str(), d.fails().as_str(), d.again()), ("Una 1", "", Some(100)));
        assert_eq!((d.look(one).as_str(), d.again(), d.opened), ("Una", None, 1), "la carátula era la misma");
        // Si justo entonces había cambiado, no se olvida.
        d.turn();
        assert_eq!((d.fails(), d.look(Some(("Una", Some(2))))), (String::new(), "Una 2".into()));
        // Si sigue sin contestar se da por callado, y se dice una vez; pero se sigue mirando.
        for again in [Some(100), Some(200), Some(400), Some(800)] {
            assert_eq!((d.fails().as_str(), d.again(), d.lost), ("", again, None));
        }
        assert_eq!((d.fails().as_str(), d.again(), d.lost), ("- -", None, Some("no contesta")));
        assert_eq!((d.fails().as_str(), d.again(), d.lost), ("- -", None, None));
        assert_eq!((d.look(Some(("Una", Some(2)))).as_str(), d.again()), ("Una 2", None));
        // Y vuelve a haber las mismas veces.
        assert_eq!((d.fails().as_str(), d.again()), ("", Some(100)));
    }

    /// Una carátula que no se abre no quita que se vuelva a preguntar por lo que suena.
    #[test]
    fn sin_caratula_y_sin_que_conteste() {
        let (mut d, broken) = (Disc::default(), Some(("Rota", Some(91))));
        assert_eq!([d.look(broken), d.look(broken), d.fails()], ["Rota -", "Rota -", ""]);
        assert_eq!(d.again(), Some(100));
        assert_eq!((d.look(broken).as_str(), d.again()), ("Rota -", Some(400)), "sigue por donde iba");
        (0..3).for_each(|_| _ = d.look(broken));
        assert_eq!((d.fails().as_str(), d.again()), ("", Some(100)));
        assert_eq!((d.look(broken).as_str(), d.again()), ("Rota", None));
        // La que se estaba intentando abrir se olvida al darlo todo por perdido.
        d.turn();
        d.look(broken);
        (0..5).for_each(|_| _ = d.fails());
        assert_eq!((d.look(None).as_str(), d.again()), ("-", None));
    }

    #[test]
    fn la_caratula_va_y_vuelve() {
        let dots: Vec<u8> = (0..3 * 3 * 4).map(|i| (i * 7) as u8).collect();
        let c = Cover::new(3, &dots);
        let back = c.dots().unwrap();
        assert_eq!((back.len(), &back[16..20]), (36, &dots[16..20]), "la de en medio no cambia");
        assert_eq!(c.dots.len(), 72);
        // Con las esquinas redondas, como el hueco en el que va, y lo demás igual.
        let big = Cover::new(96, &[200; 96 * 96 * 4]).dots().unwrap();
        let at = |x: usize, y: usize| big[(y * 96 + x) * 4..][..4].to_vec();
        for (x, y) in [(0, 0), (95, 0), (0, 95), (95, 95)] {
            assert_eq!(at(x, y), [0; 4], "{x},{y}");
        }
        for (x, y) in [(12, 0), (83, 0), (0, 12), (95, 83), (4, 4), (48, 48)] {
            assert_eq!(at(x, y), [200; 4], "{x},{y}");
        }
        let edge = at(5, 1);
        assert!(edge[0] > 0 && edge[0] < 200 && edge.iter().all(|c| *c == edge[0]), "{edge:?}");
        assert!((0..96).all(|i| at(i, 3) == at(95 - i, 3) && at(i, 3) == at(3, i) && at(i, 3) == at(i, 92)));
        // Con menos puntos de los que dice, o con algo que no son puntos, no es una carátula.
        for (side, text) in
            [(3, &c.dots[..70]), (4, &c.dots[..]), (1, "0011223g"), (1, "+1223344"), (1, "ñandúes"), (0, "")]
        {
            assert_eq!(Cover { side, dots: text.into() }.dots(), None, "{side} {text}");
        }
        assert_eq!(Cover { side: u32::MAX, dots: String::new() }.dots(), None);
    }

    #[test]
    fn lo_que_este_equipo_no_tiene_no_sale() {
        let c = center();
        let tiles: Vec<Tile> = c.buttons(0.0).iter().map(|b| b.tile).collect();
        // El de la barra de Windows solo está si Tessera la esconde, y el del mosaico si la configuración
        // no lo apaga: si no, no harían nada.
        for gone in [Tile::Wifi, Tile::Bluetooth, Tile::Airplane, Tile::Energy, Tile::Taskbar, Tile::Tiling] {
            assert!(!tiles.contains(&gone), "{gone:?}");
        }
        assert_eq!(tiles.len(), Tile::ALL.len() - 6);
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
    fn de_una_vez_a_otra_se_recuerda_lo_que_tiene_el_equipo() {
        let mut c = loaded();
        let song = |on| Playing { title: "Una canción".into(), on, ..Default::default() };
        c.hear(Tell::Playing(Some(song(true))), 0.0);
        // Con lo que ya se sabía, el panel sale con todo en su sitio desde el principio. Lo que suena, solo
        // si sonaba; y quién usa el sonido no hace falta hasta que se mira.
        let kept = c.known.kept();
        assert_eq!(kept, Known { sound: Sound::default(), ..c.known.clone() });
        c.hear(Tell::Playing(Some(song(false))), 0.0);
        assert_eq!(c.known.kept(), Known { playing: None, ..kept.clone() });
        // En el disco no queda nada de lo que suena ni de a qué red se conecta.
        let text = toml::to_string(&c.known).unwrap();
        let back: Known = toml::from_str(&text).unwrap();
        assert_eq!(back, Known { net: None, playing: None, ..kept });
        assert!(!text.contains("Casa") && !text.contains("canción") && !text.contains("Programa"), "{text}");
        // De un archivo roto o de otra versión, lo que se entienda.
        assert_eq!(toml::from_str::<Known>("otra = 1\nlight = 30.0").unwrap().light, Some(30.0));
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
        c.own.tiling = Some(None);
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
    fn lo_que_windows_ya_ha_hecho_deja_de_esperarse() {
        // Cómo está algo antes de pedirlo y después: lo que se cuenta y lo que se ve.
        let radios =
            |wifi, bluetooth| Tell::Radios(Radios { wifi: Some(wifi), bluetooth: Some(bluetooth), mobile: None });
        let sound = |change: &dyn Fn(&mut Sound)| {
            let mut s = noisy();
            change(&mut s);
            Tell::Sound(s)
        };
        let mute = |l: &mut Level| l.muted = true;
        let muted = |c: &Center, d| c.level(d, 100.0).unwrap().muted.to_string();
        let chosen = |all: Vec<Device>| all.into_iter().filter(|d| d.chosen).map(|d| d.id).collect::<String>();
        type See<'a> = &'a dyn Fn(&Center) -> String;
        let cases: [(Ask, Tell, Tell, See); 9] = [
            (Ask::Wifi(false), radios(true, false), radios(false, false), &|c| says(c, Tile::Wifi, 100.0).0),
            (Ask::Bluetooth(true), radios(true, false), radios(true, true), &|c| says(c, Tile::Bluetooth, 100.0).0),
            (Ask::Airplane(true), radios(true, false), radios(false, false), &|c| says(c, Tile::Airplane, 100.0).0),
            (Ask::Energy(Energy::Best), Tell::Energy(Some(Energy::Balanced)), Tell::Energy(Some(Energy::Best)), &|c| {
                says(c, Tile::Energy, 100.0).0
            }),
            (Ask::Night(true), Tell::Night(Some(false)), Tell::Night(Some(true)), &|c| says(c, Tile::Night, 100.0).0),
            (
                Ask::Output("b".into()),
                Tell::Sound(noisy()),
                sound(&|s| s.outputs.iter_mut().for_each(|d| d.chosen = !d.chosen)),
                &|c| chosen(c.outputs(100.0)),
            ),
            (
                Ask::Input("n".into()),
                Tell::Sound(noisy()),
                sound(&|s| s.inputs.iter_mut().for_each(|d| d.chosen = !d.chosen)),
                &|c| chosen(c.inputs(100.0)),
            ),
            (Ask::Hush(Who::Mic, true), Tell::Sound(noisy()), sound(&|s| s.mic.iter_mut().for_each(mute)), &|c| {
                muted(c, Dial::Mic)
            }),
            (
                Ask::Hush(Who::Voice("dos".into()), true),
                Tell::Sound(noisy()),
                sound(&|s| mute(&mut s.voices[1].level)),
                &|c| muted(c, Dial::Voice(1)),
            ),
        ];
        for (ask, before, after, see) in cases {
            let mut c = loaded();
            let was = see(&c);
            c.choose(&Do::Ask(ask.clone()), 99.0);
            let wished = see(&c);
            assert_ne!(was, wished, "{ask:?}");
            // Lo que cuente de otra cosa, o de cómo estaba, no lo devuelve a su sitio.
            c.hear(Tell::Net(Net::default()), 99.1);
            c.hear(before.clone(), 99.2);
            assert_eq!(see(&c), wished, "{ask:?}");
            // Una vez hecho, si alguien lo cambia fuera se ve al momento.
            c.hear(after, 99.3);
            assert_eq!(see(&c), wished, "{ask:?}");
            c.hear(before, 99.4);
            assert_eq!(see(&c), was, "{ask:?}");
        }
        // Lo que se pide de un programa no quita lo que se ha pedido de otro.
        let mut c = loaded();
        for (key, at) in [("uno", 10.0), ("tres", 30.0)] {
            c.choose(&Do::Ask(Ask::Level(Who::Voice(key.into()), at)), 100.0);
            c.choose(&Do::Ask(Ask::Hush(Who::Voice(key.into()), true)), 100.0);
        }
        let level = |c: &Center, i| c.level(Dial::Voice(i), 100.0);
        assert_eq!(level(&c, 0), Some(Level { at: 10.0, muted: true }));
        assert_eq!((level(&c, 1), level(&c, 2)), (loud(50.0), Some(Level { at: 30.0, muted: true })));
        // Lo pedido que ya no está tampoco cambia lo que hay.
        c.choose(&Do::Ask(Ask::Output("z".into())), 100.0);
        assert_eq!(chosen(c.outputs(100.0)), "a");
    }

    #[test]
    fn el_nombre_de_un_icono_no_mira_las_mayusculas() {
        assert_eq!(image_of("C:\\Uno\\Chat.EXE"), image_of("c:\\uno\\chat.exe"));
        assert_ne!(image_of("C:\\Uno\\Chat.exe"), image_of("C:\\Dos\\Chat.exe"));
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
        // También al pedirle otra cosa al mismo botón, y no a otro.
        let mut c = with_tiles(&[Tile::Network, Tile::Night]);
        let failed = |c: &Center| c.buttons(100.0).iter().map(|b| b.failed).collect::<Vec<_>>();
        c.hear(Tell::Failed(Ask::Wifi(false)), 99.0);
        assert_eq!(failed(&c), [true, false]);
        c.choose(&Do::Ask(Ask::Night(true)), 99.5);
        c.choose(&Do::Ask(Ask::Media(Media::Next)), 99.5);
        assert_eq!(failed(&c), [true, false]);
        c.choose(&Do::Ask(Ask::Airplane(true)), 99.5);
        assert_eq!(failed(&c), [false, false]);
    }

    fn with_tiles(tiles: &[Tile]) -> Center {
        Center { tiles: tiles.into(), ..full() }
    }

    #[test]
    fn mover_una_barra_no_alarga_lo_demas_que_se_espera() {
        let mut c = loaded();
        c.click(Dial::Tile(Tile::Wifi), 1.0);
        c.press(Dial::Light, 0.1, 5.0);
        c.release(5.5);
        assert_eq!((c.wifi(0.9 + PATIENCE), c.wifi(1.1 + PATIENCE)), (Some(false), Some(true)));
    }

    #[test]
    fn lo_que_no_es_del_boton_va_aparte_en_su_menu() {
        let c = full();
        for (tile, own) in [(Tile::Energy, 3), (Tile::Dark, 0)] {
            let all = c.menu(Dial::Tile(tile), 0.0);
            let lines: Vec<usize> = (0..all.len()).filter(|i| matches!(all[*i].does, menu::Does::Line)).collect();
            assert_eq!(lines.last(), Some(&(all.len() - 2)), "{tile:?}: el de elegir los botones");
            assert!(own == 0 || lines[0] == own, "{tile:?}: {lines:?}");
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
        assert_eq!(find(Dial::More(Tile::Energy), "Energía y suspensión").1, open("ms-settings:powersleep"));
        // Lo que se enciende y se apaga pide lo contrario de lo que hay.
        for (tile, on, off) in [
            (Tile::Bluetooth, Ask::Bluetooth(true), Ask::Bluetooth(false)),
            (Tile::Night, Ask::Night(true), Ask::Night(false)),
        ] {
            let mut c = full();
            let first = |c: &Center| items(c, Dial::More(tile)).swap_remove(0);
            assert_eq!((first(&c).1, first(&c).2), (Some(Do::Ask(on.clone())), false), "{tile:?}");
            c.choose(&Do::Ask(on), 0.0);
            assert_eq!((first(&c).1, first(&c).2), (Some(Do::Ask(off)), true), "{tile:?}");
        }
        // Lo que elija el usuario en el menú también se ve al momento.
        let mut c = full();
        c.choose(&Do::Ask(Ask::Energy(Energy::Saver)), 0.0);
        assert_eq!(energy(&c)[2], ("Eficiencia".into(), true));
    }

    #[test]
    fn los_programas_que_suenan_van_por_su_nombre() {
        let named = |key: &str, name: &str| Voice { key: key.into(), name: name.into(), ..Default::default() };
        let mut all = vec![named("", ""), named("c", "beta"), named("b", "Alfa"), named("a", "beta"), named("d", "Ñu")];
        in_order(&mut all);
        assert_eq!(all.iter().map(|v| v.key.as_str()).collect::<Vec<_>>(), ["b", "a", "c", "d", ""]);
        // Los del sistema no tienen programa, y se dice de quién son.
        for (spanish, name) in [(true, "Sonidos del sistema"), (false, "System sounds")] {
            let mut c = Center::new(spanish, vec![]);
            c.hear(Tell::Sound(Sound { voices: all.clone(), ..Default::default() }), 0.0);
            let names: Vec<&str> = c.known.sound.voices.iter().map(|v| v.name.as_str()).collect();
            assert_eq!(names, ["Alfa", "beta", "beta", "Ñu", name]);
        }
    }

    fn device(id: &str, chosen: bool) -> Device {
        Device { id: id.into(), name: format!("Equipo {id}"), chosen }
    }

    fn voice(key: &str, at: f32) -> Voice {
        Voice {
            key: key.into(),
            name: format!("Programa {key}"),
            level: Level { at, muted: false },
            ..Default::default()
        }
    }

    fn loud(at: f32) -> Option<Level> {
        Some(Level { at, muted: false })
    }

    /// Dos salidas, dos micrófonos y tres programas.
    pub fn noisy() -> Sound {
        Sound {
            outputs: vec![device("a", true), device("b", false)],
            voices: vec![voice("uno", 100.0), voice("dos", 50.0), voice("tres", 20.0)],
            inputs: vec![device("m", true), device("n", false)],
            mic: loud(80.0),
        }
    }

    /// El equipo de una prueba, con sonido y brillo.
    pub fn loaded() -> Center {
        let mut c = full();
        c.hear(Tell::Sound(noisy()), 0.0);
        c.hear(Tell::Light(Some(60.0)), 0.0);
        c
    }

    #[test]
    fn cada_barra_dice_su_nivel() {
        let c = loaded();
        for (d, at) in [
            (Dial::Volume, 40.0),
            (Dial::Light, 60.0),
            (Dial::Voice(0), 100.0),
            (Dial::Voice(2), 20.0),
            (Dial::Mic, 80.0),
        ] {
            assert_eq!(c.level(d, 0.0), loud(at), "{d:?}");
        }
        assert_eq!(c.level(Dial::Voice(3), 0.0), None);
        assert_eq!(c.level(Dial::Mixer, 0.0), None);
        let none = center();
        for d in [Dial::Volume, Dial::Light, Dial::Voice(0), Dial::Mic] {
            assert_eq!(none.level(d, 0.0), None, "{d:?}");
        }
    }

    #[test]
    fn al_arrastrar_una_barra_se_pide_una_vez_por_cuadro() {
        let app = |key: &str| Who::Voice(key.into());
        for (d, ask) in [
            (Dial::Volume, Do::Volume as fn(f32) -> Do),
            (Dial::Light, |v| Do::Ask(Ask::Light(v))),
            (Dial::Mic, |v| Do::Ask(Ask::Level(Who::Mic, v))),
            (Dial::Voice(1), |v| Do::Ask(Ask::Level(Who::Voice("dos".into()), v))),
        ] {
            let mut c = loaded();
            assert!(c.press(d, 0.25, 0.0) && c.held(), "{d:?}");
            assert_eq!(c.step(0.0), [ask(25.0)]);
            assert_eq!(c.level(d, 0.0), loud(25.0));
            assert_eq!(c.step(0.0), []);
            [0.3, 0.5, 0.75].into_iter().for_each(|along| c.pull(along));
            assert_eq!(c.step(0.1), [ask(75.0)]);
            // Fuera de la barra, hasta el tope.
            c.pull(-3.0);
            assert_eq!(c.step(0.2), [ask(0.0)]);
            c.pull(7.0);
            // Lo último cuenta aunque se suelte antes del cuadro.
            c.release(0.25);
            assert!(!c.held());
            assert_eq!(c.step(0.3), [ask(100.0)]);
            c.pull(0.5);
            assert_eq!(c.step(0.3), []);
        }
        // En lo que no es una barra no hay nada que arrastrar, ni donde no se sabe cómo está.
        let mut c = loaded();
        for d in [Dial::Tile(Tile::Dark), Dial::Mute, Dial::Voice(9)] {
            assert!(!c.press(d, 0.5, 0.0) && !c.held(), "{d:?}");
        }
        assert_eq!(c.step(0.0), []);
        assert!(!center().press(Dial::Light, 0.5, 0.0));
        // Se arrastra un programa y no un renglón: la lista puede cambiar entre tanto.
        c.press(Dial::Voice(1), 0.6, 0.0);
        let mut s = noisy();
        s.voices.remove(0);
        c.hear(Tell::Sound(s.clone()), 0.0);
        assert_eq!(c.step(0.1), [Do::Ask(Ask::Level(app("dos"), 60.0))]);
        assert_eq!((c.level(Dial::Voice(0), 0.1), c.level(Dial::Voice(1), 0.1)), (loud(60.0), loud(20.0)));
        s.voices.remove(0);
        c.hear(Tell::Sound(s), 0.1);
        c.pull(0.9);
        assert_eq!(c.step(0.2), [], "ya no está");
    }

    #[test]
    fn mientras_se_arrastra_no_se_hace_caso_a_lo_que_llega_tarde() {
        let mut c = loaded();
        c.press(Dial::Voice(1), 0.9, 0.0);
        c.step(0.0);
        // Lo que ya venía de camino, y lo de los demás.
        let mut s = noisy();
        (s.voices[1].level.at, s.voices[2].level.at) = (52.0, 33.0);
        c.hear(Tell::Sound(s.clone()), 3.0);
        assert_eq!((c.level(Dial::Voice(1), 3.0), c.level(Dial::Voice(2), 3.0)), (loud(90.0), loud(33.0)));
        c.release(4.0);
        c.step(4.0);
        s.voices[1].level.at = 88.0;
        c.hear(Tell::Sound(s), 4.1);
        assert_eq!(c.level(Dial::Voice(1), 4.0 + SETTLING - 0.01), loud(90.0));
        assert_eq!(c.level(Dial::Voice(1), 4.0 + SETTLING + 0.01), loud(88.0));
        // El brillo, igual.
        c.press(Dial::Light, 0.1, 5.0);
        c.step(5.0);
        c.hear(Tell::Light(Some(60.0)), 9.0);
        assert_eq!(c.level(Dial::Light, 9.0), loud(10.0));
        c.release(9.0);
        assert_eq!(c.level(Dial::Light, 9.0 + SETTLING - 0.01), loud(10.0));
        assert_eq!(c.level(Dial::Light, 9.0 + SETTLING + 0.01), loud(60.0));
        // Si la pantalla ya no se deja, no hay barra.
        c.press(Dial::Light, 0.1, 10.0);
        c.hear(Tell::Light(None), 10.0);
        assert_eq!((c.level(Dial::Light, 10.0), c.step(10.0)), (None, vec![]));
    }

    #[test]
    fn se_sabe_que_programa_no_tiene_aun_su_icono() {
        let mut c = loaded();
        c.known.sound.voices[1].path = r"C:\Dos.exe".into();
        c.known.sound.voices[2].path = r"C:\Tres.exe".into();
        assert_eq!(c.lacks(), None, "aún no se ve su página");
        c.click(Dial::Mixer, 0.0);
        assert_eq!(c.lacks(), Some(r"C:\Dos.exe"), "el primero no tiene de dónde sacarlo");
        c.images.insert(image_of(r"c:\dos.exe"), true);
        assert_eq!(c.lacks(), Some(r"C:\Tres.exe"));
        c.images.insert(image_of(r"c:\tres.exe"), false);
        assert_eq!(c.lacks(), None, "si no tiene no se busca más");
    }

    #[test]
    fn se_sabe_si_algo_ha_dejado_de_estar() {
        let mut c = loaded();
        let all = [
            Dial::Tile(Tile::Bluetooth),
            Dial::More(Tile::Bluetooth),
            Dial::Tile(Tile::Dark),
            Dial::Light,
            Dial::Mic,
            Dial::HushMic,
            Dial::Voice(2),
            Dial::Hush(2),
            Dial::Volume,
            Dial::Output(0),
        ];
        all.iter().for_each(|d| assert!(c.there(*d, 0.0), "{d:?}"));
        // El que se quita de los que salen sigue teniendo su menú, que es de donde se ha quitado.
        c.tiles.clear();
        assert!(c.there(Dial::Tile(Tile::Bluetooth), 0.0));
        c.hear(Tell::Radios(Radios::default()), 0.0);
        c.hear(Tell::Light(None), 0.0);
        c.hear(Tell::Sound(Sound::default()), 0.0);
        let gone: Vec<Dial> = all.into_iter().filter(|d| !c.there(*d, 0.0)).collect();
        assert_eq!(gone, [&all[..2], &all[3..8]].concat());
    }

    #[test]
    fn silenciar_se_ve_al_momento_y_mover_la_barra_lo_quita() {
        let mut c = loaded();
        let hush = |who, on| [Do::Ask(Ask::Hush(who, on))];
        let dos = || Who::Voice("dos".into());
        assert_eq!(c.click(Dial::Mute, 0.0), [Do::Run(Command::Mute)]);
        assert_eq!(c.click(Dial::Hush(1), 0.0), hush(dos(), true));
        assert_eq!(c.level(Dial::Voice(1), 0.0), Some(Level { at: 50.0, muted: true }));
        assert_eq!(c.level(Dial::Voice(0), 0.0), loud(100.0));
        assert_eq!(c.click(Dial::Hush(1), 0.1), hush(dos(), false));
        assert_eq!(c.click(Dial::HushMic, 0.1), hush(Who::Mic, true));
        assert_eq!(c.level(Dial::Mic, 0.1), Some(Level { at: 80.0, muted: true }));
        c.press(Dial::Mic, 0.3, 0.2);
        c.step(0.2);
        assert_eq!(c.level(Dial::Mic, 0.2), loud(30.0));
        // El general lo cambia Tessera, que lo enseña en cuanto lo ha cambiado.
        c.own.volume = Some(Level { at: 40.0, muted: true });
        c.press(Dial::Volume, 0.4, 0.3);
        assert_eq!(c.step(0.3), [Do::Volume(40.0)]);
        assert_eq!(c.level(Dial::Volume, 0.3), loud(40.0));
        assert_eq!(c.click(Dial::Hush(7), 0.4), []);
    }

    #[test]
    fn la_salida_de_sonido_se_elige() {
        let chosen = |c: &Center, now| {
            let of = |all: Vec<Device>| all.iter().filter(|d| d.chosen).map(|d| d.id.clone()).collect::<Vec<_>>();
            (of(c.outputs(now)), of(c.inputs(now)))
        };
        let says = |a: &str, b: &str| (vec![a.to_string()], vec![b.to_string()]);
        let mut c = loaded();
        assert_eq!(chosen(&c, 0.0), says("a", "m"));
        assert_eq!(c.click(Dial::Output(1), 1.0), [Do::Ask(Ask::Output("b".into()))]);
        assert_eq!(c.click(Dial::Input(1), 1.0), [Do::Ask(Ask::Input("n".into()))]);
        assert_eq!(chosen(&c, 1.0), says("b", "n"));
        c.hear(Tell::Failed(Ask::Output("b".into())), 1.2);
        assert_eq!(chosen(&c, 1.2), says("a", "n"));
        c.hear(Tell::Failed(Ask::Output("b".into())), 100.0);
        assert!(c.refused(&Ask::Output("b".into()), 100.1));
        c.hear(Tell::Failed(Ask::Output("b".into())), 1.2);
        assert!(c.refused(&Ask::Output("b".into()), 1.2) && !c.refused(&Ask::Output("a".into()), 1.2));
        assert!(!c.refused(&Ask::Output("b".into()), 1.3 + PATIENCE));
        // Tocar otra cosa no lo quita; elegir otra vez, sí.
        c.click(Dial::Hush(0), 1.3);
        assert!(c.refused(&Ask::Output("b".into()), 1.3));
        c.click(Dial::Output(1), 1.4);
        assert!(!c.refused(&Ask::Output("b".into()), 1.4));
        c.hear(Tell::Failed(Ask::Output("b".into())), 1.5);
        // Lo que no cambia nada no se pide, y lo que ya no está tampoco.
        assert_eq!(c.click(Dial::Output(0), 2.0), []);
        assert_eq!(c.click(Dial::Output(5), 2.0), []);
        let mut s = noisy();
        (s.outputs[0].chosen, s.outputs[1].chosen) = (false, true);
        c.hear(Tell::Sound(s), 3.0);
        assert_eq!(chosen(&c, 3.0), says("b", "n"));
    }

    #[test]
    fn lo_demas_que_se_pulsa() {
        let mut c = loaded();
        let open = |t: &str| vec![Do::Run(Command::Open(t.into()))];
        for (d, does) in [
            (Dial::Media(Media::Next), vec![Do::Ask(Ask::Media(Media::Next))]),
            (Dial::Tasks, vec![Do::Tool("Taskmgr.exe")]),
            (Dial::Battery, open("ms-settings:powersleep")),
            (Dial::Sound, open("ms-settings:sound")),
            (Dial::Settings, open("ms-settings:")),
            (Dial::Volume, vec![]),
            (Dial::Light, vec![]),
        ] {
            assert_eq!(c.click(d, 0.0), does, "{d:?}");
        }
        // La página de sonido es del mismo panel.
        assert_eq!((c.page(), c.click(Dial::Mixer, 0.0), c.page()), (Page::Main, vec![], Page::Sound));
        assert_eq!((c.click(Dial::Back, 0.0), c.page()), (vec![], Page::Main));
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
        c.hear(Tell::Sound(noisy()), 0.0);
        let tiles = Tile::ALL.map(Dial::Tile);
        for d in tiles.into_iter().chain(SOUNDS).chain([Dial::Light, Dial::Battery, Dial::Tasks]) {
            let all = c.menu(d, 0.0);
            assert!(!all.is_empty(), "{d:?}");
            for i in all {
                assert!(i.icon.is_empty() || has(i.icon), "{d:?}: {}", i.icon);
            }
        }
    }

    const SOUNDS: [Dial; 9] = [
        Dial::Volume,
        Dial::Mute,
        Dial::Mixer,
        Dial::Output(0),
        Dial::Voice(1),
        Dial::Hush(1),
        Dial::Input(0),
        Dial::Mic,
        Dial::HushMic,
    ];

    #[test]
    fn lo_del_sonido_tambien_tiene_menu() {
        let mut c = loaded();
        let mute = |c: &Center, d| items(c, d).into_iter().find(|i| i.0 == "Silenciar").map(|i| (i.1, i.2));
        let hush = |who, on| Some(Do::Ask(Ask::Hush(who, on)));
        let dos = || Who::Voice("dos".into());
        assert_eq!(mute(&c, Dial::Volume), Some((Some(Do::Run(Command::Mute)), false)));
        assert_eq!(mute(&c, Dial::Voice(1)), Some((hush(dos(), true), false)));
        assert_eq!(mute(&c, Dial::Mic), Some((hush(Who::Mic, true), false)));
        c.own.volume = Some(Level { at: 3.0, muted: true });
        c.click(Dial::Hush(1), 0.0);
        assert_eq!(mute(&c, Dial::Mute), Some((Some(Do::Run(Command::Mute)), true)));
        assert_eq!(mute(&c, Dial::Hush(1)), Some((hush(dos(), false), true)));
        // Sin sonido no hay nada que silenciar, pero sí dónde mirarlo.
        let none = center();
        for d in SOUNDS {
            assert_eq!(mute(&none, d), None);
            let sound = Some(Do::Run(Command::Open("ms-settings:sound".into())));
            assert!(items(&none, d).iter().any(|i| i.1 == sound), "{d:?}");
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
