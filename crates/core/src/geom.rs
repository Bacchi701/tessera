use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn covers(&self, o: &Rect) -> bool {
        self.x <= o.x && self.y <= o.y && self.right() >= o.right() && self.bottom() >= o.bottom()
    }
    /// La parte que comparten, si la hay.
    pub fn overlap(&self, o: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (w, h) = (self.right().min(o.right()) - x, self.bottom().min(o.bottom()) - y);
        (w > 0 && h > 0).then_some(Rect::new(x, y, w, h))
    }
    /// El rectángulo más pequeño que contiene a los dos.
    pub fn join(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    /// Si alguna esquina sigue donde estaba. Al tirar de un borde de una ventana siempre queda
    /// una; al moverla entera, ninguna.
    pub fn keeps_corner(&self, now: &Rect) -> bool {
        let same = |a: i32, b: i32| (a - b).abs() <= 4;
        (same(self.x, now.x) || same(self.right(), now.right()))
            && (same(self.y, now.y) || same(self.bottom(), now.bottom()))
    }
    /// Se aparta en escalera de otros que ya estén en su sitio, sin salirse de `area`.
    pub fn apart(&self, others: &[Rect], by: i32, area: Rect) -> Rect {
        let taken = |r: &Rect| others.iter().any(|o| (o.x - r.x).abs() < by / 2 && (o.y - r.y).abs() < by / 2);
        let mut at = *self;
        // Más vueltas que ventanas no hacen falta: en alguna ya hay sitio.
        for _ in others {
            if !taken(&at) {
                break;
            }
            let next = Rect { x: at.x + by, y: at.y + by, ..at };
            at = if area.covers(&next) { next } else { Rect { x: area.x, y: area.y, ..at } };
        }
        at
    }
    /// Amplía el rectángulo por cada lado.
    pub fn grow(&self, by: i32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2 * by, self.h + 2 * by)
    }
    /// Reduce el rectángulo por cada lado sin llegar nunca a tamaño nulo.
    pub fn inset(&self, by: i32) -> Rect {
        let by = by.max(0);
        let dx = by.min((self.w - 1).max(0) / 2);
        let dy = by.min((self.h - 1).max(0) / 2);
        Rect::new(self.x + dx, self.y + dy, self.w - 2 * dx, self.h - 2 * dy)
    }
    /// Divide en dos partes dejando `gap` entre ambas.
    pub fn split(&self, vertical_cut: bool, ratio: f32, gap: i32) -> (Rect, Rect) {
        let total = if vertical_cut { self.w } else { self.h };
        let gap = gap.clamp(0, (total - 2).max(0));
        let usable = total - gap;
        let first = ((usable as f32 * ratio).round() as i32).clamp(1.min(usable), (usable - 1).max(1));
        let second = (usable - first).max(1);
        if vertical_cut {
            (Rect::new(self.x, self.y, first, self.h), Rect::new(self.x + first + gap, self.y, second, self.h))
        } else {
            (Rect::new(self.x, self.y, self.w, first), Rect::new(self.x, self.y + first + gap, self.w, second))
        }
    }
}

/// Dónde se pide que salga una ventana: con el puntero encima de lo que traía cogido.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    /// El puntero, en la pantalla.
    pub at: (i32, i32),
    /// A cuánto de la esquina de la ventana tiene que quedar, en puntos.
    pub hold: (f32, f32),
    /// Lo que mide la ventana, en puntos.
    pub size: (f32, f32),
}

