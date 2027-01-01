//! Ventana corriente con el aspecto de Tessera: marco, bucle, desplazamiento y menú.
//! La usan los programas que van aparte; cada uno pone solo su contenido.
//!
//! Como en [`crate::app`], el procedimiento de ventana solo encola. La excepción es mover
//! o cambiar de tamaño, y llevar archivos con el ratón: Windows entra entonces en su propio
//! bucle y se atiende desde él.

use crate::board::{self, Board};
use crate::glass::Style;
use crate::glazier::{Glance, Glazier, NoGlass};
use crate::surface::{self, Renderer, Surface};
use crate::win::{self, wheel_lines, wide};
use crate::{animator, clipboard, drag, hand, log, paths, sample};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell, RefMut};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use tessera_core::anim::Track;
use tessera_core::command::Command;
use tessera_core::config::{DEFAULT, Settings};
use tessera_core::drag::{Fate, Held, Load};
use tessera_core::geom::{Rect, Spot};
use tessera_core::menu::{self, Does, Item};
use tessera_core::panels::Look;
use tessera_core::ui::{Color, Op, RectF, Scene, Scroll};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, INFINITE, ReleaseMutex, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

/// Con `TESSERA_STATE_DIR`, escribe [`Program::describe`] en un archivo. Para las pruebas.
pub const WM_DESCRIBE: u32 = WM_APP + 1;
const WM_WAKE: u32 = WM_APP + 2;
/// Le pasa algo a la ventana de otro programa: qué aviso es y de cuál.
const WM_OTHER: u32 = WM_APP + 3;
/// Otra copia ha pasado unos archivos, que están en [`HANDED`].
const WM_HANDED: u32 = WM_APP + 4;
/// Toca otro cuadro de lo que se mueve: [`Beats`].
const WM_BEAT: u32 = WM_APP + 5;
/// Alguien empieza o deja de capturar la pantalla.
const WM_CAPTURES: u32 = WM_APP + 6;

/// `DWMWA_REDIRECTIONBITMAP_ALPHA`, desde Windows 11 24H2.
const SEE_THROUGH: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(39);
/// Reloj que mira qué hay detrás del vidrio.
const T_BEHIND: usize = 1;
/// El que pide el programa con [`Window::wake_in`].
const T_PROGRAM: usize = 2;
/// El tablero se perdió con el compositor de Windows, y hay que volver a hacerlo.
const T_BOARD: usize = 3;
/// Cada cuánto se mira qué ventanas hay detrás del vidrio, en milisegundos. Windows avisa de la que pasa
/// delante y de la que se arrastra, pero no de la que se abre por detrás o se cierra ella sola. Mientras
/// todo siga igual, cada vez menos.
const SOON: u32 = 1000;
const LATE: u32 = 4000;
/// Reloj de los submenús.
const T_MENU: usize = 4;
/// Lo que se espera con el ratón parado para abrir o cerrar un submenú: da tiempo a llegar
/// hasta él en diagonal, pasando por encima de otros elementos.
const LINGER: u32 = 160;

/// Las capas del tablero: el fondo, lo que ponga el programa entre las dos, y el dibujo.
const BACK_LAYER: u8 = 0;
const FRONT_LAYER: u8 = 255;

/// Lo que se aparta una ventana de otra igual que ya está en su sitio, en puntos.
const CASCADE: f32 = 32.0;

/// Lo que avanza una lista por cada renglón de los que mueve la rueda, en puntos.
const LINE: f32 = 32.0;
const GLIDE: f32 = 0.24;
/// El orden de una lista se respeta mientras el puntero se haya movido hace poco.
const BUSY: Duration = Duration::from_secs(2);
/// Cada cuánto se mira si ya se puede acabar, en milisegundos, si no llega ningún aviso: [`stay_while`].
const CHECK: u32 = 250;
/// Lo que lleva una tecla que ya estaba apretada.
const HELD: isize = 1 << 30;

/// La otra copia abierta no contesta.
pub const STUCK: i32 = 2;

pub struct Options {
    pub class: PCWSTR,
    /// En español y en inglés.
    pub title: (&'static str, &'static str),
    /// En puntos.
    pub size: (f32, f32),
    pub min: (f32, f32),
    /// Dónde se recuerda, en la carpeta de estado.
    pub memory: &'static str,
    /// Lo que se pide al abrirla, para [`Input::Asked`]. Cero, nada.
    pub ask: usize,
    /// Lo suyo son imágenes que mueve el compositor, en [`Window::board`], y el dibujo va encima
    /// ocupando solo su trozo.
    pub board: bool,
    /// Sigue el puntero y tiene algo que se mueve por su cuenta: le llegan [`Input::Pointer`],
    /// [`Input::Release`] y [`Input::Wheel`], y se llama a [`Program::step`].
    pub live: bool,
    /// Puede haber varias abiertas, y unas pueden pasarles archivos a otras: [`Input::Dropped`].
    pub many: bool,
    /// Se le pueden soltar archivos encima: también [`Input::Dropped`].
    pub drops: bool,
}

/// El puntero del ratón sobre la ventana.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pointer {
    #[default]
    Arrow,
    /// El de escribir.
    Text,
    /// El de ensanchar algo hacia los lados.
    Sides,
    Hidden,
}

impl Pointer {
    pub(crate) fn show(self) {
        let load = |shape| unsafe { LoadCursorW(None, shape) }.ok();
        let shape = match self {
            Pointer::Arrow => load(IDC_ARROW),
            Pointer::Text => load(IDC_IBEAM),
            Pointer::Sides => load(IDC_SIZEWE),
            Pointer::Hidden => None,
        };
        unsafe { SetCursor(shape) };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Mods {
    /// Las que están pulsadas en el aviso que se está atendiendo.
    pub fn held() -> Self {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        Self { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU) }
    }
    fn pack(self) -> isize {
        self.ctrl as isize | (self.shift as isize) << 1 | (self.alt as isize) << 2
    }
    fn unpack(v: isize) -> Self {
        Self { ctrl: v & 1 != 0, shift: v & 2 != 0, alt: v & 4 != 0 }
    }
}

/// Lo que pasa en la ventana, ya traducido.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Press {
        on: Option<Command>,
        right: bool,
    },
    Click(Command),
    Double(Option<Command>),
    /// Clic derecho o tecla Menú: dónde saldría el menú, en píxeles de la pantalla.
    Menu((i32, i32)),
    /// Elemento elegido del menú abierto con [`Window::menu`].
    Chosen(usize),
    /// Con un menú abierto, las flechas que no sirven en él: hacia la derecha, verdadero. Es para pasar al
    /// de al lado.
    Beside(bool),
    Key(VIRTUAL_KEY, Mods),
    Text(String),
    /// Empieza o deja de verse.
    Seen(bool),
    /// Pasa a ser la ventana activa, o deja de serlo.
    Front(bool),
    Woken,
    /// Se abrió, o se volvió a abrir, para algo concreto: [`Options::ask`].
    Asked(usize),
    /// Con [`Options::live`], por dónde va el puntero, en píxeles de la ventana. Llega también antes
    /// de cada [`Input::Press`].
    Pointer(Option<(i32, i32)>),
    /// Con [`Options::live`], se suelta el botón, o Windows le da el ratón a otra ventana.
    Release,
    /// Con [`Options::live`], la rueda: hacia delante, positivo.
    Wheel {
        turns: f32,
        at: (i32, i32),
        mods: Mods,
    },
    /// Con [`Options::live`], la rueda que va a los lados, o dos dedos en un panel táctil: hacia la
    /// derecha, positivo.
    Sideways {
        turns: f32,
        at: (i32, i32),
    },
    /// El botón del medio, pulsado y soltado sobre lo mismo.
    Middle(Command),
    /// Con [`Options::drops`] o [`Options::many`], unos archivos para abrir.
    Dropped(Vec<PathBuf>),
    /// Se ha puesto o se ha quitado un disco.
    Drives,
}

pub trait Program {
    /// Qué se ve en un hueco de `room` puntos con la lista subida `by`.
    fn draw(&mut self, room: (f32, f32), by: f32, look: &Look, r: &Renderer) -> Scene;
    fn on(&mut self, e: Input, w: &mut Window);
    /// Con [`Options::live`], coloca lo suyo como va en este instante. Se llama antes de enseñar la
    /// ventana, después de atender lo que pase y en cada cuadro mientras algo se mueva; si pide
    /// otro dibujo, sale con ese mismo cuadro. Devuelve si lo suyo sigue moviéndose.
    fn step(&mut self, _w: &mut Window, _now: f64) -> bool {
        false
    }
    /// Con Mayús+F10 sale el menú, como con la tecla que hay para eso, salvo que el programa la use para otra
    /// cosa.
    fn has_own_f10(&self) -> bool {
        false
    }
    /// Se pide cerrarla: con la «x», con el teclado o desde la barra de tareas.
    fn close(&mut self, w: &mut Window) {
        w.close();
    }
    /// Windows se apaga o cierra la sesión, y puede que después no haya otra ocasión: hay que dejarlo
    /// todo guardado antes de volver. Si no se puede, devuelve por qué, y Windows se lo pregunta a quien
    /// lo use.
    fn ending(&mut self, _w: &mut Window) -> Option<String> {
        None
    }
    /// Con [`drag::receive`], el ratón trae unos archivos por encima de la ventana, sin soltarlos aún.
    fn enter(&mut self, _load: Load, _w: &mut Window) {}
    /// Pasan por un sitio de ella, en píxeles. Devuelve qué pasaría si se soltaran ahí, si se puede.
    fn over(&mut self, _at: (i32, i32), _held: Held, _w: &mut Window) -> Option<Fate> {
        None
    }
    /// Se van sin que se hayan soltado.
    fn off(&mut self, _w: &mut Window) {}
    /// Se sueltan. Las rutas pueden no ser las del principio, y no hay ninguna si aún no son archivos. Si hay algo que
    /// hacer con ellos devuelve un número para [`Program::is_landing`].
    fn land(
        &mut self,
        _paths: Vec<String>,
        _loose: Option<drag::Loose>,
        _at: (i32, i32),
        _held: Held,
        _w: &mut Window,
    ) -> Option<u64> {
        None
    }
    /// Lo que se soltó sigue sin estar en su sitio, y quien lo trajo no puede borrarlo todavía.
    fn is_landing(&self, _n: u64) -> bool {
        false
    }
    /// También con [`drag::receive`], algo de otra ventana igual, o de esta, pasa por encima: por dónde, en píxeles, o
    /// nada si se va. Devuelve si ahí se lo quedaría.
    fn pass(&mut self, _at: Option<(i32, i32)>, _w: &mut Window) -> bool {
        false
    }
    /// Se suelta. Devuelve si se lo queda.
    fn adopt(&mut self, _all: &[u8], _at: (i32, i32), _w: &mut Window) -> bool {
        false
    }
    /// Lo que quiere recordar para la próxima vez.
    fn keep(&self) -> Value;
    /// Para las pruebas.
    fn describe(&self, w: &Window) -> Value;
}

