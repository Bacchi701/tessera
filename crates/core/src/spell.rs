//! Qué palabras de lo que se ve no están bien escritas. Lo sabe Windows, y tarda en decirlo: se le pregunta
//! aparte por cada trozo de lo que se ve, y mientras contesta se puede seguir escribiendo.

use crate::text::is_word;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

/// Los segundos que pasan sin que cambie lo que se ve antes de preguntar y, si no deja de cambiar, los que
/// pasan como mucho.
const REST: f64 = 0.4;
const LATE: f64 = 2.0;
/// Lo que se recuerda, en bytes, aparte de lo que se ve.
const MOST: usize = if cfg!(test) { 1000 } else { 256 << 10 };

/// Una palabra que hay que marcar, en bytes de su trozo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub at: Range<usize>,
    /// Está bien escrita, pero repite la de antes.
    pub twice: bool,
}

/// Lo mismo, como lo dice Windows: contando de dos en dos bytes, dónde empieza y cuánto mide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flaw {
    pub at: u32,
    pub long: u32,
    pub twice: bool,
}

/// Lo que hay que marcar en un trozo, según lo que se ha dicho de él en cada lengua: lo que no está bien en
/// ninguna.
pub fn agree(text: &str, said: &[Vec<Flaw>]) -> Vec<Mark> {
    let [first, others @ ..] = said else { return vec![] };
    // Dónde empieza cada letra. La segunda mitad de las que Windows cuenta por dos no es ningún sitio.
    let mut spots = vec![];
    for (i, c) in text.char_indices() {
        spots.push(Some(i));
        spots.extend((c.len_utf16() == 2).then_some(None));
    }
    spots.push(Some(text.len()));
    let spot = |n: u32| spots.get(n as usize).copied().flatten();
    let end = |f: &Flaw| f.at.saturating_add(f.long);
    let mark = |f: &Flaw| {
        let same = |all: &Vec<Flaw>| all.iter().find(|g| f.at < end(g) && g.at < end(f)).map(|g| g.twice);
        let twice: Vec<bool> = others.iter().map(same).collect::<Option<_>>()?;
        let at = spot(f.at)?..spot(end(f))?;
        let twice = f.twice || twice.contains(&true);
        (!at.is_empty() && is_usual(text, &at)).then_some(Mark { at, twice })
    };
    let mut marks: Vec<_> = first.iter().filter_map(mark).collect();
    marks.sort_by_key(|m| m.at.start);
    marks
}

/// Si es una palabra de las que se corrigen. No lo son las siglas, lo que lleva cifras, los nombres como
/// «GitHub» ni lo que es parte de una dirección o del nombre de un archivo.
fn is_usual(text: &str, at: &Range<usize>) -> bool {
    let word: Vec<char> = text[at.clone()].chars().collect();
    let has = |is: fn(char) -> bool| word.iter().any(|c| is(*c));
    let is_short = word.len() > 1 && has(char::is_uppercase) && !has(char::is_lowercase);
    let is_name = word.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase());
    // Lo que va con ella sin espacios de por medio.
    let before = text[..at.start].rsplit(char::is_whitespace).next().unwrap_or_default();
    let after = text[at.end..].split(char::is_whitespace).next().unwrap_or_default();
    let whole: Vec<char> = text[at.start - before.len()..at.end + after.len()].chars().collect();
    let is_joined = |w: &[char]| match w[1] {
        '.' => w[0].is_alphanumeric() && (w[2].is_lowercase() || w[2].is_numeric()),
        '_' => w[0].is_alphanumeric() && w[2].is_alphanumeric(),
        ':' => w[2] == '/',
        _ => false,
    };
    let is_place = whole[0] == '/' || whole.contains(&'@') || whole.contains(&'\\');
    !(is_short || is_name || has(char::is_numeric) || is_place || whole.windows(3).any(is_joined))
}

