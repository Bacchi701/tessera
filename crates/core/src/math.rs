//! Raíces, potencias, logaritmos y ángulos, con más cifras de las que se enseñan.

use crate::number::{Fault, MOST, NOISE, Num, Out};

/// En qué se miden los ángulos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Angle {
    #[default]
    Degrees,
    Radians,
    /// Cien por ángulo recto.
    Gradians,
}

/// π/2, en trozos de 19 cifras: multiplicados por un entero de 19 no se pierde nada.
const QUARTER: [Num; 6] = [
    Num::exactly(1570796326794896619, -18),
    Num::exactly(231321691639751442, -36),
    Num::exactly(9858469968755291048, -56),
    Num::exactly(7472296153908203143, -75),
    Num::exactly(104499314017412671, -93),
    Num::exactly(58533991074043256641153323546922304775, -132),
];
/// π/2 con todas las cifras que caben.
const QUARTER_TURN: Num = Num::constant(15707963267948966192313216916397514421, -37);
/// ln 10, igual que π/2.
const TEN: [Num; 3] = [
    Num::exactly(2302585092994045684, -18),
    Num::exactly(179914546843642076, -37),
    Num::exactly(1101488628772976033327900967572609677, -75),
];
/// ln(2π) ÷ 2.
const HALF_LN_2PI: Num = Num::constant(91893853320467274178032973640561763986, -38);
const HALF: Num = Num::exactly(5, -1);
/// Los números de Bernoulli B₂, B₄… de la serie de Stirling.
const BERNOULLI: [(i64, i64); 16] = [
    (1, 6),
    (-1, 30),
    (1, 42),
    (-1, 30),
    (5, 66),
    (-691, 2730),
    (7, 6),
    (-3617, 510),
    (43867, 798),
    (-174611, 330),
    (854513, 138),
    (-236364091, 2730),
    (8553103, 6),
    (-23749461029, 870),
    (8615841276005, 14322),
    (-7709321041217, 510),
];

/// Suma los términos hasta que no cuentan: cada uno se saca del anterior.
fn series(first: Num, next: impl Fn(i64, Num) -> Num) -> Num {
    let (mut sum, mut term) = (first, first);
    for i in 1..200 {
        term = next(i, term);
        if term.is_zero() || term.top() < sum.top() - 40 {
            break;
        }
        sum = sum + term;
    }
    sum
}

/// Seno y coseno de un ángulo pequeño, en radianes.
fn sin_cos(x: Num) -> (Num, Num) {
    let square = -(x * x);
    let from = |first, odd: i64| series(first, |i, t| (t * square).per(Num::int((2 * i + odd) * (2 * i + odd - 1))));
    (from(x, 1), from(Num::ONE, 0))
}

/// e^x, con x pequeño.
fn exp_near(x: Num) -> Num {
    series(Num::ONE, |i, t| (t * x).per(Num::int(i)))
}

/// ln(1 + x), sin perder cifras aunque x sea muy pequeño.
fn ln_1p(x: Num) -> Num {
    if x.is_zero() {
        return x;
    }
    if x.top() >= -1 {
        return ln(Num::ONE + x);
    }
    let z = x.per(Num::int(2) + x);
    let square = z * z;
    // z + z³/3 + z⁵/5…
    let (mut sum, mut power) = (z, z);
    for i in 1..60 {
        power = power * square;
        let term = power.per(Num::int(2 * i + 1));
        if term.is_zero() || term.top() < sum.top() - 40 {
            break;
        }
        sum = sum + term;
    }
    sum + sum
}

/// El logaritmo de un número mayor que cero.
fn ln(x: Num) -> Num {
    let near = x - Num::ONE;
    if near.is_zero() || near.top() < -1 {
        return ln_1p(near);
    }
    // x = m × 10^k, y el logaritmo de m se saca de uno con 16 cifras.
    let k = x.top();
    let m = x.shifted(-k);
    let guess = Num::float(m.to_float().ln());
    let of = exp_near(guess);
    let rest = (m - of).per(m + of);
    let k = Num::int(k.into());
    guess + (rest + rest) + k * TEN[2] + k * TEN[1] + k * TEN[0]
}

