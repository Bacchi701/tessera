//! Cambia un valor en el texto de la configuración sin tocar lo demás: los comentarios,
//! el orden y los espacios son de quien la escribió.

use std::ops::Range;

/// Dónde está un valor: su sección, cuál de ellas si se repite, y su nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub section: &'static str,
    pub nth: usize,
    pub key: &'static str,
}

enum Line<'a> {
    Section { name: &'a str, end: usize },
    Value { key: &'a str, value: Range<usize> },
}

/// Dónde hay que escribir un valor.
enum Spot {
    /// Ya está: en lugar del que hay.
    Here(Range<usize>),
    /// Falta, pero su sección empieza ahí.
    After(usize),
    Nowhere,
}

fn find(text: &str, at: Place) -> Spot {
    let lines = lines(text);
    let is = |l: &Line| matches!(l, Line::Section { name, .. } if *name == at.section);
    let Some((i, start)) = lines.iter().enumerate().filter(|(_, l)| is(l)).nth(at.nth) else { return Spot::Nowhere };
    for l in &lines[i + 1..] {
        match l {
            Line::Value { key, value } if *key == at.key => return Spot::Here(value.clone()),
            Line::Value { .. } => {}
            Line::Section { .. } => break,
        }
    }
    let Line::Section { end, .. } = *start else { return Spot::Nowhere };
    Spot::After(end)
}

fn put(text: &str, range: Range<usize>, new: &str) -> String {
    [&text[..range.start], new, &text[range.end..]].concat()
}

/// Pone un valor, ya escrito como va en el archivo. Si no estaba, lo añade al principio
/// de su sección, y si tampoco hay sección, al final. No hay dónde ponerlo cuando se
/// pide una sección repetida que no existe.
pub fn set(text: &str, at: Place, value: &str) -> Option<String> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let new = format!("{} = {value}{newline}", at.key);
    let gap = |before: &str| if before.is_empty() || before.ends_with('\n') { "" } else { newline };
    match find(text, at) {
        Spot::Here(old) => Some(put(text, old, value)),
        Spot::After(end) => Some(put(text, end..end, &format!("{}{new}", gap(&text[..end])))),
        Spot::Nowhere => (at.nth == 0).then(|| format!("{text}{}{newline}[{}]{newline}{new}", gap(text), at.section)),
    }
}

/// Lo mismo con un valor que está dentro de otro, como `colors = { acento = "…" }`.
pub fn set_inside(text: &str, at: Place, name: &str, value: &str) -> Option<String> {
    let Spot::Here(table) = find(text, at) else { return set(text, at, &format!("{{ {name} = {value} }}")) };
    let b = &text.as_bytes()[..table.end];
    if b.get(table.start) != Some(&b'{') {
        return None;
    }
    let mut i = table.start + 1;
    while i < b.len() && b[i] != b'}' {
        if b[i].is_ascii_whitespace() || b[i] == b',' {
            i += 1;
            continue;
        }
        let equals = i + b[i..].iter().position(|c| *c == b'=')?;
        let key = text[i..equals].trim();
        i = equals + 1;
        while b.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let end = value_end(b, i, true);
        if key == name {
            return Some(put(text, i..end, value));
        }
        i = end.max(i + 1);
    }
    let first = table.start + 1;
    Some(put(text, first..first, &format!(" {name} = {value},")))
}

/// Las secciones y los valores del archivo, sin mirar dentro de listas y textos, que
/// pueden ocupar varios renglones.
fn lines(text: &str) -> Vec<Line<'_>> {
    let b = text.as_bytes();
    let line_end = |i: usize| b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n + 1);
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_whitespace() => i += 1,
            b'#' => i = line_end(i),
            b'[' => {
                let end = line_end(i);
                let name = text[i..end].split('#').next().unwrap_or_default().trim();
                out.push(Line::Section { name: name.trim_matches(['[', ']']).trim(), end });
                i = end;
            }
            _ => {
                let start = i;
                while i < b.len() && !matches!(b[i], b'=' | b'\n') {
                    i = if matches!(b[i], b'"' | b'\'') { after_text(b, i) } else { i + 1 };
                }
                if b.get(i) != Some(&b'=') {
                    continue;
                }
                let key = text[start..i].trim();
                i += 1;
                while matches!(b.get(i), Some(b' ' | b'\t')) {
                    i += 1;
                }
                let end = value_end(b, i, false);
                out.push(Line::Value { key, value: i..end });
                i = line_end(end.max(i));
            }
        }
    }
    out
}

/// Dónde acaba un valor, sin el comentario ni los espacios que lo sigan. Los de dentro de
/// una tabla los separan comas.
fn value_end(b: &[u8], mut i: usize, inside: bool) -> usize {
    let (mut depth, mut end) = (0i32, i);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                i = after_text(b, i);
                end = i;
                continue;
            }
            b',' | b'}' if inside && depth <= 0 => break,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            b'#' if depth <= 0 => break,
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'\n' if depth <= 0 => break,
            _ => {}
        }
        if !b[i].is_ascii_whitespace() {
            end = i + 1;
        }
        i += 1;
    }
    end
}

