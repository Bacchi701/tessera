//! La calculadora: qué página se ve, lo que hay escrito en cada una y lo que hace cada botón y cada
//! tecla. Lo que hay que pedirle a Windows lo devuelve como [`Ask`]. Cómo se ve está en
//! [`crate::calc_view`].

use crate::almanac::{self, Dates, Field};
use crate::bits::{Base, Bits};
use crate::calc::{Calc, Format, Func, Key, Marks, Op, Piece, Post, Trig};
use crate::graph::{self, Graph};
use crate::math::Angle;
use crate::menu::Item;
use crate::number::{Num, Style};
use crate::units::{self, FAMILIES, Family};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Standard,
    Scientific,
    Graph,
    Programmer,
    Dates,
    /// Una de las [`FAMILIES`].
    Units(usize),
}

/// Lo que se recuerda mientras está abierta, y se ve a la derecha o en el sitio de las teclas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    #[default]
    History,
    Memory,
}

/// Qué hacen en Programador los botones de mover los bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shift {
    #[default]
    Arithmetic,
    Logical,
    Circular,
    Carry,
}

/// Con uno de los números de la memoria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Clear,
    Recall,
    Add,
    Sub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Pages,
    Trig,
    More,
    Bitwise,
    /// El de lo escrito, el de una operación del historial y el de un número de la memoria.
    Line,
    Entry(usize),
    Stored(usize),
    /// El de la gráfica y el de una de sus funciones.
    Plane,
    Curve(usize),
}

/// Lo que se copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Result,
    Line,
    Entry(usize),
    Stored(usize),
    Curve(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Key(Key),
    /// La pantalla, donde no hay nada que pulsar: solo tiene menú.
    Screen,
    /// Lleva el cursor a ese sitio de la operación.
    Caret(usize),
    Page(Page),
    Menu(Menu),
    /// La otra función de cada botón.
    Second,
    Angle(Angle),
    /// Con exponente siempre, o solo si hace falta.
    Style,
    Base(Base),
    Width(u32),
    /// Los bits en el sitio de las teclas.
    Bits(bool),
    Bit(u32),
    Shift(Shift),
    Tab(Tab),
    /// Donde no cabe a la derecha, lo pone o lo quita de encima de las teclas.
    Open(bool),
    /// La operación de antes o la de después de la que se ve.
    Older,
    Newer,
    Recall(usize),
    Forget(usize),
    Wipe(Tab),
    Store,
    Stored(Stored, usize),
    /// La lista de medidas, para elegir de cuál se pasa o a cuál.
    Choose(bool),
    Unit(usize),
    Swap,
    Dates(almanac::Act),
    Graph(graph::Act),
    Copy(What),
    Paste,
    Random,
    Top(bool),
}

/// Lo que hay que pedirle a Windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Copy(String),
    /// Lo que haya copiado, para [`Calculator::paste`].
    Paste,
    Menu(Menu),
    /// Siempre encima de las demás ventanas, o como todas.
    Top(bool),
}

/// Lo que se recuerda de una vez para otra. Nada de lo que se ha calculado.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    page: String,
    tab: Tab,
    angle: Angle,
    /// El de la gráfica, si no es el suyo.
    graph: Option<Angle>,
    base: Base,
    width: u32,
    shift: Shift,
    units: BTreeMap<String, (String, String)>,
}

#[derive(Clone)]
pub struct Calculator {
    pub page: Page,
    pub spanish: bool,
    marks: Marks,
    /// Lo escrito en Estándar y Científica, en Programador y en los conversores.
    plain: Calc,
    whole: Calc,
    amount: Calc,
    pub graph: Graph,
    /// De qué medida a cuál, en cada familia.
    pub units: [(usize, usize); FAMILIES.len()],
    pub dates: Dates,
    pub second: bool,
    pub bits: bool,
    pub shift: Shift,
    pub tab: Tab,
    pub open: bool,
    /// Se está eligiendo la medida de la que se pasa.
    pub from: bool,
    pub top: bool,
    /// Algo que no ha salido bien, hasta la siguiente tecla.
    pub note: Option<&'static str>,
    /// Qué operación del historial se está viendo con las flechas.
    back: Option<usize>,
}

/// Las cifras de Estándar y las de Científica, como en la de Windows.
pub(crate) const SHORT: usize = 16;
const LONG: usize = 32;

impl Act {
    /// El menú que sale al pulsarlo con el botón derecho.
    pub fn menu(self) -> Option<Menu> {
        match self {
            Act::Screen | Act::Caret(_) => Some(Menu::Line),
            Act::Graph(graph::Act::Plane) => Some(Menu::Plane),
            Act::Graph(graph::Act::Edit(n) | graph::Act::Show(n) | graph::Act::Remove(n)) => Some(Menu::Curve(n)),
            Act::Recall(n) => Some(Menu::Entry(n)),
            Act::Stored(Stored::Recall, n) => Some(Menu::Stored(n)),
            _ => None,
        }
    }
}

impl Page {
    /// En el orden de la de Windows.
    pub fn all() -> impl Iterator<Item = Page> {
        let first = [Page::Standard, Page::Scientific, Page::Graph, Page::Programmer, Page::Dates];
        first.into_iter().chain((0..FAMILIES.len()).map(Page::Units))
    }

    pub fn title(self, spanish: bool) -> &'static str {
        let (es, en) = match self {
            Page::Standard => ("Estándar", "Standard"),
            Page::Scientific => ("Científica", "Scientific"),
            Page::Graph => ("Gráfica", "Graphing"),
            Page::Programmer => ("Programador", "Programmer"),
            Page::Dates => ("Cálculo de fechas", "Date calculation"),
            Page::Units(n) => FAMILIES[n].name,
        };
        if spanish { es } else { en }
    }

    /// Con qué nombre se recuerda.
    pub fn name(self) -> String {
        self.title(false).to_lowercase()
    }

    pub fn named(name: &str) -> Option<Page> {
        Page::all().find(|p| p.name() == name)
    }
}

impl Calculator {
    pub fn new(spanish: bool, marks: Marks, dates: Dates) -> Calculator {
        let mut whole = Calc::new(LONG);
        whole.set_bits(Bits { base: Base::Dec, width: 64 });
        let mut amount = Calc::new(SHORT);
        amount.press(Key::Value(Num::ONE));
        Calculator {
            page: Page::Standard,
            spanish,
            marks,
            plain: Calc::new(SHORT),
            whole,
            amount,
            graph: Graph::new(),
            units: FAMILIES.each_ref().map(|f| f.first),
            dates,
            second: false,
            bits: false,
            shift: Shift::default(),
            tab: Tab::default(),
            open: false,
            from: false,
            top: false,
            note: None,
            back: None,
        }
    }

    /// Lo escrito en la página que se ve.
    pub fn calc(&self) -> &Calc {
        match self.page {
            Page::Graph => self.graph.calc(),
            Page::Programmer => &self.whole,
            Page::Units(_) => &self.amount,
            _ => &self.plain,
        }
    }

    fn calc_mut(&mut self) -> &mut Calc {
        match self.page {
            Page::Graph => self.graph.calc_mut(),
            Page::Programmer => &mut self.whole,
            Page::Units(_) => &mut self.amount,
            _ => &mut self.plain,
        }
    }

