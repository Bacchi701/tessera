//! Tablero: imágenes sueltas que el compositor de Windows coloca, amplía, gira y funde dentro de
//! una ventana. Moverlas no las vuelve a dibujar: cada cuadro es una matriz y una opacidad.
//!
//! No hace falta un dispositivo de tarjeta gráfica. Cada hoja vive en una ventana por capas suya,
//! que Windows ya guarda como imagen, y de ahí la toma DirectComposition. Esas ventanas no se
//! enseñan (`DWMWA_CLOAK`), pero tienen que caer dentro de la pantalla: [fuera de ella, o sin
//! tamaño, Windows deja de componerlas][1].
//!
//! [1]: https://learn.microsoft.com/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createsurfacefromhwnd

use crate::win;
use std::time::{Duration, Instant};
use tessera_core::geom::Rect;
use tessera_core::ui::{Color, RectF};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{IUnknown, Interface, PCWSTR, Result, w};
use windows_numerics::Matrix3x2;

pub const CLASS: PCWSTR = w!("TesseraHoja");

/// Lo que mide la hoja de un solo color antes de estirarla.
pub const PLAIN: i32 = 8;

/// Lo que siguen juntas una hoja y la que la sustituye.
const OVERLAP: Duration = Duration::from_millis(60);

/// Una imagen en memoria, en BGRA con el color multiplicado por la opacidad y la primera fila
/// arriba. No depende de ningún hilo: se puede llenar en uno y entregar en otro.
pub struct Picture {
    pub(crate) bitmap: HBITMAP,
    bits: *mut u8,
    pub size: (i32, i32),
}

// SAFETY: un mapa de bits de GDI es del proceso y no de un hilo, y a sus puntos solo se llega
// con la imagen en la mano.
unsafe impl Send for Picture {}

impl Picture {
    pub fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)? };
        Ok(Self { bitmap, bits: bits.cast(), size: (w, h) })
    }

    /// De un solo color.
    pub fn plain(w: i32, h: i32, c: Color) -> Result<Self> {
        let mut p = Self::new(w, h)?;
        let by = |v: u8| ((v as u32 * c.a as u32 + 127) / 255) as u8;
        let one = [by(c.b), by(c.g), by(c.r), c.a];
        p.pixels().as_chunks_mut::<4>().0.fill(one);
        Ok(p)
    }

    /// El mapa de bits de Windows, que desde ahora es de quien lo reciba.
    pub fn into_bitmap(self) -> HBITMAP {
        let own = self.bitmap;
        std::mem::forget(self);
        own
    }

    /// Lo que ocupa una fila.
    pub fn stride(&self) -> usize {
        self.size.0 as usize * 4
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        let long = self.stride() * self.size.1 as usize;
        // SAFETY: `CreateDIBSection` reserva justo esa memoria, que dura lo que el mapa de bits.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, long)
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.bitmap.into()) };
    }
}

/// Entrega a una ventana por capas la imagen que tiene elegida `dc`, entera o solo una zona. La
/// ventana pasa a medir lo que la imagen.
pub fn give(h: HWND, dc: HDC, size: (i32, i32), zone: Option<Rect>) -> Result<()> {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let (size, from) = (SIZE { cx: size.0, cy: size.1 }, POINT::default());
    let dirty = zone.map(win::to_rect);
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
        psize: &size,
        hdcSrc: dc,
        pptSrc: &from,
        pblend: &blend,
        dwFlags: ULW_ALPHA,
        prcDirty: dirty.as_ref().map_or(std::ptr::null(), |r| r),
        ..Default::default()
    };
    unsafe { UpdateLayeredWindowIndirect(h, &info) }.ok()
}

/// Cómo se ve una hoja.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Lleva sus puntos a la ventana: `x' = m[0]·x + m[2]·y + m[4]` y `y' = m[1]·x + m[3]·y + m[5]`.
    pub matrix: [f32; 6],
    pub opacity: f32,
    /// Al agrandarla se ven los puntos, en vez de fundirse unos con otros.
    pub blocky: bool,
}

