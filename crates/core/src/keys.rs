pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub mods: u32,
    pub vk: u32,
}

impl Chord {
    /// Como se escribe en un menú.
    pub fn label(&self, spanish: bool) -> String {
        self.caps(spanish).join("+")
    }

    /// El nombre de cada tecla, en el orden en que se dicen.
    pub fn caps(&self, spanish: bool) -> Vec<String> {
        let tr = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
        let mods = [
            (MOD_WIN, "Win".to_string()),
            (MOD_CTRL, "Ctrl".into()),
            (MOD_ALT, "Alt".into()),
            (MOD_SHIFT, tr("Mayús", "Shift")),
        ];
        let key = match self.vk {
            0x08 => tr("Retroceso", "Backspace"),
            0x09 => "Tab".into(),
            0x0D => tr("Intro", "Enter"),
            0x1B => "Esc".into(),
            0x20 => tr("Espacio", "Space"),
            0x21 => tr("RePág", "PgUp"),
            0x22 => tr("AvPág", "PgDn"),
            0x23 => tr("Fin", "End"),
            0x24 => tr("Inicio", "Home"),
            0x25 => "←".into(),
            0x26 => "↑".into(),
            0x27 => "→".into(),
            0x28 => "↓".into(),
            0x2D => "Insert".into(),
            0x2E => tr("Supr", "Del"),
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            0xBB => "+".into(),
            0xBC => ",".into(),
            0xBD => "-".into(),
            0xBE => ".".into(),
            vk => char::from_u32(vk).map(String::from).unwrap_or_default(),
        };
        let mods = mods.into_iter().filter(|(m, _)| self.mods & m != 0).map(|(_, name)| name);
        mods.chain([key]).collect()
    }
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
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase() as u32);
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

    #[test]
    fn se_leen_como_en_el_teclado() {
        let read = |s: &str, spanish| parse(s).unwrap().label(spanish);
        assert_eq!(read("shift+alt+q", true), "Alt+Mayús+Q");
        assert_eq!(read("shift+alt+q", false), "Alt+Shift+Q");
        assert_eq!(read("ctrl+win+enter", true), "Win+Ctrl+Intro");
        assert_eq!(read("alt+plus", true), "Alt++");
        assert_eq!(read("f12", true), "F12");
        assert_eq!(read("win+left", true), "Win+←");
        assert_eq!(read("alt+1", true), "Alt+1");
    }
}
