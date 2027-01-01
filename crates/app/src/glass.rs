//! Vidrio: detrás de la barra y de los paneles va una ventana que solo muestra lo que hay
//! debajo. Lo hace el compositor de Windows en la tarjeta gráfica; este programa le dice la
//! forma y no vuelve a trabajar aunque lo de debajo cambie. El tinte, el borde y el contenido
//! los pinta `surface.rs` encima, como siempre.
//!
//! Hay dos. El esmerilado usa el desenfoque que Windows ofrece a los programas, muy fuerte y
//! siempre igual. El líquido parte de la imagen viva de lo que tiene detrás (`behind.rs`), la
//! dobla en los bordes como una lente y la desenfoca un poco, menos cuanto más cerca del canto;
//! para eso hacen falta funciones de Windows sin documentar, y si no están se usa el otro. Mientras
//! se arrastra una ventana, los que ella toca enseñan el desenfoque de Windows, que apenas cuesta.
//!
//! Para quien captura la pantalla, Windows la dibuja entera otra vez en cada cuadro, vidrio incluido, aunque solo se
//! mueva el puntero. Mientras dura, el vidrio se queda en la pantalla y fuera de la captura, donde en su lugar sale
//! un fondo liso ([`Plain`]).
//!
//! La forma de describir los efectos al compositor se aprendió de `smooth-compose`
//! (github.com/fursonek/smooth, MIT o Apache-2.0). Que esas funciones existen y qué se les
//! pasa lo contó ADeltaX en un gist público; aquí no hay código suyo.

use crate::behind::{Scene, Sides, View};
use crate::{log, win};
use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use tessera_core::config::GlassStyle;
use tessera_core::geom::Rect;
use tessera_core::lens::{SPANS, Span, room, spans};
use tessera_core::ui::{Color, RectF};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Core::CompositorController;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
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

    /// Casi lo que hay detrás: apenas desenfocado por el medio, donde se escribe, y nítido hacia
    /// el canto, donde se ve cómo dobla. La luz se recoge hacia la del tema lo justo para leer
    /// encima: lo muy claro baja a la mitad y lo oscuro casi no cambia.
    fn liquid(&self, scale: f32) -> Result<IGraphicsEffect> {
        let behind = named(h!("detras"))?;
        let blur = vec![
            Value::Number(SOFT * scale),
            Value::Choice(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32),
            Value::Choice(D2D1_BORDER_MODE_HARD.0 as u32),
        ];
        let soft = effect(CLSID_D2D1GaussianBlur, blur, vec![behind.clone()]);
        let sharp = effect(CLSID_D2D1AlphaMask, vec![], vec![behind, named(h!("canto"))?]);
        let over = Value::Choice(D2D1_COMPOSITE_MODE_SOURCE_OVER.0 as u32);
        let seen = effect(CLSID_D2D1Composite, vec![over], vec![soft, sharp]);
        self.lit(seen)
    }

    /// Con el desenfoque de Windows y la misma luz.
    fn calm(&self) -> Result<IGraphicsEffect> {
        self.lit(named(h!("detras"))?)
    }

    fn lit(&self, seen: IGraphicsEffectSource) -> Result<IGraphicsEffect> {
        let (gain, power, lift) = if self.tone.is_light() { (0.4, 1.0, 0.6) } else { (0.62, 0.65, 0.0) };
        let mut curve = vec![];
        for _ in 0..3 {
            curve.extend([Value::Number(gain), Value::Number(power), Value::Number(lift), Value::Flag(false)]);
        }
        // La opacidad no se toca.
        curve.extend([Value::Number(1.0), Value::Number(1.0), Value::Number(0.0), Value::Flag(true)]);
        curve.push(Value::Flag(false));
        effect(CLSID_D2D1GammaTransfer, curve, vec![self.vivid(seen)]).cast()
    }
}

/// Un trozo de vidrio dentro de su ventana, en píxeles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub rect: RectF,
    pub radius: f32,
}