impl Spot {
    /// La ventana, sin marco. Cabe entera en `work`, también la barra de título, que va por encima y mide `bar`.
    pub fn place(&self, work: Rect, scale: f32, bar: i32) -> Rect {
        let px = |v: f32| (v * scale).round() as i32;
        let (w, h) = (px(self.size.0).min(work.w), px(self.size.1).min(work.h - bar));
        let x = (self.at.0 - px(self.hold.0)).min(work.right() - w).max(work.x);
        let y = (self.at.1 - px(self.hold.1)).min(work.bottom() - h).max(work.y + bar);
        Rect::new(x, y, w, h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Elige el rectángulo más cercano en una dirección. Prefiere los que comparten
/// franja con el origen, que es lo que se espera al moverse con el teclado.
pub fn neighbor(from: Rect, dir: Dir, others: &[Rect]) -> Option<usize> {
    let (cx, cy) = from.center();
    others
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (ox, oy) = r.center();
            let (ahead, side, overlap) = match dir {
                Dir::Left => (cx - ox, (cy - oy).abs(), r.y < from.bottom() && r.bottom() > from.y),
                Dir::Right => (ox - cx, (cy - oy).abs(), r.y < from.bottom() && r.bottom() > from.y),
                Dir::Up => (cy - oy, (cx - ox).abs(), r.x < from.right() && r.right() > from.x),
                Dir::Down => (oy - cy, (cx - ox).abs(), r.x < from.right() && r.right() > from.x),
            };
            (ahead > 0).then_some((!overlap, ahead as i64 + 2 * side as i64, i))
        })
        .min()
        .map(|(_, _, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_conserva_el_total() {
        let r = Rect::new(10, 20, 101, 50);
        let (a, b) = r.split(true, 0.5, 8);
        assert_eq!(a.w + b.w + 8, 101);
        assert_eq!(b.right(), r.right());
    }

    #[test]
    fn vecino_prefiere_la_misma_franja() {
        let from = Rect::new(0, 0, 100, 100);
        let recta = Rect::new(300, 0, 100, 100);
        let diagonal = Rect::new(110, 200, 100, 100);
        assert_eq!(neighbor(from, Dir::Right, &[diagonal, recta]), Some(1));
        assert_eq!(neighbor(from, Dir::Left, &[diagonal, recta]), None);
    }

    #[test]
    fn juntar_dos_zonas_las_tapa_a_las_dos() {
        let (a, b) = (Rect::new(10, 20, 30, 40), Rect::new(-5, 50, 20, 30));
        assert_eq!(a.join(&b), Rect::new(-5, 20, 45, 60));
        assert_eq!(b.join(&a), a.join(&b));
        assert_eq!(a.join(&Rect::new(12, 22, 3, 3)), a);
    }

    #[test]
    fn una_ventana_donde_la_sueltan() {
        let work = Rect::new(0, 0, 1000, 700);
        let spot = |at| Spot { at, hold: (50.0, 20.0), size: (400.0, 300.0) };
        // El puntero queda encima de lo mismo que se traía cogido.
        assert_eq!(spot((300, 200)).place(work, 1.0, 31), Rect::new(250, 180, 400, 300));
        assert_eq!(spot((300, 200)).place(work, 1.5, 46), Rect::new(225, 170, 600, 450));
        // Entera en la pantalla, con su barra de título, que va por encima.
        assert_eq!(spot((10, 5)).place(work, 1.0, 31), Rect::new(0, 31, 400, 300));
        assert_eq!(spot((990, 695)).place(work, 1.0, 31), Rect::new(600, 400, 400, 300));
        // En otra pantalla, que puede estar a la izquierda de la principal y tener una barra arriba.
        let left = Rect::new(-1280, 40, 1280, 984);
        assert_eq!(spot((-1275, 50)).place(left, 1.0, 31), Rect::new(-1280, 71, 400, 300));
        // Si no cabe, lo que quepa.
        let wide = Spot { size: (2000.0, 1500.0), ..spot((300, 200)) };
        assert_eq!(wide.place(work, 1.0, 31), Rect::new(0, 31, 1000, 669));
    }

    #[test]
    fn una_ventana_igual_que_otra_sale_a_un_lado() {
        let area = Rect::new(0, 0, 1000, 700);
        let at = Rect::new(100, 80, 600, 400);
        assert_eq!(at.apart(&[], 32, area), at);
        assert_eq!(at.apart(&[Rect::new(300, 80, 600, 400)], 32, area), at, "la otra está en otro sitio");
        let second = at.apart(&[at], 32, area);
        assert_eq!(second, Rect::new(132, 112, 600, 400));
        assert_eq!(at.apart(&[second, at], 32, area), Rect::new(164, 144, 600, 400));
        // Al llegar al borde vuelve a empezar arriba a la izquierda, y acaba siempre.
        let mut all = vec![at];
        for _ in 0..40 {
            let next = at.apart(&all, 32, area);
            assert!(area.covers(&next), "{next:?}");
            all.push(next);
        }
        // Tan grande como la pantalla no tiene a dónde apartarse.
        assert_eq!(area.apart(&[area], 32, area), area);
    }

    #[test]
    fn tirar_de_un_borde_no_es_mover() {
        let r = Rect::new(10, 40, 500, 300);
        // Cada borde y cada esquina, hacia fuera y hacia dentro.
        for by in [-90, 0, 90] {
            for (l, t, rr, b) in [(1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1), (1, 1, 0, 0), (0, 0, 1, 1)] {
                let now = Rect::new(r.x + l * by, r.y + t * by, r.w + (rr - l) * by, r.h + (b - t) * by);
                assert!(r.keeps_corner(&now), "{now:?}");
            }
        }
        // En línea recta y en diagonal.
        for (x, y) in [(400, 0), (0, 300), (200, -30)] {
            assert!(!r.keeps_corner(&Rect::new(r.x + x, r.y + y, r.w, r.h)), "{x} {y}");
        }
        // Al pasar a otro monitor cambia también de tamaño.
        assert!(!r.keeps_corner(&Rect::new(1930, 60, 750, 450)));
    }

    #[test]
    fn lo_que_comparten() {
        let r = Rect::new(-10, 0, 100, 50);
        assert_eq!(r.overlap(&Rect::new(40, 20, 100, 100)), Some(Rect::new(40, 20, 50, 30)));
        assert_eq!(r.overlap(&Rect::new(0, 10, 5, 5)), Some(Rect::new(0, 10, 5, 5)));
        // Tocarse por un borde no es compartir nada.
        assert_eq!(r.overlap(&Rect::new(90, 0, 10, 10)), None);
        assert_eq!(r.overlap(&Rect::new(0, 50, 10, 10)), None);
        assert_eq!(r.grow(5), Rect::new(-15, -5, 110, 60));
    }

    #[test]
    fn inset_no_colapsa() {
        let r = Rect::new(0, 0, 5, 5).inset(100);
        assert!(r.w > 0 && r.h > 0);
    }
}
