//! La ventana de la calculadora: le pasa a [`Calculator`] lo que se pulsa y lo que se escribe, y le pide
//! a Windows lo que haga falta.

use serde_json::{Value, json};
use tessera_app::frame::{Input, Mods, Program, Window};
use tessera_app::surface::Renderer;
use tessera_app::{clipboard, region};
use tessera_core::almanac::Dates;
use tessera_core::calc_view;
use tessera_core::calculator::{Act, Ask, Calculator, Kept, Menu, Page, Tab};
use tessera_core::command::Command;
use tessera_core::panels::Look;
use tessera_core::ui::Scene;
use tessera_core::{graph, menu};

pub struct Desk {
    c: Calculator,
    /// Lo que hace cada cosa que se puede pulsar, como se dibujó, y lo del menú abierto.
    acts: Vec<Act>,
    items: Vec<Act>,
    /// Lo que había al pulsar el botón derecho.
    under: Option<Option<Act>>,
    /// Por dónde va el puntero, en píxeles de la ventana, y si falta tenerlo en cuenta.
    at: Option<(i32, i32)>,
    moved: bool,
    /// Desde dónde se está arrastrando la gráfica, y si se ha movido ya.
    grab: Option<(i32, i32)>,
    dragged: bool,
    /// Lo que ha girado la rueda sobre la lista de funciones, sin llegar a mover una.
    turned: f32,
}

/// Qué lista se está viendo. Al cambiar, se empieza por donde toque.
type List = (Page, Tab, bool, bool, Option<usize>);

impl Desk {
    pub fn new(kept: Value) -> Desk {
        let mut c = Calculator::new(true, region::marks(), Dates::new(region::today(), region::order()));
        c.restore(&serde_json::from_value::<Kept>(kept).unwrap_or_default());
        let (at, grab, moved, dragged) = (None, None, false, false);
        Desk { c, acts: vec![], items: vec![], under: None, at, moved, grab, dragged, turned: 0.0 }
    }

    fn act_of(&self, on: &Command) -> Option<Act> {
        if let Command::Pick(n) = on { self.acts.get(*n).copied() } else { None }
    }

    /// La lista que se ve, y cuántas cosas ha dejado el historial en ella.
    fn list(&self) -> (List, usize) {
        let of = if self.c.page == Page::Graph { self.c.graph.chosen() } else { None };
        ((self.c.page, self.c.tab, self.c.open, self.c.from, of), self.c.calc().history.len())
    }

    fn act(&mut self, a: Act, w: &mut Window) {
        let was = self.list();
        match self.c.act(a) {
            Some(Ask::Copy(text)) => {
                clipboard::copy(w.hwnd(), &text);
            }
            Some(Ask::Paste) => self.c.paste(&clipboard::paste(w.hwnd(), clipboard::LINE)),
            Some(Ask::Menu(m)) => self.menu(m, a, w),
            Some(Ask::Top(on)) => w.stay_on_top(on),
            None => {}
        }
        self.follow(was, w);
    }

