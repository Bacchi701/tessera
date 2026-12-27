//! Un mapa de cajas: cada una ocupa lo que le toca de su hueco, y dentro lleva las suyas.

use crate::disk::{Id, Kind};
use crate::ui::RectF;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Las que se dibujan como mucho.
pub const MOST: usize = 300;
/// Lo que ocupa el nombre de una carpeta abierta, encima de lo suyo.
pub const TITLE: f32 = 18.0;
/// De una caja abierta a lo que lleva dentro.
const PAD: f32 = 3.0;
/// Lo que tiene que quedar libre dentro de una carpeta para abrirla.
const ROOM: (f32, f32) = (52.0, 34.0);
/// Una caja con menos superficie no se distingue.
const SPECK: f32 = 40.0;

/// Qué hay en una caja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Folder(Id),
    File(Kind),
    /// Lo que no se vería de tan pequeño, todo junto.
    Rest,
    /// Lo que Windows no deja ver.
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub what: What,
    /// Como en [`crate::disk`].
    pub name: Box<[u8]>,
    pub size: u64,
    pub files: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub rect: RectF,
    pub item: Item,
    /// Dentro de cuál está.
    pub from: Option<usize>,
    pub depth: u8,
    /// Enseña lo que lleva dentro, con su nombre encima.
    pub open: bool,
}

/// Reparte un hueco en rectángulos, uno por tamaño, cada uno con la superficie que le toca y lo más
/// cuadrados posible. Van de mayor a menor. Es el reparto de Bruls, Huizing y Van Wijk («Squarified
/// Treemaps», 2000): se va llenando una tira por el lado corto mientras sus cajas mejoren.
pub fn squares(sizes: &[u64], room: RectF) -> Vec<RectF> {
    let total: f64 = sizes.iter().map(|s| *s as f64).sum();
    let (mut x, mut y, mut w, mut h) = (room.x as f64, room.y as f64, room.w as f64, room.h as f64);
    let k = if total > 0.0 { w * h / total } else { 0.0 };
    let area = |i: usize| sizes[i] as f64 * k;
    let mut out = Vec::with_capacity(sizes.len());
    let mut i = 0;
    while i < sizes.len() {
        // La tira va por el lado corto.
        let (side, column) = (w.min(h), w >= h);
        // Lo alargada que queda la peor caja de una tira que suma `sum`, con su mayor y su menor.
        let worst =
            |sum: f64, most: f64, least: f64| (side * side * most / (sum * sum)).max(sum * sum / (side * side * least));
        let (most, mut sum, mut end) = (area(i), area(i), i + 1);
        while end < sizes.len() && worst(sum + area(end), most, area(end)) <= worst(sum, most, area(end - 1)) {
            sum += area(end);
            end += 1;
        }
        // Lo que no ocupa nada no tiene tira.
        let thick = if side > 0.0 { sum / side } else { 0.0 };
        let mut along = 0.0;
        for n in i..end {
            let long = if thick > 0.0 { area(n) / thick } else { 0.0 };
            let r = if column { (x, y + along, thick, long) } else { (x + along, y, long, thick) };
            out.push(RectF::new(r.0 as f32, r.1 as f32, r.2 as f32, r.3 as f32));
            along += long;
        }
        if column {
            (x, w) = (x + thick, (w - thick).max(0.0));
        } else {
            (y, h) = (y + thick, (h - thick).max(0.0));
        }
        i = end;
    }
    out
}

/// Junta al final lo que no se distinguiría en un hueco con esa superficie, y lo que pase de `most`.
fn gather(mut all: Vec<Item>, area: f32, most: usize) -> Vec<Item> {
    all.retain(|i| i.size > 0);
    all.sort_by_key(|i| Reverse(i.size));
    let total: f64 = all.iter().map(|i| i.size as f64).sum();
    let least = (SPECK as f64 / area.max(1.0) as f64 * total) as u64;
    let seen = all.partition_point(|i| i.size >= least).min(most.saturating_sub(1));
    if all.len() - seen > 1 {
        let few = all.split_off(seen);
        let rest = Item {
            what: What::Rest,
            name: Box::default(),
            size: few.iter().map(|i| i.size).sum(),
            files: few.iter().map(|i| i.files).sum(),
        };
        // En su sitio por tamaño: juntas pueden ocupar más que alguna de las que se ven.
        let at = all.partition_point(|i| i.size >= rest.size);
        all.insert(at, rest);
    }
    all
}

