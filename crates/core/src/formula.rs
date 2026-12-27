//! Una función de x lista para repetirla miles de veces: la misma cuenta que hace la calculadora, con
//! los números de la máquina.

use crate::calc::{Func, Op, Post, Trig, Worker};
use crate::math::Angle;
use crate::number::{Fault, Num};
use std::f64::consts::PI;

/// Un paso de la cuenta. Los números que usa son los de otros pasos de antes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    X,
    Number(f64),
    Minus(usize),
    Binary(Op, usize, usize),
    Post(Post, usize),
    Func(Func, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    steps: Vec<Step>,
    angle: Angle,
}

impl Worker for Formula {
    type Value = usize;

    fn number(&mut self, n: Num) -> usize {
        self.note(Step::Number(n.to_float()))
    }
    fn x(&mut self) -> Option<usize> {
        Some(self.note(Step::X))
    }
    fn minus(&mut self, n: usize) -> usize {
        self.note(Step::Minus(n))
    }
    fn binary(&mut self, op: Op, a: usize, b: usize) -> Result<usize, Fault> {
        Ok(self.note(Step::Binary(op, a, b)))
    }
    fn post(&mut self, p: Post, n: usize) -> Result<usize, Fault> {
        Ok(self.note(Step::Post(p, n)))
    }
    fn function(&mut self, f: Func, n: usize) -> Result<usize, Fault> {
        Ok(self.note(Step::Func(f, n)))
    }
}

impl Formula {
    pub(crate) fn new(angle: Angle) -> Formula {
        Formula { steps: vec![], angle }
    }

    fn note(&mut self, s: Step) -> usize {
        self.steps.push(s);
        self.steps.len() - 1
    }

    /// Lo que vale ahí. Donde no tiene valor, no es un número.
    pub fn at(&self, x: f64) -> f64 {
        self.along()(x)
    }

    /// Para recorrerla de un sitio a otro.
    pub fn along(&self) -> impl FnMut(f64) -> f64 {
        let mut v = vec![0.0; self.steps.len()];
        move |x| {
            for (i, s) in self.steps.iter().enumerate() {
                v[i] = match *s {
                    Step::X => x,
                    Step::Number(n) => n,
                    Step::Minus(n) => -v[n],
                    Step::Binary(op, a, b) => binary(op, v[a], v[b]),
                    Step::Post(p, n) => post(p, v[n]),
                    Step::Func(f, n) => function(f, v[n], self.angle),
                };
            }
            v.last().copied().filter(|y| y.is_finite()).unwrap_or(f64::NAN)
        }
    }
}

fn binary(op: Op, a: f64, b: f64) -> f64 {
    match op {
        Op::Add => a + b,
        Op::Sub => a - b,
        Op::Mul => a * b,
        Op::Div => a / b,
        // Con el signo del divisor.
        Op::Mod => {
            let rest = a % b;
            if rest != 0.0 && (rest < 0.0) != (b < 0.0) { rest + b } else { rest }
        }
        Op::Pow => a.powf(b),
        Op::Root if b == 0.0 => f64::NAN,
        // De un número negativo, solo las impares.
        Op::Root if a < 0.0 && b % 2.0 != 0.0 && b.fract() == 0.0 => -(-a).powf(1.0 / b),
        Op::Root => a.powf(1.0 / b),
        Op::Log => a.ln() / b.ln(),
        _ => f64::NAN,
    }
}

fn post(p: Post, n: f64) -> f64 {
    match p {
        Post::Percent => n / 100.0,
        Post::Square => n * n,
        Post::Cube => n * n * n,
        Post::Inverse => 1.0 / n,
        Post::Factorial => factorial(n),
    }
}

