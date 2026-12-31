//! Un documento que se ve por páginas: todas seguidas, una debajo de otra, a la misma escala y nunca más grandes de lo
//! que son. Si no caben, se mueven como una lista.

use crate::browse_view::GAP;
use crate::roll::Roll;
use crate::ui::RectF;
use std::ops::Range;
use std::rc::Rc;

/// Lo más que se pide de una página, en píxeles y de lado. De una más grande se estira.
const MOST: f32 = (8 << 20) as f32;
const SIDE: f32 = 16_384.0;
/// Cada cuántos píxeles se empieza a contar otra vez.
const BLOCK: i64 = 1 << 15;

/// Las páginas, puestas en un hueco.
#[derive(Default)]
pub struct Book {
    /// Lo que mide cada una, en puntos.
    pages: Rc<[(f32, f32)]>,
    /// Lo que mide el hueco, en puntos, y a qué escala se ve.
    room: (f32, f32),
    scale: f32,
    /// Lo que mide cada una en el hueco y a qué altura empieza, en píxeles.
    sizes: Vec<(i64, i64)>,
    tops: Vec<i64>,
    /// Por dónde van.
    pub roll: Roll,
}

impl Book {
    /// Pone estas páginas en un hueco de tantos puntos. Si ya había otras, se sigue por donde se iba.
    pub fn lay(&mut self, pages: &Rc<[(f32, f32)]>, room: (f32, f32), scale: f32, now: f64) {
        if Rc::ptr_eq(&self.pages, pages) && (self.room, self.scale) == (room, scale) {
            return;
        }
        // La que hay arriba, la parte de ella que ya ha pasado y, si es entre dos, lo que va de más.
        let up = (self.roll.goal() * self.scale).round() as i64;
        let n = self.before(up);
        let was = self.tops.get(n).map(|top| {
            let (past, high) = (up - top, self.sizes[n].1);
            let own = past.clamp(0, high);
            (own as f32 / high as f32, (past - own) as f32 / self.scale)
        });
        (self.pages, self.room, self.scale) = (pages.clone(), room, scale);
        let gap = (GAP * scale).round() as i64;
        let (wide, high) = self.hall();
        let widest = pages.iter().map(|p| p.0).fold(1.0, f32::max);
        let by = ((wide - 2 * gap).max(1) as f32 / widest).min(scale);
        let own = |long: f32| ((long * by).round() as i64).max(1);
        self.sizes = pages.iter().map(|(w, h)| (own(*w), own(*h))).collect();
        let long = gap + self.sizes.iter().map(|s| s.1 + gap).sum::<i64>();
        // Si caben, en medio.
        let first = gap + ((high - long) / 2).max(0);
        let top = |y: &mut i64, (_, h): &(i64, i64)| {
            *y += h + gap;
            Some(*y - h - gap)
        };
        self.tops = self.sizes.iter().scan(first, top).collect();
        self.roll.fit(long as f32 / scale, high as f32 / scale);
        let n = n.min(self.tops.len().saturating_sub(1));
        if let (Some((part, rest)), Some(top)) = (was, self.tops.get(n)) {
            self.roll.go((*top as f32 + part * self.sizes[n].1 as f32) / scale + rest, now, 0.0);
        }
    }

    /// Lo que mide el hueco, en píxeles.
    fn hall(&self) -> (i64, i64) {
        // Los que caben enteros, sin perder uno porque las cuentas no salgan justas.
        let own = |long: f32| (long * self.scale + 0.01).floor() as i64;
        (own(self.room.0), own(self.room.1))
    }

    /// La última que empieza antes de esa altura o, si no hay, la primera.
    fn before(&self, y: i64) -> usize {
        self.tops.partition_point(|top| *top <= y).saturating_sub(1)
    }

    /// Lo que han subido, en píxeles.
    fn up(&self, now: f64) -> i64 {
        (self.roll.at(now, self.scale) * self.scale).round() as i64
    }

    /// Desde qué altura se cuenta. En los muy largos no es siempre el principio: con números tan grandes, al pasar de
    /// puntos a píxeles ya no salen enteros.
    fn base(&self, now: f64) -> i64 {
        self.up(now) / BLOCK * BLOCK
    }

    /// No caben enteras.
    pub fn moves(&self) -> bool {
        self.roll.most() > 0.0
    }

    /// Cuántas son.
    pub fn many(&self) -> usize {
        self.tops.len()
    }

