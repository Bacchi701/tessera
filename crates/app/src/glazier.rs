//! Pone y quita el vidrio de un programa según lo que se pide y lo que Windows permite, y lo
//! vuelve a poner cuando el compositor se reinicia o alguien empieza a capturar la pantalla.

use crate::captures::Watch;
use crate::glass::{self, Glass, Style};
use crate::{log, paths, tweaks};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tessera_core::config::GlassStyle;
use windows::Win32::Foundation::HWND;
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

/// Lo que se ha visto al mirar detrás del vidrio.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glance {
    /// Las ventanas no son las mismas que la última vez, o no están en el mismo sitio.
    pub changed: bool,
    /// Aún hay que comprobar, en un segundo, que el vidrio se ha puesto bien.
    pub soon: bool,
}

/// El vidrio líquido usa funciones de Windows sin documentar. Por si en alguna edición
/// cerraran el programa o el compositor, se apunta que se va a usar y se borra al verlo puesto:
/// si la nota sigue ahí dos arranques después, se usa el esmerilado hasta la próxima versión.
pub struct Glazier {
    /// El que hay puesto.
    pub glass: Option<Rc<Glass>>,
    /// Cuándo dejó de haberlo.
    gone: Option<Instant>,
    /// Última señal de que el compositor se reiniciaba.
    restart: Option<Instant>,
    /// Dónde se apunta: cada programa en el suyo.
    note: String,
    tries: u32,
    /// No se puede contar con el líquido.
    broken: bool,
    /// Cuándo se puso el líquido.
    since: Option<Instant>,
    /// Reinicios seguidos al poco de ponerlo.
    falls: u32,
    /// A quién se avisa, y con qué mensaje, de que alguien empieza o deja de capturar la pantalla. Al recibirlo hay que
    /// volver a pedir el vidrio.
    tell: (HWND, u32),
    /// Solo mientras hay vidrio.
    captures: Option<Watch>,
}

impl Glazier {
    pub fn new(note: &str, window: HWND, message: u32) -> Self {
        let kept = paths::load::<(String, u32)>(note);
        let tries = kept.filter(|(v, _)| v == env!("CARGO_PKG_VERSION")).map_or(0, |(_, n)| n);
        if tries >= 2 {
            log::line("el vidrio líquido no llegó a ponerse las últimas veces: se usa el esmerilado");
        }
        let note = note.into();
        Self {
            glass: None,
            gone: None,
            restart: None,
            note,
            tries,
            broken: tries >= 2,
            since: None,
            falls: 0,
            tell: (window, message),
            captures: None,
        }
    }

    /// Deja puesto el que se pide, o ninguno. Si no puede ser el líquido, el esmerilado. Devuelve si hay que
    /// dibujar otra vez lo que lo lleva, porque es otro.
    pub fn set(&mut self, want: Option<Style>) -> bool {
        let old = self.glass.clone();
        self.change(want);
        match (&old, &self.glass) {
            (Some(a), Some(b)) => !Rc::ptr_eq(a, b),
            (a, b) => a.is_some() != b.is_some(),
        }
    }

    fn change(&mut self, want: Option<Style>) {
        if self.glass.as_ref().is_some_and(|g| g.refresh().is_err()) {
            self.fell();
        }
        let Some(mut style) = want else {
            if self.glass.take().is_some() {
                self.gone = Some(Instant::now());
            }
            self.captures = None;
            return;
        };
        let (window, message) = self.tell;
        let shared = self.captures.get_or_insert_with(|| Watch::new(window, message)).is_on();
        if self.broken {
            style.kind = GlassStyle::Frosted;
        }
        if self.glass.as_ref().is_none_or(|g| (g.style, g.shared) != (style, shared)) {
            // Windows avisa al empezar a reiniciarlo y al acabar: ponerlo en medio sería perderlo.
            let calm = is_past(self.restart, 1500);
            self.glass = if calm { self.make(style, shared) } else { None };
        }
    }

    fn make(&mut self, style: Style, shared: bool) -> Option<Rc<Glass>> {
        // Mientras se captura la pantalla no se usa nada sin documentar.
        let liquid = style.kind == GlassStyle::Liquid && !shared;
        self.since = liquid.then(Instant::now);
        if liquid {
            self.tries += 1;
            self.save();
        }
        match Glass::new(style, shared) {
            Ok(g) => return Some(Rc::new(g)),
            Err(e) => log::line(&format!("sin vidrio {:?}: {}", style.kind, e.message())),
        }
        // Que Windows diga que no, no cuenta como un cierre.
        self.forget();
        if !liquid || self.is_waiting() {
            return None;
        }
        self.broken = true;
        self.make(Style { kind: GlassStyle::Frosted, ..style }, shared)
    }

    /// Alguien captura la pantalla, y el vidrio no sale ahí.
    pub fn is_shared(&self) -> bool {
        self.glass.as_ref().is_some_and(|g| g.shared)
    }

    /// Conviene pedirlo otra vez dentro de un rato: mientras el compositor se reinicia, Windows
    /// dice que no puede, o falla.
    pub fn is_waiting(&self) -> bool {
        self.glass.is_none() && !is_past(self.gone, 20_000)
    }

    /// Mira qué ventanas hay ahora detrás. Si falla, hay que volver a pedir el vidrio.
    pub fn look(&mut self) -> Result<Glance> {
        let Some(glass) = &self.glass else { return Ok(Glance::default()) };
        let changed = match glass.refresh() {
            Ok(changed) => changed,
            Err(e) => {
                self.fell();
                return Err(e);
            }
        };
        let soon = !is_past(self.since, 900);
        let seen = glass.is_seen();
        if seen && !soon {
            self.forget();
        }
        Ok(Glance { changed, soon: seen && soon })
    }

    /// El compositor se reinicia, y con él se va el vidrio. Dos veces seguidas al poco de poner
    /// el líquido no es casualidad.
    pub fn fell(&mut self) {
        let now = Some(Instant::now());
        (self.gone, self.restart) = (now, now);
        if self.glass.take().is_none() {
            return;
        }
        self.falls = if is_past(self.since.take(), 10_000) { 0 } else { self.falls + 1 };
        if self.falls >= 2 {
            log::line("Windows no puede con el vidrio líquido: se usa el esmerilado");
            (self.tries, self.broken) = (2, true);
            self.save();
        }
    }

    fn save(&self) {
        if let Err(e) = paths::save(&self.note, &(env!("CARGO_PKG_VERSION"), self.tries)) {
            log::line(&e);
        }
    }

    pub fn forget(&mut self) {
        if self.tries > 0 && !self.broken {
            self.tries = 0;
            let _ = std::fs::remove_file(paths::state_dir().join(&self.note));
        }
    }
}

/// Ya han pasado esos milisegundos, o no hay nada que esperar.
fn is_past(since: Option<Instant>, ms: u64) -> bool {
    since.is_none_or(|t| t.elapsed() >= Duration::from_millis(ms))
}

/// Cerrar el programa antes de verlo puesto no es que Windows lo haya cerrado.
impl Drop for Glazier {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.forget();
        }
    }
}
