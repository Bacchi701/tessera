use crate::geom::Rect;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Cada ventana nueva parte en dos el espacio restante (Hyprland, bspwm).
    #[default]
    Dwindle,
    /// Una ventana principal y el resto apilado a su lado (dwm, xmonad).
    Master,
    Columns,
    Rows,
    Grid,
    /// Todas ocupan el área completa; se ve la enfocada.
    Monocle,
}

impl Layout {
    pub const ALL: [Layout; 6] =
        [Layout::Dwindle, Layout::Master, Layout::Columns, Layout::Rows, Layout::Grid, Layout::Monocle];
    pub fn name(self) -> &'static str {
        match self {
            Layout::Dwindle => "dwindle",
            Layout::Master => "master",
            Layout::Columns => "columns",
            Layout::Rows => "rows",
            Layout::Grid => "grid",
            Layout::Monocle => "monocle",
        }
    }
    pub fn parse(s: &str) -> Option<Layout> {
        Self::ALL.into_iter().find(|l| l.name() == s)
    }
    pub fn next(self) -> Layout {
        let i = Self::ALL.iter().position(|l| *l == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

pub const MIN_RATIO: f32 = 0.1;
pub const MAX_RATIO: f32 = 0.9;

/// Tamaño mínimo que acepta una ventana, en píxeles.
pub type Min = (i32, i32);

/// Pasos que se dedican a buscar hueco antes de darse por vencido, para que
/// decenas de ventanas exigentes no disparen el cálculo.
const BUDGET: u32 = 20_000;

/// Reparte `area` entre tantas ventanas como mínimos se den, sin dar a ninguna
/// menos de lo que admite: Windows la dejaría a su tamaño y taparía a la vecina.
/// Si no caben todas, las últimas comparten hueco y se ve la que tenga el foco.
/// `ratios[i]` es la proporción del corte i.
pub fn arrange(kind: Layout, area: Rect, mins: &[Min], ratios: &[f32], main: f32, gap: i32) -> Vec<Rect> {
    let n = mins.len();
    if n < 2 || kind == Layout::Monocle {
        return vec![area; n];
    }
    // Una ventana más grande que la pantalla no debe desordenar a las demás.
    let mins: Vec<Min> = mins.iter().map(|m| (m.0.clamp(1, area.w.max(1)), m.1.clamp(1, area.h.max(1)))).collect();
    let mins = mins.as_slice();
    let fair = match kind {
        Layout::Master => master(area, mins, ratios.first().copied().unwrap_or(main), gap),
        Layout::Columns => even(area, mins, true, gap),
        Layout::Rows => even(area, mins, false, gap),
        Layout::Grid => grid(area, mins, gap),
        Layout::Dwindle | Layout::Monocle => None,
    };
    if let Some(r) = fair {
        return r;
    }
    let mut list = mins.to_vec();
    while list.len() > 1 && !fits(area, &list, gap, &mut BUDGET.clone()) {
        let (a, b) = (list.pop().unwrap_or_default(), list.pop().unwrap_or_default());
        list.push((a.0.max(b.0), a.1.max(b.1)));
    }
    let mut out = Vec::with_capacity(n);
    let mut rest = area;
    for i in 0..list.len() - 1 {
        let ratio = ratios.get(i).copied().unwrap_or(if i == 0 { main } else { 0.5 });
        let natural = rest.w >= rest.h;
        let (a, b) = cut(rest, natural, ratio, &list[i..], gap)
            .or_else(|| cut(rest, !natural, ratio, &list[i..], gap))
            .unwrap_or_else(|| rest.split(natural, ratio.clamp(MIN_RATIO, MAX_RATIO), gap));
        out.push(a);
        rest = b;
    }
    out.resize(n, rest);
    out
}

/// Si las ventanas caben partiendo el hueco una y otra vez, en el sentido que
/// haga falta. Darle a la primera lo justo es lo que más deja a las demás.
fn fits(r: Rect, mins: &[Min], gap: i32, budget: &mut u32) -> bool {
    let (w, h) = mins[0];
    if w > r.w || h > r.h {
        return false;
    }
    if mins.len() == 1 {
        return true;
    }
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    let area = |w: i32, h: i32| w.max(0) as i64 * h.max(0) as i64;
    if mins.iter().map(|m| area(m.0, m.1)).sum::<i64>() > area(r.w, r.h) {
        return false;
    }
    let side = Rect::new(r.x + w + gap, r.y, (r.w - w - gap).max(0), r.h);
    let below = Rect::new(r.x, r.y + h + gap, r.w, (r.h - h - gap).max(0));
    let (first, second) = if r.w >= r.h { (side, below) } else { (below, side) };
    fits(first, &mins[1..], gap, budget) || fits(second, &mins[1..], gap, budget)
}

/// Corta dejando a la primera ventana lo más cerca posible de su proporción.
fn cut(r: Rect, vertical: bool, ratio: f32, mins: &[Min], gap: i32) -> Option<(Rect, Rect)> {
    let (least, across, side) = if vertical { (mins[0].0, mins[0].1, r.h) } else { (mins[0].1, mins[0].0, r.w) };
    let (a, _) = r.split(vertical, ratio.clamp(MIN_RATIO, MAX_RATIO), gap);
    let want = if vertical { a.w } else { a.h };
    let at = |size: i32| {
        if vertical {
            let x = r.x + size + gap;
            (Rect::new(r.x, r.y, size, r.h), Rect::new(x, r.y, r.right() - x, r.h))
        } else {
            let y = r.y + size + gap;
            (Rect::new(r.x, r.y, r.w, size), Rect::new(r.x, y, r.w, r.bottom() - y))
        }
    };
    let good = |size: i32| {
        let b = at(size).1;
        b.w > 0 && b.h > 0 && fits(b, &mins[1..], gap, &mut BUDGET.clone())
    };
    let (mut lo, mut hi) = (least.max(1), want.max(least).max(1));
    if across > side || !good(lo) {
        return None;
    }
    if good(hi) {
        return Some(at(hi));
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if good(mid) { lo = mid } else { hi = mid }
    }
    Some(at(lo))
}

fn master(area: Rect, mins: &[Min], ratio: f32, gap: i32) -> Option<Vec<Rect>> {
    let stack = &mins[1..];
    let need = stack.iter().map(|m| m.0).max().unwrap_or(0);
    let want = area.split(true, ratio.clamp(MIN_RATIO, MAX_RATIO), gap).0.w;
    let w = want.min(area.w - gap - need).max(mins[0].0).max(1);
    let x = area.x + w + gap;
    let rest = Rect::new(x, area.y, area.right() - x, area.h);
    if rest.w < need.max(1) || mins[0].1 > area.h {
        return None;
    }
    let mut out = vec![Rect::new(area.x, area.y, w, area.h)];
    out.extend(even(rest, stack, false, gap)?);
    Some(out)
}

fn grid(area: Rect, mins: &[Min], gap: i32) -> Option<Vec<Rect>> {
    let cols = (mins.len() as f64).sqrt().ceil() as usize;
    let rows: Vec<&[Min]> = mins.chunks(cols).collect();
    let tall: Vec<Min> = rows.iter().map(|r| (0, r.iter().map(|m| m.1).max().unwrap_or(0))).collect();
    let bands = even(area, &tall, false, gap)?;
    let parts = bands.into_iter().zip(rows).map(|(band, row)| even(band, row, true, gap));
    parts.collect::<Option<Vec<_>>>().map(|v| v.concat())
}

/// Reparto uniforme sin perder píxeles por redondeo. Quien necesita más de su
/// parte la recibe y las demás se reparten el resto.
fn even(area: Rect, mins: &[Min], columns: bool, gap: i32) -> Option<Vec<Rect>> {
    let n = mins.len() as i32;
    let (total, side) = if columns { (area.w, area.h) } else { (area.h, area.w) };
    let gap = if n > 1 { gap.clamp(0, (total - n).max(0) / (n - 1)) } else { 0 };
    let least = |m: &Min| if columns { m.0 } else { m.1 };
    if mins.iter().any(|m| if columns { m.1 > side } else { m.0 > side }) {
        return None;
    }
    let mut fixed: Vec<Option<i32>> = vec![None; mins.len()];
    let (free, share) = loop {
        let free = fixed.iter().filter(|f| f.is_none()).count() as i32;
        let share = total - gap * (n - 1) - fixed.iter().flatten().sum::<i32>();
        if share < free {
            return None;
        }
        if free == 0 {
            break (0, 0);
        }
        let mut again = false;
        for (f, m) in fixed.iter_mut().zip(mins) {
            if f.is_none() && least(m) > share.max(0) / free {
                *f = Some(least(m));
                again = true;
            }
        }
        if !again {
            break (free, share);
        }
    };
    let (mut at, mut seen) = (if columns { area.x } else { area.y }, 0);
    let out = fixed.into_iter().map(|f| {
        let size = f.unwrap_or_else(|| {
            seen += 1;
            share * seen / free - share * (seen - 1) / free
        });
        let start = at;
        at += size + gap;
        if columns {
            Rect::new(start, area.y, size.max(1), area.h)
        } else {
            Rect::new(area.x, start, area.w, size.max(1))
        }
    });
    Some(out.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nada_se_sale_ni_se_solapa() {
        let area = Rect::new(-1920, 40, 1920, 1040);
        for kind in Layout::ALL {
            for n in 1..=12 {
                let rs = arrange(kind, area, &vec![(0, 0); n], &[], 0.55, 8);
                assert_eq!(rs.len(), n);
                for (i, a) in rs.iter().enumerate() {
                    assert!(area.covers(a), "{kind:?} {n} {a:?}");
                    assert!(a.w > 0 && a.h > 0);
                    if kind == Layout::Monocle {
                        continue;
                    }
                    for b in &rs[i + 1..] {
                        let apart = a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                        assert!(apart, "{kind:?} {n}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn sin_huecos_cubre_todo_el_area() {
        let area = Rect::new(0, 0, 1367, 733);
        for kind in Layout::ALL.into_iter().filter(|k| *k != Layout::Monocle) {
            for n in 1..=9 {
                let sum: i64 =
                    arrange(kind, area, &vec![(0, 0); n], &[], 0.5, 0).iter().map(|r| r.w as i64 * r.h as i64).sum();
                assert_eq!(sum, 1367 * 733, "{kind:?} {n}");
            }
        }
    }

    fn apart(a: &Rect, b: &Rect) -> bool {
        a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y
    }

    /// Steam no baja de 1010 píxeles y su mitad de una pantalla Full HD son 948.
    #[test]
    fn una_ventana_exigente_recibe_lo_que_pide() {
        let area = Rect::new(8, 8, 1904, 1016);
        for kind in Layout::ALL.into_iter().filter(|k| *k != Layout::Monocle) {
            for steam in 0..2 {
                let mut mins = [(516, 96); 2];
                mins[steam] = (1010, 600);
                let r = arrange(kind, area, &mins, &[], 0.5, 8);
                assert!(r[steam].w >= 1010 && r[steam].h >= 600, "{kind:?} {r:?}");
                assert!(apart(&r[0], &r[1]) && area.covers(&r[0]) && area.covers(&r[1]), "{kind:?} {r:?}");
            }
        }
    }

    #[test]
    fn nunca_se_enciman_aunque_haya_minimos() {
        let area = Rect::new(8, 8, 1904, 1016);
        let sizes = [(0, 0), (516, 96), (1010, 600), (616, 408), (320, 500), (940, 500), (2500, 300)];
        let mut seed = 7u32;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        for _ in 0..3000 {
            let mins: Vec<Min> = (0..1 + rnd(7)).map(|_| sizes[rnd(sizes.len())]).collect();
            for kind in Layout::ALL {
                let rs = arrange(kind, area, &mins, &[0.7, 0.2, 0.9], 0.5, 8);
                assert_eq!(rs.len(), mins.len());
                for (i, a) in rs.iter().enumerate() {
                    assert!(area.covers(a), "{kind:?} {mins:?} {rs:?}");
                    let enough = a.w >= mins[i].0.min(area.w) && a.h >= mins[i].1.min(area.h);
                    assert!(enough, "{kind:?} {mins:?} {rs:?}");
                    // O separadas, o exactamente en el mismo sitio.
                    assert!(rs[i + 1..].iter().all(|b| a == b || apart(a, b)), "{kind:?} {mins:?} {rs:?}");
                }
            }
        }
    }
}
