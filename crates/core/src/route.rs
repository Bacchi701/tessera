//! Las rutas de Windows como las ve una persona: sus trozos, la carpeta de encima, lo que se escribe a
//! mano y qué nombres valen.
//!
//! Van sin barra al final, salvo la de una unidad («C:\»).

/// Un trozo del camino: cómo se llama y a dónde lleva.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub name: String,
    pub path: String,
}

/// Lo que se ha escrito en la barra de direcciones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Una ruta entera: de una carpeta o de un archivo, si es que está.
    Path(String),
    /// Algo que solo entiende Windows, como «shell:startup».
    Windows(String),
    /// Una consola en la carpeta en la que se está.
    Console(&'static str),
}

/// Por qué no vale un nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Empty,
    /// Lleva una de estas: `\ / : * ? " < > |`.
    Sign,
    /// Windows se lo queda para sí, como «CON».
    Taken,
    Long,
}

/// Dónde acaba lo que no se puede quitar: «C:\» o «\\equipo\carpeta».
fn root(path: &str) -> usize {
    match path.strip_prefix(r"\\") {
        // El equipo y la carpeta que comparte van juntos.
        Some(rest) => rest.match_indices('\\').nth(1).map_or(path.len(), |(i, _)| i + 2),
        None => path.len().min(3),
    }
}

pub fn is_root(path: &str) -> bool {
    root(path) == path.len()
}

/// Están en la misma unidad, o en la misma carpeta de un equipo de la red.
pub fn is_same_root(a: &str, b: &str) -> bool {
    fn own(path: &str) -> &str {
        path[..root(path)].trim_end_matches('\\')
    }
    is_same(own(a), own(b))
}

/// Una que no cabe, sin lo de en medio: lo que importa es la unidad y la última carpeta.
pub fn shorten(path: &str, fits: impl Fn(&str) -> bool) -> String {
    let (own, mut rest) = path.split_at(root(path));
    if rest.is_empty() || fits(path) {
        return path.into();
    }
    let own = own.trim_end_matches('\\');
    while let Some((_, next)) = rest.split_once('\\') {
        rest = next;
        let short = format!(r"{own}\…\{rest}");
        if fits(&short) {
            return short;
        }
    }
    format!(r"…\{rest}")
}

/// De la unidad a la carpeta, las dos incluidas.
pub fn crumbs(path: &str) -> Vec<Crumb> {
    let start = root(path);
    let bars = path[start..].match_indices('\\').map(|(i, _)| start + i);
    let ends = bars.chain([path.len()]).filter(|end| *end > start);
    let crumb = |end: usize| Crumb { name: name(&path[..end]).into(), path: path[..end].into() };
    std::iter::once(start).chain(ends).map(crumb).collect()
}

pub fn parent(path: &str) -> Option<&str> {
    let start = root(path);
    (start < path.len()).then(|| &path[..path.rfind('\\').unwrap_or(0).max(start)])
}

/// Cómo se llama. De una unidad, «C:».
pub fn name(path: &str) -> &str {
    if is_root(path) { path.trim_end_matches('\\') } else { path.rsplit('\\').next().unwrap_or(path) }
}

pub fn join(folder: &str, name: &str) -> String {
    let bar = if folder.ends_with('\\') { "" } else { "\\" };
    format!("{folder}{bar}{name}")
}

/// Windows no distingue las mayúsculas, y mira las letras de una en una.
fn upper(text: &str) -> impl Iterator<Item = char> {
    text.chars().map(|c| {
        let mut up = c.to_uppercase();
        up.next().filter(|_| up.next().is_none()).unwrap_or(c)
    })
}

pub fn is_same(a: &str, b: &str) -> bool {
    upper(a).eq(upper(b))
}

/// Con qué se guarda una ruta para encontrarla luego. La tienen igual las que para Windows son la misma.
pub fn key(path: &str) -> String {
    upper(path).collect()
}

