//! Lo elegido en una lista, con el ratón, con el recuadro, con el teclado y escribiendo, como en el
//! Explorador de Windows. Aquí cada cosa es su puesto en la lista.

use crate::search::fold;
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    on: Vec<bool>,
    many: usize,
    focus: Option<usize>,
    /// Desde cuál se elige con Mayús.
    anchor: usize,
}

/// Lo que se escribe para ir a uno por su nombre.
#[derive(Default)]
pub struct Letters {
    text: String,
    last: f64,
}

/// Lo que se espera a la siguiente letra, en segundos.
const WAIT: f64 = 1.0;

impl Pick {
    pub fn new(len: usize) -> Self {
        Self { on: vec![false; len], ..Self::default() }
    }

    pub fn has(&self, i: usize) -> bool {
        self.on.get(i) == Some(&true)
    }

    pub fn many(&self) -> usize {
        self.many
    }

    pub fn all(&self) -> impl Iterator<Item = usize> + Clone {
        (0..self.on.len()).filter(|i| self.on[*i])
    }

    /// Al que se ha ido el último: desde él se mueven las flechas.
    pub fn focus(&self) -> Option<usize> {
        self.focus
    }

    fn set(&mut self, i: usize, on: bool) {
        if let Some(was) = self.on.get_mut(i).filter(|was| **was != on) {
            *was = on;
            self.many = if on { self.many + 1 } else { self.many - 1 };
        }
    }

    /// Se va a uno: con un clic o con el teclado. Con Mayús se eligen todos hasta él, y con Ctrl se conserva
    /// lo que hubiera.
    pub fn go(&mut self, to: usize, ctrl: bool, shift: bool) {
        if !ctrl {
            self.none();
        }
        if !shift {
            self.anchor = to;
        }
        (self.anchor.min(to)..=self.anchor.max(to)).for_each(|i| self.set(i, true));
        self.look(to);
    }

    /// Con Ctrl, un clic elige uno o lo deja de elegir.
    pub fn turn(&mut self, at: usize) {
        self.set(at, !self.has(at));
        self.anchor = at;
        self.look(at);
    }

    /// Uno más, y se cuenta desde él.
    pub fn add(&mut self, at: usize) {
        self.set(at, true);
        self.anchor = at;
    }

    /// Con Ctrl y las flechas se va a otro sin cambiar lo elegido.
    pub fn look(&mut self, at: usize) {
        if at < self.on.len() {
            self.focus = Some(at);
        }
    }

    pub fn none(&mut self) {
        self.on.fill(false);
        self.many = 0;
    }

    pub fn every(&mut self) {
        self.on.fill(true);
        self.many = self.on.len();
    }

    /// Los que no lo están, y al revés.
    pub fn invert(&mut self) {
        self.on.iter_mut().for_each(|on| *on = !*on);
        self.many = self.on.len() - self.many;
    }

    /// Los que toca el recuadro, partiendo de cómo estaba todo al empezarlo. Con Ctrl les da la vuelta.
    pub fn sweep(&mut self, start: &Pick, touched: &[Range<usize>], ctrl: bool) {
        self.clone_from(start);
        for i in touched.iter().cloned().flatten() {
            self.set(i, !(ctrl && start.has(i)));
            (self.focus, self.anchor) = (Some(i), i);
        }
    }

    /// La lista es otra: `to` dice dónde está ahora cada uno, si sigue. El borde se queda en el que ocupa su
    /// lugar.
    pub fn follow(&self, len: usize, to: impl Fn(usize) -> Option<usize>) -> Pick {
        let near = |at: usize| (at..self.on.len()).chain((0..at).rev()).find_map(&to);
        let (focus, anchor) = (self.focus.and_then(near), near(self.anchor).unwrap_or_default());
        let mut new = Pick { focus, anchor, ..Pick::new(len) };
        self.all().filter_map(&to).for_each(|i| new.set(i, true));
        new
    }
}

impl Letters {
    /// Se está escribiendo un nombre: el espacio es parte de él.
    pub fn going(&self, now: f64) -> bool {
        !self.text.is_empty() && now - self.last < WAIT
    }