/// Despierta a la ventana desde otro hilo.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(&self) {
        let _ = unsafe { PostMessageW(Some(win::hwnd(self.0)), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

#[derive(Serialize, Deserialize)]
struct Memory {
    rect: Rect,
    #[serde(default)]
    zoomed: bool,
    #[serde(default)]
    own: Value,
}

/// El tablero de la ventana, con la hoja de su fondo.
struct Desk {
    board: Rc<RefCell<Board>>,
    back: board::Id,
    /// De qué color está el fondo, si ya lo está.
    painted: Option<Color>,
}

/// Dónde se pone un menú, con lo que mide y el sitio que hay.
type Place = Box<dyn Fn(i32, i32, Rect) -> (i32, i32)>;

/// Un menú abierto, o el submenú de un elemento del anterior.
struct Level {
    surface: Surface,
    items: Vec<Item<usize>>,
    selected: Option<usize>,
    /// De qué elemento salió.
    from: usize,
    place: Place,
    /// Lo que puede ocupar de su pantalla.
    area: Rect,
}

pub struct Window {
    options: Options,
    surface: Surface,
    renderer: Renderer,
    settings: Settings,
    /// El aspecto con el que se dibuja: el de la configuración, o el que va sobre vidrio.
    look: Look,
    glazier: Glazier,
    desk: Option<Desk>,
    /// El programa tiene algo moviéndose.
    lively: bool,
    /// A pantalla completa, cómo estaba antes.
    full: Option<WINDOWPLACEMENT>,
    title: String,
    /// Mientras se ve el vidrio: si cambia la ventana activa o se arrastra alguna.
    others: Vec<Hook>,
    /// Los pasos de la que se arrastra.
    dragged: Option<Hook>,
    /// Cada cuánto se mira ahora qué hay detrás. Cero, nunca.
    every: u32,
    /// Cuándo se guardó la configuración que se está usando.
    stamp: Option<SystemTime>,
    scroll: Track,
    /// Lo subida que estaba la lista cuando se dibujó.
    drawn_at: f32,
    /// Corre alguna de las que mueve el programa.
    slides: bool,
    /// Dónde está lo último que se quiso enseñar, para el menú del teclado.
    focus: Option<RectF>,
    /// Falta mover la lista hasta ello: se hace con el dibujo que ya lo tiene.
    unseen: bool,
    /// El menú abierto y sus submenús.
    menu: Vec<Level>,
    /// Sobre cuál de ellos está el ratón, y en qué sitio de la pantalla.
    over: usize,
    pointer: (i32, i32),
    /// El menú del que se acaba de elegir algo, mientras se atiende.
    chosen: Vec<Level>,
    /// Botón pulsado: lo que había debajo. Hasta soltarlo no se cambia el dibujo, para que
    /// un clic no pueda acabar en otra cosa.
    held: Option<Option<Command>>,
    dragging: bool,
    /// Lo pulsado lo arrastra el programa: se sigue dibujando, y al soltarlo no es un clic.
    grabbed: bool,
    /// Lo mismo con el botón del medio, que no detiene nada.
    middle: Option<Command>,
    /// Media letra de las que Windows manda en dos partes.
    half: Option<u16>,
    /// Dónde se le ha dicho a Windows que está el cursor de escribir.
    caret: Option<Rect>,
    moved_at: Option<Instant>,
    seen: bool,
    locked: bool,
    stale: bool,
    quit: bool,
    /// Lo que se ha dejado para después: [`Window::outside`].
    outside: Option<Box<dyn FnOnce()>>,
    started: Instant,
    /// Último sitio sin maximizar.
    normal: Rect,
    paints: u64,
    /// Las veces que se ha mirado qué hay detrás del vidrio.
    glances: u64,
}

impl Window {
    /// Hay que volver a dibujar.
    pub fn refresh(&mut self) {
        self.stale = true;
    }

    /// Si corre alguna de las listas que mueve el programa. Mientras, lo que pasa por debajo del puntero no se
    /// enciende.
    pub fn slides(&mut self, on: bool) {
        if std::mem::replace(&mut self.slides, on) != on {
            self.run(self.now());
        }
    }

    /// Pone la lista por donde va, y dice por dónde.
    fn run(&mut self, now: f64) -> f32 {
        let by = self.scroll.at(now);
        self.surface.scroll(by, self.slides || self.scroll.moves(now), now);
        by
    }

    /// Mueve la lista lo justo para que se vea una zona de ella.
    pub fn reveal(&mut self, r: RectF) {
        (self.focus, self.unseen, self.stale) = (Some(r), true, true);
    }

    /// Vuelve al principio de una vez: lo que se enseña es otra cosa.
    pub fn top(&mut self) {
        self.jump(0.0);
    }

    /// Lo mismo, pero con la lista ya bajada.
    pub fn jump(&mut self, by: f32) {
        (self.focus, self.unseen, self.stale) = (None, false, true);
        self.scroll = Track::new(by);
    }

    /// Mueve la lista lo que la rueda. Con [`Options::live`] la rueda es del programa, y la usa si
    /// quiere.
    pub fn roll(&mut self, turns: f32) {
        let page = self.list().map_or(0.0, |s| s.clip.h);
        let by = -turns * (wheel_lines() * LINE).min(page);
        let seconds = if turns.abs() < 1.0 { GLIDE / 4.0 } else { GLIDE };
        self.slide(self.scroll.goal() + by, seconds);
    }

    /// Abre un menú. Lo elegido llega como [`Input::Chosen`].
    pub fn menu(&mut self, items: Vec<Item<usize>>, at: (i32, i32)) {
        let place = move |w, h, area: Rect| {
            let x = if at.0 + w > area.right() { at.0 - w } else { at.0 };
            let y = if at.1 + h > area.bottom() { at.1 - h } else { at.1 };
            (x, y)
        };
        self.open_menu(items, at, Box::new(place));
    }

    /// Lo mismo, pegado a un botón y sin taparlo: debajo o, si no cabe o se prefiere con `up`, encima.
    pub fn menu_by(&mut self, items: Vec<Item<usize>>, r: Rect, up: bool) {
        let place = move |_, h, area: Rect| {
            let (above, below) = (r.y - h, r.bottom());
            let is_up = above >= area.y && (up || below + h > area.bottom());
            (r.x, if is_up { above } else { below })
        };
        self.open_menu(items, r.center(), Box::new(place));
    }

    /// En la pantalla en la que está `at`.
    fn open_menu(&mut self, items: Vec<Item<usize>>, at: (i32, i32), place: Place) {
        self.close_menu();
        let screens = win::screens();
        let Some(screen) = screens.iter().find(|s| s.full.contains(at.0, at.1)).or(screens.first()) else { return };
        self.pointer = win::pointer();
        self.open_level(items, 0, screen, place);
    }

    /// Cambia lo que lleva el menú abierto, con el submenú que tenga desplegado. Sigue marcado lo mismo, si aún está.
    pub fn change_menu(&mut self, items: Vec<Item<usize>>) {
        self.set_menu(items, menu::follow);
    }

    /// Al atender [`Input::Chosen`]: el menú no se cierra, y enseña cómo queda ahora. Lo elegido puede decir ya otra
    /// cosa, y lo que se sigue es su puesto.
    pub fn keep_menu(&mut self, items: Vec<Item<usize>>) {
        self.menu = std::mem::take(&mut self.chosen);
        self.set_menu(items, |_, now, n| (n < now.len()).then_some(n));
    }

    /// `follow` dice en qué puesto está ahora lo que estaba en otro.
    fn set_menu(
        &mut self,
        items: Vec<Item<usize>>,
        follow: impl Fn(&[Item<usize>], &[Item<usize>], usize) -> Option<usize>,
    ) {
        let mut items = menu::tidy(items);
        for i in 0..self.menu.len() {
            let deeper = self.menu.get(i + 1).and_then(|l| follow(&self.menu[i].items, &items, l.from));
            let inner = deeper.and_then(|n| match &items[n].does {
                Does::More(v) => Some((n, menu::tidy(v.clone()))),
                _ => None,
            });
            let l = &mut self.menu[i];
            let selected = l.selected.and_then(|n| follow(&l.items, &items, n));
            let is_same = l.selected == selected && l.items == items;
            (l.items, l.selected) = (items, selected);
            if !is_same {
                self.draw_level(i);
            }
            let Some((from, inner)) = inner else { return self.menu.truncate(i + 1) };
            self.menu[i + 1].from = from;
            items = inner;
        }
    }

    fn close_menu(&mut self) {
        self.menu.clear();
        let _ = unsafe { KillTimer(Some(self.surface.hwnd), T_MENU) };
    }

    fn open_level(&mut self, items: Vec<Item<usize>>, from: usize, screen: &win::Screen, place: Place) {
        let items = menu::tidy(items);
        if items.is_empty() {
            return;
        }
        let mut surface = match Surface::panel(screen.id, screen.scale, false) {
            Ok(s) => s,
            Err(e) => return log::line(&format!("menú: {}", e.message())),
        };
        (surface.animated, surface.hover) = (false, self.look.hover());
        surface.glass = self.glazier.glass.clone();
        self.menu.push(Level { surface, items, selected: None, from, place, area: screen.work });
        let last = self.menu.len() - 1;
        self.draw_level(last);
        self.menu[last].surface.show(true);
    }

    /// Abre el submenú de un elemento, si lo tiene, y cierra los que estorben.
    fn open_submenu(&mut self, level: usize, n: usize) {
        if self.menu.get(level + 1).is_some_and(|l| l.from == n) {
            return;
        }
        self.menu.truncate(level + 1);
        let Some(l) = self.menu.get(level) else { return };
        let Some(Does::More(items)) = l.items.get(n).map(|i| &i.does) else { return };
        let (items, parent, scale) = (items.clone(), l.surface.rect, l.surface.scale);
        let top = parent.y + ((menu::top_of(&l.items, n) - menu::top_of(&items, 0)) * scale).round() as i32;
        let Some(screen) = win::screens().into_iter().find(|s| s.id == l.surface.monitor) else { return };
        let place = move |w, _, area: Rect| {
            // Se monta un poco sobre el otro; si no cabe a la derecha, sale a la izquierda.
            let lap = (4.0 * scale).round() as i32;
            let right = parent.right() - lap;
            (if right + w > area.right() { parent.x - w + lap } else { right }, top)
        };
        self.open_level(items, n, &screen, Box::new(place));
    }

    /// El puntero se ha movido hace nada, o hay un menú abierto: que no cambie el orden.
    pub fn busy(&self) -> bool {
        !self.menu.is_empty() || self.held.is_some() || self.moved_at.is_some_and(|t| t.elapsed() < BUSY)
    }

    pub fn close(&mut self) {
        self.quit = true;
    }

    /// Hace algo en cuanto se acabe de atender esto. Es para lo que tiene un bucle propio, como llevar archivos con
    /// el ratón: la ventana sigue a lo suyo mientras dura.
    pub fn outside(&mut self, f: impl FnOnce() + 'static) {
        self.outside = Some(Box::new(f));
    }

    /// Al atender [`Input::Press`]: lo que se ha pulsado se arrastra hasta que se suelte.
    pub fn grab(&mut self) {
        self.grabbed = self.held.is_some();
    }

    /// Lo que hay en un sitio de la ventana, en píxeles.
    pub fn at(&self, (x, y): (i32, i32)) -> Option<&Command> {
        self.surface.hit(x, y).map(|h| &h.command)
    }

    /// Donde pone sus imágenes un programa que pidió [`Options::board`].
    pub fn board(&self) -> Option<RefMut<'_, Board>> {
        self.desk.as_ref().map(|d| d.board.borrow_mut())
    }

    /// Lo que mide el hueco, en píxeles, y cuántos hay por punto.
    pub fn size(&self) -> (i32, i32) {
        (self.surface.rect.w, self.surface.rect.h)
    }

    /// Lo que mide cuando no ocupa toda la pantalla, en puntos.
    pub fn usual(&self) -> (f32, f32) {
        (self.normal.w as f32 / self.surface.scale, self.normal.h as f32 / self.surface.scale)
    }

    pub fn scale(&self) -> f32 {
        self.surface.scale
    }

    /// Dónde empieza el hueco en la pantalla.
    pub fn origin(&self) -> (i32, i32) {
        (self.surface.rect.x, self.surface.rect.y)
    }

    /// Manda [`Input::Woken`] dentro de un rato. Cada vez vale solo la última que se pida.
    pub fn wake_in(&self, ms: u32) {
        unsafe { SetTimer(Some(self.surface.hwnd), T_PROGRAM, ms, None) };
    }

    /// Lo que se ve el dibujo, de 0 a 1, sin volver a hacerlo.
    pub fn veil(&mut self, opacity: f32) {
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        if std::mem::replace(&mut self.surface.alpha, alpha) != alpha
            && let Err(e) = self.surface.place()
        {
            log::line(&format!("dibujo: {}", e.message()));
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if self.title != title {
            self.title = title.into();
            let text = wide(title);
            let _ = unsafe { SetWindowTextW(self.surface.hwnd, PCWSTR(text.as_ptr())) };
        }
    }

    /// Qué puntero se ve mientras esté sobre la ventana.
    pub fn pointer(&self, p: Pointer) {
        if POINTER.replace(p) != p {
            p.show();
        }
    }

    /// Dónde está el cursor de escribir, si lo hay. Lo dibuja el programa; se le dice a Windows para que
    /// lo sigan la lupa y los lectores de pantalla, y para que salgan al lado las ventanas que ayudan a
    /// escribir, como la de los emojis o las del japonés.
    pub fn caret(&mut self, at: Option<RectF>) {
        let h = self.surface.hwnd;
        let px = |v: f32| (v * self.surface.scale).round() as i32;
        // Solo hay uno para todas las ventanas: es de la que tiene el teclado.
        let at = at.filter(|_| unsafe { GetFocus() } == h);
        let at = at.map(|r| Rect::new(px(r.x), px(r.y), px(r.w).max(1), px(r.h).max(1)));
        if at == self.caret {
            return;
        }
        let size = |r: Option<Rect>| r.map(|r| (r.w, r.h));
        unsafe {
            if let Some(r) = at {
                if size(at) != size(self.caret) {
                    let _ = CreateCaret(h, None, r.w, r.h);
                }
                let _ = SetCaretPos(r.x, r.y);
            } else {
                let _ = DestroyCaret();
            }
        }
        self.caret = at;
    }

    pub fn is_full(&self) -> bool {
        self.full.is_some()
    }

    /// Ocupa toda la pantalla, sin marco, o vuelve a donde estaba. Es la manera de
    /// devblogs.microsoft.com/oldnewthing/20100412-00/?p=14353.
    pub fn set_full(&mut self, on: bool) {
        if on == self.is_full() {
            return;
        }
        self.close_menu();
        let h = self.surface.hwnd;
        let frame = WS_OVERLAPPEDWINDOW | WS_MAXIMIZE;
        let style = win::style(h).0;
        let flags = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
        if let Some(was) = self.full.take() {
            unsafe {
                SetWindowLongPtrW(h, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW).0 as isize);
                let _ = SetWindowPlacement(h, &was);
                let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, flags | still);
            }
        } else {
            let mut was = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let screens = win::screens();
            let Some(area) = screens.iter().find(|s| s.id == win::monitor_of(h)).map(|s| s.full) else { return };
            unsafe {
                if GetWindowPlacement(h, &mut was).is_err() {
                    return;
                }
                self.full = Some(was);
                SetWindowLongPtrW(h, GWL_STYLE, (style & !frame).0 as isize);
                let _ = SetWindowPos(h, Some(HWND_TOP), area.x, area.y, area.w, area.h, flags);
            }
        }
        self.glaze();
        self.stale = true;
    }

    pub fn hwnd(&self) -> HWND {
        self.surface.hwnd
    }

    pub fn waker(&self) -> Waker {
        Waker(self.surface.hwnd.0 as isize)
    }

    /// Siempre encima de las demás ventanas, o como una más.
    pub fn stay_on_top(&self, on: bool) {
        let place = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.surface.hwnd, Some(place), 0, 0, 0, 0, flags) };
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// El aspecto con el que se dibuja ahora.
    pub fn look(&self) -> &Look {
        &self.look
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    pub fn is_seen(&self) -> bool {
        self.seen
    }

    /// El hueco para dibujar, en puntos.
    pub fn room(&self) -> (f32, f32) {
        let r = self.surface.rect;
        (r.w as f32 / self.surface.scale, r.h as f32 / self.surface.scale)
    }

    pub fn scrolled(&self) -> f32 {
        self.scroll.goal()
    }

    /// Dónde está en la pantalla lo que da una orden, si se ve.
    pub fn place_of(&self, c: &Command) -> Option<Rect> {
        self.surface.place_of(c)
    }

    /// Para las pruebas: lo que se lee en un trozo de la pantalla, según se ha dibujado.
    pub fn reads(&self, zone: Rect) -> Vec<&str> {
        let mut all = vec![];
        for op in &self.surface.scene.ops {
            if let Op::Text { rect, text, .. } = op
                && let at = self.surface.on_screen(*rect)
                && zone.contains(at.x, at.y)
            {
                all.push(text.as_str());
            }
        }
        all
    }

    pub fn has_menu(&self) -> bool {
        !self.menu.is_empty()
    }

    /// Los segundos que lleva abierta: la hora de sus movimientos.
    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Lo que dura un movimiento; cero si se apagaron las animaciones.
    fn pace(&self, seconds: f32) -> f32 {
        if self.settings.animations.enabled { seconds } else { 0.0 }
    }

    fn list(&self) -> Option<Scroll> {
        self.surface.scene.ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None })
    }

    fn slide(&mut self, to: f32, seconds: f32) {
        let most = self.list().map_or(0.0, |s| (s.long - s.clip.h).max(0.0));
        let (now, seconds) = (self.now(), self.pace(seconds));
        self.scroll.go(to.clamp(0.0, most), now, seconds);
    }

    fn moving(&self) -> bool {
        self.seen
            && (self.surface.busy()
                || self.lively
                || self.desk.as_ref().is_some_and(|d| d.board.borrow().busy())
                || self.scroll.moves(self.now())
                || self.menu.iter().any(|l| l.surface.busy()))
    }

    /// Lo que cambia en un cuadro. El programa coloca lo suyo, y con tablero eso y el dibujo salen a la
    /// vez.
    fn show(&mut self, p: &mut dyn Program) {
        if self.options.live && self.seen {
            let now = self.now();
            self.lively = p.step(self, now);
        }
        self.draw(p);
        let board = self.desk.is_some() && self.seen;
        if board {
            self.lay_back();
        }
        let Some(d) = self.desk.as_ref().filter(|_| board) else { return };
        let done = d.board.borrow_mut().commit();
        if let Err(e) = done {
            self.lost(&e);
        }
    }

    /// El fondo, del color que toque y de lado a lado.
    fn lay_back(&mut self) {
        let black = Color { r: 0, g: 0, b: 0, a: 255 };
        let color = if self.is_full() { black } else { self.look.background };
        let size = (self.surface.rect.w as f32, self.surface.rect.h as f32);
        let Some(d) = &mut self.desk else { return };
        let mut b = d.board.borrow_mut();
        let ready = d.painted == Some(color) || b.paint(d.back, color).is_ok();
        d.painted = ready.then_some(color);
        let _ = b.place(d.back, Board::stretched((0.0, 0.0), size, 1.0));
    }

    /// El tablero no contesta: casi siempre es que Windows está reiniciando su compositor.
    fn lost(&self, e: &windows::core::Error) {
        log::line(&format!("tablero: {}", e.message()));
        unsafe { SetTimer(Some(self.surface.hwnd), T_BOARD, 500, None) };
    }

    fn raise_board(&mut self) {
        let _ = unsafe { KillTimer(Some(self.surface.hwnd), T_BOARD) };
        if let Some(Err(e)) = self.desk.as_ref().map(|d| d.board.borrow_mut().revive()) {
            self.lost(&e);
        }
    }

    /// Un cuadro de lo que se mueve en el dibujo. Lo demás va en [`Window::show`], que se llama
    /// justo después.
    fn step(&mut self) {
        let now = self.now();
        let by = self.run(now);
        // Lo que asoma necesita sus iconos.
        let half = self.list().map_or(f32::MAX, |s| s.clip.h / 3.0);
        if (by - self.drawn_at).abs() > half || (by != self.drawn_at && !self.scroll.moves(now)) {
            self.stale = true;
        }
        // Lo dibujado solo llega un poco más allá de lo que se veía. Si va a hacerse otro
        // enseguida, este enseñaría un hueco.
        if !self.stale || (self.held.is_some() && !self.grabbed) {
            let drawn = self.surface.draw(&self.renderer, now);
            self.count(drawn);
        }
        for l in &mut self.menu {
            let _ = l.surface.draw(&self.renderer, now);
        }
    }

    fn count(&mut self, drawn: windows::core::Result<bool>) {
        match drawn {
            Ok(d) => self.paints += d as u64,
            Err(e) => log::line(&format!("dibujo: {}", e.message())),
        }
    }

    fn draw(&mut self, p: &mut dyn Program) {
        // Lo que se arrastra en un tablero no es del dibujo.
        let waits = self.held.as_ref().is_some_and(|on| on.is_some() || self.desk.is_none());
        let waits = waits && !self.dragging && !self.grabbed;
        if !self.stale || !self.seen || waits || self.surface.rect.w <= 0 || self.surface.rect.h <= 0 {
            return;
        }
        self.stale = false;
        let now = self.now();
        let by = self.scroll.at(now);
        let mut scene = p.draw(self.room(), by, &self.look, &self.renderer);
        let list = scene.ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None });
        let most = list.map_or(0.0, |s| (s.long - s.clip.h).max(0.0));
        if by > most || self.scroll.goal() > most {
            // La lista ha encogido: se dibuja otra vez, ya en su sitio.
            self.scroll = Track::new(most);
            scene.scroll(most);
            self.stale = true;
        }
        self.drawn_at = self.scroll.at(now);
        let drawn = self.surface.present(&self.renderer, self.surface.rect, scene, now);
        self.count(drawn);
        if let (true, Some(r), Some(s)) = (std::mem::take(&mut self.unseen), self.focus, self.list()) {
            let to = self.scroll.goal().max(r.bottom() - s.clip.bottom()).min(r.y - s.clip.y);
            self.slide(to, GLIDE * 0.7);
        }
    }

    fn draw_level(&mut self, n: usize) {
        let now = self.now();
        let Some(l) = self.menu.get_mut(n) else { return };
        let ((w, h), scene) = menu::draw(&l.items, l.selected, &self.look, &self.renderer);
        let px = |v: f32| (v * l.surface.scale).round() as i32;
        let (w, h, area) = (px(w), px(h), l.area);
        let (x, y) = (l.place)(w, h, area);
        let rect = Rect::new(x.min(area.right() - w).max(area.x), y.min(area.bottom() - h).max(area.y), w, h);
        if let Err(e) = l.surface.present(&self.renderer, rect, scene, now) {
            log::line(&format!("menú: {}", e.message()));
        }
    }

    /// Lo que cambia al moverla, taparla o darle otro tamaño.
    fn settle(&mut self, p: &mut dyn Program) {
        let h = self.surface.hwnd;
        let (mut r, mut at) = (RECT::default(), POINT::default());
        let shown = unsafe {
            let _ = GetClientRect(h, &mut r);
            let _ = ClientToScreen(h, &mut at);
            IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool()
        };
        if shown {
            let rect = Rect::new(at.x, at.y, r.right, r.bottom);
            self.stale |= (rect.w, rect.h) != (self.surface.rect.w, self.surface.rect.h);
            let moved = rect != self.surface.rect;
            self.surface.rect = rect;
            if moved {
                self.close_menu();
                if let Err(e) = self.surface.place() {
                    log::line(&format!("vidrio: {}", e.message()));
                }
            }
            self.surface.monitor = win::monitor_of(h);
            if !self.is_full() && !unsafe { IsZoomed(h) }.as_bool() {
                self.normal = rect;
            }
        }
        let seen = shown && !self.locked;
        self.surface.follow(seen);
        if seen != self.seen {
            self.seen = seen;
            self.stale = true;
            self.watch_behind();
            if !seen {
                self.close_menu();
                self.surface.sleep();
                surface::give_back();
            }
            p.on(Input::Seen(seen), self);
        }
    }

    fn theme(&mut self) {
        let k = &self.settings.look;
        let (h, back) = (self.surface.hwnd, win::colorref(k.background));
        win::set_dwm(h, DWMWA_USE_IMMERSIVE_DARK_MODE, !k.background.is_light() as u32);
        win::set_dwm(h, DWMWA_CAPTION_COLOR, back);
        win::set_dwm(h, DWMWA_TEXT_COLOR, win::colorref(k.text));
        BACK.set(back);
        self.surface.animated = self.settings.animations.enabled;
        self.glaze();
        self.renderer.clear_cache();
        self.stale = true;
    }

    /// Pone o quita el vidrio, según lo pedido y lo que permita Windows ahora.
    fn glaze(&mut self) {
        let g = self.settings.glass;
        let h = self.surface.hwnd;
        // Hace falta que Windows respete la opacidad de lo dibujado en una ventana corriente.
        let on = 1u32;
        let bare = self.desk.is_some();
        let clear = || bare || unsafe { DwmSetWindowAttribute(h, SEE_THROUGH, (&raw const on).cast(), 4) }.is_ok();
        let can = g.enabled && !self.is_full() && NoGlass::now(sample::battery_saver()).is_none() && clear();
        let style = Style { kind: g.style, tone: self.settings.look.background, saturation: g.saturation };
        self.stale |= self.glazier.set(can.then_some(style));
        let glass = self.glazier.glass.clone();
        let solid = &self.settings.look;
        let look = match &glass {
            Some(made) => solid.over_glass(made.style.kind.tint(g.panels)),
            None => solid.clone(),
        };
        self.stale |= look != self.look || glass.is_some() != self.surface.glass.is_some();
        self.look = look;
        (self.surface.glass, self.surface.hover) = (glass, self.look.hover());
        self.watch_behind();
    }

    /// Mientras se ve el vidrio se entera de qué ventanas pasan por detrás; y si Windows no puede
    /// ponerlo, por si es solo un momento, se le pide otra vez.
    fn watch_behind(&mut self) {
        let on = self.glazier.glass.is_some() && self.seen;
        if !on {
            (self.others, self.dragged) = (vec![], None);
        } else if self.others.is_empty() {
            let of = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            ];
            self.others = of.map(|(first, last)| Hook::new(first, last, None)).into();
        }
        if on || self.is_missing() {
            self.look_every(SOON);
        } else {
            self.every = 0;
            let _ = unsafe { KillTimer(Some(self.surface.hwnd), T_BEHIND) };
        }
    }

    fn look_every(&mut self, ms: u32) {
        self.every = ms;
        unsafe { SetTimer(Some(self.surface.hwnd), T_BEHIND, ms, None) };
    }

    /// Falta el vidrio que se pidió, y puede volver en cualquier momento.
    fn is_missing(&self) -> bool {
        self.seen && self.settings.glass.enabled && self.glazier.is_waiting()
    }

    fn on_other(&mut self, event: u32, h: HWND) {
        match event {
            EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND => {
                let of = (event == EVENT_SYSTEM_MOVESIZESTART).then_some(h);
                let hook = |h| Hook::new(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, Some(h));
                self.dragged = of.map(hook);
                // Si falla, se ve al mirar.
                let _ = self.glazier.glass.as_ref().map(|g| g.drag(of));
            }
            EVENT_OBJECT_LOCATIONCHANGE if self.glazier.glass.as_ref().is_none_or(|g| g.moved(h).is_ok()) => return,
            _ => {}
        }
        self.look_behind(true);
    }

    /// Cuáles son las ventanas de detrás y en qué orden están. Lo que acaba de cambiar puede no haber
    /// acabado: entonces se vuelve a mirar pronto.
    fn look_behind(&mut self, stirs: bool) {
        self.glances += 1;
        let seen = if self.seen { self.glazier.look() } else { Ok(Glance::default()) };
        match seen {
            Ok(g) if !self.is_missing() => {
                let next = if stirs || g.changed || g.soon { SOON } else { (self.every * 2).min(LATE) };
                if self.every != 0 && next != self.every {
                    self.look_every(next);
                }
            }
            _ => self.glaze(),
        }
    }

    /// Relee la configuración si se guardó otra.
    fn reload(&mut self) {
        let stamp = stamp();
        if stamp != self.stamp {
            self.stamp = stamp;
            self.settings = settings();
            self.theme();
        }
    }

    fn remember(&self, own: Value) {
        let zoomed = match &self.full {
            Some(was) => was.showCmd == SW_SHOWMAXIMIZED.0 as u32,
            None => unsafe { IsZoomed(self.surface.hwnd) }.as_bool(),
        };
        if let Err(e) = paths::save(self.options.memory, &Memory { rect: self.normal, zoomed, own }) {
            log::line(&e);
        }
    }

    fn handle(&mut self, e: Event, p: &mut dyn Program) {
        let (h, msg, wp, lp) = e;
        if msg == WM_OTHER {
            return self.on_other(wp as u32, win::hwnd(lp));
        }
        if let Some(level) = self.menu.iter().position(|l| l.surface.hwnd.0 as isize == h) {
            return self.on_menu(level, msg, wp, lp, p);
        }
        if self.surface.hwnd.0 as isize != h {
            return;
        }
        let now = self.now();
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        match msg {
            WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE => self.settle(p),
            WM_ENTERSIZEMOVE => self.surface.drag(true),
            WM_EXITSIZEMOVE => {
                self.settle(p);
                self.surface.drag(false);
            }
            WM_DPICHANGED => {
                self.surface.scale = (wp & 0xFFFF) as f32 / 96.0;
                set_min(&self.options, self.surface.scale);
                self.renderer.clear_cache();
                self.surface.renew();
                self.stale = true;
                self.settle(p);
            }
            // Había que reponer algo y no se pudo en el momento.
            WM_PAINT if self.desk.is_none() => {
                self.surface.renew();
                self.stale = true;
            }
            WM_WTSSESSION_CHANGE => {
                match wp as u32 {
                    WTS_SESSION_LOCK => self.locked = true,
                    WTS_SESSION_UNLOCK => self.locked = false,
                    _ => {}
                }
                self.settle(p);
            }
            WM_ACTIVATE => {
                let on = wp & 0xFFFF != WA_INACTIVE as usize;
                if on {
                    self.reload();
                } else {
                    self.close_menu();
                    self.release(p);
                }
                p.on(Input::Front(on), self);
                self.look_behind(true);
            }
            WM_TIMER if wp == T_BEHIND => self.look_behind(false),
            WM_TIMER if wp == T_PROGRAM => {
                let _ = unsafe { KillTimer(Some(self.surface.hwnd), T_PROGRAM) };
                p.on(Input::Woken, self);
            }
            WM_TIMER if wp == T_BOARD => self.raise_board(),
            WM_TIMER if wp == T_MENU => self.menu_waited(),
            WM_SETTINGCHANGE | WM_POWERBROADCAST | WM_DISPLAYCHANGE | WM_CAPTURES => self.glaze(),
            WM_DEVICECHANGE if matches!(wp as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) => {
                p.on(Input::Drives, self)
            }
            WM_DWMCOMPOSITIONCHANGED => {
                self.glazier.fell();
                self.glaze();
                self.raise_board();
            }
            WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => self.close_menu(),
            WM_CAPTURECHANGED if !win::has_mouse(self.surface.hwnd) => self.release(p),
            WM_MOUSEMOVE => {
                self.moved_at = Some(Instant::now());
                if self.dragging {
                    return self.drag(y);
                }
                self.surface.point(Some((x, y)), now);
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.surface.hwnd,
                    ..Default::default()
                };
                let _ = unsafe { TrackMouseEvent(&mut t) };
                if self.options.live {
                    p.on(Input::Pointer(Some((x, y))), self);
                }
            }
            WM_MOUSELEAVE => {
                self.moved_at = None;
                self.surface.point(None, now);
                if self.options.live {
                    p.on(Input::Pointer(None), self);
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                let had = !self.menu.is_empty();
                self.close_menu();
                if had && msg != WM_RBUTTONDOWN {
                    return;
                }
                let on = self.surface.hit(x, y).map(|h| h.command.clone());
                self.held = Some(on.clone());
                unsafe { SetCapture(self.surface.hwnd) };
                if on == Some(Command::Scrollbar) {
                    self.dragging = msg != WM_RBUTTONDOWN;
                    return self.drag(y);
                }
                self.surface.press(true, now);
                p.on(Input::Press { on: on.clone(), right: msg == WM_RBUTTONDOWN }, self);
                if msg == WM_LBUTTONDBLCLK {
                    p.on(Input::Double(on), self);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let Some(on) = self.held.clone() else { return };
                let dragged = self.dragging || self.grabbed;
                self.release(p);
                if dragged {
                    return;
                }
                let same = self.surface.hit(x, y).map(|h| h.command.clone()) == on;
                match on {
                    _ if msg == WM_RBUTTONUP && same => {
                        let r = self.surface.rect;
                        p.on(Input::Menu((r.x + x, r.y + y)), self);
                    }
                    Some(c) if msg == WM_LBUTTONUP && same => p.on(Input::Click(c), self),
                    _ => {}
                }
            }
            WM_MOUSEWHEEL if self.options.live => {
                self.close_menu();
                let (turns, at) = ((wp >> 16) as i16 as f32 / WHEEL_DELTA as f32, self.surface.rect);
                let mods = Mods { ctrl: wp & 0x8 != 0, shift: wp & 0x4 != 0, alt: false };
                p.on(Input::Wheel { turns, at: (x - at.x, y - at.y), mods }, self);
            }
            WM_MOUSEHWHEEL if self.options.live => {
                self.close_menu();
                let (turns, at) = ((wp >> 16) as i16 as f32 / WHEEL_DELTA as f32, self.surface.rect);
                p.on(Input::Sideways { turns, at: (x - at.x, y - at.y) }, self);
            }
            WM_MBUTTONDOWN => {
                let had = !self.menu.is_empty();
                self.close_menu();
                self.middle = self.at((x, y)).filter(|_| !had).cloned();
            }
            WM_MBUTTONUP => {
                let on = self.middle.take().filter(|on| self.at((x, y)) == Some(on));
                if let Some(on) = on {
                    p.on(Input::Middle(on), self);
                }
            }
            // Los botones del ratón para ir atrás y adelante valen lo que sus teclas.
            WM_XBUTTONDOWN => {
                self.close_menu();
                let key = if (wp >> 16) as u16 == XBUTTON1 { VK_BROWSER_BACK } else { VK_BROWSER_FORWARD };
                p.on(Input::Key(key, Mods::default()), self);
            }
            WM_DROPFILES => {
                let all = HDROP(wp as _);
                let files = clipboard::files_of(all);
                unsafe { DragFinish(all) };
                if self.options.drops && !files.is_empty() {
                    win::to_front(self.surface.hwnd);
                    p.on(Input::Dropped(files), self);
                }
            }
            WM_HANDED => {
                let files = HANDED.take();
                self.to_front();
                p.on(Input::Dropped(files), self);
            }
            WM_MOUSEWHEEL => {
                self.close_menu();
                self.moved_at = Some(Instant::now());
                self.roll((wp >> 16) as i16 as f32 / WHEEL_DELTA as f32);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let mods = Mods::unpack(lp);
                let key = VIRTUAL_KEY(wp as u16);
                if !self.menu.is_empty() {
                    return self.menu_key(key, p);
                }
                if key == VK_APPS || (key == VK_F10 && mods.shift && !p.has_own_f10()) {
                    let by = self.list().map_or(0.0, |s| s.by);
                    let at = self.focus.unwrap_or_default();
                    let r = self.surface.on_screen(RectF { y: at.y - by, ..at });
                    p.on(Input::Menu(r.center()), self);
                } else {
                    p.on(Input::Key(key, mods), self);
                }
                self.mark_first();
            }
            WM_CHAR => {
                let c = wp as u16;
                let units: Vec<u16> = self.half.take().into_iter().chain([c]).collect();
                if (0xD800..0xDC00).contains(&c) {
                    self.half = Some(c);
                } else if !self.menu.is_empty() {
                    let (level, letter) = (self.menu_level(), char::from_u32(c as u32).unwrap_or(' '));
                    let l = &self.menu[level];
                    if let Some((n, only)) = menu::by_letter(&l.items, l.selected, letter) {
                        self.select(level, Some(n));
                        if only {
                            self.choose(level, n, true, p);
                        }
                    }
                } else {
                    let text: String = String::from_utf16_lossy(&units).chars().filter(|c| !c.is_control()).collect();
                    if !text.is_empty() {
                        p.on(Input::Text(text), self);
                    }
                }
            }
            WM_WAKE => p.on(Input::Woken, self),
            WM_BEAT => {
                BEATS.with_borrow_mut(|b| b.iter_mut().for_each(|b| b.waits = false));
                if self.moving() {
                    self.step();
                }
            }
            WM_DESCRIBE if std::env::var_os("TESSERA_STATE_DIR").is_some() => {
                let name = self.options.memory.replace(".json", "-vista.json");
                let mut v = p.describe(self);
                v["window"] = (self.surface.hwnd.0 as isize).into();
                v["glass"] = self.glazier.glass.as_ref().map(|g| format!("{:?}", g.style.kind)).into();
                v["shared"] = self.glazier.is_shared().into();
                v["paints"] = self.paints.into();
                v["glances"] = self.glances.into();
                let (calm, asked) = self.glazier.glass.as_ref().map(|g| g.state()).unwrap_or_default();
                (v["calm"], v["asked"]) = (calm.into(), asked.into());
                // Los elementos de todos los niveles, seguidos.
                let mut items = vec![];
                for (level, l) in self.menu.iter().enumerate() {
                    for (n, i) in l.items.iter().enumerate() {
                        let on = if let Does::Switch(on, _) = i.does { Some(on) } else { None };
                        items.push(serde_json::json!({
                            "text": i.text, "level": level, "active": i.active(), "on": on,
                            "picked": l.selected == Some(n), "image": i.image.is_some(), "keys": i.keys,
                            "rect": l.surface.place_of(&Command::Pick(n)),
                        }));
                    }
                }
                v["menu"] = if items.is_empty() { Value::Null } else { items.into() };
                let _ = paths::save(&name, &v);
            }
            WM_CLOSE => p.close(self),
            _ if msg == come() => {
                self.to_front();
                if wp != 0 {
                    p.on(Input::Asked(wp), self);
                }
            }
            _ => {}
        }
    }

    /// Se pone delante, aunque estuviera minimizada. Si está preguntando algo en otra ventana, se pone esa:
    /// es la que hay que contestar.
    pub fn to_front(&self) {
        unsafe {
            if IsIconic(self.surface.hwnd).as_bool() {
                let _ = ShowWindow(self.surface.hwnd, SW_RESTORE);
            }
            win::to_front(GetLastActivePopup(self.surface.hwnd));
        }
    }

    /// Se suelta el botón, y el programa se entera si sigue el puntero.
    fn release(&mut self, p: &mut dyn Program) {
        let held = self.held.is_some();
        self.let_go();
        if held && self.options.live {
            p.on(Input::Release, self);
        }
    }

    /// Se suelta el botón, o Windows le da el ratón a otra ventana.
    fn let_go(&mut self) {
        self.held = None;
        (self.dragging, self.grabbed) = (false, false);
        let now = self.now();
        self.surface.press(false, now);
        // Puede que ya lo tenga otra ventana de este hilo: al llevar archivos lo coge una de Windows.
        if win::has_mouse(self.surface.hwnd) {
            let _ = unsafe { ReleaseCapture() };
        }
    }

    fn drag(&mut self, y: i32) {
        if let Some(to) = self.surface.scene.scrolled_to(y as f32 / self.surface.scale) {
            self.scroll = Track::new(to);
            let now = self.now();
            self.surface.scroll(to, false, now);
            self.stale = true;
        }
    }

    fn on_menu(&mut self, level: usize, msg: u32, wp: usize, lp: isize, p: &mut dyn Program) {
        // Windows también dice que el puntero se mueve cuando está quieto y es el menú el que le sale debajo.
        // Así no elige nada.
        let to = (wp as i16 as i32, (wp >> 16) as i16 as i32);
        if msg == WM_MOUSEMOVE && std::mem::replace(&mut self.pointer, to) == to {
            return;
        }
        let l = &self.menu[level];
        let on = match l.surface.hit(lp as i16 as i32, (lp >> 16) as i16 as i32).map(|h| &h.command) {
            Some(Command::Pick(n)) => Some(*n),
            _ => None,
        };
        match (msg, on) {
            (WM_MOUSEMOVE, _) => {
                // Mientras haya un submenú abierto, su elemento sigue marcado.
                let deeper = self.menu.get(level + 1).map(|l| l.from);
                let to = on.or(deeper);
                if l.selected != to || self.over != level {
                    self.over = level;
                    self.select(level, to);
                    // De camino pudo quedar marcado otro.
                    for i in 0..level {
                        self.select(i, Some(self.menu[i + 1].from));
                    }
                    let h = Some(self.surface.hwnd);
                    unsafe {
                        if to == deeper {
                            let _ = KillTimer(h, T_MENU);
                        } else {
                            SetTimer(h, T_MENU, LINGER, None);
                        }
                    }
                }
            }
            (WM_LBUTTONUP | WM_RBUTTONUP, Some(n)) => self.choose(level, n, false, p),
            _ => {}
        }
    }

    /// El ratón lleva un momento quieto en un menú: se abre o se cierra lo que toque.
    fn menu_waited(&mut self) {
        let _ = unsafe { KillTimer(Some(self.surface.hwnd), T_MENU) };
        let level = self.over;
        match self.menu.get(level).and_then(|l| l.selected) {
            Some(n) => self.open_submenu(level, n),
            None => self.menu.truncate(level + 1),
        }
    }

    /// En cuál de los niveles se está con el teclado: el último que tiene algo marcado.
    fn menu_level(&self) -> usize {
        self.menu.iter().rposition(|l| l.selected.is_some()).unwrap_or(0)
    }

    fn select(&mut self, level: usize, n: Option<usize>) {
        if let Some(l) = self.menu.get_mut(level).filter(|l| l.selected != n) {
            l.selected = n;
            self.draw_level(level);
        }
    }

    /// Con el teclado, al abrir un submenú se marca su primer elemento.
    fn choose(&mut self, level: usize, n: usize, keyboard: bool, p: &mut dyn Program) {
        match self.menu.get(level).and_then(|l| l.items.get(n)).map(|i| &i.does) {
            Some(Does::More(_)) => {
                self.open_submenu(level, n);
                if keyboard && let Some(l) = self.menu.get(level + 1) {
                    self.select(level + 1, menu::step(&l.items, None, 1));
                }
            }
            Some(Does::Act(a) | Does::Switch(_, a)) => {
                let a = *a;
                self.chosen = std::mem::take(&mut self.menu);
                self.close_menu();
                p.on(Input::Chosen(a), self);
                self.chosen.clear();
            }
            _ => {}
        }
    }

    /// En un menú recién abierto con el teclado se marca el primero, y así se ve por dónde se va.
    fn mark_first(&mut self) {
        if let Some(l) = self.menu.first() {
            self.select(0, menu::step(&l.items, None, 1));
        }
    }

    /// Las flechas que no sirven en el menú abierto: el programa puede abrir otro en su lugar.
    fn beside(&mut self, right: bool, p: &mut dyn Program) {
        let first = |w: &Self| w.menu.first().map(|l| l.surface.hwnd);
        let was = first(self);
        p.on(Input::Beside(right), self);
        if first(self) != was {
            self.mark_first();
        }
    }

    fn menu_key(&mut self, key: VIRTUAL_KEY, p: &mut dyn Program) {
        let level = self.menu_level();
        let l = &self.menu[level];
        let to = match key {
            VK_DOWN | VK_TAB => menu::step(&l.items, l.selected, 1),
            VK_UP => menu::step(&l.items, l.selected, -1),
            VK_HOME => menu::step(&l.items, None, 1),
            VK_END => menu::step(&l.items, None, -1),
            VK_RETURN | VK_RIGHT => {
                let has_more = |n: &usize| matches!(l.items[*n].does, Does::More(_));
                match l.selected.filter(|n| key == VK_RETURN || has_more(n)) {
                    Some(n) => self.choose(level, n, true, p),
                    None if key == VK_RIGHT => self.beside(true, p),
                    None => {}
                }
                return;
            }
            VK_LEFT | VK_ESCAPE if level > 0 => return self.menu.truncate(level),
            VK_LEFT => return self.beside(false, p),
            VK_ESCAPE | VK_APPS => return self.close_menu(),
            _ => return,
        };
        self.menu.truncate(level + 1);
        self.select(level, to);
    }
}

