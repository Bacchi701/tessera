//! La operación que se escribe en la calculadora: una lista de pulsaciones que se puede corregir por
//! cualquier sitio, lo que vale mientras se escribe y lo que vale al final.

use crate::bits::{Base, Bits, figure};
use crate::formula::Formula;
use crate::math::Angle;
use crate::number::{Fault, Num, Out, Style};
use std::ops::Range;

/// Las pulsaciones que caben en una operación.
const MOST: usize = 400;
/// Los paréntesis que se pueden abrir uno dentro de otro.
const DEEPEST: usize = 100;
/// Las operaciones y los números que se recuerdan.
const REMEMBERED: usize = 100;
/// Las cifras de un exponente.
const POWERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    /// 32 ʸ√ 5: la raíz quinta de 32.
    Root,
    /// 8 logᵧ 2: el logaritmo de 8 en base 2.
    Log,
    // Las de los enteros.
    And,
    Or,
    Xor,
    Nand,
    Nor,
    Shl,
    /// Entran copias del signo.
    Shr,
    /// Entran ceros.
    ShrLogical,
}

/// Lo que va detrás de un número.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Post {
    Percent,
    Square,
    Cube,
    Inverse,
    Factorial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trig {
    Sin,
    Cos,
    Tan,
    Sec,
    Csc,
    Cot,
}

/// Lo que va delante, con su paréntesis ya abierto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Sqrt,
    Cbrt,
    Ln,
    Log,
    /// e^, 10^ y 2^.
    Exp,
    Ten,
    Two,
    Abs,
    Floor,
    Ceil,
    ToDms,
    FromDms,
    Trig {
        of: Trig,
        inverse: bool,
        hyperbolic: bool,
    },
    // Las de los enteros.
    Not,
    RotateLeft,
    RotateRight,
    /// Entra el bit que se salió la vez anterior.
    CarryLeft,
    CarryRight,
}

/// Una pulsación.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Digit(u8),
    Point,
    /// La e de 1,5e+3.
    Exp,
    /// Un menos delante de un número, o el de su exponente.
    Neg,
    /// Un número ya calculado, con todas sus cifras.
    Value(Num),
    Pi,
    E,
    /// El número que cambia, en las gráficas.
    X,
    Op(Op),
    Post(Post),
    Func(Func),
    Open,
    Close,
    /// Lo que pone el botón de cambiar el signo: «(−» y «)».
    Minus,
    MinusEnd,
    /// De un nombre a medio escribir, como «sen».
    Letter(char),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Digit(u8),
    Point,
    Exp,
    Pi,
    E,
    X,
    Op(Op),
    Post(Post),
    Func(Func),
    Open,
    Close,
    Sign,
    Value(Num),
    Equals,
    Back,
    /// Lo que hay a la derecha del cursor; al final, como `ClearEntry`.
    Delete,
    ClearEntry,
    Clear,
    Left,
    Right,
    Home,
    End,
}

/// Con qué se separan las cifras en este equipo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marks {
    pub point: char,
    pub group: Option<char>,
}

/// Cómo se escriben los números y los nombres.
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub digits: usize,
    pub style: Style,
    pub marks: Marks,
    pub spanish: bool,
    pub bits: Option<Bits>,
    /// Lleva una x, y se multiplica con un punto.
    pub x: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub pieces: Vec<Piece>,
    pub value: Num,
    /// La base y los bits con los que se escribió.
    pub bits: Option<Bits>,
}

#[derive(Clone, Debug, Default)]
pub struct Calc {
    pieces: Vec<Piece>,
    at: usize,
    /// Lo que ha dado, desde que se pulsa «=» hasta la siguiente tecla.
    out: Option<Out>,
    /// La última operación y su número, por si se vuelve a pulsar «=».
    again: Vec<Piece>,
    pub angle: Angle,
    /// Las cifras que se pueden escribir en un número, y las que se enseñan.
    pub digits: usize,
    pub style: Style,
    /// Solo enteros, en esa base y con esos bits.
    bits: Option<Bits>,
    /// Se puede escribir la x, que no se sabe cuánto vale.
    x: bool,
    /// La última, la primera.
    pub memory: Vec<Num>,
    pub history: Vec<Entry>,
}

/// Lo que viene detrás de unas letras: la e de 2e es un número o un exponente según eso.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Digit,
    Sign,
    Other,
}

/// Por qué no hay número todavía.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wrong {
    Unfinished,
    Fault(Fault),
}

impl From<Fault> for Wrong {
    fn from(e: Fault) -> Wrong {
        Wrong::Fault(e)
    }
}

fn opens(p: Piece) -> bool {
    matches!(p, Piece::Open | Piece::Func(_) | Piece::Minus)
}

fn closes(p: Piece) -> bool {
    matches!(p, Piece::Close | Piece::MinusEnd)
}

/// Las que se escriben elevando: e^(, 10^( y 2^(.
fn is_power(f: Func) -> bool {
    matches!(f, Func::Exp | Func::Ten | Func::Two)
}

/// Delante de esto puede haber un número, o detrás.
fn starts(p: Piece) -> bool {
    use Piece::*;
    matches!(p, Digit(_) | Point | Value(_) | Pi | E | X) || opens(p)
}

fn ends(p: Piece) -> bool {
    use Piece::*;
    matches!(p, Digit(_) | Point | Exp | Value(_) | Pi | E | X | Post(_)) || closes(p)
}

/// Es una cifra de un número, o algo que va dentro de él.
fn in_number(pieces: &[Piece], i: usize) -> bool {
    match pieces.get(i) {
        Some(Piece::Digit(_) | Piece::Point | Piece::Exp) => true,
        Some(Piece::Neg) => i > 0 && pieces[i - 1] == Piece::Exp,
        _ => false,
    }
}

/// Dónde se abre lo que se cierra ahí.
fn opening(pieces: &[Piece], close: usize) -> Option<usize> {
    let mut depth = 0;
    (0..=close).rev().find(|i| {
        depth += i32::from(closes(pieces[*i])) - i32::from(opens(pieces[*i]));
        depth == 0
    })
}

fn closing(pieces: &[Piece], open: usize) -> Option<usize> {
    let mut depth = 0;
    (open..pieces.len()).find(|i| {
        depth += i32::from(opens(pieces[*i])) - i32::from(closes(pieces[*i]));
        depth == 0
    })
}

/// Lo que se opera con lo que venga detrás: un número, un paréntesis o una función, con lo que lleve
/// pegado.
fn operand(pieces: &[Piece], at: usize) -> Option<Range<usize>> {
    let mut i = at;
    while i > 0 && matches!(pieces[i - 1], Piece::Post(_)) {
        i -= 1;
    }
    let last = i.checked_sub(1)?;
    let start = match pieces[last] {
        Piece::Value(_) | Piece::Pi | Piece::E | Piece::X => last,
        p if closes(p) => opening(pieces, last)?,
        _ => run(pieces, i).filter(|r| r.start < i)?.start,
    };
    Some(start..at)
}

/// El número que toca el cursor.
fn run(pieces: &[Piece], at: usize) -> Option<Range<usize>> {
    let mut r = at..at;
    while r.start > 0 && in_number(pieces, r.start - 1) {
        r.start -= 1;
    }
    while in_number(pieces, r.end) {
        r.end += 1;
    }
    (!r.is_empty()).then_some(r)
}

/// Lo que significa un nombre, en minúsculas y sin tildes.
fn named(word: &str, whole: bool) -> Option<Piece> {
    if whole {
        return Some(match word {
            "and" => Piece::Op(Op::And),
            "or" => Piece::Op(Op::Or),
            "xor" => Piece::Op(Op::Xor),
            "nand" => Piece::Op(Op::Nand),
            "nor" => Piece::Op(Op::Nor),
            "mod" => Piece::Op(Op::Mod),
            "lsh" | "shl" => Piece::Op(Op::Shl),
            "rsh" | "shr" => Piece::Op(Op::Shr),
            "not" => Piece::Func(Func::Not),
            "rol" => Piece::Func(Func::RotateLeft),
            "ror" => Piece::Func(Func::RotateRight),
            "rolc" => Piece::Func(Func::CarryLeft),
            "rorc" => Piece::Func(Func::CarryRight),
            _ => return None,
        });
    }
    let func = match word {
        "pi" | "π" => return Some(Piece::Pi),
        "e" => return Some(Piece::E),
        "x" => return Some(Piece::X),
        "mod" => return Some(Piece::Op(Op::Mod)),
        "ʸ√" => return Some(Piece::Op(Op::Root)),
        "logᵧ" => return Some(Piece::Op(Op::Log)),
        "⁻¹" => return Some(Piece::Post(Post::Inverse)),
        "raiz" | "sqrt" | "√" => Func::Sqrt,
        "cbrt" | "∛" => Func::Cbrt,
        "ln" => Func::Ln,
        "log" => Func::Log,
        "exp" => Func::Exp,
        "abs" => Func::Abs,
        "piso" | "floor" => Func::Floor,
        "techo" | "ceil" => Func::Ceil,
        "gms" | "dms" => Func::ToDms,
        "grados" | "deg" => Func::FromDms,
        _ => {
            let back = word.strip_suffix("⁻¹");
            let arc = ["arc", "ar", "a"].iter().filter_map(|a| word.strip_prefix(a)).find(|r| angle(r).is_some());
            let (of, hyperbolic) = angle(back.or(arc).unwrap_or(word))?;
            Func::Trig { of, inverse: back.or(arc).is_some(), hyperbolic }
        }
    };
    Some(Piece::Func(func))
}

fn angle(word: &str) -> Option<(Trig, bool)> {
    let (word, hyperbolic) = word.strip_suffix('h').map_or((word, false), |w| (w, true));
    let of = match word {
        "sen" | "sin" => Trig::Sin,
        "cos" => Trig::Cos,
        "tan" | "tg" => Trig::Tan,
        "sec" => Trig::Sec,
        "csc" | "cosec" => Trig::Csc,
        "cot" | "cotg" => Trig::Cot,
        _ => return None,
    };
    Some((of, hyperbolic))
}

/// Lo que significan unas letras seguidas, que pueden ser varios nombres: «pisen».
fn words(letters: &[char], whole: bool) -> Option<Vec<Piece>> {
    if letters.is_empty() {
        return Some(vec![]);
    }
    (1..=letters.len().min(8)).rev().find_map(|n| {
        let first = named(&letters[..n].iter().collect::<String>(), whole)?;
        let mut rest = words(&letters[n..], whole)?;
        rest.insert(0, first);
        Some(rest)
    })
}

/// En minúscula y sin tilde.
fn simple(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' => 'u',
        c => c,
    }
}

impl Calc {
    pub fn new(digits: usize) -> Calc {
        Calc { digits, ..Calc::default() }
    }

    /// Para escribir una función de x.
    pub fn with_x(digits: usize) -> Calc {
        Calc { x: true, ..Calc::new(digits) }
    }

    pub fn out(&self) -> Option<Out> {
        self.out
    }

    /// Lo escrito, y dónde está el cursor.
    pub fn line(&self) -> (&[Piece], usize) {
        (&self.pieces, self.at)
    }

    pub fn format(&self, marks: Marks, spanish: bool) -> Format {
        Format { digits: self.digits, style: self.style, marks, spanish, bits: self.bits, x: self.x }
    }

    pub fn bits(&self) -> Option<Bits> {
        self.bits
    }

    /// Cambia de base o de bits, y con ellos lo que hay escrito.
    pub fn set_bits(&mut self, to: Bits) {
        let Some(from) = self.bits else {
            // Lo que haya puede llevar comas o porcentajes, que aquí no dicen nada.
            *self = Calc { bits: Some(to), ..Calc::new(self.digits) };
            return;
        };
        // Unas letras a medio escribir tampoco, y en hexadecimal parecerían cifras.
        while let Some(i) = self.pieces.iter().position(|p| matches!(p, Piece::Letter(_))) {
            self.remove(i);
        }
        self.neaten();
        self.bits = Some(to);
        (self.pieces, self.at) = respell(&self.pieces, self.at, from, to);
        self.again = respell(&self.again, 0, from, to).0;
        if let Some(Ok(v)) = &mut self.out {
            *v = to.fit(*v);
        }
    }

    /// Cambia las cifras que caben en un número. Lo que hay escrito sigue valiendo lo mismo.
    pub fn set_digits(&mut self, digits: usize) {
        self.digits = digits;
        (self.pieces, self.at) = shorten(&self.pieces, self.at, digits);
        self.again = shorten(&self.again, 0, digits).0;
    }

    /// El número que toca el cursor es solo una parte de lo escrito.
    pub fn partly(&self) -> bool {
        let end = run(&self.pieces, self.at).filter(|r| r.start < self.at).map_or(self.at, |r| r.end);
        self.out.is_none() && operand(&self.pieces, end).is_some_and(|r| r.len() < self.pieces.len())
    }

    fn rules(&self) -> Rules {
        Rules { angle: self.angle, bits: self.bits }
    }

    /// Si esa tecla significa algo con los números que hay.
    fn knows(&self, key: Key) -> bool {
        use Op::*;
        match (key, self.bits) {
            (Key::Digit(d), b) => u32::from(d) < b.map_or(10, |b| b.base.radix()),
            (Key::X, _) => self.x,
            (Key::Point | Key::Exp | Key::Pi | Key::E | Key::Post(_), b) => b.is_none(),
            (Key::Op(Add | Sub | Mul | Div | Mod), _) => true,
            (Key::Op(op), b) => b.is_some() != matches!(op, Pow | Root | Log),
            (Key::Func(f), b) => {
                use Func::*;
                b.is_some() == matches!(f, Not | RotateLeft | RotateRight | CarryLeft | CarryRight)
            }
            _ => true,
        }
    }

