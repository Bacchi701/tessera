//! A qué elemento lleva cada flecha del teclado cuando lo que hay no es una lista: botones en
//! columnas, con otro más pequeño dentro, y barras que van de lado a lado.

use crate::geom::Dir;
use crate::ui::{RectF, Scene};

/// Por dónde se va moviendo el teclado. Al subir o bajar se conserva la columna, aunque por medio
/// haya algo que ocupe todo el ancho.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walk {
    column: Option<f32>,
}

impl Walk {
    /// El que toca desde `from`, si hay algo por ese lado.
    pub fn go(&mut self, places: &[RectF], from: usize, to: Dir) -> Option<usize> {
        let a = places.get(from)?;
        let (x, _) = middle(a);
        let others = places.iter().enumerate().filter(|(i, _)| *i != from);
        if matches!(to, Dir::Left | Dir::Right) {
            self.column = None;
            let ahead = |r: &RectF| if to == Dir::Right { middle(r).0 - x } else { x - middle(r).0 };
            // Al lado es a su altura.
            let beside = |r: &RectF| r.bottom().min(a.bottom()) - r.y.max(a.y) >= r.h.min(a.h) / 2.0;
            let all = others.map(|(i, r)| (i, r, ahead(r))).filter(|(_, r, by)| *by > 0.5 && beside(r));
            return all.min_by(|a, b| a.2.total_cmp(&b.2)).map(|f| f.0);
        }
        let column = *self.column.get_or_insert(x);
        let ahead = |r: &RectF| match to {
            Dir::Down => (middle(r).1 > a.bottom()).then(|| r.y - a.bottom()),
            _ => (middle(r).1 < a.y).then(|| a.y - r.bottom()),
        };
        let all: Vec<_> = others.filter_map(|(i, r)| Some((i, r, ahead(r)?))).collect();
        // De la fila más cercana, el que está en la columna; de los que la tocan, el más centrado.
        let row = all.iter().min_by(|a, b| a.2.total_cmp(&b.2))?.1;
        let off = |r: &RectF| ((r.x - column).max(column - r.right()).max(0.0), (middle(r).0 - column).abs());
        let row = all.iter().filter(|(_, r, _)| (row.y..=row.bottom()).contains(&middle(r).1));
        let best =
            row.map(|(i, r, _)| (*i, off(r))).min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        best.map(|b| b.0)
    }
}

/// Dónde está cada elemento de un dibujo como si se viera entero: lo que esconde una lista que se
/// desplaza empuja hacia abajo lo que hay detrás de ella.
pub fn spread(s: &Scene) -> Vec<RectF> {
    let list = s.hits.iter().find_map(|h| h.within);
    let below = |r: &RectF| list.filter(|l| r.y >= l.clip.bottom()).map_or(0.0, |l| (l.long - l.clip.h).max(0.0));
    let place = |r: RectF, by| RectF { y: r.y + by, ..r };
    s.hits.iter().map(|h| place(h.rect, if h.within.is_some() { 0.0 } else { below(&h.rect) })).collect()
}

fn middle(r: &RectF) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Dir::*;

    /// Dos columnas de botones, cada uno con su flecha dentro, una barra de lado a lado con un botón
    /// a cada lado, y otros dos.
    fn places() -> Vec<RectF> {
        let mut all = vec![];
        for row in 0..2 {
            for column in 0..2 {
                let b = RectF::new(18.0 + column as f32 * 167.0, 18.0 + row as f32 * 62.0, 157.0, 52.0);
                all.extend([b, RectF::new(b.right() - 30.0, b.y, 30.0, b.h)]);
            }
        }
        all.push(RectF::new(18.0, 146.0, 36.0, 36.0));
        all.push(RectF::new(64.0, 146.0, 230.0, 36.0));
        all.push(RectF::new(306.0, 146.0, 36.0, 36.0));
        all.extend([RectF::new(18.0, 194.0, 157.0, 46.0), RectF::new(185.0, 194.0, 157.0, 46.0)]);
        all
    }

    #[test]
    fn lo_que_esconde_una_lista_tambien_cuenta() {
        use crate::command::Command;
        use crate::ui::Scroll;
        let mut s = Scene::default();
        s.click(RectF::new(0.0, 0.0, 100.0, 30.0), 0.0, Command::Retile);
        s.list(Scroll { clip: RectF::new(0.0, 40.0, 100.0, 100.0), by: 50.0, long: 300.0 });
        (0..6).for_each(|i| s.click(RectF::new(0.0, 40.0 + 50.0 * i as f32, 100.0, 50.0), 0.0, Command::Pick(i)));
        s.end_list(Default::default());
        s.click(RectF::new(0.0, 150.0, 100.0, 30.0), 0.0, Command::Reload);
        let all = spread(&s);
        let tops: Vec<f32> = all.iter().map(|r| r.y).collect();
        // Después de la lista va su marca, que está a su altura.
        assert_eq!(tops, [0.0, 40.0, 90.0, 140.0, 190.0, 240.0, 290.0, 40.0, 350.0]);
        // Con las flechas se pasa por todos.
        let spots: Vec<RectF> = [&all[..7], &all[8..]].concat();
        let (mut w, mut at) = (Walk::default(), 0);
        for next in 1..8 {
            at = w.go(&spots, at, Down).unwrap();
            assert_eq!(at, next);
        }
        assert_eq!(w.go(&spots, at, Down), None);
    }

    /// Los sitios por los que se pasa con esas teclas.
    fn walk(from: usize, keys: &[Dir]) -> Vec<Option<usize>> {
        let (mut w, mut at) = (Walk::default(), from);
        let mut step = |to: &Dir| {
            let next = w.go(&places(), at, *to);
            at = next.unwrap_or(at);
            next
        };
        keys.iter().map(&mut step).collect()
    }

    #[test]
    fn a_los_lados_se_pasa_por_la_flecha_de_cada_boton() {
        assert_eq!(walk(0, &[Right, Right, Right, Right]), [Some(1), Some(2), Some(3), None]);
        assert_eq!(walk(3, &[Left, Left, Left, Left]), [Some(2), Some(1), Some(0), None]);
        assert_eq!(walk(8, &[Right, Right, Right, Left]), [Some(9), Some(10), None, Some(9)]);
        assert_eq!(walk(11, &[Left, Right, Right]), [None, Some(12), None]);
    }

    #[test]
    fn al_subir_y_bajar_se_sigue_en_la_misma_columna() {
        assert_eq!(walk(0, &[Down, Down, Down, Down]), [Some(4), Some(9), Some(11), None]);
        let back = [Some(6), Some(9), Some(12), Some(9), Some(6), Some(2), None];
        assert_eq!(walk(2, &[Down, Down, Down, Up, Up, Up, Up]), back);
        // La flecha de un botón baja a la del siguiente.
        assert_eq!(walk(1, &[Down, Down]), [Some(5), Some(9)]);
        // Moverse a un lado olvida la columna.
        assert_eq!(walk(2, &[Down, Down, Left, Down]), [Some(6), Some(9), Some(8), Some(11)]);
    }
}
