//! Escenario: las ventanas se mueven y cambian de tamaño sin que ellas hagan el
//! trabajo. Se colocan de una vez en su sitio definitivo y, encima, durante una
//! fracción de segundo, se ven sus imágenes en vivo viajando hasta él. Las mueve
//! el compositor de Windows a la frecuencia del monitor, aunque este programa o
//! la propia ventana estén ocupados.
//!
//! La función sin documentar que da las imágenes con esquinas redondeadas y la
//! forma de usarla se aprendieron de `smooth-compose` (github.com/fursonek/smooth,
//! MIT o Apache-2.0).

use crate::win;
use std::ffi::c_void;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tessera_core::anim::{Easing, Motion};
use tessera_core::geom::Rect;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, IUnknown, Interface, PCSTR, PCWSTR, Result, w};

const CLASS: PCWSTR = w!("TesseraStage");

/// El escenario no atiende nada: ni se ve afectado por el ratón ni recibe foco.
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

type SharedThumbnail = unsafe extern "system" fn(
    HWND,
    HWND,
    u32,
    *const DWM_THUMBNAIL_PROPERTIES,
    *mut c_void,
    *mut *mut c_void,
    *mut isize,
) -> HRESULT;

/// `DwmpCreateSharedThumbnailVisual`, con la que Windows hace su propio Alt+Tab.
fn shared_thumbnail() -> Option<SharedThumbnail> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SharedThumbnail>(f))
    }
}

/// Lo que se espera, como mucho, a que se vea un escenario.
const LATE: Duration = Duration::from_secs(1);

/// Un escenario que ya está listo y se verá en el siguiente cuadro. Hasta entonces nada tapa
/// las ventanas de verdad: quien vaya a moverlas espera antes, en su propio hilo.
#[must_use]
pub struct Curtain {
    device: IDCompositionDesktopDevice,
    /// Cuándo empezó a verse. Se anota al soltar el telón, se haya esperado o no.
    up: Arc<OnceLock<Instant>>,
}

// SAFETY: los objetos de DirectComposition no pertenecen a ningún hilo y admiten llamadas de
// varios a la vez (learn.microsoft.com/windows/win32/directcomp/basic-concepts).
unsafe impl Send for Curtain {}

impl Curtain {
    /// Vuelve cuando el escenario está en la pantalla, uno o dos cuadros después.
    pub fn wait(self) {
        unsafe {
            let _ = self.device.WaitForCommitCompletion();
            let _ = DwmFlush();
        }
    }
}

impl Drop for Curtain {
    fn drop(&mut self) {
        let _ = self.up.set(Instant::now());
    }
}

/// Una ventana y el recorrido que hará, en píxeles de pantalla.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor {
    pub window: isize,
    pub from: Rect,
    pub to: Rect,
    /// Aparece de la nada en vez de venir de otro sitio, o se desvanece por el camino.
    pub enters: bool,
    pub leaves: bool,
    /// Tamaño al que se pide su imagen: el que tendrá cuando se vea entera.
    pub full: (i32, i32),
}

impl Actor {
    /// De un sitio a otro, donde se queda.
    pub fn new(window: isize, from: Rect, to: Rect) -> Self {
        Self { window, from, to, enters: false, leaves: false, full: (to.w, to.h) }
    }
}

struct Cast {
    window: isize,
    thumbnail: isize,
    /// La imagen que asoma por debajo, si la ventana crece.
    spare: Option<isize>,
    page: IDCompositionVisual3,
    /// Tamaño al que se pidió la imagen; el resto es escala.
    base: (f32, f32),
    /// x, y, ancho y alto.
    path: [Motion; 4],
    fade: Motion,
}

pub struct Stage {
    hwnd: HWND,
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    thumbnail: SharedThumbnail,
    area: Rect,
    /// Fondo del escritorio; tapa las ventanas reales.
    backdrop: Option<isize>,
    cast: Vec<Cast>,
    /// Está a la vista.
    on: bool,
    started: Instant,
    /// Lo que dura el recorrido, y desde cuándo se ve.
    lasts: Duration,
    up: Arc<OnceLock<Instant>>,
}