    /// El número que toca el cursor, con el signo que le haya puesto el botón.
    fn current(&self) -> Option<Range<usize>> {
        if let Some(r) = run(&self.pieces, self.at) {
            let signed = r.start > 0
                && self.pieces[r.start - 1] == Piece::Minus
                && self.pieces.get(r.end) == Some(&Piece::MinusEnd);
            return Some(if signed { r.start - 1..r.end + 1 } else { r });
        }
        match self.before()? {
            Piece::Value(_) => Some(self.at - 1..self.at),
            Piece::MinusEnd if self.signed_number() => Some(opening(&self.pieces, self.at - 1)?..self.at),
            _ => None,
        }
    }

    /// El número que toca el cursor, o el resultado.
    pub fn shown(&self) -> Option<Num> {
        match (self.out, self.current()) {
            (Some(out), _) => out.ok(),
            (None, Some(r)) => eval(&self.pieces[r], self.rules()).ok(),
            (None, None) => self.value().or(Some(Num::ZERO)),
        }
    }

    /// Cambia un bit del número que se ve.
    pub fn toggle(&mut self, bit: u32) {
        let Some(b) = self.bits.filter(|b| bit < b.width) else { return };
        if let Some(n) = self.shown().and_then(Num::whole) {
            self.press(Key::Value(Num::int(b.wrap(n ^ 1 << bit))));
        }
    }

    /// Con el cursor en medio de un número, lo que se le haga es a todo él.
    fn grab(&mut self) {
        if let Some(r) = run(&self.pieces, self.at).filter(|r| r.start < self.at) {
            self.at = r.end;
        }
    }

    pub fn put_caret(&mut self, at: usize) {
        self.out = None;
        self.at = at.min(self.pieces.len());
    }

    fn before(&self) -> Option<Piece> {
        self.at.checked_sub(1).map(|i| self.pieces[i])
    }

    /// Pone una pulsación en el cursor.
    fn put(&mut self, p: Piece) {
        if self.pieces.len() < MOST {
            self.pieces.insert(self.at, p);
            self.at += 1;
        }
    }

    /// Quita una pulsación, y con lo que abre, lo que lo cierra.
    fn remove(&mut self, i: usize) {
        let pair = match self.pieces[i] {
            p if opens(p) => closing(&self.pieces, i),
            Piece::MinusEnd => opening(&self.pieces, i),
            _ => None,
        };
        for i in [pair.max(Some(i)), pair.and(pair.min(Some(i)))].into_iter().flatten() {
            self.pieces.remove(i);
            self.at -= usize::from(i < self.at);
        }
    }

    fn cut(&mut self, r: Range<usize>) {
        self.at = r.start;
        self.pieces.drain(r);
    }

    /// Las letras que hay justo delante del cursor.
    fn letters(&self) -> Range<usize> {
        let is = |i: &usize| !matches!(self.pieces[*i], Piece::Letter(_));
        (0..self.at).rev().find(is).map_or(0, |i| i + 1)..self.at
    }

    fn letters_in(&self) -> usize {
        self.pieces.iter().filter(|p| matches!(p, Piece::Letter(_))).count()
    }

    /// Cambia por lo que significan las letras que se acaban de escribir. Dice si eran una función,
    /// que ya lleva su paréntesis.
    fn settle(&mut self, next: Next) -> bool {
        let r = self.letters();
        let letters: Vec<char> = self.pieces[r.clone()]
            .iter()
            .filter_map(|p| if let Piece::Letter(c) = p { Some(*c) } else { None })
            .collect();
        if letters.is_empty() {
            return false;
        }
        if letters == ['e'] && next != Next::Other && self.bits.is_none() {
            let number = run(&self.pieces, r.start).filter(|n| n.start < r.start);
            if number.is_some_and(|n| !self.pieces[n].contains(&Piece::Exp)) {
                self.pieces[r.start] = Piece::Exp;
                return false;
            }
        }
        let all = words(&letters, self.bits.is_some());
        let Some(all) = all.filter(|all| self.x || !all.contains(&Piece::X)) else { return false };
        self.cut(r);
        for p in &all {
            match p {
                Piece::Op(op) => self.operator(*op),
                p => self.put(*p),
            }
        }
        matches!(all.last(), Some(Piece::Func(_)))
    }

    /// Los paréntesis abiertos en el cursor, y cuántos de ellos no cierra nadie más adelante.
    fn open(&self) -> (usize, usize) {
        let mut depth = 0;
        let mut depths = self.pieces.iter().map(|p| {
            depth = (depth + usize::from(opens(*p))).saturating_sub(closes(*p).into());
            depth
        });
        let here = depths.by_ref().take(self.at).last().unwrap_or(0);
        (here, depths.fold(here, usize::min))
    }

    /// Antes de nada, tras un «=»: seguir con lo que ha dado, corregir la operación o empezar otra.
    fn resume(&mut self, key: Key) {
        let Some(out) = self.out.take() else { return };
        self.at = self.pieces.len();
        match (key, out) {
            (Key::Back | Key::Left | Key::Right | Key::Home | Key::End, _) => {}
            (Key::Op(_) | Key::Post(_) | Key::Func(_) | Key::Sign, Ok(v)) => {
                (self.pieces, self.at) = (vec![Piece::Value(v)], 1);
            }
            _ => self.cut(0..self.pieces.len()),
        }
    }