fn function(f: Func, n: f64, unit: Angle) -> f64 {
    // Lo que mide media vuelta.
    let half = match unit {
        Angle::Degrees => 180.0,
        Angle::Radians => PI,
        Angle::Gradians => 200.0,
    };
    match f {
        Func::Sqrt => n.sqrt(),
        Func::Cbrt => n.cbrt(),
        Func::Ln => n.ln(),
        Func::Log => n.log10(),
        Func::Exp => n.exp(),
        Func::Ten => 10f64.powf(n),
        Func::Two => n.exp2(),
        Func::Abs => n.abs(),
        Func::Floor => n.floor(),
        Func::Ceil => n.ceil(),
        Func::ToDms => {
            let (minutes, whole) = (tidy(n.abs().fract() * 60.0), n.abs().trunc());
            (whole + minutes.trunc() / 100.0 + minutes.fract() * 60.0 / 10_000.0).copysign(n)
        }
        Func::FromDms => {
            let (minutes, whole) = (tidy(n.abs().fract() * 100.0), n.abs().trunc());
            (whole + minutes.trunc() / 60.0 + minutes.fract() * 100.0 / 3600.0).copysign(n)
        }
        Func::Trig { of, inverse: false, hyperbolic } => {
            let of_angle = if hyperbolic { n } else { n / half * PI };
            let (sin, cos) = if hyperbolic { (n.sinh(), n.cosh()) } else { of_angle.sin_cos() };
            match of {
                Trig::Sin => sin,
                Trig::Cos => cos,
                Trig::Tan if hyperbolic => n.tanh(),
                Trig::Tan => sin / cos,
                Trig::Sec => 1.0 / cos,
                Trig::Csc => 1.0 / sin,
                Trig::Cot if hyperbolic => 1.0 / n.tanh(),
                Trig::Cot => cos / sin,
            }
        }
        Func::Trig { of, inverse: true, hyperbolic } => {
            let n = if matches!(of, Trig::Sec | Trig::Csc | Trig::Cot) { 1.0 / n } else { n };
            let angle = match (of, hyperbolic) {
                (Trig::Sin | Trig::Csc, false) => n.asin(),
                (Trig::Cos | Trig::Sec, false) => n.acos(),
                (Trig::Tan | Trig::Cot, false) => n.atan(),
                (Trig::Sin | Trig::Csc, true) => n.asinh(),
                (Trig::Cos | Trig::Sec, true) => n.acosh(),
                (Trig::Tan | Trig::Cot, true) => n.atanh(),
            };
            if hyperbolic { angle } else { angle / PI * half }
        }
        _ => f64::NAN,
    }
}

/// Sin lo que se pierde al contar en binario: 0,7 × 60 son 42 minutos, y no 41 con 60 segundos.
fn tidy(n: f64) -> f64 {
    const FINE: f64 = 1e9;
    (n * FINE).round() / FINE
}

fn factorial(n: f64) -> f64 {
    match n {
        n if n.fract() != 0.0 => gamma(n + 1.0),
        n if n < 0.0 => f64::NAN,
        n if n > 170.0 => f64::INFINITY,
        n => (2..=n as u32).map(f64::from).product(),
    }
}

