use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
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
            (
                Rect::new(self.x, self.y, first, self.h),
                Rect::new(self.x + first + gap, self.y, second, self.h),
            )
        } else {
            (
                Rect::new(self.x, self.y, self.w, first),
                Rect::new(self.x, self.y + first + gap, self.w, second),
            )
        }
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
    fn inset_no_colapsa() {
        let r = Rect::new(0, 0, 5, 5).inset(100);
        assert!(r.w > 0 && r.h > 0);
    }
}