    pub fn format(&self) -> Format {
        self.calc().format(self.marks, self.spanish)
    }

    pub fn marks(&self) -> Marks {
        self.marks
    }

    pub fn say(&self, (es, en): (&'static str, &'static str)) -> &'static str {
        if self.spanish { es } else { en }
    }

    /// Las medidas que se ven y cuáles están elegidas.
    pub fn family(&self) -> Option<(&'static Family, (usize, usize))> {
        if let Page::Units(n) = self.page { Some((&FAMILIES[n], self.units[n])) } else { None }
    }

    fn amount_in(&self, to: usize) -> Option<Num> {
        let (f, (from, _)) = self.family()?;
        f.convert(self.amount.value()?, from, to).ok()
    }

    /// Lo que hay escrito, en otra medida.
    pub fn converted_to(&self, unit: usize) -> Option<String> {
        self.amount_in(unit).map(|n| self.marks.dress(&n.text(units::digits(n), Style::Auto)))
    }

    pub fn converted(&self) -> Option<String> {
        self.converted_to(self.family()?.1.1)
    }

    /// Lo que ponen « y » en Programador.
    pub fn shift_keys(&self) -> [Piece; 2] {
        match self.shift {
            Shift::Arithmetic => [Piece::Op(Op::Shl), Piece::Op(Op::Shr)],
            Shift::Logical => [Piece::Op(Op::Shl), Piece::Op(Op::ShrLogical)],
            Shift::Circular => [Piece::Func(Func::RotateLeft), Piece::Func(Func::RotateRight)],
            Shift::Carry => [Piece::Func(Func::CarryLeft), Piece::Func(Func::CarryRight)],
        }
    }

    /// Cómo se llama una función o una operación.
    pub fn name_of(&self, p: Piece) -> String {
        self.format().line(&[p]).0.trim().trim_end_matches('(').into()
    }

    /// Lo que ha salido, para copiarlo.
    fn result(&self) -> Option<String> {
        match self.page {
            Page::Dates => Some(self.dates.answer(self.marks, self.spanish).0),
            Page::Graph => None,
            Page::Units(_) => {
                let n = self.amount_in(self.family()?.1.1)?;
                Some(Format { digits: units::digits(n), style: Style::Auto, ..self.format() }.plain(n))
            }
            _ => self.calc().value().map(|v| self.format().plain(v)),
        }
    }

    /// Lo escrito en una de las funciones de la gráfica, si hay algo.
    fn function(&self, n: usize) -> Option<String> {
        let calc = &self.graph.curves.get(n)?.calc;
        let text = calc.format(self.marks, self.spanish).line(calc.line().0).0;
        (!text.is_empty()).then_some(text)
    }

    fn text_of(&self, what: What) -> Option<String> {
        let c = self.calc();
        match what {
            What::Result => self.result(),
            What::Line => Some(self.format().line(c.line().0).0),
            What::Entry(n) => c.history.get(n).map(|e| Format { bits: e.bits, ..self.format() }.plain(e.value)),
            What::Stored(n) => c.memory.get(n).map(|v| self.format().plain(*v)),
            What::Curve(n) => self.function(n),
        }
    }

    fn go(&mut self, page: Page) {
        self.dates.settle();
        (self.page, self.open, self.from) = (page, false, false);
        self.graph.pointer = None;
        if let Page::Standard | Page::Scientific = page {
            self.plain.style = Style::Auto;
            self.plain.set_digits(if page == Page::Standard { SHORT } else { LONG });
        }
    }

    fn choose(&mut self, unit: usize) {
        let Page::Units(n) = self.page else { return };
        let (from, to) = self.units[n];
        self.units[n] = match self.from {
            true if unit == to => (to, from),
            true => (unit, to),
            false if unit == from => (to, from),
            false => (from, unit),
        };
        (self.open, self.from) = (false, false);
    }

    fn swap(&mut self) {
        let Page::Units(n) = self.page else { return };
        let (from, to) = self.units[n];
        if let Some(v) = self.amount_in(to) {
            self.amount.press(Key::Clear);
            self.amount.press(Key::Value(v));
        }
        self.units[n] = (to, from);
    }

    fn stored(&mut self, what: Stored, n: usize) {
        let c = self.calc_mut();
        match what {
            Stored::Add | Stored::Sub => c.add_to(n, what == Stored::Sub),
            Stored::Clear if n < c.memory.len() => drop(c.memory.remove(n)),
            Stored::Recall if n < c.memory.len() => c.press(Key::Value(c.memory[n])),
            _ => {}
        }
        if what == Stored::Recall {
            self.open = false;
        }
    }

    pub fn act(&mut self, act: Act) -> Option<Ask> {
        self.note = None;
        let back = self.back.take();
        match act {
            Act::Key(k) if self.page == Page::Dates => match k {
                Key::Back => self.dates.back(),
                Key::Equals => self.dates.settle(),
                _ => {}
            },
            Act::Key(Key::Equals) if self.page == Page::Graph => self.graph.act(graph::Act::Next),
            Act::Key(Key::Back) if self.page == Page::Graph && self.calc().line().0.is_empty() => {
                self.graph.act(graph::Act::Previous);
                self.calc_mut().press(Key::End);
            }
            Act::Key(k) => {
                self.calc_mut().press(k);
                self.written();
            }
            Act::Screen => {}
            Act::Caret(at) => self.calc_mut().put_caret(at),
            Act::Page(p) => self.go(p),
            Act::Menu(m) => return Some(Ask::Menu(m)),
            Act::Second => self.second = !self.second,
            Act::Angle(a) if self.page == Page::Graph => self.graph.set_angle(a),
            Act::Angle(a) => self.plain.angle = a,
            Act::Style => {
                self.plain.style = if self.plain.style == Style::Auto { Style::Always } else { Style::Auto };
            }
            Act::Base(base) => self.set_bits(|b| b.base = base),
            Act::Width(width) => self.set_bits(|b| b.width = width),
            Act::Bits(on) => self.bits = on,
            Act::Bit(n) => self.whole.toggle(n),
            Act::Shift(s) => self.shift = s,
            Act::Tab(t) => (self.tab, self.open) = (t, true),
            Act::Open(on) => (self.open, self.from) = (on, self.from && on),
            Act::Older => {
                let n = back.map_or(0, |b| b + 1);
                let more = n < self.calc().history.len();
                self.back = if more { Some(n) } else { back };
                if more {
                    self.calc_mut().recall(n);
                }
            }
            Act::Newer => {
                self.back = back.map(|b| b.saturating_sub(1));
                if let Some(n) = self.back {
                    self.calc_mut().recall(n);
                }
            }
            Act::Recall(n) => {
                self.calc_mut().recall(n);
                self.open = false;
            }
            Act::Forget(n) => {
                let all = &mut self.calc_mut().history;
                if n < all.len() {
                    all.remove(n);
                }
            }
            Act::Wipe(Tab::History) => self.calc_mut().history.clear(),
            Act::Wipe(Tab::Memory) => self.calc_mut().memory.clear(),
            Act::Store => self.calc_mut().store(),
            Act::Stored(what, n) => self.stored(what, n),
            Act::Choose(from) => {
                let again = self.open && self.from == from;
                (self.open, self.from) = (!again, from && !again);
            }
            Act::Unit(n) => self.choose(n),
            Act::Swap => self.swap(),
            Act::Dates(a) => self.dates.act(a),
            Act::Graph(a) => self.graph.act(a),
            Act::Copy(what) => return self.text_of(what).map(Ask::Copy),
            Act::Paste => return Some(Ask::Paste),
            Act::Random => {
                let n = random(self.calc().digits);
                self.calc_mut().press(Key::Value(n));
            }
            Act::Top(on) => {
                self.top = on;
                return Some(Ask::Top(on));
            }
        }
        None
    }

    /// Tras escribir algo.
    fn written(&mut self) {
        if self.page == Page::Graph {
            self.graph.tidy();
        }
    }

    fn set_bits(&mut self, change: impl Fn(&mut Bits)) {
        if let Some(mut b) = self.whole.bits() {
            change(&mut b);
            self.whole.set_bits(b);
        }
    }

    /// Un carácter del teclado. Falso si no sirve para nada.
    pub fn typed(&mut self, c: char) -> bool {
        (self.note, self.back) = (None, None);
        if self.page == Page::Dates {
            return self.dates.typed(c);
        }
        if self.page == Page::Graph {
            // El «y =» de delante ya está puesto.
            let empty = self.calc().line().0.is_empty();
            match c {
                'y' | 'Y' | '=' if empty => return true,
                '=' => {
                    self.graph.act(graph::Act::Next);
                    return true;
                }
                _ => {}
            }
        }
        let ok = self.calc_mut().typed(c);
        self.written();
        ok
    }

    pub fn paste(&mut self, text: &str) {
        let marks = self.marks;
        let (ok, wrong) = match self.page {
            Page::Dates => {
                (self.dates.paste(text), ("Lo que has copiado no es una fecha", "What you copied isn't a date"))
            }
            Page::Graph => {
                let ok = self.calc_mut().paste(unnamed(text), marks);
                (ok, ("Lo que has copiado no es una función", "What you copied isn't a function"))
            }
            _ => {
                let ok = self.calc_mut().paste(text, marks);
                (ok, ("Lo que has copiado no es una operación", "What you copied isn't a calculation"))
            }
        };
        self.written();
        self.note = (!ok).then(|| self.say(wrong));
    }

    /// Lo que hace una tecla, por su número en Windows, si no es de las que escriben.
    pub fn key(&self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Act> {
        const DELETE: u16 = 0x2E;
        const INSERT: u16 = 0x2D;
        const F1: u16 = 0x70;
        let f = vk.wrapping_sub(F1 - 1);
        let remembers = matches!(self.page, Page::Standard | Page::Scientific | Page::Programmer);
        if alt {
            // Ctrl+Alt es AltGr, que escribe.
            return match vk {
                _ if ctrl => None,
                0x31..=0x35 => Page::all().nth(usize::from(vk - 0x31)).map(Act::Page),
                0x26 => Some(Act::Top(true)),
                0x28 => Some(Act::Top(false)),
                _ => None,
            };
        }
        if ctrl
            && self.page == Page::Graph
            && let Some(act) = graph_key(vk)
        {
            return Some(Act::Graph(act));
        }
        if ctrl {
            let letter = char::from_u32(vk.into())?;
            return Some(match letter {
                'C' if self.page == Page::Graph => Act::Copy(What::Curve(self.graph.at)),
                'C' => Act::Copy(What::Result),
                'V' => Act::Paste,
                _ if vk == INSERT => return self.key(b'C'.into(), true, false, false),
                'H' | 'M' | 'P' | 'Q' | 'R' | 'L' | 'D' if !remembers => return None,
                'H' if self.open && self.tab == Tab::History => Act::Open(false),
                'H' => Act::Tab(Tab::History),
                'D' if shift => Act::Wipe(Tab::History),
                'M' => Act::Store,
                'P' => Act::Stored(Stored::Add, 0),
                'Q' => Act::Stored(Stored::Sub, 0),
                'R' => Act::Stored(Stored::Recall, 0),
                'L' => Act::Wipe(Tab::Memory),
                _ => return None,
            });
        }
        if shift && vk == INSERT {
            return Some(Act::Paste);
        }
        if vk == 0x1B && self.open {
            return Some(Act::Open(false));
        }
        if self.page == Page::Dates {
            return self.dates_key(vk, shift);
        }
        let key = match (vk, self.page) {
            (0x08, _) => Key::Back,
            (0x0D, _) => Key::Equals,
            (0x1B, _) => Key::Clear,
            (0x23, _) => Key::End,
            (0x24, _) => Key::Home,
            (0x25, _) => Key::Left,
            (0x27, _) => Key::Right,
            (0x09, Page::Graph) if !shift => Key::Equals,
            (0x09 | 0x26, Page::Graph) => return Some(Act::Graph(graph::Act::Previous)),
            (0x28, Page::Graph) => Key::Equals,
            (0x26, _) if remembers => return Some(Act::Older),
            (0x28, _) if remembers => return Some(Act::Newer),
            (DELETE, _) => Key::Delete,
            _ if f == 9 => Key::Sign,
            (_, Page::Scientific | Page::Graph) => {
                return match f {
                    3 => Some(Act::Angle(Angle::Degrees)),
                    4 => Some(Act::Angle(Angle::Radians)),
                    5 => Some(Act::Angle(Angle::Gradians)),
                    _ => None,
                };
            }
            (_, Page::Programmer) => {
                return match f {
                    2 => Some(Act::Width(32)),
                    3 => Some(Act::Width(16)),
                    4 => Some(Act::Width(8)),
                    5..=8 => Some(Act::Base(Base::ALL[usize::from(f - 5)])),
                    12 => Some(Act::Width(64)),
                    _ => None,
                };
            }
            _ => return None,
        };
        Some(Act::Key(key))
    }

    fn dates_key(&self, vk: u16, shift: bool) -> Option<Act> {
        let field = self.dates.field;
        let date = matches!(field, Field::From | Field::To);
        let week = if date { 7 } else { -1 };
        Some(Act::Dates(match vk {
            0x08 => return Some(Act::Key(Key::Back)),
            0x0D => return Some(Act::Key(Key::Equals)),
            0x09 => almanac::Act::Next(shift),
            0x1B | 0x24 => almanac::Act::Today,
            0x21 => almanac::Act::Leap(-1),
            0x22 => almanac::Act::Leap(1),
            0x25 if date => almanac::Act::Step(field, -1),
            0x27 if date => almanac::Act::Step(field, 1),
            0x26 => almanac::Act::Step(field, -week),
            0x28 => almanac::Act::Step(field, week),
            _ => return None,
        }))
    }

    pub fn menu(&self, menu: Menu) -> Vec<Item<Act>> {
        let item = |t: (&'static str, &'static str), act| Item::new("", self.say(t), act);
        let copy = |t, what| item(t, Act::Copy(what)).only_if(self.text_of(what).is_some_and(|t| !t.is_empty()));
        match menu {
            Menu::Pages => {
                let page = |(n, p): (usize, Page)| {
                    let keys = if n < 5 { format!("Alt+{}", n + 1) } else { String::new() };
                    Item::switch("", p.title(self.spanish), p == self.page, Act::Page(p)).keys(keys)
                };
                let mut all = vec![Item::title(self.say(("Calculadora", "Calculator")))];
                all.extend(Page::all().enumerate().map(page));
                all.insert(6, Item::title(self.say(("Conversor", "Converter"))));
                all.insert(6, Item::line());
                all
            }
            Menu::Trig => {
                let trig = |of: &[Trig], inverse, hyperbolic| -> Vec<Item<Act>> {
                    let one = |of: &Trig| {
                        let f = Func::Trig { of: *of, inverse, hyperbolic };
                        Item::new("", self.name_of(Piece::Func(f)), Act::Key(Key::Func(f)))
                    };
                    of.iter().map(one).collect()
                };
                const ALL: [Trig; 6] = [Trig::Sin, Trig::Cos, Trig::Tan, Trig::Sec, Trig::Csc, Trig::Cot];
                let more = |t, items| Item::more("", self.say(t), items);
                let mut all = trig(&ALL[3..], false, false);
                all.extend([
                    Item::line(),
                    more(("Inversas", "Inverse"), trig(&ALL, true, false)),
                    more(("Hiperbólicas", "Hyperbolic"), trig(&ALL, false, true)),
                    more(("Hiperbólicas inversas", "Inverse hyperbolic"), trig(&ALL, true, true)),
                ]);
                all
            }
            Menu::More => {
                let func = |t, f| {
                    let name = self.name_of(Piece::Func(f));
                    item(t, Act::Key(Key::Func(f))).keys(name)
                };
                let rounds = [
                    func(("Redondear hacia abajo", "Round down"), Func::Floor),
                    func(("Redondear hacia arriba", "Round up"), Func::Ceil),
                    Item::line(),
                ];
                if self.page == Page::Graph {
                    let key = |t, name: &str, key| item(t, Act::Key(key)).keys(name);
                    return rounds
                        .into_iter()
                        .chain([
                            key(("Factorial", "Factorial"), "n!", Key::Post(Post::Factorial)),
                            key(("Resto de dividir", "Remainder"), "mod", Key::Op(Op::Mod)),
                            func(("Dos elevado a", "Two to the power of"), Func::Two),
                            key(("Logaritmo en otra base", "Logarithm in another base"), "logᵧx", Key::Op(Op::Log)),
                        ])
                        .collect();
                }
                let more = [
                    func(("A grados, minutos y segundos", "To degrees, minutes, seconds"), Func::ToDms),
                    func(("De grados, minutos y segundos", "From degrees, minutes, seconds"), Func::FromDms),
                    Item::line(),
                    item(("Número al azar", "Random number"), Act::Random),
                ];
                rounds.into_iter().chain(more).collect()
            }
            Menu::Bitwise => {
                let op = |op| Item::new("", self.name_of(Piece::Op(op)), Act::Key(Key::Op(op)));
                let shift = |t, s| Item::switch("", self.say(t), self.shift == s, Act::Shift(s));
                vec![
                    op(Op::Nand),
                    op(Op::Nor),
                    Item::line(),
                    Item::title(self.say(("Mover los bits", "Shift the bits"))),
                    shift(("Aritmético", "Arithmetic"), Shift::Arithmetic),
                    shift(("Lógico", "Logical"), Shift::Logical),
                    shift(("En círculo", "Rotate"), Shift::Circular),
                    shift(("En círculo, con acarreo", "Rotate through carry"), Shift::Carry),
                ]
            }
            Menu::Line if self.page == Page::Graph => self.menu(Menu::Curve(self.graph.at)),
            Menu::Line => vec![
                copy(("Copiar el resultado", "Copy the result"), What::Result).keys("Ctrl+C"),
                copy(("Copiar la operación", "Copy the calculation"), What::Line)
                    .only_if(!matches!(self.page, Page::Dates) && !self.calc().line().0.is_empty()),
                item(("Pegar", "Paste"), Act::Paste).keys("Ctrl+V"),
            ],
            Menu::Plane => vec![
                item(("Acercar", "Zoom in"), Act::Graph(graph::Act::Nearer)).keys("Ctrl +"),
                item(("Alejar", "Zoom out"), Act::Graph(graph::Act::Farther)).keys("Ctrl −"),
                item(("Ajustar a las curvas", "Fit the curves"), Act::Graph(graph::Act::Fit)),
                item(("Volver al principio", "Back to the start"), Act::Graph(graph::Act::Home)).keys("Ctrl 0"),
            ],
            Menu::Curve(n) => {
                let there = self.function(n).is_some();
                let on = self.graph.curves.get(n).is_some_and(|c| c.on);
                let show = Item::switch("", self.say(("Dibujarla", "Draw it")), on, Act::Graph(graph::Act::Show(n)));
                let mut all = vec![copy(("Copiar", "Copy"), What::Curve(n))];
                if n == self.graph.at {
                    all[0].keys = "Ctrl+C".into();
                    all.push(item(("Pegar", "Paste"), Act::Paste).keys("Ctrl+V"));
                }
                all.push(show.only_if(there));
                all.push(item(("Quitar", "Remove"), Act::Graph(graph::Act::Remove(n))).only_if(there));
                all
            }
            Menu::Entry(n) => vec![
                copy(("Copiar el resultado", "Copy the result"), What::Entry(n)),
                item(("Borrar", "Delete"), Act::Forget(n)),
            ],
            Menu::Stored(n) => vec![
                copy(("Copiar", "Copy"), What::Stored(n)),
                item(("Sumarle lo que se ve", "Add what is shown"), Act::Stored(Stored::Add, n)).keys("M+"),
                item(("Restarle lo que se ve", "Subtract what is shown"), Act::Stored(Stored::Sub, n)).keys("M−"),
                item(("Borrar", "Delete"), Act::Stored(Stored::Clear, n)).keys("MC"),
            ],
        }
    }

    pub fn keep(&self) -> Kept {
        let bits = self.whole.bits().unwrap_or(Bits { base: Base::Dec, width: 64 });
        let units = FAMILIES.iter().zip(self.units).map(|(f, (a, b))| {
            let name = |n: usize| f.units[n].name.1.to_lowercase();
            (f.name.1.to_lowercase(), (name(a), name(b)))
        });
        Kept {
            page: self.page.name(),
            tab: self.tab,
            angle: self.plain.angle,
            graph: Some(self.graph.angle),
            base: bits.base,
            width: bits.width,
            shift: self.shift,
            units: units.collect(),
        }
    }

    pub fn restore(&mut self, kept: &Kept) {
        (self.tab, self.shift, self.plain.angle) = (kept.tab, kept.shift, kept.angle);
        self.graph.set_angle(kept.graph.unwrap_or(self.graph.angle));
        let width = if [8, 16, 32, 64].contains(&kept.width) { kept.width } else { 64 };
        self.whole.set_bits(Bits { base: kept.base, width });
        for (f, units) in FAMILIES.iter().zip(&mut self.units) {
            let named = |name: &str| f.units.iter().position(|u| u.name.1.to_lowercase() == name);
            if let Some((a, b)) = kept.units.get(&f.name.1.to_lowercase())
                && let (Some(a), Some(b)) = (named(a), named(b))
            {
                *units = (a, b);
            }
        }
        self.go(Page::named(&kept.page).unwrap_or_default());
    }
}

