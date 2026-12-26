//! Vidrio: detrás de la barra y de los paneles va una ventana que solo muestra lo que hay
//! debajo. Lo hace el compositor de Windows en la tarjeta gráfica; este programa le dice la
//! forma y no vuelve a trabajar aunque lo de debajo cambie. El tinte, el borde y el contenido
//! los pinta `surface.rs` encima, como siempre.
//!
//! Hay dos. El esmerilado usa el desenfoque que Windows ofrece a los programas, muy fuerte y
//! siempre igual. El líquido parte de la imagen viva de lo que tiene detrás (`behind.rs`), la
//! desenfoca apenas y dobla los bordes como una lente; para eso hacen falta funciones de
//! Windows sin documentar, y si no están se usa el otro.
//!
//! La forma de describir los efectos al compositor se aprendió de `smooth-compose`
//! (github.com/fursonek/smooth, MIT o Apache-2.0). Que esas funciones existen y qué se les
//! pasa lo contó ADeltaX en un gist público; aquí no hay código suyo.

use crate::behind::View;
use crate::{log, paths, tweaks, win};
use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tessera_core::config::GlassStyle;
use tessera_core::geom::Rect;
use tessera_core::lens::{SPANS, Span, spans};
use tessera_core::ui::{Color, RectF};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Core::CompositorController;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_BLEND_MODE_COLOR, D2D1_BORDER_MODE_HARD};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, h, implement, w};
use windows_numerics::{Vector2, Vector3};

const CLASS: PCWSTR = w!("TesseraGlass");

thread_local! {
    /// El compositor exige una en el hilo que lo usa, y solo se puede crear una vez. Se
    /// atiende con los mensajes.
    static QUEUE: OnceCell<DispatcherQueueController> = const { OnceCell::new() };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

#[derive(Clone, Copy)]
enum Value {
    Number(f32),
    Choice(u32),
    Flag(bool),
    Paint([f32; 4]),
}

/// Un efecto de los de Direct2D. Basta con nombrarlo y decir sus valores: quien lo
/// calcula es el compositor. Las imágenes de partida se dan ya hechas: el desenfoque las
/// pide dos veces y, si no son las mismas, tumba el programa.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    values: Vec<Value>,
    from: Vec<Source>,
}

/// Una imagen de partida.
struct Source(IGraphicsEffectSource);

// SAFETY: solo hay dos clases, las de Windows y `Effect`, y las dos valen en cualquier hilo.
unsafe impl Send for Source {}
unsafe impl Sync for Source {}

fn effect(id: GUID, values: Vec<Value>, from: Vec<IGraphicsEffectSource>) -> IGraphicsEffectSource {
    Effect { id, values, from: from.into_iter().map(Source).collect() }.into()
}

/// La imagen que se le dé después al pincel con ese nombre.
fn named(name: &HSTRING) -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(name)?.cast()
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        let value = self.values.get(index as usize).ok_or(E_INVALIDARG)?;
        match value {
            Value::Number(v) => PropertyValue::CreateSingle(*v)?.cast(),
            Value::Choice(v) => PropertyValue::CreateUInt32(*v)?.cast(),
            Value::Flag(v) => PropertyValue::CreateBoolean(*v)?.cast(),
            Value::Paint(v) => PropertyValue::CreateSingleArray(v)?.cast(),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.from.get(index as usize).ok_or(E_INVALIDARG)?.0.clone())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.from.len() as u32)
    }
}

/// Cómo es el vidrio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub kind: GlassStyle,
    /// El color del tema, que decide si el vidrio es claro u oscuro.
    pub tone: Color,
    /// Viveza de los colores de detrás.
    pub saturation: f32,
}

/// Parte de la luz de detrás que el vidrio esmerilado cambia por la del tema. Deja pasar los
/// colores sin que una ventana blanca se lleve la letra por delante.
const DEPTH: f32 = 0.72;

/// Desenfoque del vidrio líquido, en puntos.
const SOFT: f32 = 4.0;

