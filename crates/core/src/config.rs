//! Configuración en TOML. Se valida entera antes de aplicarse: si algo está mal
//! se conserva la anterior y se explica el error.

use crate::anim::Easing;
use crate::center::Tile;
use crate::command::{Command, Panel, WORKSPACES};
use crate::keys::{self, Chord};
use crate::layout::Layout;
use crate::panels::{self, Look};
use crate::rules::Rule;
use crate::template::{Source, Template};
use crate::ui::{Align, Color, Font, Kind, Node};
use crate::wm::Tuning;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const DEFAULT: &str = include_str!("default.toml");
/// Tope de tamaño para no cargar por error un archivo enorme.
pub const MAX_BYTES: u64 = 1 << 20;
const MAX_SURFACES: usize = 64;
const MAX_NODES: usize = 1024;
const MAX_DEPTH: usize = 8;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Raw {
    general: General,
    theme: Theme,
    tiling: Tiling,
    animations: Animations,
    glass: Glass,
    borders: RawBorders,
    opacity: Opacity,
    performance: Performance,
    taskbar: Taskbar,
    launcher: Launcher,
    controls: Controls,
    notices: Notices,
    keyboard: Keyboard,
    tools: Tools,
    system: System,
    bar: Vec<RawBar>,
    widget: Vec<RawWidget>,
    source: Vec<Program>,
    keys: BTreeMap<String, String>,
    rule: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct General {
    language: String,
}
impl Default for General {
    fn default() -> Self {
        Self { language: "es".into() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Theme {
    font: String,
    font_size: f32,
    colors: BTreeMap<String, String>,
}
impl Default for Theme {
    fn default() -> Self {
        Self { font: "Segoe UI".into(), font_size: 13.0, colors: BTreeMap::new() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Tiling {
    enabled: bool,
    layout: Layout,
    gap_inner: i32,
    gap_outer: i32,
    main_ratio: f32,
}
impl Default for Tiling {
    fn default() -> Self {
        Self { enabled: true, layout: Layout::Dwindle, gap_inner: 8, gap_outer: 8, main_ratio: 0.5 }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Animations {
    pub enabled: bool,
    pub duration_ms: u32,
    pub easing: Easing,
}
impl Default for Animations {
    fn default() -> Self {
        Self { enabled: true, duration_ms: 320, easing: Easing::Spring }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassStyle {
    /// Claro, con los bordes que doblan lo de detrás como una lente.
    #[default]
    Liquid,
    /// Esmerilado, muy desenfocado.
    Frosted,
}

/// Fondos que dejan ver, desenfocado, lo que hay detrás.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Glass {
    pub enabled: bool,
    pub style: GlassStyle,
    /// Cuánto lo tapa el color del tema en la barra y en los paneles, de 0 a 1.
    pub bar: f32,
    pub panels: f32,
    /// Viveza de los colores de detrás.
    pub saturation: f32,
}
impl GlassStyle {
    /// Lo que de verdad se pone de color sobre el vidrio. El líquido ya recoge la luz por su
    /// cuenta: con la mitad se lee igual y se ve más lo de detrás.
    pub fn tint(self, cover: f32) -> f32 {
        if self == GlassStyle::Liquid { cover / 2.0 } else { cover }
    }
}
impl Default for Glass {
    fn default() -> Self {
        Self { enabled: true, style: GlassStyle::Liquid, bar: 0.3, panels: 0.4, saturation: 1.6 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    #[default]
    Default,
    Round,
    Small,
    Square,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawBorders {
    enabled: bool,
    active: String,
    inactive: String,
    corners: Corners,
}
impl Default for RawBorders {
    fn default() -> Self {
        Self { enabled: false, active: "#7AA2F7".into(), inactive: "#2A2E3B".into(), corners: Corners::Default }
    }
}

#[derive(Clone, Debug)]
pub struct Borders {
    pub enabled: bool,
    pub active: Color,
    pub inactive: Color,
    pub corners: Corners,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Opacity {
    pub enabled: bool,
    pub inactive: f32,
}
impl Default for Opacity {
    fn default() -> Self {
        Self { enabled: false, inactive: 0.94 }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Performance {
    pub pause_fullscreen: bool,
    pub sample_ms: u32,
}
impl Default for Performance {
    fn default() -> Self {
        Self { pause_fullscreen: true, sample_ms: 2000 }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Taskbar {
    pub hide: bool,
    /// Recibir los iconos de notificación de los programas para enseñarlos en un
    /// panel propio.
    pub icons: bool,
}
impl Default for Taskbar {
    fn default() -> Self {
        Self { hide: false, icons: true }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Launcher {
    /// Buscador para lo que no es un programa; `{}` es el texto.
    pub web: String,
    /// También los archivos, con el índice de Windows.
    pub files: bool,
}
impl Default for Launcher {
    fn default() -> Self {
        Self { web: "https://www.google.com/search?q={}".into(), files: true }
    }
}

/// El centro de control.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Controls {
    /// Los botones y su orden. Los que este equipo no tiene no salen.
    pub tiles: Vec<Tile>,
    /// El brillo, en los monitores que lo dejan cambiar por su cable.
    pub brightness: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self { tiles: Tile::USUAL.into(), brightness: true }
    }
}

/// Los avisos de Windows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Notices {
    /// Un punto en el botón que los abre, en la barra de serie la hora, cuando hay alguno sin ver.
    dot: bool,
}
impl Default for Notices {
    fn default() -> Self {
        Self { dot: true }
    }
}

/// Teclas que Windows no deja registrar como atajo.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Keyboard {
    /// La tecla Windows, sola, abre el inicio de Tessera.
    pub win: bool,
    /// Alt+Tab muestra las ventanas de todos los escritorios.
    pub alt_tab: bool,
    /// Los atajos con la tecla Windows que en el Explorador son cosa de su barra.
    pub win_shortcuts: bool,
    /// Mantener pulsada la tecla Windows enseña los atajos.
    pub hold_for_help: bool,
}
impl Default for Keyboard {
    fn default() -> Self {
        Self { win: false, alt_tab: false, win_shortcuts: true, hold_for_help: true }
    }
}

/// Programas de Tessera que ocupan el lugar de uno de Windows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Tools {
    /// El Administrador de tareas, también con Ctrl+Mayús+Esc.
    pub task_manager: bool,
    /// La Calculadora, también con la tecla que tienen para ella algunos teclados.
    pub calculator: bool,
    /// El visor de fotos está en la lista de Windows de los que las abren. Cuál las abre se elige allí.
    pub photos: bool,
    /// Lo mismo con el bloc de notas y los textos. Y en Tessera se abre él y no el de Windows.
    pub notepad: bool,
    /// Las carpetas se abren con el explorador de Tessera, también con Windows+E.
    pub explorer: bool,
}
impl Default for Tools {
    fn default() -> Self {
        Self { task_manager: true, calculator: true, photos: true, notepad: true, explorer: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarAlign {
    Left,
    Center,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct System {
    pub dark_mode: Option<bool>,
    pub transparency: Option<bool>,
    pub taskbar_align: Option<TaskbarAlign>,
    pub show_extensions: Option<bool>,
    pub show_hidden_files: Option<bool>,
    pub clock_seconds: Option<bool>,
    pub wallpaper: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub name: String,
    /// Ejecutable y argumentos, sin intérprete de por medio.
    pub command: Vec<String>,
    #[serde(default = "default_interval")]
    pub interval_s: u32,
}
fn default_interval() -> u32 {
    60
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screens {
    #[default]
    All,
    Primary,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawBar {
    position: Edge,
    monitor: Screens,
    /// Agranda o encoge la barra con todo lo que lleva dentro.
    scale: f32,
    height: f32,
    margin: f32,
    radius: f32,
    padding: f32,
    gap: f32,
    /// Cada zona lleva su propio fondo en vez de uno de lado a lado.
    islands: bool,
    /// Se esconde sola y vuelve al llevar el ratón a su borde.
    autohide: bool,
    background: String,
    left: Vec<RawNode>,
    center: Vec<RawNode>,
    right: Vec<RawNode>,
}
impl Default for RawBar {
    fn default() -> Self {
        Self {
            position: Edge::Top,
            monitor: Screens::All,
            scale: 1.0,
            height: 32.0,
            margin: 0.0,
            radius: 0.0,
            padding: 10.0,
            gap: 12.0,
            islands: false,
            autohide: false,
            background: "#11131AE6".into(),
            left: vec![],
            center: vec![],
            right: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// Fracción horizontal y vertical: 0 al inicio, 1 al final.
    pub fn factors(self) -> (f32, f32) {
        use Anchor::*;
        let h = match self {
            TopLeft | Left | BottomLeft => 0.0,
            Top | Center | Bottom => 0.5,
            _ => 1.0,
        };
        let v = match self {
            TopLeft | Top | TopRight => 0.0,
            Left | Center | Right => 0.5,
            _ => 1.0,
        };
        (h, v)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// Detrás de las ventanas, como en Rainmeter.
    #[default]
    Desktop,
    Top,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawWidget {
    name: String,
    enabled: bool,
    monitor: Screens,
    layer: Layer,
    anchor: Anchor,
    x: f32,
    y: f32,
    width: Option<f32>,
    height: Option<f32>,
    background: Option<String>,
    radius: f32,
    padding: f32,
    gap: f32,
    children: Vec<RawNode>,
}
impl Default for RawWidget {
    fn default() -> Self {
        Self {
            name: String::new(),
            enabled: true,
            monitor: Screens::Primary,
            layer: Layer::Desktop,
            anchor: Anchor::TopLeft,
            x: 24.0,
            y: 24.0,
            width: None,
            height: None,
            background: None,
            radius: 12.0,
            padding: 16.0,
            gap: 8.0,
            children: vec![],
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawKind {
    Text,
    Gauge,
    Ring,
    Graph,
    Workspaces,
    Icon,
    Apps,
    Row,
    Column,
    Spacer,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNode {
    #[serde(rename = "type")]
    kind: RawKind,
    text: Option<String>,
    icon: Option<String>,
    value: Option<String>,
    max: Option<f32>,
    font: Option<String>,
    size: Option<f32>,
    weight: Option<u16>,
    align: Option<Align>,
    color: Option<String>,
    accent: Option<String>,
    track: Option<String>,
    background: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    thickness: Option<f32>,
    #[serde(default)]
    padding: f32,
    #[serde(default)]
    radius: f32,
    gap: Option<f32>,
    on_click: Option<String>,
    #[serde(default)]
    children: Vec<RawNode>,
}

#[derive(Clone, Debug)]
pub struct Bar {
    pub edge: Edge,
    pub screens: Screens,
    pub scale: f32,
    pub height: f32,
    pub margin: f32,
    pub radius: f32,
    pub padding: f32,
    pub islands: bool,
    pub autohide: bool,
    pub background: Color,
    pub zones: [Node; 3],
}

#[derive(Clone, Debug)]
pub struct Widget {
    pub name: String,
    pub screens: Screens,
    pub layer: Layer,
    pub anchor: Anchor,
    pub x: f32,
    pub y: f32,
    pub root: Node,
}

/// Configuración validada y lista para usar.
#[derive(Clone, Debug)]
pub struct Settings {
    pub spanish: bool,
    pub tuning: Tuning,
    pub animations: Animations,
    pub glass: Glass,
    pub borders: Borders,
    pub opacity: Opacity,
    pub performance: Performance,
    pub taskbar: Taskbar,
    pub launcher: Launcher,
    pub controls: Controls,
    /// Hay que saber si queda algún aviso sin ver: hay un botón que lo dice con un punto.
    pub dot: bool,
    pub keyboard: Keyboard,
    pub tools: Tools,
    pub look: Look,
    /// Cómo se llama en el tema el color de acento.
    pub accent_name: &'static str,
    /// Hay que saber qué programas están abiertos.
    pub apps: bool,
    pub system: System,
    pub bars: Vec<Bar>,
    pub widgets: Vec<Widget>,
    /// Todos los widgets, también los apagados: su nombre y si está encendido.
    pub widget_names: Vec<(String, bool)>,
    pub programs: Vec<Program>,
    pub keys: Vec<(Chord, Command)>,
    /// Atajos con la tecla Windows que eran cosa de la barra del Explorador.
    pub win_keys: Vec<(Chord, Command)>,
    pub rules: Vec<Rule>,
    /// Datos que necesitan las superficies activas.
    pub sources: BTreeSet<Source>,
    pub graphs: BTreeSet<Source>,
}

struct Ctx<'a> {
    theme: &'a Theme,
    nodes: usize,
    apps: bool,
}

type Res<T> = Result<T, String>;

fn within(name: &str, v: f32, lo: f32, hi: f32) -> Res<f32> {
    if v.is_finite() && (lo..=hi).contains(&v) { Ok(v) } else { Err(format!("{name} debe estar entre {lo} y {hi}")) }
}

impl Ctx<'_> {
    fn color(&self, s: &str) -> Res<Color> {
        let raw = match s.strip_prefix('$') {
            Some(name) => self.theme.colors.get(name).ok_or_else(|| format!("el tema no define el color «{name}»"))?,
            None => s,
        };
        Color::parse(raw).ok_or_else(|| format!("color no válido «{raw}»; usa #RRGGBB o #RRGGBBAA"))
    }

    fn list(&mut self, raw: &[RawNode], depth: usize) -> Res<Vec<Node>> {
        raw.iter()
            .enumerate()
            .map(|(i, n)| self.node(n, depth).map_err(|e| format!("elemento {}: {e}", i + 1)))
            .collect()
    }

    fn node(&mut self, n: &RawNode, depth: usize) -> Res<Node> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(format!("demasiados elementos (máximo {MAX_NODES})"));
        }
        if depth > MAX_DEPTH {
            return Err(format!("demasiados niveles anidados (máximo {MAX_DEPTH})"));
        }
        let color = n.color.as_deref().map_or(Ok(self.text_color()), |c| self.color(c))?;
        let accent = n.accent.as_deref().map_or(Ok(color), |c| self.color(c))?;
        let track = n.track.as_deref().map_or(Ok(color.faded(0.2)), |c| self.color(c))?;
        let size = within("size", n.size.unwrap_or(self.theme.font_size), 4.0, 400.0)?;
        let family = n.font.as_ref().unwrap_or(&self.theme.font);
        let font = Font::new(family, size, n.weight.unwrap_or(400).clamp(1, 999));
        let max = within("max", n.max.unwrap_or(100.0), 0.001, 1e12)?;
        let value = || Source::numeric(n.value.as_deref().ok_or("falta «value»")?);
        let kind = match n.kind {
            RawKind::Text => Kind::Text {
                text: Template::parse(n.text.as_deref().ok_or("falta «text»")?)?,
                font,
                align: n.align.unwrap_or_default(),
            },
            RawKind::Gauge => Kind::Gauge { value: value()?, max, track },
            RawKind::Ring => {
                let thickness = within("thickness", n.thickness.unwrap_or(5.0), 0.5, 100.0)?;
                Kind::Ring { value: value()?, max, track, thickness }
            }
            RawKind::Graph => Kind::Graph { value: value()?, max },
            RawKind::Workspaces => Kind::Workspaces { font, accent },
            RawKind::Icon => {
                let name = n.icon.as_deref().ok_or("falta «icon»")?;
                let glyph = panels::symbol(name).ok_or_else(|| format!("icono desconocido «{name}»"))?;
                let size = within("size", n.size.unwrap_or(self.theme.font_size + 3.0), 4.0, 400.0)?;
                let font = Font::new(panels::SYMBOLS, size, 400);
                Kind::Text { text: Template::literal(glyph), font, align: Align::Center }
            }
            RawKind::Apps => {
                self.apps = true;
                Kind::Apps { size: within("size", n.size.unwrap_or(26.0), 12.0, 96.0)?, accent }
            }
            RawKind::Row => Kind::Row(self.list(&n.children, depth + 1)?),
            RawKind::Column => Kind::Column(self.list(&n.children, depth + 1)?),
            RawKind::Spacer => Kind::Spacer,
        };
        if !n.children.is_empty() && !matches!(kind, Kind::Row(_) | Kind::Column(_)) {
            return Err("solo «row» y «column» admiten «children»".into());
        }
        let dim = |name, v: Option<f32>| v.map(|v| within(name, v, 1.0, 8192.0)).transpose();
        Ok(Node {
            kind,
            color,
            background: n.background.as_deref().map(|c| self.color(c)).transpose()?,
            width: dim("width", n.width)?,
            height: dim("height", n.height)?,
            padding: within("padding", n.padding, 0.0, 500.0)?,
            gap: within("gap", n.gap.unwrap_or(8.0), 0.0, 500.0)?,
            radius: within("radius", n.radius, 0.0, 500.0)?,
            on_click: n.on_click.as_deref().map(Command::parse).transpose()?,
        })
    }

    fn text_color(&self) -> Color {
        self.color("$texto").or_else(|_| self.color("$text")).unwrap_or(Color { r: 230, g: 232, b: 239, a: 255 })
    }

    /// Aspecto de los paneles. Los nombres son los del tema de serie, y si el
    /// usuario los quitó se usan estos.
    fn look(&self, radius: f32) -> Look {
        let c = |names: [&str; 2], or: &str| {
            let found = names.iter().find_map(|n| self.color(n).ok()).or_else(|| Color::parse(or));
            found.unwrap_or_default()
        };
        // Los paneles se leen encima de cualquier cosa: su fondo es opaco.
        let background = c(["$fondo", "$background"], "#11131A");
        Look {
            background: Color { a: 255, ..background },
            card: c(["$tarjeta", "$card"], "#FFFFFF0F"),
            text: self.text_color(),
            dim: c(["$tenue", "$dim"], "#8A90A3"),
            accent: c(["$acento", "$accent"], "#7AA2F7"),
            danger: c(["$rojo", "$red"], "#F7768E"),
            font: self.theme.font.clone(),
            size: self.theme.font_size,
            radius,
            glass: false,
        }
    }

    fn container(&self, kind: Kind, gap: f32) -> Node {
        Node {
            kind,
            color: self.text_color(),
            background: None,
            width: None,
            height: None,
            padding: 0.0,
            gap,
            radius: 0.0,
            on_click: None,
        }
    }

    /// El calendario estaba en el centro de control, y en la barra de serie la hora va en la misma
    /// fila que lo abre. Ahora está con los avisos: una fila así se lee como dos, sin mover nada de
    /// sitio, y la hora los abre. Lo que diga cada uno en un elemento suelto manda.
    fn split_clock(&self, n: &mut Node) {
        let row = matches!(n.kind, Kind::Row(_));
        let (Kind::Row(c) | Kind::Column(c)) = &mut n.kind else { return };
        if n.on_click.is_none() {
            return c.iter_mut().for_each(|n| self.split_clock(n));
        }
        if n.on_click != Some(Command::Panel(Panel::Controls)) || c.iter().any(Node::clicks) {
            return;
        }
        let is_clock = |n: &Node| {
            let mut says = BTreeSet::new();
            n.sources(&mut says, &mut BTreeSet::new());
            (!says.is_empty()).then(|| says.iter().all(|s| matches!(s, Source::Time(_))))
        };
        // Lo que no dice nada, como un icono, va con lo que tiene detrás; si no hay, con lo de delante.
        let mut clock: Vec<Option<bool>> = c.iter().map(is_clock).collect();
        for i in (1..clock.len()).rev() {
            clock[i - 1] = clock[i - 1].or(clock[i]);
        }
        for i in 1..clock.len() {
            clock[i] = clock[i].or(clock[i - 1]);
        }
        if !clock.contains(&Some(true)) {
            return;
        }
        if !clock.contains(&Some(false)) {
            n.on_click = Some(Command::Panel(Panel::Notices));
            return;
        }
        let mut parts: Vec<(Option<bool>, Vec<Node>)> = vec![];
        for (n, clock) in std::mem::take(c).into_iter().zip(clock) {
            let clock = clock.filter(|_| !n.is_spacer());
            match parts.last_mut() {
                Some((last, all)) if *last == clock => all.push(n),
                _ => parts.push((clock, vec![n])),
            }
        }
        for (clock, all) in parts {
            let Some(clock) = clock else {
                c.extend(all);
                continue;
            };
            let mut part = self.container(if row { Kind::Row(all) } else { Kind::Column(all) }, n.gap);
            part.on_click = Some(Command::Panel(if clock { Panel::Notices } else { Panel::Controls }));
            c.push(part);
        }
        n.on_click = None;
    }

    fn bar(&mut self, b: &RawBar) -> Res<Bar> {
        let gap = within("gap", b.gap, 0.0, 500.0)?;
        let mut zone = |raw: &[RawNode], name: &str| -> Res<Node> {
            let mut c = self.list(raw, 1).map_err(|e| format!("{name}, {e}"))?;
            c.iter_mut().for_each(|n| self.split_clock(n));
            Ok(self.container(Kind::Row(c), gap))
        };
        let zones = [zone(&b.left, "left")?, zone(&b.center, "center")?, zone(&b.right, "right")?];
        Ok(Bar {
            edge: b.position,
            screens: b.monitor,
            scale: within("scale", b.scale, 0.5, 2.0)?,
            height: within("height", b.height, 12.0, 200.0)?,
            margin: within("margin", b.margin, 0.0, 200.0)?,
            radius: within("radius", b.radius, 0.0, 100.0)?,
            padding: within("padding", b.padding, 0.0, 500.0)?,
            islands: b.islands,
            autohide: b.autohide,
            background: self.color(&b.background)?,
            zones,
        })
    }

    fn widget(&mut self, w: &RawWidget) -> Res<Widget> {
        let dim = |name, v: Option<f32>| v.map(|v| within(name, v, 1.0, 8192.0)).transpose();
        let children = self.list(&w.children, 1)?;
        let mut root = self.container(Kind::Column(children), within("gap", w.gap, 0.0, 500.0)?);
        root.width = dim("width", w.width)?;
        root.height = dim("height", w.height)?;
        root.padding = within("padding", w.padding, 0.0, 500.0)?;
        root.radius = within("radius", w.radius, 0.0, 500.0)?;
        root.background = w.background.as_deref().map(|c| self.color(c)).transpose()?;
        Ok(Widget {
            name: w.name.clone(),
            screens: w.monitor,
            layer: w.layer,
            anchor: w.anchor,
            x: within("x", w.x, -10000.0, 10000.0)?,
            y: within("y", w.y, -10000.0, 10000.0)?,
            root,
        })
    }
}

/// Lo que hacen con la tecla Windows el Explorador y su barra, que Tessera esconde. Las
/// flechas mueven ventanas por la pantalla; en un mosaico, de un hueco a otro.
const WIN_KEYS: [(&str, &str); 14] = [
    ("win+tab", "toggle overview"),
    ("win+s", "toggle launcher"),
    ("win+q", "toggle launcher"),
    ("win+a", "toggle controls"),
    ("win+n", "toggle notices"),
    ("win+b", "toggle tray"),
    ("win+x", "toggle menu"),
    ("win+f1", "toggle keys"),
    ("win+left", "snap left"),
    ("win+down", "snap down"),
    ("win+up", "snap up"),
    ("win+right", "snap right"),
    ("win+ctrl+left", "workspace prev"),
    ("win+ctrl+right", "workspace next"),
];

fn win_keys(own: &[(Chord, Command)]) -> Res<Vec<(Chord, Command)>> {
    let fixed = WIN_KEYS.iter().map(|(k, c)| (k.to_string(), c.to_string()));
    let apps = (1..=9)
        .flat_map(|n| [(format!("win+{n}"), format!("app {n}")), (format!("win+shift+{n}"), format!("app new {n}"))]);
    let all = fixed.chain(apps).map(|(k, c)| Ok((keys::parse(&k)?, Command::parse(&c)?)));
    // Lo que cada uno haya puesto en esa combinación manda.
    let free = |r: &Res<(Chord, Command)>| r.as_ref().is_ok_and(|(k, _)| !own.iter().any(|(o, _)| o == k));
    all.filter(free).collect()
}

impl Settings {
    /// Lo que decide cuántas barras y widgets hay y qué sitio ocupan. Si no cambia, basta
    /// con volver a dibujarlos.
    pub fn shape(&self) -> impl PartialEq + use<> {
        let bar = |b: &Bar| (b.edge, b.screens, [b.scale, b.height, b.margin].map(f32::to_bits), b.autohide);
        let widget = |w: &Widget| (w.screens, w.layer);
        (self.bars.iter().map(bar).collect::<Vec<_>>(), self.widgets.iter().map(widget).collect::<Vec<_>>())
    }

    /// El atajo que da una orden, como se escribe en un menú.
    pub fn shortcut(&self, c: &Command) -> String {
        let mut all = self.keys.iter().chain(&self.win_keys);
        all.find(|(_, k)| k == c).map(|(chord, _)| chord.label(self.spanish)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Res<Settings> {
        let mut raw: Raw = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut ctx = Ctx { theme: &raw.theme, nodes: 0, apps: false };
        within("theme.font_size", raw.theme.font_size, 4.0, 400.0)?;
        within("tiling.main_ratio", raw.tiling.main_ratio, 0.1, 0.9)?;
        within("tiling.gap_inner", raw.tiling.gap_inner as f32, 0.0, 200.0)?;
        within("tiling.gap_outer", raw.tiling.gap_outer as f32, 0.0, 200.0)?;
        within("animations.duration_ms", raw.animations.duration_ms as f32, 0.0, 1000.0)?;
        within("opacity.inactive", raw.opacity.inactive, 0.2, 1.0)?;
        within("glass.bar", raw.glass.bar, 0.0, 1.0)?;
        within("glass.panels", raw.glass.panels, 0.0, 1.0)?;
        within("glass.saturation", raw.glass.saturation, 0.0, 3.0)?;
        within("performance.sample_ms", raw.performance.sample_ms as f32, 250.0, 3_600_000.0)?;
        if raw.bar.len() + raw.widget.len() > MAX_SURFACES {
            return Err(format!("demasiadas barras y widgets (máximo {MAX_SURFACES})"));
        }

        let borders = Borders {
            enabled: raw.borders.enabled,
            active: ctx.color(&raw.borders.active).map_err(|e| format!("borders.active: {e}"))?,
            inactive: ctx.color(&raw.borders.inactive).map_err(|e| format!("borders.inactive: {e}"))?,
            corners: raw.borders.corners,
        };
        let bars = raw
            .bar
            .iter()
            .enumerate()
            .map(|(i, b)| ctx.bar(b).map_err(|e| format!("bar {}: {e}", i + 1)))
            .collect::<Res<Vec<_>>>()?;
        // Los widgets apagados también se validan, para que activarlos no falle.
        let widgets = raw
            .widget
            .iter()
            .enumerate()
            .map(|(i, w)| Ok((w.enabled, ctx.widget(w).map_err(|e| format!("widget {} «{}»: {e}", i + 1, w.name))?)))
            .collect::<Res<Vec<_>>>()?
            .into_iter()
            .filter_map(|(on, w)| on.then_some(w))
            .collect::<Vec<_>>();

        if !raw.launcher.web.starts_with("https://") || !raw.launcher.web.contains("{}") {
            return Err("launcher.web debe empezar por https:// y contener {}".into());
        }
        let look = ctx.look(16.0);
        let apps = ctx.apps;
        let named = |n| raw.theme.colors.contains_key(n);
        let accent_name = if named("accent") && !named("acento") { "accent" } else { "acento" };

        let mut keys = Vec::new();
        let mut seen = BTreeMap::new();
        for (chord, cmd) in &raw.keys {
            let c = keys::parse(chord).map_err(|e| format!("keys: {e}"))?;
            if let Some(other) = seen.insert((c.mods, c.vk), chord) {
                return Err(format!("keys: «{chord}» repite «{other}»"));
            }
            keys.push((c, Command::parse(cmd).map_err(|e| format!("keys, «{chord}»: {e}"))?));
        }
        let mut tiles = vec![];
        for t in std::mem::take(&mut raw.controls.tiles) {
            if !tiles.contains(&t) {
                tiles.push(t);
            }
        }
        raw.controls.tiles = tiles;
        let win_keys = if raw.keyboard.win_shortcuts { win_keys(&keys)? } else { vec![] };
        for (i, r) in raw.rule.iter().enumerate() {
            let at = |e: String| format!("rule {}: {e}", i + 1);
            if r.exe.is_none() && r.class.is_none() && r.title.is_none() {
                return Err(at("indica exe, class o title".into()));
            }
            if r.workspace.is_some_and(|w| !(1..=WORKSPACES).contains(&w)) {
                return Err(at(format!("workspace debe estar entre 1 y {WORKSPACES}")));
            }
            if let Some(o) = r.opacity {
                within("opacity", o, 0.2, 1.0).map_err(at)?;
            }
        }
        for p in &raw.source {
            if p.command.first().is_none_or(|c| c.is_empty()) {
                return Err(format!("source «{}»: falta el programa en command", p.name));
            }
            if p.interval_s == 0 {
                return Err(format!("source «{}»: interval_s debe ser al menos 1", p.name));
            }
        }

        let (mut sources, mut graphs) = (BTreeSet::new(), BTreeSet::new());
        let nodes = || bars.iter().flat_map(|b| &b.zones).chain(widgets.iter().map(|w| &w.root));
        nodes().for_each(|n| n.sources(&mut sources, &mut graphs));
        let dot = raw.notices.dot && nodes().any(|n| n.runs(&Command::Panel(Panel::Notices)));
        for s in &sources {
            if let Source::Custom(n) = s
                && !raw.source.iter().any(|p| p.name == *n)
            {
                return Err(format!("se usa {{custom:{n}}} pero no hay ningún [[source]] con ese nombre"));
            }
        }
        let mut programs = raw.source;
        programs.retain(|p| sources.contains(&Source::Custom(p.name.clone())));

        Ok(Settings {
            spanish: raw.general.language != "en",
            tuning: Tuning {
                gap_inner: raw.tiling.gap_inner,
                gap_outer: raw.tiling.gap_outer,
                layout: raw.tiling.layout,
                main_ratio: raw.tiling.main_ratio,
                tiling: raw.tiling.enabled,
            },
            animations: raw.animations,
            glass: raw.glass,
            borders,
            opacity: raw.opacity,
            performance: raw.performance,
            taskbar: raw.taskbar,
            launcher: raw.launcher,
            controls: raw.controls,
            dot,
            keyboard: raw.keyboard,
            tools: raw.tools,
            look,
            accent_name,
            apps,
            system: raw.system,
            bars,
            widgets,
            widget_names: raw.widget.into_iter().map(|w| (w.name, w.enabled)).collect(),
            programs,
            keys,
            win_keys,
            rules: raw.rule,
            sources,
            graphs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Panel;
    use crate::panels::tests::Mono;
    use crate::ui::{Data, Op, RectF, Scene};

    #[test]
    fn la_configuracion_de_serie_es_valida() {
        let s = Settings::parse(DEFAULT).unwrap();
        assert_eq!(s.bars.len(), 1);
        assert!(s.widgets.is_empty(), "el widget de ejemplo viene apagado");
        assert!(!s.sources.iter().any(Source::ticks_every_second), "de serie no debe despertar cada segundo");
        assert!(s.keys.len() > 30);
        assert!(s.apps && s.keyboard.win && s.keyboard.alt_tab && s.taskbar.hide && s.taskbar.icons);
        assert_eq!(s.shortcut(&Command::Close), "Alt+Mayús+Q");
        assert_eq!(s.shortcut(&Command::Quit), "");
        assert_eq!(s.widget_names, [("sistema".to_string(), false)]);
        assert_eq!(s.accent_name, "acento");
        assert_eq!(Settings::parse("[theme]\ncolors = { accent = '#fff000' }").unwrap().accent_name, "accent");
    }

    #[test]
    fn lo_nuevo_viene_encendido_en_una_configuracion_anterior() {
        let s = Settings::parse("").unwrap();
        assert_eq!((s.glass.style, s.glass.style.tint(0.3)), (GlassStyle::Liquid, 0.15));
        assert!(s.glass.enabled && s.keyboard.win_shortcuts && s.keyboard.hold_for_help);
        assert_eq!(s.win_keys.len(), WIN_KEYS.len() + 18);
        assert_eq!(s.shortcut(&Command::App(2)), "Win+3");
        assert_eq!(s.shortcut(&Command::Panel(Panel::Notices)), "Win+N");
    }

    #[test]
    fn los_atajos_de_cada_uno_mandan() {
        let s = Settings::parse("[keys]\n\"win+a\" = \"close\"").unwrap();
        assert_eq!(s.win_keys.len(), WIN_KEYS.len() + 17);
        assert_eq!(s.shortcut(&Command::Close), "Win+A");
        assert_eq!(s.shortcut(&Command::Panel(crate::command::Panel::Controls)), "");
        assert!(Settings::parse("[keyboard]\nwin_shortcuts = false").unwrap().win_keys.is_empty());
        let all = Tools { task_manager: true, calculator: true, photos: true, notepad: true, explorer: true };
        assert_eq!(s.tools, all);
        let no = |tool: &str| Settings::parse(&format!("[tools]\n{tool} = false")).unwrap().tools;
        assert_eq!(no("task_manager"), Tools { task_manager: false, ..all.clone() });
        assert_eq!(no("calculator"), Tools { calculator: false, ..all.clone() });
        assert_eq!(no("photos"), Tools { photos: false, ..all.clone() });
        assert_eq!(no("notepad"), Tools { notepad: false, ..all.clone() });
        assert_eq!(no("explorer"), Tools { explorer: false, ..all });
    }

    #[test]
    fn los_botones_del_centro_de_control_se_eligen() {
        let of = |text: &str| Settings::parse(&format!("[controls]\n{text}"));
        let usual = Settings::parse("").unwrap().controls;
        assert_eq!((usual.tiles.first(), usual.brightness), (Some(&Tile::Network), true));
        let own = of("tiles = ['night', 'wifi']\nbrightness = false").unwrap().controls;
        assert_eq!(own, Controls { tiles: vec![Tile::Night, Tile::Wifi], brightness: false });
        assert_eq!(of("brightness = false").unwrap().controls.tiles, usual.tiles);
        // Repetido no hace falta y ninguno también vale.
        assert_eq!(of("tiles = ['night', 'wifi', 'night']").unwrap().controls.tiles, own.tiles);
        assert!(of("tiles = []").unwrap().controls.tiles.is_empty());
        // Como los escribe Tessera al elegirlos en el menú.
        assert_eq!(of(&format!("tiles = {}", Tile::written(&Tile::ALL))).unwrap().controls.tiles, Tile::ALL);
        assert_eq!(Tile::written(&[]), "[]");
        let e = of("tiles = ['nocturna']").unwrap_err();
        assert!(e.contains("nocturna") && e.contains("night"), "{e}");
    }

    #[test]
    fn el_punto_de_los_avisos_necesita_un_boton() {
        let dot = |text: &str| Settings::parse(text).unwrap().dot;
        assert!(dot(DEFAULT) && !dot(&format!("{DEFAULT}\n[notices]\ndot = false")));
        assert!(!dot(""));
        // Vale en cualquier sitio.
        let widget = |click: &str| {
            let button = format!("{{type='row', children=[{{type='text', text='a', on_click='{click}'}}]}}");
            format!("[[widget]]\nname = 'uno'\nchildren = [{button}]")
        };
        assert!(dot(&widget("toggle notices")) && !dot(&widget("toggle controls")));
        assert!(Settings::parse("[notices]\npunto = false").is_err());
    }

    /// Dónde queda cada texto de la barra y qué hace el clic en cada sitio.
    fn placed(text: &str) -> (Vec<(String, RectF)>, Scene) {
        let s = Settings::parse(text).unwrap();
        let (mut out, area) = (Scene::default(), RectF::new(0.0, 0.0, 1900.0, 48.0));
        crate::ui::bar(&s.bars[0].zones, area, None, &Data::default(), &Mono, &mut out);
        let text = |o: &Op| if let Op::Text { rect, text, .. } = o { Some((text.clone(), *rect)) } else { None };
        (out.ops.iter().filter_map(text).collect(), out)
    }

    /// Qué abre el clic en cada texto de la barra.
    fn opens(text: &str) -> Vec<Option<Panel>> {
        let (texts, s) = placed(text);
        let at = |r: &RectF| s.at(r.x + r.w / 2.0, r.y + r.h / 2.0).map(|i| &s.hits[i].command);
        let panel = |c: Option<&Command>| if let Some(Command::Panel(p)) = c { Some(*p) } else { None };
        texts.iter().map(|(_, r)| panel(at(r))).collect()
    }

    #[test]
    fn la_hora_de_la_barra_abre_los_avisos() {
        let click = r#" on_click = "toggle controls","#;
        assert_eq!(DEFAULT.matches(click).count(), 1);
        let (texts, s) = placed(DEFAULT);
        let (before, _) = placed(&DEFAULT.replace(click, ""));
        // Partir la fila en dos no mueve nada de sitio.
        assert_eq!(texts, before);
        let own = |p| s.hits.iter().find(|h| h.command == Command::Panel(p)).unwrap().rect;
        let (controls, notices) = (own(Panel::Controls), own(Panel::Notices));
        let [.., icon, volume, date, hour] = &texts[..] else { panic!("{texts:?}") };
        for (_, r) in [icon, volume] {
            assert!(controls.common(r) == Some(*r) && notices.common(r).is_none(), "{r:?} {notices:?}");
        }
        for (_, r) in [date, hour] {
            assert!(notices.common(r) == Some(*r) && controls.common(r).is_none(), "{r:?} {controls:?}");
        }
    }

    #[test]
    fn la_fila_de_la_barra_solo_se_parte_si_dice_la_hora() {
        use Panel::{Controls as C, Notices as N};
        let row =
            |c: &str| opens(&format!("[[bar]]\nright = [{{type='row', on_click='toggle controls', children=[{c}]}}]"));
        let volume = "{type='text', text='{volume}%'}";
        let clock = "{type='column', children=[{type='text', text='{time:%H:%M}'}, {type='text', text='{time:%d}'}]}";
        let icon = "{type='icon', icon='clock'}";
        assert_eq!(row(&format!("{volume}, {clock}")), [C, N, N].map(Some));
        assert_eq!(row(&format!("{clock}, {volume}")), [N, N, C].map(Some));
        // Lo que no dice nada va con lo que tiene detrás, y si no hay, con lo de delante.
        assert_eq!(row(&format!("{icon}, {volume}, {icon}, {clock}, {icon}")), [C, C, N, N, N, N].map(Some));
        assert_eq!(row(clock), [N, N].map(Some));
        assert_eq!(row(&format!("{icon}, {volume}")), [C, C].map(Some));
        assert_eq!(row(icon), [Some(C)]);
        // Con las dos cosas en el mismo texto se queda como estaba.
        assert_eq!(row("{type='text', text='{volume} {time:%H}'}"), [Some(C)]);
        // Lo que diga cada uno manda.
        let own = "{type='text', text='{time:%H}', on_click='toggle controls'}";
        assert_eq!(row(&format!("{volume}, {own}")), [C, C].map(Some));
        assert_eq!(opens(&format!("[[bar]]\nleft = [{own}]")), [Some(C)]);
        let other = format!("[[bar]]\nleft = [{{type='row', on_click='toggle tray', children=[{volume}, {clock}]}}]");
        assert_eq!(opens(&other), [Some(Panel::Tray); 3]);
        // Una columna se parte igual, y lo que ocupa un hueco sigue empujando.
        let hour = "{type='text', text='{time:%H:%M}'}";
        for node in ["type='column'", "type='row', width=300, padding=6, gap=3", "type='column', height=46, gap=1"] {
            let of = |click: &str| {
                format!("[[bar]]\nright = [{{{node}, {click} children=[{volume}, {{type='spacer'}}, {icon}, {hour}]}}]")
            };
            let split = of("on_click='toggle controls',");
            assert_eq!(placed(&split).0, placed(&of("")).0, "{node}");
            assert_eq!(opens(&split), [C, N, N].map(Some), "{node}");
        }
        // También dentro de otra fila.
        let deep = format!(
            "{{type='row', children=[{{type='row', on_click='toggle controls', children=[{volume}, {clock}]}}]}}"
        );
        assert_eq!(opens(&format!("[[bar]]\nleft = [{deep}]")), [C, N, N].map(Some));
    }

    #[test]
    fn un_archivo_vacio_funciona() {
        Settings::parse("").unwrap();
    }

    #[test]
    fn errores_con_ubicacion() {
        for (text, expect) in [
            ("[tiling]\ngapp = 3", "gapp"),
            ("[keys]\n\"alt+h\" = \"volar\"", "alt+h"),
            ("[keys]\n\"alt+h\" = \"close\"\n\"ALT+H\" = \"close\"", "repite"),
            ("[[bar]]\nleft = [{type='text', text='{nada}'}]", "bar 1: left, elemento 1"),
            ("[[bar]]\nbackground = '$x'", "«x»"),
            ("[[widget]]\nenabled = false\nname = 'w'\nchildren = [{type='gauge'}]", "value"),
            ("[[widget]]\nchildren = [{type='text', text='{custom:gpu}'}]", "[[source]]"),
            ("[[rule]]\nfloat = true", "rule 1"),
            ("[animations]\nduration_ms = 99999", "duration_ms"),
            ("[theme]\nfont_size = nan", "font_size"),
            ("[[bar]]\nleft = [{type='icon', icon='nada'}]", "«nada»"),
            ("[launcher]\nweb = 'file:///c:/{}'", "launcher.web"),
            ("[glass]\nbar = 1.5", "glass.bar"),
        ] {
            let e = Settings::parse(text).unwrap_err();
            assert!(e.contains(expect), "{text} -> {e}");
        }
    }

    #[test]
    fn el_tamano_de_la_barra_cambia_el_sitio_que_ocupa() {
        let bar = |text: &str| Settings::parse(&format!("[[bar]]\n{text}"));
        assert_eq!(bar("").unwrap().bars[0].scale, 1.0);
        assert!(bar("scale = 1").unwrap().shape() == bar("").unwrap().shape());
        assert!(bar("scale = 1.15").unwrap().shape() != bar("").unwrap().shape());
        assert!(bar("scale = 9").unwrap_err().contains("scale"));
    }

    #[test]
    fn limita_la_anidacion() {
        let mut n = "{type='spacer'}".to_string();
        for _ in 0..20 {
            n = format!("{{type='row', children=[{n}]}}");
        }
        assert!(Settings::parse(&format!("[[widget]]\nchildren=[{n}]")).unwrap_err().contains("niveles"));
    }
}
