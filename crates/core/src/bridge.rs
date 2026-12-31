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

/// La carpeta que pide abrir Windows, como la escribe él: `"C:\una carpeta"`. Puede no ser una ruta.
pub fn folder(args: &str) -> Option<&str> {
    let path = args.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!path.is_empty() && !path.contains('"')).then_some(path)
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

/// Una de las partes de una clave que reparte según la ruta del programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// Su subclave.
    pub name: String,
    /// De qué programa habla, y lo que se abre en su lugar.
    pub path: String,
    pub value: String,
}

/// Cómo se llaman las partes que pone Tessera.
const PIECE: &str = "tessera-";

pub fn piece(i: usize) -> String {
    format!("{PIECE}{}", i + 1)
}

pub fn is_piece(name: &str) -> bool {
    name.to_ascii_lowercase().strip_prefix(PIECE).is_some_and(is_number)
}

/// Lo que hay en la clave de un programa.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Lo que se abre en su lugar, esté en la carpeta que esté.
    pub value: String,
    /// Reparte según la ruta. Si no, Windows no mira las partes.
    pub filter: bool,
    pub parts: Vec<Part>,
}

impl Found {
    /// De quién es lo que se abre en lugar de cada uno de estos programas. Sin ninguno, la
    /// herramienta no reparte: el valor es el mismo para todas las carpetas.
    pub fn whose(&self, paths: &[String], dir: &str, key: &str) -> Vec<Whose<'_>> {
        let known = |v| if whose(v, dir, key) == Whose::Nobody { Whose::Other("?") } else { Whose::Other(v) };
        if paths.is_empty() {
            // La reparte alguien que sabe lo que quiere.
            return vec![if self.filter { Whose::Other("?") } else { whose(&self.value, dir, key) }];
        }
        let one = |path: &String| {
            if !self.value.trim().is_empty() {
                return Whose::Other(&self.value);
            }
            let here = || self.parts.iter().filter(|p| p.path.eq_ignore_ascii_case(path));
            if let Some(other) = here().find(|p| !is_piece(&p.name)) {
                return known(&other.value);
            }
            if !self.filter {
                // Si hay de otro y están apagadas, encender las de Tessera las encendería.
                return if self.parts.iter().any(|p| !is_piece(&p.name)) { Whose::Other("?") } else { Whose::Nobody };
            }
            here().next().map_or(Whose::Nobody, |p| whose(&p.value, dir, key))
        };
        paths.iter().map(one).collect()
    }

    /// Todas las partes son de Tessera: sin ellas nadie necesita que se reparta.
    pub fn only_ours(&self) -> bool {
        !self.parts.is_empty() && self.parts.iter().all(|p| is_piece(&p.name))
    }
}

/// Un puente de esta o de otra versión.
pub fn is_bridge(file: &str) -> bool {
    file.strip_prefix("puente-").and_then(|f| f.strip_suffix(".exe")).is_some_and(is_number)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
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
    fn la_carpeta_que_pide_windows() {
        for (args, want) in [
            (r#""C:\una carpeta""#, r"C:\una carpeta"),
            // Como en las demás órdenes, esa barra se comería la comilla.
            (r#""D:\""#, r"D:\"),
            (r#" "c:\ñandú\日本 100%" "#, r"c:\ñandú\日本 100%"),
            (r#""\\equipo\carpeta\uno""#, r"\\equipo\carpeta\uno"),
            // No es una ruta: que diga el de Windows qué es.
            (r#""::{645FF040-5081-101B-9F08-00AA002F954E}""#, "::{645FF040-5081-101B-9F08-00AA002F954E}"),
        ] {
            assert_eq!(folder(args), Some(want), "{args}");
        }
        for args in ["", r#"""#, r#""""#, r"C:\uno", r#""C:\uno" "C:\dos""#, r#""C:\uno" --hacer"#] {
            assert_eq!(folder(args), None, "{args}");
        }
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
    fn de_quien_es_cada_ruta() {
        let dir = r"C:\Program Files\Tessera";
        let ours = value(r"C:\Program Files\Tessera\puente-2.exe", "calc");
        let paths = [r"C:\Windows\System32\calc.exe", r"C:\Windows\SysWOW64\calc.exe"].map(String::from);
        let part =
            |name: &str, path: &str, value: &str| Part { name: name.into(), path: path.into(), value: value.into() };
        let mine = |i: usize| part(&piece(i), &paths[i].to_uppercase(), &ours);
        let found =
            |value: &str, filter: bool, parts: &[Part]| Found { value: value.into(), filter, parts: parts.into() };
        let is = |f: Found, want: [Whose; 2]| assert_eq!(f.whose(&paths, dir, "calc"), want, "{f:?}");
        let (bridge, theirs) = (Whose::Ours("puente-2.exe"), r#""C:\Tools\otra.exe""#);

        is(found("", false, &[]), [Whose::Nobody; 2]);
        is(found("", true, &[mine(0), mine(1)]), [bridge; 2]);
        // Falta una, o está a medio escribir: el resto vale.
        is(found("", true, &[mine(0)]), [bridge, Whose::Nobody]);
        is(found("", true, &[mine(0), part("tessera-2", &paths[1], "")]), [bridge, Whose::Nobody]);
        // Sin el valor que las enciende, Windows no las mira.
        is(found("", false, &[mine(0), mine(1)]), [Whose::Nobody; 2]);

        // De otro programa: para todas las rutas, para una de ellas, o apagado y que encenderíamos.
        is(found(theirs, false, &[]), [Whose::Other(theirs); 2]);
        is(found(theirs, true, &[mine(0), mine(1)]), [Whose::Other(theirs); 2]);
        is(found("", true, &[part("0", &paths[0], theirs)]), [Whose::Other(theirs), Whose::Nobody]);
        is(found("", true, &[mine(0), part("0", &paths[0], "")]), [Whose::Other("?"), Whose::Nobody]);
        is(found("", false, &[part("0", r"D:\otra\calc.exe", theirs)]), [Whose::Other("?"); 2]);
        // Uno de otra carpeta no estorba.
        let far = part("0", r"D:\otra\calc.exe", theirs);
        is(found("", true, &[far.clone(), mine(0), mine(1)]), [bridge; 2]);
        is(found("", true, &[far]), [Whose::Nobody; 2]);

        // La que no reparte: el valor es para todos, y si reparte es que lo escribió otro.
        let all = value(r"C:\Program Files\Tessera\puente-2.exe", "taskmgr");
        assert_eq!(found(&all, false, &[]).whose(&[], dir, "taskmgr"), [bridge]);
        assert_eq!(found("", false, &[]).whose(&[], dir, "taskmgr"), [Whose::Nobody]);
        assert_eq!(found("", true, &[]).whose(&[], dir, "taskmgr"), [Whose::Other("?")]);
    }

    #[test]
    fn que_se_quita_de_la_clave() {
        let part = |name: &str| Part { name: name.into(), ..Default::default() };
        let found = |names: &[&str]| Found {
            filter: true,
            parts: names.iter().map(|n| part(n)).collect(),
            ..Default::default()
        };
        // Lo que enciende el reparto se quita solo si no queda nadie que lo use.
        assert!(found(&["tessera-1", "tessera-2"]).only_ours());
        assert!(!found(&["tessera-1", "0"]).only_ours() && !found(&[]).only_ours());
        for name in ["tessera-", "tessera-x", "tessera", "0", "otra-1"] {
            assert!(!is_piece(name), "{name}");
        }
        assert!(is_piece("Tessera-1") && piece(0) == "tessera-1");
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