#[derive(Default)]
pub struct Spell {
    /// Lo que ya se sabe de cada trozo.
    known: HashMap<Rc<str>, Rc<[Mark]>>,
    /// Lo que se ve, con sus marcas. Lo que no se sabe lleva las de las palabras que ya estaban marcadas.
    seen: Vec<(Rc<str>, Rc<[Mark]>)>,
    /// Por lo que se ha preguntado y aún no han contestado.
    asked: Vec<Rc<str>>,
    /// Desde cuándo falta algo por preguntar, y cuándo cambió por última vez lo que se ve.
    waits: Option<(f64, f64)>,
    /// Las palabras que se han dado por buenas, en minúsculas.
    fine: HashSet<String>,
}

impl Spell {
    /// Lo que se ve ahora.
    pub fn see<T: AsRef<str>>(&mut self, all: &[T], now: f64) {
        let all = all.iter().map(AsRef::as_ref).filter(|t| !t.trim().is_empty());
        if all.clone().eq(self.seen.iter().map(|s| &*s.0)) {
            return;
        }
        let place = |t: &str| {
            let known = self.known.get_key_value(t).map(|(t, m)| (t.clone(), m.clone()));
            let same = || self.seen.iter().find(|s| *s.0 == *t).cloned();
            known.or_else(same).unwrap_or_else(|| (t.into(), self.guess(t)))
        };
        self.seen = all.map(place).collect();
        let is_new = |t: &Rc<str>| !self.known.contains_key(t) && !self.asked.contains(t);
        let lacks = self.seen.iter().any(|s| is_new(&s.0));
        self.waits = lacks.then(|| (self.waits.map_or(now, |w| w.0), now));
    }

    /// Lo que estará marcado en un trozo del que aún no se sabe nada: las palabras que lo estaban.
    fn guess(&self, piece: &str) -> Rc<[Mark]> {
        let words = self.seen.iter().flat_map(|(t, all)| all.iter().map(|m| (&t[m.at.clone()], m.twice)));
        let is_edge = |c: Option<char>| !c.is_some_and(is_word);
        let mut out = vec![];
        for (word, twice) in words.collect::<HashSet<_>>() {
            for (i, _) in piece.match_indices(word) {
                let (before, at) = (&piece[..i], i..i + word.len());
                let last = || before.trim_end().rsplit(|c| !is_word(c)).next().unwrap_or_default();
                let is_whole = is_edge(before.chars().next_back()) && is_edge(piece[at.end..].chars().next());
                if is_whole && (!twice || last().to_lowercase() == word.to_lowercase()) {
                    out.push(Mark { at, twice });
                }
            }
        }
        out.sort_by_key(|m| (m.at.start, m.twice));
        out.dedup_by_key(|m| m.at.start);
        out.into()
    }

    /// Las marcas de un trozo que se ve.
    pub fn marks(&self, piece: &str) -> Vec<Mark> {
        let own = self.seen.iter().find(|s| *s.0 == *piece).map_or(&[][..], |s| &s.1);
        own.iter().filter(|m| !self.fine.contains(&piece[m.at.clone()].to_lowercase())).cloned().collect()
    }

    /// Cuándo hay que preguntar algo, si falta. Hasta que contestan a lo de antes, nunca.
    pub fn due(&self) -> Option<f64> {
        let (since, last) = self.waits.filter(|_| self.asked.is_empty())?;
        Some((last + REST).min(since + LATE))
    }

    /// Por qué trozos hay que preguntar, si ya toca.
    pub fn ask(&mut self, now: f64) -> Vec<String> {
        if self.due().is_none_or(|due| now < due) {
            return vec![];
        }
        self.waits = None;
        for (t, _) in &self.seen {
            if !self.known.contains_key(t) && !self.asked.contains(t) {
                self.asked.push(t.clone());
            }
        }
        self.asked.iter().map(|t| t.to_string()).collect()
    }