    /// Las que se ven, y las que están a menos de tantos puntos de verse.
    pub fn seen(&self, now: f64, far: f32) -> Range<usize> {
        let far = (far * self.scale) as i64;
        let (from, to) = (self.up(now) - far, self.up(now) + self.hall().1 + far);
        let first = self.before(from);
        let is_gone = self.tops.get(first).is_some_and(|top| top + self.sizes[first].1 <= from);
        first + usize::from(is_gone)..self.tops.partition_point(|top| *top < to)
    }

    /// Lo que hay que subirlas para verlas donde toca, en puntos.
    pub fn by(&self, now: f64) -> f32 {
        (self.up(now) - self.base(now)) as f32 / self.scale
    }

    /// Dónde va una antes de subirlas, en puntos y contando desde la esquina del hueco.
    pub fn place(&self, n: usize, now: f64) -> RectF {
        let (w, h) = self.sizes[n];
        let all = [(self.hall().0 - w) / 2, self.tops[n] - self.base(now), w, h];
        let [x, y, w, h] = all.map(|v| v as f32 / self.scale);
        RectF::new(x, y, w, h)
    }

    /// Los píxeles que hay que pedir de una.
    pub fn size(&self, n: usize) -> (u32, u32) {
        let (w, h) = (self.sizes[n].0 as f32, self.sizes[n].1 as f32);
        let by = (MOST / (w * h)).sqrt().min(SIDE / w.max(h)).min(1.0);
        (((w * by) as u32).max(1), ((h * by) as u32).max(1))
    }

