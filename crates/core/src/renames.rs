//! Cambiar el nombre de varios a la vez.
//!
//! Se escribe en uno de ellos. Si es un nombre entero, es para todos, cada uno con su número. Si no, lo que cambia en él
//! cambia en los que lo tengan, y lo demás de cada nombre se queda como está.

use crate::route;
use crate::text::{alike, is_over};
use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Uno de los que cambian de nombre.
#[derive(Clone, Copy, Debug)]
pub struct One<'a> {
    pub name: &'a str,
    /// Dónde está. Los que están en el mismo sitio no se pueden llamar igual.
    pub folder: &'a str,
    pub is_folder: bool,
}

/// Lo que se ha escrito en uno de ellos.
#[derive(Clone, Copy, Debug)]
pub struct Typed<'a> {
    /// En cuál.
    pub own: usize,
    /// Cómo se llamaría.
    pub new: &'a str,
    /// Las partes de su nombre que han cambiado, y dónde está en el nuevo lo que hay en su lugar.
    pub changes: &'a [(Range<usize>, Range<usize>)],
}

// ------------------------------------------------------------------ los trozos de un nombre

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    Sign(char),
}

fn kind(c: char) -> Kind {
    match c {
        c if c.is_numeric() => Kind::Number,
        c if c.is_alphabetic() || is_over(c) => Kind::Word,
        c => Kind::Sign(c),
    }
}

/// Dos letras seguidas son del mismo trozo. «miFoto» son dos palabras.
fn joins(a: char, b: char) -> bool {
    match (kind(a), kind(b)) {
        (Kind::Word, Kind::Word) => !(a.is_lowercase() && b.is_uppercase()),
        (a, b) => a == Kind::Number && b == Kind::Number,
    }
}

struct Part {
    kind: Kind,
    at: Range<usize>,
}

/// Un nombre sin su extensión: palabras, números y signos, uno detrás de otro.
struct Name<'a> {
    text: &'a str,
    parts: Vec<Part>,
}

/// Un sitio de un nombre: en qué trozo, y cuántas letras de él van antes.
type Spot = (usize, usize);

/// Todas.
const END: usize = usize::MAX;

impl<'a> Name<'a> {
    fn new(text: &'a str) -> Self {
        let (mut parts, mut last): (Vec<Part>, _) = (vec![], None);
        for (i, c) in text.char_indices() {
            let end = i + c.len_utf8();
            match parts.last_mut().filter(|_| last.is_some_and(|last| joins(last, c))) {
                Some(p) => p.at.end = end,
                None => parts.push(Part { kind: kind(c), at: i..end }),
            }
            last = Some(c);
        }
        Self { text, parts }
    }

    fn part(&self, i: usize) -> &'a str {
        &self.text[self.parts[i].at.clone()]
    }

    fn kind(&self, i: usize) -> Option<Kind> {
        self.parts.get(i).map(|p| p.kind)
    }

    /// Ese sitio, si el primero de los trozos es otro.
    fn at(&self, first: usize, (part, letters): Spot) -> usize {
        let Some(p) = self.parts.get(first + part) else { return self.text.len() };
        let own = self.part(first + part);
        p.at.start + own.char_indices().nth(letters).map_or(own.len(), |(i, _)| i)
    }
}

// ------------------------------------------------------------------ lo que cambia

/// Algo que se quita y lo que se pone en su lugar.
#[derive(Clone)]
struct Piece<'a> {
    old: Range<usize>,
    new: &'a str,
    /// Dónde va el número.
    hole: Option<Range<usize>>,
}

/// Lo mismo, contando desde el primero de los trozos en los que está.
struct Edit<'a> {
    from: Spot,
    to: Spot,
    new: &'a str,
    hole: Option<Range<usize>>,
}

/// Lo que cambia en unos trozos seguidos, que pueden no ser ninguno. Si se junta con el de al lado, él también cambia.
struct Change<'a> {
    at: Range<usize>,
    edits: Vec<Edit<'a>>,
}

/// Qué pasa con las extensiones.
#[derive(Clone, Copy)]
enum Ext<'a> {
    /// Cada uno se queda la suya, con esto detrás.
    Same(&'a str),
    /// Los archivos que tenían la misma ahora tienen otra.
    Other(&'a str),
}

fn cut(name: &str, is_folder: bool) -> (&str, &str) {
    name.split_at(if is_folder { name.len() } else { route::stem(name) })
}

/// Lo que cambia del nombre y lo que cambia de la extensión.
fn split<'a>(own: &One, typed: &Typed<'a>) -> (Vec<Piece<'a>>, Ext<'a>) {
    let ((name, ext), whole) = (cut(own.name, own.is_folder), own.name.len());
    let long = name.len();
    let new = typed.new.trim_end_matches([' ', '.']);
    let bare = new.trim_start();
    let end = new.len() - bare.len() + cut(bare, own.is_folder).0.len();
    let mut touched = typed.changes.iter().skip_while(|(old, _)| old.end <= long && old.end < whole);
    // Hasta dónde llega ahora el nombre, y qué pasa con la extensión.
    let (to, ext) = match (touched.next(), touched.last()) {
        (Some((old, own)), None) if long < whole && old.start == whole && own.start - ext.len() != end => {
            (own.start - ext.len(), Ext::Same(&typed.new[own.clone()]))
        }
        (Some((old, own)), None) if *old == (long..whole) && own.is_empty() => (own.start, Ext::Other("")),
        (Some((_, own)), None) if long == whole && end >= own.start => (end, Ext::Other(&new[end..])),
        (Some(first), last) if long < whole => {
            let (old, own) = last.unwrap_or(first);
            // Al escribir otro nombre sin ella no se quiere quitar.
            let is_gone = own.is_empty() || old.end < whole;
            let same = &new[end..] == ext || end == new.len() && !is_gone;
            (end, if same { Ext::Same("") } else { Ext::Other(&new[end..]) })
        }
        _ if long == whole => (new.len(), Ext::Same("")),
        _ => (typed.new.len() - ext.len(), Ext::Same("")),
    };
    let piece = |old, own: Range<usize>| Piece { old, new: &typed.new[own], hole: None };
    // Hasta dónde se ha mirado, y dónde sigue lo que no ha cambiado.
    let (mut pieces, mut at, mut from) = (vec![], (0, 0), (0, 0));
    for (old, own) in typed.changes.iter().cloned().chain([(whole..whole, 0..0)]) {
        let same = (old.start.min(long)).saturating_sub(from.0).min(to.saturating_sub(from.1));
        if same > 0 {
            if at != from {
                pieces.push(piece(at.0..from.0, at.1..from.1));
            }
            at = (from.0 + same, from.1 + same);
        }
        from = (old.end, own.end);
    }
    if at != (long, to) {
        pieces.push(piece(at.0..long, at.1..to));
    }
    (pieces, ext)
}

