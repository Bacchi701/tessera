//! Lo que sale al dejar el ratón quieto sobre un programa de la barra: sus ventanas con su
//! imagen en vivo, para ir a una o cerrarla sin más.

use super::bars::PATIENCE;
use super::menu::{About, At};
use super::{App, T_PREVIEW};
use crate::log;
use crate::surface::{self, Surface};
use crate::thumbs::Thumbs;
use crate::win::{self, id};
use tessera_core::anim::Track;
use tessera_core::command::Command;
use tessera_core::config::Edge;
use tessera_core::geom::Rect;
use tessera_core::panels::{self, Card};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que hay que quedarse sobre un programa para que salga, en milisegundos.
const HOVER: u32 = 380;
/// Lo que aguanta sin el puntero, para poder ir del botón a la vista.
const GRACE: u32 = 240;
const APPEAR: f32 = 0.16;
const VANISH: f32 = 0.1;
/// Las que caben antes de que dejen de distinguirse.
const MANY: usize = 8;

pub(super) struct Preview {
    pub surface: Surface,
    /// Programa del que es.
    key: String,
    windows: Vec<isize>,
    thumbs: Thumbs,
    /// La ventana que está bajo el puntero.
    over: Option<usize>,
    seen: Track,
    settled: bool,
}

impl Preview {
    fn closing(&self) -> bool {
        self.seen.goal() == 0.0
    }
}

impl App {
    /// El puntero está sobre el programa `i` de la barra, o sobre ninguno.
    pub(super) fn hover_app(&mut self, i: Option<usize>) {
        if std::mem::replace(&mut self.hovered, i) == i {
            return;
        }
        let open = self.preview.as_ref().is_some_and(|p| !p.closing());
        match (i, open) {
            // De un programa a otro, sin esperar.
            (Some(_), true) => self.preview_due(),
            (Some(_), false) => self.timer(T_PREVIEW, HOVER),
            (None, true) => self.timer(T_PREVIEW, GRACE),
            (None, false) => self.stop_timer(T_PREVIEW),
        }
    }

    /// Ha pasado el tiempo de enseñarla o de quitarla.
    pub(super) fn preview_due(&mut self) {
        self.stop_timer(T_PREVIEW);
        if self.preview.as_ref().is_some_and(|p| self.pointer_in == Some(id(p.surface.hwnd))) {
            return;
        }
        match self.hovered {
            // En la vista general ya se ven todas.
            Some(i) if self.menu.is_none() && self.panel.is_none() && self.overview.is_none() => self.open_preview(i),
            _ => self.close_preview(),
        }
    }

    fn open_preview(&mut self, i: usize) {
        let Some(key) = self.apps.get(i).map(|a| a.key.clone()) else { return self.close_preview() };
        let bar = self.placed.iter().find(|p| self.pointer_in == Some(id(p.surface.hwnd)));
        let screen = bar.and_then(|p| self.screens.iter().find(|s| s.id == p.surface.monitor));
        let Some((monitor, scale)) = screen.map(|s| (s.id, s.scale)) else { return };
        let now = self.now();
        match &mut self.preview {
            Some(p) if p.surface.monitor == monitor => {
                p.seen.go(1.0, now, APPEAR);
                p.settled = false;
                if p.key != key {
                    (p.key, p.over) = (key, None);
                }
            }
            _ => {
                let Ok(mut surface) = Surface::panel(monitor, scale, false) else { return };
                surface.hover = self.look.hover();
                surface.glass = self.glazier.glass.clone();
                surface.animated = self.pace() > 0.0;
                surface.alpha = 0;
                let mut seen = Track::new(0.0);
                seen.go(1.0, now, if self.pace() > 0.0 { APPEAR } else { 0.0 });
                let (windows, thumbs) = (vec![], Thumbs::default());
                self.preview = Some(Preview { surface, key, windows, thumbs, over: None, seen, settled: false });
            }
        }
        self.show_preview();
        if let Some(p) = &mut self.preview {
            p.surface.show(true);
        }
    }

    /// Sin animar nada: se va porque se ha elegido algo o porque estorba.
    pub(super) fn drop_preview(&mut self) {
        self.stop_timer(T_PREVIEW);
        if self.preview.take().is_some() {
            surface::give_back();
        }
    }

    fn close_preview(&mut self) {
        let (now, pace) = (self.now(), self.pace());
        if let Some(p) = self.preview.as_mut().filter(|p| !p.closing()) {
            p.seen.go(0.0, now, if pace > 0.0 { VANISH } else { 0.0 });
            p.settled = false;
            self.tuck_soon(PATIENCE);
        }
    }