impl Style {
    fn vivid(&self, from: IGraphicsEffectSource) -> IGraphicsEffectSource {
        effect(CLSID_D2D1Saturation, vec![Value::Number(self.saturation)], vec![from])
    }

    fn frosted(&self) -> Result<IGraphicsEffect> {
        let f = |v: u8| v as f32 / 255.0;
        let tone = Value::Paint([f(self.tone.r), f(self.tone.g), f(self.tone.b), DEPTH]);
        let tone = effect(CLSID_D2D1Flood, vec![tone], vec![]);
        // El compositor tiene cambiados los nombres de los modos de luz y de color: este
        // es el que pone la luz del segundo a los colores del primero.
        let how = Value::Choice(D2D1_BLEND_MODE_COLOR.0 as u32);
        effect(CLSID_D2D1Blend, vec![how], vec![self.vivid(named(h!("detras"))?), tone]).cast()
    }

    /// Casi lo que hay detrás: apenas desenfocado y con la luz recogida hacia la del tema,
    /// lo justo para leer encima: lo muy claro baja a la mitad y lo oscuro casi no cambia.
    fn liquid(&self, scale: f32) -> Result<IGraphicsEffect> {
        let blur = vec![
            Value::Number(SOFT * scale),
            Value::Choice(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32),
            Value::Choice(D2D1_BORDER_MODE_HARD.0 as u32),
        ];
        let soft = effect(CLSID_D2D1GaussianBlur, blur, vec![named(h!("detras"))?]);
        let (gain, power, lift) = if self.tone.is_light() { (0.4, 1.0, 0.6) } else { (0.62, 0.65, 0.0) };
        let mut curve = vec![];
        for _ in 0..3 {
            curve.extend([Value::Number(gain), Value::Number(power), Value::Number(lift), Value::Flag(false)]);
        }
        // La opacidad no se toca.
        curve.extend([Value::Number(1.0), Value::Number(1.0), Value::Number(0.0), Value::Flag(true)]);
        curve.push(Value::Flag(false));
        effect(CLSID_D2D1GammaTransfer, curve, vec![self.vivid(soft)]).cast()
    }
}

/// Un trozo de vidrio dentro de su ventana, en píxeles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub rect: RectF,
    pub radius: f32,
}

/// Por qué no hay vidrio aunque esté pedido.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoGlass {
    /// Ahorro de energía.
    Saver,
    /// Windows tiene apagados los «Efectos de transparencia».
    Opaque,
    /// Windows dice que en este equipo los pagaría el procesador.
    Slow,
}

/// El vidrio líquido usa funciones de Windows sin documentar. Por si en alguna edición
/// cerraran el programa o el compositor, se apunta que se va a usar y se borra al verlo puesto:
/// si la nota sigue ahí dos arranques después, se usa el esmerilado hasta la próxima versión.
pub struct Liquid {
    note: &'static str,
    tries: u32,
    broken: bool,
    since: Option<Instant>,
    falls: u32,
}

impl Liquid {
    /// `note` es el archivo donde se apunta: cada programa el suyo.
    pub fn load(note: &'static str) -> Self {
        let kept = paths::load::<(String, u32)>(note);
        let tries = kept.filter(|(v, _)| v == env!("CARGO_PKG_VERSION")).map_or(0, |(_, n)| n);
        if tries >= 2 {
            log::line("el vidrio líquido no llegó a ponerse las últimas veces: se usa el esmerilado");
        }
        Self { note, tries, broken: tries >= 2, since: None, falls: 0 }
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    fn save(&self) {
        if let Err(e) = paths::save(self.note, &(env!("CARGO_PKG_VERSION"), self.tries)) {
            log::line(&e);
        }
    }

    pub fn start(&mut self) {
        self.tries += 1;
        self.since = Some(Instant::now());
        self.save();
    }

    /// Se ve puesto. Devuelve si lleva ya un momento, y entonces la nota sobra.
    pub fn worked(&mut self) -> bool {
        let soon = self.tries > 0 && self.since.is_some_and(|t| t.elapsed() < Duration::from_millis(900));
        if !soon {
            self.forget();
        }
        !soon
    }

    pub fn forget(&mut self) {
        if self.tries > 0 && !self.broken {
            self.tries = 0;
            let _ = std::fs::remove_file(paths::state_dir().join(self.note));
        }
    }

    /// Windows no lo ofrece: por ahora no se vuelve a pedir, y no cuenta como un cierre.
    pub fn give_up(&mut self) {
        self.forget();
        self.broken = true;
    }

    /// El compositor se ha reiniciado. Dos veces al poco de ponerlo no es casualidad.
    pub fn lost(&mut self) {
        if self.since.take().is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            self.falls += 1;
            if self.falls >= 2 && !self.broken {
                log::line("Windows no puede con el vidrio líquido: se usa el esmerilado");
                (self.tries, self.broken) = (2, true);
                self.save();
            }
        }
    }
}

