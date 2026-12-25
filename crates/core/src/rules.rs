use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rule {
    /// Nombre del ejecutable, clase o título. Admiten `*` y no distinguen
    /// mayúsculas. Todos los que se indiquen deben coincidir.
    pub exe: Option<String>,
    pub class: Option<String>,
    pub title: Option<String>,
    /// No tocar la ventana en absoluto.
    pub ignore: bool,
    pub float: Option<bool>,
    pub workspace: Option<u8>,
    /// Opacidad fija entre 0.2 y 1.
    pub opacity: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Verdict {
    pub ignore: bool,
    pub float: Option<bool>,
    pub workspace: Option<u8>,
    pub opacity: Option<f32>,
}

/// Combina las reglas que coinciden; las posteriores mandan.
pub fn evaluate(rules: &[Rule], exe: &str, class: &str, title: &str) -> Verdict {
    let mut v = Verdict::default();
    for r in rules {
        let hit = |p: &Option<String>, s: &str| p.as_deref().is_none_or(|p| glob(p, s));
        if hit(&r.exe, exe) && hit(&r.class, class) && hit(&r.title, title) {
            v.ignore |= r.ignore;
            v.float = r.float.or(v.float);
            v.workspace = r.workspace.or(v.workspace);
            v.opacity = r.opacity.or(v.opacity);
        }
    }
    v
}

/// Comodín `*` sin retroceso exponencial: un título hostil no puede bloquear el
/// programa como sí podría con una expresión regular.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && p[i] == t[j] {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, j));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comodines() {
        assert!(glob("spotify.exe", "Spotify.EXE"));
        assert!(glob("*reproductor*", "Mi Reproductor 2"));
        assert!(glob("*", ""));
        assert!(glob("a*b*c", "aXXbYYbZc"));
        assert!(!glob("a*b", "abc"));
        assert!(!glob("", "x"));
    }

    #[test]
    fn la_ultima_regla_manda() {
        let rules = [
            Rule { exe: Some("*".into()), float: Some(true), ..Default::default() },
            Rule { exe: Some("code.exe".into()), float: Some(false), workspace: Some(2), ..Default::default() },
        ];
        let v = evaluate(&rules, "Code.exe", "x", "y");
        assert_eq!((v.float, v.workspace), (Some(false), Some(2)));
        assert_eq!(evaluate(&rules, "otro.exe", "", "").float, Some(true));
    }
}