/// e^x, si cabe.
fn exp(x: Num) -> Out {
    let limit = (Num::int(MOST.into()) + Num::int(2)) * TEN[0];
    if x.abs() > limit {
        return if x.is_negative() { Ok(Num::ZERO.rounded()) } else { Err(Fault::Huge) };
    }
    let k = (x.per(TEN[0]) + HALF).floor();
    if k.is_zero() {
        return exp_near(x).fit();
    }
    let near = TEN.iter().fold(x, |rest, part| rest - k * *part).rounded();
    exp_near(near).shifted(k.whole().unwrap_or(0) as i32).fit()
}

/// Seno y coseno hiperbólicos, sin redondear del todo.
fn sinh_cosh(x: Num) -> Result<(Num, Num), Fault> {
    let (up, down) = (exp(x)?, exp(-x)?);
    let sinh = if x.is_zero() || x.top() < -1 {
        let square = x * x;
        series(x, |i, t| (t * square).per(Num::int((2 * i + 1) * 2 * i)))
    } else {
        (up - down) * HALF
    };
    Ok((sinh, (up + down) * HALF))
}

/// La raíz n-ésima de un número mayor que cero.
fn root(x: Num, n: Num) -> Out {
    let near = exp(ln(x).per(n))?;
    let Some(k) = n.whole().filter(|k| k.abs() < 100_000 && !near.is_zero()) else { return Ok(near) };
    // Un paso de Newton recupera las cifras que se pierden en los números grandes.
    Ok(near + near * (x.per(near.power(k)) - Num::ONE).per(n))
}

fn sqrt(x: Num) -> Out {
    if x.is_zero() { Ok(x) } else { root(x, Num::int(2)) }
}

/// Cuántos cuartos de vuelta hay en un ángulo y lo que sobra, en radianes y entre -π/4 y π/4.
fn quarters(x: Num, unit: Angle) -> Result<(i128, Num), Fault> {
    let right = match unit {
        Angle::Degrees => 90,
        Angle::Gradians => 100,
        Angle::Radians => {
            if x.top() >= 18 {
                return Err(Fault::Huge);
            }
            let k = (x.per(QUARTER[0]) + HALF).floor();
            if k.is_zero() {
                return Ok((0, x));
            }
            let rest = QUARTER.iter().fold(x, |rest, part| rest - k * *part).rounded();
            // Lo que queda de un múltiplo de π redondeado es solo redondeo.
            let noise = !x.is_exact() && rest.top() + NOISE <= x.top();
            return Ok((k.whole().unwrap_or(0), if noise { Num::ZERO } else { rest }));
        }
    };
    let right = Num::int(right);
    let turn = x.modulo(right * Num::int(4))?;
    let k = (turn.per(right) + HALF).floor();
    Ok((k.whole().unwrap_or(0), (turn - k * right) * QUARTER_TURN.per(right)))
}

/// Seno y coseno de cualquier ángulo.
fn circle(x: Num, unit: Angle) -> Result<(Num, Num), Fault> {
    let (k, rest) = quarters(x, unit)?;
    let (s, c) = sin_cos(rest);
    Ok(match k.rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    })
}

/// El arcotangente de un número que no es negativo, en radianes.
fn atan(x: Num) -> Num {
    if x.top() >= 0 && x > Num::ONE {
        return QUARTER_TURN - atan(Num::ONE.per(x));
    }
    // De uno con 16 cifras, y lo que falta.
    let guess = Num::float(x.to_float().atan());
    let (s, c) = sin_cos(guess);
    let rest = (x * c - s).per(c + x * s);
    guess + rest - (rest * rest * rest).per(Num::int(3))
}