/// Cerrar el programa antes de verlo puesto no es que Windows lo haya cerrado.
impl Drop for Liquid {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.forget();
        }
    }
}

impl NoGlass {
    pub fn reason(self) -> &'static str {
        match self {
            NoGlass::Saver => "lo apaga el ahorro de energía",
            NoGlass::Opaque => "Windows tiene apagada la transparencia",
            NoGlass::Slow => "la tarjeta gráfica no puede ahora",
        }
    }
}

/// Qué impide ahora el vidrio, si algo lo impide.
pub fn blocked(battery_saver: bool) -> Option<NoGlass> {
    if battery_saver {
        Some(NoGlass::Saver)
    } else if !tweaks::is_transparent() {
        Some(NoGlass::Opaque)
    } else if !is_fast() {
        Some(NoGlass::Slow)
    } else {
        None
    }
}

/// Lo que comparten todos los vidrios.
pub struct Glass {
    pub style: Style,
    compositor: Compositor,
    maker: Maker,
}

/// De dónde sale lo que se ve a través.
enum Maker {
    /// Del desenfoque de Windows, que es siempre el mismo y muy fuerte.
    Frosted { controller: CompositorController, brush: CompositionBrush },
    /// De la imagen viva de lo que hay en la pantalla.
    Liquid(View),
}

/// Este equipo puede con los efectos sin que lo pague el procesador: hay una tarjeta
/// gráfica y no se está usando desde lejos. Puede cambiar en cualquier momento.
pub fn is_fast() -> bool {
    prepare().and_then(|_| CompositionCapabilities::GetForCurrentView()?.AreEffectsFast()).unwrap_or(false)
}

/// Deja el hilo listo para usar el compositor.
fn prepare() -> Result<()> {
    QUEUE.with(|q| {
        if q.get().is_none() {
            let made = unsafe {
                CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                })?
            };
            let _ = q.set(made);
        }
        Ok(())
    })
}

impl Glass {
    pub fn new(style: Style) -> Result<Glass> {
        prepare()?;
        if style.kind == GlassStyle::Liquid {
            let (compositor, view) = View::new()?;
            return Ok(Glass { style, compositor, maker: Maker::Liquid(view) });
        }
        let controller = CompositorController::new()?;
        let compositor = controller.Compositor()?;
        let brush = compositor.CreateEffectFactory(&style.frosted()?)?.CreateBrush()?;
        brush.SetSourceParameter(h!("detras"), &compositor.CreateHostBackdropBrush()?)?;
        Ok(Glass { style, compositor, maker: Maker::Frosted { controller, brush: brush.cast()? } })
    }

