//! Números decimales de 38 cifras: 0,1 + 0,2 es 0,3, y 1 ÷ 3 × 3, 1.

use std::cmp::Ordering;
use std::ops::{Add, Mul, Neg, Sub};

/// Las cifras que se guardan. Se enseñan menos: las de más se quedan con los errores de redondeo.
const DIGITS: u32 = 38;
const TOP: u128 = ten(DIGITS);
const HALF: u128 = ten(DIGITS / 2);
/// Al restar dos números casi iguales, lo que queda por debajo de esta cifra es redondeo.
pub(crate) const NOISE: i32 = 35;
/// Hasta 9,99 × 10⁹⁹⁹⁹.
pub const MOST: i32 = 9999;

/// Por qué una cuenta no da un número.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Se divide entre cero.
    ByZero,
    /// No tiene resultado, como la raíz de un número negativo.
    Undefined,
    /// Pasa de [`MOST`].
    Huge,
}

impl Fault {
    pub fn text(self, spanish: bool) -> &'static str {
        let (es, en) = match self {
            Fault::ByZero => ("No se puede dividir entre cero", "Can't divide by zero"),
            Fault::Undefined => ("No tiene resultado", "No result"),
            Fault::Huge => ("Demasiado grande", "Too big"),
        };
        if spanish { es } else { en }
    }
}

pub type Out = Result<Num, Fault>;

/// ±mant × 10^exp, sin ceros al final de `mant`. El cero es siempre el mismo.
#[derive(Clone, Copy, Debug)]
pub struct Num {
    neg: bool,
    mant: u128,
    exp: i32,
    /// Ninguna cuenta de las que lleva detrás se ha redondeado.
    exact: bool,
}

/// Cuándo se escribe como 1,5e+20.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Cuando no cabe de otra manera.
    #[default]
    Auto,
    Always,
}

const fn ten(n: u32) -> u128 {
    10u128.pow(n)
}

fn digits(n: u128) -> u32 {
    n.checked_ilog10().map_or(0, |d| d + 1)
}

/// 10·r entre b, con r < b < 10³⁸: la cifra y lo que queda. Por pasos, porque 10·r no cabe.
fn next(r: u128, b: u128) -> (u128, u128) {
    let less = |n: u128| if n >= b { (1, n - b) } else { (0, n) };
    let (d2, r2) = less(r + r);
    let (d4, r4) = less(r2 + r2);
    let (d5, r5) = less(r4 + r);
    let (d10, r10) = less(r5 + r5);
    (2 * (2 * d2 + d4 + d5) + d10, r10)
}

impl Num {
    pub const ZERO: Num = Num { neg: false, mant: 0, exp: 0, exact: true };
    pub const ONE: Num = Num { mant: 1, ..Num::ZERO };
    pub const PI: Num = Num::constant(31415926535897932384626433832795028842, -37);
    pub const E: Num = Num::constant(27182818284590452353602874713526624978, -37);

    pub fn int(n: i64) -> Num {
        Num::new(n < 0, n.unsigned_abs().into(), 0, true)
    }

    /// Un número con todas sus cifras. La última no puede ser un cero.
    pub(crate) const fn exactly(mant: u128, exp: i32) -> Num {
        Num { neg: false, mant, exp, exact: true }
    }

    /// Las primeras cifras de uno que no se acaba.
    pub(crate) const fn constant(mant: u128, exp: i32) -> Num {
        Num { exact: false, ..Num::exactly(mant, exp) }
    }

    fn new(neg: bool, mut mant: u128, mut exp: i32, exact: bool) -> Num {
        if mant == 0 {
            return Num { exact, ..Num::ZERO };
        }
        for n in [32, 16, 8, 4, 2, 1] {
            if mant.is_multiple_of(ten(n)) {
                mant /= ten(n);
                exp += n as i32;
            }
        }
        Num { neg, mant, exp, exact }
    }