fn from_radians(x: Num, unit: Angle) -> Num {
    let right = match unit {
        Angle::Radians => return x,
        Angle::Degrees => 90,
        Angle::Gradians => 100,
    };
    x * Num::int(right).per(QUARTER_TURN)
}

/// El logaritmo de Γ(z), con z grande: la serie de Stirling.
fn ln_gamma(z: Num) -> Num {
    let square = z * z;
    let mut power = z;
    let mut sum = Num::ZERO;
    for (i, (over, under)) in BERNOULLI.iter().enumerate() {
        let k = 2 * (i as i64 + 1);
        sum = sum + (Num::int(*over).per(Num::int(*under)) * Num::ONE.per(power)).per(Num::int(k * (k - 1)));
        power = power * square;
    }
    (z - HALF) * ln(z) - z + HALF_LN_2PI + sum
}

impl Num {
    pub fn sqrt(self) -> Out {
        if self.is_negative() {
            return Err(Fault::Undefined);
        }
        self.root(Num::int(2))
    }

    pub fn cbrt(self) -> Out {
        self.root(Num::int(3))
    }

    /// La raíz n-ésima.
    pub fn root(self, n: Num) -> Out {
        if n.is_zero() {
            return Err(Fault::ByZero);
        }
        if self.is_negative() {
            // Solo las impares.
            return match n.whole() {
                Some(k) if k % 2 != 0 => (-self).root(n).map(|r| -r),
                _ => Err(Fault::Undefined),
            };
        }
        if self.is_zero() {
            return self.pow(Num::ONE.per(n));
        }
        root(self, n)?.fit()
    }

    /// Multiplicado por sí mismo k veces.
    fn power(self, k: i128) -> Num {
        let (mut out, mut by, mut left) = (Num::ONE, self, k.unsigned_abs());
        while left > 0 {
            if left & 1 == 1 {
                out = out * by;
            }
            by = by * by;
            left >>= 1;
        }
        if k < 0 { Num::ONE.per(out) } else { out }
    }

    pub fn pow(self, y: Num) -> Out {
        if self.is_zero() {
            return match y {
                y if y.is_zero() => Ok(Num::ONE),
                y if y.is_negative() => Err(Fault::ByZero),
                _ => Ok(self),
            };
        }
        let whole = y.whole();
        if self.is_negative() {
            let Some(k) = whole else { return Err(Fault::Undefined) };
            let out = (-self).pow(y)?;
            return Ok(if k % 2 != 0 { -out } else { out });
        }
        if self == Num::ONE {
            return Ok(self);
        }
        // Lo que va a ocupar, para no hacer una cuenta que no cabe.
        let size = y.to_float() * (self.top() as f64 + self.shifted(-self.top()).to_float().log10());
        if size > 10_001.0 {
            return Err(Fault::Huge);
        }
        if size < -10_001.0 {
            return Ok(Num::ZERO.rounded());
        }
        match whole {
            Some(k) if k.abs() <= 10_000 || self.is_power_of_ten() => self.power(k).fit(),
            _ => exp(y * ln(self)),
        }
    }

    pub fn exp(self) -> Out {
        exp(self)
    }

    pub fn ln(self) -> Out {
        if self.is_negative() || self.is_zero() { Err(Fault::Undefined) } else { ln(self).fit() }
    }

    pub fn log10(self) -> Out {
        if self > Num::ZERO && self.is_power_of_ten() {
            return Ok(Num::int(self.top().into()));
        }
        self.ln()?.over(ln(Num::int(10)))
    }

    pub fn log(self, base: Num) -> Out {
        self.ln()?.over(base.ln()?)
    }

