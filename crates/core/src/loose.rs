//! Lo que trae otro programa y aún no es ningún archivo: una imagen de una página, algo de un correo. Con qué nombre se
//! puede guardar cada cosa, diga lo que diga quien lo trae.

use crate::deeds::{quoted, these};
use crate::folder::turns;
use crate::route::{self, Wrong};
use std::collections::HashMap;

/// Una de las cosas que vienen, como la cuenta quien la trae.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// Puede llevar delante las carpetas en las que va, separadas por barras.
    pub name: String,
    pub is_folder: bool,
}

/// Lo más largo que se deja un nombre, en trozos de 16 bits. Windows llega a 255: queda sitio para « (2)».
pub const LONGEST: usize = 240;

/// Un nombre que Windows admite, lo más parecido posible.
fn own(name: &str, longest: usize) -> Option<String> {
    let safe = name.chars().filter(|c| !turns(*c)).map(|c| if route::is_sign(c) { '_' } else { c });
    let mut safe = route::tidy(&safe.collect::<String>()).to_string();
    let long = |t: &str| t.encode_utf16().count();
    if long(&safe) > longest {
        // Lo que va detrás del último punto dice de qué clase es, si no es otra parte del nombre.
        let ext = safe.split_off(route::stem(&safe));
        let ext = if long(&ext) > 16 {
            safe.push_str(&ext);
            String::new()
        } else {
            ext
        };
        while long(&safe) + long(&ext) > longest && safe.pop().is_some() {}
        safe = route::tidy(&safe).to_string() + &ext;
    }
    // Con lo que dice «desktop.ini» Windows cambia cómo se ve la carpeta en la que está.
    if route::wrong(&safe) == Some(Wrong::Taken) || safe.eq_ignore_ascii_case("desktop.ini") {
        safe.insert(0, '_');
    }
    (!safe.is_empty()).then_some(safe)
}

/// A dónde va cada una dentro de la carpeta a la que se traen, que es siempre dentro. Ninguna cae encima de otra. Si
/// de un nombre no queda nada, nada. `longest` es lo más largo que cabe en ella, hasta [`LONGEST`].
pub fn places(all: &[Given], longest: usize) -> Vec<Option<String>> {
    // Lo que ya tiene sitio, y si es una carpeta.
    let mut taken: HashMap<String, bool> = HashMap::new();
    let place = |g: &Given| {
        let mut parts: Vec<String> = g.name.split(['\\', '/']).filter_map(|n| own(n, longest)).collect();
        let name = parts.pop()?;
        let mut path = String::new();
        for folder in parts {
            path = if path.is_empty() { folder } else { route::join(&path, &folder) };
            if !*taken.entry(route::key(&path)).or_insert(true) {
                return None;
            }
        }
        let inside = |name: &str| if path.is_empty() { name.to_string() } else { route::join(&path, name) };
        if g.is_folder {
            let own = inside(&name);
            return taken.entry(route::key(&own)).or_insert(true).then_some(own);
        }
        let own = inside(&route::free(&name, false, |n| taken.contains_key(&route::key(&inside(n)))));
        taken.insert(route::key(&own), false);
        Some(own)
    };
    all.iter().map(place).collect()
}

/// Lo que dice Windows si tarda en llegar: de quién es la ventana, qué se copia y adónde. Sin nada en `names`, aún no
/// se sabe qué es, porque se está descargando.
pub fn says(names: &[String], to: &str, spanish: bool) -> [String; 3] {
    // En su ventana no caben muchas letras.
    let short = |name: &String| match name.char_indices().nth(31) {
        Some((at, _)) if name.chars().count() > 32 => format!("{}…", &name[..at]),
        _ => name.clone(),
    };
    let first = names.first().map(short);
    let what = match (&first, spanish) {
        (None, true) => "Esperando a que acabe la descarga".into(),
        (None, false) => "Waiting for the download to finish".into(),
        (first, _) => {
            format!("{} {}", if spanish { "Copiando" } else { "Copying" }, these(first.as_ref(), names.len(), spanish))
        }
    };
    let title = if spanish { "Explorador de archivos" } else { "File Explorer" };
    let to = format!("{} {}", if spanish { "en" } else { "to" }, quoted(route::name(to), spanish));
    [title.into(), what, to]
}

