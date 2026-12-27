//! Buscar en un texto, también si no cabe entero en un trozo.

use crate::text::{Text, is_word};
use std::borrow::Cow;
use std::ops::Range;

/// Qué se busca y cómo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    pub what: String,
    /// Distingue mayúsculas de minúsculas.
    pub case: bool,
    /// Solo palabras completas.
    pub whole: bool,
}

/// De cuánto en cuánto se lee, en bytes.
const WINDOW: usize = if cfg!(test) { 7 } else { 1 << 16 };

/// Lo mismo, preparado para buscarlo muchas veces.
pub struct Finder {
    /// Cada letra, en minúscula y en mayúscula.
    letters: Vec<[String; 2]>,
    /// Lo que se busca, si tiene que ser igual.
    exact: Option<String>,
    whole: bool,
    /// Lo más que puede ocupar.
    most: usize,
}

impl Finder {
    /// Nada, si no hay nada que buscar.
    pub fn new(f: &Find) -> Option<Self> {
        fn one(mut all: impl Iterator<Item = char>, c: char) -> String {
            let first = all.next().filter(|_| all.next().is_none());
            first.unwrap_or(c).into()
        }
        let letters: Vec<_> = f.what.chars().map(|c| [one(c.to_lowercase(), c), one(c.to_uppercase(), c)]).collect();
        let most = letters.iter().map(|[a, b]| a.len().max(b.len())).sum();
        (most > 0).then(|| Self { letters, exact: f.case.then(|| f.what.clone()), whole: f.whole, most })
    }

    /// Lo primero que hay en `t` desde un sitio.
    fn hit(&self, t: &str, from: usize) -> Option<Range<usize>> {
        if let Some(what) = &self.exact {
            return t[from..].find(what).map(|i| from + i..from + i + what.len());
        }
        let b = t.as_bytes();
        let firsts = [0, 1].map(|i| self.letters[0][i].as_bytes()[0]);
        let fits = |at: usize| {
            let next =
                |at: usize, l: &[String; 2]| l.iter().find(|l| b[at..].starts_with(l.as_bytes())).map(|l| at + l.len());
            self.letters.iter().try_fold(at, next).map(|end| at..end)
        };
        (from..b.len()).filter(|i| firsts.contains(&b[*i])).find_map(fits)
    }

    /// Lo primero de un pedazo que empieza antes de `to`. El pedazo sale de `start` del texto.
    fn next(&self, t: &Text, (w, start): (&str, usize), mut from: usize, to: usize) -> Option<Range<usize>> {
        let glued = |at: usize| {
            let (a, b) = (t.near((start + at).saturating_sub(1)), t.near(start + at + 4));
            let near = t.read(a..b);
            let (left, right) = near.split_at(start + at - a);
            left.chars().next_back().is_some_and(is_word) && right.chars().next().is_some_and(is_word)
        };
        loop {
            let m = self.hit(w, from).filter(|m| m.start < to)?;
            if !(self.whole && (glued(m.start) || glued(m.end))) {
                return Some(m);
            }
            from = m.start + w[m.start..].chars().next()?.len_utf8();
        }
    }

    /// Todo lo que hay en una parte del texto, en orden y sin pisarse.
    pub fn all<'a>(&'a self, t: &'a Text, r: Range<usize>) -> impl Iterator<Item = Range<usize>> + 'a {
        let (mut w, mut start, mut to, mut from) = (Cow::Borrowed(""), r.start, 0, 0);
        std::iter::from_fn(move || {
            loop {
                if let Some(m) = self.next(t, (&w, start), from, to) {
                    from = m.end;
                    return Some(start + m.start..start + m.end);
                }
                // Lo encontrado puede haber entrado ya en el pedazo que sigue.
                let next = start + to.max(from);
                if next >= r.end {
                    return None;
                }
                let end = t.near((next + WINDOW).min(r.end));
                w = t.read(next..t.near((end + self.most).min(r.end)));
                (start, to, from) = (next, end - next, 0);
            }
        })
    }

    /// Lo que empieza en una parte, y por dónde seguir para no dejarse nada ni verlo dos veces.
    pub fn part(&self, t: &Text, r: Range<usize>) -> (Vec<Range<usize>>, usize) {
        let end = t.near((r.end + self.most).min(t.len()));
        let some: Vec<_> = self.all(t, r.start..end).take_while(|m| m.start < r.end).collect();
        let next = some.last().map_or(r.end, |m| m.end.max(r.end));
        (some, next)
    }

    /// Si esa parte es justo lo que se busca.
    pub fn is(&self, t: &Text, r: Range<usize>) -> bool {
        r.len() <= self.most && self.first(t, r.clone()) == Some(r)
    }

    pub fn first(&self, t: &Text, r: Range<usize>) -> Option<Range<usize>> {
        self.all(t, r).next()
    }