    /// Vuelve a dibujar. La lista se queda donde estaba si es la misma y no ha crecido.
    fn follow(&mut self, was: (List, usize), w: &mut Window) {
        let now = self.list();
        if now.0 == was.0 && now.1 <= was.1 {
            return w.refresh();
        }
        let drawn = calc_view::draw(&mut self.c, w.room(), 0.0, w.look(), w.renderer()).0;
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

    /// En la gráfica, lo que haya hecho el puntero desde la última vez: arrastrarla, o señalar algo.
    /// Devuelve si se ha movido.
    fn trail(&mut self, w: &mut Window) -> bool {
        if !std::mem::take(&mut self.moved) {
            return false;
        }
        let points = |(x, y): (i32, i32)| (x as f32 / w.scale(), y as f32 / w.scale());
        // Encima de un botón no se está mirando una curva.
        let on = self.at.filter(|at| w.at(*at).and_then(|c| self.act_of(c)) == Some(PLANE));
        let g = &mut self.c.graph;
        let was = (g.view, g.pointer);
        // El aviso puede ser el de haber llegado aquí, de justo antes de pulsar.
        if let (Some(from), Some(to)) = (self.grab, self.at)
            && from != to
        {
            let (from, to) = (points(from), points(to));
            g.drag((to.0 - from.0, to.1 - from.1));
            (self.grab, self.dragged) = (self.at, true);
        }
        g.pointer = on.map(points);
        if (g.view, g.pointer) != was {
            w.refresh();
        }
        true
    }

    /// La rueda acerca y aleja la gráfica, con Mayús solo a lo ancho y con Ctrl y Mayús solo a lo alto.
    /// Fuera de ella mueve la lista que tenga debajo.
    fn wheel(&mut self, turns: f32, at: (i32, i32), mods: Mods, w: &mut Window) {
        let at = (at.0 as f32 / w.scale(), at.1 as f32 / w.scale());
        if self.c.page == Page::Graph && self.c.graph.plane.contains(at.0, at.1) {
            let by = NOTCH.powf(-f64::from(turns));
            let by = match (mods.shift, mods.ctrl) {
                (true, false) => (by, 1.0),
                (true, true) => (1.0, by),
                _ => (by, by),
            };
            return self.c.graph.zoom(at, by);
        }
        if self.c.page == Page::Graph && calc_view::is_list(w.room(), at) {
            self.turned -= turns;
            self.c.graph.roll(self.turned.trunc() as i32);
            self.turned = self.turned.fract();
            return w.refresh();
        }
        w.roll(turns);
    }

    /// Puede haber cambiado de día o de idioma desde la última vez.
    fn look_again(&mut self, w: &mut Window) {
        self.c.spanish = w.settings().spanish;
        self.c.dates.today = region::today();
        w.refresh();
    }
}

const PLANE: Act = Act::Graph(graph::Act::Plane);
/// Cuánto acerca o aleja cada muesca de la rueda.
const NOTCH: f64 = 1.25;

impl Program for Desk {
    fn draw(&mut self, room: (f32, f32), by: f32, look: &Look, r: &Renderer) -> Scene {
        let (scene, acts) = calc_view::draw(&mut self.c, room, by, look, r);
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
            Input::Press { on: Some(on), .. } if self.act_of(&on) == Some(PLANE) => {
                (self.grab, self.dragged) = (self.at, false);
                w.grab();
            }
            Input::Pointer(at) => (self.at, self.moved) = (at, true),
            Input::Release if self.grab.is_some() => {
                self.trail(w);
                self.grab = None;
                // Un clic sin más quita lo que se estuviera señalando.
                if !self.dragged {
                    self.c.graph.shown = None;
                    w.refresh();
                }
            }
            Input::Wheel { turns, at, mods } => self.wheel(turns, at, mods, w),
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
            Input::Seen(true) | Input::Front(true) => self.look_again(w),
            _ => {}
        }
    }

    /// Lo que pide el puntero se hace una vez por cuadro, aunque el ratón avise más veces.
    fn step(&mut self, w: &mut Window, now: f64) -> bool {
        if self.c.page != Page::Graph {
            return false;
        }
        let moved = self.trail(w);
        let (was, animated) = (self.c.graph.view, w.settings().animations.enabled);
        let going = self.c.graph.step(now, animated);
        if self.c.graph.view != was {
            w.refresh();
        }
        moved || going
    }

    fn keep(&self) -> Value {
        serde_json::to_value(self.c.keep()).unwrap_or_default()
    }

    fn describe(&self, w: &Window) -> Value {
        let (c, calc, f) = (&self.c, self.c.calc(), self.c.format());
        let button = |(n, a): (usize, &Act)| json!({"act": format!("{a:?}"), "rect": w.place_of(&Command::Pick(n))});
        let (g, v) = (&c.graph, c.graph.view);
        let under =
            |m: graph::Mark| json!({"curve": m.curve, "kind": m.kind.map(|k| format!("{k:?}")), "at": [m.x, m.y]});
        json!({
            "page": c.page.name(), "line": f.line(calc.line().0).0, "value": calc.value().map(|v| f.number(v)),
            "done": calc.out().is_some(), "note": c.note, "open": c.open, "top": c.top,
            "history": calc.history.len(), "memory": calc.memory.len(), "converted": c.converted(),
            "units": c.family().map(|(f, (a, b))| [c.say(f.units[a].name), c.say(f.units[b].name)]),
            "dates": c.dates.answer(c.marks(), c.spanish).0,
            "graph": {
                "curves": g.curves.iter().map(|g| f.line(g.calc.line().0).0).collect::<Vec<_>>(),
                "at": g.at, "first": g.first, "rows": g.rows, "drawn": g.drawn().len(),
                "view": [v.x, v.y, v.wide, v.tall], "shown": g.shown.map(|s| [s.x, s.y]),
                "under": g.under(&g.traced()).map(under),
            },
            "buttons": self.acts.iter().enumerate().map(button).collect::<Vec<_>>(),
        })
    }
}