/// Lo que comparten todos los vidrios.
pub struct Glass {
    pub style: Style,
    /// Alguien captura la pantalla. Lo suyo no lleva vidrio, y en la pantalla el líquido se cambia por el desenfoque
    /// de Windows: con algo que se mueva cerca, como la vista previa de una llamada, se rehacía en cada cuadro.
    pub shared: bool,
    compositor: Compositor,
    maker: Maker,
    /// Las veces que se le ha dicho a un vidrio qué tiene detrás.
    aims: Cell<u64>,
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
    pub fn new(style: Style, shared: bool) -> Result<Glass> {
        prepare()?;
        let liquid = style.kind == GlassStyle::Liquid;
        if liquid && !shared {
            let (compositor, view) = View::new()?;
            // Si no puede ser, mejor saberlo aquí que con un panel ya abierto y sin fondo.
            compositor.CreateEffectFactory(&style.liquid(1.0)?)?;
            return Ok(Glass { style, shared, compositor, maker: Maker::Liquid(view), aims: Cell::new(0) });
        }
        let controller = CompositorController::new()?;
        let compositor = controller.Compositor()?;
        let look = if liquid { style.calm()? } else { style.frosted()? };
        let brush = compositor.CreateEffectFactory(&look)?.CreateBrush()?;
        brush.SetSourceParameter(h!("detras"), &compositor.CreateHostBackdropBrush()?)?;
        let maker = Maker::Frosted { controller, brush: brush.cast()? };
        Ok(Glass { style, shared, compositor, maker, aims: Cell::new(0) })
    }

    /// Mira otra vez qué ventanas hay detrás y dónde. Falla si Windows ya no da las imágenes:
    /// hay que hacer otro vidrio.
    pub fn refresh(&self) -> Result<bool> {
        match &self.maker {
            Maker::Liquid(view) => view.refresh(),
            Maker::Frosted { .. } => Ok(false),
        }
    }