impl Stage {
    pub fn new() -> Result<Stage> {
        unsafe {
            let missing = || windows::core::Error::from_hresult(E_NOTIMPL);
            let thumbnail = shared_thumbnail().ok_or_else(missing)?;
            // Falla sin consecuencias si ya estaba registrada.
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: win::instance(),
                lpszClassName: CLASS,
                ..Default::default()
            });
            // Sin entrada ni activación: los clics llegan a las ventanas reales.
            let ex = WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_TOPMOST;
            let hwnd =
                CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(win::instance()), None)?;
            let build = || -> Result<_> {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                // Sin dispositivo de dibujo: solo se componen imágenes ajenas, y
                // así no se carga el controlador de la tarjeta gráfica.
                let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
                let target = device.CreateTargetForHwnd(hwnd, true)?;
                let root = device.CreateVisual()?;
                target.SetRoot(&root)?;
                Ok((device, target, root))
            };
            let (device, _target, root) = build().inspect_err(|_| {
                let _ = DestroyWindow(hwnd);
            })?;
            Ok(Stage {
                hwnd,
                device,
                _target,
                root,
                thumbnail,
                area: Rect::default(),
                backdrop: None,
                cast: vec![],
                on: false,
                started: Instant::now(),
                lasts: Duration::ZERO,
                up: Arc::default(),
            })
        }
    }

    pub fn playing(&self) -> bool {
        self.on
    }

    /// Enseña justo esas ventanas, y van o están ya en su sitio.
    pub fn leads_to(&self, actors: &[Actor]) -> bool {
        let there = |a: &Actor| {
            let to = [a.to.x, a.to.y, a.to.w, a.to.h].map(|v| v as f32);
            !a.leaves && self.cast.iter().any(|c| c.window == a.window && c.path.map(|m| m.to) == to)
        };
        self.on && self.cast.len() == actors.len() && actors.iter().all(there)
    }

    /// Lo que falta para que termine. Cuenta desde que se ve: hasta entonces no se han colocado
    /// debajo las ventanas de verdad.
    pub fn remaining(&self) -> Duration {
        match self.up.get() {
            Some(up) => (*up + self.lasts).saturating_duration_since(Instant::now()),
            None if self.on && self.started.elapsed() < LATE => self.lasts.max(Duration::from_millis(10)),
            None => Duration::ZERO,
        }
    }

    /// Dónde se está viendo ahora mismo una ventana.
    pub fn seen_at(&self, window: isize) -> Option<Rect> {
        let t = self.started.elapsed().as_secs_f32();
        let c = self.cast.iter().find(|c| c.window == window)?;
        let [x, y, w, h] = c.path.map(|m| m.at(t).0.round() as i32);
        Some(Rect::new(x, y, w, h))
    }

    /// Muestra el recorrido, por debajo de `under` o encima de todo. Pasado el telón que
    /// devuelve, las ventanas reales pueden cambiar debajo sin que se note.
    pub fn play(
        &mut self,
        area: Rect,
        actors: &[Actor],
        seconds: f32,
        easing: Easing,
        under: Option<HWND>,
    ) -> Result<Curtain> {
        let elapsed = self.started.elapsed().as_secs_f32();
        let was = self.playing() && self.area == area;
        if !was {
            self.clear();
        }
        let mut old = std::mem::take(&mut self.cast);
        let result = self.stage(area, was, actors, seconds, easing, elapsed, under, &mut old);
        for c in old {
            self.drop_cast(&c);
        }
        if let Err(e) = result {
            self.clear();
            return Err(e);
        }
        Ok(Curtain { device: self.device.clone(), up: self.up.clone() })
    }

    #[allow(clippy::too_many_arguments)]
    fn stage(
        &mut self,
        area: Rect,
        was: bool,
        actors: &[Actor],
        seconds: f32,
        easing: Easing,
        elapsed: f32,
        under: Option<HWND>,
        old: &mut Vec<Cast>,
    ) -> Result<()> {
        unsafe {
            if !was {
                self.area = area;
                self.backdrop = self.set_backdrop(area).ok();
            }
            for a in actors {
                let kept = old.iter().position(|c| c.window == a.window).map(|i| old.remove(i));
                let to = [a.to.x, a.to.y, a.to.w, a.to.h].map(|v| v as f32);
                let from = [a.from.x, a.from.y, a.from.w, a.from.h].map(|v| v as f32);
                let state = |i: usize| match &kept {
                    Some(c) => c.path[i].at(elapsed),
                    None => (from[i], 0.0),
                };
                let path = std::array::from_fn(|i| {
                    let (from, speed) = state(i);
                    Motion { from, to: to[i], speed, seconds, easing }
                });
                let opacity = kept.as_ref().map_or(if a.enters { 0.0 } else { 1.0 }, |c| c.fade.at(elapsed).0);
                let shown = if a.leaves { 0.0 } else { 1.0 };
                let fade =
                    Motion { from: opacity, to: shown, speed: 0.0, seconds: seconds * 0.45, easing: Easing::OutCubic };
                let made = match kept {
                    Some(c) => {
                        self.to_front(&c)?;
                        let spare = c.spare.or_else(|| self.spare(a, &c.page, c.base));
                        Ok(Cast { path, fade, spare, ..c })
                    }
                    None => self.enter(a, path, fade),
                };
                // Una ventana que se acaba de cerrar no tiene imagen; el resto sigue.
                let Ok(c) = made else { continue };
                self.animate(&c)?;
                self.cast.push(c);
            }
            self.device.Commit()?;
            self.started = Instant::now();
            (self.lasts, self.up) = (Duration::from_secs_f32(seconds), Arc::default());
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            let after = under.unwrap_or(HWND_TOPMOST);
            SetWindowPos(self.hwnd, Some(after), area.x, area.y, area.w, area.h, flags)?;
            self.on = true;
        }
        Ok(())
    }

    /// Por delante de las demás: sin referencia y «detrás de nada».
    unsafe fn to_front(&self, c: &Cast) -> Result<()> {
        self.root.RemoveVisual(&c.page)?;
        self.root.AddVisual(&c.page, false, None::<&IDCompositionVisual>)
    }

    /// Se queda solo con esas ventanas: las demás ya se han ido.
    pub fn keep(&mut self, windows: &[isize]) {
        let (stay, gone): (Vec<Cast>, _) =
            std::mem::take(&mut self.cast).into_iter().partition(|c| windows.contains(&c.window));
        self.cast = stay;
        if !gone.is_empty() {
            gone.iter().for_each(|c| self.drop_cast(c));
            let _ = unsafe { self.device.Commit() };
        }
    }

    /// Lleva una ventana a un sitio sin recorrido, por delante de las demás: va con el ratón.
    pub fn hold(&mut self, window: isize, at: Rect) -> Result<()> {
        let Some(i) = self.cast.iter().position(|c| c.window == window) else { return Ok(()) };
        let mut c = self.cast.remove(i);
        c.path = [at.x, at.y, at.w, at.h].map(|v| Motion::still(v as f32));
        let last = i == self.cast.len();
        let done = unsafe {
            let first = if last { Ok(()) } else { self.to_front(&c) };
            first.and_then(|_| self.animate(&c)).and_then(|_| self.device.Commit())
        };
        self.cast.push(c);
        done
    }

    unsafe fn picture(&self, source: HWND, from: Option<Rect>, size: (i32, i32)) -> Result<(isize, IUnknown)> {
        const ENABLE_3D: u32 = 0x0400_0000;
        let mut p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | ENABLE_3D,
            rcDestination: RECT { left: 0, top: 0, right: size.0, bottom: size.1 },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        if let Some(r) = from {
            p.dwFlags |= DWM_TNP_RECTSOURCE;
            p.rcSource = win::to_rect(r);
        }
        let (mut visual, mut id) = (std::ptr::null_mut(), 0);
        (self.thumbnail)(self.hwnd, source, 2, &p, self.device.as_raw(), &mut visual, &mut id).ok()?;
        if visual.is_null() {
            return Err(windows::core::Error::from_hresult(E_POINTER));
        }
        Ok((id, IUnknown::from_raw(visual)))
    }

    unsafe fn set_backdrop(&self, area: Rect) -> Result<isize> {
        let desktop = GetShellWindow();
        let whole = win::window_rect(desktop).unwrap_or(area);
        let part = Rect::new(area.x - whole.x, area.y - whole.y, area.w, area.h);
        let (id, visual) = self.picture(desktop, Some(part), (area.w, area.h))?;
        let visual: IDCompositionVisual2 = visual.cast()?;
        self.root.AddVisual(&visual, false, None::<&IDCompositionVisual>)?;
        Ok(id)
    }

    unsafe fn enter(&self, a: &Actor, path: [Motion; 4], fade: Motion) -> Result<Cast> {
        let (id, visual) = self.picture(win::hwnd(a.window), None, a.full)?;
        let base = (a.full.0.max(1) as f32, a.full.1.max(1) as f32);
        let build = || -> Result<IDCompositionVisual3> {
            let picture: IDCompositionVisual2 = visual.cast()?;
            let page: IDCompositionVisual3 = self.device.CreateVisual()?.cast()?;
            let clip = self.device.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(base.0)?;
            clip.SetBottom2(base.1)?;
            let r = corner(win::hwnd(a.window));
            clip.SetTopLeftRadiusX2(r)?;
            clip.SetTopLeftRadiusY2(r)?;
            clip.SetTopRightRadiusX2(r)?;
            clip.SetTopRightRadiusY2(r)?;
            clip.SetBottomLeftRadiusX2(r)?;
            clip.SetBottomLeftRadiusY2(r)?;
            clip.SetBottomRightRadiusX2(r)?;
            clip.SetBottomRightRadiusY2(r)?;
            page.SetClip(&clip)?;
            page.AddVisual(&picture, false, None::<&IDCompositionVisual>)?;
            // Sin referencia y «detrás de nada» queda por delante de las demás.
            self.root.AddVisual(&page, false, None::<&IDCompositionVisual>)?;
            Ok(page)
        };
        match build() {
            Ok(page) => {
                let spare = self.spare(a, &page, base);
                Ok(Cast { window: a.window, thumbnail: id, spare, page, base, path, fade })
            }
            Err(e) => {
                let _ = DwmUnregisterThumbnail(id);
                Err(e)
            }
        }
    }

    /// A una ventana que crece le falta un trozo hasta que su programa pinta con el tamaño
    /// nuevo, y por ahí se vería el escritorio. Debajo se pone otra imagen suya, solo de lo
    /// que ya tiene pintado, estirada como un momento antes.
    unsafe fn spare(&self, a: &Actor, page: &IDCompositionVisual3, base: (f32, f32)) -> Option<isize> {
        let window = win::hwnd(a.window);
        let now = win::visible_rect(window).filter(|_| !a.enters)?;
        let painted = Rect::new(0, 0, now.w.min(a.full.0), now.h.min(a.full.1));
        if (painted.w, painted.h) == a.full {
            return None;
        }
        let (id, visual) = self.picture(window, Some(painted), (base.0 as i32, base.1 as i32)).ok()?;
        // Sin referencia y «delante de nada» queda por detrás de las demás.
        let put = |v: IDCompositionVisual2| page.AddVisual(&v, true, None::<&IDCompositionVisual>);
        if visual.cast().and_then(put).is_err() {
            let _ = DwmUnregisterThumbnail(id);
            return None;
        }
        Some(id)
    }

    /// Entrega la curva completa al compositor.
    unsafe fn animate(&self, c: &Cast) -> Result<()> {
        let m = self.device.CreateMatrixTransform()?;
        let [x, y, w, h] = &c.path;
        let parts = [
            (0, 0, w, 1.0 / c.base.0, 0.0),
            (1, 1, h, 1.0 / c.base.1, 0.0),
            (2, 0, x, 1.0, -self.area.x as f32),
            (2, 1, y, 1.0, -self.area.y as f32),
        ];
        for (row, col, motion, scale, shift) in parts {
            match self.curve(motion, scale, shift)? {
                Some(a) => m.SetMatrixElement(row, col, &a)?,
                None => m.SetMatrixElement2(row, col, motion.to * scale + shift)?,
            }
        }
        let flat: &IDCompositionVisual = &c.page;
        flat.SetTransform(&m)?;
        match self.curve(&c.fade, 1.0, 0.0)? {
            Some(a) => c.page.SetOpacity(&a),
            None => c.page.SetOpacity2(c.fade.to),
        }
    }

    unsafe fn curve(&self, m: &Motion, scale: f32, shift: f32) -> Result<Option<IDCompositionAnimation>> {
        if !m.moves() {
            return Ok(None);
        }
        let a = self.device.CreateAnimation()?;
        for s in m.cubics() {
            a.AddCubic(s.begin, s.c[0] * scale + shift, s.c[1] * scale, s.c[2] * scale, s.c[3] * scale)?;
        }
        a.End(m.seconds as f64, m.to * scale + shift)?;
        Ok(Some(a))
    }

    fn drop_cast(&self, c: &Cast) {
        unsafe {
            let _ = self.root.RemoveVisual(&c.page);
            for id in c.spare.into_iter().chain([c.thumbnail]) {
                let _ = DwmUnregisterThumbnail(id);
            }
        }
    }

    /// Retira el escenario y deja ver las ventanas reales.
    pub fn clear(&mut self) {
        if !self.on && self.cast.is_empty() && self.backdrop.is_none() {
            return;
        }
        self.on = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            for c in std::mem::take(&mut self.cast) {
                self.drop_cast(&c);
            }
            if let Some(b) = self.backdrop.take() {
                let _ = DwmUnregisterThumbnail(b);
            }
            let _ = self.root.RemoveAllVisuals();
            let _ = self.device.Commit();
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Radio de las esquinas que Windows pone a una ventana.
fn corner(h: HWND) -> f32 {
    let mut v = 0u32;
    let known = unsafe { DwmGetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &mut v as *mut _ as *mut _, 4) };
    let r = match DWM_WINDOW_CORNER_PREFERENCE(v as i32) {
        DWMWCP_DONOTROUND if known.is_ok() => 0.0,
        DWMWCP_ROUNDSMALL if known.is_ok() => 4.0,
        _ => 8.0,
    };
    r * unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } as f32 / 96.0
}