    pub fn press(&mut self, key: Key) {
        if key == Key::Equals {
            return self.equals();
        }
        if !self.knows(key) {
            return;
        }
        let done = self.out.is_some();
        self.resume(key);
        match key {
            Key::Digit(_) | Key::Point => {
                self.settle(if key == Key::Point { Next::Other } else { Next::Digit });
                // Detrás de un número recuperado de la memoria empieza otro, en su lugar.
                if let Some(Piece::Value(_)) = self.before() {
                    self.cut(self.at - 1..self.at);
                }
                // (−3) y otra cifra: es el mismo número.
                let inside = usize::from(self.signed_number());
                self.at -= inside;
                match key {
                    Key::Digit(d) => self.digit(d),
                    _ => self.point(),
                }
                self.at += inside;
            }
            Key::Exp => {
                self.settle(Next::Other);
                // En medio de un número, si lo que queda detrás puede ser un exponente.
                if let Some(r) = run(&self.pieces, self.at).filter(|r| r.start < self.at)
                    && !self.pieces[r.start..self.at].contains(&Piece::Exp)
                    && r.end - self.at <= POWERS
                    && self.pieces[self.at..r.end].iter().all(|p| matches!(p, Piece::Digit(_)))
                {
                    self.put(Piece::Exp);
                }
            }
            Key::Pi | Key::E | Key::X => {
                self.settle(Next::Other);
                self.put(match key {
                    Key::Pi => Piece::Pi,
                    Key::E => Piece::E,
                    _ => Piece::X,
                });
            }
            Key::Op(op) => self.operator(op),
            Key::Post(p) => {
                self.settle(Next::Other);
                self.grab();
                if self.before().is_some_and(ends) {
                    self.enclose();
                    self.put(Piece::Post(p));
                }
            }
            Key::Func(f) => self.function(f),
            Key::Open => {
                if !self.settle(Next::Other) && self.open().0 < DEEPEST {
                    self.put(Piece::Open);
                }
            }
            Key::Close => {
                self.settle(Next::Other);
                if self.open().1 > 0 && self.before().is_some_and(ends) {
                    self.put(Piece::Close);
                } else if self.pieces.get(self.at) == Some(&Piece::Close) {
                    self.at += 1;
                }
            }
            Key::Sign => self.sign(),
            Key::Value(v) => {
                self.settle(Next::Other);
                if let Some(r) = self.current() {
                    self.cut(r);
                }
                self.put(Piece::Value(self.bits.map_or(v, |b| b.fit(v))));
            }
            Key::Back if done => {}
            Key::Back => self.back(),
            Key::Delete if self.at < self.pieces.len() => self.remove(self.at),
            Key::Delete | Key::ClearEntry => {
                let letters = self.letters();
                self.grab();
                if let Some(r) = operand(&self.pieces, self.at).or(Some(letters)) {
                    self.cut(r);
                }
            }
            Key::Clear => self.cut(0..self.pieces.len()),
            Key::Left if done => {}
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.pieces.len()),
            Key::Home => self.at = 0,
            Key::End => self.at = self.pieces.len(),
            Key::Equals => {}
        }
        self.neaten();
    }

    /// Deja la línea como se lee: entre dos valores hay un «×»; un menos es una resta si tiene algo
    /// delante, y si no, un signo; los ceros de delante sobran, lo mismo que las cifras que no caben, y un
    /// exponente sin cifras solo se queda mientras se está escribiendo.
    fn neaten(&mut self) {
        let mut i = 0;
        while i < self.pieces.len() {
            let before = i.checked_sub(1).map(|i| self.pieces[i]);
            let after = before.is_some_and(ends);
            match self.pieces[i] {
                p if after && starts(p) && !(in_number(&self.pieces, i) && in_number(&self.pieces, i - 1)) => {
                    self.pieces.insert(i, Piece::Op(Op::Mul));
                    self.at += usize::from(self.at > i);
                }
                Piece::Neg if after && before != Some(Piece::Exp) => self.pieces[i] = Piece::Op(Op::Sub),
                Piece::Op(Op::Sub) if !after => self.pieces[i] = Piece::Neg,
                Piece::Digit(0) if matches!(self.pieces.get(i + 1), Some(Piece::Digit(_))) => {
                    if !before.is_some_and(|p| matches!(p, Piece::Digit(_) | Piece::Point | Piece::Exp)) {
                        self.cut_out(i..i + 1);
                        continue;
                    }
                }
                Piece::Digit(_) | Piece::Point if i == 0 || !in_number(&self.pieces, i - 1) => self.trim(i),
                Piece::Exp => {
                    let end = i + 1 + usize::from(self.pieces.get(i + 1) == Some(&Piece::Neg));
                    let writing = (i + 1..=end).contains(&self.at);
                    let alone = i == 0 || !in_number(&self.pieces, i - 1);
                    if alone || !matches!(self.pieces.get(end), Some(Piece::Digit(_))) && !writing {
                        // 3e−π no lleva exponente: es 3 × e − π.
                        if !alone && end == i + 2 && self.pieces.get(end).is_some_and(|p| starts(*p)) {
                            (self.pieces[i], self.pieces[i + 1]) = (Piece::E, Piece::Op(Op::Sub));
                        } else {
                            self.cut_out(i..end);
                        }
                        continue;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Al borrar lo que había entre dos números se juntan. El que empieza ahí se queda con lo que se podría
    /// haber escrito: una coma, un exponente y las cifras que caben.
    fn trim(&mut self, start: usize) {
        let (mut i, mut point, mut exp, mut figures) = (start, false, false, 0);
        while in_number(&self.pieces, i) {
            let fits = match self.pieces[i] {
                Piece::Digit(_) if self.bits.is_some() => {
                    figures += usize::from(figures > 0 || !self.fits(start, &self.pieces[start..=i]));
                    figures == 0
                }
                Piece::Digit(0) if figures == 0 && !exp => true,
                Piece::Digit(_) => {
                    figures += 1;
                    figures <= if exp { POWERS } else { self.digits }
                }
                Piece::Point => !exp && !std::mem::replace(&mut point, true),
                Piece::Exp if !exp => {
                    (exp, figures) = (true, 0);
                    true
                }
                Piece::Exp => false,
                _ => true,
            };
            if fits {
                i += 1;
            } else {
                let sign = self.pieces[i] == Piece::Exp && self.pieces.get(i + 1) == Some(&Piece::Neg);
                self.cut_out(i..i + 1 + usize::from(sign));
            }
        }
    }

    /// Quita eso y deja el cursor donde estaba.
    fn cut_out(&mut self, r: Range<usize>) {
        self.at -= self.at.clamp(r.start, r.end) - r.start;
        self.pieces.drain(r);
    }

    /// Un carácter del teclado. Falso si no sirve para nada.
    pub fn typed(&mut self, c: char) -> bool {
        let whole = self.bits.is_some();
        let figure = c.to_digit(self.bits.map_or(10, |b| b.base.radix()));
        // 0xFF: la x no dice nada que no se sepa.
        if matches!(c, 'x' | 'X') && self.bits.is_some_and(|b| b.base == Base::Hex) {
            let r = run(&self.pieces, self.at).filter(|r| self.pieces[r.clone()] == [Piece::Digit(0)]);
            if r.is_some() && self.out.is_none() {
                return true;
            }
        }
        let key = match c {
            _ if figure.is_some() => Key::Digit(figure.unwrap_or(0) as u8),
            '0'..='9' => return false,
            '%' if whole => Key::Op(Op::Mod),
            '^' if whole => Key::Op(Op::Xor),
            '&' => Key::Op(Op::And),
            '|' => Key::Op(Op::Or),
            '<' => Key::Op(Op::Shl),
            '>' => Key::Op(Op::Shr),
            '~' => Key::Func(Func::Not),
            '.' | ',' => Key::Point,
            '+' => Key::Op(Op::Add),
            '-' | '−' | '–' => Key::Op(Op::Sub),
            '*' | '×' | '·' | '⋅' => Key::Op(Op::Mul),
            // Detrás de una e puede ser la de «exp».
            'x' | 'X' if self.x && self.pieces[self.letters()] != [Piece::Letter('e')] => Key::X,
            'x' | 'X' if !whole && self.letters().is_empty() => Key::Op(Op::Mul),
            '/' | '÷' => Key::Op(Op::Div),
            '^' => Key::Op(Op::Pow),
            '%' => Key::Post(Post::Percent),
            '!' => Key::Post(Post::Factorial),
            '²' => Key::Post(Post::Square),
            '³' => Key::Post(Post::Cube),
            '@' => Key::Func(Func::Sqrt),
            '(' => Key::Open,
            ')' => Key::Close,
            '=' => Key::Equals,
            ' ' => {
                self.settle(Next::Other);
                return true;
            }
            c if c.is_alphabetic() || !whole && matches!(c, '√' | '∛' | '⁻' | '¹') => {
                self.resume(Key::Pi);
                self.letter(c);
                return true;
            }
            _ => return false,
        };
        let known = self.knows(key);
        self.press(key);
        known
    }

    fn letter(&mut self, c: char) {
        self.put(Piece::Letter(simple(c)));
    }

    /// Si esas cifras caben ahí en los bits elegidos. Con un signo delante cabe uno más: en 8 bits, el
    /// más alto es 127 y el más bajo, −128.
    fn fits(&self, start: usize, digits: &[Piece]) -> bool {
        let Some(b) = self.bits else { return true };
        let signed = start.checked_sub(1).is_some_and(|i| matches!(self.pieces[i], Piece::Neg | Piece::Minus));
        whole(digits, b.base) <= u128::from(b.most()) + u128::from(signed && b.base == Base::Dec)
    }

    fn digit(&mut self, d: u8) {
        if let Some(r) = run(&self.pieces, self.at) {
            let mut new = self.pieces[r.clone()].to_vec();
            new.insert(self.at - r.start, Piece::Digit(d));
            if !self.fits(r.start, &new) {
                return;
            }
            let number = &self.pieces[r.clone()];
            let exp = number.iter().position(|p| *p == Piece::Exp).map_or(r.end, |i| r.start + i);
            if self.at > exp {
                if self.pieces[exp..r.end].iter().filter(|p| matches!(p, Piece::Digit(_))).count() >= POWERS {
                    return;
                }
            } else if self.at == r.start + 1 && self.pieces[r.start] == Piece::Digit(0) {
                // Un cero delante no dice nada.
                self.pieces[r.start] = Piece::Digit(d);
                return;
            } else if figures(number) >= self.digits && self.bits.is_none() {
                return;
            }
        }
        self.put(Piece::Digit(d));
    }

    fn point(&mut self) {
        if let Some(r) = run(&self.pieces, self.at)
            && (self.pieces[r.start..self.at].contains(&Piece::Exp) || self.pieces[r].contains(&Piece::Point))
        {
            return;
        }
        if !matches!(self.before(), Some(Piece::Digit(_))) {
            self.put(Piece::Digit(0));
        }
        self.put(Piece::Point);
    }

    /// Lo de delante del cursor es (−35): lo que ha dejado el botón del signo en un número.
    fn signed_number(&self) -> bool {
        let Some(close) = self.at.checked_sub(1).filter(|i| self.pieces[*i] == Piece::MinusEnd) else { return false };
        let inside = opening(&self.pieces, close).map_or(close, |o| o + 1)..close;
        !inside.is_empty() && inside.into_iter().all(|i| in_number(&self.pieces, i))
    }

    fn operator(&mut self, op: Op) {
        let sign = matches!(op, Op::Add | Op::Sub);
        self.settle(if sign { Next::Sign } else { Next::Other });
        let minus = op == Op::Sub;
        if let Some(Piece::Op(_)) = self.pieces.get(self.at)
            && self.before().is_some_and(ends)
        {
            self.pieces[self.at] = Piece::Op(op);
            self.at += 1;
            return;
        }
        match self.before() {
            None if minus => self.put(Piece::Neg),
            None if self.pieces.is_empty() => {
                self.put(Piece::Digit(0));
                self.put(Piece::Op(op));
            }
            None => {}
            Some(Piece::Exp) if minus => self.put(Piece::Neg),
            Some(Piece::Exp) if sign => {}
            Some(Piece::Op(Op::Add | Op::Sub)) => self.pieces[self.at - 1] = Piece::Op(op),
            Some(Piece::Op(_)) if minus => self.put(Piece::Neg),
            Some(Piece::Op(_)) => self.pieces[self.at - 1] = Piece::Op(op),
            Some(Piece::Neg) if in_number(&self.pieces, self.at - 1) => {}
            Some(Piece::Neg) if minus => {}
            Some(Piece::Neg) => {
                self.remove(self.at - 1);
                if let Some(Piece::Op(_)) = self.before() {
                    self.pieces[self.at - 1] = Piece::Op(op);
                }
            }
            Some(p) if opens(p) => {
                if minus {
                    self.put(Piece::Neg);
                }
            }
            Some(_) => {
                if op == Op::Pow {
                    self.enclose();
                }
                self.put(Piece::Op(op));
            }
        }
    }

    /// 10^(3) al cuadrado es (10^(3))²: sin el paréntesis se lee 10^(3²).
    fn enclose(&mut self) {
        let power = |p| matches!(p, Piece::Func(f) if is_power(f));
        if let Some(r) = operand(&self.pieces, self.at).filter(|r| power(self.pieces[r.start]))
            && self.pieces.len() + 3 <= MOST
        {
            self.pieces.insert(self.at, Piece::Close);
            self.pieces.insert(r.start, Piece::Open);
            self.at += 2;
        }
    }

    /// Un botón de función va con el número que se acaba de escribir; si no hay, espera al siguiente.
    fn function(&mut self, f: Func) {
        self.settle(Next::Other);
        self.grab();
        if self.open().0 >= DEEPEST || self.pieces.len() + 2 > MOST {
            return;
        }
        match operand(&self.pieces, self.at) {
            // Ya tiene paréntesis.
            Some(r) if self.pieces[r.start] == Piece::Open && self.pieces[r.end - 1] == Piece::Close => {
                self.pieces[r.start] = Piece::Func(f);
            }
            Some(r) if self.pieces[r.start] == Piece::Minus && self.pieces[r.end - 1] == Piece::MinusEnd => {
                self.pieces[r.end - 1] = Piece::Close;
                self.pieces.splice(r.start..=r.start, [Piece::Func(f), Piece::Neg]);
                self.at += 1;
            }
            Some(r) => {
                self.pieces.insert(self.at, Piece::Close);
                self.pieces.insert(r.start, Piece::Func(f));
                self.at += 2;
            }
            None => self.put(Piece::Func(f)),
        }
    }

    fn sign(&mut self) {
        self.settle(Next::Other);
        // En un exponente, el suyo.
        let exp = run(&self.pieces, self.at).and_then(|r| r.into_iter().find(|i| self.pieces[*i] == Piece::Exp));
        if let Some(e) = exp.filter(|e| self.at > *e) {
            if self.pieces.get(e + 1) == Some(&Piece::Neg) {
                self.remove(e + 1);
            } else {
                self.pieces.insert(e + 1, Piece::Neg);
                self.at += 1;
            }
            return;
        }
        self.grab();
        let Some(r) = operand(&self.pieces, self.at) else {
            match self.before() {
                Some(Piece::Neg) => self.remove(self.at - 1),
                p if p.is_none_or(|p| opens(p) || matches!(p, Piece::Op(_))) => self.put(Piece::Neg),
                _ => {}
            }
            return;
        };
        // El más bajo no tiene opuesto: sin el signo no cabría.
        let digits = run(&self.pieces, r.start + usize::from(self.pieces[r.start] == Piece::Minus));
        if let (Some(b), Some(d)) = (self.bits, digits)
            && whole(&self.pieces[d], b.base) > b.most().into()
        {
            return;
        }
        match self.pieces[r.start] {
            Piece::Value(v) if r.len() == 1 => {
                self.pieces[r.start] = Piece::Value(self.bits.map_or(-v, |b| b.fit(-v)));
            }
            Piece::Minus if self.pieces[r.end - 1] == Piece::MinusEnd => self.remove(r.start),
            _ if r.start > 0 && self.pieces[r.start - 1] == Piece::Neg => self.remove(r.start - 1),
            _ if self.pieces.len() + 2 > MOST => {}
            _ => {
                self.pieces.insert(self.at, Piece::MinusEnd);
                self.pieces.insert(r.start, Piece::Minus);
                self.at += 2;
            }
        }
    }

    fn back(&mut self) {
        let Some(last) = self.at.checked_sub(1) else { return };
        if self.signed_number() {
            self.remove(last - 1);
            if self.pieces[self.at - 2] == Piece::Minus {
                self.remove(self.at - 2);
            }
        } else {
            self.remove(last);
        }
    }

    /// Lo escrito, con las letras ya cambiadas por lo que significan y sin lo que se ha quedado a
    /// medias al final. Nada si hay letras que no significan nada.
    fn ready(&self) -> Option<Vec<Piece>> {
        let mut c = Calc { pieces: self.pieces.clone(), bits: self.bits, ..Calc::new(self.digits) };
        while let Some(i) = c.pieces.iter().rposition(|p| matches!(p, Piece::Letter(_))) {
            let left = c.letters_in();
            c.at = i + 1;
            c.settle(Next::Other);
            if c.letters_in() >= left {
                return None;
            }
        }
        c.at = c.pieces.len();
        c.neaten();
        while c.pieces.last().is_some_and(|p| opens(*p) || matches!(p, Piece::Op(_) | Piece::Neg | Piece::Exp)) {
            c.pieces.pop();
        }
        Some(c.pieces)
    }

    /// Lo que vale lo escrito hasta ahora, si es algo más que un número.
    pub fn preview(&self) -> Option<Num> {
        let ready = self.ready().filter(|p| self.out.is_none() && is_operation(p))?;
        eval(&ready, self.rules()).ok()
    }

    /// El número que se ve.
    pub fn value(&self) -> Option<Num> {
        match self.out {
            Some(out) => out.ok(),
            None => eval(&self.ready()?, self.rules()).ok(),
        }
    }

    /// Lo escrito, listo para repetirlo con muchas x. Nada si aún no significa nada.
    pub fn formula(&self) -> Option<Formula> {
        let mut f = Formula::new(self.angle);
        read(&self.ready()?, &mut f).ok()?;
        Some(f)
    }

    fn equals(&mut self) {
        match self.out {
            Some(Ok(v)) if !self.again.is_empty() => {
                self.pieces = [&[Piece::Value(v)], &self.again[..]].concat();
            }
            Some(_) => return,
            None => {}
        }
        self.out = None;
        self.at = self.pieces.len();
        self.settle(Next::Other);
        self.neaten();
        // «5 ×» y nada más: con el mismo número.
        if let [.., Piece::Op(_)] = self.pieces[..]
            && let Some(r) = operand(&self.pieces, self.pieces.len() - 1)
        {
            self.pieces.extend_from_within(r);
        }
        let Some(mut pieces) = self.ready().filter(|p| !p.is_empty()) else { return };
        let open = pieces.iter().filter(|p| opens(**p)).count() - pieces.iter().filter(|p| closes(**p)).count();
        pieces.extend(std::iter::repeat_n(Piece::Close, open));
        let out = match eval(&pieces, self.rules()) {
            Ok(v) => Ok(v),
            Err(Wrong::Fault(e)) => Err(e),
            Err(Wrong::Unfinished) => return,
        };
        self.finish(pieces, out);
        if let Ok(value) = out
            && is_operation(&self.pieces)
        {
            self.history.insert(0, Entry { pieces: self.pieces.clone(), value, bits: self.bits });
            self.history.truncate(REMEMBERED);
        }
    }

    fn finish(&mut self, pieces: Vec<Piece>, out: Out) {
        let mut depth = 0;
        let last = (0..pieces.len()).rev().find(|i| {
            depth += i32::from(closes(pieces[*i])) - i32::from(opens(pieces[*i]));
            depth == 0 && matches!(pieces[*i], Piece::Op(_))
        });
        self.again = last.map_or(vec![], |i| pieces[i..].to_vec());
        (self.at, self.pieces, self.out) = (pieces.len(), pieces, Some(out));
    }

    /// Vuelve a una operación del historial.
    pub fn recall(&mut self, n: usize) {
        let Some(e) = self.history.get(n).cloned() else { return };
        let (Some(from), Some(to)) = (e.bits, self.bits) else {
            return self.finish(shorten(&e.pieces, 0, self.digits).0, Ok(e.value));
        };
        let pieces = respell(&e.pieces, 0, from, to).0;
        let out = eval(&pieces, self.rules()).unwrap_or(to.fit(e.value));
        self.finish(pieces, Ok(out));
    }

    /// Guarda en la memoria el número que se ve.
    pub fn store(&mut self) {
        if let Some(v) = self.value() {
            self.memory.insert(0, v);
            self.memory.truncate(REMEMBERED);
        }
    }

    /// Suma a uno de la memoria el número que se ve, o se lo resta.
    pub fn add_to(&mut self, n: usize, minus: bool) {
        let Some(v) = self.value().map(|v| if minus { -v } else { v }) else { return };
        match self.memory.get_mut(n) {
            Some(m) => *m = self.bits.map_or((*m + v).fit().unwrap_or(*m), |b| b.fit(*m + v)),
            None => self.memory.push(v),
        }
    }

    /// Pone en el cursor una operación copiada de otro sitio, con los números escritos como sea.
    /// Falso, y no toca nada, si no es una operación.
    pub fn paste(&mut self, text: &str, marks: Marks) -> bool {
        let mut new = self.clone();
        let ok = match self.bits {
            Some(bits) => new.paste_whole(text, marks, bits),
            None => tidy(text, marks).is_some_and(|t| !t.is_empty() && t.chars().all(|c| new.pasted(c))),
        };
        new.settle(Next::Other);
        let ok = ok && new.letters().is_empty();
        if ok {
            *self = new;
        }
        ok
    }

    /// Un carácter de un texto pegado: ahí un menos detrás de otra operación es de un número.
    fn pasted(&mut self, c: char) -> bool {
        if matches!(c, '-' | '−' | '–') {
            self.settle(Next::Sign);
            if let Some(Piece::Op(_) | Piece::Neg) = self.before() {
                self.put(Piece::Neg);
                return true;
            }
        }
        self.typed(c)
    }

    fn paste_whole(&mut self, text: &str, marks: Marks, bits: Bits) -> bool {
        let text = join_groups(text.trim().trim_end_matches('='), bits.base);
        if text.is_empty() || text.len() > 10_000 {
            return false;
        }
        let mut rest = text.as_str();
        // Dos números seguidos no son una operación.
        let mut after = false;
        while let Some(c) = rest.chars().next() {
            let end = rest.find(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | ',' | '_')).unwrap_or(rest.len());
            if end == 0 {
                let long = [(">>>", Op::ShrLogical), (">>", Op::Shr), ("<<", Op::Shl)];
                let long = long.into_iter().find(|(sign, _)| rest.starts_with(sign));
                match long {
                    Some((_, op)) => self.press(Key::Op(op)),
                    None if c != ' ' && !self.pasted(c) => return false,
                    None => {}
                }
                after &= c == ' ';
                rest = &rest[long.map_or(c.len_utf8(), |(sign, _)| sign.len())..];
                continue;
            }
            let read = |w: &str| integer(w, marks, bits).filter(|n| *n <= bits.raw(-1));
            let Some(words) = split(&rest[..end], after, &read) else { return false };
            for word in words {
                let n = read(word);
                after = n.is_some();
                match n {
                    Some(n) if n > bits.most() => self.press(Key::Value(Num::int(bits.wrap(n.into())))),
                    Some(n) => bits.digits(n).into_iter().for_each(|d| self.press(Key::Digit(d))),
                    None => word.chars().for_each(|c| self.letter(c)),
                }
            }
            rest = &rest[end..];
        }
        true
    }
}

/// Separa números y nombres que van pegados: «5and3» son tres cosas. Detrás de un número no puede ir
/// otro.
fn split<'a>(word: &'a str, after: bool, read: &dyn Fn(&str) -> Option<u64>) -> Option<Vec<&'a str>> {
    if word.is_empty() {
        return Some(vec![]);
    }
    let cuts: Vec<usize> = word.char_indices().map(|(i, _)| i).skip(1).chain([word.len()]).collect();
    cuts.into_iter().rev().find_map(|i| {
        let (first, rest) = word.split_at(i);
        let number = read(first).is_some();
        if number && after || !number && named(&first.to_lowercase(), true).is_none() {
            return None;
        }
        let mut all = split(rest, number, read)?;
        all.insert(0, first);
        Some(all)
    })
}

/// Quita los huecos que separan las cifras de un mismo número: «1010 0101» es uno solo.
fn join_groups(text: &str, base: Base) -> String {
    let figures = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_digit(base.radix()));
    let mut out = String::new();
    for word in text.split_whitespace() {
        let last = out.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
        let first = word.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
        let same = base != Base::Dec && figures(last) && figures(first) && first.len() == base.group();
        if !out.is_empty() && !same {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Un entero escrito en su base, o en otra si lo dice: 0xFF, 0b101, 0o17.
fn integer(word: &str, marks: Marks, bits: Bits) -> Option<u64> {
    let word = word.to_lowercase().replace('_', "");
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
        if let Some(n) = word.strip_prefix(prefix).and_then(|w| u64::from_str_radix(w, radix).ok()) {
            return Some(n);
        }
    }
    if bits.base == Base::Dec && word.starts_with(|c: char| c.is_ascii_digit()) {
        return plain(&word, marks)?.parse().ok();
    }
    u64::from_str_radix(&word, bits.base.radix()).ok()
}

/// Lo que valen unas cifras seguidas.
fn whole(digits: &[Piece], base: Base) -> u128 {
    digits.iter().fold(0, |n: u128, p| {
        let d = if let Piece::Digit(d) = p { *d } else { 0 };
        n.saturating_mul(base.radix().into()).saturating_add(d.into())
    })
}

/// Los números con más cifras de las que caben pasan a ser números ya calculados, que se enseñan
/// redondeados y valen lo mismo. También dice dónde queda el cursor.
fn shorten(pieces: &[Piece], at: usize, most: usize) -> (Vec<Piece>, usize) {
    let (mut out, mut caret, mut i) = (vec![], at, 0);
    while i < pieces.len() {
        let r = if in_number(pieces, i) { run(pieces, i).unwrap_or(i..i + 1) } else { i..i + 1 };
        let long = figures(&pieces[r.clone()]) > most;
        match number(&pieces[r.clone()]).filter(|_| long) {
            Some(n) => {
                caret -= if at > i { r.end.min(at) - i - 1 } else { 0 };
                out.push(Piece::Value(n));
            }
            None => out.extend_from_slice(&pieces[r.clone()]),
        }
        i = r.end;
    }
    (out, caret)
}

/// Las cifras que dicen algo en un número: los ceros de delante, no.
fn figures(number: &[Piece]) -> usize {
    let zero = |p: &&Piece| matches!(p, Piece::Digit(0) | Piece::Point);
    let digits = number.iter().take_while(|p| **p != Piece::Exp).skip_while(zero);
    digits.filter(|p| matches!(p, Piece::Digit(_))).count()
}

/// Lo escrito en una base, en otra. También dice dónde queda el cursor.
fn respell(pieces: &[Piece], at: usize, from: Bits, to: Bits) -> (Vec<Piece>, usize) {
    let (mut out, mut caret, mut i) = (vec![], 0, 0);
    while i < pieces.len() {
        // Lo que queda del número detrás del cursor, si sigue igual.
        let mut rest = 0;
        let end = match pieces[i] {
            Piece::Value(v) => {
                out.push(Piece::Value(to.fit(v)));
                i + 1
            }
            Piece::Digit(_) | Piece::Minus => {
                let minus = usize::from(pieces[i] == Piece::Minus);
                let r = run(pieces, i + minus).unwrap_or(i..i);
                let n = whole(&pieces[r.clone()], from.base);
                // (−5) en decimal es un solo número: en las otras bases el signo va en los bits.
                let signed = minus == 1 && from.base == Base::Dec && pieces.get(r.end) == Some(&Piece::MinusEnd);
                let below = signed || i > 0 && from.base == Base::Dec && pieces[i - 1] == Piece::Neg;
                if minus == 1 && !signed {
                    out.push(pieces[i]);
                    i + 1
                } else if from.base == to.base && n <= u128::from(to.most()) + u128::from(below) {
                    let end = r.end + minus;
                    out.extend_from_slice(&pieces[i..end]);
                    rest = end.saturating_sub(at);
                    end
                } else {
                    let n = from.wrap(n as i128);
                    let n = to.wrap(if signed { -i128::from(n) } else { n.into() });
                    let below = to.base == Base::Dec && n < 0;
                    let raw = if below { n.unsigned_abs() } else { to.raw(n) };
                    out.extend(below.then_some(Piece::Minus));
                    out.extend(to.digits(raw).into_iter().map(Piece::Digit));
                    out.extend(below.then_some(Piece::MinusEnd));
                    r.end + minus
                }
            }
            p => {
                out.push(p);
                i + 1
            }
        };
        if at > i {
            caret = out.len() - rest;
        }
        i = end;
    }
    (out, caret)
}

/// Un texto con los números escritos solo con cifras y punto. Nada si hay alguno que no se entiende.
fn tidy(text: &str, marks: Marks) -> Option<String> {
    let text: Vec<char> = text.trim().trim_end_matches('=').trim_end().chars().collect();
    if text.len() > 10_000 {
        return None;
    }
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if !c.is_ascii_digit() && !matches!(c, '.' | ',') {
            i += 1;
            match c {
                '$' | '€' | '£' | '¥' => {}
                c if c.is_whitespace() => out.push(' '),
                c => out.push(c),
            }
            continue;
        }
        // Un espacio delante de tres cifras separa los miles.
        let figures = |from: usize| text[from..].iter().take_while(|c| c.is_ascii_digit()).count();
        let mut number = String::new();
        while let Some(c) = text.get(i) {
            match c {
                '0'..='9' | '.' | ',' => number.push(*c),
                ' ' | '\u{a0}' | '\u{202f}' if figures(i + 1) == 3 && !number.contains(['.', ',']) => {}
                _ => break,
            }
            i += 1;
        }
        let next = text[i..].iter().find(|c| !c.is_whitespace());
        if next.is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        out.push_str(&plain(&number, marks)?);
    }
    Some(out)
}

/// Un número copiado de cualquier sitio, con punto y sin separar los miles.
fn plain(number: &str, marks: Marks) -> Option<String> {
    let last = number.rfind(['.', ',']);
    let Some(last) = last else { return Some(number.into()) };
    let sign = number[last..].chars().next()?;
    let other = if sign == '.' { ',' } else { '.' };
    let (whole, part) = (&number[..last], &number[last + 1..]);
    let grouped = |text: &str, by: char| {
        let mut all = text.split(by);
        all.next().is_some_and(|f| (1..=3).contains(&f.len())) && all.all(|g| g.len() == 3)
    };
    if whole.contains(sign) {
        return (!number.contains(other) && grouped(number, sign)).then(|| number.replace(sign, ""));
    }
    if whole.contains(other) {
        return grouped(whole, other).then(|| format!("{}.{part}", whole.replace(other, "")));
    }
    let thousands = sign != marks.point && grouped(number, sign) && !whole.starts_with('0');
    Some(if thousands { format!("{whole}{part}") } else { format!("{whole}.{part}") })
}

/// Es algo más que un número escrito.
fn is_operation(pieces: &[Piece]) -> bool {
    use Piece::*;
    pieces.iter().any(|p| matches!(p, Op(_) | Post(_) | Func(_) | Pi | E | X))
}

/// Con qué números se opera.
#[derive(Clone, Copy)]
struct Rules {
    angle: Angle,
    bits: Option<Bits>,
}

fn eval(pieces: &[Piece], rules: Rules) -> Result<Num, Wrong> {
    read(pieces, &mut Exact { rules, carry: false })
}

/// Lee una operación y se la va dando, en su orden, a quien haga las cuentas.
fn read<W: Worker>(pieces: &[Piece], by: &mut W) -> Result<W::Value, Wrong> {
    let mut r = Reader { pieces, i: 0, by };
    let out = r.read(0)?;
    if r.i < pieces.len() { Err(Wrong::Unfinished) } else { Ok(out.value) }
}

/// Quien hace las cuentas de una línea según se lee.
pub(crate) trait Worker {
    type Value: Copy;
    fn number(&mut self, n: Num) -> Self::Value;
    /// Unas cifras escritas en la base que se esté usando, si no es decimal.
    fn whole(&mut self, _: &[Piece]) -> Option<Self::Value> {
        None
    }
    fn x(&mut self) -> Option<Self::Value> {
        None
    }
    fn minus(&mut self, n: Self::Value) -> Self::Value;
    fn binary(&mut self, op: Op, a: Self::Value, b: Self::Value) -> Result<Self::Value, Fault>;
    fn post(&mut self, p: Post, n: Self::Value) -> Result<Self::Value, Fault>;
    fn function(&mut self, f: Func, n: Self::Value) -> Result<Self::Value, Fault>;
}

/// Con todas las cifras, o con enteros de tantos bits.
struct Exact {
    rules: Rules,
    /// El bit que se salió la última vez que se giró con él.
    carry: bool,
}

impl Worker for Exact {
    type Value = Num;

    fn number(&mut self, n: Num) -> Num {
        n
    }
    fn whole(&mut self, digits: &[Piece]) -> Option<Num> {
        self.rules.bits.map(|b| Num::int(b.wrap(whole(digits, b.base) as i128)))
    }
    fn minus(&mut self, n: Num) -> Num {
        self.rules.bits.map_or(-n, |b| b.fit(-n))
    }
    fn binary(&mut self, op: Op, a: Num, b: Num) -> Out {
        let Some(bits) = self.rules.bits else { return binary(op, a, b) };
        let whole = |n: Num| bits.wrap(n.whole().unwrap_or(0));
        bits.binary(op, whole(a), whole(b)).map(Num::int)
    }
    fn post(&mut self, p: Post, n: Num) -> Out {
        post(p, n)
    }
    fn function(&mut self, f: Func, n: Num) -> Out {
        match self.rules.bits {
            Some(b) => b.function(f, b.wrap(n.whole().unwrap_or(0)), &mut self.carry).map(Num::int),
            None => function(f, n, self.rules.angle),
        }
    }
}

struct Reader<'a, W> {
    pieces: &'a [Piece],
    i: usize,
    by: &'a mut W,
}