    /// Lo que se ha contestado de cada uno.
    pub fn answer(&mut self, all: Vec<(String, Vec<Mark>)>) {
        self.asked.clear();
        for (text, marks) in all {
            let (text, marks): (Rc<str>, Rc<[Mark]>) = (text.into(), marks.into());
            self.seen.iter_mut().filter(|s| s.0 == text).for_each(|s| s.1 = marks.clone());
            self.known.insert(text, marks);
        }
        if self.known.keys().map(|t| t.len()).sum::<usize>() > MOST {
            self.known.retain(|t, _| self.seen.iter().any(|s| s.0 == *t));
        }
    }

    /// Desde ahora, esa palabra está bien.
    pub fn accept(&mut self, word: &str) {
        self.fine.insert(word.to_lowercase());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un corrector de mentira: está mal lo que acaba en «x», y lo repetido.
    pub fn check(text: &str) -> Vec<Mark> {
        let (mut out, mut before) = (vec![], "");
        for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            let twice = word == before;
            if twice || word.ends_with('x') {
                out.push(Mark { at: start..start + word.len(), twice });
            }
            before = word;
        }
        out
    }

    /// Lo que diría Windows si estuvieran mal esas palabras, cada vez que salen.
    fn said(text: &str, words: &[&str]) -> Vec<Flaw> {
        let long = |t: &str| t.encode_utf16().count() as u32;
        let mut all: Vec<_> = words
            .iter()
            .flat_map(|w| {
                text.match_indices(w).map(|(i, w)| Flaw { at: long(&text[..i]), long: long(w), twice: false })
            })
            .collect();
        all.sort_by_key(|f| f.at);
        all
    }