    /// Una letra más: a cuál se va, de los que empiezan por lo escrito.
    pub fn typed<'a>(
        &mut self,
        letter: &str,
        now: f64,
        from: Option<usize>,
        len: usize,
        name: impl Fn(usize) -> &'a str,
    ) -> Option<usize> {
        if !self.going(now) {
            self.text.clear();
        }
        self.text.push_str(&fold(letter));
        self.last = now;
        // Con una sola, o con la misma repetida, se va pasando por los que empiezan por ella.
        let first = self.text.chars().next()?;
        let one = self.text.chars().all(|c| c == first);
        let want = if one { &self.text[..first.len_utf8()] } else { &self.text };
        let start = from.map_or(0, |from| from + usize::from(one));
        (0..len).map(|n| (start + n) % len).find(|i| fold(name(*i)).starts_with(want))
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // Un tramo solo, no los números que tiene.
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn all(p: &Pick) -> Vec<usize> {
        let all: Vec<usize> = p.all().collect();
        assert_eq!(all, (0..p.on.len()).filter(|i| p.has(*i)).collect::<Vec<_>>());
        assert_eq!(all.len(), p.many());
        all
    }

    #[test]
    fn con_clics() {
        let mut p = Pick::new(9);
        assert_eq!((all(&p), p.focus(), p.has(100)), (vec![], None, false));
        p.go(4, false, false);
        assert_eq!((all(&p), p.focus()), (vec![4], Some(4)));
        // Ctrl los elige de uno en uno, y Mayús, hasta ahí.
        p.turn(6);
        p.turn(1);
        assert_eq!((all(&p), p.focus()), (vec![1, 4, 6], Some(1)));
        p.turn(4);
        assert_eq!((all(&p), p.focus()), (vec![1, 6], Some(4)));
        p.go(2, false, true);
        assert_eq!((all(&p), p.focus()), (vec![2, 3, 4], Some(2)));
        // Se sigue contando desde el mismo.
        p.go(6, false, true);
        assert_eq!((all(&p), p.focus()), (vec![4, 5, 6], Some(6)));
        p.turn(8);
        p.go(7, true, true);
        assert_eq!((all(&p), p.focus()), (vec![4, 5, 6, 7, 8], Some(7)));
        p.go(0, false, false);
        assert_eq!((all(&p), p.focus()), (vec![0], Some(0)));
        // Añadir uno no quita los demás ni mueve el borde.
        p.add(4);
        p.add(4);
        assert_eq!((all(&p), p.focus()), (vec![0, 4], Some(0)));
        p.go(6, false, true);
        assert_eq!(all(&p), [4, 5, 6]);
        p.go(0, false, false);
        // En el hueco no hay ninguno, y las flechas siguen desde donde estaban.
        p.none();
        assert_eq!((all(&p), p.focus()), (vec![], Some(0)));
        // Con Mayús sin haber elegido ninguno, desde el primero.
        let mut p = Pick::new(5);
        p.go(2, false, true);
        assert_eq!(all(&p), [0, 1, 2]);
    }

    #[test]
    fn con_el_teclado() {
        let mut p = Pick::new(6);
        p.go(1, false, false);
        p.look(3);
        assert_eq!((all(&p), p.focus()), (vec![1], Some(3)));
        p.turn(3);
        assert_eq!(all(&p), [1, 3]);
        p.look(5);
        p.go(5, true, false);
        assert_eq!((all(&p), p.focus()), (vec![1, 3, 5], Some(5)), "con Ctrl y espacio se suma");
        p.invert();
        assert_eq!((all(&p), p.focus()), (vec![0, 2, 4], Some(5)));
        p.every();
        assert_eq!((all(&p), p.focus()), (vec![0, 1, 2, 3, 4, 5], Some(5)));
        // Después de elegirlos todos, con Mayús se cuenta desde donde se estaba.
        p.go(4, false, true);
        assert_eq!(all(&p), [4, 5]);
        // En una lista vacía no hay a dónde ir.
        let mut p = Pick::new(0);
        p.go(0, false, false);
        p.go(3, false, true);
        p.turn(0);
        p.look(0);
        p.every();
        p.invert();
        assert_eq!((all(&p), p.focus()), (vec![], None));
    }

    #[test]
    fn con_el_recuadro() {
        let mut start = Pick::new(10);
        [2, 5].iter().for_each(|i| start.turn(*i));
        let mut p = start.clone();
        p.sweep(&start, &[4..7, 8..9], true);
        assert_eq!(all(&p), [2, 4, 6, 8]);
        // Al encogerlo, lo que ya no toca vuelve a estar como estaba.
        p.sweep(&start, &[4..5], true);
        assert_eq!(all(&p), [2, 4, 5]);
        p.sweep(&start, &[4..5], false);
        assert_eq!(all(&p), [2, 4, 5]);
        p.sweep(&start, &[5..6], false);
        assert_eq!(all(&p), [2, 5]);
        p.sweep(&start, &[], false);
        assert_eq!(all(&p), [2, 5]);
        // Lo último que se toca es desde donde siguen las flechas.
        p.sweep(&start, &[7..9], false);
        assert_eq!(p.focus(), Some(8));
    }

    #[test]
    fn si_la_lista_cambia() {
        let mut p = Pick::new(6);
        [1, 2, 4].iter().for_each(|i| p.turn(*i));
        // Al revés.
        let q = p.follow(6, |i| Some(5 - i));
        assert_eq!((all(&q), q.focus()), (vec![1, 3, 4], Some(1)));
        // Se han borrado los elegidos: el borde queda en el que ocupa su lugar.
        let left = [0, 3, 5];
        let to = |i: usize| left.iter().position(|l| *l == i);
        let q = p.follow(3, to);
        assert_eq!((all(&q), q.focus()), (vec![], Some(2)));
        p.go(5, false, false);
        let q = p.follow(2, |i| (i < 2).then_some(i));
        assert_eq!((all(&q), q.focus()), (vec![], Some(1)), "era el último: el que queda más cerca");
        let q = p.follow(0, |_| None);
        assert_eq!((all(&q), q.focus()), (vec![], None));
        let mut q = Pick::new(3).follow(4, Some);
        assert_eq!((all(&q), q.focus()), (vec![], None));
        // Con Mayús se sigue contando desde el mismo.
        p.go(2, false, false);
        q = p.follow(6, |i| Some(5 - i));
        q.go(5, false, true);
        assert_eq!(all(&q), [3, 4, 5]);
    }

    #[test]
    fn escribiendo_su_nombre() {
        let names = ["Álbum", "amigos", "Árbol", "banco", "nota 1", "nota 2", "Ñu"];
        let mut l = Letters::default();
        let go = |l: &mut Letters, letter: &str, now: f64, from: Option<usize>| {
            l.typed(letter, now, from, names.len(), |i| names[i])
        };
        // La misma letra va pasando por los que empiezan por ella, sin mirar tildes.
        assert_eq!(go(&mut l, "a", 0.0, None), Some(0));
        assert_eq!(go(&mut l, "a", 0.3, Some(0)), Some(1));
        assert_eq!(go(&mut l, "A", 0.6, Some(1)), Some(2));
        assert_eq!(go(&mut l, "a", 0.9, Some(2)), Some(0));
        // Pasado un momento se empieza otra palabra.
        assert!(l.going(1.0) && !l.going(5.0));
        assert_eq!(go(&mut l, "n", 5.0, Some(0)), Some(4));
        assert_eq!(go(&mut l, "o", 5.2, Some(4)), Some(4), "sigue valiendo el mismo");
        assert_eq!(go(&mut l, "t", 5.4, Some(4)), Some(4));
        assert_eq!(go(&mut l, "a", 5.6, Some(4)), Some(4));
        assert_eq!(go(&mut l, " ", 5.8, Some(4)), Some(4));
        assert_eq!(go(&mut l, "2", 6.0, Some(4)), Some(5));
        assert_eq!(go(&mut l, "x", 6.2, Some(5)), None);
        assert_eq!(go(&mut l, "b", 6.4, Some(5)), None, "la equivocación cuenta hasta que se para");
        assert_eq!(go(&mut l, "b", 9.0, Some(5)), Some(3), "y da la vuelta");
        assert_eq!(Letters::default().typed("a", 0.0, None, 0, |_| ""), None);
        // Con otra letra se empieza por el siguiente, y no por el que ya está.
        assert_eq!(go(&mut l, "a", 20.0, Some(0)), Some(1));
    }

    /// Al azar, al lado de un conjunto corriente.
    #[test]
    fn al_azar() {
        use std::collections::BTreeSet;
        for seed in 0..300 {
            let mut dice = Dice::new(seed);
            let len = 1 + dice.below(12);
            let (mut p, mut on, mut anchor) = (Pick::new(len), BTreeSet::new(), 0);
            for _ in 0..30 {
                let to = dice.below(len);
                let upto = |anchor: usize| anchor.min(to)..=anchor.max(to);
                match dice.below(7) {
                    0 => {
                        p.go(to, false, false);
                        (on, anchor) = ([to].into(), to);
                    }
                    1 => {
                        p.go(to, false, true);
                        on = upto(anchor).collect();
                    }
                    2 => {
                        p.go(to, true, true);
                        on.extend(upto(anchor));
                    }
                    3 => {
                        p.turn(to);
                        if !on.remove(&to) {
                            on.insert(to);
                        }
                        anchor = to;
                    }
                    4 => {
                        p.invert();
                        on = (0..len).filter(|i| !on.contains(i)).collect();
                    }
                    5 => {
                        let start = p.clone();
                        let end = to + dice.below(len - to + 1);
                        p.sweep(&start, std::slice::from_ref(&(to..end)), true);
                        (to..end).for_each(|i| {
                            if !on.remove(&i) {
                                _ = on.insert(i)
                            }
                        });
                        if end > to {
                            anchor = end - 1;
                        }
                    }
                    _ => {
                        p.none();
                        on.clear();
                    }
                }
                assert_eq!(all(&p), on.iter().copied().collect::<Vec<_>>());
            }
        }
    }
}