    /// Por cuál se va: la que toca una línea que baja con ellas, de arriba del hueco al principio a abajo al final.
    pub fn at(&self, now: f64) -> usize {
        let up = self.roll.at(now, self.scale);
        let part = up / self.roll.most().max(1.0);
        self.before(((up + part * self.room.1) * self.scale) as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn book(pages: &[(f32, f32)], room: (f32, f32), scale: f32) -> Book {
        let mut b = Book::default();
        b.lay(&pages.into(), room, scale, 0.0);
        b
    }

    /// Dónde se ve una, en puntos.
    fn place(b: &Book, n: usize) -> RectF {
        let r = b.place(n, 0.0);
        RectF { y: r.y - b.by(0.0), ..r }
    }

    /// Las que se ven y dónde va cada una, en píxeles.
    fn seen(b: &Book) -> Vec<(usize, [f32; 4])> {
        let own = |n| {
            let r = place(b, n);
            (n, [r.x, r.y, r.w, r.h].map(|v| v * b.scale))
        };
        b.seen(0.0, 0.0).map(own).collect()
    }

    #[test]
    fn a_su_tamano_y_en_medio() {
        let pages = [(400.0, 600.0), (300.0, 200.0)];
        let mut b = book(&pages, (500.0, 300.0), 1.0);
        assert_eq!((seen(&b), b.moves()), (vec![(0, [50.0, 8.0, 400.0, 600.0])], true));
        b.roll.go(1e9, 0.0, 0.0);
        assert_eq!(seen(&b), [(0, [50.0, -516.0, 400.0, 600.0]), (1, [100.0, 92.0, 300.0, 200.0])]);
        // Si caben enteras, también en medio a lo alto.
        let b = book(&pages, (500.0, 1000.0), 1.0);
        let all = [(0, [50.0, 96.0, 400.0, 600.0]), (1, [100.0, 704.0, 300.0, 200.0])];
        assert_eq!((seen(&b), b.moves()), (all.into(), false));
        // Con todo más grande, igual.
        let b = book(&pages, (500.0, 300.0), 1.5);
        assert_eq!(seen(&b), [(0, [75.0, 12.0, 600.0, 900.0])]);
        assert_eq!(seen(&book(&[], (500.0, 300.0), 1.0)), []);
    }

    /// La más ancha llega a las orillas, y las demás se encogen lo mismo.
    #[test]
    fn si_no_caben_a_lo_ancho() {
        let b = book(&[(200.0, 200.0), (400.0, 600.0), (3.0, 1.0)], (216.0, 900.0), 1.0);
        let all = [[58.0, 241.0, 100.0, 100.0], [8.0, 349.0, 200.0, 300.0], [107.0, 657.0, 2.0, 1.0]];
        assert_eq!(seen(&b), all.into_iter().enumerate().collect::<Vec<_>>());
        // Aunque no haya sitio para nada.
        let b = book(&[(400.0, 600.0)], (10.0, 10.0), 1.0);
        assert_eq!(seen(&b), [(0, [4.0, 8.0, 1.0, 2.0])]);
        // Hasta el último píxel, también si al pasarlo a puntos y de vuelta sale un pelo menos.
        for wide in 100..2000_i64 {
            let b = book(&[(9999.0, 10.0)], (wide as f32 / 1.75, 900.0), 1.75);
            assert_eq!(b.sizes[0].0, wide - 28);
        }
    }

    /// Se sigue viendo lo mismo arriba al cambiar el tamaño de la ventana, y también si es el documento el que cambia.
    #[test]
    fn se_sigue_por_donde_se_iba() {
        let pages = vec![(400.0, 600.0); 100];
        let mut b = book(&pages, (500.0, 300.0), 1.0);
        let top = |b: &Book| {
            let n = b.seen(0.0, 0.0).start;
            (n, (-place(b, n).y / place(b, n).h * 1000.0).round() as i32)
        };
        b.roll.go(8.0 + 50.0 * 608.0 + 180.0, 0.0, 0.0);
        assert_eq!(top(&b), (50, 300));
        for (room, scale) in
            [((216.0, 700.0), 1.0), ((300.0, 200.0), 1.25), ((2000.0, 1000.0), 2.0), ((500.0, 300.0), 1.0)]
        {
            b.lay(&pages[..].into(), room, scale, 0.0);
            let (n, part) = top(&b);
            assert!(n == 50 && (part - 300).abs() < 3, "{room:?} a {scale}: {n} {part}");
        }
        // Con más páginas o con menos.
        b.lay(&vec![(400.0, 600.0); 60][..].into(), (500.0, 300.0), 1.0, 0.0);
        assert_eq!(top(&b).0, 50);
        b.lay(&vec![(400.0, 600.0); 20][..].into(), (500.0, 300.0), 1.0, 0.0);
        assert_eq!(top(&b), (19, 300));
        b.lay(&[][..].into(), (500.0, 300.0), 1.0, 0.0);
        assert_eq!((b.at(0.0), b.moves()), (0, false));
        // Al principio y entre dos, igual de separado.
        for (at, n, y) in [(0.0, 0, 8.0), (4.0, 0, 4.0), (610.0, 1, 6.0)] {
            let mut b = book(&pages, (500.0, 300.0), 1.0);
            b.roll.go(at, 0.0, 0.0);
            assert_eq!(place(&b, n).y, y);
            for (room, scale) in [((216.0, 300.0), 1.0), ((800.0, 500.0), 1.5), ((500.0, 300.0), 1.0)] {
                b.lay(&pages[..].into(), room, scale, 0.0);
                assert_eq!(place(&b, n).y, y, "{at}");
            }
        }
    }

    #[test]
    fn por_que_pagina_se_va() {
        let mut b = book(&[(400.0, 100.0); 10], (500.0, 432.0), 1.0);
        // Al principio la primera y al final la última, aunque se vean varias.
        let mut at = |part: f32| {
            b.roll.go(part * b.roll.most(), 0.0, 0.0);
            b.at(0.0)
        };
        assert_eq!([0.0, 0.05, 0.5, 0.95, 1.0].map(&mut at), [0, 0, 4, 9, 9]);
        let all: Vec<_> = (0..=100).map(|i| at(i as f32 / 100.0)).collect();
        assert!(all.is_sorted() && (0..10).all(|n| all.contains(&n)), "{all:?}");
        // Si caben, no se va por ninguna.
        assert_eq!(book(&[(400.0, 100.0); 3], (500.0, 432.0), 1.0).at(0.0), 0);
    }

    /// Lo que se pide es lo que se ve, menos si es enorme.
    #[test]
    fn lo_que_se_pide_de_cada_una() {
        let b = book(&[(400.0, 600.5), (300.0, 200.0)], (500.0, 300.0), 1.5);
        assert_eq!([b.size(0), b.size(1)], [(600, 901), (450, 300)]);
        let b = book(&[(4000.0, 4000.0), (100.0, 20_000.0), (4096.0, 2048.0)], (5000.0, 300.0), 1.0);
        assert_eq!([b.size(0), b.size(1), b.size(2)], [(2896, 2896), (81, 16_384), (4096, 2048)]);
        // Una raya no se queda en nada.
        let b = book(&[(1.0, 20_000.0), (20_000.0, 1.0)], (30_000.0, 300.0), 1.0);
        assert_eq!([b.size(0), b.size(1)], [(1, 16_384), (16_384, 1)]);
    }

    /// Al moverlas cambia lo que suben, y casi nunca dónde está cada una: así se puede correr lo que ya está pintado.
    #[test]
    fn se_cuentan_desde_el_mismo_sitio() {
        let mut b = book(&vec![(400.0, 600.0); 300], (500.0, 300.0), 1.0);
        let mut tops = (0..2000).map(|i| {
            b.roll.go(i as f32 * 91.0, 0.0, 0.0);
            assert_eq!(b.place(0, 0.0).y - b.by(0.0), 8.0 - i as f32 * 91.0);
            b.place(0, 0.0).y
        });
        assert_eq!(tops.next(), Some(8.0));
        let mut all: Vec<_> = tops.collect();
        all.dedup();
        assert_eq!(all.len(), 6, "{all:?}");
    }

    /// Las que están a punto de verse se piden también, y las demás no.
    #[test]
    fn las_que_estan_cerca() {
        // De 8 a 108, de 116 a 216, de 224 a 324… Se ven 300.
        let mut b = book(&[(100.0, 100.0); 20], (500.0, 300.0), 1.0);
        let near = |b: &Book, far: f32| b.seen(0.0, far);
        assert_eq!([0.0, 32.0, 33.0, 150.0].map(|far| near(&b, far)), [0..3, 0..3, 0..4, 0..5]);
        b.roll.go(1000.0, 0.0, 0.0);
        assert_eq!([0.0, 100.0, 112.0, 113.0, 137.0].map(|far| near(&b, far)), [9..12, 8..13, 8..13, 8..14, 7..14]);
        b.roll.go(9999.0, 0.0, 0.0);
        assert_eq!(near(&b, 150.0), 15..20);
        // En píxeles, lo mismo.
        let b = book(&[(100.0, 100.0); 20], (500.0, 300.0), 2.0);
        assert_eq!([32.0, 33.0].map(|far| near(&b, far)), [0..3, 0..4]);
        assert_eq!(Book::default().seen(0.0, 100.0), 0..0);
    }

    /// En uno muy largo también caen en píxeles enteros. Si no, habría que mezclar los puntos de la imagen.
    #[test]
    fn un_documento_muy_largo() {
        for scale in [1.0, 1.25, 1.5, 1.75] {
            let mut b = book(&vec![(793.28, 1122.56); 3000], (900.0, 500.0), scale);
            for n in (0..3000).step_by(7) {
                b.roll.go(n as f32 / 3000.0 * b.roll.most(), 0.0, 0.0);
                let by = (b.by(0.0) * scale).round();
                assert!((b.by(0.0) * scale - by).abs() < 0.01);
                for n in b.seen(0.0, 0.0) {
                    let r = b.place(n, 0.0);
                    for v in [r.x * scale, r.right() * scale, r.y * scale - by, r.bottom() * scale - by] {
                        assert!((v - v.round()).abs() < 0.01, "{n} a {scale}: {r:?}, {v}");
                    }
                }
            }
            assert_eq!(b.at(0.0), 2996);
        }
    }

    /// Siempre en píxeles enteros, en orden y sin pasarse del hueco ni de lo que miden.
    #[test]
    fn caigan_como_caigan() {
        for seed in 0..400 {
            let mut dice = Dice::new(seed);
            let mut some = |most: usize| (1 + dice.below(most)) as f32;
            let pages: Vec<_> = (0..some(30) as usize).map(|_| (some(1500), some(1500))).collect();
            let (room, scale) =
                ((100.0 + some(900), 50.0 + some(900)), [1.0, 1.25, 1.5, 1.75, 2.0][some(5) as usize - 1]);
            let mut b = book(&pages, room, scale);
            for part in [0.0, some(100) / 100.0, 1.0] {
                b.roll.go(part * b.roll.most(), 0.0, 0.0);
                let all = seen(&b);
                let what = format!("{seed}: {pages:?} en {room:?} a {scale}: {all:?}");
                let mut last = f32::MIN;
                for (n, [x, y, w, h]) in &all {
                    [x, y, w, h].iter().for_each(|v| assert!((**v - v.round()).abs() < 0.01, "{what}"));
                    assert!(*x >= 0.0 && x + w <= room.0 * scale + 0.01, "{what}");
                    assert!(*w <= pages[*n].0 * scale + 0.51 && *h <= pages[*n].1 * scale + 0.51, "{what}");
                    assert!((last..room.1 * scale).contains(y) && y + h > 0.0, "{what}");
                    last = y + h + (GAP * scale).floor() - 0.01;
                }
                // Las de al lado ya no se ven.
                let (seen, high) = (b.seen(0.0, 0.0), room.1 * scale);
                let ends = |n: usize| (place(&b, n).y * scale, place(&b, n).bottom() * scale);
                assert!(seen.start == 0 || ends(seen.start - 1).1 <= 0.01, "{what}");
                assert!(seen.end == pages.len() || ends(seen.end).0 >= high.floor() - 0.01, "{what}");
            }
        }
    }
}