/// Lo que vale un trozo. 10 % vale 0,1, pero sumado a otro número es el 10 % de ese número.
#[derive(Clone, Copy)]
struct Part<V> {
    value: V,
    percent: bool,
}

/// Lo que manda el signo de delante: menos que elevar, y −2^2 es −4.
const MINUS: u8 = 5;

/// Lo que manda cada operación: 2 + 3 × 4 es 14. La que manda más se hace antes.
fn rank(op: Op) -> u8 {
    match op {
        Op::Or | Op::Xor => 1,
        Op::And | Op::Nand | Op::Nor => 2,
        Op::Add | Op::Sub => 3,
        Op::Mul | Op::Div | Op::Mod | Op::Shl | Op::Shr | Op::ShrLogical => 4,
        Op::Root | Op::Log => 6,
        Op::Pow => 7,
    }
}

impl<W: Worker> Reader<'_, W> {
    fn read(&mut self, least: u8) -> Result<Part<W::Value>, Wrong> {
        let first = self.first()?;
        self.follow(first, least)
    }

    /// Un número con las operaciones que le siguen, si mandan al menos tanto como se dice.
    fn follow(&mut self, mut left: Part<W::Value>, least: u8) -> Result<Part<W::Value>, Wrong> {
        while let Some(p) = self.pieces.get(self.i).copied() {
            let op = match p {
                Piece::Post(p) => {
                    self.i += 1;
                    left = Part { value: self.by.post(p, left.value)?, percent: p == Post::Percent };
                    continue;
                }
                Piece::Op(op) => op,
                p if closes(p) => break,
                _ => return Err(Wrong::Unfinished),
            };
            if rank(op) < least {
                break;
            }
            self.i += usize::from(p == Piece::Op(op));
            // 2^3^2 es 2^(3^2), y −2^2, −(2^2).
            let right = self.read(rank(op) + u8::from(op != Op::Pow))?;
            let part = right.percent && matches!(op, Op::Add | Op::Sub);
            let by = if part { self.by.binary(Op::Mul, left.value, right.value)? } else { right.value };
            left = Part { value: self.by.binary(op, left.value, by)?, percent: false };
        }
        Ok(left)
    }

    fn first(&mut self) -> Result<Part<W::Value>, Wrong> {
        let p = self.pieces.get(self.i).copied().ok_or(Wrong::Unfinished)?;
        self.i += 1;
        let value = match p {
            Piece::Neg => return self.minus(),
            Piece::Open => {
                let first = self.first()?;
                return self.inside(first);
            }
            Piece::Minus => {
                let first = self.minus()?;
                return self.inside(first);
            }
            Piece::Func(f) => {
                let first = self.first()?;
                let mut of = self.inside(first)?.value;
                if is_power(f) {
                    // 10^(3)² es 10^9, como se lee.
                    of = self.follow(Part { value: of, percent: false }, rank(Op::Pow))?.value;
                }
                self.by.function(f, of)?
            }
            Piece::Value(v) => self.by.number(v),
            Piece::Pi => self.by.number(Num::PI),
            Piece::E => self.by.number(Num::E),
            Piece::X => self.by.x().ok_or(Wrong::Unfinished)?,
            Piece::Digit(_) | Piece::Point => {
                let r = run(self.pieces, self.i).unwrap_or(self.i..self.i);
                self.i = r.end;
                match self.by.whole(&self.pieces[r.clone()]) {
                    Some(n) => n,
                    None => self.by.number(number(&self.pieces[r]).ok_or(Wrong::Unfinished)?),
                }
            }
            _ => return Err(Wrong::Unfinished),
        };
        Ok(Part { value, percent: false })
    }

    fn minus(&mut self) -> Result<Part<W::Value>, Wrong> {
        let of = self.read(MINUS)?;
        Ok(Part { value: self.by.minus(of.value), ..of })
    }

    /// Lo que hay hasta que se cierra, o hasta el final.
    fn inside(&mut self, first: Part<W::Value>) -> Result<Part<W::Value>, Wrong> {
        let all = self.follow(first, 0)?;
        self.i += usize::from(self.i < self.pieces.len());
        Ok(all)
    }
}