    /// (hi × 10³⁸ + lo) × 10^exp, con las cifras que caben. Los dos, por debajo de 10³⁸.
    fn wide(neg: bool, hi: u128, lo: u128, exp: i32, exact: bool) -> Num {
        let over = digits(hi);
        if over == 0 {
            return Num::new(neg, lo, exp, exact);
        }
        let (cut, rest) = (lo / ten(over), lo % ten(over));
        let mant = hi * ten(DIGITS - over) + cut;
        let up = match rest.cmp(&(5 * ten(over - 1))) {
            Ordering::Less => 0,
            Ordering::Equal => mant % 2,
            Ordering::Greater => 1,
        };
        Num::new(neg, mant + up, exp + over as i32, exact && rest == 0)
    }

    /// Con punto decimal y sin separar los miles: «-12.5», «.5» o «1e-3».
    pub fn parse(text: &str) -> Option<Num> {
        let (neg, rest) = text.strip_prefix('-').map_or((false, text), |r| (true, r));
        let (body, exp) = match rest.split_once(['e', 'E']) {
            Some((body, exp)) => (body, exp.parse::<i32>().ok().filter(|e| e.abs() <= 99_999)?),
            None => (rest, 0),
        };
        let (whole, part) = body.split_once('.').unwrap_or((body, ""));
        let all = [whole, part].concat().into_bytes();
        if all.is_empty() || all.len() > 100_000 || !all.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let first = all.iter().position(|b| *b != b'0').unwrap_or(all.len());
        let (kept, lost) = all[first..].split_at((all.len() - first).min(DIGITS as usize));
        let mant = kept.iter().fold(0, |m, b| m * 10 + u128::from(b - b'0'));
        let up = lost.first().is_some_and(|b| *b >= b'5');
        let exact = lost.iter().all(|b| *b == b'0');
        Some(Num::new(neg, mant + u128::from(up), exp - part.len() as i32 + lost.len() as i32, exact))
    }

    pub fn is_zero(self) -> bool {
        self.mant == 0
    }

    pub fn is_negative(self) -> bool {
        self.neg
    }

    pub fn is_exact(self) -> bool {
        self.exact
    }

    /// El mismo, sin fiarse de su última cifra.
    pub(crate) fn rounded(self) -> Num {
        Num { exact: false, ..self }
    }

    /// Por 10^n.
    pub(crate) fn shifted(self, n: i32) -> Num {
        if self.is_zero() { self } else { Num { exp: self.exp + n, ..self } }
    }

    pub(crate) fn is_power_of_ten(self) -> bool {
        self.mant == 1
    }

    /// Con estas cifras, redondeando.
    pub(crate) fn cut(self, most: u32) -> Num {
        let extra = digits(self.mant).saturating_sub(most);
        let half = if extra > 0 { 5 * ten(extra - 1) } else { 0 };
        Num::new(self.neg, (self.mant + half) / ten(extra), self.exp + extra as i32, self.exact && extra == 0)
    }

    /// Con las 16 cifras de un `f64`, para empezar a buscar uno con más.
    pub(crate) fn to_float(self) -> f64 {
        let of = if self.neg { -(self.mant as f64) } else { self.mant as f64 };
        of * 10f64.powi(self.exp.clamp(-400, 400))
    }

    pub(crate) fn float(n: f64) -> Num {
        Num::parse(&format!("{n:e}")).map_or(Num::ZERO, Num::rounded)
    }

    /// El exponente de su primera cifra.
    pub(crate) fn top(self) -> i32 {
        self.exp + digits(self.mant) as i32 - 1
    }

    pub fn abs(self) -> Num {
        Num { neg: false, ..self }
    }