    /// Mira otra vez qué ventanas hay detrás y dónde. Falla si Windows ya no da las imágenes:
    /// hay que hacer otro vidrio.
    pub fn refresh(&self) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.refresh(),
            Maker::Frosted { .. } => Ok(()),
        }
    }

    /// Una ventana se ha movido. Solo importa si estaba, o está ahora, detrás de algún vidrio.
    pub fn moved(&self, h: HWND) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.moved(h),
            Maker::Frosted { .. } => Ok(()),
        }
    }

    /// Hay algún trozo a la vista.
    pub fn is_seen(&self) -> bool {
        match &self.maker {
            Maker::Liquid(view) => view.is_seen(),
            Maker::Frosted { .. } => true,
        }
    }

    fn commit(&self) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.commit(),
            Maker::Frosted { controller, .. } => controller.Commit(),
        }
    }

    fn target(&self, hwnd: HWND) -> Result<CompositionTarget> {
        match &self.maker {
            Maker::Liquid(view) => view.target(hwnd),
            Maker::Frosted { .. } => {
                win::set_dwm(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, 1u32);
                let interop: ICompositorDesktopInterop = self.compositor.cast()?;
                unsafe { interop.CreateDesktopWindowTarget(hwnd, true)?.cast() }
            }
        }
    }
}

/// Una ventana que solo enseña lo que le pone el compositor, y ni recibe el ratón ni se activa.
pub(crate) fn window(more: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        // Falla sin consecuencias si ya estaba registrada.
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: win::instance(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW;
        let ex = ex | WS_EX_NOACTIVATE | more;
        let hwnd = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(win::instance()), None)?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        Ok(hwnd)
    }
}

// ------------------------------------------------------------------------ los trozos

/// Ancho de la parte curva del vidrio líquido y cuánto dobla en el mismo borde, en puntos.
const BEVEL: f32 = 16.0;
const BEND: f32 = 30.0;

/// Con lo que se hace un trozo de vidrio.
enum Body {
    Frosted(Cut),
    Liquid(Box<Lens>),
}

/// Un rectángulo de esquinas redondas.
struct Cut {
    sprite: SpriteVisual,
    clip: RectangleClip,
}

impl Body {
    fn cut(&self) -> &Cut {
        match self {
            Body::Frosted(cut) => cut,
            Body::Liquid(lens) => &lens.cut,
        }
    }
}

impl Cut {
    fn new(c: &Compositor) -> Result<Cut> {
        let (sprite, clip) = (c.CreateSpriteVisual()?, c.CreateRectangleClip()?);
        sprite.SetClip(&clip)?;
        Ok(Cut { sprite, clip })
    }

    /// El dibujo empieza y acaba en píxeles enteros, para que lo de detrás no se emborrone; lo
    /// que se ve lo dice el recorte. Devuelve el tamaño del dibujo.
    fn shape(&self, r: RectF, radius: f32) -> Result<Vector2> {
        let (x, y) = (r.x.floor(), r.y.floor());
        let (right, bottom) = (r.x + r.w - x, r.y + r.h - y);
        let size = Vector2 { x: right.ceil(), y: bottom.ceil() };
        self.sprite.SetOffset(Vector3 { x, y, z: 0.0 })?;
        self.sprite.SetSize(size)?;
        self.clip.SetLeft(r.x - x)?;
        self.clip.SetTop(r.y - y)?;
        self.clip.SetRight(right)?;
        self.clip.SetBottom(bottom)?;
        let r = radius.clamp(0.0, r.w.min(r.h) / 2.0);
        let r = Vector2 { x: r, y: r };
        self.clip.SetTopLeftRadius(r)?;
        self.clip.SetTopRightRadius(r)?;
        self.clip.SetBottomLeftRadius(r)?;
        self.clip.SetBottomRightRadius(r)?;
        Ok(size)
    }
}

/// Una celda de la lente: un trozo de lo de detrás, encogido para que quepa.
struct Tile {
    frame: ContainerVisual,
    picture: RedirectVisual,
}

impl Tile {
    fn new(c: &Compositor, of: &ContainerVisual, grid: &ContainerVisual) -> Result<Tile> {
        let (frame, picture) = (c.CreateContainerVisual()?, c.CreateRedirectVisualWithSourceVisual(of)?);
        frame.SetClip(&c.CreateInsetClip()?)?;
        frame.Children()?.InsertAtTop(&picture)?;
        grid.Children()?.InsertAtTop(&frame)?;
        Ok(Tile { frame, picture })
    }