    pub fn last(&self, t: &Text, r: Range<usize>) -> Option<Range<usize>> {
        let mut end = r.end;
        while end > r.start {
            let start = t.near(end.saturating_sub(WINDOW)).max(r.start);
            let w = t.read(start..t.near((end + self.most).min(r.end)));
            let mut from = 0;
            let next = || {
                let m = self.next(t, (&w, start), from, end - start)?;
                from = m.start + w[m.start..].chars().next()?.len_utf8();
                Some(start + m.start..start + m.end)
            };
            if let Some(m) = std::iter::from_fn(next).last() {
                return Some(m);
            }
            end = start;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn find(what: &str, case: bool, whole: bool) -> Find {
        Find { what: what.into(), case, whole }
    }

    fn all(t: &str, f: &Find) -> Vec<Range<usize>> {
        Finder::new(f).unwrap().all(&Text::new(t.into()), 0..t.len()).collect()
    }

    #[test]
    fn con_y_sin_mayusculas_y_por_palabras() {
        let t = "La Ñandú y la ñandú: LAS ÑANDÚES, la.";
        assert_eq!(all(t, &find("la", false, false)), [0..2, 13..15, 25..27, 40..42]);
        assert_eq!(all(t, &find("la", true, false)), [13..15, 40..42]);
        assert_eq!(all(t, &find("la", false, true)), [0..2, 13..15, 40..42]);
        assert_eq!(all(t, &find("ñandú", false, false)).len(), 3);
        assert!(all(t, &find("ñandú", true, false)).iter().eq([&(16..23)]));
        assert_eq!(all(t, &find("ñandú", false, true)).len(), 2);
        assert!(all(t, &find(", la", true, true)).iter().eq([&(38..42)]));
        assert!(Finder::new(&find("", false, false)).is_none());
    }

    /// Todos los que hay, también los que se pisan, buscados de la manera más tonta.
    fn slow(t: &str, f: &Find) -> Vec<Range<usize>> {
        let one = |mut all: Vec<char>, c: char| if all.len() == 1 { all.remove(0) } else { c };
        let same = |c: char, n: char| {
            let forms = [one(n.to_lowercase().collect(), n), one(n.to_uppercase().collect(), n)];
            c == n || !f.case && forms.contains(&c)
        };
        let find = |(at, _): (usize, char)| {
            let mut rest = t[at..].chars();
            let fits = f.what.chars().all(|n| rest.next().is_some_and(|c| same(c, n)));
            let end = t.len() - rest.as_str().len();
            let glued = |i: usize| {
                let (a, b) = (t[..i].chars().next_back(), t[i..].chars().next());
                a.is_some_and(is_word) && b.is_some_and(is_word)
            };
            (fits && !(f.whole && (glued(at) || glued(end)))).then_some(at..end)
        };
        t.char_indices().filter_map(find).collect()
    }

    #[test]
    fn por_partes_sale_lo_mismo() {
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let t: String = (0..40).map(|_| ["a", "A", "ñ", " ", "\r\n", "aa"][d.below(6)]).collect();
            let f = find(["a", "aa", "aña", "ñ", "a a"][d.below(5)], d.below(2) == 0, d.below(3) == 0);
            let (text, finder) = (Text::new(t.clone()), Finder::new(&f).unwrap());
            let (mut from, mut got) = (0, vec![]);
            while from < t.len() {
                let to = text.near((from + 4 + d.below(9)).min(t.len()));
                let (some, next) = finder.part(&text, from..to);
                assert!(next >= to && some.iter().all(|m| m.start >= from && m.start < to));
                got.extend(some);
                from = next;
            }
            assert_eq!(got, all(&t, &f), "{f:?} en {t:?}");
        }
    }

    #[test]
    fn encuentra_lo_mismo_que_buscando_letra_a_letra() {
        const PARTS: &[&str] = &["a", "A", "b", "B", "ñ", "Ñ", "ß", "😀", " ", "_", ",", "\r\n", "ab", "aB "];
        for seed in 1..=400 {
            let mut d = Dice::new(seed);
            let mut make = |n: usize| (0..n).map(|_| PARTS[d.below(PARTS.len())]).collect::<String>();
            let (t, what) = (make(60), make(1 + seed as usize % 3).replace("\r\n", "."));
            let f = find(&what, d.below(2) == 0, d.below(3) == 0);
            let (text, finder) = (Text::new(t.clone()), Finder::new(&f).unwrap());
            for _ in 0..20 {
                let mut at = [0; 2].map(|_| text.near(d.below(t.len() + 1)));
                at.sort();
                let r = at[0]..at[1];
                let mut good = slow(&t, &f);
                good.retain(|m| m.start >= r.start && m.end <= r.end);
                assert_eq!(finder.last(&text, r.clone()), good.last().cloned(), "{f:?} en {r:?} de {t:?}");
                let mut free = r.start;
                good.retain(|m| {
                    let is_free = m.start >= free;
                    free = if is_free { m.end } else { free };
                    is_free
                });
                assert_eq!(finder.all(&text, r.clone()).collect::<Vec<_>>(), good, "{f:?} en {r:?} de {t:?}");
                assert_eq!(finder.first(&text, r), good.first().cloned());
            }
        }
    }
}