impl Place {
    /// A su tamaño, con la primera esquina ahí.
    pub fn at(x: i32, y: i32, opacity: f32) -> Self {
        Self { matrix: [1.0, 0.0, 0.0, 1.0, x as f32, y as f32], opacity, blocky: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id(u32);

struct Sheet {
    id: Id,
    layer: u8,
    hwnd: HWND,
    /// Lo que mide su imagen; cero mientras no tenga ninguna.
    size: (i32, i32),
    page: Option<IDCompositionVisual3>,
    place: Place,
}

impl Sheet {
    fn new(id: Id, layer: u8) -> Result<Self> {
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            let hwnd =
                CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(win::instance()), None)?;
            let s = Self { id, layer, hwnd, size: (0, 0), page: None, place: Place::at(0, 0, 0.0) };
            // Si Windows no quisiera taparla, saldría en medio de la pantalla.
            let on = 1u32;
            DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const on).cast(), 4)?;
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags)?;
            Ok(s)
        }
    }

    /// Su página, sin lo que tiene de tres dimensiones.
    fn flat(&self) -> Option<IDCompositionVisual> {
        self.page.clone().map(|p| p.into())
    }

    fn apply(&self) -> Result<()> {
        let Some(v) = &self.page else { return Ok(()) };
        let [m11, m12, m21, m22, m31, m32] = self.place.matrix;
        // Torcida, los bordes se suavizan; derecha, se quedan nítidos.
        let straight = (m12 == 0.0 && m21 == 0.0) || (m11 == 0.0 && m22 == 0.0);
        let border = if straight { DCOMPOSITION_BORDER_MODE_HARD } else { DCOMPOSITION_BORDER_MODE_SOFT };
        let between = if self.place.blocky {
            DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
        } else {
            DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR
        };
        unsafe {
            // El suyo es de tres dimensiones; el plano lo tiene heredado.
            let flat: &IDCompositionVisual = v;
            flat.SetTransform2(&Matrix3x2 { m11, m12, m21, m22, m31, m32 })?;
            v.SetOpacity2(self.place.opacity)?;
            v.SetBitmapInterpolationMode(between)?;
            v.SetBorderMode(border)
        }
    }
}

/// El hueco por el que se ven las hojas de una capa. Van dentro de una página aparte, que no se
/// mueve: el recorte de una hoja se ampliaría con ella.
struct Crop {
    layer: u8,
    to: RectF,
    page: Option<IDCompositionVisual2>,
}

impl Crop {
    fn apply(&self) -> Result<()> {
        let Some(v) = &self.page else { return Ok(()) };
        let r = self.to;
        unsafe {
            v.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            v.SetClip2(&D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() })
        }
    }
}

/// Mete una página en otra, justo encima de `below`.
fn insert(into: &IDCompositionVisual, page: &IDCompositionVisual, below: Option<IDCompositionVisual>) -> Result<()> {
    match below {
        Some(b) => unsafe { into.AddVisual(page, true, &b) },
        // Sin ninguna, `true` la deja por detrás de todas.
        None => unsafe { into.AddVisual(page, true, None::<&IDCompositionVisual>) },
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // Primero lo que la enseña.
        self.page = None;
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

struct Tree {
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
}

impl Tree {
    fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let root = device.CreateVisual()?;
            target.SetRoot(&root)?;
            Ok(Self { device, _target: target, root })
        }
    }
}

pub struct Board {
    /// La ventana en la que se ven.
    hwnd: HWND,
    tree: Option<Tree>,
    /// De la de más abajo a la de más arriba.
    sheets: Vec<Sheet>,
    crops: Vec<Crop>,
    /// Las que se quitarán en cuanto se vea lo que las sustituye, y desde cuándo esperan.
    leaving: Vec<(Id, Instant)>,
    /// Ya no se ven: su ventana se cierra cuando el compositor lo sepa.
    gone: Vec<Sheet>,
    changed: bool,
    next: u32,
}