    /// El resultado de una cuenta: ni más grande que [`MOST`], ni tan pequeño que no se distinga de
    /// cero, ni con los restos de haberlo redondeado. 1 ÷ 3 × 3 es 1 y no 0,99….
    pub fn fit(self) -> Out {
        match self.top() {
            _ if self.is_zero() => Ok(self),
            t if t > MOST => Err(Fault::Huge),
            t if t < -MOST => Ok(Num { exact: false, ..Num::ZERO }),
            _ if self.exact => Ok(self),
            _ => {
                let near = self.cut(NOISE as u32);
                Ok(if digits(near.mant) <= DIGITS / 2 { near.rounded() } else { self })
            }
        }
    }

    /// Entre un número que no es cero.
    pub(crate) fn per(self, b: Num) -> Num {
        debug_assert!(!b.is_zero());
        let (mut q, mut r) = (self.mant / b.mant, self.mant % b.mant);
        let mut exp = self.exp - b.exp;
        while r != 0 && q < TOP / 10 {
            let (d, rest) = next(r, b.mant);
            (q, r, exp) = (q * 10 + d, rest, exp - 1);
        }
        let up = match (r + r).cmp(&b.mant) {
            Ordering::Less => 0,
            Ordering::Equal => q % 2,
            Ordering::Greater => 1,
        };
        Num::new(self.neg != b.neg, q + up, exp, self.exact && b.exact && r == 0)
    }

    pub fn over(self, b: Num) -> Out {
        match (self.is_zero(), b.is_zero()) {
            (true, true) => Err(Fault::Undefined),
            (false, true) => Err(Fault::ByZero),
            _ => self.per(b).fit(),
        }
    }

    /// Lo que sobra al dividir, con el signo del divisor.
    pub fn modulo(self, b: Num) -> Out {
        if b.is_zero() {
            return Err(Fault::Undefined);
        }
        let gap = self.exp - b.exp;
        let (mut rest, exp) = if gap >= 0 {
            (self.mant % b.mant, b.exp)
        } else if gap.unsigned_abs() + digits(b.mant) > DIGITS {
            (self.mant, self.exp)
        } else {
            (self.mant % (b.mant * ten(gap.unsigned_abs())), self.exp)
        };
        for _ in 0..gap {
            rest = next(rest, b.mant).1;
        }
        let rest = Num::new(b.neg, rest, exp, self.exact && b.exact);
        let noise = !rest.exact && rest.top() + NOISE <= self.top();
        if rest.is_zero() || noise {
            Ok(Num { exact: rest.exact, ..Num::ZERO })
        } else if self.neg == b.neg {
            Ok(rest)
        } else {
            Ok(b - rest)
        }
    }

    pub fn trunc(self) -> Num {
        if self.exp >= 0 {
            return self;
        }
        let cut = self.exp.unsigned_abs();
        let mant = if cut >= DIGITS { 0 } else { self.mant / ten(cut) };
        Num::new(self.neg, mant, 0, self.exact)
    }

    pub fn floor(self) -> Num {
        let cut = self.trunc();
        if self.neg && cut != self { cut - Num::ONE } else { cut }
    }

    pub fn ceil(self) -> Num {
        -(-self).floor()
    }

    /// Si es entero y cabe.
    pub fn whole(self) -> Option<i128> {
        if self.exp < 0 || self.top() >= DIGITS as i32 {
            return None;
        }
        let n = (self.mant * ten(self.exp as u32)) as i128;
        Some(if self.neg { -n } else { n })
    }

    /// Con punto decimal, sin separar los miles y con estas cifras como mucho.
    pub fn text(self, most: usize, style: Style) -> String {
        let of = self.cut(most as u32);
        let figures = of.mant.to_string();
        let (top, most) = (of.top().max(if of.is_zero() { 0 } else { i32::MIN }), most as i32);
        let decimals = -of.exp;
        let plain = style == Style::Auto && (-9..most).contains(&top) && (decimals <= most || top >= -4);
        let sign = if of.neg { "-" } else { "" };
        if !plain {
            let (first, rest) = figures.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            return format!("{sign}{first}{point}{rest}e{top:+}");
        }
        if of.exp >= 0 {
            return format!("{sign}{figures}{}", "0".repeat(of.exp as usize));
        }
        let all = format!("{figures:0>width$}", width = decimals as usize + 1);
        let (whole, part) = all.split_at(all.len() - decimals as usize);
        format!("{sign}{whole}.{part}")
    }
}

