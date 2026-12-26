//! Pone y quita el vidrio de un programa según lo que se pide y lo que Windows permite, y lo
//! vuelve a poner cuando el compositor se reinicia.

use crate::glass::{self, Glass, Style};
use crate::{log, paths, tweaks};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tessera_core::config::GlassStyle;
use windows::core::Result;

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

impl NoGlass {
    /// Lo que lo impide ahora mismo, si algo lo impide.
    pub fn now(battery_saver: bool) -> Option<NoGlass> {
        if battery_saver {
            Some(NoGlass::Saver)
        } else if !tweaks::is_transparent() {
            Some(NoGlass::Opaque)
        } else if !glass::is_fast() {
            Some(NoGlass::Slow)
        } else {
            None
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            NoGlass::Saver => "lo apaga el ahorro de energía",
            NoGlass::Opaque => "Windows tiene apagada la transparencia",
            NoGlass::Slow => "la tarjeta gráfica no puede ahora",
        }
    }
}

/// El vidrio líquido usa funciones de Windows sin documentar. Por si en alguna edición
/// cerraran el programa o el compositor, se apunta que se va a usar y se borra al verlo puesto:
/// si la nota sigue ahí dos arranques después, se usa el esmerilado hasta la próxima versión.
pub struct Glazier {
    /// El que hay puesto.
    pub glass: Option<Rc<Glass>>,
    /// Cuándo dejó de haberlo.
    gone: Option<Instant>,
    /// Dónde se apunta: cada programa en el suyo.
    note: &'static str,
    tries: u32,
    /// No se puede contar con el líquido.
    broken: bool,
    /// Cuándo se puso el líquido.
    since: Option<Instant>,
    falls: u32,
}

impl Glazier {
    pub fn new(note: &'static str) -> Self {
        let kept = paths::load::<(String, u32)>(note);
        let tries = kept.filter(|(v, _)| v == env!("CARGO_PKG_VERSION")).map_or(0, |(_, n)| n);
        if tries >= 2 {
            log::line("el vidrio líquido no llegó a ponerse las últimas veces: se usa el esmerilado");
        }
        Self { glass: None, gone: None, note, tries, broken: tries >= 2, since: None, falls: 0 }
    }

    /// Deja puesto el que se pide, o ninguno. Si no puede ser el líquido, el esmerilado.
    pub fn set(&mut self, want: Option<Style>) {
        if self.glass.as_ref().is_some_and(|g| g.refresh().is_err()) {
            self.fell();
        }
        let Some(mut style) = want else {
            if self.glass.take().is_some() {
                self.gone = Some(Instant::now());
            }
            return;
        };
        if self.broken {
            style.kind = GlassStyle::Frosted;
        }
        if self.glass.as_ref().is_none_or(|g| g.style != style) {
            self.glass = self.make(style);
        }
    }

    fn make(&mut self, style: Style) -> Option<Rc<Glass>> {
        let liquid = style.kind == GlassStyle::Liquid;
        self.since = liquid.then(Instant::now);
        if liquid {
            self.tries += 1;
            self.save();
        }
        match Glass::new(style) {
            Ok(g) => return Some(Rc::new(g)),
            Err(e) => log::line(&format!("sin vidrio {:?}: {}", style.kind, e.message())),
        }
        // Que Windows diga que no, no cuenta como un cierre.
        self.forget();
        if !liquid || self.is_waiting() {
            return None;
        }
        self.broken = true;
        self.make(Style { kind: GlassStyle::Frosted, ..style })
    }

    /// Conviene pedirlo otra vez dentro de un rato: mientras el compositor se reinicia, Windows
    /// dice que no puede, o falla.
    pub fn is_waiting(&self) -> bool {
        self.glass.is_none() && self.gone.is_some_and(|t| t.elapsed() < Duration::from_secs(20))
    }

    /// Mira qué ventanas hay ahora detrás. Devuelve si aún hay que comprobar, en un segundo, que
    /// se ha puesto bien. Si falla, hay que volver a pedirlo.
    pub fn look(&mut self) -> Result<bool> {
        let Some(glass) = &self.glass else { return Ok(false) };
        if let Err(e) = glass.refresh() {
            self.fell();
            return Err(e);
        }
        let soon = self.since.is_some_and(|t| t.elapsed() < Duration::from_millis(900));
        let seen = glass.is_seen();
        if seen && !soon {
            self.forget();
        }
        Ok(seen && soon)
    }

    /// El compositor se ha reiniciado y ha olvidado el vidrio. Dos veces al poco de poner el
    /// líquido no es casualidad.
    pub fn fell(&mut self) {
        if self.glass.take().is_none() {
            return;
        }
        self.gone = Some(Instant::now());
        if self.since.take().is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            self.falls += 1;
            if self.falls >= 2 {
                log::line("Windows no puede con el vidrio líquido: se usa el esmerilado");
                (self.tries, self.broken) = (2, true);
                self.save();
            }
        }
    }

    fn save(&self) {
        if let Err(e) = paths::save(self.note, &(env!("CARGO_PKG_VERSION"), self.tries)) {
            log::line(&e);
        }
    }

    pub fn forget(&mut self) {
        if self.tries > 0 && !self.broken {
            self.tries = 0;
            let _ = std::fs::remove_file(paths::state_dir().join(self.note));
        }
    }
}

/// Cerrar el programa antes de verlo puesto no es que Windows lo haya cerrado.
impl Drop for Glazier {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.forget();
        }
    }
}
