//! La tira de pestañas: lo que mide cada una, a dónde va y cómo llega. En puntos, contando desde donde
//! empieza la tira.

use crate::anim::Track;

/// Lo que mide una pestaña como poco y como mucho.
pub const NARROW: f32 = 96.0;
pub const WIDE: f32 = 220.0;
/// Lo que hay que mover el ratón para que no sea un clic.
const STEP: f32 = 4.0;

struct Tab {
    id: u64,
    x: Track,
    w: Track,
}

/// La que se tiene cogida con el ratón.
struct Held {
    id: u64,
    /// Dónde se cogió, y a cuánto de su principio.
    from: f32,
    hold: f32,
    /// Por dónde va, si ya se ha movido.
    x: Option<f32>,
}

#[derive(Default)]
pub struct Strip {
    tabs: Vec<Tab>,
    /// Lo que se ha desplazado, y lo que hay a lo ancho.
    left: Track,
    room: f32,
    /// La que tiene que verse.
    shown: u64,
    held: Option<Held>,
}

/// Lo que mide cada una para que quepan todas. Primero encogen las más anchas; por debajo de lo mínimo
/// no baja ninguna.
fn widths(all: &[f32], room: f32) -> Vec<f32> {
    let own: Vec<f32> = all.iter().map(|w| w.clamp(NARROW, WIDE).round()).collect();
    let (mut most, mut free, mut n) = (WIDE, room, own.len() as f32);
    let mut sorted = own.clone();
    sorted.sort_by(f32::total_cmp);
    for w in sorted {
        // Lo que no gasta una estrecha se lo reparten las demás.
        most = (free / n).floor();
        if w > most {
            break;
        }
        (free, n, most) = (free - w, n - 1.0, WIDE);
    }
    own.iter().map(|w| w.min(most).max(NARROW)).collect()
}

impl Strip {
    /// Las pestañas que hay, en orden, con lo que les gustaría medir. Las que cambien de sitio tardan eso
    /// en llegar.
    pub fn set(&mut self, all: &[(u64, f32)], shown: u64, room: f32, now: f64, seconds: f32) {
        let own: Vec<f32> = all.iter().map(|t| t.1).collect();
        let was = (self.room, self.shown, self.shown());
        let mut old = std::mem::take(&mut self.tabs);
        let is_first = old.is_empty();
        let mut long = 0.0;
        for ((id, _), w) in all.iter().zip(widths(&own, room)) {
            let mut t = match old.iter().position(|t| t.id == *id) {
                Some(i) => old.swap_remove(i),
                None => Tab { id: *id, x: Track::new(long), w: Track::new(if is_first { w } else { 0.0 }) },
            };
            t.x.go(long, now, seconds);
            t.w.go(w, now, seconds);
            long += w;
            self.tabs.push(t);
        }
        (self.shown, self.room) = (shown, room);
        if self.held.as_ref().is_some_and(|h| self.find(h.id).is_none()) {
            self.held = None;
        }
        let mut left = self.left.goal();
        // Solo si ha cambiado: si se ha pasado de largo a mano, ahí se queda.
        if (room, shown, self.shown()) != was
            && let Some((x, w)) = self.shown()
        {
            left = left.max(x + w - room).min(x);
        }
        self.left.go(left.min(long - room).max(0.0), now, seconds);
    }

    /// A dónde va la que tiene que verse, y lo que mide.
    fn shown(&self) -> Option<(f32, f32)> {
        self.find(self.shown).map(|i| (self.tabs[i].x.goal(), self.tabs[i].w.goal()))
    }