impl Board {
    /// La ventana tiene que haberse creado con `WS_EX_NOREDIRECTIONBITMAP`: lo que dibujara ella
    /// taparía las hojas.
    pub fn new(hwnd: HWND) -> Result<Self> {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        // Falla sin consecuencias si ya estaba registrada.
        unsafe {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: win::instance(),
                lpszClassName: CLASS,
                ..Default::default()
            })
        };
        let tree = Some(Tree::new(hwnd)?);
        let (sheets, crops, leaving, gone) = (vec![], vec![], vec![], vec![]);
        Ok(Self { hwnd, tree, sheets, crops, leaving, gone, changed: true, next: 0 })
    }

    /// Una hoja nueva, encima de las de su capa y las de debajo. No se ve hasta que se llena y se
    /// coloca con alguna opacidad.
    pub fn add(&mut self, layer: u8) -> Result<Id> {
        self.next += 1;
        let sheet = Sheet::new(Id(self.next), layer)?;
        let at = self.sheets.partition_point(|s| s.layer <= layer);
        self.sheets.insert(at, sheet);
        Ok(Id(self.next))
    }

    /// Lo de una capa se ve solo dentro de ese hueco, en píxeles de la ventana. La primera vez, antes
    /// de añadirle nada.
    pub fn crop(&mut self, layer: u8, to: RectF) -> Result<()> {
        let Some(c) = self.crops.iter_mut().find(|c| c.layer == layer) else {
            self.crops.push(Crop { layer, to, page: None });
            return Ok(());
        };
        if c.to == to {
            return Ok(());
        }
        c.to = to;
        self.changed = true;
        c.apply()
    }

    fn at(&self, id: Id) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }

    /// La ventana que guarda su imagen, para [`give`].
    pub fn window(&self, id: Id) -> Option<HWND> {
        self.at(id).map(|i| self.sheets[i].hwnd)
    }

    pub fn fill(&mut self, id: Id, picture: &Picture, zone: Option<Rect>) -> Result<()> {
        let Some(h) = self.window(id) else { return Ok(()) };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, picture.bitmap.into());
            let given = give(h, dc, picture.size, zone);
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            given?;
        }
        self.filled(id, picture.size)
    }

    /// Su ventana ya tiene otra imagen, de ese tamaño.
    pub fn filled(&mut self, id: Id, size: (i32, i32)) -> Result<()> {
        let Some(i) = self.at(id) else { return Ok(()) };
        self.sheets[i].size = size;
        if self.sheets[i].page.is_none() { self.wrap(i) } else { Ok(()) }
    }

    /// Lo que hay de una hoja en la raíz del árbol: el hueco de su capa, o ella misma.
    fn outer(&self, s: &Sheet) -> Option<IDCompositionVisual> {
        match self.crops.iter().find(|c| c.layer == s.layer) {
            Some(c) => c.page.clone().map(|p| p.into()),
            None => s.flat(),
        }
    }

    /// Mete la hoja en el árbol de la ventana, en su sitio entre las demás.
    fn wrap(&mut self, i: usize) -> Result<()> {
        let Some(tree) = &self.tree else { return Ok(()) };
        let s = &mut self.sheets[i];
        if s.size.0 <= 0 || s.size.1 <= 0 {
            return Ok(());
        }
        let page: IDCompositionVisual3 = unsafe {
            let page = tree.device.CreateVisual()?;
            page.SetContent(&tree.device.CreateSurfaceFromHwnd(s.hwnd)?)?;
            page.cast()?
        };
        s.page = Some(page.clone());
        s.apply()?;
        let layer = s.layer;
        // Encima de la primera de las de debajo que ya esté.
        let (under, own) = self.sheets[..i].split_at(self.sheets.partition_point(|s| s.layer < layer));
        let top = under.iter().rev().find_map(|s| self.outer(s));
        let next = own.iter().rev().find_map(Sheet::flat);
        match self.crops.iter_mut().find(|c| c.layer == layer) {
            None => insert(&tree.root, &page, next.or(top))?,
            Some(c) => {
                if c.page.is_none() {
                    let hole = unsafe { tree.device.CreateVisual()? };
                    insert(&tree.root, &hole, top)?;
                    c.page = Some(hole);
                    c.apply()?;
                }
                c.page.as_ref().map_or(Ok(()), |hole| insert(hole, &page, next))?;
            }
        }
        self.changed = true;
        Ok(())
    }

    pub fn place(&mut self, id: Id, to: Place) -> Result<()> {
        let Some(i) = self.at(id).filter(|i| self.sheets[*i].place != to) else { return Ok(()) };
        self.sheets[i].place = to;
        self.changed = true;
        self.sheets[i].apply()
    }

    pub fn remove(&mut self, id: Id) {
        let Some(i) = self.at(id) else { return };
        let s = self.sheets.remove(i);
        let hole = self.crops.iter().find(|c| c.layer == s.layer).and_then(|c| c.page.as_ref());
        if let (Some(tree), Some(page)) = (&self.tree, &s.page) {
            let _ = unsafe { hole.unwrap_or(&tree.root).RemoveVisual(page) };
        }
        self.gone.push(s);
        self.changed = true;
    }

    /// La quita dentro de unos cuadros. Lo que la sustituye puede tardar uno o dos en verse, y
    /// entre medias no puede quedar un hueco.
    pub fn retire(&mut self, id: Id) {
        self.leaving.push((id, Instant::now()));
    }

    /// Queda algo por quitar: hay que volver a llamar a [`Board::commit`].
    pub fn busy(&self) -> bool {
        !self.leaving.is_empty()
    }

    /// Todo lo cambiado se ve en el próximo cuadro.
    pub fn commit(&mut self) -> Result<()> {
        let late: Vec<_> = self.leaving.extract_if(.., |(_, since)| since.elapsed() >= OVERLAP).collect();
        late.into_iter().for_each(|(id, _)| self.remove(id));
        if !std::mem::take(&mut self.changed) {
            return Ok(());
        }
        let done = self.tree.as_ref().map_or(Ok(()), |t| unsafe { t.device.Commit() });
        self.gone.clear();
        done
    }

    /// El compositor de Windows se ha reiniciado: conserva las imágenes, que son de sus ventanas,
    /// y olvida el árbol.
    pub fn revive(&mut self) -> Result<()> {
        self.sheets.iter_mut().for_each(|s| s.page = None);
        self.crops.iter_mut().for_each(|c| c.page = None);
        // Una ventana no puede tener dos árboles.
        self.tree = None;
        self.tree = Some(Tree::new(self.hwnd)?);
        (0..self.sheets.len()).try_for_each(|i| self.wrap(i))?;
        self.changed = true;
        self.commit()
    }

    /// Un color liso, que se puede estirar cuanto haga falta.
    pub fn paint(&mut self, id: Id, c: Color) -> Result<()> {
        self.fill(id, &Picture::plain(PLAIN, PLAIN, c)?, None)
    }

    /// Cómo colocar una hoja de [`Board::paint`] para que ocupe ese hueco.
    pub fn stretched(at: (f32, f32), size: (f32, f32), opacity: f32) -> Place {
        let k = 1.0 / PLAIN as f32;
        Place { matrix: [size.0 * k, 0.0, 0.0, size.1 * k, at.0, at.1], opacity, blocky: false }
    }
}
