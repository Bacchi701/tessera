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
    pub const ALL: [Layout; 6] = [
        Layout::Dwindle,
        Layout::Master,
        Layout::Columns,
        Layout::Rows,
        Layout::Grid,
        Layout::Monocle,
    ];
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

/// Reparte `area` entre `n` ventanas. `ratios[i]` es la proporción del corte i.
pub fn arrange(kind: Layout, area: Rect, n: usize, ratios: &[f32], main: f32, gap: i32) -> Vec<Rect> {
    let ratio = |i: usize, default: f32| ratios.get(i).copied().unwrap_or(default).clamp(MIN_RATIO, MAX_RATIO);
    match (kind, n) {
        (_, 0) => Vec::new(),
        (Layout::Monocle, n) => vec![area; n],
        (_, 1) => vec![area],
        (Layout::Dwindle, n) => {
            let mut out = Vec::with_capacity(n);
            let mut rest = area;
            for i in 0..n - 1 {
                let default = if i == 0 { main } else { 0.5 };
                let (a, b) = rest.split(rest.w >= rest.h, ratio(i, default), gap);
                out.push(a);
                rest = b;
            }
            out.push(rest);
            out
        }
        (Layout::Master, n) => {
            let (m, stack) = area.split(true, ratio(0, main), gap);
            let mut out = vec![m];
            out.extend(even(stack, n - 1, false, gap));
            out
        }
        (Layout::Columns, n) => even(area, n, true, gap),
        (Layout::Rows, n) => even(area, n, false, gap),
        (Layout::Grid, n) => {
            let cols = (n as f64).sqrt().ceil() as usize;
            let rows = n.div_ceil(cols);
            let mut out = Vec::with_capacity(n);
            for (r, band) in even(area, rows, false, gap).into_iter().enumerate() {
                let in_row = (n - r * cols).min(cols);
                out.extend(even(band, in_row, true, gap));
            }
            out
        }
    }
}

/// Reparto uniforme sin perder píxeles por redondeo.
fn even(area: Rect, n: usize, columns: bool, gap: i32) -> Vec<Rect> {
    let n = n as i32;
    let total = if columns { area.w } else { area.h };
    let gap = if n > 1 { gap.clamp(0, (total - n).max(0) / (n - 1)) } else { 0 };
    let usable = total - gap * (n - 1);
    (0..n)
        .map(|i| {
            let a = usable * i / n;
            let b = usable * (i + 1) / n;
            if columns {
                Rect::new(area.x + a + gap * i, area.y, (b - a).max(1), area.h)
            } else {
                Rect::new(area.x, area.y + a + gap * i, area.w, (b - a).max(1))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nada_se_sale_ni_se_solapa() {
        let area = Rect::new(-1920, 40, 1920, 1040);
        for kind in Layout::ALL {
            for n in 1..=12 {
                let rs = arrange(kind, area, n, &[], 0.55, 8);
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
                let sum: i64 = arrange(kind, area, n, &[], 0.5, 0).iter().map(|r| r.w as i64 * r.h as i64).sum();
                assert_eq!(sum, 1367 * 733, "{kind:?} {n}");
            }
        }
    }
}