impl Neg for Num {
    type Output = Num;
    fn neg(self) -> Num {
        Num { neg: !self.neg && !self.is_zero(), ..self }
    }
}

impl Add for Num {
    type Output = Num;
    fn add(self, b: Num) -> Num {
        let exact = self.exact && b.exact;
        if self.is_zero() || b.is_zero() {
            return Num { exact, ..if b.is_zero() { self } else { b } };
        }
        let (a, b) = if self.exp >= b.exp { (self, b) } else { (b, self) };
        let gap = (a.exp - b.exp) as u32;
        let room = gap.min(DIGITS - digits(a.mant));
        let (big, gap) = (a.mant * ten(room), gap - room);
        if gap > DIGITS {
            return Num { exact: false, ..a };
        }
        let cut = ten(DIGITS - gap);
        let (mut hi, mut lo) = if gap == 0 { (0, big) } else { (big / cut, big % cut * ten(gap)) };
        let mut neg = a.neg;
        if a.neg == b.neg {
            lo += b.mant;
            if lo >= TOP {
                (hi, lo) = (hi + 1, lo - TOP);
            }
        } else if hi == 0 && lo < b.mant {
            (neg, lo) = (b.neg, b.mant - lo);
        } else {
            if lo < b.mant {
                (hi, lo) = (hi - 1, lo + TOP);
            }
            lo -= b.mant;
        }
        let sum = Num::wide(neg, hi, lo, b.exp, exact);
        let noise = !exact && a.neg != b.neg && sum.top() + NOISE <= a.top().max(b.top());
        if noise { Num { exact, ..Num::ZERO } } else { sum }
    }
}

impl Sub for Num {
    type Output = Num;
    fn sub(self, b: Num) -> Num {
        self + -b
    }
}

impl Mul for Num {
    type Output = Num;
    fn mul(self, b: Num) -> Num {
        let ((a1, a0), (b1, b0)) = ((self.mant / HALF, self.mant % HALF), (b.mant / HALF, b.mant % HALF));
        let mid = a1 * b0 + a0 * b1;
        let (mut hi, mut lo) = (a1 * b1 + mid / HALF, a0 * b0 + mid % HALF * HALF);
        if lo >= TOP {
            (hi, lo) = (hi + 1, lo - TOP);
        }
        Num::wide(self.neg != b.neg, hi, lo, self.exp + b.exp, self.exact && b.exact)
    }
}

impl PartialEq for Num {
    fn eq(&self, b: &Num) -> bool {
        (self.neg, self.mant, self.exp) == (b.neg, b.mant, b.exp)
    }
}

