//! Búsqueda del panel de inicio: programas por nombre y cuentas.

use crate::calc::{Calc, Marks};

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

/// Una cuenta escrita en el buscador, si lo es: cómo se enseña lo que vale y cómo se copia. La hace la
/// misma calculadora, y un número suelto no cuenta.
pub fn calculate(text: &str, marks: Marks, spanish: bool) -> Option<(String, String)> {
    let text = text.trim();
    let sign = |c| "+-−*×/÷x^%!√²³(".contains(c);
    // Casi todo lo que se busca no lleva cifras y signos a la vez. Lo que empieza por uno que necesita
    // algo delante es otra cosa: «x64», «+34 600 000».
    let could = text.contains(sign) && text.contains(|c: char| c.is_ascii_digit());
    if !could || text.starts_with(|c| "+*×/÷x^%!²³".contains(c)) || text.chars().count() > 100 {
        return None;
    }
    let mut c = Calc::new(crate::calculator::SHORT);
    let v = c.paste(text, marks).then(|| c.preview())??;
    let f = c.format(marks, spanish);
    Some((f.number(v), f.plain(v)))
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
        let es = Marks { point: ',', group: Some('.') };
        for (q, shown, copied) in [
            ("2+2*3", "8", "8"),
            ("(1,5 + 2.5) / 4", "1", "1"),
            ("10/4", "2,5", "2,5"),
            ("-2^2", "−4", "-4"),
            ("200*15%", "30", "30"),
            ("3x4", "12", "12"),
            // Lo mismo que da la calculadora.
            ("100+10%", "110", "110"),
            ("0,1+0,2-0,3", "0", "0"),
            ("1.234*1000", "1.234.000", "1234000"),
            ("raíz(16)+5!", "124", "124"),
            // Mientras se escribe, lo que lleve.
            ("2+2+", "4", "4"),
            ("(2+3", "5", "5"),
        ] {
            assert_eq!(calculate(q, es, true), Some((shown.into(), copied.into())), "{q}");
        }
        let en = Marks { point: '.', group: Some(',') };
        assert_eq!(calculate("1,234*1000.5", en, false), Some(("1,234,617".into(), "1234617".into())));
        for q in
            ["1/0", "42", "-42", "c++", "7-zip", "2+", "x64", "*3+1", "+34 600", "mp3", "2e", "log", "", "()", "(8)"]
        {
            assert_eq!(calculate(q, es, true), None, "{q}");
        }
        // Ni lo larguísimo ni lo que no cabe en ningún número entretienen al buscador.
        assert_eq!(calculate(&("(".repeat(90) + "1+1"), es, true), Some(("2".into(), "2".into())));
        assert_eq!(calculate(&"1+".repeat(80), es, true), None);
        assert_eq!(calculate(&("9^".repeat(30) + "9"), es, true), None);
    }
}
