//! Búsqueda del panel de inicio: programas por nombre y cuentas sencillas.

/// Minúsculas y sin tildes, para que «calculo» encuentre «Cálculo».
pub fn fold(s: &str) -> String {
    s.chars()
        // Algunos programas escriben la tilde como un signo aparte, detrás de su letra.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Qué tan bien responde `name` a `query`, ambos ya pasados por [`fold`].
/// `None` si no tiene nada que ver.
pub fn score(query: &str, name: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let short = -(name.chars().count().min(60) as i32);
    if name == query {
        return Some(1000);
    }
    if name.starts_with(query) {
        return Some(800 + short);
    }
    let words = || name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    if words().any(|w| w.starts_with(query)) {
        return Some(600 + short);
    }
    // Varias palabras en cualquier orden: «studio vis».
    let parts: Vec<&str> = query.split_whitespace().collect();
    if parts.len() > 1 && parts.iter().all(|p| words().any(|w| w.starts_with(p))) {
        return Some(500 + short);
    }
    if query.chars().count() > 1 && words().filter_map(|w| w.chars().next()).collect::<String>().starts_with(query) {
        return Some(450 + short);
    }
    if parts.iter().all(|p| name.contains(p)) {
        return Some(300 + short);
    }
    // Letras salteadas, solo desde tres para no llenar la lista de ruido.
    if query.chars().count() >= 3 {
        let mut it = name.chars();
        if query.chars().filter(|c| !c.is_whitespace()).all(|q| it.any(|c| c == q)) {
            return Some(100 + short);
        }
    }
    None
}

/// La dirección con la que se busca un texto en la web: `web` lleva «{}» en su sitio.
pub fn address(web: &str, text: &str) -> String {
    web.replacen("{}", &encode(text), 1)
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Resultado de una cuenta, si el texto lo es. Un número suelto no cuenta.
pub fn calculate(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() > 100 || !chars.iter().any(|c| "+-*/x×÷^%".contains(*c)) || !chars.iter().any(char::is_ascii_digit)
    {
        return None;
    }
    let mut p = Calc { chars: &chars, at: 0, depth: 0 };
    let v = p.sum()?;
    if p.at != chars.len() || !v.is_finite() {
        return None;
    }
    let s = format!("{v:.8}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    Some(if s == "-0" { "0".into() } else { s.replace('.', ",") })
}

struct Calc<'a> {
    chars: &'a [char],
    at: usize,
    depth: u8,
}

impl Calc<'_> {
    fn take(&mut self, any: &str) -> Option<char> {
        let c = *self.chars.get(self.at)?;
        any.contains(c).then(|| {
            self.at += 1;
            c
        })
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(op) = self.take("+-") {
            let r = self.product()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.signed()?;
        while let Some(op) = self.take("*/x×÷") {
            let r = self.signed()?;
            v = if matches!(op, '/' | '÷') { v / r } else { v * r };
        }
        Some(v)
    }
    fn signed(&mut self) -> Option<f64> {
        if self.take("-").is_some() {
            self.depth += 1;
            let v = if self.depth > 50 { None } else { self.signed() };
            self.depth -= 1;
            return v.map(|v| -v);
        }
        let base = self.atom()?;
        if self.take("^").is_some() {
            return Some(base.powf(self.signed()?));
        }
        Some(base)
    }
    fn atom(&mut self) -> Option<f64> {
        let v = if self.take("(").is_some() {
            self.depth += 1;
            if self.depth > 50 {
                return None;
            }
            let v = self.sum()?;
            self.take(")")?;
            self.depth -= 1;
            v
        } else {
            let start = self.at;
            while self.take("0123456789.,").is_some() {}
            self.chars[start..self.at].iter().collect::<String>().replace(',', ".").parse().ok()?
        };
        Some(if self.take("%").is_some() { v / 100.0 } else { v })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordena_como_se_espera() {
        let names =
            ["Visual Studio Code", "Visual Studio Installer", "Discord", "Steam", "Bloc de notas", "Calculadora"];
        let best = |q: &str| {
            let q = fold(q);
            let mut v: Vec<_> = names.iter().filter_map(|n| Some((score(&q, &fold(n))?, *n))).collect();
            v.sort_by_key(|a| std::cmp::Reverse(a.0));
            v.first().map(|x| x.1)
        };
        assert_eq!(best("ste"), Some("Steam"));
        assert_eq!(best("code"), Some("Visual Studio Code"));
        assert_eq!(best("vsi"), Some("Visual Studio Installer"));
        assert_eq!(best("notas"), Some("Bloc de notas"));
        assert_eq!(best("CÁLCU"), Some("Calculadora"));
        assert_eq!(best("dscrd"), Some("Discord"));
        assert_eq!(best("zzz"), None);
    }

    #[test]
    fn cuentas() {
        for (q, r) in [
            ("2+2*3", Some("8")),
            ("(1,5 + 2.5) / 4", Some("1")),
            ("10/4", Some("2,5")),
            ("-2^2", Some("-4")),
            ("200*15%", Some("30")),
            ("3x4", Some("12")),
            ("1/0", None),
            ("42", None),
            ("c++", None),
            ("7-zip", None),
            ("2+", None),
        ] {
            assert_eq!(calculate(q).as_deref(), r, "{q}");
        }
        assert_eq!(calculate(&format!("{}1+1", "(".repeat(90))), None);
    }
}
