//! El punto del reloj, si hay avisos sin ver. Cuándo se pone y cuándo se quita está en
//! [`tessera_core::news`]; aquí, enterarse de que llega uno y mirar si queda alguno. Eso lo hace el proceso
//! auxiliar, que termina en cuanto contesta.

use super::{App, T_NEWS, WM_NEWS};
use crate::arrivals::Arrivals;
use crate::center::ORDER;
use crate::side::Side;
use crate::win::{self, id};
use tessera_core::center::{Ask, Tell, Watch};
use tessera_core::command::Panel;
use tessera_core::news::News;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub(super) struct Dot {
    news: News,
    /// Solo si hay dónde ponerlo.
    arrivals: Option<Arrivals>,
    /// Quien mira si queda alguno, mientras lo hace.
    side: Option<Side<Tell>>,
}

impl Dot {
    pub(super) fn on(&self) -> bool {
        self.news.on()
    }

    /// Salta cuando llega un aviso.
    pub(super) fn event(&self) -> Option<HANDLE> {
        self.arrivals.as_ref().map(Arrivals::event)
    }
}

/// Lo que dura el cartel de un aviso, según la Configuración de Windows, en segundos.
fn shown() -> f64 {
    let mut seconds = 5u32;
    let to = Some((&raw mut seconds).cast());
    let _ = unsafe { SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, to, Default::default()) };
    seconds as f64
}

impl App {
    /// Se vigila si llegan mientras haya dónde poner el punto.
    pub(super) fn follow_news(&mut self) {
        if self.settings.dot != self.dot.arrivals.is_some() {
            self.dot.arrivals = self.settings.dot.then(Arrivals::open).flatten();
            self.see_news();
        }
    }

    /// Se están viendo los avisos, o se acaban de ver.
    pub(super) fn see_news(&mut self) {
        let at = unsafe { GetSystemTimeAsFileTime() };
        self.dot.news.see((at.dwHighDateTime as i64) << 32 | at.dwLowDateTime as i64);
        self.dot.side = None;
        self.stop_timer(T_NEWS);
        self.paint();
    }

    /// Ha llegado uno, o más.
    pub(super) fn news_came(&mut self) {
        if !self.dot.arrivals.as_ref().is_some_and(Arrivals::again) {
            self.dot.arrivals = None;
        }
        // Con el panel abierto se ve llegar.
        if !self.seeing_news() {
            self.dot.news.came(self.now(), shown());
            self.wait_news();
        }
    }

    /// Se usa otra ventana. Si es la del programa que avisó, puede que quite los suyos al leerlos en ella.
    pub(super) fn used_news(&mut self) {
        self.dot.news.used(self.now());
        self.wait_news();
    }

    pub(super) fn wait_news(&self) {
        if let Some(left) = self.dot.news.left(self.now()) {
            self.timer(T_NEWS, (left * 1000.0) as u32);
        }
    }

    /// Toca mirar. En medio de un juego, con la sesión bloqueada o la pantalla apagada se deja para después.
    pub(super) fn look_news(&mut self) {
        self.stop_timer(T_NEWS);
        if !self.activity.sampling() {
            return;
        }
        let (Some(since), Ok(me)) = (self.dot.news.look(self.now()), std::env::current_exe()) else { return };
        let main = id(self.main);
        let side = Side::open(me, ORDER, move || {
            let _ = unsafe { PostMessageW(Some(win::hwnd(main)), WM_NEWS, WPARAM(0), LPARAM(0)) };
        });
        let _ = side.say(&Ask::Watch(Watch::News(since)));
        self.dot.side = Some(side);
    }

    /// Quien mira ha dicho algo, o se ha caído.
    pub(super) fn hear_news(&mut self) {
        let Some(side) = &self.dot.side else { return };
        let any = side.heard().into_iter().find_map(|t| if let Tell::News(any) = t { Some(any) } else { None });
        if any.is_none() && !side.over() {
            return;
        }
        any.into_iter().for_each(|any| self.dot.news.told(any));
        self.dot.side.take().into_iter().for_each(Side::finish);
        self.paint();
    }

    fn seeing_news(&mut self) -> bool {
        self.dials().is_some_and(|d| d.is(Panel::Notices))
    }
}