    /// n!, y Γ(n + 1) si lleva decimales.
    pub fn factorial(self) -> Out {
        let x = self;
        if x > Num::int(3249) {
            return Err(Fault::Huge);
        }
        if let Some(n) = x.whole() {
            let all = |n: i64| (2..=n).fold(Num::ONE, |all, k| all * Num::int(k));
            return if n < 0 { Err(Fault::Undefined) } else { all(n as i64).fit() };
        }
        if x < Num::int(-3500) {
            return Ok(Num::ZERO.rounded());
        }
        // La serie es exacta con números grandes: se sube hasta uno, y se deshace dividiendo.
        let (mut z, mut by) = (x + Num::ONE, Num::ONE);
        while z < Num::int(40) {
            by = by * z;
            z = z + Num::ONE;
        }
        // Al lado de un entero negativo no tiene valor.
        if by.is_zero() { Err(Fault::Undefined) } else { exp(ln_gamma(z))?.per(by).fit() }
    }

    pub fn sin(self, unit: Angle) -> Out {
        circle(self, unit)?.0.fit()
    }

    pub fn cos(self, unit: Angle) -> Out {
        circle(self, unit)?.1.fit()
    }

    pub fn tan(self, unit: Angle) -> Out {
        let (s, c) = circle(self, unit)?;
        if c.is_zero() { Err(Fault::Undefined) } else { s.per(c).fit() }
    }

    pub fn asin(self, unit: Angle) -> Out {
        let a = self.abs();
        let out = match Num::ONE - a {
            rest if rest.is_negative() => return Err(Fault::Undefined),
            rest if rest.is_zero() => QUARTER_TURN,
            rest => atan(a.per(sqrt(rest * (Num::ONE + a))?)),
        };
        from_radians(out, unit).signed_like(self)
    }

    pub fn acos(self, unit: Angle) -> Out {
        let (below, above) = (Num::ONE - self, Num::ONE + self);
        let half = match above {
            _ if below.is_negative() || above.is_negative() => return Err(Fault::Undefined),
            _ if above.is_zero() => QUARTER_TURN,
            _ => atan(sqrt(below.per(above))?),
        };
        from_radians(half + half, unit).fit()
    }

    pub fn atan(self, unit: Angle) -> Out {
        from_radians(atan(self.abs()), unit).signed_like(self)
    }

    pub fn sinh(self) -> Out {
        sinh_cosh(self)?.0.fit()
    }

    pub fn cosh(self) -> Out {
        sinh_cosh(self)?.1.fit()
    }

    pub fn tanh(self) -> Out {
        if self.abs() > Num::int(100) {
            return Num::ONE.rounded().signed_like(self);
        }
        let (s, c) = sinh_cosh(self)?;
        s.over(c)
    }

    pub fn asinh(self) -> Out {
        let a = self.abs();
        let square = a * a;
        ln_1p(a + square.per(Num::ONE + sqrt(Num::ONE + square)?)).signed_like(self)
    }

    pub fn acosh(self) -> Out {
        let t = self - Num::ONE;
        if t.is_negative() { Err(Fault::Undefined) } else { ln_1p(t + sqrt(t * (t + Num::int(2)))?).fit() }
    }

    pub fn atanh(self) -> Out {
        let a = self.abs();
        let rest = Num::ONE - a;
        if rest.is_negative() || rest.is_zero() {
            return Err(Fault::Undefined);
        }
        (ln_1p((a + a).per(rest)) * HALF).signed_like(self)
    }

    /// De grados con decimales a grados, minutos y segundos escritos como GG,MMSS.
    pub fn to_dms(self) -> Out {
        let (whole, rest) = self.parts();
        let (minutes, rest) = (rest * Num::int(60)).fit()?.parts();
        let seconds = (rest * Num::int(60)).fit()?;
        (whole + minutes.shifted(-2) + seconds.shifted(-4)).signed_like(self)
    }

    pub fn from_dms(self) -> Out {
        let (whole, rest) = self.parts();
        let (minutes, seconds) = rest.shifted(2).parts();
        (whole + minutes.per(Num::int(60)) + seconds.shifted(2).per(Num::int(3600))).signed_like(self)
    }

    /// Con el signo del otro.
    fn signed_like(self, of: Num) -> Out {
        if of.is_negative() { -self } else { self }.fit()
    }

    /// Sin signo: la parte entera y la decimal.
    fn parts(self) -> (Num, Num) {
        let a = self.abs();
        (a.trunc(), a - a.trunc())
    }
}