    fn shape(&self, x: Span, y: Span) -> Result<()> {
        self.frame.SetOffset(Vector3 { x: x.at.0, y: y.at.0, z: 0.0 })?;
        self.frame.SetSize(Vector2 { x: x.width(), y: y.width() })?;
        let ((sx, dx), (sy, dy)) = (x.fit(), y.fit());
        self.picture.SetScale(Vector3 { x: sx, y: sy, z: 1.0 })?;
        self.picture.SetOffset(Vector3 { x: dx, y: dy, z: 0.0 })
    }
}

/// Un trozo de vidrio líquido: una cuadrícula en la que el centro enseña lo de detrás tal cual
/// y los bordes, encogido, también lo de más allá. Las celdas son reflejos y no copias: se
/// juntan en una sola imagen, que se desenfoca y se recorta una vez. Con una copia por tramo de
/// la curva, el compositor repetía el desenfoque entero en cada una.
struct Lens {
    cut: Cut,
    bent: CompositionVisualSurface,
    /// Lo de detrás, con el origen en la esquina del vidrio.
    near: RedirectVisual,
    /// Lo que no tapa ninguna imagen, como una pantalla sin fondo, es negro.
    black: SpriteVisual,
    cells: Vec<Tile>,
    /// De dónde salen las celdas y dónde se juntan.
    _held: [ContainerVisual; 2],
}

impl Lens {
    fn new(c: &Compositor, view: &View, factory: &CompositionEffectFactory) -> Result<Lens> {
        let (source, grid) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let near = c.CreateRedirectVisualWithSourceVisual(&view.all)?;
        source.Children()?.InsertAtTop(&near)?;
        let black = c.CreateSpriteVisual()?;
        black.SetBrush(&c.CreateColorBrushWithColor(BLACK)?)?;
        grid.Children()?.InsertAtTop(&black)?;
        let cells = (0..SPANS * SPANS).map(|_| Tile::new(c, &source, &grid)).collect::<Result<_>>()?;
        let bent = c.CreateVisualSurface()?;
        bent.SetSourceVisual(&grid)?;
        let image = c.CreateSurfaceBrushWithSurface(&bent)?;
        image.SetStretch(CompositionStretch::None)?;
        image.SetHorizontalAlignmentRatio(0.0)?;
        image.SetVerticalAlignmentRatio(0.0)?;
        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(h!("detras"), &image)?;
        let cut = Cut::new(c)?;
        cut.sprite.SetBrush(&brush)?;
        Ok(Lens { cut, bent, near, black, cells, _held: [source, grid] })
    }

    fn shape(&self, r: RectF, radius: f32, scale: f32) -> Result<()> {
        let size = self.cut.shape(r, radius)?;
        let bevel = (BEVEL * scale).min(0.35 * size.x.min(size.y));
        let (xs, ys) = (spans(size.x, bevel, BEND * scale), spans(size.y, bevel, BEND * scale));
        for (i, cell) in self.cells.iter().enumerate() {
            cell.shape(xs[i % SPANS], ys[i / SPANS])?;
        }
        self.black.SetSize(size)?;
        self.bent.SetSourceSize(size)
    }
}

/// Sombra de lo que flota sobre las ventanas, en puntos.
const BLUR: f32 = 32.0;
const DROP: f32 = 10.0;
const DARK: f32 = 0.42;
const BLACK: windows::UI::Color = windows::UI::Color { A: 255, R: 0, G: 0, B: 0 };

struct Shadow {
    shape: CompositionRoundedRectangleGeometry,
    drawing: ShapeVisual,
    surface: CompositionVisualSurface,
    sprite: SpriteVisual,
}

/// Lo que ocupa el vidrio de un trozo. Un pelo menos: el borde lo suaviza lo que se pinta encima.
fn inner(p: &Piece) -> RectF {
    RectF::new(p.rect.x + 0.5, p.rect.y + 0.5, (p.rect.w - 1.0).max(1.0), (p.rect.h - 1.0).max(1.0))
}