    fn find(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Lo que miden todas juntas.
    fn long(&self) -> f32 {
        self.tabs.iter().map(|t| t.w.goal()).sum()
    }

    /// Dónde está cada una ahora mismo, y lo que mide. Las que no se ven del todo se salen de la tira.
    pub fn places(&self, now: f64) -> Vec<(u64, f32, f32)> {
        let left = self.left.at(now);
        let place = |t: &Tab| {
            let held = self.held.as_ref().filter(|h| h.id == t.id).and_then(|h| h.x);
            (t.id, held.unwrap_or(t.x.at(now) - left), t.w.at(now))
        };
        self.tabs.iter().map(place).collect()
    }

    /// En qué puesto quedaría esa si se soltara ahí, sin contarla a ella si ya está.
    pub fn gap(&self, x: f32, id: u64) -> usize {
        let left = self.left.goal();
        let others = self.tabs.iter().filter(|t| t.id != id);
        others.take_while(|t| x > t.x.goal() + t.w.goal() / 2.0 - left).count()
    }

    /// Le cambia el número a una, que sigue donde estaba.
    pub fn name(&mut self, from: u64, to: u64) {
        if let Some(i) = self.find(from) {
            self.tabs[i].id = to;
        }
    }

    /// Dónde acaba la última.
    pub fn end(&self, now: f64) -> f32 {
        self.tabs.last().map_or(0.0, |t| t.x.at(now) + t.w.at(now) - self.left.at(now))
    }

    /// No caben todas.
    pub fn is_over(&self) -> bool {
        self.long() > self.room
    }

    pub fn moves(&self, now: f64) -> bool {
        self.left.moves(now) || self.tabs.iter().any(|t| t.x.moves(now) || t.w.moves(now))
    }

    /// Se desplaza eso, en ese tiempo.
    pub fn roll(&mut self, by: f32, now: f64, seconds: f32) {
        let to = (self.left.goal() + by).min(self.long() - self.room).max(0.0);
        self.left.go(to, now, seconds);
    }

    /// Se coge una con el ratón.
    pub fn grab(&mut self, id: u64, x: f32, now: f64) {
        let place = self.places(now).into_iter().find(|t| t.0 == id);
        self.held = place.map(|(id, own, _)| Held { id, from: x, hold: x - own, x: None });
    }

    /// La que se tiene cogida, y a cuánto de su principio.
    pub fn grabbed(&self) -> Option<(u64, f32)> {
        self.held.as_ref().map(|h| (h.id, h.hold))
    }

    /// Se lleva hasta ahí. Devuelve de qué puesto a cuál tiene que pasar, si toca. Contra una orilla se
    /// queda, y lo que pase de largo el ratón lo corre la tira.
    pub fn drag(&mut self, x: f32, now: f64) -> Option<(usize, usize)> {
        let (left, long) = (self.left.at(now), self.long());
        let h = self.held.as_mut().filter(|h| h.x.is_some() || (x - h.from).abs() >= STEP)?;
        let from = self.tabs.iter().position(|t| t.id == h.id)?;
        let (w, to) = (self.tabs[from].w.goal(), x - h.hold);
        let x = to.min((long - left).min(self.room) - w).max(0.0);
        h.x = Some(x);
        self.roll(to - x, now, 0.0);
        // Pasa por encima de otra cuando su borde llega más allá del centro.
        let middle = |t: &&Tab| t.x.goal() + t.w.goal() / 2.0 - left;
        let after = self.tabs[from + 1..].iter().take_while(|t| x + w > middle(t)).count();
        let before = self.tabs[..from].iter().rev().take_while(|t| x < middle(t)).count();
        let to = from + after - before;
        (to != from).then_some((from, to))
    }

    /// Se suelta, y va a su sitio.
    pub fn release(&mut self, now: f64, seconds: f32) {
        let left = self.left.at(now);
        let Some(Held { id, x: Some(x), .. }) = self.held.take() else { return };
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            let to = t.x.goal();
            t.x = Track::new(x + left);
            t.x.go(to, now, seconds);
        }
    }