impl PartialOrd for Num {
    fn partial_cmp(&self, b: &Num) -> Option<Ordering> {
        if self == b {
            return Some(Ordering::Equal);
        }
        let rest = Num { exact: true, ..*self } - Num { exact: true, ..*b };
        Some(if rest.neg { Ordering::Less } else { Ordering::Greater })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Num {
        Num::parse(text).unwrap_or_else(|| panic!("«{text}» no es un número"))
    }

    fn t(n: Num) -> String {
        n.text(32, Style::Auto)
    }

    fn o(out: Out) -> String {
        out.map_or_else(|e| format!("{e:?}"), t)
    }

    #[test]
    fn se_leen_y_se_escriben() {
        for (given, shown) in [
            ("0", "0"),
            ("-0", "0"),
            ("7", "7"),
            ("-12.50", "-12.5"),
            ("007.10", "7.1"),
            (".5", "0.5"),
            ("5.", "5"),
            ("1e3", "1000"),
            ("1.5e-3", "0.0015"),
            ("1.5E+3", "1500"),
            ("12345678901234567890123456789012", "12345678901234567890123456789012"),
        ] {
            assert_eq!(t(n(given)), shown, "{given}");
        }
        // Más cifras de las que caben: la primera que sobra decide.
        let long = "12345678901234567890123456789012345678";
        for (more, last) in [("07", '8'), ("4999", '8'), ("5", '9'), ("7", '9')] {
            let shown = n(&format!("0.{long}{more}")).text(38, Style::Auto);
            assert!(shown.ends_with(last), "{more}: {shown}");
        }
        assert!(n(&format!("{long}00")).is_exact() && !n(&format!("{long}01")).is_exact());
        for wrong in
            ["", ".", "-", "1..2", "1.2.3", "1e", "1e+", "e5", "a", "1 2", "--1", "1,5", "0x10", "1e99999999999"]
        {
            assert!(Num::parse(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn las_cuentas_de_siempre_salen_exactas() {
        assert_eq!(t(n("0.1") + n("0.2")), "0.3");
        assert_eq!(t(n("0.3") - n("0.1")), "0.2");
        assert_eq!(t(n("1.1") * n("1.1")), "1.21");
        assert_eq!(t(n("5") - n("8")), "-3");
        assert_eq!(t(n("-5") + n("5")), "0");
        assert_eq!(t(n("-2") * n("-3.5")), "7");
        assert_eq!(o(n("7").over(n("8"))), "0.875");
        assert_eq!(o(n("-1").over(n("4"))), "-0.25");
        assert_eq!(o(n("100").over(n("0.01"))), "10000");
        assert_eq!(t(n("1e30") + n("1e-5")), "1000000000000000000000000000000");
        assert!((n("0.1") + n("0.2")).is_exact() && n("7").over(n("8")).unwrap().is_exact());
        assert!(!n("1").over(n("3")).unwrap().is_exact() && !(n("1e40") + n("1")).is_exact());
    }

    #[test]
    fn un_tercio_por_tres_es_uno() {
        let third = n("1").over(n("3")).unwrap();
        assert_eq!(t(third), "0.33333333333333333333333333333333");
        assert_eq!(t(third * n("3")), "1");
        // Y no queda una miga: 1 ÷ 3 × 3 − 1 es 0.
        assert_eq!(t(third * n("3") - n("1")), "0");
        let sixth = n("1").over(n("6")).unwrap();
        assert_eq!(t(third - sixth - sixth), "0");
        // Con números exactos no se borra nada, por pequeño que sea lo que quede.
        assert_eq!(t(n("1e36") + n("1") - n("1e36")), "1");
        assert_eq!(t(n("1.0000000000000000000000000000000000001") - n("1")), "1e-37");
    }

    #[test]
    fn lo_que_no_cabe_se_redondea_al_mas_cercano() {
        // Comprobado con `decimal` de Python, con 38 cifras y redondeo al par.
        let most = n("99999999999999999999999999999999999999");
        assert!(most.is_exact());
        assert_eq!((most + n("1")).text(38, Style::Always), "1e+38");
        assert_eq!((most * most).text(38, Style::Always), "9.9999999999999999999999999999999999998e+75");
        assert_eq!(
            (n("12345678901234567890123456789012345678") * n("9.8765432109876543210987654321098765432"))
                .text(38, Style::Always),
            "1.2193263113702179522618503273386678859e+38"
        );
        assert_eq!(n("2").over(n("7")).unwrap().text(38, Style::Always), "2.8571428571428571428571428571428571429e-1");
        assert_eq!((n("1e38") - n("0.3")).text(38, Style::Always), "1e+38");
        assert_eq!(
            (n("10000000000000000000000000000000000000") - n("0.3")).text(38, Style::Always),
            "9.9999999999999999999999999999999999997e+36"
        );
    }

    #[test]
    fn se_comparan_por_lo_que_valen() {
        assert!(n("1.0") == n("1") && n("1000") == n("1e3") && n("0") == n("-0"));
        assert!(n("0.1") < n("0.11") && n("-5") < n("3") && n("-5") < n("-4.9") && n("1e20") > n("99999"));
        assert!(n("0") < n("1e-30") && n("0") > n("-1e-30"));
        assert!(n("12345678901234567890123456789012345678") > n("12345678901234567890123456789012345677"));
    }

    #[test]
    fn sin_decimales() {
        for (given, floor, ceil, trunc) in [
            ("2.7", "2", "3", "2"),
            ("-2.7", "-3", "-2", "-2"),
            ("5", "5", "5", "5"),
            ("0.2", "0", "1", "0"),
            ("1e-60", "0", "1", "0"),
            ("-1e-60", "-1", "0", "0"),
        ] {
            let of = n(given);
            assert_eq!([t(of.floor()), t(of.ceil()), t(of.trunc())], [floor, ceil, trunc], "{given}");
        }
        assert_eq!(
            [n("12").whole(), n("-3e2").whole(), n("1.5").whole(), n("1e60").whole()],
            [Some(12), Some(-300), None, None]
        );
        assert_eq!(t(n("-3").abs()), "3");
        assert_eq!(t(-n("0")), "0");
    }

    #[test]
    fn el_resto_lleva_el_signo_del_divisor() {
        for (a, b, rest) in [
            ("7", "3", "1"),
            ("-7", "3", "2"),
            ("7", "-3", "-2"),
            ("-7", "-3", "-1"),
            ("5.5", "2", "1.5"),
            ("0.3", "0.1", "0"),
            ("6", "3", "0"),
            ("-6", "3", "0"),
            ("1e200", "7", "2"),
            ("1", "1e200", "1"),
            ("1e-200", "7", "1e-200"),
        ] {
            assert_eq!(o(n(a).modulo(n(b))), rest, "{a} mod {b}");
        }
        assert_eq!(n("5").modulo(n("0")), Err(Fault::Undefined));
    }

    #[test]
    fn entre_cero_y_lo_que_se_sale() {
        assert_eq!(n("5").over(n("0")), Err(Fault::ByZero));
        assert_eq!(n("0").over(n("0")), Err(Fault::Undefined));
        assert!((n("9e9999")).fit().is_ok());
        assert_eq!((n("9e9999") * n("10")).fit(), Err(Fault::Huge));
        assert_eq!(o((n("1e-9999") * n("0.001")).fit()), "0");
    }

    #[test]
    fn cada_numero_se_escribe_con_las_cifras_que_caben() {
        let sixteen = |n: Num| n.text(16, Style::Auto);
        let third = n("1").over(n("3")).unwrap();
        assert_eq!(sixteen(third), "0.3333333333333333");
        assert_eq!(sixteen(n("2").over(n("3")).unwrap()), "0.6666666666666667");
        assert_eq!(sixteen(n("9999999999999999")), "9999999999999999");
        assert_eq!(sixteen(n("9999999999999999") + n("1")), "1e+16");
        assert_eq!(sixteen(n("99999999999999995")), "1e+17");
        assert_eq!(sixteen(n("12345678901234567890")), "1.234567890123457e+19");
        assert_eq!(sixteen(n("0.9999999999999999999")), "1");
        // Pequeños: a la vista mientras se puedan leer.
        assert_eq!(sixteen(n("0.000000001")), "0.000000001");
        assert_eq!(sixteen(n("0.0000000001")), "1e-10");
        assert_eq!(sixteen(third * n("0.001")), "0.0003333333333333333");
        assert_eq!(sixteen(third * n("0.00001")), "3.333333333333333e-6");
        assert_eq!(n("1500").text(16, Style::Always), "1.5e+3");
        assert_eq!(n("-0.25").text(16, Style::Always), "-2.5e-1");
        assert_eq!(n("0").text(16, Style::Always), "0e+0");
    }
}