type Event = (isize, u32, usize, isize);

struct Frame {
    window: Window,
    program: Box<dyn Program>,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
    /// Windows está moviendo la ventana, o llevando algo que ha salido de ella, y nuestro bucle no corre.
    static MODAL: Cell<bool> = const { Cell::new(false) };
    /// Mientras se lleva algo, quien marca los cuadros.
    static BEATS: RefCell<Option<Beats>> = const { RefCell::new(None) };
    /// Tamaño mínimo, con el marco, y color del fondo.
    static MIN: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static BACK: Cell<u32> = const { Cell::new(0) };
    static POINTER: Cell<Pointer> = const { Cell::new(Pointer::Arrow) };
    /// Si se le pueden pasar archivos, y los que ha pasado otra copia, hasta que les toque.
    static DROPS: Cell<bool> = const { Cell::new(false) };
    static HANDED: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
}

/// Mensaje con el que otra copia pide que esta se ponga delante.
fn come() -> u32 {
    thread_local!(static COME: u32 = unsafe { RegisterWindowMessageW(w!("Tessera.Ven")) });
    COME.with(|c| *c)
}

fn set_min(o: &Options, scale: f32) {
    let px = |v: f32| (v * scale).round() as i32;
    let r = surface::with_frame(Rect::new(0, 0, px(o.min.0), px(o.min.1)), scale);
    MIN.set((r.w, r.h));
}