    /// Se empieza a mover o a estirar una ventana de otro programa con el ratón, o se suelta.
    pub fn drag(&self, window: Option<HWND>) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.drag(window),
            Maker::Frosted { .. } => Ok(()),
        }
    }

    /// Algún vidrio enseña el desenfoque de Windows mientras se mueve lo que toca, y cuántas veces se le ha
    /// preguntado a Windows qué ventanas hay detrás.
    pub fn state(&self) -> (bool, u64) {
        match &self.maker {
            Maker::Liquid(view) => (view.is_calm(), view.asked.get()),
            Maker::Frosted { .. } => (true, 0),
        }
    }

    /// Cuántas veces se le ha dicho a un vidrio qué tiene detrás.
    pub fn aims(&self) -> u64 {
        self.aims.get()
    }

    /// Una ventana se ha movido. Solo importa si estaba, o está ahora, detrás de algún vidrio.
    pub fn moved(&self, h: HWND) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.moved(h),
            Maker::Frosted { .. } => Ok(()),
        }
    }

    /// Se abre o cambia la vista general, o se cierra.
    pub fn stage(&self, scene: Option<Scene>) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.stage(scene),
            Maker::Frosted { .. } => Ok(()),
        }
    }

    /// La vista general lleva una ventana agarrada con el ratón.
    pub fn carry(&self, window: isize, at: Rect) -> Result<()> {
        match &self.maker {
            Maker::Liquid(view) => view.carry(window, at),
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
        win::set_dwm(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, 1u32);
        match &self.maker {
            Maker::Liquid(view) => view.target(hwnd),
            Maker::Frosted { .. } => {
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

/// Una imagen con lo que dibuja `of`, sin estirar. Cuánto ocupa se le dice después.
fn image(c: &Compositor, of: &ContainerVisual) -> Result<(CompositionVisualSurface, CompositionSurfaceBrush)> {
    let surface = c.CreateVisualSurface()?;
    surface.SetSourceVisual(of)?;
    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
    brush.SetStretch(CompositionStretch::None)?;
    brush.SetHorizontalAlignmentRatio(0.0)?;
    brush.SetVerticalAlignmentRatio(0.0)?;
    Ok((surface, brush))
}

/// Un color que se apaga desde un lado hasta el de enfrente.
fn fade(c: &Compositor, from: (f32, f32), to: (f32, f32)) -> Result<CompositionLinearGradientBrush> {
    let brush = c.CreateLinearGradientBrush()?;
    brush.SetStartPoint(Vector2 { x: from.0, y: from.1 })?;
    brush.SetEndPoint(Vector2 { x: to.0, y: to.1 })?;
    for (at, alpha) in [(0.0, 255), (1.0, 0)] {
        let color = windows::UI::Color { A: alpha, ..BLACK };
        brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, color)?)?;
    }
    Ok(brush)
}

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
    /// Lo que se ve de cada manera.
    fn cuts(&self) -> (&Cut, Option<&Cut>) {
        match self {
            Body::Frosted(cut) => (cut, None),
            Body::Liquid(lens) => (&lens.cut, Some(&lens.calm)),
        }
    }

    fn put(&self, on: &Sides) -> Result<()> {
        let (clear, calm) = self.cuts();
        on.clear.Children()?.InsertAtTop(&clear.sprite)?;
        calm.map_or(Ok(()), |cut| on.calm.Children()?.InsertAtTop(&cut.sprite))
    }

    fn take(&self, from: &Sides) -> Result<()> {
        let (clear, calm) = self.cuts();
        from.clear.Children()?.Remove(&clear.sprite)?;
        calm.map_or(Ok(()), |cut| from.calm.Children()?.Remove(&cut.sprite))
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

/// Lo que comparten los trozos de vidrio líquido de una ventana.
struct Kit {
    factory: CompositionEffectFactory,
    calm: CompositionEffectBrush,
    /// Los cuatro lados del canto: izquierda, derecha, arriba y abajo.
    fades: [CompositionLinearGradientBrush; 4],
}

impl Kit {
    fn new(c: &Compositor, style: &Style, scale: f32) -> Result<Kit> {
        let (left, right, top, bottom) = ((0.0, 0.5), (1.0, 0.5), (0.5, 0.0), (0.5, 1.0));
        let calm = c.CreateEffectFactory(&style.calm()?)?.CreateBrush()?;
        calm.SetSourceParameter(h!("detras"), &c.CreateHostBackdropBrush()?)?;
        Ok(Kit {
            factory: c.CreateEffectFactory(&style.liquid(scale)?)?,
            calm,
            fades: [fade(c, left, right)?, fade(c, right, left)?, fade(c, top, bottom)?, fade(c, bottom, top)?],
        })
    }
}

/// Un trozo de vidrio líquido: una cuadrícula en la que el centro enseña lo de detrás tal cual
/// y los bordes, encogido, también lo de más allá. Las celdas son reflejos y no copias: se
/// juntan en una sola imagen, que se desenfoca y se recorta una vez. Con una copia por tramo de
/// la curva, el compositor repetía el desenfoque entero en cada una.
struct Lens {
    cut: Cut,
    /// Lo mismo con el desenfoque de Windows.
    calm: Cut,
    bent: CompositionVisualSurface,
    /// Dónde se ve nítido: cuatro tiras que se apagan hacia dentro, juntas en otra imagen.
    rim: CompositionVisualSurface,
    strips: Vec<SpriteVisual>,
    /// Lo de detrás, con el origen en la esquina del vidrio.
    near: RedirectVisual,
    /// Lo que no tapa ninguna imagen, como una pantalla sin fondo, es negro.
    black: SpriteVisual,
    cells: Vec<Tile>,
    /// De dónde salen las celdas, dónde se juntan, y dónde las tiras.
    _held: [ContainerVisual; 3],
    /// Lo que mide, y lo que ocupa el canto.
    size: Vector2,
    bevel: f32,
    /// Hasta dónde dobla ahora por cada lado.
    bend: Cell<Option<[[f32; 2]; 2]>>,
}

impl Lens {
    fn new(c: &Compositor, view: &View, kit: &Kit) -> Result<Lens> {
        let (source, grid, edge) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let near = c.CreateRedirectVisualWithSourceVisual(&view.all)?;
        source.Children()?.InsertAtTop(&near)?;
        let black = c.CreateSpriteVisual()?;
        black.SetBrush(&c.CreateColorBrushWithColor(BLACK)?)?;
        grid.Children()?.InsertAtTop(&black)?;
        let cells = (0..SPANS * SPANS).map(|_| Tile::new(c, &source, &grid)).collect::<Result<_>>()?;
        let strip = |fade| -> Result<SpriteVisual> {
            let strip = c.CreateSpriteVisual()?;
            strip.SetBrush(fade)?;
            edge.Children()?.InsertAtTop(&strip)?;
            Ok(strip)
        };
        let strips = kit.fades.iter().map(strip).collect::<Result<_>>()?;
        let ((bent, behind), (rim, sharp)) = (image(c, &grid)?, image(c, &edge)?);
        let brush = kit.factory.CreateBrush()?;
        brush.SetSourceParameter(h!("detras"), &behind)?;
        brush.SetSourceParameter(h!("canto"), &sharp)?;
        let (cut, calm) = (Cut::new(c)?, Cut::new(c)?);
        cut.sprite.SetBrush(&brush)?;
        calm.sprite.SetBrush(&kit.calm)?;
        let (_held, size) = ([source, grid, edge], Vector2::default());
        Ok(Lens { cut, calm, bent, rim, strips, near, black, cells, _held, size, bevel: 0.0, bend: Cell::new(None) })
    }

    /// Le da forma. Falta decirle dónde está, con [`Lens::aim`].
    fn shape(&mut self, r: RectF, radius: f32, scale: f32) -> Result<()> {
        let size = self.cut.shape(r, radius)?;
        self.calm.shape(r, radius)?;
        let bevel = (BEVEL * scale).min(0.35 * size.x.min(size.y));
        (self.size, self.bevel) = (size, bevel);
        self.bend.set(None);
        let (tall, wide) = (Vector2 { x: bevel, y: size.y }, Vector2 { x: size.x, y: bevel });
        let (right, bottom) = (size.x - bevel, size.y - bevel);
        let places = [(0.0, 0.0, tall), (right, 0.0, tall), (0.0, 0.0, wide), (0.0, bottom, wide)];
        for (strip, (x, y, size)) in self.strips.iter().zip(places) {
            strip.SetOffset(Vector3 { x, y, z: 0.0 })?;
            strip.SetSize(size)?;
        }
        self.black.SetSize(size)?;
        self.rim.SetSourceSize(size)?;
        self.bent.SetSourceSize(size)
    }

    /// Dice qué tiene detrás: está en ese punto de esa pantalla, y dobla como mucho `most`.
    fn aim(&self, (x, y): (f32, f32), screen: Rect, most: f32) -> Result<()> {
        self.near.SetOffset(Vector3 { x: -x, y: -y, z: 0.0 })?;
        let (wide, tall) = ((screen.x as f32, screen.right() as f32), (screen.y as f32, screen.bottom() as f32));
        let bend = [room(x, self.size.x, wide, most), room(y, self.size.y, tall, most)];
        if self.bend.replace(Some(bend)) == Some(bend) {
            return Ok(());
        }
        let (xs, ys) = (spans(self.size.x, self.bevel, bend[0]), spans(self.size.y, self.bevel, bend[1]));
        for (i, cell) in self.cells.iter().enumerate() {
            cell.shape(xs[i % SPANS], ys[i / SPANS])?;
        }
        Ok(())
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

/// Lo que sale en las capturas en lugar del vidrio: otra ventana, justo debajo y con la misma forma, del color del
/// tema. En la pantalla la tapa el vidrio.
struct Plain {
    hwnd: HWND,
    _target: CompositionTarget,
    root: ContainerVisual,
    brush: CompositionColorBrush,
    cuts: Vec<Cut>,
}

impl Plain {
    /// El vidrio de esa ventana deja de salir en las capturas.
    fn new(glass: &Glass, pane: HWND) -> Result<Plain> {
        let (c, tone) = (&glass.compositor, glass.style.tone);
        let hwnd = window(win::style(pane).1 & WS_EX_TOPMOST)?;
        let build = || -> Result<_> {
            let (target, root) = (glass.target(hwnd)?, c.CreateContainerVisual()?);
            target.SetRoot(&root)?;
            let brush = c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: tone.r, G: tone.g, B: tone.b })?;
            unsafe { SetWindowDisplayAffinity(pane, WDA_EXCLUDEFROMCAPTURE)? };
            Ok(Plain { hwnd, _target: target, root, brush, cuts: vec![] })
        };
        build().inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) };
        })
    }

    fn shape(&mut self, c: &Compositor, pieces: impl Iterator<Item = (RectF, f32)>) -> Result<()> {
        let mut n = 0;
        for (r, radius) in pieces {
            if n == self.cuts.len() {
                let cut = Cut::new(c)?;
                cut.sprite.SetBrush(&self.brush)?;
                self.root.Children()?.InsertAtTop(&cut.sprite)?;
                self.cuts.push(cut);
            }
            self.cuts[n].shape(r, radius)?;
            n += 1;
        }
        self.cuts.drain(n..).try_for_each(|cut| self.root.Children()?.Remove(&cut.sprite))
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// La pone justo detrás de otra.
fn put_under(h: HWND, front: HWND) {
    // Al arrastrarla pasa en cada movimiento.
    if unsafe { GetWindow(front, GW_HWNDNEXT) }.is_ok_and(|next| next == h) {
        return;
    }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    let _ = unsafe { SetWindowPos(h, Some(front), 0, 0, 0, 0, flags) };
}

/// Dónde se recorta un trozo dentro de su ventana, que tiene ese margen, y lo redondas que lleva las esquinas.
fn cut_of(p: &Piece, margin: f32) -> (RectF, f32) {
    let r = inner(p);
    (RectF::new(margin + r.x, margin + r.y, r.w, r.h), p.radius - 0.5)
}

/// La ventana de vidrio de una superficie.
pub struct Pane {
    glass: Rc<Glass>,
    hwnd: HWND,
    /// Solo mientras alguien captura la pantalla.
    plain: Option<Plain>,
    _target: CompositionTarget,
    root: ContainerVisual,
    sides: Sides,
    shadow: Option<Shadow>,
    pieces: Vec<(Piece, Body)>,
    /// Solo con el vidrio líquido.
    kit: Option<Kit>,
    scale: f32,
    /// Lo que sobresale la ventana por cada lado, para que quepa la sombra.
    margin: i32,
    at: Cell<Option<Rect>>,
    /// Dónde se va a quedar.
    rest: Cell<Option<Rect>>,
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
            let sides = Sides { clear: c.CreateContainerVisual()?, calm: c.CreateContainerVisual()? };
            sides.calm.SetIsVisible(false)?;
            root.Children()?.InsertAtTop(&sides.calm)?;
            root.Children()?.InsertAtTop(&sides.clear)?;
            let kit = match &glass.maker {
                Maker::Liquid(_) => Some(Kit::new(c, &glass.style, scale)?),
                Maker::Frosted { .. } => None,
            };
            Ok((target, root, sides, shadow, kit))
        };
        let (target, root, sides, shadow, kit) = build().inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        let plain = glass.shared.then(|| Plain::new(glass, hwnd)).and_then(|made| {
            // El vidrio sigue saliendo en las capturas, que es lento pero no estorba.
            made.inspect_err(|e| log::line(&format!("vidrio en las capturas: {}", e.message()))).ok()
        });
        let margin = if floats { ((BLUR + DROP) * 1.2 * scale).ceil() as i32 } else { 0 };
        let pane = Pane {
            glass: glass.clone(),
            hwnd,
            plain,
            _target: target,
            root,
            sides,
            shadow,
            pieces: vec![],
            kit,
            scale,
            margin,
            at: Cell::new(None),
            rest: Cell::new(None),
            seen: Cell::new(1.0),
            on: Cell::new(false),
        };
        pane.under(front);
        Ok(pane)
    }

    fn body(&self) -> Result<Body> {
        let c = &self.glass.compositor;
        let body = match (&self.glass.maker, &self.kit) {
            (Maker::Liquid(view), Some(kit)) => Body::Liquid(Box::new(Lens::new(c, view, kit)?)),
            (Maker::Frosted { brush, .. }, _) => {
                let cut = Cut::new(c)?;
                cut.sprite.SetBrush(brush)?;
                Body::Frosted(cut)
            }
            _ => return Err(E_UNEXPECTED.into()),
        };
        body.put(&self.sides)?;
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
                body.take(&self.sides)?;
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
            let (r, radius) = cut_of(p, margin);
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
        if let Some(plain) = &mut self.plain {
            plain.shape(&self.glass.compositor, pieces.iter().map(|p| cut_of(p, margin)))?;
        }
        self.aim()?;
        self.glass.commit()
    }

    /// Dice a cada trozo qué parte de la pantalla tiene detrás.
    fn aim(&self) -> Result<()> {
        let Some(at) = self.rest.get().filter(|_| self.kit.is_some()) else { return Ok(()) };
        self.glass.aims.set(self.glass.aims.get() + 1);
        let screen = win::screen_at(at).unwrap_or(at);
        for (p, body) in &self.pieces {
            if let Body::Liquid(lens) = body {
                let r = inner(p);
                let corner = (at.x as f32 + r.x.floor(), at.y as f32 + r.y.floor());
                lens.aim(corner, screen, BEND * self.scale)?;
            }
        }
        Ok(())
    }

    /// Sigue a la superficie: dónde está, lo que le falta para llegar a donde se va a quedar y cuánto se ve.
    /// Mientras llega ya enseña lo que tendrá detrás entonces: si no, Windows lo dibujaría entero en cada cuadro.
    pub fn place(&self, r: Rect, off: i32, seen: f32) -> Result<()> {
        let mut changed = false;
        if self.at.replace(Some(r)) != Some(r) {
            let m = self.margin;
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOREDRAW;
            for h in self.windows() {
                unsafe { SetWindowPos(h, None, r.x - m, r.y - m, r.w + 2 * m, r.h + 2 * m, flags)? };
            }
        }
        let rest = Rect { y: r.y - off, ..r };
        if self.rest.replace(Some(rest)) != Some(rest) {
            self.aim()?;
            self.watch();
            changed = matches!(self.glass.maker, Maker::Liquid(_));
        }
        if self.seen.replace(seen) != seen {
            self.root.SetOpacity(seen)?;
            self.plain.as_ref().map_or(Ok(()), |p| p.root.SetOpacity(seen))?;
            changed = true;
        }
        if changed { self.glass.commit() } else { Ok(()) }
    }

    /// De arriba abajo.
    fn windows(&self) -> impl Iterator<Item = HWND> {
        std::iter::once(self.hwnd).chain(self.plain.as_ref().map(|p| p.hwnd))
    }

    /// La que queda debajo del todo.
    pub fn lowest(&self) -> HWND {
        self.plain.as_ref().map_or(self.hwnd, |p| p.hwnd)
    }

    /// La ventana a la que acompaña se empieza a mover o a estirar con el ratón, o se suelta.
    pub fn drag(&self, on: bool) {
        let Maker::Liquid(view) = &self.glass.maker else { return };
        if let Err(e) = view.drag(on.then_some(self.hwnd)) {
            log::line(&format!("vidrio: {}", e.message()));
        }
    }

    /// Justo detrás de la superficie a la que acompaña.
    pub fn under(&self, front: HWND) {
        put_under(self.hwnd, front);
        if let Some(p) = &self.plain {
            put_under(p.hwnd, self.hwnd);
        }
    }

    pub fn show(&self, on: bool) {
        self.on.set(on);
        self.watch();
        self.windows().for_each(|h| win::set_visible(h, on));
    }

    /// Lo que se ve a través y hasta dónde, o que ya no se ve nada.
    fn watch(&self) {
        let Maker::Liquid(view) = &self.glass.maker else { return };
        let area = self.rest.get().filter(|_| self.on.get()).map(|r| r.grow((BEND * self.scale).ceil() as i32));
        if let Err(e) = view.watch(self.hwnd, area, &self.sides) {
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
