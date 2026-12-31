//! Moverse con el teclado por un panel: a qué elemento lleva cada flecha cuando lo que hay no es una
//! lista, sino botones en columnas, con otro más pequeño dentro, y barras que van de lado a lado.

use crate::center::Dial;
use crate::geom::Dir;
use crate::ui::{Hit, RectF, Scene};

/// Una tecla, por lo que hace en un panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Go(Dir),
    /// Lo que va después y lo que va antes.
    Next,
    Previous,
    /// Pulsar lo marcado, y abrir su menú.
    Act,
    More,
    Escape,
    Back,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Un elemento de los que se marcan: dónde está, como si el panel se viera entero, y el hueco de la
/// lista en la que va, si va en una.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    dial: Dial,
    rect: RectF,
    clip: Option<RectF>,
}

/// Lo que tiene marcado el teclado, y todo lo que puede marcar según el último dibujo. También, lo que se
/// está pulsando con el ratón.
#[derive(Default)]
pub struct Hand {
    pub on: Option<Dial>,
    pub(crate) pressed: Option<Dial>,
    /// Dónde estaba el puntero, en la pantalla.
    pointer: Option<(i32, i32)>,
    spots: Vec<Spot>,
    walk: Walk,
}

/// Lo que hay en un punto de un dibujo.
pub(crate) fn under(s: &Scene, at: (f32, f32)) -> Option<Dial> {
    s.hits[s.at(at.0, at.1)?].dial()
}

impl Hand {
    /// Lo que se marca y lo que se pulsa siguen siendo lo mismo aunque cambie de nombre.
    pub(crate) fn follow(&mut self, to: impl Fn(Dial) -> Option<Dial>) {
        self.on = self.on.and_then(&to);
        self.pressed = self.pressed.and_then(to);
    }

    /// El puntero está ahí. Devuelve si por eso deja de verse la marca: Windows también lo cuenta cuando
    /// no se ha movido.
    pub(crate) fn moved(&mut self, to: (i32, i32)) -> bool {
        let was = self.pointer.replace(to);
        was.is_some_and(|w| w != to) && self.leave()
    }

    /// Lo que hay para marcar en un dibujo.
    pub fn learn(&mut self, s: &Scene) {
        let spot = |(h, rect): (&Hit, RectF)| Some(Spot { dial: h.dial()?, rect, clip: h.within.map(|l| l.clip) });
        self.spots = s.hits.iter().zip(spread(s)).filter_map(spot).collect();
    }

    /// Lo que mueve una tecla. La primera marca lo primero. Devuelve entre qué alturas de la lista
    /// está lo marcado, si es de una, para que se vea.
    pub fn go(&mut self, k: Key) -> Option<(f32, f32)> {
        let last = self.spots.len().checked_sub(1)?;
        let at = self.on.and_then(|d| self.spots.iter().position(|s| s.dial == d));
        let to = match (k, at) {
            (Key::Go(to), Some(i)) => {
                let places: Vec<RectF> = self.spots.iter().map(|s| s.rect).collect();
                let next = self.walk.go(&places, i, to).unwrap_or(i);
                return self.mark(next);
            }
            (Key::Next, Some(i)) if i < last => i + 1,
            (Key::Previous, Some(i)) if i > 0 => i - 1,
            (Key::Previous | Key::End, _) => last,
            (Key::Next | Key::Home, _) | (_, None) => 0,
            (_, Some(i)) => i,
        };
        self.walk = Walk::default();
        self.mark(to)
    }

    fn mark(&mut self, i: usize) -> Option<(f32, f32)> {
        self.on = Some(self.spots.get(i)?.dial);
        self.place()
    }

    /// Entre qué alturas de la lista está lo marcado, si es de una.
    pub fn place(&self) -> Option<(f32, f32)> {
        let i = self.spots.iter().position(|s| Some(s.dial) == self.on)?;
        let s = &self.spots[i];
        let clip = s.clip?;
        // Al llegar a una punta se ve también lo que no se puede marcar, como los títulos.
        let listed = |all: &[Spot]| all.iter().any(|s| s.clip.is_some());
        let top = if listed(&self.spots[..i]) { s.rect.y - clip.y } else { 0.0 };
        let bottom = if listed(&self.spots[i + 1..]) { s.rect.bottom() - clip.y } else { f32::INFINITY };
        Some((top, bottom))
    }