/// Algo con la ventana, si no se está ya con ella.
fn with<T>(f: impl FnOnce(&mut Frame) -> T) -> Option<T> {
    FRAME.with(|own| own.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Atiende lo encolado, le pide algo al programa y dibuja. Si ya se está en ello, nada: lo encolado espera su turno.
pub(crate) fn with_program<T>(f: impl FnOnce(&mut dyn Program, &mut Window) -> T) -> Option<T> {
    with(|Frame { window, program }| {
        while let Some(e) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            window.handle(e, program.as_mut());
        }
        let out = f(program.as_mut(), window);
        window.show(program.as_mut());
        if window.moving() {
            BEATS.with_borrow_mut(|b| b.iter_mut().for_each(Beats::ask));
        }
        out
    })
}

fn attend() {
    // Mientras se le dice algo a otro programa puede llegar más que atender.
    while with_program(|_, _| ()).is_some() && drag::settle() {}
}

/// Lo que se soltó sigue sin estar en su sitio. Si se está atendiendo algo no se sabe, y se da por que sí.
pub(crate) fn is_landing(n: u64) -> bool {
    with(|f| f.program.is_landing(n)).unwrap_or(true)
}

/// Un hilo que avisa del siguiente cuadro, una vez por cada una que se le pide. Hace falta mientras el bucle es de
/// otro: el nuestro espera los cuadros él mismo.
struct Beats {
    tx: Sender<()>,
    waits: bool,
}

impl Beats {
    fn new(h: HWND) -> Self {
        let ((tx, rx), own) = (channel(), win::id(h));
        let body = move || {
            let clock = animator::Clock::new();
            clock.boost(true);
            while rx.recv().is_ok() {
                clock.tick();
                let _ = unsafe { PostMessageW(Some(win::hwnd(own)), WM_BEAT, WPARAM(0), LPARAM(0)) };
            }
            clock.boost(false);
        };
        let made = std::thread::Builder::new().name("cuadros".into()).stack_size(256 * 1024).spawn(body);
        if let Err(e) = made {
            log::line(&format!("sin cuadros mientras se arrastra: {e}"));
        }
        Self { tx, waits: false }
    }

    fn ask(&mut self) {
        self.waits = self.waits || self.tx.send(()).is_ok();
    }
}

/// Un aviso sobre las ventanas de otros programas. Al soltarlo deja de llegar.
struct Hook(HWINEVENTHOOK);

impl Hook {
    /// Con `of`, solo los del hilo de esa ventana.
    fn new(first: u32, last: u32, of: Option<HWND>) -> Self {
        unsafe extern "system" fn on_event(_: HWINEVENTHOOK, e: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
            if object == OBJID_WINDOW.0 && child == 0 && !h.is_invalid() {
                let is_move = |e: &Event| (e.1, e.2) == (WM_OTHER, EVENT_OBJECT_LOCATIONCHANGE as usize);
                let e = (0, WM_OTHER, e as usize, win::id(h));
                QUEUE.with(|q| {
                    let mut q = q.borrow_mut();
                    // Dónde está se mira al atenderlo: con el que ya espera basta.
                    if !is_move(&e) || !q.iter().rev().take_while(|o| is_move(o)).any(|o| *o == e) {
                        q.push_back(e);
                    }
                });
            }
        }
        let (mut pid, how) = (0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let thread = of.map_or(0, |h| unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) });
        Self(unsafe { SetWinEventHook(first, last, None, Some(on_event), pid, thread, how) })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

fn is_menu(h: HWND) -> bool {
    win::style(h).1.contains(WS_EX_NOACTIVATE)
}

/// Windows se apaga, o cierra la sesión, y no espera a que nos toque: lo que haya que guardar se guarda
/// ahora. Devuelve si por esta ventana puede seguir. Con `for_sure`, ya no hay vuelta atrás.
fn ending(h: HWND, for_sure: bool) -> bool {
    attend();
    FRAME.with(|f| {
        let Ok(mut f) = f.try_borrow_mut() else { return true };
        let Some(Frame { window, program }) = f.as_mut() else { return true };
        let why = program.ending(window).filter(|_| !for_sure);
        if let Some(why) = &why {
            let _ = unsafe { ShutdownBlockReasonCreate(h, PCWSTR(wide(why).as_ptr())) };
        } else {
            window.remember(program.keep());
        }
        why.is_none()
    })
}

/// Lleva al lado del cursor la ventana que ayuda a escribir.
fn follow_caret(h: HWND) {
    let mut at = POINT::default();
    unsafe {
        let ime = ImmGetContext(h);
        if GetCaretPos(&mut at).is_ok() && !ime.is_invalid() {
            let form = COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, ..Default::default() };
            let _ = ImmSetCompositionWindow(ime, &form);
        }
        let _ = ImmReleaseContext(h, ime);
    }
}

/// Al pulsar un botón dos veces seguidas, Windows le da otro nombre a la segunda. Con el izquierdo importa. Con
/// los demás es una más, y llamándola como a la primera no se queda sin atender.
fn plain(msg: u32) -> u32 {
    match msg {
        WM_RBUTTONDBLCLK => WM_RBUTTONDOWN,
        WM_MBUTTONDBLCLK => WM_MBUTTONDOWN,
        WM_XBUTTONDBLCLK => WM_XBUTTONDOWN,
        _ => msg,
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let mut out = LRESULT(0);
        match msg {
            WM_MOUSEACTIVATE if is_menu(h) => return LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT if win::style(h).0.contains(WS_CAPTION) => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let zone = win::from_rect(ps.rcPaint);
                let done = FRAME.with(|f| {
                    let f = f.try_borrow();
                    f.is_ok_and(|f| f.as_ref().is_some_and(|f| f.window.surface.expose(dc, zone)))
                });
                if !done {
                    let brush = CreateSolidBrush(COLORREF(BACK.get()));
                    FillRect(dc, &ps.rcPaint, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(h, &ps);
                if done {
                    return out;
                }
            }
            WM_GETMINMAXINFO => {
                let (w, h) = MIN.get();
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: w, y: h };
                return out;
            }
            WM_DPICHANGED => {
                let r = win::from_rect(*(lp.0 as *const RECT));
                let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT && POINTER.get() != Pointer::Arrow && !is_menu(h) => {
                POINTER.get().show();
                return LRESULT(1);
            }
            // La ventana en la que Windows va juntando las letras del chino o del japonés.
            WM_IME_STARTCOMPOSITION => {
                follow_caret(h);
                return DefWindowProcW(h, msg, wp, lp);
            }
            WM_QUERYENDSESSION if !is_menu(h) => return LRESULT(ending(h, false) as isize),
            WM_ENDSESSION if !is_menu(h) => {
                if wp.0 != 0 {
                    ending(h, true);
                } else {
                    let _ = ShutdownBlockReasonDestroy(h);
                }
                return out;
            }
            WM_COPYDATA => {
                let Some(files) = handed(lp) else { return out };
                HANDED.with(|all| all.borrow_mut().extend(files));
                QUEUE.with(|q| q.borrow_mut().push_back((h.0 as isize, WM_HANDED, 0, 0)));
                return LRESULT(1);
            }
            // La barra espaciadora hace una sola cosa aunque se deje apretada. Lo que se escribe sí se repite.
            WM_KEYDOWN if wp.0 as u16 == VK_SPACE.0 && lp.0 & HELD != 0 => return out,
            // Alt con una tecla lo atiende el programa: que Windows no pite. Con el espacio saca el menú
            // de la ventana.
            WM_SYSCHAR if wp.0 as u16 != VK_SPACE.0 => {}
            // Alt solo, o F10. No hay más menú que ese, y Windows se quedaría esperando una letra suya.
            WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_KEYMENU && lp.0 == 0 => return out,
            WM_DROPFILES => {}
            WM_ENTERSIZEMOVE => MODAL.set(true),
            WM_EXITSIZEMOVE => MODAL.set(false),
            WM_CLOSE | WM_DESCRIBE | WM_WAKE | WM_BEAT => {}
            _ if msg == come() => out = LRESULT(1),
            _ => out = DefWindowProcW(h, msg, wp, lp),
        }
        // Cuando se atienda, Ctrl o Mayús pueden estar ya sueltas: se apunta cómo están ahora.
        let extra = if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) { Mods::held().pack() } else { lp.0 };
        let msg = plain(msg);
        QUEUE.with(|q| {
            let mut q = q.borrow_mut();
            // Un movimiento lleva dónde estaba el puntero en la pantalla: al atenderlo puede estar ya en otro
            // sitio.
            let at = GetMessagePos() as usize;
            if win::presses(msg) {
                q.push_back((h.0 as isize, WM_MOUSEMOVE, at, lp.0));
            }
            q.push_back((h.0 as isize, msg, if msg == WM_MOUSEMOVE { at } else { wp.0 }, extra));
        });
        if MODAL.get() {
            attend();
        }
        out
    }
}

fn stamp() -> Option<SystemTime> {
    std::fs::metadata(paths::config()).and_then(|m| m.modified()).ok()
}

/// La configuración de Tessera y, si no se puede leer, la de serie.
pub fn settings() -> Settings {
    let own = paths::read_config(&paths::config()).and_then(|t| Settings::parse(&t));
    own.or_else(|_| Settings::parse(DEFAULT)).expect("la configuración de serie es válida")
}

/// Qué ha sido de la copia que ya estaba abierta.
enum Other {
    Answered,
    /// Se estaba cerrando, y ahora le toca a esta.
    Gone,
    Stuck,
}

/// Le pide a la copia abierta, que es la que tiene `only`, que se ponga delante y haga `ask`.
fn call(class: PCWSTR, ask: usize, only: HANDLE) -> Other {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if matches!(unsafe { WaitForSingleObject(only, 50) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return Other::Gone;
        }
        if let Ok(h) = unsafe { FindWindowW(class, None) }
            && summon(h, ask)
        {
            return Other::Answered;
        }
    }
    Other::Stuck
}

/// Le pide a una ventana abierta que se ponga delante y, si `ask` no es cero, que haga algo:
/// [`Input::Asked`]. Devuelve si ha contestado.
pub fn summon(h: HWND, ask: usize) -> bool {
    let mut answer = 0;
    unsafe {
        let _ = AllowSetForegroundWindow(win::pid(h));
        SendMessageTimeoutW(h, come(), WPARAM(ask), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut answer));
    }
    answer == 1
}

