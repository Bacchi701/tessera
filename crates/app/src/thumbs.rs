//! Imágenes en vivo de otras ventanas dentro de una propia. Las compone Windows, sin
//! copiar nada ni gastar mientras no cambian.

use crate::win::{self, hwnd};
use tessera_core::ui::RectF;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;

#[derive(Default)]
pub struct Thumbs(Vec<isize>);

impl Thumbs {
    /// Pone cada ventana en su sitio de `to`, en puntos.
    pub fn new(to: HWND, shown: impl Iterator<Item = (isize, RectF)>, scale: f32, alpha: u8) -> Self {
        let px = |v: f32| (v * scale).round() as i32;
        let mut all = vec![];
        for (h, at) in shown {
            let Ok(thumb) = (unsafe { DwmRegisterThumbnail(to, hwnd(h)) }) else { continue };
            // Sin los bordes invisibles, que dejarían un margen alrededor.
            let (whole, seen) = (win::window_rect(hwnd(h)), win::visible_rect(hwnd(h)));
            let source = whole.zip(seen).map_or(RECT::default(), |(w, s)| RECT {
                left: s.x - w.x,
                top: s.y - w.y,
                right: s.right() - w.x,
                bottom: s.bottom() - w.y,
            });
            let crop = if source.right > source.left { DWM_TNP_RECTSOURCE } else { 0 };
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | crop,
                rcDestination: RECT { left: px(at.x), top: px(at.y), right: px(at.right()), bottom: px(at.bottom()) },
                rcSource: source,
                opacity: alpha,
                fVisible: TRUE,
                ..Default::default()
            };
            let _ = unsafe { DwmUpdateThumbnailProperties(thumb, &props) };
            all.push(thumb);
        }
        Self(all)
    }

    /// Aparecen y se van con la ventana en la que están.
    pub fn fade(&self, alpha: u8) {
        let props = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_OPACITY, opacity: alpha, ..Default::default() };
        for t in &self.0 {
            let _ = unsafe { DwmUpdateThumbnailProperties(*t, &props) };
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        for t in &self.0 {
            let _ = unsafe { DwmUnregisterThumbnail(*t) };
        }
    }
}