/// La ventana de vidrio de una superficie.
pub struct Pane {
    glass: Rc<Glass>,
    hwnd: HWND,
    _target: CompositionTarget,
    root: ContainerVisual,
    shadow: Option<Shadow>,
    pieces: Vec<(Piece, Body)>,
    /// El efecto del vidrio líquido, que se prepara una vez para todos los trozos.
    factory: Option<CompositionEffectFactory>,
    scale: f32,
    /// Lo que sobresale la ventana por cada lado, para que quepa la sombra.
    margin: i32,
    at: Cell<Option<Rect>>,
    seen: Cell<f32>,
    on: Cell<bool>,
}

impl Pane {
    /// La ventana para la superficie `front`, justo detrás de ella. La que flota da sombra.
    pub fn new(glass: &Rc<Glass>, front: HWND, scale: f32, floats: bool) -> Result<Pane> {
        let c = &glass.compositor;
        let hwnd = window(win::style(front).1 & WS_EX_TOPMOST)?;
        let build = || -> Result<_> {
            let target = glass.target(hwnd)?;
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let shadow = floats.then(|| Shadow::new(c, &root, scale)).transpose()?;
            let factory = match &glass.maker {
                Maker::Liquid(_) => Some(c.CreateEffectFactory(&glass.style.liquid(scale)?)?),
                Maker::Frosted { .. } => None,
            };
            Ok((target, root, shadow, factory))
        };
        let (target, root, shadow, factory) = build().inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        let margin = if floats { ((BLUR + DROP) * 1.2 * scale).ceil() as i32 } else { 0 };
        let pane = Pane {
            glass: glass.clone(),
            hwnd,
            _target: target,
            root,
            shadow,
            pieces: vec![],
            factory,
            scale,
            margin,
            at: Cell::new(None),
            seen: Cell::new(1.0),
            on: Cell::new(false),
        };
        pane.under(front);
        Ok(pane)
    }

    fn body(&self) -> Result<Body> {
        let c = &self.glass.compositor;
        let body = match (&self.glass.maker, &self.factory) {
            (Maker::Liquid(view), Some(factory)) => Body::Liquid(Box::new(Lens::new(c, view, factory)?)),
            (Maker::Frosted { brush, .. }, _) => {
                let cut = Cut::new(c)?;
                cut.sprite.SetBrush(brush)?;
                Body::Frosted(cut)
            }
            _ => return Err(E_UNEXPECTED.into()),
        };
        self.root.Children()?.InsertAtTop(&body.cut().sprite)?;
        Ok(body)
    }

    /// Lo hizo ese vidrio y no uno anterior, de otro color.
    pub fn is_from(&self, glass: &Rc<Glass>) -> bool {
        Rc::ptr_eq(&self.glass, glass)
    }

    /// Da forma al vidrio.
    pub fn shape(&mut self, pieces: &[Piece]) -> Result<()> {
        let mut changed = false;
        while self.pieces.len() > pieces.len() {
            if let Some((_, body)) = self.pieces.pop() {
                self.root.Children()?.Remove(&body.cut().sprite)?;
                changed = true;
            }
        }
        let margin = self.margin as f32;
        for (i, p) in pieces.iter().enumerate() {
            if self.pieces.get(i).is_some_and(|old| old.0 == *p) {
                continue;
            }
            if i == self.pieces.len() {
                self.pieces.push((*p, self.body()?));
            }
            let (kept, body) = &mut self.pieces[i];
            *kept = *p;
            changed = true;
            let (r, radius) = (inner(p), p.radius - 0.5);
            let r = RectF::new(margin + r.x, margin + r.y, r.w, r.h);
            match body {
                Body::Frosted(cut) => cut.shape(r, radius).map(drop),
                Body::Liquid(lens) => lens.shape(r, radius, self.scale),
            }?;
            if let (0, Some(s)) = (i, &self.shadow) {
                s.shape(p, margin)?;
            }
        }
        if !changed {
            return Ok(());
        }
        self.aim()?;
        self.glass.commit()
    }