fn number(pieces: &[Piece]) -> Option<Num> {
    let mut text: String = pieces
        .iter()
        .map(|p| match p {
            Piece::Digit(d) => char::from(b'0' + d),
            Piece::Point => '.',
            Piece::Exp => 'e',
            _ => '-',
        })
        .collect();
    if text.ends_with(['e', '-']) {
        text.push('0');
    }
    Num::parse(&text)
}

fn binary(op: Op, a: Num, b: Num) -> Out {
    match op {
        Op::Add => (a + b).fit(),
        Op::Sub => (a - b).fit(),
        Op::Mul => (a * b).fit(),
        Op::Div => a.over(b),
        Op::Mod => a.modulo(b),
        Op::Pow => a.pow(b),
        Op::Root => a.root(b),
        Op::Log => a.log(b),
        _ => Err(Fault::Undefined),
    }
}

fn post(p: Post, n: Num) -> Out {
    match p {
        Post::Percent => (n * Num::parse("0.01").unwrap_or(Num::ZERO)).fit(),
        Post::Square => (n * n).fit(),
        Post::Cube => (n * n * n).fit(),
        Post::Inverse => Num::ONE.over(n),
        Post::Factorial => n.factorial(),
    }
}

fn function(f: Func, n: Num, unit: Angle) -> Out {
    match f {
        Func::Sqrt => n.sqrt(),
        Func::Cbrt => n.cbrt(),
        Func::Ln => n.ln(),
        Func::Log => n.log10(),
        Func::Exp => n.exp(),
        Func::Ten => Num::int(10).pow(n),
        Func::Two => Num::int(2).pow(n),
        Func::Abs => Ok(n.abs()),
        Func::Floor => Ok(n.floor()),
        Func::Ceil => Ok(n.ceil()),
        Func::ToDms => n.to_dms(),
        Func::FromDms => n.from_dms(),
        Func::Trig { of, inverse, hyperbolic } => {
            // Secante, cosecante y cotangente son las otras tres del revés.
            let flip = matches!(of, Trig::Sec | Trig::Csc | Trig::Cot);
            let turned = |n: Num| if flip { Num::ONE.over(n) } else { Ok(n) };
            if inverse && of == Trig::Cot && !hyperbolic && n.is_zero() {
                return n.acos(unit);
            }
            let n = if inverse { turned(n)? } else { n };
            let out = match (of, inverse, hyperbolic) {
                (Trig::Sin | Trig::Csc, false, false) => n.sin(unit),
                (Trig::Cos | Trig::Sec, false, false) => n.cos(unit),
                (Trig::Tan, false, false) => n.tan(unit),
                // Donde la tangente no tiene valor, la cotangente es cero.
                (Trig::Cot, false, false) => return n.cos(unit)?.over(n.sin(unit)?),
                (Trig::Sin | Trig::Csc, true, false) => n.asin(unit),
                (Trig::Cos | Trig::Sec, true, false) => n.acos(unit),
                (Trig::Tan | Trig::Cot, true, false) => n.atan(unit),
                (Trig::Sin | Trig::Csc, false, true) => n.sinh(),
                (Trig::Cos | Trig::Sec, false, true) => n.cosh(),
                (Trig::Tan | Trig::Cot, false, true) => n.tanh(),
                (Trig::Sin | Trig::Csc, true, true) => n.asinh(),
                (Trig::Cos | Trig::Sec, true, true) => n.acosh(),
                (Trig::Tan | Trig::Cot, true, true) => n.atanh(),
            }?;
            if inverse { Ok(out) } else { turned(out) }
        }
        _ => Err(Fault::Undefined),
    }
}

impl Format {
    pub fn number(&self, n: Num) -> String {
        match self.bits {
            Some(b) => b.text(b.wrap(n.whole().unwrap_or(0)), self.marks.group),
            None => self.marks.dress(&n.text(self.digits, self.style)),
        }
    }

    /// Un número para otro programa: con las cifras seguidas y el menos de los teclados.
    pub fn plain(&self, n: Num) -> String {
        let marks = Marks { group: None, ..self.marks };
        Format { marks, ..*self }.number(n).replace('−', "-").replace(' ', "")
    }

    /// Cómo se lee, y dónde cae cada pulsación en el texto.
    pub fn line(&self, pieces: &[Piece]) -> (String, Vec<usize>) {
        let marks = self.marks;
        let (gap, group) = match self.bits {
            Some(b) if b.base != Base::Dec => (Some(' '), b.base.group()),
            _ => (marks.group, 3),
        };
        let say = |es: &'static str, en: &'static str| if self.spanish { es } else { en };
        // El signo de lo primero no necesita paréntesis, si es de una sola cosa y no se eleva a nada.
        let raised = |i: usize| matches!(pieces.get(i), Some(Piece::Post(_) | Piece::Op(Op::Pow | Op::Root | Op::Log)));
        let bare = pieces
            .first()
            .filter(|p| **p == Piece::Minus)
            .and_then(|_| closing(pieces, 0))
            .filter(|end| operand(pieces, *end) == Some(1..*end) && !raised(end + 1));
        let mut out = String::new();
        let mut places = vec![0];
        let mut i = 0;
        while i < pieces.len() {
            if in_number(pieces, i) {
                let r = run(pieces, i).unwrap_or(i..i + 1);
                let whole = pieces[r.clone()].iter().take_while(|p| matches!(p, Piece::Digit(_))).count();
                for (n, p) in pieces[r.clone()].iter().enumerate() {
                    match p {
                        Piece::Digit(d) => {
                            if let Some(g) = gap.filter(|_| n > 0 && n < whole && (whole - n) % group == 0) {
                                out.push(g);
                            }
                            out.push(figure(*d));
                        }
                        Piece::Point => out.push(marks.point),
                        Piece::Exp if pieces.get(r.start + n + 1) == Some(&Piece::Neg) => out.push('e'),
                        Piece::Exp => out.push_str("e+"),
                        _ => out.push('−'),
                    }
                    places.push(out.len());
                }
                i = r.end;
                continue;
            }
            let trig;
            let text = match pieces[i] {
                Piece::Value(v) => {
                    let text = self.number(v);
                    let apart = text.starts_with('−') && (i > 0 || raised(1));
                    trig = if apart { format!("({text})") } else { text };
                    &trig
                }
                Piece::Pi => "π",
                Piece::E => "e",
                Piece::X => "x",
                Piece::Neg => "−",
                Piece::Open => "(",
                Piece::Close => ")",
                Piece::Minus => {
                    if bare.is_some() && i == 0 {
                        "−"
                    } else {
                        "(−"
                    }
                }
                Piece::MinusEnd => {
                    if bare == Some(i) {
                        ""
                    } else {
                        ")"
                    }
                }
                Piece::Letter(c) => {
                    trig = c.to_string();
                    &trig
                }
                Piece::Op(op) => match op {
                    Op::Add => " + ",
                    Op::Sub => " − ",
                    Op::Mul if self.x => "·",
                    Op::Mul => " × ",
                    Op::Div => " ÷ ",
                    Op::Mod => " mod ",
                    Op::Pow => "^",
                    Op::Root => " ʸ√ ",
                    Op::Log => " logᵧ ",
                    Op::And => " AND ",
                    Op::Or => " OR ",
                    Op::Xor => " XOR ",
                    Op::Nand => " NAND ",
                    Op::Nor => " NOR ",
                    Op::Shl => " << ",
                    Op::Shr => " >> ",
                    Op::ShrLogical => " >>> ",
                },
                Piece::Post(p) => match p {
                    Post::Percent => "%",
                    Post::Square => "²",
                    Post::Cube => "³",
                    Post::Inverse => "⁻¹",
                    Post::Factorial => "!",
                },
                Piece::Func(f) => match f {
                    Func::Sqrt => "√(",
                    Func::Cbrt => "∛(",
                    Func::Ln => "ln(",
                    Func::Log => "log(",
                    Func::Exp => "e^(",
                    Func::Ten => "10^(",
                    Func::Two => "2^(",
                    Func::Abs => "abs(",
                    Func::Floor => say("piso(", "floor("),
                    Func::Ceil => say("techo(", "ceil("),
                    Func::ToDms => say("gms(", "dms("),
                    Func::FromDms => say("grados(", "deg("),
                    Func::Not => "NOT(",
                    Func::RotateLeft => "RoL(",
                    Func::RotateRight => "RoR(",
                    Func::CarryLeft => "RoLC(",
                    Func::CarryRight => "RoRC(",
                    Func::Trig { of, inverse, hyperbolic } => {
                        let name = match of {
                            Trig::Sin => say("sen", "sin"),
                            Trig::Cos => "cos",
                            Trig::Tan => "tan",
                            Trig::Sec => "sec",
                            Trig::Csc => "csc",
                            Trig::Cot => "cot",
                        };
                        trig =
                            format!("{name}{}{}(", if hyperbolic { "h" } else { "" }, if inverse { "⁻¹" } else { "" });
                        &trig
                    }
                },
                Piece::Digit(_) | Piece::Point | Piece::Exp => "",
            };
            out.push_str(text);
            places.push(out.len());
            i += 1;
        }
        (out, places)
    }
}

