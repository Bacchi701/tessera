//! Lo que hay detrás del vidrio líquido: la imagen viva de cada ventana que se ve a través de
//! él, en el sitio de la de verdad. Las hace el compositor de Windows, con la misma función que
//! usa `stage.rs`, y siguen solas a lo que pinta cada programa: los puntos no pasan por aquí.
//! Dónde está cada una y cuál tapa a cuál hay que decírselo.
//!
//! Windows ofrece también una sola imagen con todas las ventanas en su sitio, la de Alt+Tab.
//! Aquí no sirve: con cualquier cambio de la pantalla obliga a calcular otra vez todo el vidrio.

use crate::{glass, stage, win};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;
use tessera_core::geom::Rect;
use tessera_core::lens::Through;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface, Result, h, interface};
use windows_numerics::Vector3;

/// La fábrica del compositor. Con `CreateInteropCompositor` se obtiene uno que además es un
/// dispositivo de DirectComposition, lo que hace falta para poner en él imágenes de ventanas.
/// No está documentada; la usan los marcos de ventana de Windows.
#[interface("22118adf-23f1-4801-bcfa-66cbf48cc51b")]
unsafe trait IInteropCompositorFactoryPartner: IUnknown {
    // Los tres de IInspectable.
    fn iids(&self) -> HRESULT;
    fn class_name(&self) -> HRESULT;
    fn trust(&self) -> HRESULT;
    fn create(&self, d: *mut c_void, notify: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
}
const INTEROP_COMPOSITOR: GUID = GUID::from_u128(0xe7894c70_af56_4f52_b382_4b3cd263dc6f);

/// `DWM_TNP_ENABLE3D`, que es como pide Windows las suyas.
const TNP_3D: u32 = 0x400_0000;

/// Lo que puede moverse un vidrio, en píxeles, sin tener que mirar otra vez qué hay detrás.
const ROOM: i32 = 48;

/// Una ventana, dónde se ve y con cuánta opacidad.
#[derive(Clone, Copy)]
struct Sight {
    window: isize,
    at: Rect,
    alpha: u8,
}

/// Una ventana, si se ve, y la parte de ella que tapa del todo lo de debajo.
fn sight(h: HWND) -> Option<(Sight, Option<Rect>)> {
    let (st, ex) = win::style(h);
    // Lo que deja pasar el ratón son capas que otros programas ponen sobre toda la pantalla,
    // casi siempre vacías.
    let through = ex.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT);
    // Las de otro programa de Tessera dejan ver su vidrio, que es otra ventana.
    let ours = win::class(h).starts_with("Tessera");
    if !st.contains(WS_VISIBLE) || st.contains(WS_MINIMIZE) || (through && !ours) || win::is_cloaked(h) {
        return None;
    }
    let alpha = if ex.contains(WS_EX_LAYERED) { opacity(h) } else { 255 };
    let at = win::visible_rect(h).filter(|r| r.w > 0 && r.h > 0 && alpha > 0)?;
    let clear = ours || ex.contains(WS_EX_LAYERED) || ex.contains(WS_EX_NOREDIRECTIONBITMAP) || win::is_desktop(h);
    // Por las esquinas redondas se ve lo de debajo.
    let round = if unsafe { IsZoomed(h) }.as_bool() { 0.0 } else { stage::corner(h) };
    Some((Sight { window: win::id(h), at, alpha }, (!clear).then(|| at.inset(round.ceil() as i32))))
}

fn opacity(h: HWND) -> u8 {
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    let known = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)) };
    if known.is_ok() && flags.contains(LWA_ALPHA) { alpha } else { 255 }
}

/// Lo que la vista general enseña en lugar de las ventanas de una pantalla, que siguen debajo.
pub struct Scene {
    /// Quién lo enseña, y la parte de la pantalla que tapa.
    pub stage: isize,
    pub area: Rect,
    /// Las ventanas, de la de más arriba a la de más abajo, y dónde se ve cada una.
    pub windows: Vec<(isize, Rect)>,
}

/// Las dos maneras de enseñar lo que hay detrás de un vidrio.
#[derive(Clone)]
pub struct Sides {
    /// Con las imágenes vivas de las ventanas. Si algo cambia ahí, el compositor las dibuja todas otra vez.
    pub clear: ContainerVisual,
    /// Con el desenfoque de Windows, que parte de lo que ya está en la pantalla: cuesta poco, y lo mismo haya las
    /// ventanas que haya.
    pub calm: ContainerVisual,
}