/// Distingue lo que pasa [`hand`] de lo que pueda mandar cualquier otro programa.
const FILES: usize = 0x5445_5353;

/// Le pasa unos archivos a una ventana abierta que los admita, que se pone delante. Devuelve si los ha
/// cogido.
pub fn hand(h: HWND, files: &[PathBuf]) -> bool {
    let files: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
    hand::over(h, FILES, &files, 2000)
}

/// Lo que manda [`hand`].
fn handed(lp: LPARAM) -> Option<Vec<PathBuf>> {
    let (mark, files) = hand::taken(lp).filter(|_| DROPS.get())?;
    (mark == FILES).then(|| files.into_iter().map(PathBuf::from).collect())
}

/// Dónde abrirla: donde se pida; si no, donde estaba, si sigue siendo una pantalla, o en el centro de la que
/// tiene el puntero.
fn place(o: &Options, kept: Option<&Memory>, spot: Option<Spot>) -> Option<(Rect, f32)> {
    let screens = win::screens();
    let inside = |r: Rect| screens.iter().find(|s| s.work.contains(r.center().0, r.center().1));
    if let Some(m) = kept.filter(|_| spot.is_none())
        && m.rect.w > 0
        && m.rect.h > 0
        && let Some(s) = inside(m.rect)
    {
        return Some((m.rect, s.scale));
    }
    let (x, y) = spot.map_or_else(win::pointer, |s| s.at);
    let s = screens.iter().find(|s| s.full.contains(x, y)).or(screens.iter().find(|s| s.primary))?;
    if let Some(spot) = spot {
        let bar = -surface::with_frame(Rect::default(), s.scale).y;
        return Some((spot.place(s.work, s.scale, bar), s.scale));
    }
    let px = |v: f32, most: i32| ((v * s.scale).round() as i32).min(most - most / 10);
    let (w, h) = (px(o.size.0, s.work.w), px(o.size.1, s.work.h));
    let (x, y) = s.work.center();
    Some((Rect::new(x - w / 2, y - h / 2, w, h), s.scale))
}