/// Con Ctrl, lo que mueve la gráfica.
fn graph_key(vk: u16) -> Option<graph::Act> {
    Some(match vk {
        0xBB | 0x6B => graph::Act::Nearer,
        0xBD | 0x6D => graph::Act::Farther,
        0x30 | 0x60 => graph::Act::Home,
        0x25 => graph::Act::Move(-1, 0),
        0x26 => graph::Act::Move(0, 1),
        0x27 => graph::Act::Move(1, 0),
        0x28 => graph::Act::Move(0, -1),
        _ => return None,
    })
}

/// Una función sin el «y =» o el «f(x) =» de delante.
fn unnamed(text: &str) -> &str {
    let Some((name, function)) = text.split_once('=') else { return text };
    let name: String = name.to_lowercase().split_whitespace().collect();
    let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    let named = name.strip_suffix("(x)").is_some_and(|f| f.chars().count() == 1 && letter(f.chars().next()));
    if name == "y" || named { function } else { text }
}

/// Un número entre 0 y 1. Las claves con las que Rust desordena sus tablas se las pide a Windows, y
/// cada vez son otras.
fn random(digits: usize) -> Num {
    let part = || RandomState::new().build_hasher().finish();
    let n = (u128::from(part()) << 64 | u128::from(part())) % 10u128.pow(digits as u32);
    Num::parse(&format!("0.{n:0digits$}")).unwrap_or(Num::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::almanac::Order;
    use crate::dates::Date;
    use crate::menu::Does;

    const ES: Marks = Marks { point: ',', group: Some('.') };

    fn new() -> Calculator {
        Calculator::new(true, ES, Dates::new(Date::new(2026, 12, 27).unwrap(), Order::DayMonthYear))
    }

    fn typed(c: &mut Calculator, text: &str) {
        for ch in text.chars() {
            assert!(c.typed(ch), "«{ch}» de «{text}»");
        }
    }

    /// Lo escrito y lo que vale.
    fn shown(c: &Calculator) -> (String, String) {
        let f = c.format();
        (f.line(c.calc().line().0).0, c.calc().value().map(|v| f.number(v)).unwrap_or_default())
    }

    #[test]
    fn las_paginas() {
        let all: Vec<Page> = Page::all().collect();
        assert_eq!(all.len(), 17);
        for (n, p) in all.iter().enumerate() {
            assert_eq!(Page::named(&p.name()), Some(*p));
            assert!(all[..n].iter().all(|q| q.name() != p.name()));
        }
        assert_eq!(Page::named("otra"), None);
        assert_eq!((all[2].title(true), all[2].title(false)), ("Gráfica", "Graphing"));
        assert_eq!((all[4].title(true), all[4].title(false)), ("Cálculo de fechas", "Date calculation"));
        assert_eq!((all[5].title(true), all[5].title(false)), ("Volumen", "Volume"));
    }

    #[test]
    fn cada_pagina_conserva_lo_suyo() {
        let mut c = new();
        typed(&mut c, "12+3");
        c.act(Act::Page(Page::Scientific));
        typed(&mut c, "*2");
        assert_eq!(shown(&c), ("12 + 3 × 2".into(), "18".into()));
        c.act(Act::Page(Page::Programmer));
        assert_eq!(shown(&c), ("".into(), "".into()));
        typed(&mut c, "7");
        // El conversor empieza por uno, y lo que se escriba va en su lugar.
        c.act(Act::Page(Page::Units(1)));
        assert_eq!(shown(&c), ("1".into(), "1".into()));
        typed(&mut c, "25");
        c.act(Act::Page(Page::Units(2)));
        assert_eq!(shown(&c).0, "25");
        c.act(Act::Page(Page::Standard));
        assert_eq!(shown(&c).0, "12 + 3 × 2");
        c.act(Act::Page(Page::Programmer));
        assert_eq!(shown(&c).0, "7");
        // En Científica caben 32 cifras, y en Estándar se enseñan 16.
        c.act(Act::Page(Page::Scientific));
        c.act(Act::Key(Key::Clear));
        typed(&mut c, "1/3=");
        assert_eq!(shown(&c).1.len(), 34);
        c.act(Act::Style);
        assert!(shown(&c).1.contains('e'));
        c.act(Act::Page(Page::Standard));
        assert_eq!(shown(&c).1, "0,3333333333333333");
    }

    #[test]
    fn el_conversor_cambia_de_medida_y_se_le_da_la_vuelta() {
        let mut c = new();
        c.act(Act::Page(Page::Units(1)));
        let named = |c: &Calculator| {
            let (f, (a, b)) = c.family().unwrap();
            (f.units[a].name.0, f.units[b].name.0)
        };
        let first = named(&c);
        c.act(Act::Swap);
        assert_eq!(named(&c), (first.1, first.0));
        c.act(Act::Swap);
        assert_eq!((named(&c), shown(&c).1.as_str()), (first, "1"));
        // Al elegir la de arriba, lo escrito se queda como está.
        typed(&mut c, "2,54");
        c.act(Act::Choose(true));
        assert!(c.open && c.from);
        let at = |c: &Calculator, name: &str| c.family().unwrap().0.units.iter().position(|u| u.name.0 == name);
        c.act(Act::Unit(at(&c, "Centímetros").unwrap()));
        assert!(!c.open && !c.from);
        c.act(Act::Choose(false));
        c.act(Act::Unit(at(&c, "Pulgadas").unwrap()));
        assert_eq!((named(&c), shown(&c).0.as_str()), (("Centímetros", "Pulgadas"), "2,54"));
        assert_eq!(c.converted(), Some("1".into()));
        // Volver a pulsar el mismo botón cierra la lista.
        c.act(Act::Choose(true));
        c.act(Act::Choose(true));
        assert!(!c.open && !c.from);
        // Con la misma medida a los dos lados se cambian una por otra.
        c.act(Act::Choose(false));
        c.act(Act::Unit(at(&c, "Centímetros").unwrap()));
        assert_eq!(named(&c), ("Pulgadas", "Centímetros"));
        // Dada la vuelta, dice lo mismo al revés, y escribir empieza de nuevo.
        c.act(Act::Swap);
        assert_eq!((shown(&c).1.as_str(), c.converted().as_deref()), ("6,4516", Some("2,54")));
        typed(&mut c, "3*2");
        assert_eq!(shown(&c).0, "3 × 2");
        // Cada familia recuerda las suyas.
        c.act(Act::Page(Page::Units(2)));
        c.act(Act::Page(Page::Units(1)));
        assert_eq!(named(&c), ("Centímetros", "Pulgadas"));
    }

    #[test]
    fn el_historial_y_la_memoria() {
        let mut c = new();
        for text in ["1+1=", "2+2=", "3+3="] {
            typed(&mut c, text);
        }
        // Con las flechas se va hacia atrás, como en una consola.
        for (act, line) in [
            (Act::Older, "3 + 3"),
            (Act::Older, "2 + 2"),
            (Act::Older, "1 + 1"),
            (Act::Older, "1 + 1"),
            (Act::Newer, "2 + 2"),
        ] {
            c.act(act);
            assert_eq!(shown(&c).0, line, "{act:?}");
        }
        typed(&mut c, "+1");
        c.act(Act::Older);
        assert_eq!(shown(&c).0, "3 + 3");
        c.act(Act::Tab(Tab::History));
        assert!(c.open);
        c.act(Act::Recall(2));
        assert_eq!((shown(&c), c.open), (("1 + 1".into(), "2".into()), false));
        c.act(Act::Forget(0));
        assert_eq!(c.calc().history.len(), 2);
        c.act(Act::Wipe(Tab::History));
        assert!(c.calc().history.is_empty());

        c.act(Act::Store);
        c.act(Act::Stored(Stored::Add, 0));
        typed(&mut c, "5");
        c.act(Act::Store);
        c.act(Act::Stored(Stored::Sub, 1));
        let memory = |c: &Calculator| c.calc().memory.iter().map(|n| c.format().number(*n)).collect::<Vec<_>>();
        assert_eq!(memory(&c), ["5", "−1"]);
        c.act(Act::Stored(Stored::Recall, 1));
        assert_eq!(shown(&c).1, "−1");
        c.act(Act::Stored(Stored::Clear, 0));
        assert_eq!(memory(&c), ["−1"]);
        c.act(Act::Wipe(Tab::Memory));
        assert!(memory(&c).is_empty());
        // Sin nada en la memoria no pasa nada.
        c.act(Act::Stored(Stored::Recall, 0));
        c.act(Act::Stored(Stored::Clear, 0));
        assert_eq!(shown(&c).1, "−1");
    }

    #[test]
    fn se_copia_y_se_pega() {
        let mut c = new();
        typed(&mut c, "1234,5*2=");
        assert_eq!(c.act(Act::Copy(What::Result)), Some(Ask::Copy("2469".into())));
        assert_eq!(c.act(Act::Copy(What::Line)), Some(Ask::Copy("1.234,5 × 2".into())));
        assert_eq!(c.act(Act::Copy(What::Entry(0))), Some(Ask::Copy("2469".into())));
        assert_eq!(c.act(Act::Paste), Some(Ask::Paste));
        c.paste("no es una cuenta");
        assert!(c.note.is_some());
        assert_eq!(shown(&c).1, "2.469");
        c.paste("(2 + 3) * 4");
        assert_eq!((shown(&c).1.as_str(), c.note), ("20", None));
        // El aviso dura hasta la siguiente tecla.
        c.paste("no");
        typed(&mut c, "+");
        assert!(c.note.is_none());
        c.act(Act::Page(Page::Units(3)));
        assert_eq!(c.act(Act::Copy(What::Result)), Some(Ask::Copy(c.converted().unwrap().replace('−', "-"))));
        c.act(Act::Page(Page::Dates));
        c.paste("1/1/2000");
        let days = c.act(Act::Copy(What::Result));
        assert_eq!(days, Some(Ask::Copy("26 años, 11 meses, 3 semanas y 5 días".into())));
        // Un error no se copia.
        c.act(Act::Page(Page::Standard));
        c.act(Act::Key(Key::Clear));
        typed(&mut c, "1/0=");
        assert_eq!(c.act(Act::Copy(What::Result)), None);
    }

    #[test]
    fn las_teclas_de_siempre() {
        let (none, ctrl, shift, alt) = (0, 1, 2, 4);
        let mut c = new();
        let press = |c: &mut Calculator, vk: u16, mods: u8| {
            let act = c.key(vk, mods & 1 != 0, mods & 2 != 0, mods & 4 != 0);
            act.map(|a| c.act(a))
        };
        typed(&mut c, "12+34");
        for (vk, line) in [(0x08, "12 + 3"), (0x25, "12 + 3"), (0x2E, "12 +"), (0x24, "12 +"), (0x2E, "2 +")] {
            assert!(press(&mut c, vk, none).is_some());
            assert_eq!(shown(&c).0.trim_end(), line, "{vk:x}");
        }
        press(&mut c, 0x1B, none);
        assert_eq!(shown(&c).0, "");
        typed(&mut c, "9");
        press(&mut c, 0x78, none);
        press(&mut c, 0x0D, none);
        assert_eq!(shown(&c).1, "−9");
        // La memoria y el historial.
        press(&mut c, u16::from(b'M'), ctrl);
        press(&mut c, u16::from(b'P'), ctrl);
        press(&mut c, u16::from(b'Q'), ctrl);
        assert_eq!(c.calc().memory.len(), 1);
        press(&mut c, u16::from(b'R'), ctrl);
        press(&mut c, u16::from(b'L'), ctrl);
        assert!(c.calc().memory.is_empty());
        press(&mut c, u16::from(b'H'), ctrl);
        assert!(c.open && c.tab == Tab::History);
        // Con el historial encima de las teclas, Esc lo quita antes que nada.
        press(&mut c, 0x1B, none);
        assert!(!c.open && shown(&c).1 == "−9");
        typed(&mut c, "+1=");
        press(&mut c, 0x26, none);
        assert_eq!(shown(&c).1, "−8");
        press(&mut c, u16::from(b'D'), ctrl | shift);
        assert!(c.calc().history.is_empty());
        assert_eq!(press(&mut c, u16::from(b'V'), ctrl), Some(Some(Ask::Paste)));
        assert!(matches!(press(&mut c, u16::from(b'C'), ctrl), Some(Some(Ask::Copy(_)))));
        // Siempre encima.
        assert_eq!(press(&mut c, 0x26, alt), Some(Some(Ask::Top(true))));
        assert_eq!(press(&mut c, 0x28, alt), Some(Some(Ask::Top(false))));
        // Las páginas. Con AltGr se escribe: AltGr+2 es @.
        for (n, page) in Page::all().take(5).enumerate() {
            press(&mut c, u16::from(b'1') + n as u16, alt);
            assert_eq!(c.page, page);
            assert_eq!(press(&mut c, u16::from(b'2'), alt | ctrl), None);
        }
        c.act(Act::Page(Page::Scientific));
        press(&mut c, 0x73, none);
        assert_eq!(c.calc().angle, Angle::Radians);
        c.act(Act::Page(Page::Programmer));
        typed(&mut c, "10");
        press(&mut c, 0x74, none);
        press(&mut c, 0x73, none);
        assert_eq!((shown(&c).1.as_str(), c.calc().bits()), ("A", Some(Bits { base: Base::Hex, width: 8 })));
        // En las fechas, las flechas mueven el día.
        c.act(Act::Page(Page::Dates));
        for (vk, mods, day) in [(0x27, none, 28), (0x28, none, 4), (0x26, none, 28), (0x25, none, 27)] {
            press(&mut c, vk, mods);
            assert_eq!(c.dates.from.day, day);
        }
        press(&mut c, 0x09, none);
        typed(&mut c, "1/2/2030");
        press(&mut c, 0x08, none);
        press(&mut c, 0x09, shift);
        assert_eq!((c.dates.to.year, c.dates.field), (203, Field::From));
        press(&mut c, 0x22, none);
        assert_eq!(c.dates.from, Date::new(2027, 1, 27).unwrap());
    }

    #[test]
    fn los_menus_hacen_lo_que_dicen() {
        fn acts(items: Vec<Item<Act>>) -> Vec<(String, Act)> {
            let mut out = vec![];
            for i in items {
                match i.does {
                    Does::Act(a) | Does::Switch(_, a) => out.push((i.text, a)),
                    Does::More(v) => out.extend(acts(v)),
                    _ => {}
                }
            }
            out
        }
        let mut c = new();
        assert_eq!(acts(c.menu(Menu::Pages)).len(), 17);
        c.act(Act::Page(Page::Scientific));
        typed(&mut c, "1+1=");
        c.act(Act::Store);
        let trig = acts(c.menu(Menu::Trig));
        assert_eq!(trig.len(), 24 - 3);
        for name in ["sec", "cot⁻¹", "senh", "tanh⁻¹"] {
            assert!(trig.iter().any(|(text, _)| text == name), "{name}: {trig:?}");
        }
        let many = [Menu::Trig, Menu::More, Menu::Line, Menu::Entry(0), Menu::Stored(0)];
        for menu in many {
            for (text, act) in acts(c.menu(menu)) {
                let mut after = c.clone();
                let ask = after.act(act);
                let same = after.calc().line() == c.calc().line()
                    && after.calc().memory == c.calc().memory
                    && after.calc().history == c.calc().history;
                assert!(ask.is_some() || !same, "«{text}» no hace nada");
            }
        }
        // Al azar: entre 0 y 1, y cada vez otro.
        let random = |c: &mut Calculator| {
            c.act(Act::Random);
            c.calc().value().unwrap()
        };
        let (a, b) = (random(&mut c), random(&mut c));
        assert!(a != b && !a.is_negative() && a < Num::ONE);
        assert!(shown(&c).1.len() > 20);

        c.act(Act::Page(Page::Programmer));
        let shift = |c: &Calculator| c.shift_keys().map(|k| c.format().line(&[k]).0);
        assert_eq!(shift(&c).map(|t| t.trim().to_string()), ["<<", ">>"]);
        for (text, act) in acts(c.menu(Menu::Bitwise)) {
            let before = (c.shift, c.calc().line().0.to_vec());
            c.act(act);
            assert!(before != (c.shift, c.calc().line().0.to_vec()) || text == "Aritmético", "{text}");
        }
        assert_ne!(shift(&c), ["<<", ">>"]);
    }

    /// Las funciones que hay escritas, y en cuál se está.
    fn functions(c: &Calculator) -> (Vec<String>, usize) {
        let line = |f: &graph::Curve| f.calc.format(ES, true).line(f.calc.line().0).0;
        (c.graph.curves.iter().map(line).collect(), c.graph.at)
    }

    fn graphing(texts: &[&str]) -> Calculator {
        let mut c = new();
        c.act(Act::Page(Page::Graph));
        c.graph.place(crate::ui::RectF::new(0.0, 0.0, 400.0, 240.0), 3);
        for text in texts {
            typed(&mut c, text);
            typed(&mut c, "=");
        }
        c
    }

    #[test]
    fn en_la_grafica_se_escriben_funciones() {
        let mut c = graphing(&[]);
        assert_eq!(c.graph.angle, Angle::Radians);
        // Con «y =» delante o sin él, y cada una con lo suyo.
        typed(&mut c, "y=x^2=");
        assert_eq!(functions(&c), (vec!["x^2".into(), "".into()], 1));
        typed(&mut c, "sen(x)");
        c.act(Act::Key(Key::Equals));
        assert_eq!(functions(&c), (vec!["x^2".into(), "sen(x)".into(), "".into()], 2));
        assert_eq!(c.graph.drawn().len(), 2);
        // Borrar en una vacía vuelve a la de antes, al final.
        c.act(Act::Key(Key::Back));
        assert_eq!(functions(&c).1, 1);
        c.act(Act::Key(Key::Back));
        typed(&mut c, "+1");
        assert_eq!(functions(&c).0[1], "sen(x + 1");
        assert_eq!(c.graph.drawn().len(), 2);
        // Quitar una, y dejar de dibujar otra.
        c.act(Act::Graph(graph::Act::Show(1)));
        assert_eq!(c.graph.drawn().len(), 1);
        c.act(Act::Graph(graph::Act::Remove(0)));
        assert_eq!(functions(&c), (vec!["sen(x + 1".into(), "".into()], 0));
        // Lo de las demás páginas no se ha enterado.
        c.act(Act::Page(Page::Scientific));
        assert_eq!(shown(&c), ("".into(), "".into()));
        assert!(c.calc().history.is_empty());
        // El ángulo es el suyo.
        c.act(Act::Page(Page::Graph));
        c.act(Act::Angle(Angle::Degrees));
        assert!((c.graph.angle, c.calc().angle) == (Angle::Degrees, Angle::Degrees));
        c.act(Act::Page(Page::Scientific));
        c.act(Act::Angle(Angle::Gradians));
        assert_eq!(c.graph.angle, Angle::Degrees);
    }

    #[test]
    fn en_la_grafica_se_copia_y_se_pega_una_funcion() {
        let mut c = graphing(&["x^2+1"]);
        assert_eq!(c.act(Act::Copy(What::Curve(0))), Some(Ask::Copy("x^2 + 1".into())));
        assert_eq!(c.act(Act::Copy(What::Curve(1))), None, "no hay nada escrito");
        assert_eq!(c.act(Act::Copy(What::Curve(7))), None);
        for (text, want) in [
            ("sen(x)/2", "sen(x) ÷ 2"),
            ("y = 2x", "2·x"),
            ("Y=x", "x"),
            ("f(x) = x²", "x²"),
            ("g(x)=cos(x)", "cos(x)"),
        ] {
            c.act(Act::Key(Key::Clear));
            c.paste(text);
            assert_eq!((functions(&c).0[1].as_str(), c.note), (want, None), "{text}");
        }
        c.act(Act::Key(Key::Clear));
        c.paste("esto no es una función");
        assert_eq!(c.note, Some("Lo que has copiado no es una función"));
    }

    #[test]
    fn las_teclas_de_la_grafica() {
        let mut c = graphing(&["x", "x^2", "x^3"]);
        let press = |c: &mut Calculator, vk: u16, ctrl: bool, shift: bool| {
            let act = c.key(vk, ctrl, shift, false);
            act.and_then(|a| c.act(a))
        };
        for (vk, shift, at) in
            [(0x26, false, 2), (0x26, false, 1), (0x28, false, 2), (0x09, true, 1), (0x09, false, 2), (0x0D, false, 3)]
        {
            press(&mut c, vk, false, shift);
            assert_eq!(c.graph.at, at, "{vk:x}");
        }
        // Acercar, alejar y volver al principio, con las teclas de arriba y con las del bloque de números.
        for (vk, nearer) in [(0xBB, true), (0x6B, true), (0xBD, false), (0x6D, false)] {
            press(&mut c, vk, true, false);
            assert!(!c.graph.step(0.0, false));
            let wide = c.graph.view.wide;
            assert!(if nearer { wide < 10.0 } else { wide > 10.0 }, "{vk:x}: {wide}");
            press(&mut c, if nearer { 0x30 } else { 0x60 }, true, false);
            c.graph.step(0.0, false);
            assert_eq!(c.graph.view, graph::View::default());
        }
        for (vk, x, y) in [(0x25, -2.0, 0.0), (0x26, -2.0, 1.2), (0x27, 0.0, 1.2), (0x28, 0.0, 0.0)] {
            press(&mut c, vk, true, false);
            c.graph.step(0.0, false);
            assert!((c.graph.view.x - x).abs() < 1e-9 && (c.graph.view.y - y).abs() < 1e-9, "{vk:x}");
        }
        for (vk, angle) in [(0x72, Angle::Degrees), (0x73, Angle::Radians), (0x74, Angle::Gradians)] {
            press(&mut c, vk, false, false);
            assert_eq!(c.graph.angle, angle);
        }
        // Copiar es copiar la función, y no hay ni historial ni memoria.
        press(&mut c, 0x26, false, false);
        assert_eq!(press(&mut c, u16::from(b'C'), true, false), Some(Ask::Copy("x^3".into())));
        assert_eq!(press(&mut c, u16::from(b'V'), true, false), Some(Ask::Paste));
        assert_eq!(c.key(u16::from(b'M'), true, false, false), None);
        // Esc quita antes la lista de encima de las teclas, y luego lo escrito.
        c.act(Act::Open(true));
        press(&mut c, 0x1B, false, false);
        assert!(!c.open && functions(&c).0[2] == "x^3");
        press(&mut c, 0x1B, false, false);
        assert_eq!(functions(&c).0[2], "");
    }

    #[test]
    fn los_menus_de_la_grafica() {
        let mut c = graphing(&["x", "x^2"]);
        for (act, menu) in [
            (Act::Graph(graph::Act::Plane), Some(Menu::Plane)),
            (Act::Graph(graph::Act::Edit(1)), Some(Menu::Curve(1))),
            (Act::Graph(graph::Act::Show(0)), Some(Menu::Curve(0))),
            (Act::Graph(graph::Act::Nearer), None),
        ] {
            assert_eq!(act.menu(), menu, "{act:?}");
        }
        let acts = |items: Vec<Item<Act>>| -> Vec<Act> {
            let act = |i: Item<Act>| match i.does {
                Does::Act(a) | Does::Switch(_, a) => Some(a),
                _ => None,
            };
            items.into_iter().filter_map(act).collect()
        };
        use graph::Act::*;
        assert_eq!(acts(c.menu(Menu::Plane)), [Nearer, Farther, Fit, Home].map(Act::Graph));
        let curve = [Act::Copy(What::Curve(0)), Act::Graph(Show(0)), Act::Graph(Remove(0))];
        assert_eq!(acts(c.menu(Menu::Curve(0))), curve);
        // Donde se escribe también se pega, y el menú de lo escrito es el suyo.
        c.act(Act::Graph(Edit(1)));
        assert!(acts(c.menu(Menu::Curve(1))).contains(&Act::Paste));
        assert_eq!(c.menu(Menu::Line), c.menu(Menu::Curve(1)));
        // En la vacía solo se puede pegar.
        c.act(Act::Graph(Edit(2)));
        assert_eq!(acts(c.menu(Menu::Curve(2))), [Act::Paste]);
        let more = acts(c.menu(Menu::More));
        assert!(!more.contains(&Act::Random));
        for key in [Key::Func(Func::Floor), Key::Post(Post::Factorial), Key::Op(Op::Mod), Key::Op(Op::Log)] {
            assert!(more.contains(&Act::Key(key)), "falta {key:?}");
        }
    }

    #[test]
    fn el_clic_derecho_abre_el_menu_de_lo_que_hay_debajo() {
        for (act, menu) in [
            (Act::Screen, Some(Menu::Line)),
            (Act::Caret(3), Some(Menu::Line)),
            (Act::Recall(2), Some(Menu::Entry(2))),
            (Act::Stored(Stored::Recall, 1), Some(Menu::Stored(1))),
            (Act::Stored(Stored::Add, 1), None),
            (Act::Key(Key::Equals), None),
        ] {
            assert_eq!(act.menu(), menu, "{act:?}");
        }
        // Pulsar en la pantalla, sin más, no toca nada.
        let mut c = new();
        typed(&mut c, "1+1");
        assert_eq!(c.act(Act::Screen), None);
        assert_eq!(shown(&c).0, "1 + 1");
    }

    #[test]
    fn programador_empieza_en_decimal_y_de_64_bits() {
        let mut c = new();
        c.act(Act::Page(Page::Programmer));
        assert_eq!(c.calc().bits(), Some(Bits { base: Base::Dec, width: 64 }));
        typed(&mut c, "300");
        for (width, value) in [(32, "300"), (16, "300"), (8, "44"), (64, "44")] {
            c.act(Act::Width(width));
            assert_eq!(shown(&c).1, value);
        }
        c.act(Act::Base(Base::Bin));
        c.act(Act::Bit(0));
        assert_eq!(shown(&c).1, "10 1101");
        assert!(!c.bits);
        c.act(Act::Bits(true));
        assert!(c.bits);
    }

    /// Se recuerda cómo estaba puesta, y nada de lo que se ha calculado.
    #[test]
    fn se_recuerda_como_estaba() {
        let mut c = new();
        c.act(Act::Page(Page::Programmer));
        c.act(Act::Base(Base::Hex));
        c.act(Act::Width(16));
        c.act(Act::Shift(Shift::Logical));
        c.act(Act::Tab(Tab::Memory));
        typed(&mut c, "beb+1=");
        c.act(Act::Store);
        c.act(Act::Page(Page::Scientific));
        c.act(Act::Angle(Angle::Gradians));
        typed(&mut c, "987654+1=");
        c.act(Act::Page(Page::Units(3)));
        c.act(Act::Swap);
        typed(&mut c, "987654");
        c.act(Act::Page(Page::Graph));
        typed(&mut c, "98765*sen(x)=");
        c.act(Act::Angle(Angle::Degrees));
        let text = toml::to_string(&c.keep()).unwrap();
        for written in ["beb", "98765", "sen", "sin"] {
            assert!(!text.to_lowercase().contains(written), "{text}");
        }

        let mut d = new();
        d.restore(&toml::from_str(&text).unwrap());
        assert_eq!((d.page, d.shift, d.tab, d.open), (c.page, c.shift, c.tab, false));
        assert_eq!(d.units, c.units);
        assert_eq!((d.graph.angle, d.graph.curves.len()), (Angle::Degrees, 1));
        d.act(Act::Page(Page::Units(3)));
        assert_eq!(shown(&d).0, "1");
        d.act(Act::Page(Page::Programmer));
        assert_eq!((shown(&d).0, d.calc().bits()), ("".into(), Some(Bits { base: Base::Hex, width: 16 })));
        d.act(Act::Page(Page::Scientific));
        assert_eq!(d.calc().angle, Angle::Gradians);
        // Con lo que no se entiende se queda como viene de serie.
        for text in ["", "page = \"otra\"", "width = 7\n[units]\nlength = [\"a\", \"b\"]"] {
            let mut d = new();
            d.restore(&toml::from_str(text).unwrap());
            assert_eq!((d.page, d.units), (Page::Standard, new().units), "{text}");
            assert_eq!(d.graph.angle, Angle::Radians);
            d.act(Act::Page(Page::Programmer));
            assert_eq!(d.calc().bits().unwrap().width, 64);
        }
    }
}