/// Un vidrio que se ve.
struct Pane {
    window: isize,
    at: Rect,
    /// Hasta dónde se ha mirado: algo más, para que pueda moverse un poco.
    area: Rect,
    sides: Sides,
    /// Algo se mueve por ahí con el ratón y enseña el desenfoque de Windows. Las imágenes vivas habría que
    /// dibujarlas en cada cuadro: con varios programas abiertos, la ventana iba a diez por segundo.
    is_calm: bool,
}

impl Pane {
    fn show(&mut self, calm: bool) -> Result<()> {
        self.is_calm = calm;
        self.sides.calm.SetIsVisible(calm)?;
        self.sides.clear.SetIsVisible(!calm)
    }
}

/// La imagen viva de una ventana.
struct Shot {
    of: Sight,
    id: isize,
    image: Visual,
}

fn how(of: Sight) -> DWM_THUMBNAIL_PROPERTIES {
    DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | TNP_3D,
        rcDestination: RECT { left: 0, top: 0, right: of.at.w, bottom: of.at.h },
        opacity: of.alpha,
        fVisible: true.into(),
        ..Default::default()
    }
}

fn corner(at: Rect) -> Vector3 {
    Vector3 { x: at.x as f32, y: at.y as f32, z: 0.0 }
}

impl Shot {
    /// La lleva a donde está ahora su ventana.
    fn follow(&mut self, now: Sight) -> Result<()> {
        let was = std::mem::replace(&mut self.of, now);
        if (was.at.w, was.at.h, was.alpha) != (now.at.w, now.at.h, now.alpha) {
            unsafe { DwmUpdateThumbnailProperties(self.id, &how(now))? };
        }
        self.image.SetOffset(corner(now.at))
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.id) };
    }
}

pub struct View {
    device: IDCompositionDesktopDevice,
    create: win::SharedThumbnail,
    /// A la que Windows da las imágenes.
    owner: HWND,
    /// Todas juntas, en coordenadas de la pantalla.
    pub all: ContainerVisual,
    /// De la de más arriba a la de más abajo. Solo las hay mientras se ve algún vidrio.
    shots: RefCell<Vec<Shot>>,
    panes: RefCell<Vec<Pane>>,
    /// Alguna ventana no tiene imagen solo porque la tapa otra.
    covered: Cell<bool>,
    /// Las que están al lado de algún vidrio y no detrás.
    beside: RefCell<Vec<Rect>>,
    scene: RefCell<Option<Scene>>,
    /// La ventana que se está moviendo con el ratón.
    dragged: Cell<isize>,
    /// Cuántas veces se le ha preguntado a Windows qué hay.
    pub asked: Cell<u64>,
}

impl View {
    pub fn new() -> Result<(Compositor, View)> {
        unsafe {
            let missing = || windows::core::Error::from(E_NOTIMPL);
            let create = win::shared_thumbnail().ok_or_else(missing)?;
            let factory: IInteropCompositorFactoryPartner =
                RoGetActivationFactory(h!("Windows.UI.Composition.Compositor"))?;
            let mut made = null_mut();
            factory.create(null_mut(), null_mut(), &INTEROP_COMPOSITOR, &mut made).ok()?;
            if made.is_null() {
                return Err(missing());
            }
            let compositor: Compositor = IUnknown::from_raw(made).cast()?;
            let view = View {
                device: compositor.cast()?,
                create,
                all: compositor.CreateContainerVisual()?,
                owner: glass::window(WINDOW_EX_STYLE(0))?,
                shots: RefCell::default(),
                panes: RefCell::default(),
                covered: Cell::new(false),
                beside: RefCell::default(),
                scene: RefCell::default(),
                dragged: Cell::new(0),
                asked: Cell::new(0),
            };
            Ok((compositor, view))
        }
    }

    pub fn commit(&self) -> Result<()> {
        unsafe { self.device.Commit() }
    }

    pub fn target(&self, hwnd: HWND) -> Result<CompositionTarget> {
        unsafe { self.device.CreateTargetForHwnd(hwnd, true)?.cast() }
    }

    /// Se ve algún vidrio.
    pub fn is_seen(&self) -> bool {
        !self.panes.borrow().is_empty()
    }

