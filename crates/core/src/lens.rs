//! El vidrio líquido: qué ventanas se ven a través de él y cómo dobla lo que hay detrás.

use crate::geom::Rect;
use std::cmp::Ordering;

/// Un tramo de un lado del vidrio: dónde cae y qué tramo de lo de detrás enseña, en píxeles
/// desde la esquina.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub at: (f32, f32),
    pub of: (f32, f32),
}

impl Span {
    pub fn width(&self) -> f32 {
        self.at.1 - self.at.0
    }

    /// Cuánto hay que encoger lo de detrás, y dónde ponerlo desde el principio del tramo, para
    /// que lo que enseña caiga justo dentro.
    pub fn fit(&self) -> (f32, f32) {
        let of = self.of.1 - self.of.0;
        let scale = if of > 0.0 && self.width() > 0.0 { self.width() / of } else { 1.0 };
        (scale, -self.of.0 * scale)
    }
}

/// Por dónde se corta la curva de cada borde: más cerca del canto, donde dobla más deprisa.
const CUTS: [f32; 2] = [0.25, 1.0];
/// En cuántos tramos se parte cada lado.
pub const SPANS: usize = 2 * CUTS.len() + 1;

/// Reparte un lado de `n` píxeles. Los `bevel` de cada borde son curvos y enseñan, encogido,
/// también lo que hay hasta `bend` más allá, por el principio y por el final, como el canto de
/// una lente. El centro es plano.
pub fn spans(n: f32, bevel: f32, bend: [f32; 2]) -> [Span; SPANS] {
    // En un trozo muy pequeño no caben los dos bordes enteros.
    let bevel = bevel.round().min((n / 2.0).floor()).max(0.0);
    let from = |t: f32, bend: f32| {
        let u = 1.0 - t / bevel.max(1.0);
        t - bend * (1.0 - (1.0 - u * u).max(0.0).sqrt())
    };
    // En píxeles enteros, para que los tramos no se pisen ni dejen un hilo entre ellos.
    let cut = |i: usize| if i == 0 { 0.0 } else { (bevel * CUTS[i - 1]).round() };
    let edge =
        |i: usize, bend: f32| Span { at: (cut(i), cut(i + 1)), of: (from(cut(i), bend), from(cut(i + 1), bend)) };
    std::array::from_fn(|i| match i.cmp(&CUTS.len()) {
        Ordering::Less => edge(i, bend[0]),
        Ordering::Equal => Span { at: (bevel, n - bevel), of: (bevel, n - bevel) },
        Ordering::Greater => {
            let s = edge(SPANS - 1 - i, bend[1]);
            Span { at: (n - s.at.1, n - s.at.0), of: (n - s.of.1, n - s.of.0) }
        }
    })
}

/// Lo que puede doblar por cada extremo un lado de `n` que empieza en `at`, sin pasar de `most`:
/// más allá de la pantalla, que va de `from` a `to`, no hay nada que enseñar.
pub fn room(at: f32, n: f32, (from, to): (f32, f32), most: f32) -> [f32; 2] {
    [at - from, to - at - n].map(|r| r.clamp(0.0, most))
}

/// Decide qué ventanas se ven a través del vidrio. Se le va contando lo que hay en la pantalla,
/// de lo más alto a lo más bajo.
#[derive(Default)]
pub struct Through {
    /// Cada vidrio, y hasta dónde puede moverse sin volver a mirar.
    panes: Vec<(Rect, Rect)>,
    solid: Vec<Rect>,
    /// Las que solo están al lado de alguno. Si se pone encima de una de ellas, hay que volver a mirar.
    pub beside: Vec<Rect>,
    /// Alguna no se ve solo porque la tapa otra: si esa se mueve, hay que volver a mirar.
    pub covered: bool,
}

impl Through {
    /// Un vidrio, lo que ocupa y hasta dónde puede moverse.
    pub fn pane(&mut self, at: Rect, area: Rect) {
        self.panes.push((at, area));
    }