    /// Dice a cada trozo qué parte de la pantalla tiene detrás.
    fn aim(&self) -> Result<()> {
        let Some(at) = self.at.get() else { return Ok(()) };
        for (p, body) in &self.pieces {
            if let Body::Liquid(lens) = body {
                let r = inner(p);
                let (x, y) = (at.x as f32 + r.x.floor(), at.y as f32 + r.y.floor());
                lens.near.SetOffset(Vector3 { x: -x, y: -y, z: 0.0 })?;
            }
        }
        Ok(())
    }

    /// Sigue a la superficie: dónde está y cuánto se ve.
    pub fn place(&self, r: Rect, seen: f32) -> Result<()> {
        let mut changed = false;
        if self.at.replace(Some(r)) != Some(r) {
            let m = self.margin;
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOREDRAW;
            unsafe { SetWindowPos(self.hwnd, None, r.x - m, r.y - m, r.w + 2 * m, r.h + 2 * m, flags)? };
            self.aim()?;
            self.watch();
            changed = matches!(self.glass.maker, Maker::Liquid(_));
        }
        if self.seen.replace(seen) != seen {
            self.root.SetOpacity(seen)?;
            changed = true;
        }
        if changed { self.glass.commit() } else { Ok(()) }
    }

    pub fn window(&self) -> HWND {
        self.hwnd
    }

    /// Justo detrás de la superficie a la que acompaña.
    pub fn under(&self, front: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = unsafe { SetWindowPos(self.hwnd, Some(front), 0, 0, 0, 0, flags) };
    }

    pub fn show(&self, on: bool) {
        self.on.set(on);
        self.watch();
        win::set_visible(self.hwnd, on);
    }

    /// Lo que se ve a través y hasta dónde, o que ya no se ve nada.
    fn watch(&self) {
        let Maker::Liquid(view) = &self.glass.maker else { return };
        let area = self.at.get().filter(|_| self.on.get()).map(|r| r.grow((BEND * self.scale).ceil() as i32));
        if let Err(e) = view.watch(self.hwnd, area) {
            log::line(&format!("vidrio: {}", e.message()));
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.on.set(false);
        self.watch();
        let _ = unsafe { DestroyWindow(self.hwnd) };
        let _ = self.glass.commit();
    }
}

impl Shadow {
    fn new(c: &Compositor, root: &ContainerVisual, scale: f32) -> Result<Shadow> {
        // La sombra toma su forma de un dibujo que no se ve por sí mismo.
        let shape = c.CreateRoundedRectangleGeometry()?;
        let filled = c.CreateSpriteShapeWithGeometry(&shape)?;
        filled.SetFillBrush(&c.CreateColorBrushWithColor(BLACK)?)?;
        let drawing = c.CreateShapeVisual()?;
        drawing.Shapes()?.Append(&filled)?;
        let surface = c.CreateVisualSurface()?;
        surface.SetSourceVisual(&drawing)?;
        let shadow = c.CreateDropShadow()?;
        shadow.SetMask(&c.CreateSurfaceBrushWithSurface(&surface)?)?;
        shadow.SetBlurRadius(BLUR * scale)?;
        shadow.SetOffset(Vector3 { x: 0.0, y: DROP * scale, z: 0.0 })?;
        shadow.SetOpacity(DARK)?;
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetShadow(&shadow)?;
        root.Children()?.InsertAtBottom(&sprite)?;
        Ok(Shadow { shape, drawing, surface, sprite })
    }

    fn shape(&self, p: &Piece, margin: f32) -> Result<()> {
        let size = Vector2 { x: p.rect.w, y: p.rect.h };
        self.shape.SetSize(size)?;
        self.shape.SetCornerRadius(Vector2 { x: p.radius, y: p.radius })?;
        self.drawing.SetSize(size)?;
        self.surface.SetSourceSize(size)?;
        self.sprite.SetSize(size)?;
        self.sprite.SetOffset(Vector3 { x: margin + p.rect.x, y: margin + p.rect.y, z: 0.0 })
    }
}
