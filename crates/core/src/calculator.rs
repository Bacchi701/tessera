//! La calculadora: qué página se ve, lo que hay escrito en cada una y lo que hace cada botón y cada
//! tecla. Lo que hay que pedirle a Windows lo devuelve como [`Ask`]. Cómo se ve está en
//! [`crate::calc_view`].

use crate::almanac::{self, Dates, Field};
use crate::bits::{Base, Bits};
use crate::calc::{Calc, Format, Func, Key, Marks, Op, Piece, Trig};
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
}

/// Lo que se copia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Result,
    Line,
    Entry(usize),
    Stored(usize),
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
            Act::Recall(n) => Some(Menu::Entry(n)),
            Act::Stored(Stored::Recall, n) => Some(Menu::Stored(n)),
            _ => None,
        }
    }
}

impl Page {
    /// En el orden de la de Windows.
    pub fn all() -> impl Iterator<Item = Page> {
        let first = [Page::Standard, Page::Scientific, Page::Programmer, Page::Dates];
        first.into_iter().chain((0..FAMILIES.len()).map(Page::Units))
    }

    pub fn title(self, spanish: bool) -> &'static str {
        let (es, en) = match self {
            Page::Standard => ("Estándar", "Standard"),
            Page::Scientific => ("Científica", "Scientific"),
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
            Page::Programmer => &self.whole,
            Page::Units(_) => &self.amount,
            _ => &self.plain,
        }
    }

    fn calc_mut(&mut self) -> &mut Calc {
        match self.page {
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
            Page::Units(_) => {
                let n = self.amount_in(self.family()?.1.1)?;
                Some(Format { digits: units::digits(n), style: Style::Auto, ..self.format() }.plain(n))
            }
            _ => self.calc().value().map(|v| self.format().plain(v)),
        }
    }

    fn text_of(&self, what: What) -> Option<String> {
        let c = self.calc();
        match what {
            What::Result => self.result(),
            What::Line => Some(self.format().line(c.line().0).0),
            What::Entry(n) => c.history.get(n).map(|e| Format { bits: e.bits, ..self.format() }.plain(e.value)),
            What::Stored(n) => c.memory.get(n).map(|v| self.format().plain(*v)),
        }
    }

    fn go(&mut self, page: Page) {
        self.dates.settle();
        (self.page, self.open, self.from) = (page, false, false);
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
            Act::Key(k) => self.calc_mut().press(k),
            Act::Screen => {}
            Act::Caret(at) => self.calc_mut().put_caret(at),
            Act::Page(p) => self.go(p),
            Act::Menu(m) => return Some(Ask::Menu(m)),
            Act::Second => self.second = !self.second,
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

    fn set_bits(&mut self, change: impl Fn(&mut Bits)) {
        if let Some(mut b) = self.whole.bits() {
            change(&mut b);
            self.whole.set_bits(b);
        }
    }

    /// Un carácter del teclado. Falso si no sirve para nada.
    pub fn typed(&mut self, c: char) -> bool {
        (self.note, self.back) = (None, None);
        if self.page == Page::Dates { self.dates.typed(c) } else { self.calc_mut().typed(c) }
    }

    pub fn paste(&mut self, text: &str) {
        let marks = self.marks;
        let ok = if self.page == Page::Dates { self.dates.paste(text) } else { self.calc_mut().paste(text, marks) };
        let wrong = if self.page == Page::Dates {
            ("Lo que has copiado no es una fecha", "What you copied isn't a date")
        } else {
            ("Lo que has copiado no es una operación", "What you copied isn't a calculation")
        };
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
                0x31..=0x34 => Page::all().nth(usize::from(vk - 0x31)).map(Act::Page),
                0x26 => Some(Act::Top(true)),
                0x28 => Some(Act::Top(false)),
                _ => None,
            };
        }
        if ctrl {
            let letter = char::from_u32(vk.into())?;
            return Some(match letter {
                'C' => Act::Copy(What::Result),
                'V' => Act::Paste,
                _ if vk == INSERT => Act::Copy(What::Result),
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
            (0x26, _) if remembers => return Some(Act::Older),
            (0x28, _) if remembers => return Some(Act::Newer),
            (DELETE, _) => Key::Delete,
            _ if f == 9 => Key::Sign,
            (_, Page::Scientific) => {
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
                    let keys = if n < 4 { format!("Alt+{}", n + 1) } else { String::new() };
                    Item::switch("", p.title(self.spanish), p == self.page, Act::Page(p)).keys(keys)
                };
                let mut all = vec![Item::title(self.say(("Calculadora", "Calculator")))];
                all.extend(Page::all().enumerate().map(page));
                all.insert(5, Item::title(self.say(("Conversor", "Converter"))));
                all.insert(5, Item::line());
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
                vec![
                    func(("Redondear hacia abajo", "Round down"), Func::Floor),
                    func(("Redondear hacia arriba", "Round up"), Func::Ceil),
                    Item::line(),
                    func(("A grados, minutos y segundos", "To degrees, minutes, seconds"), Func::ToDms),
                    func(("De grados, minutos y segundos", "From degrees, minutes, seconds"), Func::FromDms),
                    Item::line(),
                    item(("Número al azar", "Random number"), Act::Random),
                ]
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
            Menu::Line => vec![
                copy(("Copiar el resultado", "Copy the result"), What::Result).keys("Ctrl+C"),
                copy(("Copiar la operación", "Copy the calculation"), What::Line)
                    .only_if(!matches!(self.page, Page::Dates) && !self.calc().line().0.is_empty()),
                item(("Pegar", "Paste"), Act::Paste).keys("Ctrl+V"),
            ],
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
            base: bits.base,
            width: bits.width,
            shift: self.shift,
            units: units.collect(),
        }
    }

    pub fn restore(&mut self, kept: &Kept) {
        (self.tab, self.shift, self.plain.angle) = (kept.tab, kept.shift, kept.angle);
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
        assert_eq!(all.len(), 16);
        for (n, p) in all.iter().enumerate() {
            assert_eq!(Page::named(&p.name()), Some(*p));
            assert!(all[..n].iter().all(|q| q.name() != p.name()));
        }
        assert_eq!(Page::named("otra"), None);
        assert_eq!((all[4].title(true), all[4].title(false)), ("Volumen", "Volume"));
        assert_eq!((all[3].title(true), all[3].title(false)), ("Cálculo de fechas", "Date calculation"));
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
        for (n, page) in Page::all().take(4).enumerate() {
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
        assert_eq!(acts(c.menu(Menu::Pages)).len(), 16);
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
        let text = toml::to_string(&c.keep()).unwrap();
        assert!(!text.to_lowercase().contains("beb") && !text.contains("98765"), "{text}");

        let mut d = new();
        d.restore(&toml::from_str(&text).unwrap());
        assert_eq!((d.page, d.shift, d.tab, d.open), (c.page, c.shift, c.tab, false));
        assert_eq!(d.units, c.units);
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
            d.act(Act::Page(Page::Programmer));
            assert_eq!(d.calc().bits().unwrap().width, 64);
        }
    }
}