impl<'a> Change<'a> {
    fn new(own: &Name, piece: &Piece<'a>) -> Self {
        let Piece { old, new, hole } = piece.clone();
        let all = &own.parts;
        let first = |is: &dyn Fn(&Part) -> bool| all.iter().position(is).unwrap_or(all.len());
        let mut at = first(&|p| p.at.end > old.start)..first(&|p| p.at.start >= old.end);
        let is_next = |a: Option<char>, b: Option<char>| a.zip(b).is_some_and(|(a, b)| joins(a, b));
        if is_next(own.text[..old.start].chars().next_back(), new.chars().next()) {
            at.start = first(&|p| p.at.end >= old.start);
        }
        if is_next(new.chars().next_back(), own.text[old.end..].chars().next()) {
            at.end = first(&|p| p.at.start > old.end);
        }
        let spot = |i: usize| {
            let part = at.clone().find(|n| i < all[*n].at.end || n + 1 == at.end);
            part.map_or((0, 0), |n| {
                let p = &all[n].at;
                (n - at.start, if i == p.end { END } else { own.text[p.start..i].chars().count() })
            })
        };
        let edit = Edit { from: spot(old.start), to: spot(old.end), new, hole };
        Self { edits: vec![edit], at }
    }

    /// Añade otro que viene detrás, si toca los mismos trozos.
    fn join(&mut self, next: Self) -> Option<Self> {
        if next.at.start >= self.at.end {
            return Some(next);
        }
        let by = next.at.start - self.at.start;
        self.at.end = self.at.end.max(next.at.end);
        let moved = |(part, letters): Spot| (part + by, letters);
        self.edits.extend(next.edits.into_iter().map(|e| Edit { from: moved(e.from), to: moved(e.to), ..e }));
        None
    }

    /// Los números valen unos por otros: se quita algo, o se numeran de nuevo.
    fn is_loose(&self) -> bool {
        self.edits.iter().all(|e| e.new.is_empty()) || self.edits.iter().any(|e| e.hole.is_some())
    }

    /// Cambia unas cifras de un número por otra cosa.
    fn is_exact(&self, own: &Name) -> bool {
        let cuts = |(part, letters): Spot| {
            ![0, END].contains(&letters) && own.kind(self.at.start + part) == Some(Kind::Number)
        };
        self.edits.iter().any(|e| e.from != e.to && !e.new.is_empty() && (cuts(e.from) || cuts(e.to)))
    }

    /// Ese trozo, contando desde el primero, es como el otro.
    fn is_like(&self, i: usize, a: &str, b: &str, is_number: bool, loose: bool) -> bool {
        if !(loose && is_number) {
            return route::is_same(a, b);
        }
        if !b.starts_with(char::is_numeric) {
            return false;
        }
        // Lo que se le quita, si no es entero.
        let long = a.chars().count();
        let mut is_cut = false;
        let mut is_same = true;
        for e in &self.edits {
            let edge = |(part, letters): Spot| match part.cmp(&i) {
                Ordering::Less => 0,
                Ordering::Equal => letters.min(long),
                Ordering::Greater => long,
            };
            let (from, to) = (edge(e.from), edge(e.to));
            is_cut |= from > 0 && from < long || to > 0 && to < long;
            is_same &= a.chars().skip(from).take(to - from).eq(b.chars().skip(from).take(to - from));
        }
        !is_cut || is_same && b.chars().count() == long
    }

    /// En qué trozo de otro empieza lo que cambia, si lo lleva. Primero se mira en el mismo sitio, contando desde el
    /// lado que toque.
    fn find(&self, own: &Name, other: &Name, loose: bool) -> Option<usize> {
        let (n, m, many) = (own.parts.len(), other.parts.len(), self.at.len());
        let fits = |name: &Name, b: usize| {
            (0..many).all(|i| {
                let a = self.at.start + i;
                self.is_like(i, own.part(a), name.part(b + i), own.kind(a) == Some(Kind::Number), loose)
            })
        };
        let before = |b: &usize| {
            let is_next = own.kind(*b) == other.kind(*b);
            is_next && b + many <= m && (0..*b).all(|i| own.kind(i) == other.kind(i)) && fits(other, *b)
        };
        let tail = n - self.at.end;
        let after = |b: &usize| {
            let is_next = many > 0 || *b > 0 && own.kind(self.at.start - 1) == other.kind(b - 1);
            is_next && (1..=tail).all(|i| own.kind(n - i) == other.kind(m - i)) && fits(other, *b)
        };
        let from_start = Some(self.at.start).filter(before);
        let from_end = || m.checked_sub(tail + many).filter(after);
        let is_last = tail == 0;
        let there = if is_last { from_end().or(from_start) } else { from_start.or_else(from_end) };
        // En otra parte, si no es solo un signo y se sabe cuál es.
        let is_said = self.at.clone().any(|i| !matches!(own.kind(i), Some(Kind::Sign(_))));
        there.or_else(|| {
            let is_only = !loose && is_said && (0..=n - many).filter(|b| fits(own, *b)).count() == 1;
            let mut all = (0..(m + 1).saturating_sub(many)).filter(|b| is_only && fits(other, *b));
            if is_last { all.next_back() } else { all.next() }
        })
    }
}

/// Un nombre con lo que se ha cambiado en él.
#[derive(Clone, Default)]
struct Draft {
    text: String,
    hole: Option<Range<usize>>,
}

impl Draft {
    fn new(text: &str, mut pieces: Vec<Piece>) -> Self {
        pieces.sort_by_key(|p| p.old.start);
        let (mut out, mut at) = (Self::default(), 0);
        for p in pieces {
            out.text += &text[at..p.old.start];
            let start = out.text.len();
            out.hole = out.hole.or(p.hole.map(|h| start + h.start..start + h.end));
            out.text += p.new;
            at = p.old.end;
        }
        out.text += &text[at..];
        out
    }

    /// Con un número, en su sitio o detrás.
    fn with(&self, n: usize) -> String {
        match &self.hole {
            Some(r) => format!("{}{n:0wide$}{}", &self.text[..r.start], &self.text[r.end..], wide = r.len()),
            None => format!("{} ({n})", self.text.trim()),
        }
    }
}