/// Está dentro de esa carpeta, o es ella.
pub fn is_in(path: &str, folder: &str) -> bool {
    let mut path = upper(path);
    let begins = upper(folder).all(|c| path.next() == Some(c));
    begins && (folder.ends_with('\\') || path.next().is_none_or(|c| c == '\\'))
}

/// Por dónde se va de una carpeta a algo que está dentro. Nada si es ella, y ninguno si no está dentro.
pub fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = |end: usize| path.char_indices().nth(end).map_or("", |(i, _)| &path[i..]);
    is_in(path, folder).then(|| rest(folder.chars().count()).trim_start_matches('\\'))
}

/// Lo último de una ruta, aunque no empiece en ninguna unidad.
pub fn last(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// La ruta de otro que está en el mismo sitio, aunque no empiece en ninguna unidad.
pub fn beside(path: &str, name: &str) -> String {
    format!("{}{name}", &path[..path.len() - last(path).len()])
}

/// Un nombre empieza por otro.
pub fn begins(name: &str, start: &str) -> bool {
    let mut name = upper(name);
    upper(start).all(|c| name.next() == Some(c))
}

/// La misma, con el principio que Windows pide para las que pasan de 260 letras. Con él no le quita nada.
pub fn long(path: &str) -> String {
    match path.strip_prefix(r"\\") {
        Some(rest) => format!(r"\\?\UNC\{rest}"),
        None => format!(r"\\?\{path}"),
    }
}

/// Lo que quiere decir lo que se ha escrito estando en `here`. `var` dice lo que vale una variable.
pub fn typed(text: &str, here: Option<&str>, var: impl Fn(&str) -> Option<String>) -> Option<Typed> {
    // Ningún nombre lleva comillas: son de copiarla de una consola.
    let text = text.replace('"', "");
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let small = text.to_ascii_lowercase();
    let own = small.strip_suffix(".exe").unwrap_or(&small);
    if let Some(name) = ["cmd", "powershell", "pwsh", "wt"].into_iter().find(|n| *n == own) {
        return Some(Typed::Console(name));
    }
    if small.starts_with("shell:") || small.starts_with("::{") {
        return Some(Typed::Windows(text.into()));
    }
    let whole = match small.strip_prefix("file:") {
        Some(rest) => from_link(&text[text.len() - rest.len()..]),
        None => expand(text, var).replace('/', "\\"),
    };
    let long = whole.strip_prefix(r"\\?\");
    let whole = match long.map(|l| (l, l.get(..4))) {
        Some((l, Some(unc))) if unc.eq_ignore_ascii_case(r"UNC\") => format!(r"\\{}", &l[4..]),
        Some((l, _)) => l.into(),
        None => whole,
    };
    // A partir de dónde se cuenta: lo que no se puede quitar, y las carpetas en las que se está.
    let (start, inside, rest) = if let Some(net) = whole.strip_prefix(r"\\") {
        let mut parts = net.split('\\').filter(|p| !p.is_empty());
        let mut own = || parts.next().map(bare).filter(|p| !p.is_empty() && *p != "?");
        // Un equipo entero, o lo que lleva «.» o «?» en su lugar, no son carpetas: que diga Windows qué son.
        let (Some(server), Some(share)) = (own(), own()) else {
            return Some(Typed::Windows(text.into()));
        };
        (format!(r"\\{server}\{share}"), "", parts.collect::<Vec<_>>())
    } else if let Some((drive, rest)) = drive(&whole) {
        (format!(r"{drive}:\"), "", rest.split('\\').collect())
    } else {
        let (start, inside) = here?.split_at(root(here?));
        (start.into(), if whole.starts_with('\\') { "" } else { inside }, whole.split('\\').collect())
    };
    let mut parts: Vec<&str> = vec![];
    for part in inside.split('\\').chain(rest) {
        match part {
            ".." => _ = parts.pop(),
            part => parts.extend(Some(bare(part)).filter(|p| !p.is_empty())),
        }
    }
    Some(Typed::Path(parts.iter().fold(start, |path, part| join(&path, part))))
}

/// Dice entera dónde está algo, se esté donde se esté.
pub fn is_whole(path: &str) -> bool {
    matches!(typed(path, None, |_| None), Some(Typed::Path(_)))
}

/// La letra de la unidad, en mayúscula, y lo que va detrás.
fn drive(path: &str) -> Option<(char, &str)> {
    let mut all = path.chars();
    let letter = all.next().filter(char::is_ascii_alphabetic)?;
    (all.next() == Some(':')).then(|| (letter.to_ascii_uppercase(), all.as_str()))
}

/// Pone lo que valen las variables, que van entre «%», y la carpeta de la persona, «~». Las que no existen
/// se dejan como están.
fn expand(text: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let home = text.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['\\', '/']));
    let (mut out, mut rest) = match home.and_then(|rest| Some((var("USERPROFILE")?, rest))) {
        Some((home, rest)) => (home, rest),
        None => (String::new(), text),
    };
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        match after.split_once('%').and_then(|(name, after)| Some((var(name)?, after))) {
            Some((value, after)) => {
                out.push_str(&value);
                rest = after;
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// La ruta de una dirección «file:», sin eso delante.
fn from_link(link: &str) -> String {
    let bytes = link.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while let Some(b) = bytes.get(i) {
        let two = bytes.get(i + 1..i + 3).filter(|_| *b == b'%').and_then(|two| std::str::from_utf8(two).ok());
        let code = two.and_then(|two| u8::from_str_radix(two, 16).ok());
        out.push(code.unwrap_or(*b));
        i += if code.is_some() { 3 } else { 1 };
    }
    let path = String::from_utf8_lossy(&out).replace('/', "\\");
    let bare = path.trim_start_matches('\\');
    if drive(bare).is_some() { bare.into() } else { format!(r"\\{bare}") }
}

/// Dónde está el punto de la extensión. Para Windows no lo es si detrás hay un espacio.
fn dot(name: &str) -> Option<usize> {
    name.rfind('.').filter(|i| !name[*i..].contains(' '))
}

/// Lo que va detrás del último punto, en minúsculas.
pub fn ext(name: &str) -> String {
    dot(name).map_or(String::new(), |i| name[i + 1..].to_lowercase())
}

/// Hasta dónde llega un nombre sin su extensión. Si no queda nada, el nombre entero.
pub fn stem(name: &str) -> usize {
    dot(name).filter(|i| *i > 0 && i + 1 < name.len()).unwrap_or(name.len())
}

/// Una carpeta con uno de esos códigos por extensión es para Windows otra cosa, que él sabe enseñar: así se hace, por
/// ejemplo, la que reúne todo su Panel de control.
pub fn is_object(name: &str) -> bool {
    let code = name.rsplit_once(".{").and_then(|(_, code)| code.strip_suffix('}')).unwrap_or_default();
    let parts: Vec<&str> = code.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.concat().bytes().all(|b| b.is_ascii_hexdigit())
}

/// Para Windows los espacios y los puntos de detrás no son del nombre.
fn bare(name: &str) -> &str {
    name.trim_end_matches([' ', '.'])
}

/// Como lo va a guardar Windows. Los espacios de delante sí los guarda, pero nadie los quiere.
pub fn tidy(name: &str) -> &str {
    bare(name).trim_start()
}

/// No puede estar en ningún nombre.
pub fn is_sign(c: char) -> bool {
    c < ' ' || r#"\/:*?"<>|"#.contains(c)
}

pub fn wrong(name: &str) -> Option<Wrong> {
    let own = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port = |rest: &str| {
        rest.chars().count() == 1 && rest.starts_with(['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'])
    };
    let taken = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&own.as_str())
        || ["COM", "LPT"].iter().any(|p| own.strip_prefix(p).is_some_and(port));
    if name.is_empty() {
        Some(Wrong::Empty)
    } else if name.contains(is_sign) {
        Some(Wrong::Sign)
    } else if taken {
        Some(Wrong::Taken)
    } else {
        // Windows cuenta en trozos de 16 bits.
        (name.encode_utf16().count() > 255).then_some(Wrong::Long)
    }
}

/// De los comprimidos que Windows sabe abrir, los que llevan varias cosas y los que solo son otra cosa más pequeña.
const PACKS: [&str; 8] = ["zip", "7z", "rar", "tar", "tgz", "tbz2", "txz", "tzst"];
const SMALL: [&str; 4] = ["gz", "bz2", "xz", "zst"];

pub fn is_packed(name: &str) -> bool {
    let ext = ext(name);
    PACKS.iter().chain(&SMALL).any(|e| *e == ext)
}

/// Cómo se llama la carpeta para lo que lleva un comprimido.
pub fn unpacked(name: &str) -> &str {
    let mut own = &name[..stem(name)];
    if SMALL.contains(&&ext(name)[..]) && ext(own) == "tar" {
        own = &own[..stem(own)];
    }
    // Un nombre que solo son puntos no le vale a nadie.
    Some(bare(own)).filter(|own| !own.is_empty()).unwrap_or(name)
}

/// Cómo se llama un comprimido que lleva eso.
pub fn packed(name: &str, folder: bool) -> String {
    let own = if folder { name.len() } else { stem(name) };
    format!("{}.zip", &name[..own])
}

/// Así puede haber llamado Windows a un comprimido que lleva eso: con su nombre, entero o hasta el último punto, y un
/// número detrás si ya había otro.
pub fn is_pack_of(zip: &str, name: &str) -> bool {
    let Some(own) = zip.strip_suffix(".zip") else { return false };
    let number = own.strip_suffix(')').and_then(|t| t.rsplit_once(" (")).filter(|(_, n)| n.parse::<u32>().is_ok());
    let cut = name.rsplit_once('.').map_or(name, |(own, _)| own);
    [own, number.map_or(own, |(own, _)| own)].iter().any(|own| *own == name || *own == cut)
}

/// Ese nombre u otro parecido que no esté cogido: «Nueva carpeta (2)».
pub fn free(name: &str, folder: bool, is_taken: impl Fn(&str) -> bool) -> String {
    let (own, ext) = name.split_at(if folder { name.len() } else { stem(name) });
    let others = (2..).map(|n: u32| format!("{own} ({n}){ext}"));
    std::iter::once(name.to_string()).chain(others).find(|n| !is_taken(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    #[test]
    fn los_trozos_de_un_camino() {
        let all = |path: &str| crumbs(path).into_iter().map(|c| (c.name, c.path)).collect::<Vec<_>>();
        let own = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(all(r"C:\"), own(&[("C:", r"C:\")]));
        assert_eq!(
            all(r"C:\Users\Ana María\Año 2026"),
            own(&[
                ("C:", r"C:\"),
                ("Users", r"C:\Users"),
                ("Ana María", r"C:\Users\Ana María"),
                ("Año 2026", r"C:\Users\Ana María\Año 2026")
            ])
        );
        let net = (r"\\equipo\fotos", r"\\equipo\fotos");
        assert_eq!(all(r"\\equipo\fotos"), own(&[net]));
        assert_eq!(all(r"\\equipo\fotos\2026"), own(&[net, ("2026", r"\\equipo\fotos\2026")]));
    }

    #[test]
    fn la_de_encima_y_el_nombre() {
        for (path, up, own) in [
            (r"C:\", None, "C:"),
            (r"C:\a", Some(r"C:\"), "a"),
            (r"C:\a\b c", Some(r"C:\a"), "b c"),
            (r"\\e\f", None, r"\\e\f"),
            (r"\\e\f\g", Some(r"\\e\f"), "g"),
        ] {
            assert_eq!((parent(path), name(path)), (up, own), "{path}");
            assert_eq!(is_root(path), up.is_none(), "{path}");
            if let Some(up) = up {
                assert_eq!(join(up, own), path);
            }
        }
    }

    #[test]
    fn la_misma_unidad() {
        for (a, b, yes) in [
            (r"C:\a\b", r"c:\", true),
            (r"C:\a", r"D:\a", false),
            (r"\\e\f\g", r"\\E\f", true),
            (r"\\e\f\g", r"\\e\g", false),
            (r"\\e\f", r"C:\", false),
        ] {
            assert_eq!((is_same_root(a, b), is_same_root(b, a)), (yes, yes), "{a} {b}");
        }
    }

    #[test]
    fn cual_esta_dentro_de_cual() {
        assert!(is_same(r"C:\Año\UNO", r"c:\aÑO\uno") && !is_same(r"C:\a", r"C:\b"));
        for (path, folder, yes) in [
            (r"C:\a\b", r"c:\A", true),
            (r"C:\a", r"C:\a", true),
            (r"C:\ab", r"C:\a", false),
            (r"C:\a", r"C:\a\b", false),
            (r"C:\a", r"C:\", true),
            (r"D:\a", r"C:\", false),
            (r"\\e\f\g", r"\\E\F", true),
            (r"\\e\fg", r"\\e\f", false),
        ] {
            assert_eq!(is_in(path, folder), yes, "{path} en {folder}");
        }
    }

    #[test]
    fn por_donde_se_va_a_lo_de_dentro() {
        for (path, folder, rest) in [
            (r"C:\a\b\c d", r"c:\A", Some(r"b\c d")),
            (r"C:\a", r"C:\a", Some("")),
            (r"C:\ab", r"C:\a", None),
            (r"C:\a", r"C:\", Some("a")),
            (r"\\e\f\g\h", r"\\E\F", Some(r"g\h")),
            // No ocupan lo mismo aunque para Windows sean la misma letra.
            ("C:\\\u{2C65}\\é", "C:\\\u{23A}", Some("é")),
            (r"C:\ñañ\abc", r"C:\ÑAÑ", Some("abc")),
        ] {
            assert_eq!(below(path, folder), rest, "{path} en {folder}");
        }
        assert_eq!([r"a\b\c", "abc", "a", ""].map(last), ["c", "abc", "a", ""]);
        assert_eq!([r"a\b\c", "abc", r"C:\é"].map(|p| beside(p, "ñ d")), [r"a\b\ñ d", "ñ d", r"C:\ñ d"]);
    }

    #[test]
    fn las_que_no_caben() {
        let is = |path: &str, most: usize, want: &str| {
            assert_eq!(shorten(path, |own| own.chars().count() <= most), want, "«{path}» en {most}");
        };
        let path = r"C:\Users\yo\fotos\2024\verano";
        is(path, 29, path);
        is(path, 28, r"C:\…\yo\fotos\2024\verano");
        is(path, 25, r"C:\…\yo\fotos\2024\verano");
        is(path, 24, r"C:\…\fotos\2024\verano");
        is(path, 11, r"C:\…\verano");
        // La última siempre, aunque tampoco quepa.
        is(path, 10, r"…\verano");
        is(path, 1, r"…\verano");
        is(r"D:\verano", 1, r"…\verano");
        // En la red, el equipo y lo que comparte van juntos.
        is(r"\\nas\fotos\2024\verano", 22, r"\\nas\fotos\…\verano");
        is(r"\\nas\fotos\2024", 9, r"…\2024");
        // De una unidad entera no hay nada que quitar.
        for path in [r"C:\", r"\\nas\fotos"] {
            is(path, 1, path);
        }
    }

    #[test]
    fn lo_que_empieza_igual() {
        assert!(begins("Ñandú", "ñan") && begins("a", "") && begins("a", "A") && begins("Straße", "STRAß"));
        assert!(!begins("nandú", "ñ") && !begins("a", "ab") && !begins("", "a"));
    }

    #[test]
    fn las_rutas_largas_llevan_su_principio() {
        for (path, to) in
            [(r"C:\", r"\\?\C:\"), (r"D:\Juegos", r"\\?\D:\Juegos"), (r"\\equipo\fotos\x", r"\\?\UNC\equipo\fotos\x")]
        {
            assert_eq!(long(path), to);
        }
    }

    #[test]
    fn lo_que_se_escribe_en_la_barra() {
        let var = |v: &str| match v.to_uppercase().as_str() {
            "USERPROFILE" => Some(r"C:\Users\ana".into()),
            "PUBLIC" => Some(r"C:\Users\Public\".into()),
            _ => None,
        };
        let go = |text: &str| typed(text, Some(r"C:\a\b"), var);
        let path = |p: &str| Some(Typed::Path(p.into()));
        for (text, to) in [
            (r"D:\x\y", r"D:\x\y"),
            (r"d:\x\", r"D:\x"),
            ("c:", r"C:\"),
            ("D:/fotos//2026/", r"D:\fotos\2026"),
            ("  \"C:\\con espacios\"  ", r"C:\con espacios"),
            ("C:\\\"con espacios\"\\x", r"C:\con espacios\x"),
            ("sub", r"C:\a\b\sub"),
            (r".\sub", r"C:\a\b\sub"),
            ("..", r"C:\a"),
            (r"..\..\..\x", r"C:\x"),
            (r"\x", r"C:\x"),
            (r"D:\x\..\y\.\z", r"D:\y\z"),
            (r"D:\x. \ y...\", r"D:\x\ y"),
            ("~", r"C:\Users\ana"),
            (r"~\Desktop", r"C:\Users\ana\Desktop"),
            ("%userprofile%", r"C:\Users\ana"),
            (r"%PUBLIC%\x", r"C:\Users\Public\x"),
            (r"C:\100% real\50%", r"C:\100% real\50%"),
            (r"C:\%nada%\x", r"C:\%nada%\x"),
            ("file:///C:/Mis%20cosas/a%C3%B1o.txt", r"C:\Mis cosas\año.txt"),
            ("file://equipo/fotos/x", r"\\equipo\fotos\x"),
            (r"\\equipo\fotos\", r"\\equipo\fotos"),
            (r"\\equipo\fotos\..\..\x", r"\\equipo\fotos\x"),
            (r"\\?\C:\largo", r"C:\largo"),
            (r"\\?\UNC\equipo\fotos", r"\\equipo\fotos"),
            (r"\\wsl.localhost\Ubuntu\home", r"\\wsl.localhost\Ubuntu\home"),
        ] {
            assert_eq!(go(text), path(to), "{text}");
        }
        for text in [
            "shell:startup",
            "SHELL:Downloads",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            r"\\equipo",
            r"\\equipo\",
            r"\\equipo\..",
            r"\\.\pipe\x",
        ] {
            assert_eq!(go(text), Some(Typed::Windows(text.into())), "{text}");
        }
        for (text, what) in
            [("cmd", "cmd"), ("CMD.exe", "cmd"), ("powershell", "powershell"), ("pwsh", "pwsh"), ("wt ", "wt")]
        {
            assert_eq!(go(text), Some(Typed::Console(what)), "{text}");
        }
        assert_eq!((go(""), go("  "), go("\"\"")), (None, None, None));
        // Desde Inicio no hay carpeta: lo que no es una ruta entera no lleva a ningún sitio.
        let home = |text: &str| typed(text, None, var);
        assert_eq!((home("sub"), home(r"\x"), home("..")), (None, None, None));
        assert_eq!(home(r"D:\x"), path(r"D:\x"));
        assert_eq!(home("%userprofile%"), path(r"C:\Users\ana"));
        assert_eq!(home("cmd"), Some(Typed::Console("cmd")));
    }

    /// Se escriba lo que se escriba, lo que sale es una ruta entera, sin vueltas y con todos sus trozos.
    #[test]
    fn al_azar() {
        let signs = [
            "\\", "\\", "\\", "/", ":", ".", "..", " ", "%", "~", "\"", "a", "C:", r"C:\", "ñ", "😀", "?", "*", "1",
            "%A%", "%41", "file:", "\\\\",
        ];
        for seed in 0..20_000 {
            let mut dice = Dice::new(seed);
            let text: String = (0..dice.below(9)).map(|_| signs[dice.below(signs.len())]).collect();
            let var = |v: &str| (v == "A").then(|| r"D:\uno\".to_string());
            let here = [None, Some(r"C:\"), Some(r"C:\x\y"), Some(r"\\e\f\g")][dice.below(4)];
            let Some(Typed::Path(path)) = typed(&text, here, var) else { continue };
            let all = crumbs(&path);
            assert_eq!(all.last().map(|c| c.path.as_str()), Some(path.as_str()), "{text}");
            assert_eq!(typed(&path, here, |_| None), Some(Typed::Path(path.clone())), "{text}");
            assert_eq!((all.len() == 1, parent(&path).is_none()), (is_root(&path), is_root(&path)), "{text}");
            for (up, down) in all.iter().zip(all.iter().skip(1)) {
                assert_eq!(parent(&down.path), Some(up.path.as_str()), "{text}");
                assert_eq!((join(&up.path, &down.name), name(&down.path)), (down.path.clone(), down.name.as_str()));
                assert!(is_in(&down.path, &up.path) && !is_in(&up.path, &down.path), "{text}");
            }
        }
    }

    #[test]
    fn las_carpetas_que_para_windows_son_otra_cosa() {
        let all = "{ED7BA470-8E54-465E-825C-99712043E01C}";
        for name in [format!("Todo.{all}"), format!("a.b.{}", all.to_lowercase()), format!(".{all}")] {
            assert!(is_object(&name), "{name}");
        }
        for name in [
            "Todo".into(),
            all.into(),
            format!("Todo{all}"),
            format!("Todo.{all}.bak"),
            format!("Todo.{all} "),
            all.replace('-', ""),
            format!("Todo.{}", all.replace('-', "0")),
            format!("Todo.{}", all.replace("ED", "GD")),
            format!("Todo.{}", all.replace("ED", "ñD")),
            format!("Todo.{}", &all[..37]),
            format!("Todo.({})", &all[1..37]),
        ] {
            assert!(!is_object(&name), "{name}");
        }
    }

    #[test]
    fn la_extension_y_lo_que_se_elige_al_cambiar_el_nombre() {
        for (name, own, up_to) in [
            ("nota.TXT", "txt", "nota"),
            ("copia.tar.gz", "gz", "copia.tar"),
            ("a.c", "c", "a"),
            ("LEEME", "", "LEEME"),
            (".gitignore", "gitignore", ".gitignore"),
            ("raro.", "", "raro."),
            ("Dr. No", "", "Dr. No"),
            ("a.b c.txt", "txt", "a.b c"),
            ("año.ÑU", "ñu", "año"),
        ] {
            assert_eq!((ext(name).as_str(), &name[..stem(name)]), (own, up_to), "{name}");
        }
    }

    #[test]
    fn los_nombres_que_no_valen() {
        assert_eq!(tidy("  hola . . "), "hola");
        assert_eq!(tidy("hola.txt"), "hola.txt");
        for (name, why) in [
            ("hola", None),
            (".gitignore", None),
            ("consola", None),
            ("COM10", None),
            ("com", None),
            ("", Some(Wrong::Empty)),
            ("a/b", Some(Wrong::Sign)),
            ("¿qué?", Some(Wrong::Sign)),
            ("a\tb", Some(Wrong::Sign)),
            ("con", Some(Wrong::Taken)),
            ("NUL.txt", Some(Wrong::Taken)),
            ("nul .a.b", Some(Wrong::Taken)),
            ("Com1", Some(Wrong::Taken)),
            ("lpt9.x", Some(Wrong::Taken)),
            ("COM¹", Some(Wrong::Taken)),
        ] {
            assert_eq!(wrong(name), why, "{name}");
        }
        for n in "123456789¹²³".chars() {
            assert_eq!([wrong(&format!("com{n}")), wrong(&format!("LPT{n}.txt"))], [Some(Wrong::Taken); 2], "{n}");
        }
        // Windows cuenta en trozos de 16 bits, y una carita son dos.
        assert_eq!((wrong(&"ñ".repeat(255)), wrong(&"ñ".repeat(256))), (None, Some(Wrong::Long)));
        assert_eq!((wrong(&"😀".repeat(127)), wrong(&"😀".repeat(128))), (None, Some(Wrong::Long)));
    }

    #[test]
    fn un_nombre_que_no_este_cogido() {
        let taken = |all: &'static [&'static str]| move |n: &str| all.contains(&n);
        assert_eq!(free("Nueva carpeta", true, taken(&[])), "Nueva carpeta");
        assert_eq!(free("Nueva carpeta", true, taken(&["Nueva carpeta"])), "Nueva carpeta (2)");
        assert_eq!(free("v1.0", true, taken(&["v1.0", "v1.0 (2)"])), "v1.0 (3)");
        assert_eq!(free("texto.txt", false, taken(&["texto.txt"])), "texto (2).txt");
        assert_eq!(free("LEEME", false, taken(&["LEEME"])), "LEEME (2)");
        assert_eq!(free(".env", false, taken(&[".env"])), ".env (2)");
    }

    /// Lo que sale de un comprimido se llama como él, y un comprimido nuevo, como lo primero que lleva.
    #[test]
    fn los_comprimidos() {
        for (name, own) in [
            ("fotos.zip", "fotos"),
            ("Fotos.ZIP", "Fotos"),
            ("v1.2.7z", "v1.2"),
            ("a b.rar", "a b"),
            ("cosas.tar", "cosas"),
            ("cosas.tgz", "cosas"),
            ("cosas.tbz2", "cosas"),
            ("cosas.txz", "cosas"),
            ("cosas.tzst", "cosas"),
            // De dos en dos.
            ("cosas.tar.gz", "cosas"),
            ("v2.0.TAR.bz2", "v2.0"),
            ("cosas.tar.xz", "cosas"),
            ("cosas.tar.zst", "cosas"),
            ("nota.txt.gz", "nota.txt"),
            ("cosas.tar.zip", "cosas.tar"),
            // Windows no dejaría que una carpeta acabara así.
            ("puntos...zip", "puntos"),
            ("espacio .tar.gz", "espacio"),
            // Si no queda nada, como él.
            (".zip", ".zip"),
            (".tar.gz", ".tar"),
            ("....zip", "....zip"),
        ] {
            assert_eq!((is_packed(name), unpacked(name)), (true, own), "{name}");
        }
        for name in ["zip", "a.txt", "a.zip.txt", "a. zip", "a.iso", "a.jar", "a.docx", "", "a.gz "] {
            assert!(!is_packed(name), "{name}");
        }
        for (name, folder, own) in [
            ("nota.txt", false, "nota.zip"),
            ("fotos", true, "fotos.zip"),
            ("v1.2", true, "v1.2.zip"),
            ("LEEME", false, "LEEME.zip"),
            (".gitignore", false, ".gitignore.zip"),
            (".git", true, ".git.zip"),
            ("a.tar", false, "a.zip"),
        ] {
            assert_eq!(packed(name, folder), own);
            assert!(is_pack_of(own, name) && is_pack_of(&free(own, false, |n| n == own), name), "{own}");
        }
        // Los que hace Windows, que no los llama siempre igual.
        for (own, name) in [("v1.zip", "v1.2"), (".zip", ".git"), ("a (2).zip", "a (2).txt"), ("a (3).zip", "a.zip")] {
            assert!(is_pack_of(own, name), "{own}");
        }
        for own in ["b.zip", "a", "a.7z", "ab.zip", "a (b).zip", "a (2)b.zip", ".zip", " (2).zip", "a.txt"] {
            assert!(!is_pack_of(own, "a.txt"), "{own}");
        }
    }
}
