//! La luz nocturna, como la guarda Windows. No hay una forma documentada de encenderla: este valor es lo
//! que cambia la configuración, y Windows le hace caso en el acto.
//!
//! Aquí solo se entiende la forma que se conoce. Se lee entero, se vuelve a escribir y tiene que salir
//! idéntico; si no, Windows lo guarda ahora de otra manera y no se toca.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Night {
    pub on: bool,
    /// Cuándo se guardó, en segundos desde 1970. Windows no hace caso a uno más antiguo que el suyo.
    stamp: u64,
    /// Cuándo cambió, en las unidades de Windows.
    turned: u64,
}

/// Con lo que empieza todo lo que Windows guarda así.
const MARK: [u8; 4] = [0x43, 0x42, 1, 0];

impl Night {
    /// Ninguno si no es exactamente la forma que se conoce.
    pub fn read(data: &[u8]) -> Option<Night> {
        let (stamp, rest) = number(data.get(10..)?)?;
        let inner = rest.get(4..)?;
        let on = inner.get(4) == Some(&0x10);
        let (turned, _) = number(inner.get(if on { 11 } else { 9 }..)?)?;
        let night = Night { on, stamp, turned };
        (night.write() == data).then_some(night)
    }

    pub fn write(&self) -> Vec<u8> {
        let mut inner = MARK.to_vec();
        if self.on {
            inner.extend([0x10, 0]);
        }
        inner.extend([0xD0, 0x0A, 2, 0xC6, 0x14]);
        put(&mut inner, self.turned);
        inner.push(0);
        let mut all = MARK.to_vec();
        all.extend([0x0A, 2, 1, 0, 0x2A, 6]);
        put(&mut all, self.stamp);
        all.extend([0x2A, 0x2B, 0x0E]);
        put(&mut all, inner.len() as u64);
        all.extend(inner);
        all.extend([0; 3]);
        all
    }

    /// Encendida o apagada desde ahora, en segundos desde 1970.
    pub fn turn(self, on: bool, now: u64) -> Night {
        Night { on, stamp: now.max(self.stamp.saturating_add(1)), ..self }
    }
}

/// Un número de siete en siete bits, y lo que viene detrás.
fn number(data: &[u8]) -> Option<(u64, &[u8])> {
    let last = data.iter().take(10).position(|b| b & 0x80 == 0)?;
    let n = data[..=last].iter().rev().fold(0, |n, b| n << 7 | u64::from(b & 0x7F));
    Some((n, &data[last + 1..]))
}

fn put(to: &mut Vec<u8>, mut n: u64) {
    while n > 0x7F {
        to.push(n as u8 | 0x80);
        n >>= 7;
    }
    to.push(n as u8);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: &str = "43 42 01 00 0A 02 01 00 2A 06 F2 C8 DD FF 05 2A 2B 0E 15 43 42 01 00 10 00 D0 0A 02 C6 14 \
                      B8 8E 9D D0 B4 C0 AE E9 01 00 00 00 00";
    const OFF: &str = "43 42 01 00 0A 02 01 00 2A 06 ED C8 DD FF 05 2A 2B 0E 13 43 42 01 00 D0 0A 02 C6 14 \
                       B8 8E 9D D0 B4 C0 AE E9 01 00 00 00 00";

    fn bytes(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    #[test]
    fn sabe_si_esta_encendida() {
        let (on, off) = (Night::read(&bytes(ON)).unwrap(), Night::read(&bytes(OFF)).unwrap());
        assert_eq!((on.on, off.on), (true, false));
        assert_eq!((on.stamp, off.stamp), (1_610_048_626, 1_610_048_621));
        assert_eq!(on.turned, off.turned);
        assert_eq!((on.write(), off.write()), (bytes(ON), bytes(OFF)));
    }

    #[test]
    fn se_enciende_y_se_apaga() {
        let off = Night::read(&bytes(OFF)).unwrap();
        // El mismo valor, con la hora de ahora y lo que lo enciende.
        let on = off.turn(true, 1_610_048_626);
        assert_eq!(on.write(), bytes(ON));
        // Si el reloj va atrasado, uno más que el de antes.
        let back = on.turn(false, 5);
        assert_eq!((back.on, back.stamp), (false, on.stamp + 1));
        assert_eq!(Night::read(&back.write()), Some(back));
        let late = on.turn(false, u64::MAX);
        assert_eq!(Night::read(&late.write()), Some(late));
    }

    #[test]
    fn lo_que_no_se_conoce_no_se_toca() {
        for good in [bytes(ON), bytes(OFF)] {
            // Un byte de menos, uno de más o uno distinto en cualquier parte que no sea una hora.
            assert!((0..good.len()).all(|n| Night::read(&good[..n]).is_none()));
            assert_eq!(Night::read(&[&good[..], &[0]].concat()), None);
            let hours = [10..15, good.len() - 13..good.len() - 4];
            for i in 0..good.len() {
                for x in 1..=255u8 {
                    let mut other = good.clone();
                    other[i] ^= x;
                    let hour = hours.iter().any(|h| h.contains(&i));
                    match Night::read(&other) {
                        None => {}
                        Some(n) => assert!(hour && n.write() == other, "{i} {x}"),
                    }
                }
            }
        }
        assert_eq!(Night::read(&[]), None);
        // Un número escrito con más bytes de los que hacen falta no volvería a salir igual.
        let long = OFF.replace("ED C8 DD FF 05", "ED C8 DD FF 85 00");
        assert_eq!(Night::read(&bytes(&long)), None);
        // Y uno que no cabe tampoco vale.
        let huge = OFF.replace("ED C8 DD FF 05", "FF FF FF FF FF FF FF FF FF FF FF FF 01");
        assert_eq!(Night::read(&bytes(&huge)), None);
    }
}
