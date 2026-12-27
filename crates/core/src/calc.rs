//! La operación que se escribe en la calculadora: una lista de pulsaciones que se puede corregir por
//! cualquier sitio, lo que vale mientras se escribe y lo que vale al final.

use crate::math::Angle;
use crate::number::{Fault, Num, Out, Style};
use std::ops::Range;

/// Las pulsaciones que caben en una operación.
const MOST: usize = 400;
/// Los paréntesis que se pueden abrir uno dentro de otro.
const DEEPEST: usize = 100;
/// Las operaciones y los números que se recuerdan.
const REMEMBERED: usize = 100;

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

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub pieces: Vec<Piece>,
    pub value: Num,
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
enum Wrong {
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

/// Delante de esto puede haber un número, o detrás.
fn starts(p: Piece) -> bool {
    use Piece::*;
    matches!(p, Digit(_) | Point | Value(_) | Pi | E) || opens(p)
}

fn ends(p: Piece) -> bool {
    use Piece::*;
    matches!(p, Digit(_) | Point | Exp | Value(_) | Pi | E | Post(_)) || closes(p)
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
        Piece::Value(_) | Piece::Pi | Piece::E => last,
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
fn named(word: &str) -> Option<Piece> {
    let func = match word {
        "pi" | "π" => return Some(Piece::Pi),
        "e" => return Some(Piece::E),
        "mod" => return Some(Piece::Op(Op::Mod)),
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
fn words(letters: &[char]) -> Option<Vec<Piece>> {
    if letters.is_empty() {
        return Some(vec![]);
    }
    (1..=letters.len().min(8)).rev().find_map(|n| {
        let first = named(&letters[..n].iter().collect::<String>())?;
        let mut rest = words(&letters[n..])?;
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

    pub fn out(&self) -> Option<Out> {
        self.out
    }

    /// Lo escrito, y dónde está el cursor.
    pub fn line(&self) -> (&[Piece], usize) {
        (&self.pieces, self.at)
    }

    pub fn put_caret(&mut self, at: usize) {
        self.out = None;
        self.at = at.min(self.pieces.len());
    }

    fn before(&self) -> Option<Piece> {
        self.at.checked_sub(1).map(|i| self.pieces[i])
    }

    /// Pone una pulsación en el cursor, con el «×» que se da por supuesto.
    fn put(&mut self, p: Piece) {
        if self.pieces.len() >= MOST {
            return;
        }
        let one = |a: Piece| matches!(a, Piece::Digit(_) | Piece::Point | Piece::Exp);
        if starts(p) && self.before().is_some_and(|b| ends(b) && !(one(b) && one(p))) {
            self.pieces.insert(self.at, Piece::Op(Op::Mul));
            self.at += 1;
        }
        self.pieces.insert(self.at, p);
        self.at += 1;
        if ends(p) && self.pieces.get(self.at).is_some_and(|n| starts(*n) && !(one(*n) && one(p))) {
            self.pieces.insert(self.at, Piece::Op(Op::Mul));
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
        if letters == ['e'] && next != Next::Other {
            let number = run(&self.pieces, r.start).filter(|n| n.start < r.start);
            if number.is_some_and(|n| !self.pieces[n].contains(&Piece::Exp)) {
                self.pieces[r.start] = Piece::Exp;
                return false;
            }
        }
        let Some(all) = words(&letters) else { return false };
        self.cut(r);
        for p in &all {
            match p {
                Piece::Op(op) => self.operator(*op),
                p => self.put(*p),
            }
        }
        matches!(all.last(), Some(Piece::Func(_)))
    }

    /// Lo que queda abierto delante del cursor, y en total.
    fn open(&self) -> (usize, usize) {
        let count = |p: &[Piece]| {
            let of = |f: fn(Piece) -> bool| p.iter().filter(|p| f(**p)).count();
            of(opens).saturating_sub(of(closes))
        };
        (count(&self.pieces[..self.at]), count(&self.pieces))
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
        let done = self.out.is_some();
        self.resume(key);
        match key {
            Key::Digit(_) | Key::Point => {
                self.settle(if key == Key::Point { Next::Other } else { Next::Digit });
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
                let number = run(&self.pieces, self.at).filter(|r| r.start < self.at);
                if number.is_some_and(|r| !self.pieces[r].contains(&Piece::Exp)) {
                    self.put(Piece::Exp);
                }
            }
            Key::Pi | Key::E => {
                self.settle(Next::Other);
                self.put(if key == Key::Pi { Piece::Pi } else { Piece::E });
            }
            Key::Op(op) => self.operator(op),
            Key::Post(p) => {
                self.settle(Next::Other);
                if self.before().is_some_and(ends) {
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
                let (here, all) = self.open();
                if here > 0 && all > 0 && self.before().is_some_and(ends) {
                    self.put(Piece::Close);
                } else if self.pieces.get(self.at) == Some(&Piece::Close) {
                    self.at += 1;
                }
            }
            Key::Sign => self.sign(),
            Key::Value(v) => {
                self.settle(Next::Other);
                let number = |p: &Piece| matches!(p, Piece::Digit(_) | Piece::Value(_));
                if let Some(r) =
                    operand(&self.pieces, self.at).filter(|r| self.pieces[r.clone()].last().is_some_and(number))
                {
                    self.cut(r);
                }
                self.put(Piece::Value(v));
            }
            Key::Back if done => {}
            Key::Back => self.back(),
            Key::Delete if self.at < self.pieces.len() => self.remove(self.at),
            Key::Delete | Key::ClearEntry => {
                let letters = self.letters();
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
    }

    /// Un carácter del teclado. Falso si no sirve para nada.
    pub fn typed(&mut self, c: char) -> bool {
        let key = match c {
            '0'..='9' => Key::Digit(c as u8 - b'0'),
            '.' | ',' => Key::Point,
            '+' => Key::Op(Op::Add),
            '-' | '−' | '–' => Key::Op(Op::Sub),
            '*' | '×' | '·' | '⋅' => Key::Op(Op::Mul),
            'x' | 'X' if self.letters().is_empty() => Key::Op(Op::Mul),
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
            c if c.is_alphabetic() || matches!(c, '√' | '∛' | '⁻' | '¹') => {
                self.resume(Key::Pi);
                if self.pieces.len() < MOST {
                    self.pieces.insert(self.at, Piece::Letter(simple(c)));
                    self.at += 1;
                }
                return true;
            }
            _ => return false,
        };
        self.press(key);
        true
    }

    fn digit(&mut self, d: u8) {
        if let Some(r) = run(&self.pieces, self.at) {
            let number = &self.pieces[r.clone()];
            let exp = number.iter().position(|p| *p == Piece::Exp).map_or(r.end, |i| r.start + i);
            let figures = |p: &[Piece]| p.iter().filter(|p| matches!(p, Piece::Digit(_))).count();
            if self.at > exp {
                if figures(&self.pieces[exp..r.end]) >= 4 {
                    return;
                }
            } else if self.at == r.start + 1 && self.pieces[r.start] == Piece::Digit(0) {
                // Un cero delante no dice nada.
                self.pieces[r.start] = Piece::Digit(d);
                return;
            } else {
                let zero = |p: &&Piece| matches!(p, Piece::Digit(0) | Piece::Point);
                let whole = &self.pieces[r.start..exp];
                if figures(whole) - figures(&whole[..whole.iter().take_while(zero).count()]) >= self.digits {
                    return;
                }
            }
        }
        self.put(Piece::Digit(d));
    }

    fn point(&mut self) {
        if run(&self.pieces, self.at)
            .is_some_and(|r| self.pieces[r].iter().any(|p| matches!(p, Piece::Point | Piece::Exp)))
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
            Some(_) => self.put(Piece::Op(op)),
        }
    }

    /// Un botón de función va con el número que se acaba de escribir; si no hay, espera al siguiente.
    fn function(&mut self, f: Func) {
        self.settle(Next::Other);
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
        let Some(r) = operand(&self.pieces, self.at) else {
            match self.before() {
                Some(Piece::Neg) => self.remove(self.at - 1),
                p if p.is_none_or(|p| opens(p) || matches!(p, Piece::Op(_))) => self.put(Piece::Neg),
                _ => {}
            }
            return;
        };
        match self.pieces[r.start] {
            Piece::Value(v) if r.len() == 1 => self.pieces[r.start] = Piece::Value(-v),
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
        let mut c = Calc { pieces: self.pieces.clone(), ..Calc::default() };
        while let Some(i) = c.pieces.iter().rposition(|p| matches!(p, Piece::Letter(_))) {
            let left = c.pieces.iter().filter(|p| matches!(p, Piece::Letter(_))).count();
            c.at = i + 1;
            c.settle(Next::Other);
            if c.pieces.iter().filter(|p| matches!(p, Piece::Letter(_))).count() >= left {
                return None;
            }
        }
        while let Some(i) = c.pieces.len().checked_sub(1) {
            let half = opens(c.pieces[i]) || matches!(c.pieces[i], Piece::Op(_) | Piece::Neg);
            if !half || in_number(&c.pieces, i) {
                break;
            }
            c.pieces.pop();
        }
        Some(c.pieces)
    }

    /// Lo que vale lo escrito hasta ahora, si es algo más que un número.
    pub fn preview(&self) -> Option<Num> {
        let ready = self.ready().filter(|p| self.out.is_none() && is_operation(p))?;
        eval(&ready, self.angle).ok()
    }

    /// El número que se ve.
    pub fn value(&self) -> Option<Num> {
        match self.out {
            Some(out) => out.ok(),
            None => eval(&self.ready()?, self.angle).ok(),
        }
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
        // «5 ×» y nada más: con el mismo número.
        if let [.., Piece::Op(_)] = self.pieces[..]
            && let Some(r) = operand(&self.pieces, self.pieces.len() - 1)
        {
            self.pieces.extend_from_within(r);
        }
        let Some(mut pieces) = self.ready().filter(|p| !p.is_empty()) else { return };
        let open = pieces.iter().filter(|p| opens(**p)).count() - pieces.iter().filter(|p| closes(**p)).count();
        pieces.extend(std::iter::repeat_n(Piece::Close, open));
        let out = match eval(&pieces, self.angle) {
            Ok(v) => Ok(v),
            Err(Wrong::Fault(e)) => Err(e),
            Err(Wrong::Unfinished) => return,
        };
        self.finish(pieces, out);
        if let Ok(value) = out
            && is_operation(&self.pieces)
        {
            self.history.insert(0, Entry { pieces: self.pieces.clone(), value });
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
        if let Some(e) = self.history.get(n).cloned() {
            self.finish(e.pieces, Ok(e.value));
        }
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
            Some(m) => *m = (*m + v).fit().unwrap_or(*m),
            None => self.memory.push(v),
        }
    }

    /// Pone en el cursor una operación copiada de otro sitio, con los números escritos como sea.
    /// Falso, y no toca nada, si no es una operación.
    pub fn paste(&mut self, text: &str, marks: Marks) -> bool {
        let Some(text) = tidy(text, marks) else { return false };
        let mut new = self.clone();
        let ok = text.chars().all(|c| new.typed(c));
        new.settle(Next::Other);
        let ok = ok && new.letters().is_empty() && !text.is_empty();
        if ok {
            *self = new;
        }
        ok
    }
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
    pieces.iter().any(|p| matches!(p, Op(_) | Post(_) | Func(_) | Pi | E))
}

fn eval(pieces: &[Piece], angle: Angle) -> Result<Num, Wrong> {
    let mut r = Reader { pieces, i: 0, angle };
    let out = r.read(0)?;
    if r.i < pieces.len() { Err(Wrong::Unfinished) } else { Ok(out.value) }
}

struct Reader<'a> {
    pieces: &'a [Piece],
    i: usize,
    angle: Angle,
}

/// Lo que vale un trozo. 10 % vale 0,1, pero sumado a otro número es el 10 % de ese número.
#[derive(Clone, Copy)]
struct Part {
    value: Num,
    percent: bool,
}

/// Lo que manda cada operación: 2 + 3 × 4 es 14. La que manda más se hace antes.
fn rank(op: Op) -> u8 {
    match op {
        Op::Add | Op::Sub => 1,
        Op::Mul | Op::Div | Op::Mod => 2,
        Op::Pow | Op::Root | Op::Log => 4,
    }
}

impl Reader<'_> {
    fn read(&mut self, least: u8) -> Result<Part, Wrong> {
        let first = self.first()?;
        self.follow(first, least)
    }

    /// Un número con las operaciones que le siguen, si mandan al menos tanto como se dice.
    fn follow(&mut self, mut left: Part, least: u8) -> Result<Part, Wrong> {
        while let Some(p) = self.pieces.get(self.i).copied() {
            let op = match p {
                Piece::Post(p) => {
                    self.i += 1;
                    left = Part { value: post(p, left.value)?, percent: p == Post::Percent };
                    continue;
                }
                Piece::Op(op) => op,
                p if closes(p) => break,
                _ => Op::Mul,
            };
            if rank(op) < least {
                break;
            }
            self.i += usize::from(p == Piece::Op(op));
            // 2^3^2 es 2^(3^2), y −2^2, −(2^2).
            let right = self.read(rank(op) + u8::from(op != Op::Pow))?;
            let by = if right.percent && rank(op) == 1 { left.value * right.value } else { right.value };
            left = Part { value: binary(op, left.value, by)?, percent: false };
        }
        Ok(left)
    }

    fn first(&mut self) -> Result<Part, Wrong> {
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
                function(f, self.inside(first)?.value, self.angle)?
            }
            Piece::Value(v) => v,
            Piece::Pi => Num::PI,
            Piece::E => Num::E,
            Piece::Digit(_) => {
                let r = run(self.pieces, self.i).unwrap_or(self.i..self.i);
                self.i = r.end;
                number(&self.pieces[r]).ok_or(Wrong::Unfinished)?
            }
            _ => return Err(Wrong::Unfinished),
        };
        Ok(Part { value, percent: false })
    }

    fn minus(&mut self) -> Result<Part, Wrong> {
        let of = self.read(3)?;
        Ok(Part { value: -of.value, ..of })
    }

    /// Lo que hay hasta que se cierra, o hasta el final.
    fn inside(&mut self, first: Part) -> Result<Part, Wrong> {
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
    }
}

/// Cómo se lee, y dónde cae cada pulsación en el texto.
pub fn write(pieces: &[Piece], digits: usize, marks: Marks, spanish: bool) -> (String, Vec<usize>) {
    let say = |es: &'static str, en: &'static str| if spanish { es } else { en };
    // El signo de lo primero no necesita paréntesis, si es de una sola cosa y no se eleva a nada.
    let bare = pieces.first().filter(|p| **p == Piece::Minus).and_then(|_| closing(pieces, 0)).filter(|end| {
        let tight = |p: &Piece| matches!(p, Piece::Post(_) | Piece::Op(Op::Pow | Op::Root | Op::Log));
        operand(pieces, *end) == Some(1..*end) && !pieces.get(end + 1).is_some_and(tight)
    });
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
                        if let Some(g) = marks.group.filter(|_| n > 0 && n < whole && (whole - n) % 3 == 0) {
                            out.push(g);
                        }
                        out.push(char::from(b'0' + d));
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
                let text = marks.dress(&v.text(digits, Style::Auto));
                trig = if v.is_negative() && i > 0 { format!("({text})") } else { text };
                &trig
            }
            Piece::Pi => "π",
            Piece::E => "e",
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
                Op::Mul => " × ",
                Op::Div => " ÷ ",
                Op::Mod => " mod ",
                Op::Pow => "^",
                Op::Root => " ʸ√ ",
                Op::Log => " logᵧ ",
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
                Func::Trig { of, inverse, hyperbolic } => {
                    let name = match of {
                        Trig::Sin => say("sen", "sin"),
                        Trig::Cos => "cos",
                        Trig::Tan => "tan",
                        Trig::Sec => "sec",
                        Trig::Csc => "csc",
                        Trig::Cot => "cot",
                    };
                    trig = format!("{name}{}{}(", if hyperbolic { "h" } else { "" }, if inverse { "⁻¹" } else { "" });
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
        write(c.line().0, c.digits, ES, true).0
    }

    /// Lo que se ve: lo escrito, y el resultado, de antes de «=» o de después.
    fn seen(what: &str) -> (String, String) {
        let c = c(what);
        let number = |n: Num| ES.dress(&n.text(c.digits, Style::Auto));
        let out = match c.out() {
            Some(Ok(n)) => format!("= {}", number(n)),
            Some(Err(e)) => format!("{e:?}"),
            None => c.preview().map(number).unwrap_or_default(),
        };
        (text(&c), out)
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
            ("12+34 INICIO FIN 5", "12 + 345", "357"),
            ("12+34 ← ← → 5", "12 + 354", "366"),
        ]);
        assert_eq!(c("12+34 ← ←").line().1, 3);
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
        // En lugar del número a medio escribir.
        go(&mut c, "C 100+7");
        c.press(Key::Value(c.memory[1]));
        assert_eq!(text(&c), "100 + 8");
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
            c.history
                .iter()
                .map(|e| format!("{} = {}", write(&e.pieces, 16, ES, true).0, e.value.text(16, Style::Auto)))
                .collect()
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
        let (text, places) = write(c.line().0, 16, ES, true);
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
        // Teclas al azar, siempre las mismas.
        let keys: Vec<char> = "0123456789.,+-*/^%!()=e²√πsinlogmd".chars().collect();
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
        ];
        let mut c = Calc::new(16);
        for _ in 0..60_000 {
            if roll(3) == 0 {
                c.press(buttons[roll(buttons.len())])
            } else {
                c.typed(keys[roll(keys.len())]);
            }
            let (pieces, at) = c.line();
            assert!(at <= pieces.len());
            let (text, places) = write(pieces, 16, ES, true);
            assert!(places.len() == pieces.len() + 1 && places.iter().all(|p| text.is_char_boundary(*p)), "{text}");
            c.preview();
        }
    }

    #[test]
    fn los_angulos_se_miden_en_lo_elegido() {
        let mut c = c("sen(1)");
        c.angle = Angle::Radians;
        assert_eq!(c.preview().unwrap().text(16, Style::Auto), "0.8414709848078965");
    }
}