/// El mapa de una carpeta: sus cajas y, mientras quepan, las de dentro. Se abren primero las que más
/// se ven. `inside` da lo que hay en una carpeta. Las de fuera van antes que las de dentro.
pub fn nest(room: RectF, top: Vec<Item>, inside: &mut dyn FnMut(Id) -> Vec<Item>) -> Vec<Cell> {
    let mut cells: Vec<Cell> = vec![];
    // Las que se pueden abrir, por superficie; a igual, la que salió antes.
    let mut closed: BinaryHeap<(u32, Reverse<usize>, Id)> = BinaryHeap::new();
    let mut fill = |cells: &mut Vec<Cell>, room: RectF, all: Vec<Item>, from: Option<usize>| {
        let depth = from.map_or(0, |f| cells[f].depth + 1);
        let all = gather(all, room.area(), MOST - cells.len());
        let sizes: Vec<u64> = all.iter().map(|i| i.size).collect();
        for (rect, item) in squares(&sizes, room).into_iter().zip(all) {
            if let (What::Folder(id), Some(_)) = (item.what, hollow(rect)) {
                closed.push((rect.area() as u32, Reverse(cells.len()), id));
            }
            cells.push(Cell { rect, item, from, depth, open: false });
        }
        // En la siguiente caben al menos dos.
        closed.pop().filter(|_| cells.len() + 2 <= MOST)
    };
    let mut next = fill(&mut cells, room, top, None);
    while let Some((_, Reverse(n), id)) = next {
        let (all, room) = (inside(id), hollow(cells[n].rect).unwrap_or_default());
        cells[n].open = all.iter().any(|i| i.size > 0);
        next = fill(&mut cells, room, all, Some(n));
    }
    cells
}

/// Lo que queda dentro de una caja abierta, si merece la pena abrirla.
fn hollow(r: RectF) -> Option<RectF> {
    let r = RectF::new(r.x + PAD, r.y + TITLE, r.w - 2.0 * PAD, r.h - TITLE - PAD);
    (r.w >= ROOM.0 && r.h >= ROOM.1).then_some(r)
}