/// Lo que se quita y lo que se pone de verdad, sin lo que se haya vuelto a escribir igual, y dónde va el número.
fn tidy<'a>(old: &str, pieces: Vec<Piece<'a>>) -> Vec<Piece<'a>> {
    let mut all: Vec<_> = pieces
        .into_iter()
        .map(|p| {
            let own = &old[p.old.clone()];
            let head = alike(own.chars(), p.new.chars());
            let tail = alike(own[head..].chars().rev(), p.new[head..].chars().rev());
            Piece { old: p.old.start + head..p.old.end - tail, new: &p.new[head..p.new.len() - tail], hole: None }
        })
        .filter(|p| !p.old.is_empty() || !p.new.is_empty())
        .collect();
    mark(&mut all);
    all
}

/// El número va donde estén los primeros «#» que se hayan escrito.
fn mark(pieces: &mut [Piece]) {
    let run = |new: &str| {
        let start = new.find('#')?;
        Some(start..new[start..].find(|c| c != '#').map_or(new.len(), |i| start + i))
    };
    if let Some(p) = pieces.iter_mut().find(|p| p.new.contains('#')) {
        p.hole = run(p.new);
    }
}

/// Los nombres con lo que ha cambiado en uno de ellos.
fn follow(names: &[&str], at: usize, pieces: Vec<Piece>) -> Vec<Draft> {
    let old = names[at];
    let names: Vec<_> = names.iter().map(|n| Name::new(n)).collect();
    let own = &names[at];
    let others = |c: &Change, loose| {
        let find = |(i, n): (usize, &Name)| if i == at { Some(c.at.start) } else { c.find(own, n, loose) };
        names.iter().enumerate().map(find).collect::<Vec<_>>()
    };
    let is_other = |all: &Vec<Option<usize>>| all.iter().flatten().count() > 1;
    // Lo que se añade delante o detrás es para todos, salvo que lo de detrás cambie una palabra que lleva alguno.
    let is_edge = |p: &Piece| {
        let is_at = |i: usize| p.old == (i..i);
        let is_word = || {
            let c = Change::new(own, p);
            c.at.clone().any(|i| own.kind(i) == Some(Kind::Word)) && is_other(&others(&c, false))
        };
        is_at(0) || is_at(old.len()) && !is_word()
    };
    let (edges, inner): (Vec<_>, Vec<_>) = pieces.into_iter().partition(is_edge);
    let mut changes: Vec<Change> = vec![];
    for piece in &inner {
        let next = Change::new(own, piece);
        let rest = match changes.last_mut() {
            Some(last) => last.join(next),
            None => Some(next),
        };
        changes.extend(rest);
    }
    // Dónde está cada cambio en cada nombre.
    let places: Vec<_> = changes
        .iter()
        .map(|c| {
            let exact = others(c, false);
            if c.is_exact(own) || !c.is_loose() && is_other(&exact) { exact } else { others(c, true) }
        })
        .collect();
    let draft = |(i, name): (usize, &Name)| {
        let end = name.text.len();
        let put = |p: &Piece| if p.old.start == 0 { 0..0 } else { end..end };
        let mut all: Vec<_> = edges.iter().map(|p| Piece { old: put(p), ..p.clone() }).collect();
        let mut used: Vec<Range<usize>> = vec![];
        for (c, places) in changes.iter().zip(&places) {
            let Some(first) = places[i] else { continue };
            let own = name.at(first, (0, 0))..name.at(first + c.at.len(), (0, 0));
            if used.iter().any(|r| own.start < r.end && r.start < own.end) {
                continue;
            }
            used.push(own);
            all.extend(c.edits.iter().map(|e| {
                let old = name.at(first, e.from)..name.at(first, e.to);
                Piece { old, new: e.new, hole: e.hole.clone() }
            }));
        }
        Draft::new(name.text, all)
    };
    names.iter().enumerate().map(draft).collect()
}

/// Cómo se llamaría cada uno. `is_taken` dice si en esa carpeta ya hay otro, que no es ninguno de ellos, con ese nombre.
pub fn names(all: &[One], typed: &Typed, is_taken: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let own = &all[typed.own];
    let mut out: Vec<String> = all.iter().map(|one| one.name.into()).collect();
    if typed.new == own.name {
        return out;
    }
    let olds: Vec<_> = all.iter().map(|one| cut(one.name, one.is_folder)).collect();
    let (mut pieces, ext) = split(own, typed);
    let (old, own_ext) = olds[typed.own];
    let is_whole = pieces.iter().any(|p| p.old == (0..old.len()));
    let drafts = if is_whole {
        mark(&mut pieces);
        vec![Draft::new(old, pieces); all.len()]
    } else {
        let names: Vec<_> = olds.iter().map(|(name, _)| *name).collect();
        follow(&names, typed.own, tidy(old, pieces))
    };
    let exts: Vec<_> = (all.iter().zip(&olds))
        .map(|(one, (_, own))| match ext {
            Ext::Same(more) => format!("{own}{more}"),
            Ext::Other(new) if !one.is_folder && route::is_same(own, own_ext) => new.into(),
            Ext::Other(_) => own.to_string(),
        })
        .collect();
    let full = |i: usize, text: &str| {
        let own = if text == olds[i].0 { text } else { text.trim() };
        route::tidy(&format!("{own}{}", exts[i])).to_string()
    };
    // Los que cambian. Los que se quedarían sin nada siguen como estaban.
    let changes = |i: &usize| {
        let (d, name) = (&drafts[*i], full(*i, &drafts[*i].text));
        let is_empty = d.text.trim().is_empty() || name.is_empty();
        d.hole.is_some() || !is_empty && (is_whole || name != all[*i].name)
    };
    let (new, same): (Vec<_>, Vec<_>) = (0..all.len()).partition(changes);
    let key = |i: usize, name: &str| route::key(&format!("{}{name}", all[i].folder));
    let mut used: HashSet<String> = same.into_iter().map(|i| key(i, all[i].name)).collect();
    // Los que solo se distinguen en la extensión van juntos.
    let (mut groups, mut known): (Vec<Vec<usize>>, HashMap<String, Vec<usize>>) = (vec![], HashMap::new());
    for i in new {
        let own = known.entry(key(i, olds[i].0)).or_default();
        let has = |g: &&usize| groups[**g].iter().any(|n| route::is_same(&exts[*n], &exts[i]));
        match own.iter().find(|g| !has(g)) {
            Some(g) => groups[*g].push(i),
            None => {
                own.push(groups.len());
                groups.push(vec![i]);
            }
        }
    }
    let wanted = |g: &Vec<usize>| key(g[0], drafts[g[0]].text.trim());
    let is_same = |all: &[Vec<usize>]| all.iter().all(|g| wanted(g) == wanted(&all[0]));
    // Con el mismo nombre para todos se numeran todos. Si no, solo los que quedarían iguales, menos el primero.
    let numbers = groups.len() > 1 && (is_whole || is_same(&groups));
    let mut last: HashMap<String, usize> = HashMap::new();
    for g in &groups {
        let d = &drafts[g[0]];
        let is_shared = numbers || d.hole.is_some();
        let n = last.entry(if is_shared { String::new() } else { wanted(g) }).or_default();
        loop {
            *n += 1;
            let text = if is_shared || *n > 1 { d.with(*n) } else { d.text.clone() };
            let names: Vec<_> = g.iter().map(|i| (*i, full(*i, &text))).collect();
            let is_free =
                |(i, name): &(usize, String)| !used.contains(&key(*i, name)) && !is_taken(all[*i].folder, name);
            if names.iter().all(is_free) {
                for (i, name) in names {
                    used.insert(key(i, &name));
                    out[i] = name;
                }
                break;
            }
        }
    }
    out
}

