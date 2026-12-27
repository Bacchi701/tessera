//! Archivos en el inicio: qué se pregunta al índice de Windows, a qué ruta corresponde cada
//! respuesta, en qué orden salen y cómo se lee cada fila.

use crate::search::{fold, score};
use crate::start::Item;
use serde::{Deserialize, Serialize};

/// Un archivo o una carpeta.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    pub path: String,
    pub folder: bool,
    /// Abrirlo puede ejecutar algo.
    pub runs: bool,
    /// Última modificación, en segundos desde 1970.
    pub changed: u64,
    /// Salió al mirar todos los nombres: va detrás de los demás.
    pub loose: bool,
}

/// Lo que se pide al proceso que busca, y lo que contesta. El número dice a cuál responde.
#[derive(Serialize, Deserialize)]
pub struct Question {
    pub n: u32,
    pub text: String,
    /// Ya no se va a escribir más: que no espere por si acaso.
    pub now: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Answer {
    pub n: u32,
    /// La búsqueda de Windows está apagada.
    pub off: bool,
    /// Falta lo que salga al mirar todos los nombres.
    pub more: bool,
    pub found: Vec<Found>,
}

/// Letras desde las que se busca, y desde las que se busca también a mitad de las palabras.
const FROM: usize = 2;
const INSIDE: usize = 3;
/// Filas que se enseñan.
pub const SHOWN: usize = 8;
/// Archivos por respuesta. Son más: al seguir escribiendo se eligen entre ellos mientras llega
/// la siguiente.
pub const KEPT: usize = 40;

/// Palabras que se tienen en cuenta.
const WORDS: usize = 8;
/// Por debajo son letras salteadas: con nombres de archivo saldría casi cualquiera.
const LEAST: i32 = 150;
/// Lo que suma haberse cambiado ahora mismo, y en cuántos días se queda en la mitad.
const RECENT: f64 = 60.0;
const HALF: f64 = 30.0;

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// Ya hay letras de sobra para buscar: con una sola saldría cualquier cosa.
pub fn enough(text: &str) -> bool {
    letters(text) >= FROM
}

/// Consulta de los nombres que tienen alguna palabra que empiece por cada una de las escritas,
/// fuera de las carpetas de `skip`. Nada si no se ha escrito ninguna. Contesta en milésimas.
pub fn by_words(text: &str, skip: &[String]) -> Option<String> {
    let one = |w: String| {
        // El 0 es el idioma, ninguno. Sin él vale el de Windows, con el que guardó los nombres.
        // Cada uno parte las palabras a su manera: «l'été» solo sale con el primero, y
        // «informe-marzo», con el segundo.
        let has = |language: &str| format!("CONTAINS(System.FileName, '\"{}*\"'{language})", quoted(&w));
        let simple = w.chars().all(char::is_alphanumeric);
        if simple { has(", 0") } else { format!("({} OR {})", has(", 0"), has("")) }
    };
    let words = text
        .split_whitespace()
        // Las comillas y el asterisco son de la consulta.
        .map(|w| w.replace(|c: char| c == '"' || c == '*' || c.is_control(), ""))
        .filter(|w| w.chars().any(char::is_alphanumeric));
    select(words.take(WORDS).map(one).collect(), skip)
}

/// Consulta de los nombres que llevan lo escrito en cualquier sitio, también a mitad de una
/// palabra o tras un guion, donde el índice no siempre las separa. Windows los mira todos.
pub fn anywhere(text: &str, skip: &[String]) -> Option<String> {
    let text = plain(text);
    if letters(&text) < INSIDE {
        return None;
    }
    let one = |w| format!("System.FileName LIKE '%{}%'", marked(w));
    select(text.split(' ').take(WORDS).map(one).collect(), skip)
}

fn quoted(s: &str) -> String {
    s.replace('\'', "''")
}

/// Cada letra, con tilde o sin ella.
fn marked(word: &str) -> String {
    const MARKS: &str = "áàäâãéèëêíìïîóòöôõúùüûñç";
    let one = |c: char| {
        let same: String = MARKS.chars().filter(|m| fold(&m.to_string()).starts_with(c)).collect();
        if same.is_empty() { c.to_string() } else { format!("[{c}{same}]") }
    };
    word.chars().map(one).collect()
}

fn select(all: Vec<String>, skip: &[String]) -> Option<String> {
    let skip: String =
        skip.iter().map(|f| format!(" AND NOT scope='file:{}'", quoted(&f.replace('\\', "/")))).collect();
    // El 2 son los ocultos.
    (!all.is_empty()).then(|| {
        format!(
            "SELECT TOP 200 System.ItemUrl, System.DateModified FROM SystemIndex WHERE scope='file:'{skip} \
             AND System.FileAttributes <> SOME BITWISE 2 AND {} ORDER BY System.DateModified DESC",
            all.join(" AND ")
        )
    })
}

/// Las rutas que puede nombrar una dirección del índice: tal cual y, si trae `%xx`, descifrada.
/// Solo de discos con letra: una carpeta de red apagada tardaría segundos en contestar.
pub fn paths(url: &str) -> Vec<String> {
    let Some(rest) = url.strip_prefix("file:") else { return vec![] };
    let rest = rest.strip_prefix("///").unwrap_or(rest);
    if !matches!(rest.as_bytes(), [drive, b':', b'/', _, ..] if drive.is_ascii_alphabetic()) {
        return vec![];
    }
    let mut out = vec![rest.replace('/', r"\")];
    out.extend(decoded(rest).map(|p| p.replace('/', r"\")));
    out
}

/// Con cada `%xx` cambiado por su letra, si alguno lo es.
fn decoded(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    let digit = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
    while i < b.len() {
        match (b[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                let c = (high * 16 + low) as u8;
                // En un nombre no puede haberlos: esto no era una clave.
                if c < b' ' || c == b'/' || c == b'\\' {
                    return None;
                }
                out.push(c);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().filter(|o| o != s)
}

/// Lo último de la ruta.
fn name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Lo que va tras el último punto, si es una extensión.
fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').filter(|(before, _)| !before.is_empty()).map(|(_, e)| e)
}

/// Las palabras, en minúsculas, sin tildes y separadas por un espacio.
fn plain(s: &str) -> String {
    let s = fold(s);
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Los primeros y, detrás, los de `rest` que no estén ya.
pub fn join(mut first: Vec<Found>, rest: Vec<Found>) -> Vec<Found> {
    for f in rest {
        if first.len() < KEPT && first.iter().all(|g| g.path != f.path) {
            first.push(Found { loose: true, ..f });
        }
    }
    first
}

/// Los que encajan, del mejor al peor.
pub fn rank(text: &str, all: &[Found], now: u64) -> Vec<usize> {
    let query = plain(text);
    if query.is_empty() {
        return vec![];
    }
    let value = |f: &Found| {
        let whole = name(&f.path);
        let ext = extension(whole).filter(|_| !f.folder);
        // Los programas ya salen arriba.
        if ext.is_some_and(|e| ["lnk", "url"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            return None;
        }
        let bare = ext.map_or(whole, |e| &whole[..whole.len() - e.len() - 1]);
        let best = [whole, bare].iter().filter_map(|n| score(&query, &plain(n))).max()?;
        let days = now.saturating_sub(f.changed) as f64 / 86_400.0;
        (best >= LEAST).then(|| best as f64 + RECENT * 0.5f64.powf(days / HALF))
    };
    let mut out: Vec<(usize, f64)> = all.iter().enumerate().filter_map(|(i, f)| Some((i, value(f)?))).collect();
    out.sort_by(|a, b| all[a.0].loose.cmp(&all[b.0].loose).then(b.1.total_cmp(&a.1)));
    out.into_iter().map(|(i, _)| i).collect()
}

/// Cómo se apunta en el registro lo que no se pudo abrir: ni lo que se buscó en la web ni el
/// nombre de un archivo de nadie. De un programa, su ruta.
pub fn discreet(target: &str) -> String {
    if let Some((kind, rest)) = target.split_once("://") {
        return format!("{kind}://{}/…", rest.split(['/', '?', '#']).next().unwrap_or_default());
    }
    if !matches!(target.as_bytes(), [_, b':', b'\\', ..]) {
        return target.into();
    }
    match extension(name(target)) {
        Some(e) if ["exe", "msc", "lnk"].iter().any(|p| e.eq_ignore_ascii_case(p)) => target.into(),
        Some(e) => format!("un archivo .{e}"),
        None => "un archivo o una carpeta".into(),
    }
}

/// Su fila: nombre con extensión, las dos últimas carpetas y un símbolo.
pub fn row(f: &Found) -> Item {
    let (folder, title) = f.path.rsplit_once('\\').unwrap_or(("", &f.path));
    let mut last: Vec<&str> = folder.rsplit('\\').take(2).collect();
    last.reverse();
    let mut detail = last.join(r"\");
    // La raíz de un disco.
    if detail.ends_with(':') {
        detail.push('\\');
    }
    Item { title: title.into(), detail, image: None, glyph: if f.folder { "folder" } else { kind(title) } }
}

/// El símbolo de cada clase de archivo.
fn kind(name: &str) -> &'static str {
    match extension(name).unwrap_or_default().to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "webp" | "bmp" | "heic" | "avif" | "tif" | "tiff" | "svg" => "photo",
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" | "mpg" | "mpeg" => "video",
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma" => "music",
        _ => "file",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::symbol;

    const NOW: u64 = 1_800_000_000;

    fn found(path: &str) -> Found {
        Found { path: path.into(), changed: NOW, ..Default::default() }
    }

    /// Los nombres que salen, de una lista fija.
    fn names(text: &str) -> Vec<String> {
        let mut all: Vec<Found> =
            ["informe.pdf", "Informe marzo.docx", "mi informe.txt", "foto de l'été 2024-08.jpg", "Steam.lnk"]
                .map(|n| found(&format!(r"C:\Users\x\Documents\{n}")))
                .into();
        all.push(Found { changed: NOW - 365 * 86_400, ..found(r"C:\x\acta a.txt") });
        all.push(found(r"C:\x\acta b.txt"));
        rank(text, &all, NOW).into_iter().map(|i| name(&all[i].path).to_string()).collect()
    }

    #[test]
    fn la_consulta_no_se_sale_de_sus_comillas() {
        let has = |text: &str, part: &str| {
            let sql = by_words(text, &[]).unwrap();
            assert!(sql.contains(&format!(" AND {part} ORDER BY ")), "{text}: {sql}");
        };
        let word = |w: &str| format!("CONTAINS(System.FileName, '\"{w}*\"', 0)");
        let odd = |w: &str| format!("({} OR CONTAINS(System.FileName, '\"{w}*\"'))", word(w));
        has("informe  - marzo", &format!("{} AND {}", word("informe"), word("marzo")));
        has("l'été", &odd("l''été"));
        has("informe-marzo 7", &format!("{} AND {}", odd("informe-marzo"), word("7")));
        has("a\" OR \"b*", &format!("{} AND {} AND {}", word("a"), word("OR"), word("b")));
        has("a\0b", &word("ab"));
        assert_eq!(by_words(&"palabra ".repeat(20), &[]).unwrap().matches("palabra").count(), 8);
        for text in ["", "  ", "\"", "* - *"] {
            assert_eq!(by_words(text, &[]), None);
        }
        let without = by_words("a", &[r"C:\Users\O'Neil\AppData".into()]).unwrap();
        assert!(without.contains("scope='file:' AND NOT scope='file:C:/Users/O''Neil/AppData' AND "), "{without}");
    }

    #[test]
    fn a_mitad_de_palabra() {
        let has = |text: &str, part: &str| {
            let sql = anywhere(text, &[]).unwrap();
            assert!(sql.contains(&format!(" AND {part} ORDER BY ")), "{text}: {sql}");
        };
        has("654", "System.FileName LIKE '%654%'");
        has("%Kgs_[7]'8", "System.FileName LIKE '%kgs%' AND System.FileName LIKE '%7%' AND System.FileName LIKE '%8%'");
        has("Kñü", "System.FileName LIKE '%k[nñ][uúùüû]%'");
        has("12-27", "System.FileName LIKE '%12%' AND System.FileName LIKE '%27%'");
        for text in ["", "-", "in", "a b"] {
            assert_eq!(anywhere(text, &[]), None, "{text}");
        }
    }

    #[test]
    fn de_la_direccion_a_la_ruta() {
        assert_eq!(paths("file:C:/x/a b #1 ñ.txt"), [r"C:\x\a b #1 ñ.txt"]);
        assert_eq!(paths("file:///D:/a.txt"), [r"D:\a.txt"]);
        assert_eq!(paths("file:C:/x/100%25.txt"), [r"C:\x\100%25.txt", r"C:\x\100%.txt"]);
        assert_eq!(paths("file:C:/x/%C3%B1u%20.txt"), [r"C:\x\%C3%B1u%20.txt", r"C:\x\ñu .txt"]);
        // Lo que descifrado no sería un nombre, solo tal cual.
        for odd in ["50%.txt", "a%2Fb.txt", "a%5Cb.txt", "a%00.txt", "a%FF.txt", "%", "%4"] {
            assert_eq!(paths(&format!("file:C:/{odd}")), [format!(r"C:\{odd}")]);
        }
        for no in ["file://servidor/x.txt", "mapi://x", "file:nada", "file:C:/", "file:C:x", ""] {
            assert!(paths(no).is_empty(), "{no}");
        }
    }

    #[test]
    fn primero_lo_que_mejor_encaja() {
        assert_eq!(names("informe"), ["informe.pdf", "Informe marzo.docx", "mi informe.txt"]);
        assert_eq!(names("informe pdf"), ["informe.pdf"]);
        assert_eq!(names("foto l'ete 2024-08"), ["foto de l'été 2024-08.jpg"]);
        assert!(names("ifm").is_empty() && names("steam").is_empty());
        assert!(names("").is_empty() && names("- .").is_empty());
    }

    #[test]
    fn a_igualdad_lo_reciente() {
        assert_eq!(names("acta"), ["acta b.txt", "acta a.txt"]);
        // Con el reloj atrasado, uno del futuro no se pierde.
        assert_eq!(rank("acta", &[found(r"C:\acta.txt")], 0), [0]);
    }

    #[test]
    fn los_sueltos_van_detras() {
        let loose = |path: &str| Found { loose: true, ..found(path) };
        let all = join(
            vec![found(r"C:\a\el informe.txt")],
            vec![found(r"C:\a\informe.txt"), found(r"C:\a\el informe.txt"), found(r"C:\b\informe.txt")],
        );
        assert_eq!(all, [found(r"C:\a\el informe.txt"), loose(r"C:\a\informe.txt"), loose(r"C:\b\informe.txt")]);
        assert_eq!(rank("informe", &all, NOW), [0, 1, 2]);
        // Y a mitad de palabra también valen, aunque sea solo una de ellas.
        assert_eq!(rank("forme", &all, NOW).len(), 3);
        assert_eq!(rank("forme el", &all, NOW), [0]);
        assert_eq!(join(vec![], vec![found("x"); 3]).len(), 1);
    }

    #[test]
    fn una_tilde_escrita_aparte_es_la_misma_letra() {
        assert_eq!(rank("reunion", &[found("C:\\x\\Reunio\u{301}n.txt")], NOW), [0]);
        assert_eq!(rank("reunio\u{301}n", &[found(r"C:\x\Reunión.txt")], NOW), [0]);
    }

    #[test]
    fn en_el_registro_no_queda_lo_que_se_busco() {
        for (target, want) in [
            ("https://www.google.com/search?q=algo+m%C3%ADo", "https://www.google.com/…"),
            ("steam://rungameid/70", "steam://rungameid/…"),
            (r"C:\Users\x\Documents\carta a Ana.docx", "un archivo .docx"),
            (r"C:\Users\x\Documents\Mis cosas", "un archivo o una carpeta"),
            (r"C:\Program Files\Cosa\cosa.EXE", r"C:\Program Files\Cosa\cosa.EXE"),
            (r"shell:AppsFolder\Cosa_123!App", r"shell:AppsFolder\Cosa_123!App"),
            ("ms-settings:sound", "ms-settings:sound"),
        ] {
            assert_eq!(discreet(target), want);
        }
    }

    #[test]
    fn la_fila_dice_donde_esta() {
        let row = |path: &str| {
            let r = row(&found(path));
            assert!(symbol(r.glyph).is_some());
            (r.title, r.detail, r.glyph)
        };
        let is = |title: &str, detail: &str, glyph| (title.to_string(), detail.to_string(), glyph);
        assert_eq!(row(r"C:\Users\x\Documents\2026\Casa\luz.pdf"), is("luz.pdf", r"2026\Casa", "file"));
        assert_eq!(row(r"D:\playa.JPG"), is("playa.JPG", r"D:\", "photo"));
        assert_eq!(row(r"D:\Discos\uno.flac"), is("uno.flac", r"D:\Discos", "music"));
        // Lo que va tras el punto no siempre es una extensión.
        assert_eq!(row(r"D:\Discos\.mp4"), is(".mp4", r"D:\Discos", "file"));
        let folder = Found { folder: true, ..found(r"D:\Discos\fotos.jpg") };
        assert_eq!(super::row(&folder).glyph, "folder");
        assert!(["video", "copy"].into_iter().all(|s| symbol(s).is_some()));
    }
}
