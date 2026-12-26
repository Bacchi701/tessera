//! Qué se abre cuando Windows llama al puente en lugar de a una de sus herramientas, y de
//! quién es el valor del registro que se lo pide.

pub const ORDER: &str = "--puente";
/// Marcas que solo ponen Tessera y el puente, siempre las primeras.
/// El de Windows, aunque Tessera pueda.
pub const ORIGINAL: &str = "--original";
/// Ya se pidió permiso: abrirlo y nada más.
pub const DIRECT: &str = "--directo";
/// No abre nada: solo dice que está.
pub const PROBE: &str = "--probar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// El de Tessera, en sus programas de inicio si se pide.
    Own {
        startup: bool,
    },
    Original,
    Direct,
    Probe,
}

/// Lo que sigue a las `n` primeras palabras de una línea de órdenes, tal cual.
pub fn after(line: &str, n: usize) -> &str {
    let mut rest = line.trim_start();
    for _ in 0..n {
        let mut quoted = false;
        let end = rest.find(|c: char| {
            quoted ^= c == '"';
            c.is_ascii_whitespace() && !quoted
        });
        rest = end.map_or("", |e| rest[e..].trim_start());
    }
    rest
}

/// Los argumentos sin la marca.
pub fn plain(args: &str) -> &str {
    if [ORIGINAL, DIRECT, PROBE].contains(&first(args)) { after(args, 1) } else { args }
}

fn first(args: &str) -> &str {
    args.split_ascii_whitespace().next().unwrap_or("")
}