    /// Un vidrio ocupa esa parte de la pantalla, o ha dejado de verse.
    pub fn watch(&self, pane: HWND, at: Option<Rect>, sides: &Sides) -> Result<()> {
        let (window, mut panes) = (win::id(pane), self.panes.borrow_mut());
        let known = panes.iter().position(|p| p.window == window);
        match (known, at) {
            (Some(i), Some(at)) => {
                let p = &mut panes[i];
                p.at = at;
                let is_known = p.area.covers(&at) && !self.beside.borrow().iter().any(|b| b.overlap(&at).is_some());
                // Lo que haya se mira cuando pare.
                if p.is_calm || is_known {
                    return Ok(());
                }
                p.area = at.grow(ROOM);
            }
            (None, Some(at)) => {
                panes.push(Pane { window, at, area: at.grow(ROOM), sides: sides.clone(), is_calm: false });
            }
            (Some(i), None) => panes.swap_remove(i).show(false)?,
            (None, None) => return Ok(()),
        }
        let nobody = panes.is_empty();
        drop(panes);
        if !nobody {
            return self.refresh().map(|_| ());
        }
        // Que Windows no tenga que hacer ninguna imagen, menos aún en un juego.
        win::set_visible(self.owner, false);
        self.all.Children()?.RemoveAll()?;
        self.shots.take();
        self.commit()
    }

    /// Pone al día qué ventanas hay detrás de los vidrios y dónde. Devuelve si algo ha cambiado. Falla si
    /// el compositor de Windows se ha reiniciado, que olvida las imágenes: hay que hacer otro vidrio.
    pub fn refresh(&self) -> Result<bool> {
        if !self.is_seen() {
            return Ok(false);
        }
        // Por si no se ha sabido que la soltaron.
        let dragged = self.dragged.get();
        if dragged != 0 && !win::is_held(win::hwnd(dragged)) {
            self.drag(None)?;
        }
        self.asked.set(self.asked.get() + 1);
        let mut old = self.shots.take();
        if let Some(s) = old.last()
            && unsafe { IsWindow(Some(win::hwnd(s.of.window))) }.as_bool()
        {
            unsafe { DwmQueryThumbnailSourceSize(s.id)? };
        }
        let before: Vec<_> = old.iter().map(|s| (s.id, s.of.at)).collect();
        if before.is_empty() {
            win::set_visible(self.owner, true);
        }
        let mut shots = vec![];
        for w in self.sights() {
            let kept = old.iter().position(|s| s.of.window == w.window).map(|i| old.remove(i));
            let made = match kept {
                Some(mut s) => s.follow(w).map(|_| s).or_else(|_| self.shoot(w)),
                None => self.shoot(w),
            };
            // Una que se acaba de cerrar no tiene imagen; las demás siguen.
            shots.extend(made);
        }
        let same = shots.iter().map(|s| (s.id, s.of.at)).eq(before);
        if !same {
            let children = self.all.Children()?;
            children.RemoveAll()?;
            for s in &shots {
                children.InsertAtBottom(&s.image)?;
            }
        }
        self.shots.replace(shots);
        // Las que sobran se sueltan al volver, cuando ya no se ven.
        if !same {
            self.commit()?;
        }
        Ok(!same)
    }

    /// Se abre o cambia la vista general, o se cierra.
    pub fn stage(&self, scene: Option<Scene>) -> Result<()> {
        self.scene.replace(scene);
        self.refresh().map(|_| ())
    }

    /// Se empieza a mover o a estirar una ventana con el ratón, o se suelta. Si es la de un vidrio propio, se dice
    /// cuál es el vidrio.
    pub fn drag(&self, window: Option<HWND>) -> Result<()> {
        self.dragged.set(window.map_or(0, win::id));
        if let Some(h) = window {
            return self.touch(h);
        }
        if !self.is_calm() {
            return Ok(());
        }
        self.panes.borrow_mut().iter_mut().filter(|p| p.is_calm).for_each(|p| p.area = p.at.grow(ROOM));
        // Primero se mira: al aclararse, lo de detrás tiene que estar ya en su sitio.
        self.refresh()?;
        self.panes.borrow_mut().iter_mut().filter(|p| p.is_calm).try_for_each(|p| p.show(false))?;
        self.commit()
    }

    /// La que se mueve pasa por ahí: los vidrios que toca dejan las imágenes vivas hasta que se suelte.
    fn touch(&self, h: HWND) -> Result<()> {
        let at = win::window_rect(h);
        let is_near = |p: &Pane| p.window == win::id(h) || at.is_some_and(|at| at.overlap(&p.at).is_some());
        let mut changed = false;
        for p in self.panes.borrow_mut().iter_mut().filter(|p| !p.is_calm && is_near(p)) {
            p.show(true)?;
            changed = true;
        }
        if changed { self.commit() } else { Ok(()) }
    }

    /// Algún vidrio enseña el desenfoque de Windows.
    pub fn is_calm(&self) -> bool {
        self.panes.borrow().iter().any(|p| p.is_calm)
    }