/// Dónde están las demás ventanas de la misma clase, sin su marco.
fn siblings(class: PCWSTR) -> Vec<Rect> {
    let class = unsafe { class.to_string() }.unwrap_or_default();
    let client = |h: HWND| {
        let (mut r, mut at) = (RECT::default(), POINT::default());
        let known = unsafe { GetClientRect(h, &mut r).is_ok() && ClientToScreen(h, &mut at).as_bool() };
        known.then(|| Rect::new(at.x, at.y, r.right, r.bottom))
    };
    win::top_level().into_iter().filter(|h| win::class(*h) == class).filter_map(client).collect()
}

/// Abre la ventana y no vuelve hasta que se cierra. Solo hay una de cada clase, salvo con
/// [`Options::many`]: si ya estaba abierta, la trae delante; devuelve [`STUCK`] si no contesta.
pub fn run(o: Options, make: impl FnOnce(Waker, Value) -> Box<dyn Program>) -> i32 {
    run_at(o, None, make)
}

/// Lo mismo, en el sitio que se pida.
pub fn run_at(o: Options, spot: Option<Spot>, make: impl FnOnce(Waker, Value) -> Box<dyn Program>) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut only = None;
        if !o.many {
            let name = wide(&format!(r"Local\Tessera.{}", o.memory));
            let Ok(mine) = CreateMutexW(None, true, PCWSTR(name.as_ptr())) else { return 1 };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                match call(o.class, o.ask, mine) {
                    Other::Answered => return 0,
                    Other::Stuck => return STUCK,
                    Other::Gone => {}
                }
            }
            only = Some(mine);
        }
        let _ = std::fs::create_dir_all(paths::state_dir());
        for (class, style) in [(o.class, CS_DBLCLKS), (surface::CLASS, WNDCLASS_STYLES(0))] {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style,
                lpfnWndProc: Some(wndproc),
                hInstance: win::instance(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hIcon: LoadIconW(Some(win::instance()), PCWSTR(1 as _)).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            });
        }
        let kept: Option<Memory> = paths::load(o.memory);
        let (stamp, settings) = (stamp(), settings());
        let Some((mut at, scale)) = place(&o, kept.as_ref(), spot) else { return 1 };
        if o.many
            && spot.is_none()
            && let Some(area) = win::screen_at(at)
        {
            at = at.apart(&siblings(o.class), (CASCADE * scale).round() as i32, area);
        }
        let title = if settings.spanish { o.title.0 } else { o.title.1 };
        set_min(&o, scale);
        let opened = Renderer::new().and_then(|r| Ok((r, Surface::framed(o.class, title, at, scale, o.board)?)));
        let (renderer, mut surface) = match opened {
            Ok(o) => o,
            Err(e) => {
                log::line(&format!("no se pudo abrir la ventana: {}", e.message()));
                return 1;
            }
        };
        let hwnd = surface.hwnd;
        let desk = match o.board.then(|| desk(hwnd)).transpose() {
            Ok(d) => d,
            Err(e) => {
                log::line(&format!("sin tablero no hay ventana: {}", e.message()));
                return 1;
            }
        };
        if let Some(d) = &desk {
            surface.host(d.board.clone(), FRONT_LAYER);
        }
        DROPS.set(o.drops || o.many);
        DragAcceptFiles(hwnd, o.drops);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let mut window = Window {
            look: settings.look.clone(),
            glazier: Glazier::new(&format!("vidrio-{}", o.memory), hwnd, WM_CAPTURES),
            desk,
            lively: false,
            full: None,
            title: title.into(),
            others: vec![],
            dragged: None,
            every: 0,
            options: o,
            surface,
            renderer,
            settings,
            stamp,
            scroll: Track::new(0.0),
            drawn_at: 0.0,
            slides: false,
            focus: None,
            unseen: false,
            menu: vec![],
            over: 0,
            pointer: (0, 0),
            chosen: vec![],
            held: None,
            dragging: false,
            grabbed: false,
            middle: None,
            half: None,
            caret: None,
            moved_at: None,
            // Se dibuja antes de enseñarla: así no aparece vacía.
            seen: true,
            locked: false,
            stale: true,
            quit: false,
            outside: None,
            started: Instant::now(),
            normal: at,
            paints: 0,
            glances: 0,
        };
        window.theme();
        let (own, zoomed) = kept.map_or((Value::Null, false), |m| (m.own, m.zoomed && spot.is_none()));
        let mut program = make(Waker(hwnd.0 as isize), own);
        program.on(Input::Seen(true), &mut window);
        if window.options.ask != 0 {
            program.on(Input::Asked(window.options.ask), &mut window);
        }
        window.show(program.as_mut());
        FRAME.with(|f| *f.borrow_mut() = Some(Frame { window, program }));
        let _ = ShowWindow(hwnd, if zoomed { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        // Si la abrió un atajo, nadie le ha cedido el primer plano.
        win::to_front(hwnd);
        pump();
        drag::finish();
        let _ = WTSUnRegisterSessionNotification(hwnd);
        let last = FRAME.with(|f| f.borrow_mut().take());
        if let Some(mut f) = last {
            f.window.remember(f.program.keep());
            f.window.glazier.forget();
            // Quien la vuelva a abrir ya no tiene que esperar a que termine este proceso.
            if let Some(only) = only {
                let _ = ReleaseMutex(only);
            }
            // No queda nada por guardar. Recoger el vidrio pieza a pieza ha llegado a tardar
            // más de segundo y medio sin tarjeta gráfica; Windows lo hace de una vez.
            let _ = TerminateProcess(GetCurrentProcess(), 0);
        }
    }
    0
}