impl Marks {
    /// Un número escrito con punto, como se escribe aquí.
    pub fn dress(self, text: &str) -> String {
        let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("−", r));
        let whole = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let mut out = String::from(sign);
        for (i, c) in rest.char_indices() {
            if let Some(g) = self.group.filter(|_| i > 0 && i < whole && (whole - i) % 3 == 0) {
                out.push(g);
            }
            out.push(match c {
                '.' => self.point,
                '-' => '−',
                c => c,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::Base;
    use crate::math::Angle;

    const ES: Marks = Marks { point: ',', group: Some('.') };

    /// Lo que se pulsa: botones por su nombre, separados por espacios, y lo demás, letra a letra.
    fn go(c: &mut Calc, what: &str) {
        let trig = |of, inverse, hyperbolic| Key::Func(Func::Trig { of, inverse, hyperbolic });
        for word in what.split(' ') {
            let key = match word {
                "√" => Key::Func(Func::Sqrt),
                "∛" => Key::Func(Func::Cbrt),
                "SEN" => trig(Trig::Sin, false, false),
                "ASEN" => trig(Trig::Sin, true, false),
                "LN" => Key::Func(Func::Ln),
                "10ˣ" => Key::Func(Func::Ten),
                "RAÍZ" => Key::Op(Op::Root),
                "LOGB" => Key::Op(Op::Log),
                "1/x" => Key::Post(Post::Inverse),
                "±" => Key::Sign,
                "EXP" => Key::Exp,
                "⌫" => Key::Back,
                "SUPR" => Key::Delete,
                "CE" => Key::ClearEntry,
                "C" => Key::Clear,
                "←" => Key::Left,
                "→" => Key::Right,
                "INICIO" => Key::Home,
                "FIN" => Key::End,
                typed => {
                    for ch in typed.chars() {
                        assert!(c.typed(ch), "«{ch}» en «{what}»");
                    }
                    continue;
                }
            };
            c.press(key);
        }
    }

    fn c(what: &str) -> Calc {
        let mut c = Calc::new(16);
        go(&mut c, what);
        c
    }

    fn text(c: &Calc) -> String {
        c.format(ES, true).line(c.line().0).0
    }

    /// Lo que se ve: lo escrito, y el resultado, de antes de «=» o de después.
    fn seen(what: &str) -> (String, String) {
        shown(&c(what))
    }

    fn shown(c: &Calc) -> (String, String) {
        let number = |n: Num| c.format(ES, true).number(n);
        let out = match c.out() {
            Some(Ok(n)) => format!("= {}", number(n)),
            Some(Err(e)) => format!("{e:?}"),
            None => c.preview().map(number).unwrap_or_default(),
        };
        (text(c), out)
    }

    #[track_caller]
    fn all(cases: &[(&str, &str, &str)]) {
        let bad: Vec<String> = cases
            .iter()
            .map(|(keys, line, out)| (keys, seen(keys), (line.to_string(), out.to_string())))
            .filter(|(_, got, want)| got != want)
            .map(|(keys, got, want)| format!("«{keys}»: {got:?} y no {want:?}"))
            .collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// En las gráficas la x es un número más, que no se sabe cuál es.
    #[test]
    fn con_una_x() {
        for (keys, line) in [
            ("x", "x"),
            ("2x+1", "2·x + 1"),
            ("x2", "x·2"),
            ("x^2-3x", "x^2 − 3·x"),
            ("x²", "x²"),
            ("3/x", "3 ÷ x"),
            ("xx", "x·x"),
            ("(x+1)(x-1)", "(x + 1)·(x − 1)"),
            ("sen(x)", "sen(x)"),
            ("senx", "sen(x"),
            ("exp(x)", "e^(x)"),
            ("ex+1", "e·x + 1"),
            ("2pix", "2·π·x"),
            ("x √", "√(x)"),
            ("x ±", "−x"),
            ("x 1/x", "x⁻¹"),
            ("2x ⌫", "2·"),
            ("3e-x", "3·e − x"),
        ] {
            let mut c = Calc::with_x(16);
            go(&mut c, keys);
            assert_eq!(text(&c), line, "{keys}");
            // Con una x no hay nada que calcular.
            assert_eq!(c.value().is_none(), line.contains('x'), "{keys}");
        }
        // Fuera de ellas multiplica, y no hay manera de escribir otra.
        all(&[("3x4", "3 × 4", "12"), ("2ex", "2ex", "")]);
        let mut c = Calc::new(16);
        c.press(Key::X);
        assert_eq!(text(&c), "");
    }

    #[test]
    fn se_ve_la_operacion_entera_y_lo_que_vale() {
        all(&[
            ("", "", ""),
            ("5", "5", ""),
            ("5+", "5 + ", ""),
            ("5+3", "5 + 3", "8"),
            ("5+3=", "5 + 3", "= 8"),
            ("2+3*4", "2 + 3 × 4", "14"),
            ("2+3*", "2 + 3 × ", "5"),
            ("12.5/4", "12,5 ÷ 4", "3,125"),
            ("5=", "5", "= 5"),
        ]);
    }

    #[test]
    fn manda_la_prioridad_de_siempre() {
        all(&[
            ("(2+3)*4=", "(2 + 3) × 4", "= 20"),
            ("10-4-3=", "10 − 4 − 3", "= 3"),
            ("100/10/2=", "100 ÷ 10 ÷ 2", "= 5"),
            ("2^3^2=", "2^3^2", "= 512"),
            ("-2^2=", "−2^2", "= −4"),
            ("2^-2=", "2^−2", "= 0,25"),
            ("2*-3=", "2 × −3", "= −6"),
            ("7mod3=", "7 mod 3", "= 1"),
            ("32 RAÍZ 5+1=", "32 ʸ√ 5 + 1", "= 3"),
            ("8 LOGB 2*2=", "8 logᵧ 2 × 2", "= 6"),
            ("64 RAÍZ 3^1=", "64 ʸ√ 3^1", "= 4"),
            ("2^6 RAÍZ 3=", "2^6 ʸ√ 3", "= 4"),
            ("2(3+4)=", "2 × (3 + 4)", "= 14"),
            ("(1+2)(3+4)=", "(1 + 2) × (3 + 4)", "= 21"),
            ("(2+3)4=", "(2 + 3) × 4", "= 20"),
            ("3²+4²=", "3² + 4²", "= 25"),
            ("2³!=", "2³!", "= 40.320"),
            ("4 1/x =", "4⁻¹", "= 0,25"),
        ]);
    }

    #[test]
    fn el_tanto_por_ciento_es_de_lo_que_hay_delante() {
        all(&[
            ("100+10%=", "100 + 10%", "= 110"),
            ("200-25%=", "200 − 25%", "= 150"),
            ("50+50+10%=", "50 + 50 + 10%", "= 110"),
            ("200*10%=", "200 × 10%", "= 20"),
            ("10%=", "10%", "= 0,1"),
            ("100+10%*2=", "100 + 10% × 2", "= 100,2"),
            ("(5+5)%", "(5 + 5)%", "0,1"),
            ("200+10% ±", "200 + (−10%)", "180"),
            ("200+(10%)", "200 + (10%)", "220"),
        ]);
    }

    #[test]
    fn otra_vez_igual_repite_lo_ultimo() {
        all(&[
            ("5+3==", "8 + 3", "= 11"),
            ("5+3===", "11 + 3", "= 14"),
            ("2+3*4==", "14 × 4", "= 56"),
            ("(1+2)=", "(1 + 2)", "= 3"),
            ("(1+2)==", "(1 + 2)", "= 3"),
            // Como en la de Windows: 5 × = es 5 × 5.
            ("5*=", "5 × 5", "= 25"),
            ("5*==", "25 × 5", "= 125"),
            ("2+3*=", "2 + 3 × 3", "= 11"),
        ]);
    }

    #[test]
    fn despues_de_igual_se_sigue_con_el_resultado_o_se_empieza() {
        all(&[
            ("5+3=*2", "8 × 2", "16"),
            ("5+3=7", "7", ""),
            ("5+3=.5", "0,5", ""),
            ("5+3=(", "(", ""),
            // Con todas sus cifras, no con las que se ven.
            ("1/3=*3=", "0,3333333333333333 × 3", "= 1"),
            ("16= √", "√(16)", "4"),
            ("3=²", "3²", "9"),
            ("5+3= ±", "−8", ""),
            ("3-5=^2", "(−2)^2", "4"),
            ("3-5=²", "(−2)²", "4"),
            ("3-5=+1", "−2 + 1", "−1"),
            // Borrar vuelve a la operación, para corregirla.
            ("5+3= ⌫", "5 + 3", "8"),
            ("5+3= ⌫ ⌫ 4", "5 + 4", "9"),
            ("5+3= ←", "5 + 3", "8"),
            ("5+3= C", "", ""),
        ]);
    }

    #[test]
    fn un_boton_de_funcion_va_con_el_numero_que_hay() {
        all(&[
            ("9 √", "√(9)", "3"),
            ("√ 9", "√(9", "3"),
            ("√ 9 = ", "√(9)", "= 3"),
            ("5* √ 9=", "5 × √(9)", "= 15"),
            ("2+9 √", "2 + √(9)", "5"),
            ("16 √ √", "√(√(16))", "2"),
            ("(5+4) √", "√(5 + 4)", "3"),
            ("30 SEN", "sen(30)", "0,5"),
            ("0.5 ASEN", "sen⁻¹(0,5)", "30"),
            ("3 10ˣ", "10^(3)", "1.000"),
            // Lo que se le haga a 10^(3) va a todo, y no al 3: por eso el paréntesis.
            ("3 10ˣ ²", "(10^(3))²", "1.000.000"),
            ("3 10ˣ ^2", "(10^(3))^2", "1.000.000"),
            ("10^(3)²", "10^(3)²", "1.000.000.000"),
            ("√ 9)+1", "√(9) + 1", "4"),
        ]);
    }

    #[test]
    fn se_escribe_tambien_con_letras() {
        all(&[
            ("sen(30)=", "sen(30)", "= 0,5"),
            ("sin30", "sen(30", "0,5"),
            ("se", "se", ""),
            ("raiz(16)+1", "√(16) + 1", "5"),
            ("RAÍZ(16)", "√(16)", "4"),
            ("log(1000)", "log(1.000)", "3"),
            ("ln(e)", "ln(e)", "1"),
            ("2pi", "2pi", "6,283185307179586"),
            ("2pi+1", "2 × π + 1", "7,283185307179586"),
            ("2pi=", "2 × π", "= 6,283185307179586"),
            ("asen(1)", "sen⁻¹(1)", "90"),
            ("senh(0)", "senh(0)", "0"),
            ("cosh(0)", "cosh(0)", "1"),
            ("piso(2.7)", "piso(2,7)", "2"),
            ("abs(-3)", "abs(−3)", "3"),
            ("2e3", "2e+3", ""),
            ("2e-3+1", "2e−3 + 1", "1,002"),
            ("2e", "2e", "5,43656365691809"),
            ("2e*3", "2 × e × 3", "16,30969097075427"),
            ("nada(3)", "nada(3)", ""),
            ("5x3", "5 × 3", "15"),
            ("arcsen(1)", "sen⁻¹(1)", "90"),
        ]);
        let mut bad = c("nada+3");
        bad.press(Key::Equals);
        assert!(bad.out().is_none(), "no se sabe lo que es");
    }

    #[test]
    fn el_signo_cambia_el_numero_y_no_la_operacion() {
        all(&[
            ("5 ±", "−5", ""),
            ("5 ± ±", "5", ""),
            ("3+4 ±", "3 + (−4)", "−1"),
            ("3+4 ± ±", "3 + 4", "7"),
            // Se sigue escribiendo el mismo número.
            ("3 ± 5", "−35", ""),
            ("3 ± .5+1", "−3,5 + 1", "−2,5"),
            ("3 ± ²", "(−3)²", "9"),
            ("3 ± ^2", "(−3)^2", "9"),
            ("35 ± ⌫", "−3", ""),
            ("35 ± ⌫ ⌫", "", ""),
            ("(1+2) ±", "−(1 + 2)", "−3"),
            ("2* ±", "2 × −", ""),
            ("5*3 ±", "5 × (−3)", "−15"),
            ("-3 ±", "3", ""),
            ("(1+2) ± ⌫", "(1 + 2)", "3"),
            // Dentro de lo que se ha cambiado de signo se puede operar, y vale lo que se lee.
            ("3 ± ← +1", "(−3 + 1)", "−2"),
            ("3 ± ← *2", "(−3 × 2)", "−6"),
            ("1.5 EXP 5 ±", "1,5e−5", ""),
            ("1.5 EXP 5 ± ±", "1,5e+5", ""),
        ]);
    }

    #[test]
    fn se_borra_de_una_en_una_o_el_numero_entero() {
        all(&[
            ("123 ⌫", "12", ""),
            ("5+ ⌫", "5", ""),
            ("5 ⌫ ⌫", "", ""),
            ("30 SEN ⌫", "sen(30", "0,5"),
            ("sen( ⌫", "", ""),
            ("5+32 CE", "5 + ", ""),
            ("5+ CE", "5 + ", ""),
            ("5+(1+2) CE", "5 + ", ""),
            ("5+3 C", "", ""),
            ("5+3= CE", "", ""),
        ]);
    }

    #[test]
    fn un_operador_detras_de_otro_lo_cambia() {
        all(&[
            ("5+*3", "5 × 3", "15"),
            ("5*-3", "5 × −3", "−15"),
            ("5*-+3", "5 + 3", "8"),
            ("5+-3", "5 − 3", "2"),
            ("*5", "0 × 5", "0"),
            ("-5+8", "−5 + 8", "3"),
            ("--5", "−5", ""),
            ("(*3", "(3", ""),
            ("(-3)*2", "(−3) × 2", "−6"),
        ]);
    }

    #[test]
    fn los_numeros_se_escriben_como_tocan() {
        all(&[
            ("007", "7", ""),
            ("0", "0", ""),
            ("0.05", "0,05", ""),
            (".5", "0,5", ""),
            ("1.2.3", "1,23", ""),
            ("1,5", "1,5", ""),
            ("1234567.8912", "1.234.567,8912", ""),
            // En Estándar caben 16 cifras.
            ("12345678901234567890", "1.234.567.890.123.456", ""),
            ("1.5 EXP 12345", "1,5e+1234", ""),
            ("EXP", "", ""),
        ]);
    }

    #[test]
    fn los_parentesis_que_faltan_se_cierran_solos() {
        all(&[
            ("(2+3", "(2 + 3", "5"),
            ("(2+3=", "(2 + 3)", "= 5"),
            ("2*(3+(4=", "2 × (3 + (4))", "= 14"),
            ("2)", "2", ""),
            ("(2+)3", "(2 + 3", "5"),
            ("()", "(", ""),
            // Uno que ya está cerrado no se cierra otra vez, aunque más adelante quede otro abierto.
            ("(7)*(5 ← ← ← ← )1", "(7) × 1 × (5", "35"),
            ("((7*5) ← ← ← )", "((7) × 5)", "35"),
        ]);
    }

    #[test]
    fn lo_que_no_tiene_resultado_lo_dice() {
        all(&[
            ("5/0", "5 ÷ 0", ""),
            ("5/0=", "5 ÷ 0", "ByZero"),
            ("0/0=", "0 ÷ 0", "Undefined"),
            ("1 ± √ =", "√(−1)", "Undefined"),
            ("5/0=3", "3", ""),
            ("5/0=+", "0 + ", ""),
            ("5/0= ⌫", "5 ÷ 0", ""),
            ("9^9^9=", "9^9^9", "Huge"),
        ]);
        let mut c = c("5/0=");
        c.press(Key::Equals);
        assert!(c.history.is_empty());
    }

    #[test]
    fn se_corrige_por_cualquier_sitio() {
        all(&[
            ("12+34 ← ← ← 5", "125 + 34", "159"),
            ("12+34 INICIO 9", "912 + 34", "946"),
            ("12+34 INICIO SUPR", "2 + 34", "36"),
            ("12+34 ← ← ⌫ *", "12 × 34", "408"),
            ("12 ← +", "1 + 2", "3"),
            ("(3) INICIO 2", "2 × (3)", "6"),
            // Entre dos valores siempre se ve el «×»: borrarlo solo pasa el cursor al otro lado.
            ("5*(3) ← ← ← ⌫", "5 × (3)", "15"),
            ("5*(3) ← ← ← ⌫ 6", "56 × (3)", "168"),
            ("12+34 INICIO FIN 5", "12 + 345", "357"),
            ("12+34 ← ← → 5", "12 + 354", "366"),
            // Un menos es una resta si tiene algo delante, y si no, un signo.
            ("-3 INICIO 5", "5 − 3", "2"),
            ("5*-3 ← ← ⌫", "5 − 3", "2"),
            ("5-3 INICIO SUPR", "−3", ""),
            ("5*2-3 ← ← ⌫", "5 × −3", "−15"),
            // Ni un cero delante, que en 0.702 se leería otra cosa.
            ("702 INICIO 0", "702", ""),
            ("702 INICIO 0,", "0,702", ""),
            ("1000 INICIO SUPR", "0", ""),
            // Un exponente a medias no se queda por ahí.
            ("12 EXP 5+6 ← ← ⌫", "12e+ + 6", "18"),
            ("12 EXP 5+6 ← ← ⌫ →", "12 + 6", "18"),
            ("12 EXP *2", "12 × 2", "24"),
            ("12 EXP ± =", "12", "= 12"),
        ]);
        assert_eq!(c("12+34 ← ←").line().1, 3);
    }

    /// Al borrar lo que hay entre dos números se juntan, y uno se puede partir por donde sea: siempre
    /// queda algo que se podría haber escrito.
    #[test]
    fn un_numero_tocado_por_en_medio_sigue_siendo_un_numero() {
        all(&[
            ("1.5*2.5 ← ← ← ⌫", "1,525", ""),
            ("1234567890123456*789 ← ← ← ⌫", "1.234.567.890.123.456", ""),
            ("0.001*1234567890123456 INICIO → → → → → SUPR", "0,001123456789012345", ""),
            ("2 EXP 123*456 ← ← ← ⌫", "2e+1234", ""),
            ("2 EXP 12*4 EXP 5 ← ← ← ⌫", "2e+1245", ""),
            ("2 EXP 12*4 EXP -5 ← ← ← ← ⌫", "2e+1245", ""),
            ("516183 ← ← ← ← ← EXP", "516.183", ""),
            ("51.5 ← ← ← EXP", "51,5", ""),
            ("5 EXP 10 ← ← ← .2", "5,2e+10", ""),
            ("5 EXP 10 .", "5e+10", ""),
            ("5 EXP 10 INICIO SUPR", "10", ""),
            ("7*5 EXP 10 ← ← ← ⌫", "7 × 10", "70"),
        ]);
    }

    /// De Científica a Estándar: lo que se escribió con más cifras de las que caben sigue valiendo lo mismo.
    #[test]
    fn con_menos_cifras_lo_escrito_no_cambia() {
        let mut c = Calc::new(32);
        go(&mut c, "1234567890.12345678901234567890-3.5 EXP 10*0.1");
        c.set_digits(16);
        assert_eq!(c.format(ES, true).line(c.line().0).0, "1.234.567.890,123457 − 3,5e+10 × 0,1");
        assert_eq!(c.line().1, c.line().0.len());
        go(&mut c, "=");
        c.digits = 32;
        assert_eq!(c.format(ES, true).number(c.value().unwrap()), "−2.265.432.109,8765432109876543211");
        // El cursor se queda en su sitio, y si estaba dentro del número, detrás.
        let mut c = Calc::new(32);
        go(&mut c, "12345678901234567890123+45 ← ←");
        c.set_digits(16);
        assert_eq!(c.line().1, 2);
        go(&mut c, "INICIO → 6");
        assert_eq!(c.format(ES, true).line(c.line().0).0, "6 + 45");
    }

    #[test]
    fn se_sabe_si_queda_algo_mas_que_el_numero() {
        for (what, part) in [("", false), ("12", false), ("12+", false), ("12+3", true), ("12+3 =", false)] {
            assert_eq!(c(what).partly(), part, "{what}");
        }
        assert!(c("(3 ±").partly() && c("√ 9").partly() && c("12+34 ← ← ←").partly());
        assert!(!c("3 ±").partly());
    }

    #[test]
    fn lo_que_se_copia_se_entiende_en_cualquier_sitio() {
        for (what, text) in [("1234567.5 ± =", "-1234567,5"), ("10 10ˣ ² ⌫ =", "10000000000"), ("2 EXP -30 =", "2e-30")]
        {
            let c = c(what);
            assert_eq!(c.format(ES, true).plain(c.value().unwrap()), text, "{what}");
        }
        let mut c = p(Base::Hex, 32, "A ± =");
        assert_eq!(c.format(ES, true).plain(c.value().unwrap()), "FFFFFFF6");
        c.set_bits(Bits { base: Base::Dec, width: 32 });
        assert_eq!(c.format(ES, true).plain(c.value().unwrap()), "-10");
    }

    #[test]
    fn se_pega_escrito_de_las_dos_maneras() {
        let pasted = |t: &str| {
            let mut c = Calc::new(16);
            c.paste(t, ES).then(|| text(&c))
        };
        for (given, shown) in [
            ("1234,56", "1.234,56"),
            ("1.234,56 + 1", "1.234,56 + 1"),
            ("1,234.56", "1.234,56"),
            ("1.234.567", "1.234.567"),
            ("1.500", "1.500"),
            ("3.14*2", "3,14 × 2"),
            ("$ 1.500", "1.500"),
            ("-5 × 3 ÷ 2", "−5 × 3 ÷ 2"),
            ("1,5e+16", "1,5e+16"),
            ("sen(30)", "sen(30)"),
            ("5 + 3 =", "5 + 3"),
            (" 42\r\n", "42"),
            ("1 234 567,8", "1.234.567,8"),
            ("0.125", "0,125"),
            ("√(16)+1", "√(16) + 1"),
            ("sen⁻¹(0,5) × 4⁻¹", "sen⁻¹(0,5) × 4⁻¹"),
            ("8 - -7", "8 − −7"),
            ("−−0,382", "−−0,382"),
        ] {
            assert_eq!(pasted(given).as_deref(), Some(shown), "{given}");
        }
        for wrong in ["", "hola", "C:\\Windows", "5 & 3", "2026-12-27T08:00", "1\n2\n3", "1.2.3", "="] {
            assert_eq!(pasted(wrong), None, "{wrong}");
        }
        // Lo que no vale no estropea lo que había.
        let mut c = c("5+");
        assert!(!c.paste("hola", ES) && c.paste("3", ES));
        assert_eq!(text(&c), "5 + 3");
    }

    #[test]
    fn la_memoria() {
        let mut c = c("5+3");
        c.store();
        go(&mut c, "C 2");
        c.add_to(0, false);
        assert_eq!(c.memory, [Num::int(10)]);
        c.add_to(0, true);
        assert_eq!(c.memory, [Num::int(8)]);
        c.store();
        assert_eq!(c.memory, [Num::int(2), Num::int(8)]);
        go(&mut c, "C 100-");
        c.press(Key::Value(c.memory[1]));
        assert_eq!((text(&c).as_str(), c.preview()), ("100 − 8", Some(Num::int(92))));
        // En lugar del número a medio escribir; y otra cifra empieza otro en lugar de él.
        go(&mut c, "C 100+7");
        c.press(Key::Value(c.memory[1]));
        assert_eq!(text(&c), "100 + 8");
        go(&mut c, "5");
        assert_eq!(text(&c), "100 + 5");
        c.press(Key::Value(c.memory[1]));
        // Sumar sin nada guardado lo guarda.
        c.memory.clear();
        c.add_to(0, true);
        assert_eq!(c.memory, [Num::int(-108)]);
        // Sin nada escrito no hay nada que guardar.
        go(&mut c, "C");
        c.store();
        assert_eq!(c.memory.len(), 1);
    }

    #[test]
    fn el_historial() {
        let mut c = c("5+3=*2=7=");
        let shown = |c: &Calc| -> Vec<String> {
            let f = |e: &Entry| Format { bits: e.bits, ..c.format(ES, true) };
            c.history.iter().map(|e| format!("{} = {}", f(e).line(&e.pieces).0, f(e).number(e.value))).collect()
        };
        // Un número suelto no es una operación.
        assert_eq!(shown(&c), ["8 × 2 = 16", "5 + 3 = 8"]);
        c.recall(1);
        assert_eq!((text(&c).as_str(), c.out()), ("5 + 3", Some(Ok(Num::int(8)))));
        go(&mut c, "+1=");
        assert_eq!(shown(&c)[0], "8 + 1 = 9");
        for _ in 0..200 {
            go(&mut c, "1+1=");
        }
        assert_eq!(c.history.len(), 100);
    }

    #[test]
    fn lo_que_vale_ahora() {
        for (keys, value) in
            [("", None), ("7", Some(7)), ("5+3", Some(8)), ("5+", Some(5)), ("5+3=", Some(8)), ("5/0=", None)]
        {
            assert_eq!(c(keys).value(), value.map(Num::int), "{keys}");
        }
    }

    #[test]
    fn cada_pulsacion_tiene_su_sitio_en_el_texto() {
        let c = c("1234.5+sen(30)");
        let (text, places) = c.format(ES, true).line(c.line().0);
        assert_eq!(text, "1.234,5 + sen(30)");
        let cut: Vec<&str> = places.windows(2).map(|w| &text[w[0]..w[1]]).collect();
        assert_eq!(cut, ["1", ".2", "3", "4", ",", "5", " + ", "sen(", "3", "0", ")"]);
        assert_eq!((places[0], *places.last().unwrap()), (0, text.len()));
    }

    #[test]
    fn aguanta_lo_que_le_echen() {
        // Paréntesis sin fin y textos larguísimos: ni se cierra ni tarda.
        let mut c = Calc::new(32);
        for _ in 0..10_000 {
            c.typed('(');
            c.typed('-');
        }
        assert!(c.line().0.len() <= 500);
        c.press(Key::Equals);
        let mut c = Calc::new(32);
        for i in 0..5000 {
            c.typed(char::from(b'0' + (i % 10) as u8));
            c.typed(if i % 2 == 0 { '+' } else { '^' });
            c.preview();
        }
    }

    /// Teclas al azar, siempre las mismas. Lo que se ve, pegado en otra, vale lo mismo: nunca se lee
    /// una cosa y se calcula otra.
    #[test]
    fn lo_que_se_ve_es_lo_que_se_calcula() {
        let mut seed = 7u64;
        let mut roll = move |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let buttons = [
            Key::Sign,
            Key::Back,
            Key::Delete,
            Key::ClearEntry,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::Exp,
            Key::Equals,
            Key::Func(Func::Sqrt),
            Key::Func(Func::Ten),
            Key::Func(Func::Not),
            Key::Func(Func::CarryLeft),
            Key::Op(Op::Root),
            Key::Op(Op::Log),
            Key::Op(Op::ShrLogical),
            Key::Value(Num::int(-7)),
        ];
        for whole in [false, true] {
            let mut words: Vec<&str> = "0 1 2 3 4 5 6 7 8 9 0 1 2 3 + - * / ^ % ( ) =".split(' ').collect();
            words.extend(if whole {
                "a b c d f & | ~ < > xor nand rol(".split(' ')
            } else {
                ". , ! ² √ sen( ln( log( abs( piso( pi e mod asen( x".split(' ')
            });
            let mut c = Calc::new(16);
            let mut seen = 0;
            for step in 0..40_000 {
                match roll(4) {
                    _ if step % 40 == 0 => c.press(Key::Clear),
                    _ if whole && step % 25 == 0 => {
                        c.set_bits(Bits { base: Base::ALL[roll(4)], width: 8 << roll(4) });
                        c.toggle(roll(64) as u32);
                    }
                    _ if step % 25 == 0 => c.angle = [Angle::Degrees, Angle::Radians, Angle::Gradians][roll(3)],
                    0 => c.press(buttons[roll(buttons.len())]),
                    _ => words[roll(words.len())].chars().for_each(|ch| {
                        c.typed(ch);
                    }),
                }
                let (pieces, at) = c.line();
                assert!(at <= pieces.len());
                let (text, places) = c.format(ES, true).line(pieces);
                assert!(places.len() == pieces.len() + 1 && places.iter().all(|p| text.is_char_boundary(*p)), "{text}");
                let mut depth = 0;
                let mut closed = |p: &Piece| {
                    depth += i32::from(opens(*p)) - i32::from(closes(*p));
                    depth >= 0
                };
                assert!(pieces.iter().all(&mut closed), "sobra un paréntesis: {text}");
                // Un exponente a medio escribir, con su signo o sin él.
                let half = |i: usize| {
                    let then = i + 1 + (pieces.get(i + 1) == Some(&Piece::Neg)) as usize;
                    pieces[i] == Piece::Exp && !matches!(pieces.get(then), Some(Piece::Digit(_)))
                };
                let half = (0..pieces.len()).any(half);
                // Un resultado se opera con todas sus cifras y sabiendo si es exacto, y no solo con lo
                // que se ve.
                let hidden = |p: &Piece| match p {
                    Piece::Value(v) => !v.is_exact() || Num::parse(&v.text(16, Style::Auto)) != Some(*v),
                    _ => false,
                };
                let half = half || pieces.iter().any(hidden);
                let complete = pieces.last().is_some_and(|p| ends(*p)) && c.letters_in() == 0 && !half;
                let Some(value) = c.preview().filter(|_| complete) else { continue };
                let mut other = Calc::new(16);
                (other.bits, other.angle) = (c.bits, c.angle);
                assert!(other.paste(&text, ES), "{text}");
                let again = other.preview().map(|n| n.text(12, Style::Auto));
                assert_eq!(again, Some(value.text(12, Style::Auto)), "{text}");
                seen += 1;
            }
            assert!(seen > 3000, "{seen}");
        }
    }

    fn bits(base: Base, width: u32) -> Bits {
        Bits { base, width }
    }

    fn p(base: Base, width: u32, what: &str) -> Calc {
        let mut c = Calc::new(16);
        c.set_bits(bits(base, width));
        go(&mut c, what);
        c
    }

    #[track_caller]
    fn all_in(base: Base, width: u32, cases: &[(&str, &str, &str)]) {
        let bad: Vec<String> = cases
            .iter()
            .map(|(keys, line, out)| (keys, shown(&p(base, width, keys)), (line.to_string(), out.to_string())))
            .filter(|(_, got, want)| got != want)
            .map(|(keys, got, want)| format!("«{keys}»: {got:?} y no {want:?}"))
            .collect();
        assert!(bad.is_empty(), "\n{}\n", bad.join("\n"));
    }

    #[test]
    fn en_programador_se_escribe_en_la_base_elegida() {
        all_in(
            Base::Hex,
            8,
            &[
                ("FF+1", "FF + 1", "0"),
                ("fff", "FF", ""),
                ("7F+1=", "7F + 1", "= 80"),
                ("0xF", "F", ""),
                ("F xor 1", "F XOR 1", "E"),
            ],
        );
        all_in(Base::Hex, 64, &[("deadbeef", "DEAD BEEF", ""), ("0-1", "0 − 1", "FFFF FFFF FFFF FFFF")]);
        all_in(
            Base::Dec,
            8,
            &[
                ("127+1", "127 + 1", "−128"),
                ("128", "12", ""),
                ("007", "7", ""),
                ("7/2=", "7 ÷ 2", "= 3"),
                ("5 ±", "−5", ""),
                ("-128+0", "−128 + 0", "−128"),
                ("-128 ±", "−128", ""),
                ("-129", "−12", ""),
                ("-128 INICIO SUPR", "12", ""),
                ("1-128", "1 − 12", "−11"),
                ("5/0=", "5 ÷ 0", "ByZero"),
                ("5+3==", "8 + 3", "= 11"),
            ],
        );
        all_in(Base::Bin, 64, &[("101+11", "101 + 11", "1000"), ("10101010", "1010 1010", "")]);
        all_in(Base::Oct, 64, &[("7+1", "7 + 1", "10"), ("1234567", "1 234 567", "")]);
        // Al borrar lo que había entre dos números se juntan, hasta donde caben sus cifras.
        all_in(
            Base::Dec,
            8,
            &[("1+27 ← ← ⌫", "127", ""), ("1+28 ← ← ⌫", "12", ""), ("3-1+28 ← ← ⌫ ←", "3 − 12", "−9")],
        );
        all_in(Base::Oct, 8, &[("1*221 ← ← ← ← SUPR", "122", "")]);
        all_in(Base::Dec, 8, &[("81q4 ← CE", "81", ""), ("1q27 ← ← ⌫", "127", "")]);
        // Unas letras a medio escribir no se convierten en cifras al cambiar de base.
        let mut c = p(Base::Dec, 8, "81+f1");
        c.set_bits(bits(Base::Hex, 8));
        assert_eq!(shown(&c), ("51 + 1".into(), "52".into()));
        // Lo que no hay en esa base, o no es entero, no se escribe.
        for (base, no) in [(Base::Bin, "2.,!²"), (Base::Oct, "8"), (Base::Dec, ".,²√")] {
            let mut c = p(base, 64, "1");
            assert!(no.chars().all(|ch| !c.typed(ch)), "{base:?}");
            for key in
                [Key::Digit(15), Key::Point, Key::Exp, Key::Pi, Key::E, Key::Post(Post::Square), Key::Func(Func::Sqrt)]
            {
                c.press(key);
            }
            assert_eq!(text(&c), "1", "{base:?}");
        }
    }

    #[test]
    fn en_programador_se_opera_bit_a_bit() {
        all_in(
            Base::Dec,
            64,
            &[
                ("12&10", "12 AND 10", "8"),
                ("12|10", "12 OR 10", "14"),
                ("12^10", "12 XOR 10", "6"),
                ("12and10", "12 AND 10", "8"),
                ("12 or 10", "12 OR 10", "14"),
                ("12nand10", "12 NAND 10", "−9"),
                ("12nor10", "12 NOR 10", "−15"),
                ("~5", "NOT(5", "−6"),
                ("not(5)", "NOT(5)", "−6"),
                ("1<4", "1 << 4", "16"),
                ("16>2", "16 >> 2", "4"),
                ("16lsh2rsh1", "16 << 2 >> 1", "32"),
                ("5%3", "5 mod 3", "2"),
                ("5mod3", "5 mod 3", "2"),
                // Lo que manda más: * antes que +, + antes que AND, y AND antes que OR.
                ("1|2&3", "1 OR 2 AND 3", "3"),
                ("4+1&6", "4 + 1 AND 6", "4"),
                ("1<2+1", "1 << 2 + 1", "5"),
                ("-1&255", "−1 AND 255", "255"),
            ],
        );
        let mut c = p(Base::Dec, 8, "5");
        c.press(Key::Func(Func::Not));
        assert_eq!(shown(&c), ("NOT(5)".into(), "−6".into()));
        // El bit que se sale al girar entra en el giro siguiente.
        let mut c = p(Base::Bin, 8, "10000000");
        c.press(Key::Func(Func::CarryLeft));
        assert_eq!(shown(&c), ("RoLC(1000 0000)".into(), "0".into()));
        c.press(Key::Func(Func::CarryLeft));
        assert_eq!(shown(&c), ("RoLC(RoLC(1000 0000))".into(), "1".into()));
    }

    #[test]
    fn cambiar_de_base_o_de_bits_reescribe_lo_que_hay() {
        let mut c = p(Base::Dec, 64, "255+1");
        c.set_bits(bits(Base::Hex, 64));
        assert_eq!((shown(&c), c.line().1), (("FF + 1".into(), "100".into()), 4));
        c.set_bits(bits(Base::Bin, 64));
        assert_eq!(shown(&c).0, "1111 1111 + 1");
        go(&mut c, "← ←");
        c.set_bits(bits(Base::Dec, 64));
        go(&mut c, "0");
        assert_eq!(shown(&c).0, "2.550 + 1", "el cursor sigue detrás del primero");

        let turn = |base, width, keys: &str, to: Bits| {
            let mut c = p(base, width, keys);
            c.set_bits(to);
            shown(&c)
        };
        let line = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(turn(Base::Hex, 8, "FF", bits(Base::Dec, 8)), line("−1", ""));
        assert_eq!(turn(Base::Dec, 8, "1 ±", bits(Base::Hex, 8)), line("FF", ""));
        assert_eq!(turn(Base::Hex, 8, "3+FF", bits(Base::Dec, 8)), line("3 + (−1)", "2"));
        // El más bajo no tiene opuesto: 128 no cabe en 8 bits.
        let mut c = p(Base::Hex, 8, "3+80");
        c.set_bits(bits(Base::Dec, 8));
        assert_eq!(shown(&c), line("3 + (−128)", "−125"));
        go(&mut c, "±");
        assert_eq!(shown(&c), line("3 + (−128)", "−125"));
        go(&mut c, "⌫");
        assert_eq!(shown(&c), line("3 + (−12)", "−9"));
        // Con más bits, lo escrito sigue igual; con menos, se queda en los que caben.
        assert_eq!(turn(Base::Hex, 8, "FF", bits(Base::Hex, 16)), line("FF", ""));
        assert_eq!(turn(Base::Hex, 16, "1FF", bits(Base::Hex, 8)), line("FF", ""));
        assert_eq!(turn(Base::Dec, 16, "300", bits(Base::Dec, 8)), line("44", ""));
        assert_eq!(turn(Base::Dec, 16, "200+100=", bits(Base::Dec, 8)), line("−56 + 100", "= 44"));
        assert_eq!(turn(Base::Dec, 16, "200 ±", bits(Base::Dec, 8)), line("56", ""));
        assert_eq!(turn(Base::Dec, 16, "-128+1", bits(Base::Dec, 8)), line("−128 + 1", "−127"));
        let mut c = p(Base::Dec, 64, "1234 ± ← ← ←");
        c.set_bits(bits(Base::Dec, 32));
        go(&mut c, "9");
        assert_eq!(shown(&c).0, "−12.934", "el cursor sigue en medio");
        assert_eq!(turn(Base::Dec, 8, "100+100=", bits(Base::Hex, 8)), line("64 + 64", "= C8"));

        // Lo que se dejó con comas o con porcentajes no vale para bits: se empieza de cero.
        let mut c = Calc::new(16);
        go(&mut c, "8%×7= C 2.5×");
        c.set_bits(bits(Base::Bin, 64));
        assert_eq!((shown(&c), c.history.len()), (line("", ""), 0));

        // El historial se queda como se escribió, y al volver a él se escribe en la base de ahora.
        let mut c = p(Base::Dec, 64, "200+55=");
        c.set_bits(bits(Base::Hex, 64));
        let e = c.history[0].clone();
        let f = Format { bits: e.bits, ..c.format(ES, true) };
        assert_eq!((f.line(&e.pieces).0.as_str(), f.number(e.value).as_str()), ("200 + 55", "255"));
        go(&mut c, "C");
        c.recall(0);
        assert_eq!(shown(&c), line("C8 + 37", "= FF"));
        go(&mut c, "=");
        assert_eq!(shown(&c), line("FF + 37", "= 136"));
    }

    #[test]
    fn los_bits_se_pulsan() {
        let after = |keys: &str, bit| {
            let mut c = p(Base::Dec, 8, keys);
            c.toggle(bit);
            (text(&c), c.shown().and_then(Num::whole))
        };
        assert_eq!(after("", 3), ("8".into(), Some(8)));
        assert_eq!(after("5", 1), ("7".into(), Some(7)));
        assert_eq!(after("5", 7), ("−123".into(), Some(-123)));
        assert_eq!(after("5 ±", 0), ("−6".into(), Some(-6)));
        assert_eq!(after("12 ←", 0), ("13".into(), Some(13)));
        // Detrás de un operador empieza otro número, a partir del que se ve.
        assert_eq!(after("5+", 1), ("5 + 7".into(), Some(7)));
        assert_eq!(after("5+3", 2), ("5 + 7".into(), Some(7)));
        assert_eq!(after("5+3=", 0), ("9".into(), Some(9)));
        assert_eq!(after("5", 8), ("5".into(), Some(5)), "no hay tantos bits");
        let mut c = p(Base::Dec, 8, "5");
        c.toggle(1);
        c.toggle(1);
        assert_eq!(text(&c), "5");
    }

    #[test]
    fn en_programador_tambien_se_pega() {
        let pasted = |base, t: &str| {
            let mut c = p(base, 64, "");
            c.paste(t, ES).then(|| text(&c))
        };
        for (base, given, shown) in [
            (Base::Hex, "FF AND 0F", "FF AND F"),
            (Base::Hex, "dead beef", "DEAD BEEF"),
            (Base::Hex, "0b101", "5"),
            (Base::Dec, "0xFF + 1", "255 + 1"),
            (Base::Dec, "1.234", "1.234"),
            (Base::Dec, "NOT(5) << 2 =", "NOT(5) << 2"),
            (Base::Dec, "−8 >>> 1 >> 1", "−8 >>> 1 >> 1"),
            (Base::Dec, "5 mod 3 * 2", "5 mod 3 × 2"),
            (Base::Hex, "5and3", "5 AND 3"),
            (Base::Bin, "101RoL(1)", "101 × RoL(1)"),
            (Base::Bin, "1010 0101 xor 1", "1010 0101 XOR 1"),
        ] {
            assert_eq!(pasted(base, given).as_deref(), Some(shown), "{given}");
        }
        for (base, wrong) in [
            (Base::Dec, "1,5"),
            (Base::Dec, "hola"),
            (Base::Dec, "FF"),
            (Base::Bin, "123"),
            (Base::Dec, "99999999999999999999"),
            (Base::Hex, "5 & & 3 $"),
            (Base::Dec, ""),
        ] {
            assert_eq!(pasted(base, wrong), None, "{wrong}");
        }
    }

    #[test]
    fn la_memoria_de_programador_no_se_sale_de_sus_bits() {
        let mut c = p(Base::Dec, 8, "100");
        c.store();
        c.add_to(0, false);
        assert_eq!(c.memory, [Num::int(-56)]);
        c.set_bits(bits(Base::Hex, 8));
        go(&mut c, "C 1+");
        c.press(Key::Value(c.memory[0]));
        assert_eq!(shown(&c), ("1 + C8".into(), "C9".into()));
    }

    #[test]
    fn el_numero_que_toca_el_cursor_va_entero() {
        all(&[
            ("12+34 ← √", "12 + √(34)", "17,8309518948453"),
            ("16 ← √", "√(16)", "4"),
            ("16 ← ²", "16²", "256"),
            ("34 ← ±", "−34", ""),
            ("12+34 ← CE", "12 + ", ""),
            ("0,5+1 INICIO SUPR", ",5 + 1", "1,5"),
        ]);
        let mut c = c("100+78 ←");
        c.press(Key::Value(Num::int(3)));
        assert_eq!(text(&c), "100 + 3");
    }

    #[test]
    fn los_angulos_se_miden_en_lo_elegido() {
        let mut c = c("sen(1)");
        c.angle = Angle::Radians;
        assert_eq!(c.preview().unwrap().text(16, Style::Auto), "0.8414709848078965");
    }
}