/// `elevated`: se abrió como administrador. Ahí nunca sale el de Tessera, ni se le pregunta.
pub fn want(args: &str, elevated: bool) -> Want {
    match first(args) {
        PROBE => return Want::Probe,
        DIRECT => return Want::Direct,
        _ if elevated => return Want::Direct,
        ORIGINAL => return Want::Original,
        _ => {}
    }
    // El número dice desde dónde se abre. Con Ctrl+Alt+Supr es un 3: esa es la salida de
    // emergencia y se queda con el de Windows, como todo lo que no se entienda.
    let words: Vec<&str> = args.split_ascii_whitespace().collect();
    let place =
        |w: &str| w.strip_prefix('/').is_some_and(|n| n != "3" && n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    let startup = |w: &str| w.eq_ignore_ascii_case("/startup");
    match words.as_slice() {
        [] => Want::Own { startup: false },
        [a] if startup(a) => Want::Own { startup: true },
        [a] if place(a) => Want::Own { startup: false },
        [a, b] if place(a) && startup(b) => Want::Own { startup: true },
        _ => Want::Original,
    }
}

/// Lo que se escribe en el registro: `"C:\Program Files\Tessera\puente-1.exe" --puente taskmgr`
pub fn value(bridge: &str, key: &str) -> String {
    format!("\"{bridge}\" {ORDER} {key}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose<'a> {
    Nobody,
    /// El nombre de su archivo.
    Ours(&'a str),
    /// El valor entero.
    Other(&'a str),
}

/// `dir` es la carpeta donde Tessera pone el puente.
pub fn whose<'a>(value: &'a str, dir: &str, key: &str) -> Whose<'a> {
    if value.trim().is_empty() {
        return Whose::Nobody;
    }
    let file = || {
        let (path, order) = value.strip_prefix('"')?.split_once('"')?;
        let (at, file) = path.rsplit_once('\\')?;
        let ours = at.eq_ignore_ascii_case(dir) && is_bridge(file) && order == format!(" {ORDER} {key}");
        ours.then_some(file)
    };
    file().map_or(Whose::Other(value), Whose::Ours)
}

/// Un puente de esta o de otra versión.
pub fn is_bridge(file: &str) -> bool {
    let number = file.strip_prefix("puente-").and_then(|f| f.strip_suffix(".exe"));
    number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// El puente es de otra versión, o falta poner alguna herramienta.
    Old,
    /// El archivo no está: Windows no puede abrir la suya.
    Broken,
}

/// De cada herramienta, de quién es el valor y si el archivo está; `file`, el puente de esta versión.
pub fn state(tools: &[(Whose, bool)], file: &str) -> State {
    let ours = || tools.iter().filter(|(w, _)| matches!(w, Whose::Ours(_)));
    if ours().next().is_none() {
        State::Off
    } else if ours().any(|(_, there)| !there) {
        State::Broken
    } else if tools.iter().any(|(w, _)| *w == Whose::Nobody) || ours().any(|(w, _)| *w != Whose::Ours(file)) {
        State::Old
    } else {
        State::On
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str =
        r#""C:\Program Files\Tessera\puente-1.exe" --puente taskmgr "C:\Windows\system32\taskmgr.exe"  /0 /startup"#;

    #[test]
    fn la_linea_se_corta_sin_tocarla() {
        assert_eq!(after(LINE, 4), "/0 /startup");
        assert_eq!(after("puente-1.exe --puente taskmgr taskmgr", 4), "");
        assert_eq!(after(r#"p --puente taskmgr "C:\a b\taskmgr.exe" "uno dos"  tres"#, 4), r#""uno dos"  tres"#);
        assert_eq!([after("", 4), after(r#""sin cerrar"#, 1)], ["", ""]);
        assert_eq!([plain("--original /2"), plain("--directo"), plain("/2")], ["/2", "", "/2"]);
    }

    #[test]
    fn quien_se_abre() {
        let own = |startup| Want::Own { startup };
        for a in ["", "/2", "/4", "/7"] {
            assert_eq!(want(a, false), own(false), "{a}");
        }
        for a in ["/0 /startup", "/7 /Startup"] {
            assert_eq!(want(a, false), own(true), "{a}");
        }
        // Ctrl+Alt+Supr, lo que no se entiende y lo que pide Tessera.
        for a in ["/3", "/3 /startup", "-d", "/2 otra", "--original", "--original /7"] {
            assert_eq!(want(a, false), Want::Original, "{a}");
        }
        // Como administrador, o tras haberlo pedido, el de Windows y nada más.
        for a in ["", "/2", "/0 /startup", "--original", "--directo"] {
            assert_eq!(want(a, true), Want::Direct, "{a}");
        }
        assert_eq!(want("--directo /7", false), Want::Direct);
        assert_eq!([want("--probar", false), want("--probar", true)], [Want::Probe; 2]);
    }

    #[test]
    fn de_quien_es_el_valor() {
        let dir = r"C:\Program Files\Tessera";
        let ours = value(r"C:\Program Files\Tessera\puente-1.exe", "taskmgr");
        assert_eq!(ours, r#""C:\Program Files\Tessera\puente-1.exe" --puente taskmgr"#);
        assert_eq!(whose(&ours, dir, "taskmgr"), Whose::Ours("puente-1.exe"));
        assert_eq!(whose("", dir, "taskmgr"), Whose::Nobody);
        for other in [
            r#""C:\Tools\procexp64.exe""#,
            r#""C:\Program Files\Tessera\puente-1.exe" --puente notepad"#,
            r#""C:\Program Files\Tessera\..\otro\puente-1.exe" --puente taskmgr"#,
            r#""C:\Program Files\Tessera\otro.exe" --puente taskmgr"#,
        ] {
            assert_eq!(whose(other, dir, "taskmgr"), Whose::Other(other), "{other}");
        }
    }

    #[test]
    fn como_esta_el_reemplazo() {
        let now = |tools: &[(Whose, bool)]| state(tools, "puente-2.exe");
        let (new, old, other) = (Whose::Ours("puente-2.exe"), Whose::Ours("puente-1.exe"), Whose::Other("otro"));
        assert_eq!([now(&[(Whose::Nobody, false)]), now(&[(other, true)])], [State::Off; 2]);
        assert_eq!([now(&[(new, true)]), now(&[(new, true), (other, true)])], [State::On; 2]);
        // La segunda: una versión que trae una herramienta más.
        assert_eq!([now(&[(old, true)]), now(&[(new, true), (Whose::Nobody, false)])], [State::Old; 2]);
        assert_eq!([now(&[(new, false)]), now(&[(old, false), (new, true)])], [State::Broken; 2]);
    }
}
