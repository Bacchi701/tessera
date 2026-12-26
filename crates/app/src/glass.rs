//! Vidrio: detrás de la barra y de los paneles va una ventana que solo muestra,
//! desenfocado, lo que hay debajo. El desenfoque lo hace el compositor de Windows
//! en la tarjeta gráfica; este programa le dice la forma una vez y no vuelve a
//! trabajar aunque lo de debajo se mueva. El tinte, el borde y el contenido los
//! pinta `surface.rs` encima, como siempre.
//!
//! La forma de describir los efectos al compositor se aprendió de `smooth-compose`
//! (github.com/fursonek/smooth, MIT o Apache-2.0).

use crate::win;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use tessera_core::geom::Rect;
use tessera_core::ui::{Color, RectF};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Core::CompositorController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_BLEND_MODE_COLOR;
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1Blend, CLSID_D2D1Flood, CLSID_D2D1Saturation};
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

/// De dónde sale una imagen: de lo que hay detrás de la ventana o de otro efecto.
#[derive(Clone)]
enum Image {
    Behind,
    Made(Effect),
}

#[derive(Clone, Copy)]
enum Value {
    Number(f32),
    Choice(u32),
    Paint([f32; 4]),
}

/// Un efecto de los de Direct2D. Basta con nombrarlo y decir sus valores: quien lo
/// calcula es el compositor.
#[derive(Clone)]
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    values: Vec<Value>,
    from: Vec<Image>,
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
            Value::Paint(v) => PropertyValue::CreateSingleArray(v)?.cast(),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        match self.from.get(index as usize).ok_or(E_INVALIDARG)? {
            Image::Behind => CompositionEffectSourceParameter::Create(h!("detras"))?.cast(),
            Image::Made(e) => Ok(e.clone().into()),
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.from.len() as u32)
    }
}

/// Cómo es el vidrio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// El color del tema, que decide si el vidrio es claro u oscuro.
    pub tone: Color,
    /// Viveza de los colores de detrás.
    pub saturation: f32,
}

/// Parte de la luz de detrás que se cambia por la del tema. Deja pasar los colores sin que
/// una ventana blanca se lleve la letra por delante.
const DEPTH: f32 = 0.72;

impl Style {
    fn effect(&self) -> Effect {
        let vivid = Effect {
            id: CLSID_D2D1Saturation,
            values: vec![Value::Number(self.saturation)],
            from: vec![Image::Behind],
        };
        let f = |v: u8| v as f32 / 255.0;
        let tone = Effect {
            id: CLSID_D2D1Flood,
            values: vec![Value::Paint([f(self.tone.r), f(self.tone.g), f(self.tone.b), DEPTH])],
            from: vec![],
        };
        // El compositor tiene cambiados los nombres de los modos de luz y de color: este
        // es el que pone la luz del segundo a los colores del primero.
        Effect {
            id: CLSID_D2D1Blend,
            values: vec![Value::Choice(D2D1_BLEND_MODE_COLOR.0 as u32)],
            from: vec![Image::Made(vivid), Image::Made(tone)],
        }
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
    controller: CompositorController,
    compositor: Compositor,
    brush: CompositionBrush,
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
        let controller = CompositorController::new()?;
        let compositor = controller.Compositor()?;
        let effect: IGraphicsEffect = style.effect().into();
        let brush = compositor.CreateEffectFactory(&effect)?.CreateBrush()?;
        brush.SetSourceParameter(h!("detras"), &compositor.CreateHostBackdropBrush()?)?;
        Ok(Glass { style, controller, compositor, brush: brush.cast()? })
    }
}

/// Sombra de lo que flota sobre las ventanas, en puntos.
const BLUR: f32 = 32.0;
const DROP: f32 = 10.0;
const DARK: f32 = 0.42;

struct Shadow {
    shape: CompositionRoundedRectangleGeometry,
    drawing: ShapeVisual,
    surface: CompositionVisualSurface,
    sprite: SpriteVisual,
}

/// La ventana de vidrio de una superficie.
pub struct Pane {
    glass: Rc<Glass>,
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    shadow: Option<Shadow>,
    pieces: Vec<(Piece, SpriteVisual, RectangleClip)>,
    /// Lo que sobresale la ventana por cada lado, para que quepa la sombra.
    margin: i32,
    at: Cell<Option<Rect>>,
    seen: Cell<f32>,
}