fn desk(hwnd: HWND) -> windows::core::Result<Desk> {
    let mut b = Board::new(hwnd)?;
    let back = b.add(BACK_LAYER)?;
    Ok(Desk { board: Rc::new(RefCell::new(b)), back, painted: None })
}

/// El bucle de la ventana, vuelta a vuelta.
#[derive(Default)]
struct Turns {
    clock: Option<animator::Clock>,
    boosted: bool,
}

impl Turns {
    /// Atiende lo que haya llegado. Si algo se mueve, un cuadro; si no, espera a que llegue algo, como mucho `most`
    /// milisegundos.
    fn turn(&mut self, most: u32) {
        let moving = with(|f| f.window.moving()).unwrap_or_default();
        if moving || self.boosted {
            let clock = self.clock.get_or_insert_with(animator::Clock::new);
            if moving != self.boosted {
                clock.boost(moving);
                self.boosted = moving;
            }
            if moving {
                clock.tick();
                with(|f| f.window.step());
            }
        }
        let mut m = MSG::default();
        unsafe {
            MsgWaitForMultipleObjectsEx(None, if moving { 0 } else { most }, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        attend();
    }
}

impl Drop for Turns {
    fn drop(&mut self) {
        if let Some(clock) = self.clock.as_ref().filter(|_| self.boosted) {
            clock.boost(false);
        }
    }
}

fn pump() {
    let mut turns = Turns::default();
    while with(|f| f.window.quit) != Some(true) {
        turns.turn(INFINITE);
        let Some((f, h)) = with(|f| f.window.outside.take().map(|o| (o, f.window.surface.hwnd))).flatten() else {
            continue;
        };
        BEATS.set(Some(Beats::new(h)));
        MODAL.set(true);
        f();
        MODAL.set(false);
        BEATS.set(None);
        attend();
    }
}

/// Sigue con la ventana mientras se cumpla algo, sin volver a quien haya llamado. Si entretanto se cierra, se
/// esconde y se acaba con lo que haya.
pub(crate) fn stay_while(goes_on: impl Fn() -> bool) {
    let (mut turns, mut is_hidden) = (Turns::default(), false);
    while goes_on() {
        if let Some(h) = with(|f| f.window.quit.then_some(f.window.surface.hwnd)).flatten()
            && !std::mem::replace(&mut is_hidden, true)
        {
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
        turns.turn(CHECK);
    }
    // Lo que se haya querido sacar mientras tanto ya no lo lleva nadie.
    with(|f| f.window.outside = None);
}