    /// La que se está llevando, que va por encima de las demás.
    pub fn carried(&self) -> Option<u64> {
        self.held.as_ref().filter(|h| h.x.is_some()).map(|h| h.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::Dice;

    /// Cada una con su sitio, ya paradas.
    fn still(s: &Strip) -> Vec<(u64, f32, f32)> {
        s.places(1e6)
    }

    #[test]
    fn encogen_antes_las_mas_anchas() {
        assert_eq!(widths(&[50.0, 150.0, 400.0], 1000.0), [96.0, 150.0, 220.0]);
        assert_eq!(widths(&[100.0, 200.0, 200.0], 400.0), [100.0, 150.0, 150.0]);
        assert_eq!(widths(&[100.0, 130.0, 200.0], 390.0), [100.0, 130.0, 160.0]);
        // Y en puntos enteros.
        assert_eq!(widths(&[200.0, 200.0, 200.0], 500.0), [166.0, 166.0, 166.0]);
        // Si ni así, se salen.
        assert_eq!(widths(&[100.0, 200.0, 300.0], 200.0), [96.0; 3]);
        assert_eq!(widths(&[], 200.0), []);
        for seed in 1..500 {
            let mut d = Dice::new(seed);
            let all: Vec<f32> = (0..1 + d.below(12)).map(|_| d.below(400) as f32).collect();
            let room = d.below(1500) as f32;
            let w = widths(&all, room);
            let long: f32 = w.iter().sum();
            assert!(long <= room || w.iter().all(|w| *w == NARROW), "{all:?} en {room}: {w:?}");
            let whole = |(w, own): (&f32, &f32)| *w == own.clamp(NARROW, WIDE);
            assert!(w.iter().zip(&all).all(whole) || long > room - all.len() as f32 || long > room, "sobra sitio");
        }
    }

    #[test]
    fn una_tras_otra_y_llegan_poco_a_poco() {
        let mut s = Strip::default();
        s.set(&[(1, 100.0)], 1, 500.0, 0.0, 0.2);
        assert_eq!(s.places(0.0), [(1, 0.0, 100.0)], "la primera ya sale en su sitio");
        assert!(!s.moves(0.0) && !s.is_over());
        // La nueva crece desde nada, y las que van detrás se apartan.
        s.set(&[(1, 100.0), (2, 200.0), (3, 120.0)], 2, 500.0, 1.0, 0.2);
        assert!(s.moves(1.0));
        s.set(&[(1, 100.0), (2, 200.0), (3, 120.0)], 2, 500.0, 2.0, 0.2);
        assert_eq!((still(&s), s.moves(2.0)), (vec![(1, 0.0, 100.0), (2, 100.0, 200.0), (3, 300.0, 120.0)], false));
        s.set(&[(1, 100.0), (4, 100.0), (2, 200.0), (3, 120.0)], 4, 500.0, 3.0, 0.2);
        assert_eq!(s.places(3.0)[1], (4, 100.0, 0.0));
        let half = s.places(3.05);
        assert!(half[1].2 > 0.0 && half[1].2 < 100.0 && half[2].1 > 100.0 && half[2].1 < 200.0, "{half:?}");
        assert_eq!(s.end(1e6), 500.0);
        // Al cerrar una, las demás ocupan su lugar.
        s.set(&[(1, 100.0), (4, 100.0), (3, 120.0)], 4, 500.0, 4.0, 0.2);
        assert_eq!(s.places(4.0)[2].1, 380.0);
        assert_eq!(still(&s)[2], (3, 200.0, 120.0));
        // Sin animaciones, de golpe.
        s.set(&[(3, 120.0)], 3, 500.0, 5.0, 0.0);
        assert_eq!((s.places(5.0), s.moves(5.0)), (vec![(3, 0.0, 120.0)], false));
    }

    #[test]
    fn si_no_caben_se_ve_siempre_la_elegida() {
        let all: Vec<_> = (1..=10).map(|i| (i, 100.0)).collect();
        let mut s = Strip::default();
        s.set(&all, 1, 300.0, 0.0, 0.0);
        assert!(s.is_over());
        assert_eq!(still(&s)[0], (1, 0.0, 96.0));
        s.set(&all, 10, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[9], (10, 204.0, 96.0));
        s.set(&all, 5, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[4], (5, 0.0, 96.0));
        // Y también si cambia de puesto sin dejar de ser la elegida, o si se estrecha la ventana.
        let mut other = all.clone();
        other.swap(4, 9);
        s.set(&other, 5, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[9], (5, 204.0, 96.0));
        s.set(&other, 5, 250.0, 0.0, 0.0);
        assert_eq!(still(&s)[9], (5, 154.0, 96.0));
        s.set(&all, 5, 300.0, 0.0, 0.0);
        s.roll(1e4, 0.0, 0.0);
        // Al cerrar las que van detrás no queda hueco al final.
        s.set(&all[..6], 5, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[5], (6, 204.0, 96.0));
        s.set(&all, 1, 300.0, 0.0, 0.0);
        s.set(&all, 10, 300.0, 0.0, 0.0);
        s.set(&all, 5, 300.0, 0.0, 0.0);
        // Desplazarse a mano no la suelta de donde se haya dejado, pero no se pasa del final.
        s.roll(50.0, 0.0, 0.2);
        assert!(s.moves(0.1) && !s.moves(0.3));
        assert_eq!(still(&s)[4].1, -50.0);
        s.set(&all, 5, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[4].1, -50.0);
        s.roll(1e4, 0.0, 0.0);
        assert_eq!(still(&s)[9], (10, 204.0, 96.0));
        s.roll(-1e4, 0.0, 0.0);
        assert_eq!(still(&s)[0].1, 0.0);
        // Si vuelven a caber, no queda hueco delante.
        s.roll(1e4, 0.0, 0.0);
        s.set(&all[8..], 9, 300.0, 0.0, 0.0);
        assert_eq!((still(&s)[0], s.is_over()), ((9, 0.0, 100.0), false));
        s.set(&all[8..], 9, 200.0, 0.0, 0.0);
        assert!(!s.is_over(), "caben justas");
    }

    #[test]
    fn se_llevan_tambien_si_no_caben() {
        let mut all: Vec<_> = (1..=10).map(|i| (i, 100.0)).collect();
        let mut s = Strip::default();
        s.set(&all, 5, 300.0, 0.0, 0.0);
        assert_eq!(still(&s)[4], (5, 204.0, 96.0));
        s.grab(5, 250.0, 0.0);
        assert_eq!((s.drag(110.0, 0.0), still(&s)[4].1), (Some((4, 3)), 64.0));
        let own = all.remove(4);
        all.insert(3, own);
        s.set(&all, 5, 300.0, 0.0, 0.0);
        assert_eq!((s.drag(110.0, 0.0), still(&s)[3].1), (None, 64.0));
        s.release(0.0, 0.2);
        assert_eq!((s.places(0.0)[3].1, still(&s)[3]), (64.0, (5, 108.0, 96.0)));
        s.set(&all, 5, 300.0, 1.0, 0.0);
        // Contra una orilla no se sale, y la tira va pasando hasta el final.
        s.grab(5, 110.0, 0.0);
        assert_eq!((s.drag(230.0, 0.0), still(&s)[3].1), (Some((3, 4)), 204.0));
        assert_eq!(still(&s)[4].1, 180.0, "se ha movido lo que se pasa el ratón");
        for _ in 0..200 {
            let Some((from, to)) = s.drag(260.0, 0.0) else { continue };
            let own = all.remove(from);
            all.insert(to, own);
            s.set(&all, 5, 300.0, 0.0, 0.0);
        }
        assert_eq!((still(&s)[9], all[9].0), ((5, 204.0, 96.0), 5));
        for _ in 0..200 {
            let Some((from, to)) = s.drag(-60.0, 0.0) else { continue };
            let own = all.remove(from);
            all.insert(to, own);
            s.set(&all, 5, 300.0, 0.0, 0.0);
        }
        assert_eq!((still(&s)[0], all[0].0), ((5, 0.0, 96.0), 5));
    }

    #[test]
    fn se_llevan_de_un_sitio_a_otro() {
        let mut all = vec![(1, 100.0), (2, 200.0), (3, 100.0)];
        let mut s = Strip::default();
        s.set(&all, 1, 500.0, 0.0, 0.0);
        s.grab(1, 30.0, 0.0);
        // Un temblor de la mano no la mueve.
        assert_eq!((s.drag(33.0, 0.0), s.carried(), still(&s)[0].1), (None, None, 0.0));
        assert_eq!((s.drag(80.0, 0.0), s.carried(), still(&s)[0].1), (None, Some(1), 50.0));
        // Una vez cogida, sigue al ratón también de vuelta.
        assert_eq!((s.drag(31.0, 0.0), still(&s)[0].1), (None, 1.0));
        // Pasa al otro lado de la siguiente cuando su borde llega más allá del centro.
        assert_eq!(s.drag(130.0, 0.0), None);
        assert_eq!(s.drag(131.0, 0.0), Some((0, 1)));
        all.swap(0, 1);
        s.set(&all, 1, 500.0, 0.0, 0.0);
        assert_eq!(still(&s), [(2, 0.0, 200.0), (1, 101.0, 100.0), (3, 300.0, 100.0)]);
        assert_eq!(s.drag(131.0, 0.0), None, "no va y viene");
        // No se sale de la tira.
        assert_eq!(s.drag(900.0, 0.0), Some((1, 2)));
        all.swap(1, 2);
        s.set(&all, 1, 500.0, 0.0, 0.0);
        assert_eq!(still(&s)[2].1, 300.0);
        // Y de un tirón pasa por encima de varias.
        assert_eq!((s.drag(-900.0, 0.0), still(&s)[2].1), (Some((2, 0)), 0.0));
        s.release(0.0, 0.2);
        assert_eq!((s.carried(), s.moves(0.0), s.places(0.0)[2].1), (None, true, 0.0));
        assert_eq!(still(&s)[2].1, 300.0);
        // Coger una que ya no está no hace nada.
        s.grab(9, 0.0, 0.0);
        assert_eq!(s.drag(50.0, 0.0), None);
        // Ni que se cierre la que se lleva.
        s.grab(1, 310.0, 9.0);
        s.drag(200.0, 9.0);
        s.set(&all[..2], 2, 500.0, 9.0, 0.0);
        assert_eq!((s.drag(100.0, 9.0), s.carried()), (None, None));
    }

    #[test]
    fn donde_caeria_una_que_llega() {
        let mut s = Strip::default();
        assert_eq!(s.gap(50.0, 9), 0);
        s.set(&[(1, 100.0), (2, 200.0), (3, 100.0)], 1, 500.0, 0.0, 0.0);
        // Delante o detrás de la que tiene debajo, según de qué lado esté.
        for (x, at) in [(-5.0, 0), (49.0, 0), (51.0, 1), (199.0, 1), (201.0, 2), (349.0, 2), (351.0, 3), (900.0, 3)] {
            assert_eq!(s.gap(x, 9), at, "{x}");
        }
        // Si es de la tira, no se cuenta a ella misma.
        for (x, at) in [(49.0, 0), (51.0, 1), (201.0, 1), (349.0, 1), (351.0, 2)] {
            assert_eq!(s.gap(x, 2), at, "{x}");
        }
        // Si no caben, entre las que se ven. Mientras corre, cuenta a dónde va.
        let all: Vec<_> = (1..=10).map(|i| (i, 100.0)).collect();
        s.set(&all, 5, 300.0, 0.0, 0.0);
        assert_eq!((still(&s)[1].1, still(&s)[4].1), (-84.0, 204.0));
        for (x, at) in [(0.0, 2), (59.0, 2), (61.0, 3), (300.0, 5)] {
            assert_eq!(s.gap(x, 99), at, "{x}");
        }
        s.roll(-50.0, 0.0, 0.2);
        assert_eq!((s.gap(5.0, 99), s.gap(300.0, 99)), (1, 4));
    }

    /// Al hacerle sitio se mueven las demás. Mientras no se mueva el ratón, el puesto sigue siendo el mismo.
    #[test]
    fn el_sitio_que_se_le_hace_no_va_y_viene() {
        for seed in 1..3000 {
            let mut d = Dice::new(seed);
            let all: Vec<_> = (1..=1 + d.below(12) as u64).map(|id| (id, d.below(300) as f32)).collect();
            let (room, shown) = ((200 + d.below(1200)) as f32, all[d.below(all.len())].0);
            let mut s = Strip::default();
            s.set(&all, shown, room, 0.0, 0.0);
            s.roll(d.below(2000) as f32 - 1000.0, 0.0, 0.0);
            // Una de otra ventana, o una de ellas.
            let id = if d.below(2) == 0 { 99 } else { all[d.below(all.len())].0 };
            let mut pass = |x: f32| {
                let at = s.gap(x, id);
                let mut with: Vec<_> = all.iter().copied().filter(|t| t.0 != id).collect();
                with.insert(at, (id, NARROW));
                s.set(&with, id, room, 0.0, 0.0);
                (at, still(&s)[at].1)
            };
            for _ in 0..8 {
                let x = d.below(room as usize) as f32;
                // Al llegar pueden encoger las demás.
                pass(x);
                let own = pass(x);
                assert_eq!((pass(x), pass(x)), (own, own), "{seed}: {all:?} en {room}, por {x}");
                // Entero, salvo si es la que ya se veía y se ha pasado de largo a mano.
                assert!(id == shown || own.1 >= 0.0 && own.1 + NARROW <= room, "{seed}: {} no cabe", own.1);
            }
        }
    }

    #[test]
    fn la_que_llega_ocupa_su_sitio() {
        let mut s = Strip::default();
        s.set(&[(1, 100.0), (0, 96.0)], 0, 500.0, 0.0, 0.0);
        s.name(0, 7);
        assert_eq!(still(&s)[1], (7, 100.0, 96.0));
        // Crece desde lo que medía, y no desde nada.
        s.set(&[(1, 100.0), (7, 150.0)], 7, 500.0, 0.0, 0.2);
        assert_eq!((s.places(0.0)[1], still(&s)[1]), ((7, 100.0, 96.0), (7, 100.0, 150.0)));
        // La que no está no cambia de nombre.
        s.name(0, 8);
        assert_eq!(still(&s).iter().map(|t| t.0).collect::<Vec<_>>(), [1, 7]);
    }
}
