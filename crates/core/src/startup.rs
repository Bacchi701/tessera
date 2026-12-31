//! Programas que arrancan con la sesión: el interruptor de Windows, tal como lo guarda
//! en `StartupApproved`, y el de las aplicaciones de la Tienda, que va aparte. Microsoft
//! no los documenta.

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

/// El de una aplicación de la Tienda. Los números son los de `StartupTaskState`: desde el 3,
/// lo decide una directiva y la persona no puede.
pub fn task(state: u32) -> Approved {
    Approved { on: matches!(state, 2 | 4), fixed: state > 2 }
}

/// Lo que guarda Windows cuando lo cambia la persona.
pub fn set_task(on: bool) -> u32 {
    if on { 2 } else { 1 }
}

/// Si el manifiesto de la aplicación tiene esa tarea. Al actualizarse puede perderla, y lo que
/// Windows guardó de ella se queda.
pub fn declares(manifest: &str, task: &str) -> bool {
    let value = |after: &str| {
        let text = after.trim_start().strip_prefix('=')?.trim_start();
        let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        Some(text[1..].split_once(quote)?.0.eq_ignore_ascii_case(task))
    };
    !task.is_empty() && manifest.split("TaskId").skip(1).any(|after| value(after) == Some(true))
}

/// Quién la hace, según su manifiesto. Nada si lo dice en otro archivo.
pub fn maker(manifest: &str) -> Option<String> {
    let (_, after) = manifest.split_once("<PublisherDisplayName>")?;
    let mut name = after.split_once("</PublisherDisplayName>")?.0.trim().to_string();
    if name.is_empty() || name.starts_with("ms-resource:") || name.contains("&#") {
        return None;
    }
    for (code, letter) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")] {
        name = name.replace(code, letter);
    }
    Some(name)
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

    /// Apagada, apagada por la persona, encendida, y las dos que decide una directiva. El 5 no existe.
    #[test]
    fn el_interruptor_de_las_de_la_tienda() {
        let all = [0, 1, 2, 3, 4, 5].map(|s| (task(s).on, task(s).fixed));
        assert_eq!(all, [(false, false), (false, false), (true, false), (false, true), (true, true), (false, true)]);
        assert_eq!((set_task(true), set_task(false)), (2, 1));
    }

    #[test]
    fn quien_hace_la_aplicacion() {
        let of = |name: &str| {
            maker(&format!("<Properties>\n  <PublisherDisplayName>{name}</PublisherDisplayName></Properties>"))
        };
        assert_eq!(of("Microsoft Corporation").unwrap(), "Microsoft Corporation");
        assert_eq!(of(" Tom &amp; Jerry &lt;&quot;S&apos;L&quot;&gt; ").unwrap(), "Tom & Jerry <\"S'L\">");
        // Lo que ya venía escrito así.
        assert_eq!(of("&amp;lt;").unwrap(), "&lt;");
        // Está en otro archivo, no se entiende o no hay nada.
        for no in ["ms-resource:Publisher", "Caf&#233;", "", "  "] {
            assert_eq!(of(no), None, "{no}");
        }
        assert_eq!((maker(""), maker("<PublisherDisplayName>A")), (None, None));
    }

    #[test]
    fn si_la_aplicacion_todavia_la_tiene() {
        let m = r#"<desktop:Extension Category="windows.startupTask" Executable="a.exe">
            <desktop:StartupTask TaskId="Uno" Enabled="false" DisplayName="Tres"/></desktop:Extension>
            <uap5:StartupTask Enabled="true" TaskId
                = 'Dos' />"#;
        assert!(declares(m, "Uno") && declares(m, "Dos"));
        // Windows no distingue mayúsculas en los nombres de las claves.
        assert!(declares(m, "UNO"));
        for no in ["Un", "Unos", "Tres", "a.exe", ""] {
            assert!(!declares(m, no), "{no}");
        }
        for broken in ["", "TaskId", "TaskId=", "TaskId=\"Uno", "TaskId Uno", "TaskIds=\"Uno\""] {
            assert!(!declares(broken, "Uno"), "{broken}");
        }
    }
}