/// Lo que hay después de un texto entre comillas.
fn after_text(b: &[u8], start: usize) -> usize {
    let quote = b[start];
    let long = b[start..].starts_with(&[quote; 3]);
    let closing: &[u8] = if long { &[quote; 3] } else { &[quote] };
    let mut i = start + closing.len();
    while i < b.len() && !b[i..].starts_with(closing) && (long || b[i] != b'\n') {
        i += if quote == b'"' && b[i] == b'\\' { 2 } else { 1 };
    }
    (i + closing.len()).min(b.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT, Settings};

    fn at(section: &'static str, key: &'static str) -> Place {
        Place { section, nth: 0, key }
    }

    #[test]
    fn solo_cambia_el_valor() {
        let new = set(DEFAULT, at("tiling", "gap_inner"), "12").unwrap();
        assert_eq!(new, DEFAULT.replace("gap_inner = 8", "gap_inner = 12"));
        assert_eq!(Settings::parse(&new).unwrap().tuning.gap_inner, 12);
        // Con comentario detrás, se queda donde estaba.
        let new = set(DEFAULT, at("bar", "position"), "\"top\"").unwrap();
        assert!(new.contains("position = \"top\"     # top, bottom"));
        // Se vuelve a lo de antes sin dejar rastro.
        assert_eq!(set(&new, at("bar", "position"), "\"bottom\"").unwrap(), DEFAULT);
    }

    #[test]
    fn anade_lo_que_falta() {
        let new = set(DEFAULT, at("borders", "nuevo"), "1").unwrap();
        assert!(new.contains("[borders]\nnuevo = 1\nenabled = true"));
        let new = set("[a]\r\nx = 1", at("b", "y"), "2").unwrap();
        assert_eq!(new, "[a]\r\nx = 1\r\n\r\n[b]\r\ny = 2\r\n");
        assert_eq!(set("[a]", at("a", "y"), "2").unwrap(), "[a]\ny = 2\n");
        assert_eq!(set("", at("a", "y"), "2").unwrap(), "\n[a]\ny = 2\n");
        assert_eq!(set("[[bar]]\n", Place { nth: 1, ..at("bar", "x") }, "2"), None);
    }

    #[test]
    fn no_se_confunde_con_lo_que_hay_dentro_de_otros_valores() {
        let text = "[a]\nlist = [ # [b]\n  \"x = 1\", ']',\n]\ntext = \"\"\"\nx = 2\n[b]\n\"\"\"\n\"x\" = 3\nx = 4 # fin\n[b]\nx = 5\n[[c]]\nx = 6\n[[c]]\ny = \"\\\"\" \nx = 7";
        let change = |section, nth, value: &str| set(text, Place { section, nth, key: "x" }, value).unwrap();
        assert_eq!(change("a", 0, "9"), text.replace("x = 4 #", "x = 9 #"));
        assert_eq!(change("b", 0, "9"), text.replace("x = 5", "x = 9"));
        assert_eq!(change("c", 0, "9"), text.replace("x = 6", "x = 9"));
        assert_eq!(change("c", 1, "9"), text.replace("x = 7", "x = 9"));
    }

    #[test]
    fn cambia_un_color_del_tema() {
        let colors = at("theme", "colors");
        let new = set_inside(DEFAULT, colors, "acento", "\"#BB9AF7\"").unwrap();
        assert_eq!(new, DEFAULT.replace("acento = \"#7AA2F7\"", "acento = \"#BB9AF7\""));
        assert_eq!(
            format!("{:?}", Settings::parse(&new).unwrap().look.accent),
            "Color { r: 187, g: 154, b: 247, a: 255 }"
        );
        // La última no lleva coma detrás.
        let new = set_inside(DEFAULT, colors, "rojo", "'x'").unwrap();
        assert!(new.contains("rojo = 'x' }\n"));
        assert_eq!(set_inside("[theme]", colors, "a", "1").unwrap(), "[theme]\ncolors = { a = 1 }\n");
        assert_eq!(set_inside("[theme]\ncolors = {}", colors, "a", "1").unwrap(), "[theme]\ncolors = { a = 1,}");
        assert_eq!(set_inside("[theme]\ncolors = 3", colors, "a", "1"), None);
    }

    #[test]
    fn un_archivo_roto_no_lo_cuelga() {
        for text in ["[", "x", "x =", "x = [", "x = \"", "x = \"\"\"", "= 3", "x = \"a\\", "ñ = 'á", "[a]\nk"] {
            let _ = set(text, at("a", "k"), "1");
        }
        for text in ["{", "{ a", "{ a =", "{ a = \"", "{ =, }", "{ a = [ }", "{ ñ = 'á"] {
            let _ = set_inside(&format!("[a]\nk = {text}"), at("a", "k"), "b", "1");
        }
    }
}