/// Γ, por la aproximación de Lanczos.
fn gamma(z: f64) -> f64 {
    const G: f64 = 7.0;
    const FIRST: f64 = 0.999_999_999_999_809_9;
    const MORE: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if z < 0.5 {
        return PI / ((PI * z).sin() * gamma(1.0 - z));
    }
    let z = z - 1.0;
    let sum = MORE.iter().zip(1..).fold(FIRST, |sum, (c, i)| sum + c / (z + f64::from(i)));
    let t = z + G + 0.5;
    // En dos mitades, que juntas no caben hasta mucho antes que el resultado.
    let half = t.powf((z + 0.5) / 2.0);
    (2.0 * PI).sqrt() * half * (-t).exp() * half * sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::{Calc, Key, Marks};
    use crate::math::Angle;
    use crate::number::Num;

    const ES: Marks = Marks { point: ',', group: Some('.') };

    fn formula(text: &str, angle: Angle) -> Formula {
        let mut c = Calc::with_x(16);
        assert!(text.chars().all(|ch| c.typed(ch)), "{text}");
        c.angle = angle;
        c.formula().unwrap_or_else(|| panic!("«{text}» no es una función"))
    }

    /// Lo que da la calculadora con ese número en el sitio de la x.
    fn exact(text: &str, x: f64, angle: Angle) -> Option<f64> {
        let mut c = Calc::new(32);
        c.angle = angle;
        for (i, ch) in text.char_indices() {
            if ch == 'x' && !text[i..].starts_with("xp") {
                c.press(Key::Open);
                c.press(Key::Value(Num::parse(&format!("{x:e}")).unwrap()));
                c.press(Key::Close);
            } else {
                assert!(c.typed(ch), "{text}");
            }
        }
        c.press(Key::Equals);
        c.out()?.ok().map(Num::to_float)
    }

    /// La misma cuenta, hecha de las dos maneras.
    #[test]
    fn da_lo_mismo_que_la_calculadora() {
        const ALL: [&str; 34] = [
            "2x+1",
            "x^2-3x+2",
            "-x^2",
            "x³/7-x²",
            "x^-2",
            "2^x",
            "x^x",
            "(x+1)(x-1)/(x^2+1)",
            "√(x+3)",
            "∛(x)",
            "abs(x)-piso(x)+techo(x/3)",
            "ln(x)",
            "log(x²)",
            "exp(-x²/2)",
            "sen(x)",
            "cos(2x)+sen(x)/3",
            "tan(x)",
            "sec(x)",
            "csc(x)",
            "cot(x)",
            "asen(x/10)",
            "acos(x/10)",
            "atan(x)",
            "asec(x)",
            "acsc(x)",
            "acot(x)",
            "senh(x)+cosh(x)",
            "tanh(x)",
            "asenh(x)+acosh(x)+atanh(x/9)",
            "x!",
            "xmod3",
            "100+x%",
            "gms(x)+grados(x)",
            "3e+2x-1e-1+pi*e",
        ];
        let xs = [-7.25, -3.0, -1.5, -1.0, -0.3, 0.0, 0.001, 0.5, 1.0, 1.7, 2.0, 3.0, 4.75, 8.0, 40.5];
        let mut seen = 0;
        for angle in [Angle::Radians, Angle::Degrees, Angle::Gradians] {
            for text in ALL {
                let f = formula(text, angle);
                for x in xs {
                    let (got, want) = (f.at(x), exact(text, x, angle));
                    let close = match want {
                        // Al lado de donde no tiene valor, o donde no cabe en un número de la máquina.
                        None => !got.is_finite() || got.abs() > 1e14,
                        Some(w) if w.abs() > 1e300 => got.abs() > 1e300,
                        Some(w) => (got - w).abs() <= 1e-9 * w.abs().max(1e-3),
                    };
                    assert!(close, "{text} con {x} en {angle:?}: {got} y no {want:?}");
                    seen += usize::from(want.is_some());
                }
            }
        }
        assert!(seen > 1000, "{seen}");
    }

    #[test]
    fn a_medio_escribir_vale_lo_que_lleve() {
        let at = |text: &str, x: f64| {
            let mut c = Calc::with_x(16);
            assert!(c.paste(text, ES), "{text}");
            c.formula().map(|f| f.at(x))
        };
        assert_eq!([at("x+", 3.0), at("2(x+1", 3.0), at("5", 3.0)], [Some(3.0), Some(8.0), Some(5.0)]);
        assert_eq!(at("1,5x", 2.0), Some(3.0));
        assert!(Calc::with_x(16).formula().is_none(), "sin nada escrito no hay función");
        let mut c = Calc::with_x(16);
        assert!("cos".chars().all(|ch| c.typed(ch)) && c.formula().is_none(), "ni con un nombre suelto");
    }
}
