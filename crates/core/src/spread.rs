//! Dónde va cada cosa de una carpeta: en filas o en una cuadrícula de iconos, con cada grupo debajo de su
//! título. Y a cuál se va desde otra con las flechas.

use crate::ui::RectF;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    count: usize,
    /// Cuántas caben a lo ancho.
    across: usize,
    /// Lo que ocupa cada una, con su parte del hueco que hay entre ellas.
    cell: (f32, f32),
    gap: f32,
    /// La primera de cada grupo y a qué altura empieza, con su título.
    groups: Vec<(usize, f32)>,
    head: f32,
    long: f32,
}

/// Adónde se va con el teclado. Con Re Pág y Av Pág, lo que cabe en la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
    PageUp(f32),
    PageDown(f32),
    Home,
    End,
}

impl Spread {
    /// En filas de lado a lado. `groups` son las primeras de cada grupo, si los hay.
    pub fn rows(count: usize, size: (f32, f32), groups: &[usize], head: f32) -> Self {
        Self::new(count, 1, size, 0.0, groups, head)
    }

    /// En cuadrícula: a lo ancho van las que quepan, y lo que sobra se reparte entre ellas.
    pub fn grid(count: usize, width: f32, cell: (f32, f32), gap: f32, groups: &[usize], head: f32) -> Self {
        let across = ((width / cell.0) as usize).max(1);
        Self::new(count, across, (width / across as f32, cell.1), gap, groups, head)
    }

    fn new(count: usize, across: usize, cell: (f32, f32), gap: f32, groups: &[usize], head: f32) -> Self {
        let (firsts, head) = if groups.is_empty() { (&[0][..], 0.0) } else { (groups, head) };
        let mut s = Self { count, across, cell, gap, groups: vec![], head, long: 0.0 };
        for (n, first) in firsts.iter().enumerate() {
            let many = firsts.get(n + 1).unwrap_or(&count) - first;
            s.groups.push((*first, s.long));
            s.long += head + many.div_ceil(across) as f32 * cell.1;
        }
        s
    }

    /// Todo lo que ocupa a lo alto.
    pub fn long(&self) -> f32 {
        self.long
    }

    /// Dónde acaba un grupo.
    fn end(&self, group: usize) -> usize {
        self.groups.get(group + 1).map_or(self.count, |g| g.0)
    }

    /// En qué grupo está, en qué fila de él y en qué columna.
    fn spot(&self, i: usize) -> (usize, usize, usize) {
        let group = self.groups.partition_point(|(first, _)| *first <= i) - 1;
        let k = i - self.groups[group].0;
        (group, k / self.across, k % self.across)
    }

    pub fn place(&self, i: usize) -> RectF {
        let (group, row, column) = self.spot(i);
        let y = self.groups[group].1 + self.head + row as f32 * self.cell.1;
        RectF::new(column as f32 * self.cell.0, y, self.cell.0, self.cell.1).inset(self.gap / 2.0)
    }

    /// De dónde a dónde hay que enseñar para verla: la primera fila de un grupo, con su título.
    pub fn whole(&self, i: usize) -> (f32, f32) {
        let ((group, row, _), top) = (self.spot(i), self.place(i).y - self.gap / 2.0);
        (if row == 0 { self.groups[group].1 } else { top }, top + self.cell.1)
    }

    /// Los títulos de los grupos.
    pub fn heads(&self) -> impl Iterator<Item = RectF> {
        let width = self.across as f32 * self.cell.0;
        let all = self.groups.iter().filter(|_| self.head > 0.0);
        all.map(move |(_, top)| RectF::new(0.0, *top, width, self.head))
    }

