//! Cómo se llaman los programas para quien los lee: «Explorador de Windows» y no `explorer.exe`. Lo lleva dentro
//! cada archivo, y abrir los de todo lo que hay en marcha era lo que más gastaba al abrir el Administrador de
//! tareas. Aquí se recuerda de una vez para otra, mientras el archivo siga siendo el mismo.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Lo que mide un archivo y cuándo se escribió por última vez.
pub type Stamp = (u64, u64);

/// Los que se guardan, como mucho.
const MOST: usize = 600;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Label {
    stamp: Stamp,
    /// Nada si el archivo no lo dice.
    text: Option<String>,
    /// Ha hecho falta desde que se abrió el programa.
    #[serde(skip)]
    used: bool,
}

/// Los que se saben, por la ruta de su archivo.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Labels {
    /// La lengua de Windows, que también es la de los nombres.
    language: u32,
    files: BTreeMap<String, Label>,
    /// Hay algo que no está guardado.
    #[serde(skip)]
    is_new: bool,
}

impl Labels {
    /// Los que se guardaron, si Windows sigue en la misma lengua.
    pub fn new(kept: Option<Labels>, language: u32) -> Labels {
        kept.filter(|l| l.language == language).unwrap_or(Labels { language, ..Default::default() })
    }

    /// El de un archivo. Si no se sabía o el archivo es otro, lo averigua `read`.
    pub fn of(&mut self, path: &str, stamp: Stamp, read: impl FnOnce() -> Option<String>) -> Option<String> {
        if let Some(l) = self.files.get_mut(path).filter(|l| l.stamp == stamp) {
            l.used = true;
            return l.text.clone();
        }
        let text = read();
        self.files.insert(path.into(), Label { stamp, text: text.clone(), used: true });
        self.is_new = true;
        text
    }

    /// Lo que hay que guardar, si hay algo nuevo desde la última vez que se preguntó.
    pub fn unsaved(&mut self) -> Option<&Labels> {
        if !std::mem::take(&mut self.is_new) {
            return None;
        }
        // Primero se van los que hoy no han hecho falta.
        let mut extra = self.files.len().saturating_sub(MOST);
        for used in [false, true] {
            self.files.retain(|_, l| {
                let goes = extra > 0 && l.used == used;
                extra -= usize::from(goes);
                !goes
            });
        }
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPANISH: u32 = 0x340a;

    fn unknown() -> Option<String> {
        panic!("no hacía falta abrir el archivo")
    }

    fn is(text: &str) -> impl FnOnce() -> Option<String> {
        move || Some(text.into())
    }

    /// Como quedan después de guardarlos y de volver a abrir el programa.
    fn again(l: &mut Labels, language: u32) -> Labels {
        let kept = toml::to_string(l.unsaved().expect("algo que guardar")).unwrap();
        Labels::new(toml::from_str(&kept).ok(), language)
    }

    #[test]
    fn cada_archivo_se_abre_una_vez() {
        let mut l = Labels::new(None, SPANISH);
        assert_eq!(l.of(r"C:\a.exe", (10, 7), is("Uno")).as_deref(), Some("Uno"));
        assert_eq!(l.of(r"C:\mudo.exe", (20, 8), || None), None);
        for _ in 0..2 {
            assert_eq!(l.of(r"C:\a.exe", (10, 7), unknown).as_deref(), Some("Uno"));
            assert_eq!(l.of(r"C:\mudo.exe", (20, 8), unknown), None, "que no lo diga también se recuerda");
            // Y la próxima vez que se abra el programa, tampoco.
            l.is_new = true;
            l = again(&mut l, SPANISH);
        }
    }

    #[test]
    fn si_el_archivo_es_otro_se_vuelve_a_leer() {
        let mut l = Labels::new(None, SPANISH);
        l.of(r"C:\a.exe", (10, 7), is("Uno"));
        let mut l = again(&mut l, SPANISH);
        assert_eq!(l.of(r"C:\a.exe", (11, 7), is("Uno 2")).as_deref(), Some("Uno 2"), "mide otra cosa");
        assert_eq!(l.of(r"C:\a.exe", (11, 9), is("Uno 3")).as_deref(), Some("Uno 3"), "se ha escrito después");
        assert_eq!(l.of(r"C:\a.exe", (11, 9), unknown).as_deref(), Some("Uno 3"));
    }

    #[test]
    fn en_otra_lengua_se_empieza_de_nuevo() {
        let mut l = Labels::new(None, SPANISH);
        l.of(r"C:\a.exe", (10, 7), is("Explorador de Windows"));
        let mut l = again(&mut l, 0x409);
        assert_eq!(l.of(r"C:\a.exe", (10, 7), is("Windows Explorer")).as_deref(), Some("Windows Explorer"));
        assert_eq!(again(&mut l, 0x409).of(r"C:\a.exe", (10, 7), unknown).as_deref(), Some("Windows Explorer"));
    }

    #[test]
    fn solo_se_guarda_si_hay_algo_nuevo() {
        let mut l = Labels::new(None, SPANISH);
        assert!(l.unsaved().is_none());
        l.of(r"C:\a.exe", (10, 7), is("Uno"));
        let mut l = again(&mut l, SPANISH);
        l.of(r"C:\a.exe", (10, 7), unknown);
        assert!(l.unsaved().is_none(), "lo que ya estaba");
        l.of(r"C:\b.exe", (10, 7), is("Dos"));
        assert!(l.unsaved().is_some());
        assert!(l.unsaved().is_none(), "ya se ha dado");
    }

    /// Los que hace mucho que no se ven dejan sitio, y no los de ahora.
    #[test]
    fn no_crecen_sin_fin() {
        let mut l = Labels::new(None, SPANISH);
        let path = |i: usize| format!(r"C:\viejo\{i}.exe");
        (0..MOST).for_each(|i| _ = l.of(&path(i), (1, 1), is("Viejo")));
        let mut l = again(&mut l, SPANISH);
        assert_eq!(l.files.len(), MOST);
        (0..5).for_each(|i| _ = l.of(&path(i), (1, 1), unknown));
        (0..20).for_each(|i| _ = l.of(&format!(r"C:\nuevo\{i}.exe"), (1, 1), is("Nuevo")));
        let l = again(&mut l, SPANISH);
        assert_eq!(l.files.len(), MOST);
        let has = |p: String| l.files.contains_key(&p);
        assert!((0..20).all(|i| has(format!(r"C:\nuevo\{i}.exe"))) && (0..5).all(|i| has(path(i))));
        // Y si hacen falta más a la vez, tampoco.
        let mut l = Labels::new(None, SPANISH);
        (0..MOST + 9).for_each(|i| _ = l.of(&path(i), (1, 1), is("Uno")));
        assert_eq!(again(&mut l, SPANISH).files.len(), MOST);
    }
}