impl Pane {
    /// La ventana para la superficie `front`, justo detrás de ella. `scale` da sombra.
    pub fn new(glass: &Rc<Glass>, front: HWND, shadow: Option<f32>) -> Result<Pane> {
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
            let ex = ex | WS_EX_NOACTIVATE | (win::style(front).1 & WS_EX_TOPMOST);
            let me = Some(win::instance());
            let hwnd = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, me, None)?;
            let build = || -> Result<_> {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                win::set_dwm(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, 1u32);
                let interop: ICompositorDesktopInterop = glass.compositor.cast()?;
                let target = interop.CreateDesktopWindowTarget(hwnd, true)?;
                let root = glass.compositor.CreateContainerVisual()?;
                target.SetRoot(&root)?;
                let shadow = shadow.map(|scale| Shadow::new(&glass.compositor, &root, scale)).transpose()?;
                Ok((target, root, shadow))
            };
            let (target, root, made) = build().inspect_err(|_| {
                let _ = DestroyWindow(hwnd);
            })?;
            let margin = shadow.map_or(0, |scale| ((BLUR + DROP) * 1.2 * scale).ceil() as i32);
            let pane = Pane {
                glass: glass.clone(),
                hwnd,
                _target: target,
                root,
                shadow: made,
                pieces: vec![],
                margin,
                at: Cell::new(None),
                seen: Cell::new(1.0),
            };
            pane.under(front);
            Ok(pane)
        }
    }

    /// Lo hizo ese vidrio y no uno anterior, de otro color.
    pub fn is_from(&self, glass: &Rc<Glass>) -> bool {
        Rc::ptr_eq(&self.glass, glass)
    }

    /// Da forma al vidrio.
    pub fn shape(&mut self, pieces: &[Piece]) -> Result<()> {
        let mut changed = false;
        while self.pieces.len() > pieces.len() {
            if let Some((_, sprite, _)) = self.pieces.pop() {
                self.root.Children()?.Remove(&sprite)?;
                changed = true;
            }
        }
        let (glass, margin) = (&self.glass, self.margin as f32);
        for (i, p) in pieces.iter().enumerate() {
            let old = self.pieces.get(i).map(|p| p.0);
            if old == Some(*p) {
                continue;
            }
            if i == self.pieces.len() {
                let sprite = glass.compositor.CreateSpriteVisual()?;
                sprite.SetBrush(&glass.brush)?;
                let clip = glass.compositor.CreateRectangleClip()?;
                sprite.SetClip(&clip)?;
                self.root.Children()?.InsertAtTop(&sprite)?;
                self.pieces.push((*p, sprite, clip));
            }
            let (kept, sprite, clip) = &mut self.pieces[i];
            *kept = *p;
            changed = true;
            // Un pelo hacia dentro: el borde lo suaviza lo que se pinta encima.
            let (w, h) = ((p.rect.w - 1.0).max(0.0), (p.rect.h - 1.0).max(0.0));
            sprite.SetOffset(Vector3 { x: margin + p.rect.x + 0.5, y: margin + p.rect.y + 0.5, z: 0.0 })?;
            sprite.SetSize(Vector2 { x: w, y: h })?;
            clip.SetRight(w)?;
            clip.SetBottom(h)?;
            let r = (p.radius - 0.5).clamp(0.0, w.min(h) / 2.0);
            if old.is_none_or(|o| o.radius != p.radius || 2.0 * r >= w.min(h)) {
                let r = Vector2 { x: r, y: r };
                clip.SetTopLeftRadius(r)?;
                clip.SetTopRightRadius(r)?;
                clip.SetBottomLeftRadius(r)?;
                clip.SetBottomRightRadius(r)?;
            }
            if let (0, Some(s)) = (i, &self.shadow) {
                s.shape(p, margin)?;
            }
        }
        if changed { self.glass.controller.Commit() } else { Ok(()) }
    }

    /// Sigue a la superficie: dónde está y cuánto se ve.
    pub fn place(&self, r: Rect, seen: f32) -> Result<()> {
        if self.at.replace(Some(r)) != Some(r) {
            let m = self.margin;
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOREDRAW;
            unsafe { SetWindowPos(self.hwnd, None, r.x - m, r.y - m, r.w + 2 * m, r.h + 2 * m, flags)? };
        }
        if self.seen.replace(seen) != seen {
            self.root.SetOpacity(seen)?;
            self.glass.controller.Commit()?;
        }
        Ok(())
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
        let _ = unsafe { ShowWindow(self.hwnd, if on { SW_SHOWNA } else { SW_HIDE }) };
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
        let _ = self.glass.controller.Commit();
    }
}

impl Shadow {
    fn new(c: &Compositor, root: &ContainerVisual, scale: f32) -> Result<Shadow> {
        // La sombra toma su forma de un dibujo que no se ve por sí mismo.
        let shape = c.CreateRoundedRectangleGeometry()?;
        let filled = c.CreateSpriteShapeWithGeometry(&shape)?;
        filled.SetFillBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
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