    /// La que hay en un punto.
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        let group = self.groups.partition_point(|(_, top)| *top <= y).checked_sub(1)?;
        let (first, top) = self.groups[group];
        let (column, row) = (x / self.cell.0, (y - top - self.head) / self.cell.1);
        // Fuera de la lista sale la que quede más cerca, que ya no está en ese punto.
        let i = first + row as usize * self.across + column as usize;
        (i < self.end(group) && self.place(i).contains(x, y)).then_some(i)
    }

    /// Cuántas hay en las filas que acaban antes de una altura o, con `begun`, en las que empiezan antes.
    fn above(&self, y: f32, begun: bool) -> usize {
        let Some(group) = self.groups.partition_point(|(_, top)| *top <= y).checked_sub(1) else { return 0 };
        let (first, top) = self.groups[group];
        let rows = (y - top - self.head) / self.cell.1;
        let rows = if begun { rows.ceil() } else { rows.floor() };
        (rows as usize).saturating_mul(self.across).saturating_add(first).min(self.end(group))
    }

    /// Las que se ven en un trozo, y puede que alguna más en los bordes.
    pub fn between(&self, top: f32, height: f32) -> Range<usize> {
        self.above(top, false)..self.above(top + height, true)
    }

    /// Las que toca un recuadro.
    pub fn touching(&self, r: RectF) -> Vec<Range<usize>> {
        let half = self.gap / 2.0;
        // De cuál a cuál, de las que hay en una dirección.
        let part = |from: f32, long: f32, size: f32, most: usize| {
            let first = ((from + half) / size - 1.0).ceil();
            let past = ((from + long - half) / size).floor() + 1.0;
            (first as usize).min(most)..(past as usize).min(most)
        };
        let across = part(r.x, r.w, self.cell.0, self.across);
        let mut all: Vec<Range<usize>> = vec![];
        for (group, (first, top)) in self.groups.iter().enumerate() {
            let (end, y) = (self.end(group), r.y - top - self.head);
            for row in part(y, r.h, self.cell.1, (end - first).div_ceil(self.across)) {
                let start = first + row * self.across;
                let got = start + across.start..(start + across.end).min(end);
                match all.last_mut() {
                    _ if got.is_empty() => {}
                    Some(last) if last.end == got.start => last.end = got.end,
                    _ => all.push(got),
                }
            }
        }
        all
    }

    /// Las que están en la misma fila.
    fn row(&self, i: usize) -> Range<usize> {
        let (group, _, column) = self.spot(i);
        i - column..(i - column + self.across).min(self.end(group))
    }

    pub fn step(&self, from: usize, step: Step) -> usize {
        let Some(last) = self.count.checked_sub(1) else { return 0 };
        let (row, column, place) = (self.row(from), self.spot(from).2, self.place(from).inset(self.gap / -2.0));
        // La de esa columna en la fila de otra, o la última si no llega.
        let along = |i: usize| {
            let row = self.row(i.min(last));
            (row.start + column).min(row.end - 1)
        };
        let (up, down) =
            (row.start.checked_sub(1).map_or(from, along), if row.end > last { from } else { along(row.end) });
        match step {
            Step::Home => 0,
            Step::End => last,
            Step::Left | Step::Right if self.across == 1 => from,
            Step::Left => from.saturating_sub(1),
            Step::Right => (from + 1).min(last),
            Step::Up => up,
            Step::Down => down,
            // La más lejana que cabe entera en la ventana junto con esta.
            Step::PageUp(high) => along(self.above(place.bottom() - high, true)).min(up),
            Step::PageDown(high) => along(self.above(place.y + high, false).saturating_sub(1)).max(down),
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // Un tramo solo, no los números que tiene.
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    fn r(x: f32, y: f32, w: f32, h: f32) -> RectF {
        RectF { x, y, w, h }
    }

    #[test]
    fn en_filas() {
        let s = Spread::rows(5, (300.0, 30.0), &[], 40.0);
        assert_eq!((s.long(), s.heads().count()), (150.0, 0), "sin grupos no hay títulos");
        assert_eq!((s.place(0), s.place(2)), (r(0.0, 0.0, 300.0, 30.0), r(0.0, 60.0, 300.0, 30.0)));
        assert_eq!((s.at(0.0, 0.0), s.at(299.0, 59.0), s.at(5.0, 60.0)), (Some(0), Some(1), Some(2)));
        assert_eq!((s.at(5.0, 150.0), s.at(-1.0, 5.0), s.at(300.0, 5.0), s.at(5.0, -1.0)), (None, None, None, None));
        assert_eq!((s.between(45.0, 60.0), s.between(0.0, 30.0), s.between(140.0, 500.0)), (1..4, 0..1, 4..5));
        assert_eq!(s.touching(r(20.0, 45.0, 10.0, 60.0)), [1..4]);
        assert_eq!(s.touching(r(20.0, 200.0, 10.0, 60.0)), []);
        assert_eq!(s.step(2, Step::Up), 1);
        assert_eq!(s.step(2, Step::Down), 3);
        assert_eq!((s.step(0, Step::Up), s.step(4, Step::Down)), (0, 4));
        assert_eq!((s.step(2, Step::Left), s.step(2, Step::Right)), (2, 2));
        assert_eq!((s.step(2, Step::Home), s.step(2, Step::End)), (0, 4));
        // En 90 caben tres filas: con Av Pág, la de abajo pasa a ser la de arriba.
        assert_eq!((s.step(0, Step::PageDown(90.0)), s.step(4, Step::PageUp(90.0))), (2, 2));
        assert_eq!((s.step(3, Step::PageDown(90.0)), s.step(1, Step::PageUp(90.0))), (4, 0));
        // Por poco que quepa, algo se mueve.
        assert_eq!((s.step(1, Step::PageDown(10.0)), s.step(1, Step::PageUp(10.0))), (2, 0));

        let s = Spread::rows(0, (300.0, 30.0), &[], 40.0);
        assert_eq!((s.long(), s.at(5.0, 5.0), s.between(0.0, 100.0)), (0.0, None, 0..0));
        assert_eq!((s.step(0, Step::Down), s.step(0, Step::End), s.step(0, Step::PageDown(9.0))), (0, 0, 0));
        assert_eq!(s.touching(r(0.0, 0.0, 10.0, 60.0)), []);
    }

    #[test]
    fn en_cuadricula() {
        // De 100 caben tres, y los 30 que sobran se reparten.
        let s = Spread::grid(8, 330.0, (100.0, 120.0), 10.0, &[], 40.0);
        assert_eq!(s.long(), 360.0);
        assert_eq!((s.place(0), s.place(4)), (r(5.0, 5.0, 100.0, 110.0), r(115.0, 125.0, 100.0, 110.0)));
        // Entre una y otra no hay nada.
        assert_eq!((s.at(50.0, 50.0), s.at(110.0, 50.0), s.at(116.0, 126.0)), (Some(0), None, Some(4)));
        assert_eq!((s.at(50.0, 118.0), s.at(300.0, 300.0), s.at(150.0, 300.0)), (None, None, Some(7)));
        assert_eq!((s.between(130.0, 100.0), s.between(100.0, 200.0)), (3..6, 0..8));
        assert_eq!(s.touching(r(50.0, 50.0, 80.0, 100.0)), [0..2, 3..5]);
        assert_eq!(s.touching(r(106.0, 0.0, 8.0, 500.0)), [], "por el hueco");
        assert_eq!(s.touching(r(0.0, 0.0, 330.0, 500.0)), [0..8]);
        assert_eq!(
            [Step::Up, Step::Down, Step::Left, Step::Right].map(|step| s.step(4, step)),
            [1, 7, 3, 5],
            "en el medio"
        );
        // Al acabar la fila se sigue por la siguiente, y debajo de la penúltima no hay ninguna.
        assert_eq!((s.step(2, Step::Right), s.step(3, Step::Left), s.step(7, Step::Right)), (3, 2, 7));
        assert_eq!((s.step(5, Step::Down), s.step(7, Step::Down), s.step(1, Step::Up)), (7, 7, 1));
        assert_eq!((s.step(1, Step::PageDown(240.0)), s.step(7, Step::PageUp(360.0))), (4, 1));
        assert_eq!((s.step(1, Step::PageDown(359.0)), s.step(7, Step::PageUp(359.0))), (4, 4), "tres no caben");

        // Por estrecha que sea la ventana, cabe una.
        let s = Spread::grid(3, 50.0, (100.0, 120.0), 10.0, &[], 40.0);
        assert_eq!((s.place(1), s.long()), (r(5.0, 125.0, 40.0, 110.0), 360.0));
        assert_eq!(Spread::grid(3, -5.0, (100.0, 120.0), 10.0, &[], 40.0).place(0).w, 0.0);
    }

    #[test]
    fn con_grupos() {
        let s = Spread::grid(8, 300.0, (100.0, 50.0), 0.0, &[0, 1, 6], 20.0);
        assert_eq!(s.long(), 20.0 + 50.0 + 20.0 + 100.0 + 20.0 + 50.0);
        let heads: Vec<RectF> = s.heads().collect();
        assert_eq!(heads, [r(0.0, 0.0, 300.0, 20.0), r(0.0, 70.0, 300.0, 20.0), r(0.0, 190.0, 300.0, 20.0)]);
        assert_eq!([0, 1, 4, 6].map(|i| s.place(i).y), [20.0, 90.0, 140.0, 210.0]);
        // En los títulos y en lo que queda de fila no hay ninguna.
        assert_eq!([(5.0, 5.0), (150.0, 30.0), (5.0, 75.0), (250.0, 160.0)].map(|(x, y)| s.at(x, y)), [None; 4]);
        assert_eq!((s.at(150.0, 100.0), s.at(5.0, 215.0)), (Some(2), Some(6)));
        // Se pasa de un grupo a otro, por la misma columna si llega.
        assert_eq!((s.step(0, Step::Down), s.step(3, Step::Down), s.step(3, Step::Up)), (1, 5, 0));
        assert_eq!((s.step(5, Step::Down), s.step(7, Step::Up), s.step(1, Step::Left)), (7, 5, 0));
        assert_eq!(s.touching(r(0.0, 0.0, 120.0, 215.0)), [0..3, 4..8]);
        assert_eq!((s.between(75.0, 10.0), s.between(75.0, 20.0), s.between(0.0, 10.0)), (1..1, 1..4, 0..0));
    }

    /// Al lado de mirarlos de uno en uno.
    #[test]
    fn al_azar() {
        for seed in 0..2_000 {
            let mut dice = Dice::new(seed);
            let count = dice.below(40);
            let mut groups: Vec<usize> = (0..dice.below(4)).map(|_| dice.below(count.max(1))).collect();
            if !groups.is_empty() {
                groups.push(0);
            }
            groups.sort();
            groups.dedup();
            if count == 0 {
                groups.clear();
            }
            let (width, cell) = (20.0 + dice.below(500) as f32, (40 + dice.below(100), 20 + dice.below(60)));
            let cell = (cell.0 as f32, cell.1 as f32);
            let s = match dice.below(2) {
                0 => Spread::rows(count, (width, cell.1), &groups, 25.0),
                _ => Spread::grid(count, width, cell, dice.below(8) as f32, &groups, 25.0),
            };
            let all: Vec<RectF> = (0..count).map(|i| s.place(i)).collect();
            // No se pisan, van en orden y caben.
            let heads: Vec<RectF> = s.heads().collect();
            assert_eq!(heads.len(), groups.len());
            for (i, a) in all.iter().enumerate() {
                assert!(a.x >= 0.0 && a.x + a.w <= width + 0.1 && a.y + a.h <= s.long() + 0.1, "{s:?}");
                if let Some(b) = all.get(i + 1) {
                    let same = b.y == a.y;
                    assert!(if same { b.x >= a.x + a.w - 0.01 } else { b.y >= a.y + a.h - 0.01 }, "{s:?} {i}");
                }
                assert!(heads.iter().all(|h| h.y + h.h <= a.y + 0.01 || h.y >= a.y + a.h - 0.01));
            }
            for (h, first) in heads.iter().zip(&groups) {
                assert!(all[*first].y >= h.y + h.h && *first == 0 || all[first.saturating_sub(1)].y < h.y);
            }
            let holds = |a: &RectF, x: f32, y: f32| x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h;
            for _ in 0..20 {
                let (x, y) = (dice.below(520) as f32 - 5.5, dice.below(600) as f32 - 5.5);
                assert_eq!(s.at(x, y), all.iter().position(|a| holds(a, x, y)), "{s:?} {x} {y}");
                let (w, h) = (dice.below(300) as f32, dice.below(300) as f32);
                let meets = |a: &RectF| x <= a.x + a.w && a.x <= x + w && y <= a.y + a.h && a.y <= y + h;
                let got = s.touching(r(x, y, w, h));
                let flat: Vec<usize> = got.iter().cloned().flatten().collect();
                assert_eq!(flat, (0..count).filter(|i| meets(&all[*i])).collect::<Vec<_>>(), "{s:?} {x} {y} {w} {h}");
                assert!(got.windows(2).all(|p| p[0].end < p[1].start), "los seguidos, juntos: {got:?}");
                let seen = s.between(y, h);
                assert!((0..count).all(|i| seen.contains(&i) || all[i].y + all[i].h <= y || all[i].y >= y + h));
                assert!(
                    seen.clone().all(|i| all[i].y + all[i].h + 9.0 > y && all[i].y - 9.0 < y + h),
                    "{s:?} {seen:?}"
                );
            }
            if count == 0 {
                continue;
            }
            // Con las flechas se llega a todas y se vuelve.
            let grid = all.iter().any(|a| a.x > 9.0);
            for i in 0..count {
                let column = |i: usize| all[i].x;
                let (up, down) = (s.step(i, Step::Up), s.step(i, Step::Down));
                let above = (0..count).rev().find(|o| all[*o].y < all[i].y && column(*o) <= column(i));
                assert_eq!(up, above.unwrap_or(i), "{s:?} {i}");
                let row = (0..count).find(|o| all[*o].y > all[i].y).map(|o| all[o].y);
                let below = (0..count).rev().find(|o| Some(all[*o].y) == row && column(*o) <= column(i));
                assert_eq!(down, below.unwrap_or(i), "{s:?} {i}");
                if grid {
                    assert_eq!(s.step(i, Step::Left), i.saturating_sub(1));
                    assert_eq!(s.step(i, Step::Right), (i + 1).min(count - 1));
                }
                let (back, on) = (s.step(i, Step::PageUp(150.0)), s.step(i, Step::PageDown(150.0)));
                assert!(back <= up && on >= down && column(back) <= column(i) && column(on) <= column(i));
                assert!(all[on].y + all[on].h <= all[i].y + 150.0 || on == down, "no se salta ninguna: {s:?} {i} {on}");
                assert!(all[back].y >= all[i].y + all[i].h - 150.0 || back == up, "{s:?} {i} {back}");
            }
        }
    }

    #[test]
    fn la_primera_fila_se_ensena_con_su_titulo() {
        let s = Spread::rows(4, (300.0, 30.0), &[0, 2], 40.0);
        let whole = |s: &Spread, all: Range<usize>| all.map(|i| s.whole(i)).collect::<Vec<_>>();
        assert_eq!(whole(&s, 0..4), [(0.0, 70.0), (70.0, 100.0), (100.0, 170.0), (170.0, 200.0)]);
        let s = Spread::grid(5, 200.0, (100.0, 50.0), 10.0, &[0, 3], 40.0);
        assert_eq!(whole(&s, 0..5), [(0.0, 90.0), (0.0, 90.0), (90.0, 140.0), (140.0, 230.0), (140.0, 230.0)]);
        let s = Spread::rows(2, (300.0, 30.0), &[], 40.0);
        assert_eq!(whole(&s, 0..2), [(0.0, 30.0), (30.0, 60.0)]);
    }
}