    fn words<'a>(text: &'a str, marks: &[Mark]) -> Vec<&'a str> {
        marks.iter().map(|m| &text[m.at.clone()]).collect()
    }

    /// Lo marcado en un trozo que se ve.
    fn marked<'a>(s: &Spell, piece: &'a str) -> Vec<&'a str> {
        words(piece, &s.marks(piece))
    }

    /// Contesta a todo lo que se pregunte a esa hora.
    fn serve(s: &mut Spell, now: f64) -> Vec<String> {
        let all = s.ask(now);
        s.answer(all.iter().map(|t| (t.clone(), check(t))).collect());
        all
    }

    #[test]
    fn se_marca_lo_que_dice_windows() {
        let t = "Señor 😀 mumdo, holla";
        assert_eq!(said(t, &["holla"]), [Flaw { at: 16, long: 5, twice: false }]);
        assert_eq!(words(t, &agree(t, &[said(t, &["mumdo", "holla"])])), ["mumdo", "holla"]);
        assert_eq!(agree(t, &[]), []);
        // Lo que no puede ser no se marca: media letra, o más allá del final.
        let odd = |at, long| Flaw { at, long, twice: false };
        assert_eq!(agree(t, &[vec![odd(7, 1), odd(6, 1), odd(9, 0), odd(20, 2), odd(21, 1), odd(9, u32::MAX)]]), []);
        assert_eq!(words(t, &agree(t, &[vec![odd(20, 1), odd(9, 5)]])), ["mumdo", "a"]);
    }

    #[test]
    fn con_dos_lenguas_solo_lo_que_esta_mal_en_las_dos() {
        let t = "la house amarilla xyzw de de aquí";
        let (es, en) = (said(t, &["house", "xyzw"]), said(t, &["amarilla", "xyzw", "de", "aquí"]));
        assert_eq!(words(t, &agree(t, &[es.clone(), en.clone()])), ["xyzw"]);
        // Repetida lo está en una, y la otra no la conoce: está bien escrita.
        let again = Flaw { at: 26, long: 2, twice: true };
        let es = [es, vec![again]].concat();
        let both = [Mark { at: 18..22, twice: false }, Mark { at: 26..28, twice: true }];
        assert_eq!(agree(t, &[es.clone(), en.clone()]), both);
        assert_eq!(agree(t, &[en, es]), both);
    }

    #[test]
    fn no_se_marcan_siglas_cifras_ni_direcciones() {
        let all = |t: &str| {
            // Como lo peor que puede hacer Windows: partirlo por los signos y decir que está mal todo.
            let parts: Vec<_> = t.split(|c: char| !crate::text::is_word(c)).filter(|w| !w.is_empty()).collect();
            let at = |w: &str| t[..w.as_ptr() as usize - t.as_ptr() as usize].encode_utf16().count() as u32;
            let flaw = |w: &&str| Flaw { at: at(w), long: w.encode_utf16().count() as u32, twice: false };
            words(t, &agree(t, &[parts.iter().map(flaw).collect()])).join(" ")
        };
        for t in [
            "12abc x64 OTAN ÑU",
            "https://tesera.ejmplo/unapagna?y=1 www.ejmplo.com WWW.Ejmplo.com",
            "alguin@ejmplo.com, (alguin@ejmplo.com)",
            r"C:\Usrs\cosas \\servdor\carpta /usr/locl",
            "archvo.txt, ejmplo.com. una_varible GitHub iPhone",
        ] {
            assert_eq!(all(t), "", "{t}");
        }
        assert_eq!(
            all("mumdo. (mumdo) «mumdo» HOla sí/nno mumdo... Ñ fin.Otra"),
            "mumdo mumdo mumdo HOla sí nno mumdo Ñ fin Otra"
        );
        // Hay escrituras sin mayúsculas.
        assert_eq!(all("שלום مرحبا"), "שלום مرحبا");
    }

    #[test]
    fn se_pregunta_al_dejar_de_escribir() {
        let mut s = Spell::default();
        assert_eq!(s.due(), None);
        s.see(&["hola"], 1.0);
        assert_eq!(s.due(), Some(1.0 + REST));
        assert!(s.ask(1.3).is_empty());
        // Con cada letra se vuelve a esperar.
        s.see(&["hola m"], 1.3);
        s.see(&["hola m"], 1.5);
        assert_eq!(s.due(), Some(1.3 + REST));
        assert_eq!(s.ask(1.75), ["hola m"]);
        // Hasta que contesten no se pregunta nada más.
        assert_eq!((s.due(), s.ask(9.0)), (None, vec![]));
        s.see(&["hola mu"], 1.8);
        assert_eq!((s.due(), s.ask(9.0)), (None, vec![]));
        s.answer(vec![("hola m".into(), vec![])]);
        assert_eq!(s.due(), Some(1.8 + REST));
        assert_eq!(serve(&mut s, 2.25), ["hola mu"]);
        assert_eq!((s.due(), s.ask(9.0)), (None, vec![]));
    }

    #[test]
    fn escribiendo_sin_parar_se_pregunta_de_vez_en_cuando() {
        let mut s = Spell::default();
        let mut text = String::new();
        let mut when = vec![];
        for i in 0..60 {
            let now = 1.0 + f64::from(i) * 0.1;
            text.push('a');
            s.see(&[&text], now);
            if !serve(&mut s, now).is_empty() {
                when.push((now * 10.0).round() / 10.0);
            }
        }
        assert_eq!(when, [3.0, 5.1]);
    }

    #[test]
    fn por_lo_que_ya_se_sabe_no_se_vuelve_a_preguntar() {
        let mut s = Spell::default();
        s.see(&["una malx", "", "  ", "dos", "una malx"], 0.0);
        assert_eq!(serve(&mut s, 1.0), ["una malx", "dos"]);
        assert_eq!(marked(&s, "una malx"), ["malx"]);
        assert_eq!(marked(&s, "dos"), [""; 0]);
        // Se baja y se vuelve a subir.
        s.see(&["dos", "tres"], 2.0);
        assert_eq!(serve(&mut s, 3.0), ["tres"]);
        s.see(&["una malx", "dos"], 4.0);
        assert_eq!((s.due(), marked(&s, "una malx")), (None, vec!["malx"]));
        // Lo que no se ve no tiene marcas que enseñar.
        assert_eq!(marked(&s, "tres"), [""; 0]);
        s.see::<&str>(&[], 5.0);
        assert_eq!((s.due(), marked(&s, "una malx")), (None, vec![]));
    }

    #[test]
    fn mientras_contestan_sigue_marcado_lo_que_ya_lo_estaba() {
        let mut s = Spell::default();
        s.see(&["un malx, y la la casa", "otra pex"], 0.0);
        serve(&mut s, 1.0);
        let now = |s: &mut Spell, all: &[&str]| {
            s.see(all, 2.0);
            all.iter().map(|t| marked(s, t).join(" ")).collect::<Vec<_>>()
        };
        // Se escribe en medio, se parte la línea, se junta con la otra y se borra.
        assert_eq!(now(&mut s, &["un gran malx, y la la casa", "otra pex"]), ["malx la", "pex"]);
        assert_eq!(now(&mut s, &["un gran malx", ", y la la casa", "otra pex"]), ["malx", "la", "pex"]);
        assert_eq!(now(&mut s, &["un gran malx", ", y la la casa otra pex"]), ["malx", "la pex"]);
        assert_eq!(now(&mut s, &["pex malx pex", "la malx"]), ["pex malx pex", "malx"]);
        // Lo que ya no es la misma palabra no se sabe.
        assert_eq!(now(&mut s, &["pexo malxe amalx", "la casa la"]), ["", ""]);
        // Y de lo que se ha dejado de ver no queda nada.
        assert_eq!(now(&mut s, &["malx"]), [""]);
        assert_eq!(serve(&mut s, 3.0), ["malx"]);
        assert_eq!(marked(&s, "malx"), ["malx"]);
    }

    #[test]
    fn lo_que_contestan_manda() {
        let mut s = Spell::default();
        s.see(&["malx"], 0.0);
        serve(&mut s, 1.0);
        s.see(&["el malx"], 2.0);
        assert_eq!(marked(&s, "el malx"), ["malx"]);
        let all = s.ask(3.0);
        // Contestan a algo que ya no se ve, y a lo que sí: en esa frase está bien.
        s.see(&["el malx", "nueva"], 3.1);
        s.answer(all.into_iter().map(|t| (t, vec![])).collect());
        assert_eq!(marked(&s, "el malx"), [""; 0]);
        assert_eq!(s.due(), Some(3.1 + REST));
    }

    #[test]
    fn una_palabra_que_se_da_por_buena_deja_de_marcarse() {
        let mut s = Spell::default();
        s.see(&["un malx y un pex", "Malx"], 0.0);
        serve(&mut s, 1.0);
        s.accept("malx");
        assert_eq!(marked(&s, "un malx y un pex"), ["pex"]);
        assert_eq!(marked(&s, "Malx"), [""; 0]);
        s.see(&["otro malx"], 2.0);
        serve(&mut s, 3.0);
        assert_eq!(marked(&s, "otro malx"), [""; 0]);
    }

    #[test]
    fn no_se_guarda_mas_de_la_cuenta() {
        let mut s = Spell::default();
        for i in 0..200 {
            let all = [format!("una línea malx con el número {i}"), "siempre malx".into()];
            s.see(&all, f64::from(i));
            let asked = serve(&mut s, f64::from(i) + 0.9);
            // Lo que se ve no se olvida nunca.
            assert_eq!(asked.len(), if i == 0 { 2 } else { 1 });
            assert_eq!([marked(&s, &all[0]), marked(&s, &all[1])], [["malx"], ["malx"]]);
        }
        let size: usize = s.known.keys().map(|k| k.len()).sum();
        assert!(size <= MOST && s.known.len() > 5, "{size}");
    }
}
