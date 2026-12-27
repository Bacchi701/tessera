//! La ventana de la calculadora: le pasa a [`Calculator`] lo que se pulsa y lo que se escribe, y le pide
//! a Windows lo que haga falta.

use crate::region;
use serde_json::{Value, json};
use tessera_app::clipboard;
use tessera_app::frame::{Input, Program, Window};
use tessera_app::surface::Renderer;
use tessera_core::almanac::Dates;
use tessera_core::calc_view;
use tessera_core::calculator::{Act, Ask, Calculator, Kept, Menu, Page, Tab};
use tessera_core::command::Command;
use tessera_core::menu;
use tessera_core::panels::Look;
use tessera_core::ui::Scene;

pub struct Desk {
    c: Calculator,
    /// Lo que hace cada cosa que se puede pulsar, como se dibujó, y lo del menú abierto.
    acts: Vec<Act>,
    items: Vec<Act>,
    /// Lo que había al pulsar el botón derecho.
    under: Option<Option<Act>>,
}

/// Qué lista se está viendo. Al cambiar, se empieza por donde toque.
type List = (Page, Tab, bool, bool, usize);

impl Desk {
    pub fn new(kept: Value) -> Desk {
        let mut c = Calculator::new(true, region::marks(), Dates::new(region::today(), region::order()));
        c.restore(&serde_json::from_value::<Kept>(kept).unwrap_or_default());
        Desk { c, acts: vec![], items: vec![], under: None }
    }

    fn act_of(&self, on: &Command) -> Option<Act> {
        if let Command::Pick(n) = on { self.acts.get(*n).copied() } else { None }
    }

    fn list(&self) -> List {
        (self.c.page, self.c.tab, self.c.open, self.c.from, self.c.calc().history.len())
    }

    fn act(&mut self, a: Act, w: &mut Window) {
        let was = self.list();
        match self.c.act(a) {
            Some(Ask::Copy(text)) => clipboard::copy(w.hwnd(), &text),
            Some(Ask::Paste) => self.c.paste(&clipboard::paste(w.hwnd())),
            Some(Ask::Menu(m)) => self.menu(m, a, w),
            Some(Ask::Top(on)) => w.stay_on_top(on),
            None => {}
        }
        self.follow(was, w);
    }

    /// Vuelve a dibujar. La lista se queda donde estaba si es la misma y no ha crecido.
    fn follow(&mut self, was: List, w: &mut Window) {
        let now = self.list();
        if (now.0, now.1, now.2, now.3) == (was.0, was.1, was.2, was.3) && now.4 <= was.4 {
            return w.refresh();
        }
        let drawn = calc_view::draw(&self.c, w.room(), 0.0, w.look(), w.renderer()).0;
        w.jump(calc_view::start(&self.c, &drawn));
    }

    /// Debajo del botón que lo abre.
    fn menu(&mut self, m: Menu, button: Act, w: &mut Window) {
        let place = self.acts.iter().position(|a| *a == button).and_then(|n| w.place_of(&Command::Pick(n)));
        if let Some(r) = place {
            self.menu_at(m, (r.x, r.bottom()), w);
        }
    }

    fn menu_at(&mut self, m: Menu, at: (i32, i32), w: &mut Window) {
        let (items, acts) = menu::numbered(self.c.menu(m));
        self.items = acts;
        w.menu(items, at);
    }

    /// Puede haber cambiado de día o de idioma desde la última vez.
    fn look_again(&mut self, w: &mut Window) {
        self.c.spanish = w.settings().spanish;
        self.c.dates.today = region::today();
        w.refresh();
    }
}

impl Program for Desk {
    fn draw(&mut self, room: (f32, f32), by: f32, look: &Look, r: &Renderer) -> Scene {
        let (scene, acts) = calc_view::draw(&self.c, room, by, look, r);
        self.acts = acts;
        scene
    }

    fn on(&mut self, e: Input, w: &mut Window) {
        match e {
            Input::Click(on) => {
                if let Some(a) = self.act_of(&on) {
                    self.act(a, w);
                }
            }
            Input::Press { on, right: true } => self.under = Some(on.and_then(|c| self.act_of(&c))),
            Input::Menu(at) => match self.under.take() {
                Some(Some(a)) => {
                    if let Some(m) = a.menu() {
                        self.menu_at(m, at, w);
                    }
                }
                Some(None) => self.menu_at(Menu::Line, at, w),
                // Con el teclado.
                None => self.menu(Menu::Line, Act::Screen, w),
            },
            Input::Chosen(n) => {
                if let Some(a) = self.items.get(n).copied() {
                    self.act(a, w);
                }
            }
            Input::Key(k, m) => {
                if let Some(a) = self.c.key(k.0, m.ctrl, m.shift, m.alt) {
                    self.act(a, w);
                }
            }
            Input::Text(text) => {
                let was = self.list();
                for c in text.chars() {
                    self.c.typed(c);
                }
                self.follow(was, w);
            }
            Input::Seen(true) | Input::Front => self.look_again(w),
            _ => {}
        }
    }

    fn keep(&self) -> Value {
        serde_json::to_value(self.c.keep()).unwrap_or_default()
    }

    fn describe(&self, w: &Window) -> Value {
        let (c, calc, f) = (&self.c, self.c.calc(), self.c.format());
        let button = |(n, a): (usize, &Act)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(n))});
        json!({
            "page": c.page.name(), "line": f.line(calc.line().0).0, "value": calc.value().map(|v| f.number(v)),
            "done": calc.out().is_some(), "note": c.note, "open": c.open, "top": c.top,
            "history": calc.history.len(), "memory": calc.memory.len(), "converted": c.converted(),
            "units": c.family().map(|(f, (a, b))| [c.say(f.units[a].name), c.say(f.units[b].name)]),
            "dates": c.dates.answer(c.marks(), c.spanish).0,
            "buttons": self.acts.iter().enumerate().map(button).collect::<Vec<_>>(),
        })
    }
}