/// La caja que hay en un punto: de las que lo contienen, la de más adentro.
pub fn under(cells: &[Cell], x: f32, y: f32) -> Option<usize> {
    cells.iter().rposition(|c| c.rect.contains(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::Kind;

    fn worst(all: &[RectF]) -> f32 {
        all.iter().map(|r| (r.w / r.h).max(r.h / r.w)).fold(1.0, f32::max)
    }

    #[test]
    fn el_reparto_es_el_del_articulo() {
        // El ejemplo de Bruls, Huizing y Van Wijk: 6, 6, 4, 3, 2, 2 y 1 en un hueco de 6 por 4.
        let all = squares(&[6, 6, 4, 3, 2, 2, 1], RectF::new(0.0, 0.0, 6.0, 4.0));
        let near = |r: RectF, to: [f32; 4]| {
            [r.x - to[0], r.y - to[1], r.w - to[2], r.h - to[3]].iter().all(|d| d.abs() < 0.01)
        };
        assert!(near(all[0], [0.0, 0.0, 3.0, 2.0]) && near(all[1], [0.0, 2.0, 3.0, 2.0]), "{all:?}");
        assert!(near(all[2], [3.0, 0.0, 1.714, 2.333]) && near(all[3], [4.714, 0.0, 1.286, 2.333]), "{all:?}");
        assert!(worst(&all) < 3.0, "{all:?}");
    }

    #[test]
    fn llenan_el_hueco_sin_pisarse() {
        let room = RectF::new(10.0, 20.0, 700.0, 430.0);
        let sizes: Vec<u64> = (1..=80).rev().map(|n| n * n * 1000).collect();
        let all = squares(&sizes, room);
        let total: u64 = sizes.iter().sum();
        for (r, s) in all.iter().zip(&sizes) {
            assert!((r.area() - room.area() * *s as f32 / total as f32).abs() < 1.0, "{r:?}");
            assert!(r.x >= room.x - 0.01 && r.right() <= room.right() + 0.01, "{r:?}");
            assert!(r.y >= room.y - 0.01 && r.bottom() <= room.bottom() + 0.01, "{r:?}");
        }
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(a.common(b).is_none_or(|c| c.w < 0.05 || c.h < 0.05), "{a:?} {b:?}");
            }
        }
        assert!(worst(&all[..40]) < 2.0);
    }

    #[test]
    fn sin_nada_que_repartir_no_hay_cajas_raras() {
        let room = RectF::new(0.0, 0.0, 100.0, 50.0);
        assert!(squares(&[], room).is_empty());
        for all in [squares(&[0, 0], room), squares(&[5, 0], room), squares(&[5, 3], RectF::default())] {
            assert_eq!(all.len(), 2);
            assert!(all.iter().all(|r| [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite() && *v >= 0.0)), "{all:?}");
        }
    }

    fn file(name: &str, size: u64) -> Item {
        Item { what: What::File(Kind::of(name.as_bytes())), name: name.as_bytes().into(), size, files: 1 }
    }

    fn folder(id: u32, size: u64) -> Item {
        Item { what: What::Folder(id), name: format!("c{id}").into_bytes().into(), size, files: 10 }
    }

    #[test]
    fn las_carpetas_grandes_se_abren() {
        let room = RectF::new(0.0, 0.0, 800.0, 600.0);
        let mut asked = vec![];
        let cells = nest(room, vec![folder(1, 700), file("a.mp4", 290), folder(2, 10)], &mut |id| {
            asked.push(id);
            if id == 1 { vec![file("b.mp4", 400), folder(3, 300)] } else { vec![file("c.mp4", 300)] }
        });
        // La primera y la que hay dentro; la pequeña no, que no se vería nada en ella.
        assert_eq!(asked, [1, 3]);
        let first = &cells[0];
        assert!(first.open && first.depth == 0 && first.from.is_none());
        let inside: Vec<_> = cells.iter().filter(|c| c.from == Some(0)).collect();
        assert_eq!(inside.len(), 2);
        for c in &inside {
            assert_eq!(c.depth, 1);
            assert!(c.rect.y >= first.rect.y + TITLE && c.rect.bottom() <= first.rect.bottom(), "{c:?}");
            assert!(c.rect.x > first.rect.x && c.rect.right() < first.rect.right(), "{c:?}");
        }
        assert!(cells.iter().any(|c| c.item.what == What::Folder(2) && !c.open));
        // Bajo el puntero está la de más adentro.
        let deep = cells.iter().position(|c| c.depth == 2).unwrap();
        let (x, y) = (cells[deep].rect.x + 1.0, cells[deep].rect.y + 1.0);
        assert_eq!(under(&cells, x, y), Some(deep));
        assert_eq!(under(&cells, -5.0, 3.0), None);
    }

    #[test]
    fn lo_que_no_se_veria_va_junto() {
        let room = RectF::new(0.0, 0.0, 300.0, 200.0);
        let mut all = vec![file("grande", 1_000_000), file("mediano", 400_000)];
        all.extend((0..500).map(|i| file(&format!("p{i}"), 100)));
        let cells = nest(room, all, &mut |_| vec![]);
        assert_eq!(cells.len(), 3);
        let rest = &cells[2].item;
        assert_eq!((&rest.what, rest.size, rest.files), (&What::Rest, 50_000, 500));
        // Uno solo se queda como es.
        let cells = nest(room, vec![file("grande", 1_000_000), file("suelto", 1)], &mut |_| vec![]);
        assert!(cells.iter().all(|c| c.item.what != What::Rest));
    }

    #[test]
    fn nunca_hay_demasiadas() {
        let room = RectF::new(0.0, 0.0, 4000.0, 2000.0);
        let mut next = 1000;
        let top = (0..50).map(|i| folder(i, 1000 - i as u64)).collect();
        let cells = nest(room, top, &mut |_| {
            next += 40;
            (next..next + 40).map(|i| folder(i, 100)).collect()
        });
        assert!((200..=MOST).contains(&cells.len()), "{}", cells.len());
        // Se abren primero las más grandes: a las de arriba les toca a todas.
        assert!(cells.iter().filter(|c| c.depth == 0).take(5).all(|c| c.open));
    }
}
