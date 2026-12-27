//! Los enteros del modo de programador: de 8 a 64 bits, escritos en cuatro bases.

use crate::calc::{Func, Op};
use crate::number::{Fault, Num};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Base {
    Hex,
    #[default]
    Dec,
    Oct,
    Bin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bits {
    pub base: Base,
    /// 8, 16, 32 o 64.
    pub width: u32,
}

impl Base {
    pub const ALL: [Base; 4] = [Base::Hex, Base::Dec, Base::Oct, Base::Bin];

    pub fn radix(self) -> u32 {
        match self {
            Base::Hex => 16,
            Base::Dec => 10,
            Base::Oct => 8,
            Base::Bin => 2,
        }
    }

    /// Cada cuántas cifras se deja un hueco.
    pub fn group(self) -> usize {
        if matches!(self, Base::Hex | Base::Bin) { 4 } else { 3 }
    }
}

/// Una cifra, de 0 a F.
pub fn figure(d: u8) -> char {
    char::from_digit(u32::from(d), 16).unwrap_or('0').to_ascii_uppercase()
}

impl Bits {
    /// Lo que queda de un número en estos bits, con su signo.
    pub fn wrap(self, n: i128) -> i64 {
        let spare = 128 - self.width;
        ((n << spare) >> spare) as i64
    }

    pub fn fit(self, n: Num) -> Num {
        Num::int(self.wrap(n.whole().unwrap_or(0)))
    }

    fn all(self) -> u64 {
        u64::MAX >> (64 - self.width)
    }

    /// Los mismos bits, leídos sin signo.
    pub fn raw(self, n: i64) -> u64 {
        n as u64 & self.all()
    }

    /// El número más grande que se puede escribir.
    pub fn most(self) -> u64 {
        if self.base == Base::Dec { self.all() >> 1 } else { self.all() }
    }

    pub fn digits(self, mut n: u64) -> Vec<u8> {
        let radix = u64::from(self.base.radix());
        let mut out = vec![(n % radix) as u8];
        while n >= radix {
            n /= radix;
            out.push((n % radix) as u8);
        }
        out.reverse();
        out
    }

    /// Como se escribe en su base, con las cifras separadas en grupos.
    pub fn text(self, n: i64, group: Option<char>) -> String {
        let decimal = self.base == Base::Dec;
        let (n, minus, gap) = if decimal { (n.unsigned_abs(), n < 0, group) } else { (self.raw(n), false, Some(' ')) };
        let digits = self.digits(n);
        let mut out = String::from(if minus { "−" } else { "" });
        for (i, d) in digits.iter().enumerate() {
            if let Some(g) = gap.filter(|_| i > 0 && (digits.len() - i).is_multiple_of(self.base.group())) {
                out.push(g);
            }
            out.push(figure(*d));
        }
        out
    }

    pub fn binary(self, op: Op, a: i64, b: i64) -> Result<i64, Fault> {
        let (x, y) = (i128::from(a), i128::from(b));
        let by = || if b < 0 { Err(Fault::Undefined) } else { Ok(b.min(64) as u32) };
        Ok(self.wrap(match op {
            Op::Add => x + y,
            Op::Sub => x - y,
            Op::Mul => x * y,
            Op::Div if b == 0 && a != 0 => return Err(Fault::ByZero),
            Op::Div | Op::Mod if b == 0 => return Err(Fault::Undefined),
            Op::Div => x / y,
            Op::Mod => x % y,
            Op::And => x & y,
            Op::Or => x | y,
            Op::Xor => x ^ y,
            Op::Nand => !(x & y),
            Op::Nor => !(x | y),
            Op::Shl => x << by()?,
            Op::Shr => x >> by()?,
            Op::ShrLogical => i128::from(self.raw(a)) >> by()?,
            Op::Pow | Op::Root | Op::Log => return Err(Fault::Undefined),
        }))
    }

    /// Una función de un número. El acarreo es el bit que se salió la última vez que se giró con él.
    pub fn function(self, f: Func, n: i64, carry: &mut bool) -> Result<i64, Fault> {
        let raw = self.raw(n);
        let (first, last, high) = (raw >> (self.width - 1), raw & 1, self.width - 1);
        Ok(self.wrap(i128::from(match f {
            Func::Not => !raw,
            Func::RotateLeft => raw << 1 | first,
            Func::RotateRight => raw >> 1 | last << high,
            Func::CarryLeft => raw << 1 | u64::from(std::mem::replace(carry, first == 1)),
            Func::CarryRight => raw >> 1 | u64::from(std::mem::replace(carry, last == 1)) << high,
            _ => return Err(Fault::Undefined),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn bits(base: Base, width: u32) -> Bits {
        Bits { base, width }
    }

    const BYTE: Bits = bits(Base::Dec, 8);
    const QWORD: Bits = bits(Base::Dec, 64);

    #[test]
    fn cada_numero_en_sus_bits() {
        for (width, n, want) in [
            (8, 127, 127),
            (8, 128, -128),
            (8, 255, -1),
            (8, 256, 0),
            (8, -129, 127),
            (16, 40_000, -25_536),
            (32, 1 << 31, -(1i64 << 31)),
            (64, i64::MAX as i128 + 1, i64::MIN),
            (64, -1, -1),
        ] {
            assert_eq!(bits(Base::Dec, width).wrap(n), want, "{n} en {width}");
        }
        assert_eq!((BYTE.raw(-1), QWORD.raw(-1), BYTE.raw(5)), (255, u64::MAX, 5));
    }

    #[test]
    fn hasta_donde_se_puede_escribir() {
        for (base, width, most) in [
            (Base::Dec, 8, 127),
            (Base::Hex, 8, 255),
            (Base::Bin, 16, 65_535),
            (Base::Dec, 64, i64::MAX as u64),
            (Base::Oct, 64, u64::MAX),
        ] {
            assert_eq!(bits(base, width).most(), most, "{base:?} {width}");
        }
    }

    #[test]
    fn como_se_escribe() {
        let text = |base, width, n| bits(base, width).text(n, Some('.'));
        assert_eq!(text(Base::Dec, 64, 1_234_567), "1.234.567");
        assert_eq!(text(Base::Dec, 8, -128), "−128");
        assert_eq!(text(Base::Dec, 64, i64::MIN), "−9.223.372.036.854.775.808");
        assert_eq!(text(Base::Hex, 64, 0xDEADBEEF), "DEAD BEEF");
        assert_eq!(text(Base::Hex, 8, -1), "FF");
        assert_eq!(text(Base::Hex, 64, -1), "FFFF FFFF FFFF FFFF");
        assert_eq!(text(Base::Oct, 16, 0o1234567 & 0x7FFF), "34 567");
        assert_eq!(text(Base::Bin, 8, 10), "1010");
        assert_eq!(text(Base::Bin, 8, 0b10101), "1 0101");
        assert_eq!(text(Base::Bin, 64, 0), "0");
        assert_eq!(bits(Base::Dec, 32).text(1000, None), "1000");
    }

    #[test]
    fn las_operaciones_dan_la_vuelta() {
        let byte = |op, a, b| BYTE.binary(op, a, b);
        assert_eq!(byte(Op::Add, 127, 1), Ok(-128));
        assert_eq!(byte(Op::Sub, -128, 1), Ok(127));
        assert_eq!(byte(Op::Mul, 100, 3), Ok(44));
        assert_eq!(byte(Op::Div, -128, -1), Ok(-128));
        assert_eq!(QWORD.binary(Op::Mul, i64::MIN, i64::MIN), Ok(0));
        assert_eq!(QWORD.binary(Op::Mul, i64::MAX, i64::MAX), Ok(1));
        assert_eq!(QWORD.binary(Op::Div, i64::MIN, -1), Ok(i64::MIN));
        // Entre enteros, sin decimales, y el resto con el signo del primero.
        assert_eq!((byte(Op::Div, 7, 2), byte(Op::Div, -7, 2)), (Ok(3), Ok(-3)));
        assert_eq!((byte(Op::Mod, 7, 3), byte(Op::Mod, -7, 3)), (Ok(1), Ok(-1)));
        assert_eq!((byte(Op::Div, 7, 0), byte(Op::Div, 0, 0)), (Err(Fault::ByZero), Err(Fault::Undefined)));
        assert_eq!(byte(Op::Mod, 7, 0), Err(Fault::Undefined));
    }

    #[test]
    fn bit_a_bit() {
        let (a, b) = (0b1100, 0b1010);
        for (op, want) in
            [(Op::And, 0b1000), (Op::Or, 0b1110), (Op::Xor, 0b0110), (Op::Nand, !0b1000), (Op::Nor, !0b1110)]
        {
            assert_eq!(BYTE.binary(op, a, b), Ok(want), "{op:?}");
        }
    }

    #[test]
    fn desplazar_y_girar() {
        let byte = |op, a, b| BYTE.binary(op, a, b);
        assert_eq!((byte(Op::Shl, 1, 7), byte(Op::Shl, 3, 7)), (Ok(-128), Ok(-128)));
        assert_eq!((byte(Op::Shr, -128, 1), byte(Op::ShrLogical, -128, 1)), (Ok(-64), Ok(64)));
        // Más allá de los bits que hay no queda nada, o queda el signo.
        assert_eq!((byte(Op::Shl, 1, 8), byte(Op::Shr, 64, 100), byte(Op::Shr, -1, 100)), (Ok(0), Ok(0), Ok(-1)));
        assert_eq!((byte(Op::ShrLogical, -1, 8), QWORD.binary(Op::ShrLogical, -1, 63)), (Ok(0), Ok(1)));
        assert_eq!(byte(Op::Shl, 1, -1), Err(Fault::Undefined));

        let mut carry = false;
        let mut turn = |f, n| BYTE.function(f, n, &mut carry);
        assert_eq!((turn(Func::RotateLeft, -128), turn(Func::RotateRight, 1)), (Ok(1), Ok(-128)));
        // Con acarreo, lo que se sale entra la vez siguiente.
        assert_eq!(turn(Func::CarryLeft, -128), Ok(0));
        assert_eq!(turn(Func::CarryLeft, 0), Ok(1));
        assert_eq!(turn(Func::CarryRight, 1), Ok(0));
        assert_eq!(turn(Func::CarryRight, 0), Ok(-128));
        assert_eq!((turn(Func::Not, 0), turn(Func::Not, 5)), (Ok(-1), Ok(-6)));
        assert_eq!(turn(Func::Sqrt, 9), Err(Fault::Undefined));
    }
}
