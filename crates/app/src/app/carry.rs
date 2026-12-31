//! Llevar un programa de la barra a otro sitio con el ratón. Los demás le van dejando hueco, y el orden
//! nuevo se guarda al soltarlo.

use super::App;
use super::apps::PINS;
use super::bars::PATIENCE;
use crate::paths;
use crate::win::{self, id};
use tessera_core::command::Command;
use tessera_core::rank::{self, Hold};
use tessera_core::ui::{RectF, cell_of};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

/// El programa de la barra sobre el que se pulsó.
pub(super) struct Carried {
    /// En qué barra.
    bar: isize,
    key: String,
    hold: Hold,
    /// Cómo estaba todo, por si hay que dejarlo igual.
    from: usize,
    pins: Option<Vec<String>>,
}

impl App {
    /// En qué barra se está llevando uno, si no es solo un clic.
    pub(super) fn carrying(&self) -> Option<isize> {
        self.carried.as_ref().filter(|c| c.hold.moved()).map(|c| c.bar)
    }

    /// Se pulsa en la barra. Si es sobre un programa, puede que sea para llevárselo.
    pub(super) fn grab_app(&mut self, h: HWND, (x, y): (i32, i32)) {
        self.spent = false;
        let Some(s) = self.placed.iter().map(|p| &p.surface).find(|s| s.hwnd == h) else { return };
        let Some(hit) = s.hit(x, y) else { return };
        let Command::App(from) = hit.command else { return };
        let Some(app) = self.apps.get(from) else { return };
        let hold = Hold::new(x as f32 / s.scale, cell_of(&hit.rect));
        self.carried = Some(Carried { bar: id(h), key: app.key.clone(), hold, from, pins: self.pins.clone() });
        let _ = unsafe { SetCapture(h) };
    }

    /// El ratón se mueve. Devuelve si se está llevando uno.
    pub(super) fn carry_app(&mut self, h: HWND, x: i32) -> bool {
        let (now, pace) = (self.now(), self.pace());
        let Some(c) = self.carried.as_mut().filter(|c| c.bar == id(h)) else { return false };
        let Some(p) = self.placed.iter_mut().find(|p| p.surface.hwnd == h) else { return false };
        let x = x as f32 / p.surface.scale;
        let first = !c.hold.moved();
        if !c.hold.drag(x) {
            return false;
        }
        let Some(i) = self.apps.iter().position(|a| a.key == c.key) else { return true };
        let (image, hits) = (self.apps[i].image, &p.surface.scene.hits);
        let own = hits.iter().filter(|h| h.command == Command::App(i)).map(|h| cell_of(&h.rect));
        let apart = |r: &RectF| (r.x + r.w / 2.0 - x).abs();
        let cell = own.min_by(|a, b| apart(a).total_cmp(&apart(b)));
        // Puede que no quepan todos.
        let many = hits.iter().filter(|h| matches!(h.command, Command::App(_))).count().min(self.apps.len());
        let (Some(cell), Some(slot)) = (cell, p.live.place(image)) else { return true };
        let at = c.hold.place(x, cell, slot, many);
        p.live.carry(image, at, now, pace);
        if first {
            p.surface.grip = Some(Command::App(i));
            self.hover_app(None);
        }
        self.move_app(i, at.round() as usize);
        true
    }

    /// Cambia un programa de puesto, y los anclados con él.
    fn move_app(&mut self, from: usize, to: usize) {
        if from == to || to >= self.apps.len() {
            return;
        }
        let app = self.apps.remove(from);
        self.apps.insert(to, app);
        self.order_pins();
        for p in &mut self.placed {
            p.surface.rename(|c| {
                if let Command::App(n) = c {
                    *n = rank::after_move(*n, from, to);
                }
            });
        }
        self.paint();
    }

    /// Los anclados, en el orden en que se ven.
    pub(super) fn order_pins(&mut self) {
        let shown: Vec<String> = self.apps.iter().map(|a| a.key.clone()).collect();
        if let Some(pins) = &mut self.pins {
            *pins = rank::pinned(pins, &shown);
        }
    }

    /// Se suelta el botón en la barra. Devuelve si no hay que tomarlo por un clic.
    pub(super) fn drop_app(&mut self, h: HWND, at: (i32, i32)) -> bool {
        if std::mem::take(&mut self.spent) {
            return true;
        }
        let Some(c) = self.carried.take_if(|c| c.bar == id(h)) else { return false };
        let _ = unsafe { ReleaseCapture() };
        let size = self.placed.iter().find(|p| p.surface.hwnd == h).map(|p| p.surface.rect);
        let inside = size.is_some_and(|r| (0..r.w).contains(&at.0) && (0..r.h).contains(&at.1));
        if !c.hold.moved() {
            // Pulsar y soltar fuera es arrepentirse.
            return !inside;
        }
        self.land_app();
        if self.pins != c.pins {
            self.report(self.pins.as_ref().map_or(Ok(()), |pins| paths::save(PINS, pins)));
        }
        self.on_pointer(h, inside.then_some(at));
        true
    }

    /// Se ha perdido el ratón, o la barra: todo vuelve a como estaba.
    pub(super) fn cancel_carry(&mut self) {
        let Some(c) = self.carried.take() else { return };
        if win::has_mouse(win::hwnd(c.bar)) {
            let _ = unsafe { ReleaseCapture() };
        }
        if !c.hold.moved() {
            return;
        }
        // Cuando por fin se suelte el botón, no será un clic.
        self.spent = true;
        self.land_app();
        if let Some(i) = self.apps.iter().position(|a| a.key == c.key) {
            self.move_app(i, c.from.min(self.apps.len() - 1));
            self.pins = c.pins;
        }
        self.tuck_soon(PATIENCE);
    }

    /// El que se llevaba ya no está en la barra.
    pub(super) fn check_carry(&mut self) {
        if self.carried.as_ref().is_some_and(|c| !self.apps.iter().any(|a| a.key == c.key)) {
            self.cancel_carry();
        }
    }

    /// El que se llevaba va a su sitio.
    fn land_app(&mut self) {
        let (now, pace) = (self.now(), self.pace());
        for p in &mut self.placed {
            p.live.release(now, pace);
            p.surface.grip = None;
        }
    }
}