// ------------------------------------------------------------------ en qué orden

/// Lo que hay que hacer para que cada uno pase a llamarse como se dice, sin que ninguno pise a otro. Son rutas: de dónde
/// a dónde, también las de los que no cambian. `is_taken` dice si ya hay algo en una que no es ninguno de ellos.
pub fn steps(mut all: Vec<(String, String)>, is_taken: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let wanted: HashSet<_> = all.iter().map(|(_, to)| route::key(to)).collect();
    all.retain(|(from, to)| from != to);
    // Lo de dentro de una carpeta, antes que ella.
    all.sort_by_key(|(from, _)| Reverse(from.matches('\\').count()));
    let owners: HashMap<_, _> = all.iter().enumerate().map(|(i, (from, _))| (route::key(from), i)).collect();
    let owner = |i: usize| owners.get(&route::key(&all[i].1)).copied();
    let (mut out, mut done) = (vec![], vec![false; all.len()]);
    for first in 0..all.len() {
        // El que tiene el nombre que quiere este, el que tiene el que quiere ese, y así.
        let (mut line, mut next) = (vec![], Some(first));
        while let Some(i) = next.filter(|i| !done[*i]) {
            done[i] = true;
            line.push(i);
            next = owner(i).filter(|n| *n != i);
        }
        let mut turns: Vec<_> = line.iter().rev().map(|i| all[*i].clone()).collect();
        if !line.is_empty() && next == Some(first) {
            // Todos esperan a otro: el primero se aparta mientras tanto.
            let (from, to) = turns.pop().unwrap_or_default();
            let path = |name: &str| route::beside(&from, name);
            let is_used = |name: &str| {
                let key = route::key(&path(name));
                is_taken(&path(name)) || owners.contains_key(&key) || wanted.contains(&key)
            };
            let aside = path(&route::free(route::last(&from), false, is_used));
            turns.insert(0, (from, aside.clone()));
            turns.push((aside, to));
        }
        out.append(&mut turns);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;
    use crate::text::{Eol, Text};
    use crate::writer::Writer;

    /// «sub\a» está en otra carpeta, y «a/» es una.
    fn one(path: &str) -> One<'_> {
        let own = path.trim_end_matches('/');
        let start = own.rfind('\\').map_or(0, |i| i + 1);
        One { name: &own[start..], folder: &own[..start], is_folder: own.len() < path.len() }
    }

    /// Cómo se llamarían al escribir eso en uno de ellos. Lo que cambia va entre llaves: lo de antes y lo de después.
    /// `taken` son los nombres de otros que ya hay.
    fn among(taken: &str, all: &str, typed: &str) -> String {
        let all: Vec<_> = all.split(", ").map(one).collect();
        let (mut old, mut new, mut changes, mut rest) = (String::new(), String::new(), vec![], typed);
        while let Some((same, change)) = rest.split_once('{') {
            let (change, after) = change.split_once('}').unwrap();
            let (from, to) = change.split_once('|').unwrap();
            old += same;
            new += same;
            changes.push((old.len()..old.len() + from.len(), new.len()..new.len() + to.len()));
            old += from;
            new += to;
            rest = after;
        }
        old += rest;
        new += rest;
        let own = all.iter().position(|one| one.name == old).unwrap();
        let is_taken = |folder: &str, name: &str| {
            let path = format!("{folder}{name}");
            taken.split(", ").any(|t| route::is_same(t, &path))
        };
        let names = names(&all, &Typed { own, new: &new, changes: &changes }, is_taken);
        let paths: Vec<_> = all.iter().zip(names).map(|(one, name)| format!("{}{name}", one.folder)).collect();
        paths.join(", ")
    }

    fn named(all: &str, typed: &str) -> String {
        among("", all, typed)
    }

    #[test]
    fn un_nombre_entero_es_para_todos_y_se_numeran() {
        let three = "Viaje (1).jpg, Viaje (2).jpg, Viaje (3).png";
        assert_eq!(named("a.jpg, b.jpg, c.png", "{a|Viaje}.jpg"), three);
        // Da igual en cuál se escriba: se numeran como se ven.
        assert_eq!(named("a.jpg, b.jpg, c.png", "{b|Viaje}.jpg"), three);
        assert_eq!(named("a.jpg, b.jpg, c.png", "{c|Viaje}.png"), three);
        // Una carpeta no tiene extensión.
        assert_eq!(named("uno/, dos.d/, tres.txt", "{uno|x}"), "x (1), x (2), x (3).txt");
        assert_eq!(named("uno.d/, dos.txt", "{uno.d|x}"), "x (1), x (2).txt");
        // Una foto y la misma sin revelar siguen juntas, y si solo están ellas no hace falta número.
        let pairs = named("a.jpg, a.raw, b.raw, b.jpg", "{a|x}.jpg");
        assert_eq!(pairs, "x (1).jpg, x (1).raw, x (2).raw, x (2).jpg");
        assert_eq!(named("a.jpg, A.raw", "{a|x}.jpg"), "x.jpg, x.raw");
        assert_eq!(named(r"b\1.txt, c\1.txt", "{1|x}.txt"), r"b\x (1).txt, c\x (2).txt");
        // Aunque empiece igual que el de antes: se ha escrito entero.
        assert_eq!(named("a 1, a 2", "{a 1|a 1 b}"), "a 1 b (1), a 1 b (2)");
        // Con el mismo que tenía no se cambia ninguno.
        assert_eq!(named("a.jpg, b.jpg", "{a|a}.jpg"), "a.jpg, b.jpg");
        // Las que ahora tienen la misma extensión ya no pueden ir juntas.
        assert_eq!(named("a.txt, a.raw, a.md", "{a|x}.{txt|md}"), "x (1).md, x (1).raw, x (2).md");
    }

    #[test]
    fn el_numero_va_donde_se_diga() {
        assert_eq!(named("a.jpg, b.jpg", "{a|Viaje # de mayo}.jpg"), "Viaje 1 de mayo.jpg, Viaje 2 de mayo.jpg");
        assert_eq!(named("a.jpg, b.jpg", "{a|##}.jpg"), "01.jpg, 02.jpg");
        let many: Vec<_> = (0..12).map(|n| format!("a{n}.jpg")).collect();
        let last = |typed: &str| named(&many.join(", "), typed).rsplit_once(", ").unwrap().1.to_string();
        assert_eq!([last("{a0|#}.jpg"), last("{a0|f_###}.jpg")], ["12.jpg", "f_012.jpg"]);
        // Solo los primeros.
        assert_eq!(named("a, b", "{a|# de #}"), "1 de #, 2 de #");
        // Las que van juntas llevan el mismo.
        assert_eq!(named("a.jpg, a.raw, b.jpg", "{a|x #}.jpg"), "x 1.jpg, x 1.raw, x 2.jpg");
        assert_eq!(named("a.jpg, a.raw", "{a|x #}.jpg"), "x 1.jpg, x 1.raw");
        // El que ya estaba en el nombre no lo es.
        assert_eq!(named("C# uno, C# dos", "C# {uno|tres}"), "C# tres, C# dos");
        // Se puede añadir a los nombres que tienen.
        assert_eq!(named("uno.txt, dos.txt", "{|# - }uno.txt"), "1 - uno.txt, 2 - dos.txt");
        assert_eq!(named("uno.txt, dos.txt", "uno{| ##}.txt"), "uno 01.txt, dos 02.txt");
        // Si era lo último, también en los demás.
        assert_eq!(named("foto 1, mar 5 a 2", "foto {1|##}"), "foto 01, mar 5 a 02");
    }

    #[test]
    fn ninguno_se_llama_como_otro() {
        let pairs = "a.jpg, a.raw, b.jpg, b.raw";
        assert_eq!(among("X (2).RAW", pairs, "{a|x}.jpg"), "x (1).jpg, x (1).raw, x (3).jpg, x (3).raw");
        assert_eq!(among("v 1", "a, b", "{a|v #}"), "v 2, v 3");
        // Al quitarles algo pueden quedar iguales, entre ellos o que otro.
        assert_eq!(among("Intro.mp3", "01 - Intro.mp3, 02 - Tema.mp3", "{01 - |}Intro.mp3"), "Intro (2).mp3, Tema.mp3");
        assert_eq!(named("01 - Intro, 02 - Tema, 03 - INTRO", "{01 - |}Intro"), "Intro, Tema, INTRO (2)");
        assert_eq!(named("1 - a, 2 - b, 3 - a, 4 - b, 5 - a", "{1 - |}a"), "a, b, a (2), b (2), a (3)");
        // Si quedan iguales todos, es como ponerles el mismo.
        assert_eq!(named("IMG_1, IMG_2, IMG_3", "IMG_{1|playa}"), "IMG_playa (1), IMG_playa (2), IMG_playa (3)");
        // Los que tenían quedan libres, salvo el del que no cambia.
        assert_eq!(named("x (2), x (1)", "{x (2)|x}"), "x (1), x (2)");
        assert_eq!(named("IMG_1, IMG_2, Viaje_2", "{IMG|Viaje}_1"), "Viaje_1, Viaje_2 (2), Viaje_2");
        // En otra carpeta no estorba.
        assert_eq!(among("x", r"b\x 1, c\x 2", "x{ 1|}"), r"b\x, c\x");
    }

    #[test]
    fn lo_que_cambia_en_uno_cambia_en_los_que_lo_tienen() {
        let all = "IMG_0001.jpg, img_0002.JPG, VID_0003.mp4";
        assert_eq!(named(all, "{IMG|Viaje}_0001.jpg"), "Viaje_0001.jpg, Viaje_0002.JPG, VID_0003.mp4");
        assert_eq!(named("IMG_1, IMG_2, 3", "{IMG_|}1"), "1, 2, 3");
        // Palabras enteras, y en el sitio en el que las lleve cada uno.
        assert_eq!(named("casa 1, Casamiento 2, mi CASA 3", "{casa|piso} 1"), "piso 1, Casamiento 2, mi piso 3");
        assert_eq!(named("miFoto1, tuFoto2, foto3", "mi{Foto|Imagen}1"), "miImagen1, tuImagen2, Imagen3");
        assert_eq!(named("playa1, playa2, monte3, playas4", "playa{|s}1"), "playas1, playas2, monte3, playas4");
        assert_eq!(named("canción a, CANCIÓN b, cancion c", "canci{ó|o}n a"), "cancion a, CANCIoN b, cancion c");
        let all = "Informe 2023-01, Informe 2023-02, Informe 2022-12, 2023";
        let next = "Informe 2024-01, Informe 2024-02, Informe 2022-12, 2024";
        assert_eq!(named(all, "Informe 202{3|4}-01"), next);
        assert_eq!(named(all, "Informe {2023|2024}-01"), next);
        // Si está dos veces, la misma de las dos.
        assert_eq!(named("a - a 1, a - a 2, a - b 3, b - a 4", "a - {a|x} 1"), "a - x 1, a - x 2, a - b 3, b - x 4");
        assert_eq!(named("a - a 1, a - a 2, a - b 3", "{a|x} - a 1"), "x - a 1, x - a 2, x - b 3");
        assert_eq!(named("Juan Pérez acta, mi Juan Pérez", "{Juan Pérez|Ana} acta"), "Ana acta, mi Ana");
        // Varios cambios, cada uno en los que lo tengan.
        assert_eq!(named("IMG_1 a, IMG_2 b, VID_3 a", "{IMG|Foto}_1 {a|x}"), "Foto_1 x, Foto_2 b, VID_3 x");
        assert_eq!(named("IMG_1, IMG-2, VID_3", "{I|X}MG{_| }1"), "XMG 1, XMG-2, VID 3");
        assert_eq!(named("a 1, 1a", "{a|x} {1|y}"), "x y, yx");
        // Los que tocan el mismo trozo van juntos.
        assert_eq!(named("IMG_1, IMG-2", "{I|X}M{G_|a}1"), "XMa1, IMG-2");
        // Si en otro serían lo mismo, el primero.
        assert_eq!(named("a b a, a", "{a|x} b {a|y}"), "x b y, x");
        // Un signo no se busca por todas partes.
        assert_eq!(named("a_1, b_2, c 3_4, d", "a{_| }1"), "a 1, b 2, c 3 4, d");
        assert_eq!(named("a_1, b.c_2 d", "a{_| }1"), "a 1, b.c_2 d");
        // Si ninguno lo tiene, solo cambia ese.
        assert_eq!(named("Ana - enero, Luis - febrero", "Ana - {enero|lunes}"), "Ana - lunes, Luis - febrero");
    }

    #[test]
    fn lo_que_se_añade_delante_o_detras_es_para_todos() {
        let all = "enero.txt, febrero.txt, 3.txt";
        assert_eq!(named(all, "{|Viaje }enero.txt"), "Viaje enero.txt, Viaje febrero.txt, Viaje 3.txt");
        assert_eq!(named(all, "{|x}enero.txt"), "xenero.txt, xfebrero.txt, x3.txt");
        assert_eq!(named(all, "enero{| 2024}.txt"), "enero 2024.txt, febrero 2024.txt, 3 2024.txt");
        assert_eq!(named(all, "enero{|s}.txt"), "eneros.txt, febreros.txt, 3s.txt");
        assert_eq!(named("a1, b2", "a1{|0}"), "a10, b20");
        // Si lo que cambia es una palabra que llevan otros, la palabra.
        assert_eq!(named("foto, foto (2), Mi foto, monte", "foto{|s}"), "fotos, fotos (2), Mi fotos, monte");
        assert_eq!(named("foto, mi foto 2, monte", "foto{|s}"), "fotos, mi fotos 2, monte");
        // Las dos cosas a la vez.
        assert_eq!(named("a 1, b 2", "{|x }a 1{| y}"), "x a 1 y, x b 2 y");
    }

    #[test]
    fn un_numero_vale_por_otro() {
        let songs = "01 - Intro.mp3, 02 - Tema nuevo.mp3, 01 - Otra.mp3, Suelta.mp3";
        assert_eq!(named(songs, "{01 - |}Intro.mp3"), "Intro.mp3, Tema nuevo.mp3, Otra.mp3, Suelta.mp3");
        assert_eq!(named("Tema (1), Otro más (23), Suelto", "Tema{ (1)|}"), "Tema, Otro más, Suelto");
        assert_eq!(named("IMG_0001, DSC_2, x", "IMG_{0001|#}"), "IMG_1, DSC_2, x");
        assert_eq!(named("IMG_7, IMG_8, DSC_7", "IMG_{7|#}"), "IMG_1, IMG_2, DSC_3");
        // Al poner otra cosa, primero los que tengan el mismo.
        assert_eq!(named("Acta 23 a, Acta 23 b, Acta 22 c", "Acta {23|x} a"), "Acta x a, Acta x b, Acta 22 c");
        assert_eq!(named("Acta 23 a, Acta 21 b, Acta 22 c", "Acta {23|x} a"), "Acta x a, Acta x b, Acta x c");
        // Las palabras no: tienen que ser las mismas.
        assert_eq!(named("Ana 1 a, Ana 2 b, Luis 3 c", "{Ana 1|x} a"), "x a, x b, Luis 3 c");
        // Dentro de un número, en los que tengan tantas cifras.
        let dates = "IMG20240101, IMG20231231, IMG5, 20240102";
        let split = "IMG2024-01-01, IMG2023-12-31, IMG5, 2024-01-02";
        assert_eq!(named(dates, "IMG2024{|-}01{|-}01"), split);
        // Y para quitar algo, si es lo mismo.
        assert_eq!(named("20240101, 20240102, 20231231", "{2024|}0101"), "0101, 0102, 20231231");
        assert_eq!(named("0001, 0002, 0010", "{000|}1"), "1, 2, 0010");
        assert_eq!(named("a 2013, b 2023", "a 201{3|4}"), "a 2014, b 2023");
        assert_eq!(named("a 2024, b 2023", "a 20{24|}"), "a 20, b 2023");
        assert_eq!(named("a 20, b 31", "a 2{0|}"), "a 2, b 31");
        assert_eq!(named("a 20, b 31", "a {2|}0"), "a 0, b 31");
        assert_eq!(named("a 2023, b 2013", "a {20|}2{3|4}"), "a 24, b 2013");
        // Con lo de al lado, cualquiera.
        assert_eq!(named("a 23 b, a 45 c", "{a 23 |}b"), "b, c");
        assert_eq!(named("a 1 x, b 23 x", "a 1{ x|2#}"), "a 121, b 2322");
        assert_eq!(named("a x 1, b x 23", "a {x |#2}1"), "a 121, b 2223");
        // Se quita un trozo y se pone otra cosa: en los que tengan los dos, y al numerar en todos.
        let all = "Acta 23 a, Acta 23 a b, Acta 25 a c";
        assert_eq!(named(all, "Acta {2|}3{ a|4 b}"), "Acta 34 b, Acta 34 b b, Acta 25 a c");
        assert_eq!(named(all, "Acta {2|}3{ a|4#}"), "Acta 341, Acta 342 b, Acta 543 c");
    }

    #[test]
    fn lo_que_se_añade_en_medio_va_al_mismo_sitio() {
        let all = "enero 2024, febrero 2024, 2023, 5 mayo";
        assert_eq!(named(all, "enero{| de} 2024"), "enero de 2024, febrero de 2024, 2023, 5 mayo");
        assert_eq!(named(all, "enero {|de }2024"), "enero de 2024, febrero de 2024, 2023, 5 mayo");
        assert_eq!(named("IMG_1, DSC_22, a b_3, c-4", "IMG_{|x}1"), "IMG_x1, DSC_x22, a b_x3, c-4");
        // Contando desde el principio o desde el final, con lo mismo al lado.
        assert_eq!(named("a 1, b 2 c", "a{| x} 1"), "a x 1, b x 2 c");
        assert_eq!(named("mi foto 1, foto 2", "mi foto{| de} 1"), "mi foto de 1, foto de 2");
        assert_eq!(named("a 1, b c", "a {|x }1"), "a x 1, b c");
        // Si se junta con una palabra, los que la tengan.
        assert_eq!(
            named("Mi foto 1, Mi casa 2, Mi foto 3", "Mi {|super}foto 1"),
            "Mi superfoto 1, Mi casa 2, Mi superfoto 3"
        );
    }

    #[test]
    fn la_extension_de_cada_uno() {
        assert_eq!(named("a.txt, b.TXT, c.jpg", "a.{txt|md}"), "a.md, b.md, c.jpg");
        assert_eq!(named("a.txt, b.TXT, c.jpg", "a{.txt|.md}"), "a.md, b.md, c.jpg");
        assert_eq!(named("a.JPG, b.jpg, c.png", "a.{JPG|jpg}"), "a.jpg, b.jpg, c.png");
        assert_eq!(named("a.jpg, b.jpg", "a.jp{|e}g"), "a.jpeg, b.jpeg");
        // Quitarla, si es lo que se quita, o añadir otra.
        assert_eq!(named("a.txt, b.txt, c.jpg", "a{.txt|}"), "a, b, c.jpg");
        assert_eq!(named("notas.txt.bak, b.jpg.BAK, c.jpg", "notas.txt{.bak|}"), "notas.txt, b.jpg, c.jpg");
        assert_eq!(named("a.txt, b.txt, c.jpg", "a.txt{|.bak}"), "a.txt.bak, b.txt.bak, c.jpg.bak");
        assert_eq!(named("LEEME, LICENCIA, notas.md", "LEEME{|.txt}"), "LEEME.txt, LICENCIA.txt, notas.md");
        assert_eq!(named("a.doc, b.jpg, c.doc", "a.doc{|x}"), "a.docx, b.jpg, c.docx");
        assert_eq!(named("a.txt, b.jpg", "a.txt{| (copia)}"), "a.txt (copia), b.jpg (copia)");
        // También si se quita algo más con ella, o si lo que se quita es lo de en medio.
        assert_eq!(named("a.tar.gz, b.tar.GZ, c.gz", "a{.tar.gz|}"), "a, b, c");
        assert_eq!(named("a.tar.gz, b.tar.GZ, c.gz", "a.{tar.|}gz"), "a.gz, b.GZ, c.gz");
        assert_eq!(named("a.txt, b.jpg", "a{.|-}txt"), "a-txt, b-txt.jpg");
        // Al escribirlo todo otra vez sin ella, cada uno la suya.
        assert_eq!(named("a.txt, b.jpg", "{a.txt|x}"), "x (1).txt, x (2).jpg");
        assert_eq!(named("a.txt, b.jpg, c.txt", "{a.txt|x.md}"), "x (1).md, x (2).jpg, x (3).md");
        assert_eq!(named("a 1.jpg, a 2.jpg", "a{ 1.jpg| b}"), "a b (1).jpg, a b (2).jpg");
        // El nombre y ella a la vez.
        assert_eq!(named("a.txt, b.txt, c.jpg", "a{.txt| v2.md}"), "a v2.md, b v2.md, c v2.jpg");
        assert_eq!(named("a 1.txt, a 2.txt, a 3.jpg", "{a|x} 1.{txt|md}"), "x 1.md, x 2.md, x 3.jpg");
        // Lo que va detrás de un punto en una carpeta es de su nombre.
        assert_eq!(named("v1.2/, v1.3/, b.2", "v1{.2|}"), "v1 (1), v1 (2), b.2");
        // Y en un archivo, si no lo era y ahora lo parece.
        assert_eq!(named("v.1 x, w x", "v.1{ x|y}"), "v.1y, wy");
        // Solo cambia ella: los demás que se llaman igual siguen igual.
        assert_eq!(among("a.md", "a.txt, a.jpg", "a.{txt|md}"), "a (2).md, a.jpg");
    }

    #[test]
    fn un_nombre_no_empieza_ni_acaba_en_espacio() {
        assert_eq!(named("a.txt, b.txt", "a{| }.txt"), "a.txt, b.txt");
        assert_eq!(named("a.txt, b.txt", "{a| x }.txt"), "x (1).txt, x (2).txt");
        assert_eq!(named("Ana - a, Ana - b", "Ana{ - a|}"), "Ana, Ana - b");
        assert_eq!(named("Ana 1, Ana 2", "{Ana|} 1"), "1, 2");
        // Y si no queda nada se queda como estaba.
        assert_eq!(named("a.txt, b.txt", "{a|}.txt"), "a.txt, b.txt");
        assert_eq!(named("a.txt, b.txt", "{a| }.txt"), "a.txt, b.txt");
        assert_eq!(named("1a, 2, 3c", "{1|}a"), "a, 2, c");
        assert_eq!(named("1 a, 2 , 3 c", "{1 |}a"), "a, 2 , c");
        // Si en él no cambia nada, se queda como estaba.
        assert_eq!(named("a .txt, b.txt", "a .{txt|md}"), "a .md, b.md");
    }

    /// Un nombre cualquiera, con su extensión o sin ella.
    fn any(dice: &mut Dice) -> String {
        let parts = ["a", "B", "ñu", "foto", "Mi", "1", "23", "007", " ", " - ", "_", ".", "(", ")", "e\u{301}", "€"];
        let exts = ["", "", ".jpg", ".JPG", ".tar.gz", ". x"];
        loop {
            let own: String = (0..=dice.below(4)).map(|_| parts[dice.below(parts.len())]).collect();
            let name = format!("{own}{}", exts[dice.below(exts.len())]);
            if !route::tidy(&name).is_empty() {
                return route::tidy(&name).into();
            }
        }
    }

    /// Lo que cambia es lo que de verdad se ha escrito, con el teclado o de otra manera.
    #[test]
    fn lo_que_se_escriba_al_azar() {
        for seed in 1..3000 {
            let mut dice = Dice::new(seed);
            let folders = ["", r"b\", r"b\c\"];
            let mut there: HashMap<String, (String, &str, bool)> = HashMap::new();
            for _ in 0..1 + dice.below(8) {
                let (name, folder) = (any(&mut dice), folders[dice.below(3)]);
                there.insert(route::key(&format!("{folder}{name}")), (name, folder, dice.below(4) == 0));
            }
            let mut own: Vec<_> = there.into_values().collect();
            own.sort();
            // Unos cuantos no son de los elegidos.
            let others = own.split_off(1 + dice.below(own.len()));
            let taken: HashSet<_> =
                others.iter().map(|(name, folder, _)| route::key(&format!("{folder}{name}"))).collect();
            let is_taken = |folder: &str, name: &str| taken.contains(&route::key(&format!("{folder}{name}")));
            let all: Vec<_> = own.iter().map(|(name, folder, is)| One { name, folder, is_folder: *is }).collect();
            let at = dice.below(all.len());
            let old = all[at].name;
            let mut w = Writer::new(Text::new(old.into()), Eol::Lf);
            for _ in 0..1 + dice.below(3) {
                let long = w.text().len();
                let (a, b) = (dice.below(long + 1), dice.below(long + 1));
                w.pick(if dice.below(3) == 0 { 0..route::stem(old).min(long) } else { a.min(b)..a.max(b) });
                match dice.below(6) {
                    0 => w.erase(w.picked()),
                    1 => w.write(["#", "##", " # "][dice.below(3)]),
                    _ => w.write(&any(&mut dice)),
                }
            }
            let (new, changes) = (w.text().read(0..w.text().len()), w.changes());
            let typed = Typed { own: at, new: &new, changes: &changes };
            let out = names(&all, &typed, is_taken);
            let what = || {
                format!(
                    "{seed}: {:?} {changes:?} de «{old}» a «{new}»: {out:?}",
                    all.iter().map(|o| o.name).collect::<Vec<_>>()
                )
            };
            // Ninguno se llama como otro, y todos son nombres que valen.
            let mut keys = HashSet::new();
            for (one, name) in all.iter().zip(&out) {
                let key = route::key(&format!("{}{name}", one.folder));
                assert!(!taken.contains(&key) && keys.insert(key), "{}", what());
                assert!(name == one.name || route::wrong(name).is_none() && route::tidy(name) == name, "{}", what());
            }
            // Si solo está él, es lo que se ha escrito, aunque sin su extensión la conserve.
            let alone = names(&[all[at]], &Typed { own: 0, ..typed }, |_, _| false).remove(0);
            let bare = |name: &str| route::tidy(name).replace(' ', "");
            let said = |name: &str| bare(name) == bare(&alone);
            let ext = cut(old, all[at].is_folder).1;
            let left = route::tidy(cut(&new, all[at].is_folder).0);
            let is_empty = left.is_empty() || !ext.is_empty() && left.starts_with('.');
            let is_said = new.contains('#') || said(&new) || said(&format!("{}{ext}", route::tidy(&new)));
            assert!(is_said || alone == old && is_empty, "{alone}: {}", what());
        }
    }

    /// En qué orden se hacen esos cambios.
    fn ordered(all: &str) -> String {
        let pairs = all.split(", ").map(|p| p.split_once('>').unwrap());
        let steps = steps(pairs.map(|(a, b)| (a.into(), b.into())).collect(), |path| path == "a (2)");
        steps.iter().map(|(from, to)| format!("{from}>{to}")).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn ninguno_pisa_a_otro() {
        assert_eq!(ordered("a>b, c>d"), "a>b, c>d");
        // El que deja libre un nombre va antes que el que lo quiere.
        assert_eq!(ordered("a>b, b>c, c>d"), "c>d, b>c, a>b");
        assert_eq!(ordered("b>c, x>y, a>B, c>d"), "c>d, b>c, x>y, a>B");
        // Si todos esperan a otro, uno se aparta a un nombre que nadie tenga ni vaya a tener.
        assert_eq!(ordered("a>b, b>a"), "a>a (3), b>a, a (3)>b");
        assert_eq!(ordered("a>b, b>c, c>a, x>a (3)"), "a>a (4), c>a, b>c, a (4)>b, x>a (3)");
        assert_eq!(ordered("a>b, b>a, a (3)>a (3)"), "a>a (4), b>a, a (4)>b");
        assert_eq!(ordered("a.x>b, b>a.x"), "a.x>a (2).x, b>a.x, a (2).x>b");
        // Al cambiar solo las mayúsculas no hay otro. Y lo que no cambia no se pide.
        assert_eq!(ordered("a>A, b>b, c>d"), "a>A, c>d");
        // Lo de dentro de una carpeta, antes que ella.
        let deep = ordered(r"d>e, d\a>d\b, d\c\x>d\c\y, d\c>d\a, z>w");
        assert_eq!(deep, r"d\c\x>d\c\y, d\a>d\b, d\c>d\a, d>e, z>w");
    }

    /// Como lo haría Windows, que no deja poner uno encima de otro.
    #[test]
    fn ninguno_pisa_a_otro_al_azar() {
        for seed in 1..400 {
            let mut dice = Dice::new(seed);
            let folder = |n: usize| ["", r"uno\", r"uno\dos\"][n];
            let mut there: HashMap<String, usize> = HashMap::new();
            for _ in 0..14 {
                let path = format!("{}{}", folder(dice.below(3)), ["a", "B", "c", "d (2)", "e", "f"][dice.below(6)]);
                let n = there.len();
                there.entry(route::key(&path)).or_insert(n);
            }
            let names: Vec<String> = there.keys().cloned().collect();
            // Unos cambian, y a los nombres que dejan o que nadie tiene.
            let (moved, still): (Vec<_>, Vec<_>) = names.into_iter().partition(|_| dice.below(4) > 0);
            let mut taken: HashSet<String> = still.iter().cloned().collect();
            let mut pairs = vec![];
            for from in moved {
                let name = ["a", "b", "C", "d (2)", "D (3)", "e", "f", "g", "h", "i", "j", "k"];
                let mut to = || route::beside(&from, name[dice.below(name.len())]);
                let to = std::iter::repeat_with(&mut to).find(|to| !taken.contains(&route::key(to))).unwrap();
                taken.insert(route::key(&to));
                pairs.push((from, to));
            }
            let all: Vec<_> = pairs.iter().map(|(from, to)| (there[from], route::key(to))).collect();
            for (from, to) in steps(pairs.clone(), |path| still.contains(&route::key(path))) {
                let (from, to) = (route::key(&from), route::key(&to));
                let own = there.remove(&from).unwrap_or_else(|| panic!("{seed}: {from} no está: {pairs:?}"));
                assert!(there.insert(to.clone(), own).is_none(), "{seed}: {to} ya estaba: {pairs:?}");
            }
            for (own, to) in all {
                assert_eq!(there.get(&to), Some(&own), "{seed}: {to}: {pairs:?}");
            }
        }
    }
}