    /// Una ventana se ha movido o cambia de tamaño.
    pub fn moved(&self, h: HWND) -> Result<()> {
        if self.dragged.get() == win::id(h) && self.scene.borrow().is_none() {
            return self.touch(h);
        }
        let Some(at) = win::visible_rect(h).filter(|_| self.is_seen()) else { return Ok(()) };
        if self.scene.borrow().is_none() {
            return self.follow(win::id(h), at);
        }
        self.refresh().map(|_| ())
    }

    /// La vista general lleva una ventana agarrada con el ratón.
    pub fn carry(&self, window: isize, at: Rect) -> Result<()> {
        if let Some(s) = self.scene.borrow_mut().as_mut() {
            s.windows.retain(|w| w.0 != window);
            s.windows.insert(0, (window, at));
        }
        if self.is_seen() { self.follow(window, at) } else { Ok(()) }
    }

    /// Una ventana se ve ahora en otro sitio. Mientras se arrastra pasa en cada cuadro: si se
    /// puede, solo se mira esa.
    fn follow(&self, window: isize, at: Rect) -> Result<()> {
        let near = self.panes.borrow().iter().any(|p| p.at.overlap(&at).is_some());
        let mut shots = self.shots.borrow_mut();
        match shots.iter_mut().find(|s| s.of.window == window) {
            Some(s) if s.of.at == at => return Ok(()),
            // Sigue detrás y no puede destapar a ninguna.
            Some(s) if near && !self.covered.get() => {
                if s.follow(Sight { at, ..s.of }).is_ok() {
                    return self.commit();
                }
            }
            None if !near => return Ok(()),
            _ => {}
        }
        drop(shots);
        self.refresh().map(|_| ())
    }

    /// Las ventanas que se ven a través de algún vidrio, de la de más arriba a la de más abajo.
    fn sights(&self) -> Vec<Sight> {
        let (me, desktop) = (std::process::id(), unsafe { GetShellWindow() });
        // Ninguna de las propias: los vidrios se verían a sí mismos. Ni los de otro programa de Tessera: cada uno
        // haría dibujar otra vez todos los que tiene debajo, y si dos se vieran entre sí, sin parar.
        let own = |h| win::pid(h) == me || win::class(h) == "TesseraGlass";
        let (panes, scene) = (self.panes.borrow(), self.scene.borrow());
        let (mut through, mut out) = (Through::default(), vec![]);
        let mut hidden = None;
        for h in win::top_level() {
            if let Some(p) = panes.iter().find(|p| p.window == win::id(h)) {
                through.pane(p.at, p.area);
            } else if !unsafe { IsWindowVisible(h) }.as_bool() {
                // Hay cientos, y esto se mira a cada rato: ni una pregunta más.
            } else if let Some(s) = scene.as_ref().filter(|s| s.stage == win::id(h)) {
                let shown = s.windows.iter().filter(|(_, at)| through.window(*at, Some(*at)));
                out.extend(shown.map(|&(window, at)| Sight { window, at, alpha: 255 }));
                hidden = Some(s.area);
            } else if h != desktop
                && !own(h)
                && let Some((w, solid)) = sight(h)
                && hidden.is_none_or(|area: Rect| area.overlap(&w.at).is_none())
                && through.window(w.at, solid)
            {
                out.push(w);
            }
        }
        self.covered.set(through.covered);
        self.beside.replace(through.beside);
        // El escritorio, siempre: alguna de las de encima puede no ser opaca del todo.
        out.extend(win::window_rect(desktop).map(|at| Sight { window: win::id(desktop), at, alpha: 255 }));
        out
    }

    /// Pide a Windows la imagen de una ventana y la pone en su sitio.
    fn shoot(&self, of: Sight) -> Result<Shot> {
        unsafe {
            let (mut image, mut id) = (null_mut(), 0);
            let window = win::hwnd(of.window);
            (self.create)(self.owner, window, 2, &how(of), self.device.as_raw(), &mut image, &mut id).ok()?;
            let place = || -> Result<Visual> {
                if image.is_null() {
                    return Err(E_POINTER.into());
                }
                let image: IDCompositionVisual = IUnknown::from_raw(image).cast()?;
                let holder = self.device.CreateVisual()?;
                holder.AddVisual(&image, true, None)?;
                let holder: Visual = holder.cast()?;
                holder.SetOffset(corner(of.at))?;
                Ok(holder)
            };
            let image = place().inspect_err(|_| {
                let _ = DwmUnregisterThumbnail(id);
            })?;
            Ok(Shot { of, id, image })
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = self.all.Children().and_then(|c| c.RemoveAll());
        self.shots.take();
        let _ = self.commit();
        let _ = unsafe { DestroyWindow(self.owner) };
    }
}