    /// Se usa el ratón: deja de verse la marca. Devuelve si la había.
    pub fn leave(&mut self) -> bool {
        self.walk = Walk::default();
        self.on.take().is_some()
    }
}

/// Por dónde se va moviendo el teclado. Al subir o bajar se conserva la columna, aunque por medio
/// haya algo que ocupe todo el ancho.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Walk {
    column: Option<f32>,
}

impl Walk {
    /// El que toca desde `from`, si hay algo por ese lado.
    fn go(&mut self, places: &[RectF], from: usize, to: Dir) -> Option<usize> {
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
fn spread(s: &Scene) -> Vec<RectF> {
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
    use crate::command::Command;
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

    /// Tres botones encima de una lista de cuatro, que se ve de dos en dos, y otro debajo.
    fn hand() -> Hand {
        use crate::center::Tile;
        use crate::ui::Scroll;
        let mut s = Scene::default();
        let dial = |i: usize| Command::Dial(Dial::Voice(i));
        s.click(RectF::new(0.0, 0.0, 40.0, 30.0), 0.0, Command::Dial(Dial::Back));
        s.click(RectF::new(60.0, 0.0, 40.0, 30.0), 0.0, Command::Dial(Dial::Mute));
        s.click(RectF::new(110.0, 0.0, 40.0, 30.0), 0.0, Command::Reload);
        s.list(Scroll { clip: RectF::new(0.0, 40.0, 100.0, 100.0), by: 0.0, long: 240.0 });
        (0..4).for_each(|i| s.click(RectF::new(0.0, 60.0 + 50.0 * i as f32, 100.0, 50.0), 0.0, dial(i)));
        s.end_list(Default::default());
        s.click(RectF::new(0.0, 150.0, 40.0, 30.0), 0.0, Command::Dial(Dial::Tile(Tile::Dark)));
        s.click(RectF::new(60.0, 150.0, 40.0, 30.0), 0.0, Command::Dial(Dial::Settings));
        let mut h = Hand::default();
        h.learn(&s);
        h
    }

    #[test]
    fn el_tabulador_va_de_uno_en_uno_y_da_la_vuelta() {
        let mut h = hand();
        let mut go = |k| {
            let seen = h.go(k);
            (h.on.unwrap(), seen)
        };
        // Lo que no es del panel no se marca.
        assert_eq!(go(Key::Next), (Dial::Back, None));
        assert_eq!(go(Key::Next), (Dial::Mute, None));
        assert_eq!(go(Key::Previous), (Dial::Back, None));
        assert_eq!(go(Key::Previous), (Dial::Settings, None));
        assert_eq!(go(Key::Next), (Dial::Back, None));
        assert_eq!(go(Key::End), (Dial::Settings, None));
        assert_eq!(go(Key::Home), (Dial::Back, None));
        // De la lista dice qué trozo tiene que verse: en las puntas, hasta el final.
        go(Key::Next);
        assert_eq!(go(Key::Next), (Dial::Voice(0), Some((0.0, 70.0))));
        assert_eq!(go(Key::Next), (Dial::Voice(1), Some((70.0, 120.0))));
        go(Key::Next);
        assert_eq!(go(Key::Next), (Dial::Voice(3), Some((170.0, f32::INFINITY))));
    }

    #[test]
    fn el_tabulador_y_el_raton_olvidan_la_columna() {
        let (up, down) = (Key::Go(Up), Key::Go(Down));
        let at = |keys: &[Key], leave: bool| {
            let mut h = hand();
            h.on = Some(Dial::Settings);
            keys.iter().for_each(|k| _ = h.go(*k));
            if leave {
                assert!(h.leave());
                h.on = Some(Dial::Voice(0));
            }
            h.go(up);
            h.on.unwrap()
        };
        // Desde el botón de la derecha se vuelve a la derecha, salvo que en medio se use otra cosa.
        assert_eq!(at(&[up, up, up, up], false), Dial::Mute);
        assert_eq!(at(&[up, up, up, up, Key::Next, Key::Previous], false), Dial::Back);
        assert_eq!(at(&[up, up, up, up, down, up], false), Dial::Mute);
        assert_eq!(at(&[up, up, up, up], true), Dial::Back);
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