/// Un acceso directo a una página que no hace más que abrirla en el navegador. Los hacen ellos al llevarse un enlace,
/// y no hace falta que Windows pregunte antes de abrirlo. Uno puede llevar también a un programa, o a otro equipo.
pub fn is_plain_link(name: &str, inside: &[u8]) -> bool {
    let Ok(text) = str::from_utf8(inside) else { return false };
    if route::ext(name) != "url" || text.len() > 1 << 16 || text.contains('\0') {
        return false;
    }
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if !lines.next().is_some_and(|l| l.eq_ignore_ascii_case("[InternetShortcut]")) {
        return false;
    }
    let mut pages = 0;
    let is_known = |line: &str| {
        let Some((key, is)) = line.split_once('=') else { return false };
        let starts = |with: &str| is.get(..with.len()).is_some_and(|s| s.eq_ignore_ascii_case(with));
        match key.to_ascii_lowercase().as_str() {
            "url" => {
                pages += 1;
                starts("https://") || starts("http://")
            }
            "idlist" => is.is_empty(),
            "hotkey" => is.is_empty() || is == "0",
            "iconindex" => is.bytes().all(|b| b.is_ascii_digit()),
            // De este equipo: para enseñar el dibujo no hay que pedírselo a otro.
            "iconfile" => matches!(is.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()),
            _ => false,
        }
    };
    lines.all(is_known) && pages == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    #[test]
    fn un_enlace_de_los_de_siempre() {
        let is = |text: &str| is_plain_link("Una página.url", text.as_bytes());
        // Como los hacen Chrome y Edge, y como los hace Firefox.
        assert!(is("[InternetShortcut]\r\nURL=https://ejemplo.es/a?b=c#d\r\n"));
        assert!(is("[InternetShortcut]\nurl=HTTP://ejemplo.es"));
        let firefox = concat!(
            "[InternetShortcut]\r\nURL=https://ejemplo.es/\r\nIDList=\r\nHotKey=0\r\n",
            r"IconFile=C:\Users\yo\AppData\Local\Mozilla\Firefox\x.ico",
            "\r\nIconIndex=0\r\n"
        );
        assert!(is(firefox));
        for no in [
            "",
            "[InternetShortcut]",
            "URL=https://ejemplo.es/",
            // A un programa, a otro equipo o a algo que hace otro programa.
            "[InternetShortcut]\nURL=file:///C:/Windows/System32/calc.exe",
            "[InternetShortcut]\nURL=\\\\equipo\\x.exe",
            "[InternetShortcut]\nURL=search-ms:query=x&crumb=location:\\\\equipo\\x",
            "[InternetShortcut]\nURL=https:",
            // Windows pediría el dibujo a otro equipo nada más ver el archivo.
            "[InternetShortcut]\nURL=https://ejemplo.es/\nIconFile=\\\\equipo\\x.ico",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nIconFile=//equipo/x.ico",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nIconFile=http://equipo/x.ico",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nIconFile=%x%",
            // Dos veces, lo que no se conoce, u otra parte.
            "[InternetShortcut]\nURL=https://ejemplo.es/\nURL=file:///C:/x.exe",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nWorkingDirectory=\\\\equipo\\x",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nHotKey=1601",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nIconIndex=1x",
            "[InternetShortcut]\nURL=https://ejemplo.es/\nlo que sea",
            "[InternetShortcut]\nURL=https://ejemplo.es/\n[{000214A0-0000-0000-C000-000000000046}]\nProp3=19,2",
            "[DEFAULT]\nBASEURL=file:///C:/x.exe\n[InternetShortcut]\nURL=https://ejemplo.es/",
            "[InternetShortcut]\nURL=https://ejemplo.es/\u{0}",
            "\u{feff}[InternetShortcut]\nURL=https://ejemplo.es/",
        ] {
            assert!(!is(no), "{no:?}");
        }
        // Cada letra en dos partes, letras de las de antes, o muy largo.
        let wide: Vec<u8> = firefox.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!is_plain_link("a.url", &wide));
        assert!(!is_plain_link("a.url", b"[InternetShortcut]\nURL=https://ejemplo.es/a\xf1o"));
        assert!(!is(&format!("[InternetShortcut]\nURL=https://ejemplo.es/{}", "a".repeat(1 << 16))));
        // Con otra extensión es otra cosa.
        let own = b"[InternetShortcut]\nURL=https://ejemplo.es/";
        for (name, is) in [("a.URL", true), ("a.b.url", true), ("a.url.exe", false), ("url", false), (".url", true)] {
            assert_eq!(is_plain_link(name, own), is, "{name}");
        }
    }

    /// Los que acaban en «/» son carpetas. Los que se quedan fuera salen como «-».
    fn put(names: &[&str]) -> Vec<String> {
        fit(names, LONGEST)
    }

    fn fit(names: &[&str], longest: usize) -> Vec<String> {
        let one = |n: &&str| match n.strip_suffix('/') {
            Some(name) => Given { name: name.into(), is_folder: true },
            None => Given { name: n.to_string(), is_folder: false },
        };
        let all: Vec<_> = names.iter().map(one).collect();
        places(&all, longest).into_iter().map(|p| p.unwrap_or("-".into())).collect()
    }

    #[test]
    fn como_vienen() {
        let own = ["foto de prueba.png", "sub/", r"sub\c.txt", r"sub\más/", r"sub\más\añ日本.txt", ".gitignore"];
        let is = ["foto de prueba.png", "sub", r"sub\c.txt", r"sub\más", r"sub\más\añ日本.txt", ".gitignore"];
        assert_eq!(put(&own), is);
        // Aunque la carpeta venga detrás, o no venga.
        assert_eq!(put(&[r"sub\c.txt", "sub/", r"otra/d.txt"]), [r"sub\c.txt", "sub", r"otra\d.txt"]);
        assert_eq!(put(&[]), [""; 0]);
    }

    #[test]
    fn nunca_salen_de_su_carpeta() {
        for (name, is) in [
            (r"..\..\Startup\x.bat", r"Startup\x.bat"),
            (r"a\..\..\b.txt", r"a\b.txt"),
            (r"a\..\..\", "a"),
            ("../../b.txt", "b.txt"),
            (r"\Windows\b.txt", r"Windows\b.txt"),
            (r"\\equipo\cosas\b.txt", r"equipo\cosas\b.txt"),
            (r"C:\Windows\b.txt", r"C_\Windows\b.txt"),
            (r".\b.txt", "b.txt"),
            (r"a\\b.txt", r"a\b.txt"),
        ] {
            assert_eq!(put(&[name]), [is], "{name}");
        }
    }

    #[test]
    fn nombres_que_windows_no_admite() {
        for (name, is) in [
            // Con los dos puntos iría escondido dentro de otro archivo.
            ("a.txt:b", "a.txt_b"),
            ("¿qué?.png", "¿qué_.png"),
            ("a\u{1}\nb\t.txt", "a__b_.txt"),
            (r#"<a>"b"|*.txt"#, "_a__b___.txt"),
            // Windows se los quita, y sería otro.
            ("foto.png. .", "foto.png"),
            ("  foto.png  ", "foto.png"),
            // Y estos no son archivos.
            ("NUL", "_NUL"),
            ("com1.txt", "_com1.txt"),
            (r"aux\con.png", r"_aux\_con.png"),
            // Este le dice a Windows cómo tiene que verse la carpeta.
            ("desktop.ini", "_desktop.ini"),
            (r"sub\Desktop.INI", r"sub\_Desktop.INI"),
            // Se leería «fotoexe.png».
            ("foto\u{202e}gnp.exe", "fotognp.exe"),
        ] {
            assert_eq!(put(&[name]), [is], "{name}");
        }
        for nothing in ["", "..", r"..\..", " . ", "/", "\u{202e}"] {
            assert_eq!(put(&[nothing]), ["-"], "«{nothing}»");
        }
        // Los demás van igual.
        assert_eq!(put(&["..", "b.txt", "../"]), ["-", "b.txt", "-"]);
    }

    /// Si es muy largo se corta, y sigue siendo de la misma clase.
    #[test]
    fn los_muy_largos() {
        let is_right = |n: &String| {
            route::tidy(n) == n && (235..245).contains(&n.encode_utf16().count()) && route::wrong(n).is_none()
        };
        for name in ["a".repeat(300), "😀".repeat(200), "b ".repeat(200)] {
            let own = put(&[&format!("{name}.png"), &name]);
            assert!(own.iter().all(is_right), "{own:?}");
            assert!(own[0].ends_with(".png") && name.starts_with(own[0].trim_end_matches(".png")), "{own:?}");
        }
        // Lo que va detrás de un punto puede no ser una extensión.
        let own = put(&[&format!("a.{}", "b".repeat(300))]);
        assert!(is_right(&own[0]) && own[0].starts_with("a.bbb"), "{own:?}");
        // Los que caben se dejan como están.
        let own = "c".repeat(240);
        assert_eq!(put(&[&own]), [own]);
        // Donde caben menos, menos: cada nombre, y no la ruta entera.
        let own = "d".repeat(50);
        let long = format!(r"{own}\{own}.png");
        assert_eq!(
            fit(&[&long, &long], 20),
            [format!(r"{0}\{1}.png", &own[..20], &own[..16]), format!(r"{0}\{1} (2).png", &own[..20], &own[..16])]
        );
        assert_eq!(fit(&[&long], 54), [long]);
    }

    #[test]
    fn dos_con_el_mismo_nombre() {
        assert_eq!(put(&["a.txt", "A.TXT", "a.txt"]), ["a.txt", "A (2).TXT", "a (3).txt"]);
        // Se parecen después de arreglarlos.
        assert_eq!(put(&["a?.txt", "a*.txt"]), ["a_.txt", "a_ (2).txt"]);
        // Una carpeta es la misma, y lo que lleva dentro va junto.
        assert_eq!(put(&["s/", "S/", r"s\a", r"S\b", r"s\A"]), ["s", "S", r"s\a", r"S\b", r"s\A (2)"]);
        // Un archivo no es una carpeta.
        assert_eq!(put(&["a", "a/", r"a\b"]), ["a", "-", "-"]);
        assert_eq!(put(&["a/", "a", r"a\b"]), ["a", "a (2)", r"a\b"]);
        assert_eq!(put(&[r"a\b", "a"]), [r"a\b", "a (2)"]);
    }

    #[test]
    fn lo_que_se_dice_mientras_tarda() {
        let all = |n: usize| ["foto.png", "b", "c"][..n].iter().map(|n| n.to_string()).collect::<Vec<_>>();
        for (many, es, en) in [
            (0, "Esperando a que acabe la descarga", "Waiting for the download to finish"),
            (1, "Copiando «foto.png»", "Copying “foto.png”"),
            (3, "Copiando 3 elementos", "Copying 3 items"),
        ] {
            let own = says(&all(many), r"C:\u\cosas", true);
            assert_eq!(own, ["Explorador de archivos", es, "en «cosas»"]);
            assert_eq!(says(&all(many), r"C:\", false), ["File Explorer", en, "to “C:”"]);
        }
        // En la ventana de Windows no caben enteros.
        let long = |n| "ñ".repeat(n);
        assert_eq!(says(&[long(32)], "C:", true)[1], format!("Copiando «{}»", long(32)));
        assert_eq!(says(&[long(33)], "C:", true)[1], format!("Copiando «{}…»", long(31)));
    }

    /// Venga lo que venga, cada cosa tiene su sitio, es dentro y Windows lo admite.
    #[test]
    fn venga_lo_que_venga() {
        let mut d = Dice::new(7);
        let bits = ["a", "B", "ñ", "😀", ".", "..", " ", "\\", "/", ":", "?", "con", "NUL", "\u{7}", "(2)", "x.txt"];
        for _ in 0..3000 {
            let all: Vec<_> = (0..1 + d.below(6))
                .map(|_| Given {
                    name: (0..d.below(7)).map(|_| bits[d.below(bits.len())]).collect(),
                    is_folder: d.below(3) == 0,
                })
                .collect();
            let out = places(&all, LONGEST);
            assert_eq!(out.len(), all.len());
            let mut files = std::collections::HashSet::new();
            for (g, p) in all.iter().zip(&out) {
                let Some(p) = p else { continue };
                let parts: Vec<_> = p.split('\\').collect();
                assert!(parts.iter().all(|n| route::wrong(n).is_none() && route::tidy(n) == *n), "{g:?} {p}");
                assert!(g.is_folder || files.insert(route::key(p)), "{all:?} {out:?}");
            }
            // Ningún archivo tiene nada dentro.
            for (i, p) in out.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?))) {
                let is_inside = |q: &String| q != p && route::is_in(q, p);
                assert!(all[i].is_folder || !out.iter().flatten().any(is_inside), "{all:?} {out:?}");
            }
        }
    }
}