    /// La lista de ventanas cambió, o el aspecto.
    pub(super) fn show_preview(&mut self) {
        let Some(mut p) = self.preview.take() else { return };
        let Some((i, app)) = self.apps.iter().enumerate().find(|(_, a)| a.key == p.key) else {
            return surface::give_back();
        };
        let (scale, now) = (p.surface.scale, self.now());
        let card = |h: &isize| {
            let w = win::hwnd(*h);
            let live = unsafe { IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() };
            let size = win::visible_rect(w).filter(|r| live && r.w > 0 && r.h > 0);
            let size = size.map_or((16.0, 10.0), |r| (r.w as f32, r.h as f32));
            Card { title: win::title(w), image: Some(app.image), size, live }
        };
        let windows: Vec<isize> = app.windows.iter().take(MANY).copied().collect();
        let cards: Vec<Card> = windows.iter().map(card).collect();
        let bar = self.placed.iter().filter(|b| b.surface.monitor == p.surface.monitor);
        let button = bar.filter_map(|b| b.surface.place_of(&Command::App(i))).next();
        let screen = self.screens.iter().find(|s| s.id == p.surface.monitor);
        let (Some(button), Some(screen)) = (button, screen) else { return };
        let area = self.panel_area(screen);
        let px = |v: f32| (v * scale).round() as i32;
        let gap = px(8.0);
        p.over = p.over.filter(|n| *n < cards.len());
        let max = (area.w - 2 * gap) as f32 / scale;
        let ((w, h), scene, places) = panels::preview(&app.name, &cards, p.over, max, &self.look, &self.renderer);
        let (w, h) = (px(w), px(h));
        let x = (button.x + (button.w - w) / 2).min(area.right() - gap - w).max(area.x + gap);
        let top = self.settings.bars.first().is_some_and(|b| b.edge == Edge::Top);
        let y = if top { area.y + gap } else { area.bottom() - gap - h };
        let rect = Rect::new(x, y, w, h);
        let moved = rect != p.surface.rect || windows != p.windows;
        if let Err(e) = p.surface.present(&self.renderer, rect, scene, now) {
            log::line(&format!("vista previa: {}", e.message()));
        }
        if moved {
            let live = windows.iter().zip(&cards).zip(places).filter(|((_, c), _)| c.live);
            p.thumbs = Thumbs::new(p.surface.hwnd, live.map(|((h, _), at)| (*h, at)), scale, p.surface.alpha);
            p.windows = windows;
        }
        self.preview = Some(p);
    }

    pub(super) fn preview_moving(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| !p.settled || p.surface.busy())
    }

    pub(super) fn step_preview(&mut self) {
        let now = self.now();
        let Some(p) = &mut self.preview else { return };
        if p.surface.busy() {
            let _ = p.surface.draw(&self.renderer, now);
        }
        if p.settled {
            return;
        }
        let seen = p.seen.at(now).clamp(0.0, 1.0);
        p.surface.alpha = (seen * 255.0) as u8;
        let top = self.settings.bars.first().is_some_and(|b| b.edge == Edge::Top);
        let travel = 10.0 * p.surface.scale * if top { -1.0 } else { 1.0 };
        p.surface.offset = ((1.0 - seen) * travel).round() as i32;
        let _ = p.surface.place();
        p.thumbs.fade(p.surface.alpha);
        p.settled = !p.seen.moves(now);
        if p.settled && p.closing() {
            self.drop_preview();
        }
    }

    pub(super) fn is_preview(&self, h: HWND) -> bool {
        self.preview.as_ref().is_some_and(|p| p.surface.hwnd == h)
    }

    /// Pantalla en la que hay una vista previa.
    pub(super) fn preview_on(&self) -> Option<isize> {
        self.preview.as_ref().filter(|p| !p.closing()).map(|p| p.surface.monitor)
    }

    pub(super) fn on_preview(&mut self, msg: u32, lp: isize) {
        let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
        let now = self.now();
        let Some(p) = self.preview.as_mut().filter(|p| !p.closing()) else { return };
        let n = p.windows.len();
        let under = p.surface.hit(x, y).and_then(|h| if let Command::Pick(i) = h.command { Some(i) } else { None });
        match msg {
            WM_MOUSEMOVE => {
                let over = under.map(|i| if i >= n { i - n } else { i });
                if over != p.over {
                    p.over = over;
                    self.show_preview();
                }
            }
            WM_MOUSELEAVE => {
                if p.over.take().is_some() {
                    self.show_preview();
                }
                self.timer(T_PREVIEW, GRACE);
            }
            WM_LBUTTONDOWN => p.surface.press(true, now),
            WM_LBUTTONUP | WM_MBUTTONUP => {
                p.surface.press(false, now);
                let Some(i) = under else { return };
                let h = p.windows[i % n.max(1)];
                if msg == WM_MBUTTONUP || i >= n {
                    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                } else {
                    self.drop_preview();
                    self.activate(h);
                }
            }
            WM_RBUTTONUP => {
                let (key, at) = (p.key.clone(), At::Point(p.surface.rect.x + x, p.surface.rect.y + y));
                self.drop_preview();
                self.open_menu(About::App(key), at);
            }
            _ => {}
        }
    }

    pub(super) fn describe_preview(&self) -> serde_json::Value {
        match self.preview.as_ref().filter(|p| !p.closing()) {
            Some(p) => serde_json::json!({
                "window": id(p.surface.hwnd), "app": p.key, "windows": p.windows, "live": p.thumbs.len(),
            }),
            None => serde_json::Value::Null,
        }
    }
}