    /// Una ventana y la parte de ella que tapa del todo lo de debajo. Devuelve si se ve a través
    /// de algún vidrio de los que tiene encima. La que solo está al lado, no, aunque el vidrio doble lo que hay un
    /// poco más allá de su borde: con cualquier cosa que se moviera en ella habría que calcularlo entero.
    pub fn window(&mut self, at: Rect, solid: Option<Rect>) -> bool {
        let near = self.panes.iter().filter_map(|(pane, area)| Some((pane, area.overlap(&at)?)));
        let (behind, beside): (Vec<_>, Vec<_>) = near.partition(|(pane, _)| pane.overlap(&at).is_some());
        if behind.is_empty() {
            self.beside.extend(beside.first().map(|_| at));
            return false;
        }
        let mut parts = behind.into_iter().map(|(_, part)| part);
        let seen = parts.any(|p| !self.solid.iter().any(|s| s.covers(&p)));
        if seen {
            self.solid.extend(solid);
        } else {
            self.covered = true;
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_tramos_cubren_el_lado_sin_huecos() {
        for (n, bevel) in [(400.0, 16.0), (36.0, 12.6), (120.0, 24.0), (1920.0, 32.0)] {
            let bend = 1.9 * bevel;
            let s = spans(n, bevel, [bend, 5.0]);
            assert_eq!((s[0].at.0, s[SPANS - 1].at.1), (0.0, n));
            // De un extremo a otro enseña lo que hay hasta `bend` más allá.
            assert_eq!((s[0].of.0, s[SPANS - 1].of.1), (-bend, n + 5.0));
            for w in s.windows(2) {
                assert_eq!(w[0].at.1, w[1].at.0, "{s:?}");
                assert!((w[0].of.1 - w[1].of.0).abs() < 1e-3, "{s:?}");
            }
            for x in s.iter().flat_map(|s| [s.at.0, s.at.1]) {
                assert_eq!(x, x.round(), "píxeles enteros: {s:?}");
            }
        }
    }

    #[test]
    fn el_centro_va_tal_cual_y_los_bordes_encogen_mas_cuanto_mas_fuera() {
        let s = spans(400.0, 16.0, [30.0; 2]);
        let scale = |i: usize| s[i].fit().0;
        assert_eq!(s[2].fit(), (1.0, -16.0));
        assert!(scale(0) < scale(1) && scale(1) < 1.0, "{s:?}");
        // Igual por los dos lados.
        assert!((scale(0) - scale(4)).abs() < 1e-3 && (scale(1) - scale(3)).abs() < 1e-3);
        for s in s {
            // Lo que enseña cada tramo cae justo dentro de él.
            let (scale, shift) = s.fit();
            assert!((s.of.0 * scale + shift).abs() < 1e-3);
            assert!((s.of.1 * scale + shift - s.width()).abs() < 1e-2);
        }
    }

    #[test]
    fn en_un_trozo_diminuto_no_hay_tramos_al_reves() {
        for n in 1..60 {
            for bevel in [0.0, 0.4, 1.0, 5.0, 16.0, 40.0] {
                let s = spans(n as f32, bevel, [30.0; 2]);
                assert!(s.iter().all(|s| s.width() >= 0.0 && s.of.1 >= s.of.0), "{n} {bevel}: {s:?}");
                assert!(s.iter().all(|s| s.fit().0 > 0.0 && s.fit().0 <= 1.0), "{n} {bevel}: {s:?}");
                assert_eq!(s.iter().map(Span::width).sum::<f32>(), n as f32);
            }
        }
    }

    #[test]
    fn no_se_asoma_fuera_de_la_pantalla() {
        // Una barra a 8 píxeles del borde de abajo y a 60 del de la izquierda.
        assert_eq!(room(1032.0, 40.0, (0.0, 1080.0), 30.0), [30.0, 8.0]);
        assert_eq!(room(60.0, 1860.0, (0.0, 1920.0), 30.0), [30.0, 0.0]);
        // Escondiéndose, con una parte ya fuera; y en la pantalla de la izquierda.
        assert_eq!(room(1060.0, 40.0, (0.0, 1080.0), 30.0), [30.0, 0.0]);
        assert_eq!(room(-1910.0, 100.0, (-1920.0, 0.0), 30.0), [10.0, 30.0]);
        // Por donde no dobla, enseña lo que tiene detrás tal cual.
        let s = spans(40.0, 16.0, [30.0, 0.0]);
        assert!(s[0].fit().0 < 0.5 && s[SPANS - 1].fit().0 == 1.0, "{s:?}");
    }

    const BAR: Rect = Rect::new(0, 1040, 1920, 40);

    #[test]
    fn solo_se_ve_lo_que_hay_debajo_de_un_vidrio() {
        let mut t = Through::default();
        // Lo que está por encima del vidrio no se ve a través de él.
        assert!(!t.window(Rect::new(0, 900, 500, 180), None));
        t.pane(BAR, BAR);
        assert!(!t.window(Rect::new(0, 0, 1920, 1040), None), "llega justo hasta la barra");
        assert!(t.window(Rect::new(100, 800, 500, 260), None));
        assert!(!t.covered);
    }

    #[test]
    fn lo_que_solo_esta_al_lado_no_se_ve() {
        let mut t = Through::default();
        let notes = Rect::new(600, 100, 600, 800);
        t.pane(notes, notes.grow(48));
        // Dos ventanas repartidas, con su hueco, y una lejos.
        let call = Rect::new(8, 100, 584, 800);
        assert!(!t.window(call, Some(call)));
        assert!(!t.window(Rect::new(1300, 100, 600, 800), None));
        assert_eq!(t.beside, [call]);
        assert!(!t.covered);
        // La que asoma por debajo sí, aunque sea un píxel, y se cuenta con que el vidrio puede moverse un poco.
        let low = Rect::new(8, 899, 1900, 100);
        assert!(t.window(low, None));
        assert!(t.window(notes, Some(notes)));
        assert!(t.window(Rect::new(560, 90, 700, 850), None), "asoma por los lados si el vidrio se mueve");
        assert_eq!(t.beside, [call]);
    }

    #[test]
    fn lo_que_tapa_otra_no_se_ve() {
        let mut t = Through::default();
        t.pane(BAR, BAR);
        let whole = Rect::new(0, 0, 1920, 1080);
        let above = Rect::new(100, 800, 500, 280);
        assert!(t.window(above, Some(above.inset(8))));
        // Asoma por las esquinas redondas de la de encima.
        assert!(t.window(above, Some(above)));
        assert!(!t.window(above.inset(1), Some(above)));
        assert!(t.covered);
        assert!(t.window(whole, Some(whole)), "se ve por los lados");
        assert!(!t.window(whole, Some(whole)));
        // La que no toca ningún vidrio no cuenta como tapada.
        let mut t = Through::default();
        t.pane(BAR, BAR);
        assert!(!t.window(Rect::new(0, 0, 100, 100), None));
        assert!(!t.covered);
    }

    #[test]
    fn con_dos_vidrios_basta_con_que_se_vea_por_uno() {
        let menu = Rect::new(700, 200, 300, 400);
        let mut t = Through::default();
        t.pane(menu, menu);
        t.pane(BAR, BAR);
        let front = Rect::new(600, 100, 600, 600);
        assert!(t.window(front, Some(front)));
        // Detrás del menú la tapa la de delante, pero llega hasta la barra.
        assert!(t.window(Rect::new(600, 100, 600, 980), None));
        assert!(!t.window(Rect::new(650, 150, 400, 500), None));
    }
}
