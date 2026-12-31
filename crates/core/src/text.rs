//! Un texto que puede ser muy grande y en el que se escribe sin esperas.
//!
//! Va en trozos. Los que nadie ha tocado son pedazos del archivo tal como se leyó, sin copiarlos; el
//! que cambia pasa a tener copia propia. Cada uno sabe cuántas líneas tiene, así que para ir a una
//! línea, o a un sitio, basta con recorrer la lista y leer un trozo.
//!
//! Un sitio es siempre un número de bytes desde el principio, entre dos letras. Acaba una línea lo
//! que escriba Windows (`\r\n`), Linux (`\n`) o un Mac antiguo (`\r`), y se deja como esté.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Con qué acaba una línea.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eol {
    #[default]
    Crlf,
    Lf,
    Cr,
}

impl Eol {
    pub fn text(self) -> &'static str {
        match self {
            Self::Crlf => "\r\n",
            Self::Lf => "\n",
            Self::Cr => "\r",
        }
    }
}

/// Si se pinta sobre la letra de antes, como un acento suelto.
pub fn is_over(c: char) -> bool {
    matches!(c as u32,
        0x300..=0x36F | 0x591..=0x5C7 | 0x610..=0x61A | 0x64B..=0x65F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Si es parte de una palabra.
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_over(c)
}

/// Cuántos bytes tienen iguales dos textos, leyéndolos desde el mismo lado.
pub(crate) fn alike(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum()
}

/// Lo que mide un trozo, en bytes. Al escribir en él puede llegar al doble; entonces se parte.
const BLOCK: usize = if cfg!(test) { 16 } else { 1 << 14 };

#[derive(Clone)]
struct Block {
    /// De quién es pedazo: del archivo entero o solo suyo.
    all: Arc<String>,
    part: Range<usize>,
    breaks: usize,
    signs: usize,
}

impl Block {
    fn new(all: Arc<String>, part: Range<usize>) -> Self {
        let (breaks, signs) = count(&all[part.clone()]);
        Self { all, part, breaks, signs }
    }

    fn text(&self) -> &str {
        &self.all[self.part.clone()]
    }

    fn len(&self) -> usize {
        self.part.len()
    }

    fn replace(&mut self, r: Range<usize>, new: &str) {
        if self.part.len() != self.all.len() || Arc::get_mut(&mut self.all).is_none() {
            self.all = Arc::new(self.text().into());
        }
        let mut all = std::mem::take(&mut self.all);
        Arc::make_mut(&mut all).replace_range(r, new);
        let part = 0..all.len();
        *self = Self::new(all, part);
    }

    /// Entre los dos no llenan uno, alguno está vacío o parten un salto de línea.
    fn joins(&self, next: &Block) -> bool {
        let (a, b) = (self.len(), next.len());
        a + b <= BLOCK || a.min(b) == 0 || self.text().ends_with('\r') && next.text().starts_with('\n')
    }

    fn with(&self, next: &Block) -> Vec<Block> {
        cut([self.text(), next.text()].concat())
    }
}

/// Parte un texto en trozos parecidos. Uno vacío es también un trozo.
fn cut(all: String) -> Vec<Block> {
    let (all, n) = (Arc::new(all), 0);
    let parts = all.len().div_ceil(BLOCK).max(1);
    let edges = (1..=parts).map(|i| floor(&all, all.len() * i / parts));
    let block = |from: &mut usize, to: usize| Some(Block::new(all.clone(), std::mem::replace(from, to)..to));
    edges.scan(n, block).collect()
}

/// El último sitio hasta `at` que no parte una letra ni un salto de línea.
fn floor(t: &str, mut at: usize) -> usize {
    let b = t.as_bytes();
    at = at.min(b.len());
    while !t.is_char_boundary(at) || at > 0 && at < b.len() && b[at - 1] == b'\r' && b[at] == b'\n' {
        at -= 1;
    }
    at
}

/// Cuántos saltos de línea y cuántas letras. De 128 en 128 las cuentas caben en un byte, y el
/// compilador las hace de dieciséis en dieciséis.
fn count(t: &str) -> (usize, usize) {
    let b = t.as_bytes();
    let Some((last, most)) = b.split_last() else { return (0, 0) };
    let one = |x: u8, next: u8| {
        let pair = (x == b'\r') & (next == b'\n');
        (((x == b'\n') | (x == b'\r')) as u8 - pair as u8, (x & 0xC0 != 0x80) as u8 - pair as u8)
    };
    let (n, m) = one(*last, 0);
    let mut sum = (n as usize, m as usize);
    for (x, next) in most.chunks(128).zip(b[1..].chunks(128)) {
        let (mut n, mut m) = (0, 0);
        for (x, next) in x.iter().zip(next) {
            let (a, b) = one(*x, *next);
            (n, m) = (n + a, m + b);
        }
        sum = (sum.0 + n as usize, sum.1 + m as usize);
    }
    sum
}

/// Dónde empieza lo que sigue al salto número `n`, si lo hay.
fn after(t: &str, mut n: usize) -> usize {
    let (b, mut from) = (t.as_bytes(), 0);
    // Contar es mucho más rápido que mirar uno a uno: solo se mira donde está.
    while from < b.len() {
        let to = floor(t, from + 128);
        let here = count(&t[from..to]).0;
        if here >= n {
            break;
        }
        (n, from) = (n - here, to);
    }
    let ends = |i: &usize| b[*i] == b'\n' || b[*i] == b'\r' && b.get(i + 1) != Some(&b'\n');
    (from..b.len()).filter(ends).nth(n - 1).map_or(b.len(), |i| i + 1)
}

/// Un trozo de la lista y lo que hay antes que él.
#[derive(Clone, Copy, Default)]
struct Mark {
    i: usize,
    start: usize,
    breaks: usize,
}

#[derive(Clone)]
pub struct Text {
    /// Nunca falta uno, y entre dos no se parte ni una letra ni un salto de línea.
    blocks: Vec<Block>,
    len: usize,
    breaks: usize,
    signs: usize,
    stamp: u64,
    /// El último trozo que se buscó. Casi siempre se pregunta por algo que está al lado.
    near: Cell<Mark>,
}

impl Default for Text {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl Text {
    pub fn new(all: String) -> Self {
        Self::made(cut(all))
    }

    fn made(blocks: Vec<Block>) -> Self {
        let mut t = Self { blocks, len: 0, breaks: 0, signs: 0, stamp: 0, near: Cell::default() };
        t.sum();
        t
    }

    fn sum(&mut self) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.stamp = LAST.fetch_add(1, Ordering::Relaxed);
        self.near.take();
        (self.len, self.breaks, self.signs) = (0, 0, 0);
        for b in &self.blocks {
            self.len += b.len();
            self.breaks += b.breaks;
            self.signs += b.signs;
        }
    }

    /// Lo que ocupa, en bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Cuántas líneas tiene. Vacío tiene una.
    pub fn lines(&self) -> usize {
        self.breaks + 1
    }

    /// Cuántas letras tiene, y cada salto de línea cuenta como una.
    pub fn signs(&self) -> usize {
        self.signs
    }

    /// Lo mismo en una parte.
    pub fn signs_in(&self, r: Range<usize>) -> usize {
        let mut end = 0;
        let signs = |b: &Block| {
            let start = end;
            end += b.len();
            match r.start.max(start)..r.end.min(end) {
                // Entero ya sabe cuántas tiene.
                own if own == (start..end) => b.signs,
                own if own.start < own.end => count(&b.text()[own.start - start..own.end - start]).1,
                _ => 0,
            }
        };
        self.blocks.iter().map(signs).sum()
    }

    /// Si dice lo mismo que otro.
    pub fn is_same(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        let [mut mine, mut own] = [self, other].map(|t| t.pieces(0..t.len).map(str::as_bytes));
        let (mut a, mut b): (&[u8], &[u8]) = (&[], &[]);
        loop {
            a = if a.is_empty() { mine.next().unwrap_or_default() } else { a };
            b = if b.is_empty() { own.next().unwrap_or_default() } else { b };
            let n = a.len().min(b.len());
            if n == 0 || a[..n] != b[..n] {
                return a.is_empty() && b.is_empty();
            }
            (a, b) = (&a[n..], &b[n..]);
        }
    }

    /// El primer trozo que llega hasta donde se busca: lo dice `reach`, con lo que hay antes y después
    /// de cada uno. Si no llega ninguno, el último.
    fn seek(&self, reach: impl Fn(usize, usize) -> bool) -> Mark {
        let mut m = self.near.get();
        while m.i > 0 && reach(m.start, m.breaks) {
            m.i -= 1;
            (m.start, m.breaks) = (m.start - self.blocks[m.i].len(), m.breaks - self.blocks[m.i].breaks);
        }
        while m.i + 1 < self.blocks.len() {
            let next = (m.start + self.blocks[m.i].len(), m.breaks + self.blocks[m.i].breaks);
            if reach(next.0, next.1) {
                break;
            }
            m = Mark { i: m.i + 1, start: next.0, breaks: next.1 };
        }
        self.near.set(m);
        m
    }

    /// El trozo en el que cae un sitio y dónde empieza. El final es del último.
    fn find(&self, at: usize) -> (usize, usize) {
        let m = self.seek(|end, _| at < end);
        (m.i, m.start)
    }

    /// En qué línea está un sitio. La primera es la cero.
    pub fn line_at(&self, at: usize) -> usize {
        let m = self.seek(|end, _| at < end);
        m.breaks + count(&self.blocks[m.i].text()[..at - m.start]).0
    }

    fn start_of(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let m = self.seek(|_, breaks| line <= breaks);
        m.start + after(self.blocks[m.i].text(), line - m.breaks)
    }

    /// De dónde a dónde va una línea, sin su salto. Las que no hay son la última.
    pub fn line(&self, n: usize) -> Range<usize> {
        let start = self.start_of(n.min(self.breaks));
        if n >= self.breaks {
            return start..self.len;
        }
        start..self.above(self.start_of(n + 1)).unwrap_or(start)
    }

    /// Dónde empieza la línea en la que está un sitio.
    pub fn start(&self, at: usize) -> usize {
        // Lo que se sabe buscar deprisa es una sola letra.
        let last = |t: &str| {
            let from = t.rfind('\n').map_or(0, |i| i + 1);
            t[from..].rfind('\r').map(|i| from + i + 1).or((from > 0).then_some(from))
        };
        let (i, start) = self.find(at);
        if let Some(n) = last(&self.blocks[i].text()[..at - start]) {
            return start + n;
        }
        let mut end = start;
        for b in self.blocks[..i].iter().rev() {
            if let Some(n) = Some(b).filter(|b| b.breaks > 0).and_then(|b| last(b.text())) {
                return end - b.len() + n;
            }
            end -= b.len();
        }
        0
    }

    /// Dónde acaba, sin su salto.
    pub fn end(&self, at: usize) -> usize {
        let first = |t: &str| {
            let to = t.find('\n').unwrap_or(t.len());
            t[..to].find('\r').or((to < t.len()).then_some(to))
        };
        let (i, start) = self.find(at);
        if let Some(n) = first(&self.blocks[i].text()[at - start..]) {
            return at + n;
        }
        let mut from = start + self.blocks[i].len();
        for b in &self.blocks[i + 1..] {
            if let Some(n) = Some(b).filter(|b| b.breaks > 0).and_then(|b| first(b.text())) {
                return from + n;
            }
            from += b.len();
        }
        self.len
    }

    /// Dónde empieza la que sigue a la que acaba ahí.
    pub fn below(&self, end: usize) -> Option<usize> {
        let is_pair = || self.byte(end) == b'\r' && end + 1 < self.len && self.byte(end + 1) == b'\n';
        (end < self.len).then(|| end + 1 + is_pair() as usize)
    }

    /// Dónde acaba la de antes de la que empieza ahí.
    pub fn above(&self, start: usize) -> Option<usize> {
        let is_pair = || start > 1 && self.byte(start - 2) == b'\r' && self.byte(start - 1) == b'\n';
        (start > 0).then(|| start - 1 - is_pair() as usize)
    }

    /// Un número que cambia con el texto: dos con el mismo son iguales.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    fn byte(&self, at: usize) -> u8 {
        let (i, start) = self.find(at);
        self.blocks[i].text().as_bytes()[at - start]
    }

    /// Un sitio que se puede usar: ni a mitad de una letra, ni de un salto, ni más allá del final.
    pub fn near(&self, at: usize) -> usize {
        let (i, start) = self.find(at.min(self.len));
        start + floor(self.blocks[i].text(), at.min(self.len) - start)
    }

    pub fn read(&self, r: Range<usize>) -> Cow<'_, str> {
        let mut all = self.pieces(r.clone());
        let first = all.next().unwrap_or_default();
        if first.len() == r.len() {
            return first.into();
        }
        let mut out = String::with_capacity(r.len());
        out.push_str(first);
        out.extend(all);
        out.into()
    }

    /// Lo mismo a trozos, sin copiar nada.
    pub fn pieces(&self, r: Range<usize>) -> impl Iterator<Item = &str> {
        let (first, mut at) = self.find(r.start);
        let part = move |b: &'_ Block| {
            let own = at..at + b.len();
            at = own.end;
            (own.start < r.end).then(|| r.start.max(own.start) - own.start..r.end.min(own.end) - own.start)
        };
        let blocks = &self.blocks[first..];
        blocks.iter().zip(blocks.iter().map_while(part)).map(|(b, r)| &b.text()[r]).filter(|t| !t.is_empty())
    }

    /// Con qué acaba la primera línea, si hay más de una.
    pub fn eol(&self) -> Option<Eol> {
        self.ends().next().map(|(_, eol)| eol)
    }

    /// Dónde está cada salto de línea, y cuál es.
    pub fn ends(&self) -> impl Iterator<Item = (usize, Eol)> {
        let mut start = 0;
        self.blocks.iter().flat_map(move |b| {
            let at = start;
            start += b.len();
            let t = b.text().as_bytes();
            let end = move |i: usize| match t[i] {
                b'\r' if t.get(i + 1) == Some(&b'\n') => Some((at + i, Eol::Crlf)),
                b'\r' => Some((at + i, Eol::Cr)),
                b'\n' if i == 0 || t[i - 1] != b'\r' => Some((at + i, Eol::Lf)),
                _ => None,
            };
            (0..if b.breaks > 0 { t.len() } else { 0 }).filter_map(end)
        })
    }

    /// Otro texto con `new` en el lugar de cada una de esas partes, que van en orden y sin pisarse.
    pub fn with(&self, places: impl IntoIterator<Item = Range<usize>>, new: &str) -> Self {
        let mut places = places.into_iter().peekable();
        let mut made: Vec<Block> = Vec::with_capacity(self.blocks.len());
        let mut add = |b: Block| match made.pop_if(|last| last.joins(&b)) {
            Some(last) => made.extend(last.with(&b)),
            None => made.push(b),
        };
        let (mut blocks, mut end) = (self.blocks.iter(), 0);
        while let Some(mut b) = blocks.next() {
            let mut start = end;
            end += b.len();
            if places.peek().is_none_or(|p| p.start >= end) {
                add(b.clone());
                continue;
            }
            let (mut all, mut from) = (String::new(), start);
            while let Some(p) = places.next_if(|p| p.start < end) {
                all += &b.text()[from - start..p.start - start];
                all += new;
                while p.end > end
                    && let Some(next) = blocks.next()
                {
                    (b, start) = (next, end);
                    end += b.len();
                }
                from = p.end;
            }
            all += &b.text()[from - start..];
            cut(all).into_iter().for_each(&mut add);
        }
        Self::made(made)
    }

    /// Lo que ocupa de más tener este texto además de otro del que salió, en bytes.
    pub fn apart(&self, other: &Self) -> usize {
        let place = |b: &Block| b.text().as_ptr() as usize;
        let known: HashSet<_> = other.blocks.iter().map(place).collect();
        let new = self.blocks.iter().filter(|b| !known.contains(&place(b)));
        new.map(Block::len).sum::<usize>() + self.blocks.len() * size_of::<Block>()
    }

    /// Pone `new` donde estaba `old`.
    pub fn replace(&mut self, old: Range<usize>, new: &str) {
        let (a, start) = self.find(old.start);
        let (z, last) = if old.end <= start + self.blocks[a].len() { (a, start) } else { self.find(old.end) };
        let (head, tail) = (old.start - start, old.end - last);
        let mut end = a;
        if a == z && self.blocks[a].len() - old.len() + new.len() <= 2 * BLOCK {
            self.blocks[a].replace(head..tail, new);
        } else {
            let all = [&self.blocks[a].text()[..head], new, &self.blocks[z].text()[tail..]].concat();
            let made = cut(all);
            end += made.len() - 1;
            self.blocks.splice(a..=z, made);
        }
        // Los trozos pequeños se juntan con el de al lado.
        for i in (a.saturating_sub(1)..=end).rev() {
            if i + 1 < self.blocks.len() && self.blocks[i].joins(&self.blocks[i + 1]) {
                let both = self.blocks[i].with(&self.blocks[i + 1]);
                self.blocks.splice(i..=i + 1, both);
            }
        }
        self.sum();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Números al azar, siempre los mismos.
    pub struct Dice(u64);

    impl Dice {
        pub fn new(seed: u64) -> Self {
            Self(seed << 32 | 0x9E37_79B9)
        }

        pub fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }

        fn text(&mut self, most: usize) -> String {
            const PARTS: &[&str] = &["a", "b", "ñ", "€", "😀", " ", "\r", "\n", "\r\n", "una frase ", "\n\r"];
            (0..self.below(most + 1)).map(|_| PARTS[self.below(PARTS.len())]).collect()
        }
    }

    /// Lo mismo, hecho de la manera más tonta.
    fn starts(t: &str) -> Vec<usize> {
        let b = t.as_bytes();
        let ends = |i: &usize| b[*i] == b'\n' || b[*i] == b'\r' && b.get(i + 1) != Some(&b'\n');
        std::iter::once(0).chain((0..b.len()).filter(ends).map(|i| i + 1)).collect()
    }

    fn check(t: &Text, model: &str) {
        assert_eq!(t.read(0..t.len()), model);
        assert_eq!((t.len(), t.is_empty()), (model.len(), model.is_empty()));
        let starts = starts(model);
        assert_eq!(t.lines(), starts.len(), "{model:?}");
        assert_eq!(t.signs(), model.chars().count() - model.matches("\r\n").count(), "{model:?}");
        let mut lines: Vec<Range<usize>> = vec![];
        for (n, start) in starts.iter().enumerate() {
            let next = starts.get(n + 1).copied();
            let all = &model[*start..next.unwrap_or(model.len())];
            let end = start + all.trim_end_matches(['\r', '\n']).len();
            assert_eq!(t.line(n), *start..end, "la línea {n} de {model:?}");
            let above = lines.last().map(|l| l.end);
            assert_eq!((t.above(*start), t.below(end)), (above, next), "al lado de la {n} de {model:?}");
            lines.push(*start..end);
        }
        assert_eq!(t.line(starts.len() + 3), t.line(starts.len() - 1));
        for at in 0..=model.len() + 2 {
            let mut good = at.min(model.len());
            while !model.is_char_boundary(good) || model[..good].ends_with('\r') && model[good..].starts_with('\n') {
                good -= 1;
            }
            assert_eq!(t.near(at), good, "{at} de {model:?}");
            let n = starts.iter().filter(|s| **s <= good).count() - 1;
            assert_eq!(t.line_at(good), n, "{good} de {model:?}");
            assert_eq!(t.start(good)..t.end(good), lines[n], "{good} de {model:?}");
        }
    }

    #[test]
    fn una_linea_acaba_de_las_tres_maneras() {
        let t = Text::new("uno\r\ndos\ntres\rcuatro".into());
        assert_eq!(t.lines(), 4);
        assert_eq!([0, 1, 2, 3].map(|n| t.read(t.line(n)).into_owned()), ["uno", "dos", "tres", "cuatro"]);
        assert_eq!(t.signs(), 19);
        check(&Text::new(String::new()), "");
        check(&Text::new("\r\n".into()), "\r\n");
        check(&Text::new("\n\r".into()), "\n\r");
    }

    #[test]
    fn lo_que_no_se_toca_no_se_copia() {
        let long = "una línea cualquiera\r\n".repeat(50);
        let mut t = Text::new(long.clone());
        let own = |t: &Text| t.pieces(0..t.len()).map(|p| p.as_ptr() as usize).collect::<Vec<_>>();
        let before = own(&t);
        t.replace(500..500, "x");
        let after = own(&t);
        let same = before.iter().filter(|p| after.contains(p)).count();
        assert!(before.len() > 20 && same >= before.len() - 3, "{same} de {}", before.len());
        // Una copia se queda como estaba aunque la otra siga cambiando.
        let kept = t.clone();
        t.replace(0..t.len(), "nada");
        assert_eq!(kept.len(), long.len() + 1);
        assert_eq!(t.read(0..4), "nada");
    }

    #[test]
    fn cualquier_cambio_da_lo_mismo_que_en_un_texto_corriente() {
        for seed in 1..=60 {
            let mut d = Dice::new(seed);
            let mut model = d.text(80);
            let mut t = Text::new(model.clone());
            check(&t, &model);
            for _ in 0..60 {
                let mut at = [0; 2].map(|_| t.near(d.below(model.len() + 1)));
                at.sort();
                // Casi siempre se cambia poco y cerca, que es como se escribe.
                if d.below(4) > 0 {
                    at[1] = t.near(at[1].min(at[0] + d.below(6))).max(at[0]);
                }
                let new = if d.below(9) == 0 { d.text(200) } else { d.text(3) };
                let part = &model[at[0]..at[1]];
                assert_eq!(t.read(at[0]..at[1]), part);
                assert_eq!(t.signs_in(at[0]..at[1]), part.chars().count() - part.matches("\r\n").count());
                t.replace(at[0]..at[1], &new);
                model.replace_range(at[0]..at[1], &new);
                check(&t, &model);
            }
        }
    }

    #[test]
    fn varios_cambios_de_una_vez() {
        for seed in 1..=300 {
            let mut d = Dice::new(seed);
            let model = d.text(120);
            let t = Text::new(model.clone());
            // Con las orillas cerca unas de otras, o tapando varios trozos.
            let mut at: Vec<_> = (0..d.below(12) * 2).map(|_| t.near(d.below(model.len() + 1))).collect();
            at.sort();
            let places: Vec<_> = at.as_chunks::<2>().0.iter().map(|[a, b]| *a..*b).filter(|r| !r.is_empty()).collect();
            let new = d.text(3);
            let mut changed = model.clone();
            places.iter().rev().for_each(|r| changed.replace_range(r.clone(), &new));
            check(&t.with(places, &new), &changed);
            check(&t, &model);
        }
        let t = Text::new("una línea cualquiera\r\n".repeat(50));
        let own = |t: &Text| t.pieces(0..t.len()).map(|p| p.as_ptr() as usize).collect::<Vec<_>>();
        let (before, after) = (own(&t), own(&t.with(std::iter::once(500..510), "x")));
        let same = before.iter().filter(|p| after.contains(p)).count();
        assert!(same >= before.len() - 3, "{same} de {}", before.len());
    }

    #[test]
    fn se_sabe_si_es_el_mismo_texto() {
        let mut t = Text::new("uno\ndos".into());
        let copy = t.clone();
        assert_eq!(t.stamp(), copy.stamp());
        t.replace(0..1, "U");
        assert_ne!(t.stamp(), copy.stamp());
        assert_ne!(copy.with(std::iter::once(0..1), "U").stamp(), copy.stamp());
        assert_ne!(Text::default().stamp(), Text::default().stamp());
    }

    #[test]
    fn dos_textos_iguales_partidos_de_otra_manera() {
        for seed in 1..=100 {
            let mut d = Dice::new(seed);
            let model = d.text(120);
            let whole = Text::new(model.clone());
            let mut t = Text::default();
            while t.len() < model.len() {
                let from = t.len();
                t.replace(from..from, &model[from..whole.near(from + 1 + d.below(9)).max(whole.near(from + 4))]);
            }
            assert!(t.is_same(&whole) && whole.is_same(&t), "{model:?}");
            if let Some((at, c)) = model.char_indices().nth(d.below(40)) {
                t.replace(at..at + c.len_utf8(), if c == 'z' { "y" } else { "z" });
                assert!(!t.is_same(&whole) && !whole.is_same(&t), "{model:?}");
            }
        }
    }

    #[test]
    fn con_que_acaban_las_lineas() {
        let eol = |t: &str| Text::new(t.into()).eol();
        assert_eq!(
            ["", "una sola", "a\nb\r\n", "a\r\nb\n", "\r"].map(eol),
            [None, None, Some(Eol::Lf), Some(Eol::Crlf), Some(Eol::Cr)]
        );
        assert_eq!(eol(&format!("{}\r\nfin", "larga ".repeat(40))), Some(Eol::Crlf));
        for seed in 1..=60 {
            let model = Dice::new(seed).text(80);
            let t = Text::new(model.clone());
            let ends: Vec<_> = starts(&model).iter().skip(1).copied().collect();
            assert_eq!(t.ends().map(|(at, eol)| at + eol.text().len()).collect::<Vec<_>>(), ends);
            assert!(t.ends().all(|(at, eol)| model[at..].starts_with(eol.text())));
        }
    }

    #[test]
    fn que_es_parte_de_una_palabra() {
        assert!("aÑ9_中é".chars().all(is_word));
        assert!("e\u{301}".chars().all(is_word), "un acento suelto");
        assert!(!" ,.-😀\n\u{a0}¿".chars().any(is_word));
    }

    #[test]
    fn borrar_mucho_no_deja_migas() {
        let mut t = Text::new("0123456789abcdef".repeat(200));
        for _ in 0..195 {
            for i in 0..16 {
                let at = (i * t.len() / 16).min(t.len() - 1);
                t.replace(at..at + 1, "");
            }
        }
        let n = t.pieces(0..t.len()).count();
        assert!(n <= t.len() / 4 + 2, "{n} trozos para {} bytes", t.len());
    }
}
