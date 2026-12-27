//! Programas que arrancan con la sesión: el interruptor de Windows, tal como
//! lo guarda en `StartupApproved`. Microsoft no lo documenta.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Approved {
    pub on: bool,
    /// Un valor que no se conoce: se enseña, pero no se toca.
    pub fixed: bool,
}

/// Sin valor, encendido.
pub fn approved(value: Option<&[u8]>) -> Approved {
    let (on, fixed) = match value.map(|v| v.first()) {
        None | Some(Some(2 | 6)) => (true, false),
        Some(Some(3 | 7)) => (false, false),
        // Windows da por apagado lo impar.
        Some(first) => (first.is_none_or(|b| b % 2 == 0), true),
    };
    Approved { on, fixed }
}

/// El valor que hay que escribir. Al apagar lleva cuándo se hizo.
pub fn approve(on: bool, now: u64) -> [u8; 12] {
    let mut v = [0; 12];
    v[0] = if on { 2 } else { 3 };
    if !on {
        v[4..].copy_from_slice(&now.to_le_bytes());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_interruptor_de_windows() {
        assert_eq!(approve(false, 0x0102030405060708), [3, 0, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(approve(true, 9), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let on = |b: u8| {
            let a = approved(Some(&[b, 0, 0, 0]));
            (a.on, a.fixed)
        };
        let all = [(true, false), (true, false), (false, false), (false, false), (false, true)];
        assert_eq!([on(2), on(6), on(3), on(7), on(9)], all);
        assert!(approved(None).on && !approved(None).fixed);
        assert!(approved(Some(&[])).fixed);
    }
}