#[cfg(test)]
mod tests {
    use super::Angle::*;
    use super::*;
    use crate::number::Style;

    fn n(text: &str) -> Num {
        Num::parse(text).unwrap_or_else(|| panic!("«{text}» no es un número"))
    }

    fn o(out: Out) -> String {
        out.map_or_else(|e| format!("{e:?}"), |n| n.text(32, Style::Auto))
    }

    /// Los valores son de mpmath, con 60 cifras, cortados a 32.
    fn all(cases: &[(&str, Out, &str)]) {
        let bad: Vec<String> =
            cases.iter().filter(|c| o(c.1) != c.2).map(|c| format!("{} = {} y no {}", c.0, o(c.1), c.2)).collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn las_raices_y_las_potencias() {
        all(&[
            ("√2", n("2").sqrt(), "1.4142135623730950488016887242097"),
            ("√1e-7", n("1e-7").sqrt(), "0.00031622776601683793319988935444327"),
            ("√4", n("4").sqrt(), "2"),
            ("√0.0625", n("0.0625").sqrt(), "0.25"),
            ("√1e9000", n("1e9000").sqrt(), "1e+4500"),
            ("√0", n("0").sqrt(), "0"),
            ("√-1", n("-1").sqrt(), "Undefined"),
            ("∛10", n("10").cbrt(), "2.1544346900318837217592935665194"),
            ("∛-27", n("-27").cbrt(), "-3"),
            ("2^10", n("2").pow(n("10")), "1024"),
            ("2^0.5", n("2").pow(n("0.5")), "1.4142135623730950488016887242097"),
            ("1.5^2.5", n("1.5").pow(n("2.5")), "2.7556759606310753604719445840441"),
            ("2^-1000", n("2").pow(n("-1000")), "9.3326361850321887899008954472382e-302"),
            ("0.99^500", n("0.99").pow(n("500")), "0.0065704830424146329265011219377195"),
            ("(-2)^3", n("-2").pow(n("3")), "-8"),
            ("(-2)^-2", n("-2").pow(n("-2")), "0.25"),
            ("0^0", n("0").pow(n("0")), "1"),
            ("0^3", n("0").pow(n("3")), "0"),
            ("0^-1", n("0").pow(n("-1")), "ByZero"),
            ("(-8)^0.5", n("-8").pow(n("0.5")), "Undefined"),
            ("10^9999", n("10").pow(n("9999")), "1e+9999"),
            ("10^10000", n("10").pow(n("10000")), "Huge"),
            ("10^-20000", n("10").pow(n("-20000")), "0"),
            ("9^1e30", n("9").pow(n("1e30")), "Huge"),
            ("1^1e30", n("1").pow(n("1e30")), "1"),
            ("5ª raíz de 32", n("32").root(n("5")), "2"),
            ("3ª raíz de -8", n("-8").root(n("3")), "-2"),
            ("4ª raíz de -16", n("-16").root(n("4")), "Undefined"),
            ("-1ª raíz de 4", n("4").root(n("-1")), "0.25"),
            ("raíz 0", n("4").root(n("0")), "ByZero"),
        ]);
        assert!(n("2").pow(n("10")).unwrap().is_exact());
        // No queda una miga al volver.
        let two = n("2").sqrt().unwrap();
        assert_eq!(o((two * two - n("2")).fit()), "0");
    }

    #[test]
    fn exponenciales_y_logaritmos() {
        all(&[
            ("e^0", n("0").exp(), "1"),
            ("e^1", n("1").exp(), "2.7182818284590452353602874713527"),
            ("e^-0.5", n("-0.5").exp(), "0.60653065971263342360379953499118"),
            ("e^100", n("100").exp(), "2.68811714181613544841262555158e+43"),
            ("e^23000", n("23000").exp(), "5.9303971006953702309675115621995e+9988"),
            ("e^24000", n("24000").exp(), "Huge"),
            ("e^-24000", n("-24000").exp(), "0"),
            ("e^1e-20", n("1e-20").exp(), "1.00000000000000000001"),
            ("ln 1", n("1").ln(), "0"),
            ("ln 2", n("2").ln(), "0.69314718055994530941723212145818"),
            ("ln 10", n("10").ln(), "2.3025850929940456840179914546844"),
            ("ln 1.0000001", n("1.0000001").ln(), "9.9999995000000333333308333335333e-8"),
            ("ln 0.95", n("0.95").ln(), "-0.051293294387550533426196144254687"),
            ("ln 1e-30", n("1e-30").ln(), "-69.077552789821370520539743640531"),
            ("ln 123456789", n("123456789").ln(), "18.631401766168018033193933347963"),
            ("ln 0", n("0").ln(), "Undefined"),
            ("ln -1", n("-1").ln(), "Undefined"),
            ("log 1000", n("1000").log10(), "3"),
            ("log 1e-9", n("1e-9").log10(), "-9"),
            ("log 2", n("2").log10(), "0.30102999566398119521373889472449"),
            ("log 50", n("50").log10(), "1.6989700043360188047862611052755"),
            ("log₂ 8", n("8").log(n("2")), "3"),
            ("log₁ 8", n("8").log(n("1")), "ByZero"),
        ]);
        assert!(n("1000").log10().unwrap().is_exact());
    }

    #[test]
    fn los_angulos_de_siempre_salen_redondos() {
        all(&[
            ("sin 0º", n("0").sin(Degrees), "0"),
            ("sin 30º", n("30").sin(Degrees), "0.5"),
            ("sin 90º", n("90").sin(Degrees), "1"),
            ("sin 180º", n("180").sin(Degrees), "0"),
            ("sin -30º", n("-30").sin(Degrees), "-0.5"),
            ("sin 210º", n("210").sin(Degrees), "-0.5"),
            ("sin 3600000030º", n("3600000030").sin(Degrees), "0.5"),
            ("cos 60º", n("60").cos(Degrees), "0.5"),
            ("cos 90º", n("90").cos(Degrees), "0"),
            ("cos 180º", n("180").cos(Degrees), "-1"),
            ("tan 45º", n("45").tan(Degrees), "1"),
            ("tan 135º", n("135").tan(Degrees), "-1"),
            ("tan 90º", n("90").tan(Degrees), "Undefined"),
            ("tan 270º", n("270").tan(Degrees), "Undefined"),
            ("sin 100g", n("100").sin(Gradians), "1"),
            ("tan 50g", n("50").tan(Gradians), "1"),
            ("cos 100g", n("100").cos(Gradians), "0"),
            ("sin π", Num::PI.sin(Radians), "0"),
            ("cos π", Num::PI.cos(Radians), "-1"),
            ("sin 2π", (Num::PI * n("2")).sin(Radians), "0"),
            ("sin π/2", (Num::PI * n("0.5")).sin(Radians), "1"),
            ("tan π/2", (Num::PI * n("0.5")).tan(Radians), "Undefined"),
            ("sin π/6", Num::PI.over(n("6")).unwrap().sin(Radians), "0.5"),
            ("asin 0.5", n("0.5").asin(Degrees), "30"),
            ("asin 1", n("1").asin(Degrees), "90"),
            ("acos 0.5", n("0.5").acos(Degrees), "60"),
            ("acos -1", n("-1").acos(Degrees), "180"),
            ("acos 0", n("0").acos(Gradians), "100"),
            ("atan 1", n("1").atan(Degrees), "45"),
            ("asin 1.1", n("1.1").asin(Degrees), "Undefined"),
            ("acos -1.1", n("-1.1").acos(Radians), "Undefined"),
        ]);
    }

    #[test]
    fn los_demas_angulos() {
        all(&[
            ("sin 1", n("1").sin(Radians), "0.8414709848078965066525023216303"),
            ("cos 1", n("1").cos(Radians), "0.54030230586813971740093660744298"),
            ("tan 1", n("1").tan(Radians), "1.5574077246549022305069748074584"),
            ("sin 100", n("100").sin(Radians), "-0.50636564110975879365655761045979"),
            ("sin 1000000", n("1000000").sin(Radians), "-0.34999350217129295211765248678077"),
            ("cos 1e15", n("1e15").cos(Radians), "-0.51319373778697025223453613642316"),
            ("sin 0.001", n("0.001").sin(Radians), "0.00099999983333334166666646825397101"),
            ("sin 3.1415926535897932", n("3.1415926535897932").sin(Radians), "3.8462643383279502884197169399375e-17"),
            ("sin 1e30", n("1e30").sin(Radians), "Huge"),
            ("sin 45º", n("45").sin(Degrees), "0.70710678118654752440084436210485"),
            ("cos 10º", n("10").cos(Degrees), "0.98480775301220805936674302458952"),
            ("tan 30º", n("30").tan(Degrees), "0.57735026918962576450914878050196"),
            ("sin 123456789º", n("123456789").sin(Degrees), "-0.15643446504023086901010531946717"),
            ("asin 0.3", n("0.3").asin(Radians), "0.30469265401539750797200296122753"),
            ("acos 0.3", n("0.3").acos(Radians), "1.2661036727794991112593187304122"),
            ("atan 0.3", n("0.3").atan(Radians), "0.29145679447786709199560462143289"),
            ("atan 50", n("50").atan(Radians), "1.5507989928217460861705684947382"),
            ("atan -1e-10", n("-1e-10").atan(Radians), "-9.9999999999999999999666666666667e-11"),
            ("asin 0.9999999", n("0.9999999").asin(Radians), "1.5703491131956698812456876557601"),
            ("atan 0.3 en grados", n("0.3").atan(Degrees), "16.699244233993621840368847179984"),
            ("atan 1e5000", n("1e5000").atan(Degrees), "90"),
        ]);
    }

    #[test]
    fn las_hiperbolicas() {
        all(&[
            ("sinh 0", n("0").sinh(), "0"),
            ("sinh 0.001", n("0.001").sinh(), "0.0010000001666666750000001984127012"),
            ("sinh 2", n("2").sinh(), "3.6268604078470187676682139828013"),
            ("sinh -2", n("-2").sinh(), "-3.6268604078470187676682139828013"),
            ("cosh 2", n("2").cosh(), "3.7621956910836314595622134777737"),
            ("tanh 0.5", n("0.5").tanh(), "0.46211715726000975850231848364367"),
            ("tanh 50", n("50").tanh(), "1"),
            ("tanh -90000", n("-90000").tanh(), "-1"),
            ("sinh 30000", n("30000").sinh(), "Huge"),
            ("asinh 0.001", n("0.001").asinh(), "0.0009999998333334083332886905065724"),
            ("asinh 3", n("3").asinh(), "1.8184464592320668234836989635607"),
            ("asinh -3", n("-3").asinh(), "-1.8184464592320668234836989635607"),
            ("acosh 1", n("1").acosh(), "0"),
            ("acosh 3", n("3").acosh(), "1.7627471740390860504652186499596"),
            ("acosh 0.5", n("0.5").acosh(), "Undefined"),
            ("atanh 0.5", n("0.5").atanh(), "0.54930614433405484569762261846126"),
            ("atanh 0.001", n("0.001").atanh(), "0.0010000003333335333334761905873017"),
            ("atanh 1", n("1").atanh(), "Undefined"),
        ]);
    }

    #[test]
    fn el_factorial_tambien_con_decimales() {
        all(&[
            ("0!", n("0").factorial(), "1"),
            ("5!", n("5").factorial(), "120"),
            ("30!", n("30").factorial(), "2.6525285981219105863630848e+32"),
            ("0.5!", n("0.5").factorial(), "0.88622692545275801364908374167057"),
            ("-0.5!", n("-0.5").factorial(), "1.7724538509055160272981674833411"),
            ("-2.5!", n("-2.5").factorial(), "2.3632718012073547030642233111215"),
            ("4.7!", n("4.7").factorial(), "72.527634520222929046194756145967"),
            ("100.25!", n("100.25").factorial(), "2.9558374475433668949348698240973e+158"),
            ("3248!", n("3248").factorial(), "1.9736342530860425312047080034031e+9997"),
            ("3249!", n("3249").factorial(), "Huge"),
            ("1e100!", n("1e100").factorial(), "Huge"),
            ("-1!", n("-1").factorial(), "Undefined"),
            ("-5000.5!", n("-5000.5").factorial(), "0"),
        ]);
        assert!(n("20").factorial().unwrap().is_exact());
    }

    /// Lo que se distingue de 1 solo en lo que se pierde al redondear cuenta como 1.
    #[test]
    fn casi_uno_es_uno() {
        let near = n("10").pow(n("-1.8e-35")).unwrap();
        assert!(near < Num::ONE && (Num::ONE - near).is_zero(), "{near:?}");
        all(&[
            ("asen(~1)", near.asin(Degrees), "90"),
            ("asen(~-1)", (-near).asin(Degrees), "-90"),
            ("acos(~1)", near.acos(Degrees), "0"),
            ("acos(~-1)", (-near).acos(Degrees), "180"),
            ("atanh(~1)", near.atanh(), "Undefined"),
            ("log_~1(8)", n("8").log(near), "ByZero"),
            ("(~-3)!", (near - n("4")).factorial(), "Undefined"),
        ]);
    }

    /// Lo más raro que se puede escribir, por todas las funciones: que den algo o digan que no.
    #[test]
    fn ninguna_se_cae() {
        let near = n("10").pow(n("-1.8e-35")).unwrap();
        let third = Num::ONE.over(n("3")).unwrap();
        let mut odd: Vec<Num> = "0 1 2 3 0.5 1e-38 1e-37 1e-20 1e-5000 1e-9999 1e-10000 1e37 1e38 1e5000 1e9999 1e10000 89 90 \
                                 45 270 0.99999999999999999999999999999999999999 1.0000000000000000000000000000000000001 \
                                 99999999999999999999999999999999999999 100000 3249.5 170.5 23025.85 23030"
            .split_whitespace()
            .map(n)
            .collect();
        odd.extend([near, near.rounded(), third, Num::PI, Num::E, near - Num::ONE, near + n("2"), third * n("3")]);
        odd.extend(odd.clone().into_iter().map(|n| -n));
        for x in &odd {
            for unit in [Degrees, Radians, Gradians] {
                let _ = [x.sin(unit), x.cos(unit), x.tan(unit), x.asin(unit), x.acos(unit), x.atan(unit)];
            }
            let _ = [x.sqrt(), x.cbrt(), x.exp(), x.ln(), x.log10(), x.factorial(), x.to_dms(), x.from_dms()];
            let _ = [x.sinh(), x.cosh(), x.tanh(), x.asinh(), x.acosh(), x.atanh()];
            for y in &odd {
                let _ = [x.pow(*y), x.root(*y), x.log(*y), x.over(*y), x.modulo(*y)];
                let _ = [(*x + *y).fit(), (*x - *y).fit(), (*x * *y).fit()];
            }
        }
    }

    #[test]
    fn grados_minutos_y_segundos() {
        all(&[
            ("1.5º", n("1.5").to_dms(), "1.3"),
            ("-1.5125º", n("-1.5125").to_dms(), "-1.3045"),
            ("2º", n("2").to_dms(), "2"),
            ("1º 30′", n("1.3").from_dms(), "1.5"),
            ("-1º 30′ 45″", n("-1.3045").from_dms(), "-1.5125"),
        ]);
        let third = n("1").over(n("3")).unwrap();
        // Un tercio de grado son 20 minutos, y no 19 y 60 segundos.
        assert_eq!(o(third.to_dms()), "0.2");
    }
}
