pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub mods: u32,
    pub vk: u32,
}

/// Interpreta combinaciones como `alt+shift+h`.
pub fn parse(text: &str) -> Result<Chord, String> {
    let mut mods = 0;
    let mut vk = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        let m = match part.as_str() {
            "alt" => MOD_ALT,
            "ctrl" | "control" => MOD_CTRL,
            "shift" | "mayus" => MOD_SHIFT,
            "win" | "super" => MOD_WIN,
            key => {
                let code = key_code(key).ok_or_else(|| format!("tecla desconocida «{key}» en «{text}»"))?;
                if vk.replace(code).is_some() {
                    return Err(format!("«{text}» tiene más de una tecla"));
                }
                continue;
            }
        };
        mods |= m;
    }
    let vk = vk.ok_or_else(|| format!("«{text}» no tiene tecla"))?;
    let function_key = (0x70..=0x87).contains(&vk);
    // Un atajo global sin Alt, Ctrl o Win secuestraría la escritura normal.
    if mods & !MOD_SHIFT == 0 && !function_key {
        return Err(format!("«{text}» necesita alt, ctrl o win"));
    }
    Ok(Chord { mods, vk })
}

fn key_code(k: &str) -> Option<u32> {
    let mut chars = k.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase() as u32);
        }
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    Some(match k {
        "enter" | "return" => 0x0D,
        "space" => 0x20,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "plus" => 0xBB,
        "comma" => 0xBC,
        "minus" => 0xBD,
        "period" => 0xBE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinaciones() {
        assert_eq!(parse("alt+h"), Ok(Chord { mods: MOD_ALT, vk: 0x48 }));
        assert_eq!(parse("Ctrl + Shift + F12"), Ok(Chord { mods: MOD_CTRL | MOD_SHIFT, vk: 0x7B }));
        for s in ["h", "shift+a", "alt", "alt+h+j", "alt+ñ", "", "alt+f25"] {
            assert!(parse(s).is_err(), "{s}");
        }
    }
}
