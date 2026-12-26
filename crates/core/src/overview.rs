//! Vista general: todas las ventanas de un escritorio a la vez, encogidas y sin taparse
//! unas a otras, con los demás escritorios en una tira arriba.

use crate::command::Command;
use crate::geom::Rect;
use crate::panels::{Look, glyph};
use crate::ui::{Align, Color, Measure, Op, RectF, Scene};

/// Tamaño más grande al que se ve una ventana: con una sola también se tiene que notar.
const MOST: f32 = 0.82;
/// Lo que ocupa la tira de escritorios, y el aire a los lados y abajo, en puntos.
const HEAD: f32 = 92.0;
const SIDE: f32 = 40.0;
const FOOT: f32 = 22.0;
/// Entre una ventana y otra, y lo que necesita su título debajo.
const GAP: f32 = 28.0;
const LABEL: f32 = 40.0;
/// Alto de un escritorio de la tira, y cuántos iconos enseña.
const CHIP: f32 = 44.0;
const ICONS: usize = 5;

/// Dónde se ve cada ventana dentro de `area`, en píxeles.
pub fn spread(windows: &[Rect], area: Rect, scale: f32) -> Vec<Rect> {
    let px = |v: f32| (v * scale).round() as i32;
    let (gap, label) = (px(GAP), px(LABEL));
    let room = Rect::new(
        area.x + px(SIDE),
        area.y + px(HEAD),
        (area.w - 2 * px(SIDE)).max(1),
        (area.h - px(HEAD) - px(FOOT)).max(1),
    );
    step_back(windows, area, room, gap, label).unwrap_or_else(|| in_rows(windows, room, gap, label))
}

/// Si ninguna tapa a otra, como en el mosaico, basta con que cada una encoja en su sitio:
/// el escritorio entero visto desde un poco más lejos.
fn step_back(windows: &[Rect], area: Rect, room: Rect, gap: i32, label: i32) -> Option<Vec<Rect>> {
    let covers = |a: &Rect, b: &Rect| {
        let (w, h) = (a.right().min(b.right()) - a.x.max(b.x), a.bottom().min(b.bottom()) - a.y.max(b.y));
        w > 2 && h > 2
    };
    if windows.iter().enumerate().any(|(i, a)| windows[i + 1..].iter().any(|b| covers(a, b))) {
        return None;
    }
    // Lo que ocupa todo, contando con las que se salgan un poco.
    let whole = windows.iter().fold(area, |a, r| {
        let (x, y) = (a.x.min(r.x), a.y.min(r.y));
        Rect::new(x, y, a.right().max(r.right()) - x, a.bottom().max(r.bottom()) - y)
    });
    let (kx, ky) = (room.w as f32 / whole.w as f32, room.h as f32 / whole.h as f32);
    let place = |r: &Rect| {
        let (w, h) = (r.w.max(1) as f32, r.h.max(1) as f32);
        let by = ((w * kx - gap as f32) / w).min((h * ky - (gap + label) as f32) / h).min(MOST);
        // Demasiado pequeña para distinguirla: mejor repartirlas de otra forma.
        if by < 0.2 {
            return None;
        }
        let (cx, cy) = ((r.x - whole.x) as f32 + w / 2.0, (r.y - whole.y) as f32 + h / 2.0);
        let (w, h) = ((w * by).round(), (h * by).round());
        let y = room.y as f32 + cy * ky - (h + label as f32) / 2.0;
        Some(Rect::new((room.x as f32 + cx * kx - w / 2.0).round() as i32, y.round() as i32, w as i32, h as i32))
    };
    windows.iter().map(place).collect()
}

/// En filas, todas a la misma escala y, en lo posible, hacia el lado en el que están.
fn in_rows(windows: &[Rect], room: Rect, gap: i32, label: i32) -> Vec<Rect> {
    // De arriba abajo; después, dentro de cada fila, de izquierda a derecha.
    let mut order: Vec<usize> = (0..windows.len()).collect();
    order.sort_by_key(|i| {
        let (x, y) = windows[*i].center();
        (y, x)
    });
    let widths: Vec<i64> = order.iter().map(|i| windows[*i].w.max(1) as i64).collect();
    let tall = |row: &[usize]| row.iter().map(|i| windows[*i].h.max(1)).max().unwrap_or(1);
    let mut best: (f32, Vec<Vec<usize>>) = (0.0, vec![]);
    for n in 1..=windows.len() {
        let rows: Vec<Vec<usize>> = share(&widths, n).into_iter().map(|r| order[r].to_vec()).collect();
        let across = rows.iter().map(|r| {
            let free = room.w - gap * (r.len() as i32 - 1);
            free as f32 / r.iter().map(|i| windows[*i].w.max(1)).sum::<i32>() as f32
        });
        let free = room.h - gap * (rows.len() as i32 - 1) - label * rows.len() as i32;
        let down = free as f32 / rows.iter().map(|r| tall(r)).sum::<i32>() as f32;
        let fits = across.fold(down, f32::min);
        if best.1.is_empty() || fits > best.0 {
            best = (fits, rows);
        }
    }
    let (fits, mut rows) = best;
    let by = fits.clamp(0.02, MOST);
    let small = |v: i32| ((v.max(1) as f32 * by).round() as i32).max(1);
    let high = rows.iter().map(|r| small(tall(r)) + label).sum::<i32>() + gap * (rows.len() as i32 - 1).max(0);
    let mut out = vec![Rect::default(); windows.len()];
    let mut y = room.y + (room.h - high) / 2;
    for row in &mut rows {
        row.sort_by_key(|i| windows[*i].center().0);
        let long = row.iter().map(|i| small(windows[*i].w)).sum::<i32>() + gap * (row.len() as i32 - 1);
        let (mut x, line) = (room.x + (room.w - long) / 2, small(tall(row)));
        for &i in row.iter() {
            let (w, h) = (small(windows[i].w), small(windows[i].h));
            out[i] = Rect::new(x, y + (line - h) / 2, w, h);
            x += w + gap;
        }
        y += line + label + gap;
    }
    out
}

/// Reparte una lista en `n` grupos seguidos, o menos, lo más iguales posible.
fn share(widths: &[i64], n: usize) -> Vec<std::ops::Range<usize>> {
    let pack = |limit: i64| {
        let mut all: Vec<std::ops::Range<usize>> = vec![];
        let mut used = i64::MAX;
        for (i, w) in widths.iter().enumerate() {
            if used.saturating_add(*w) > limit {
                all.push(i..i);
                used = 0;
            }
            used += w;
            if let Some(last) = all.last_mut() {
                last.end = i + 1;
            }
        }
        all
    };
    let widest = widths.iter().copied().max().unwrap_or(0);
    // El mejor límite es siempre la suma de unos cuantos seguidos.
    let mut limits: Vec<i64> = (0..widths.len())
        .flat_map(|i| {
            widths[i..].iter().scan(0, |sum, w| {
                *sum += w;
                Some(*sum)
            })
        })
        .filter(|s| *s >= widest)
        .collect();
    limits.sort_unstable();
    limits.dedup();
    let at = limits.partition_point(|l| pack(*l).len() > n);
    limits.get(at).map_or(vec![], |l| pack(*l))
}

/// En qué orden se recorren con el tabulador: como se lee, fila a fila. Las que comparten
/// altura con la primera de una fila son de esa fila.
pub fn reading_order(places: &[Rect]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..places.len()).collect();
    left.sort_by_key(|i| (places[*i].y, places[*i].x));
    let mut out = vec![];
    while let Some(first) = left.first().map(|i| places[*i]) {
        let (mut row, rest): (Vec<usize>, _) = left.into_iter().partition(|i| places[*i].y < first.bottom());
        row.sort_by_key(|i| (places[*i].x, places[*i].y));
        out.append(&mut row);
        left = rest;
    }
    out
}

/// Una ventana de la vista. `at` es donde se ve su imagen, en puntos.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub title: String,
    pub image: u64,
    pub at: RectF,
}

/// Un escritorio de la tira.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub index: u8,
    /// Los iconos de sus programas.
    pub images: Vec<u64>,
    pub active: bool,
    /// Todavía no tiene nada: sirve para empezar uno.
    pub new: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub size: (f32, f32),
    pub windows: Vec<Shown>,
    pub spaces: Vec<Space>,
    /// La ventana elegida, y si es porque tiene el puntero encima.
    pub over: Option<usize>,
    pub pointed: bool,
    /// La que se lleva agarrada, y el escritorio en el que caería.
    pub held: Option<usize>,
    pub onto: Option<u8>,
    pub spanish: bool,
}

/// `Pick(i)` elige la ventana i, `Pick(cuántas + i)` la cierra y `Workspace(n)` es un
/// escritorio de la tira.
pub fn draw(v: &View, k: &Look, m: &dyn Measure) -> Scene {
    let mut s = Scene::default();
    // El hueco entre las ventanas también atiende al ratón.
    s.solid(RectF::new(0.0, 0.0, v.size.0, v.size.1));
    strip(v, k, m, &mut s);
    let cover = Color { a: 255, ..k.background };
    let font = k.font(12.5, 500);
    if v.windows.is_empty() {
        let text = if v.spanish { "No hay ventanas en este escritorio" } else { "No windows on this desktop" };
        let font = k.font(14.0, 500);
        let (w, h) = m.text(text, &font);
        let tag = RectF::new((v.size.0 - w) / 2.0 - 18.0, (v.size.1 - h) / 2.0 - 10.0, w + 36.0, h + 20.0);
        s.rect(tag, tag.h / 2.0, cover.faded(0.78));
        s.text(tag, text, &font, k.dim, Align::Center);
    }
    for (i, w) in v.windows.iter().enumerate().filter(|(i, _)| v.held != Some(*i)) {
        let chosen = v.over == Some(i);
        if chosen {
            let ring = w.at.inset(-5.0);
            s.edge(ring, 11.0, 3.0, (k.accent, k.accent));
        }
        s.area(w.at, Command::Pick(i));
        // El título va en una etiqueta, para que se lea sobre cualquier fondo.
        let most = (w.at.w + GAP - 8.0).max(120.0);
        let (tw, th) = m.text(&w.title, &font);
        let wide = (tw + 42.0).min(most);
        let tag = RectF::new(w.at.x + (w.at.w - wide) / 2.0, w.at.bottom() + 9.0, wide, th + 10.0);
        s.rect(tag, tag.h / 2.0, if chosen { k.accent.mix(cover, 0.45).faded(0.95) } else { cover.faded(0.78) });
        let icon = RectF::new((tag.x + 9.0).round(), (tag.y + (tag.h - 16.0) / 2.0).round(), 16.0, 16.0);
        s.ops.push(Op::Image { rect: icon, image: w.image, alpha: 1.0 });
        let text = RectF::new(icon.right() + 7.0, tag.y, tag.right() - icon.right() - 16.0, tag.h);
        s.text(text, w.title.clone(), &font, k.text, Align::Left);
        if chosen && v.pointed && v.held.is_none() {
            let x = RectF::new(w.at.right() - 15.0, w.at.y - 13.0, 28.0, 28.0);
            s.rect(x, 14.0, cover.faded(0.96));
            s.edge(x, 14.0, 1.0, (k.text.faded(0.3), k.text.faded(0.14)));
            s.click(x, 14.0, Command::Pick(v.windows.len() + i));
            s.text(x, glyph("close"), &k.symbols(10.0), k.text, Align::Center);
        }
    }
    s
}

/// La tira de escritorios, centrada arriba.
fn strip(v: &View, k: &Look, m: &dyn Measure, s: &mut Scene) {
    let (font, pad) = (k.font(13.0, 600), 6.0);
    let number = |c: &Space| c.index.to_string();
    let icons = |c: &Space| c.images.len().min(ICONS);
    let wide = |c: &Space| match icons(c) {
        0 => CHIP + 8.0,
        n => 14.0 + m.text(&number(c), &font).0 + 6.0 + 27.0 * n as f32 + 8.0,
    };
    let long = v.spaces.iter().map(wide).sum::<f32>() + 4.0 * v.spaces.len().saturating_sub(1) as f32;
    let all = RectF::new(((v.size.0 - long) / 2.0 - pad).round(), 16.0, long + 2.0 * pad, CHIP + 2.0 * pad);
    if k.glass {
        s.glass(all, k.radius.max(12.0), k.background, k.text);
    } else {
        s.rect(all, k.radius.max(12.0), k.text.faded(0.12));
        s.rect(all.inset(1.0), k.radius.max(12.0) - 1.0, k.background);
    }
    let mut x = all.x + pad;
    for c in &v.spaces {
        let chip = RectF::new(x, all.y + pad, wide(c), CHIP);
        let onto = v.onto == Some(c.index);
        if onto {
            s.rect(chip, 9.0, k.accent.faded(0.55));
        } else if c.active {
            s.rect(chip, 9.0, k.accent.faded(0.28));
        }
        s.click(chip, 9.0, Command::Workspace(c.index));
        if c.new {
            s.text(chip, glyph("add"), &k.symbols(14.0), k.dim, Align::Center);
        } else if c.images.is_empty() {
            s.text(chip, number(c), &font, k.text, Align::Center);
        } else {
            let w = m.text(&number(c), &font).0;
            let color = if c.active { k.accent.mix(k.text, 0.35) } else { k.text };
            s.text(RectF::new(chip.x + 14.0, chip.y, w, chip.h), number(c), &font, color, Align::Left);
            for (i, image) in c.images.iter().take(ICONS).enumerate() {
                let at = chip.x + 14.0 + w + 6.0 + 27.0 * i as f32;
                let rect = RectF::new((at + 3.0).round(), chip.y + (CHIP - 22.0) / 2.0, 22.0, 22.0);
                s.ops.push(Op::Image { rect, image: *image, alpha: 1.0 });
            }
        }
        x += chip.w + 4.0;
    }
}

/// Lo que mide una ventana mientras se arrastra: encoge al acercarse a la tira, para que
/// deje ver dónde va a caer. `y` es la altura del puntero, en puntos.
pub fn shrink(y: f32) -> f32 {
    let near = ((y - HEAD) / 220.0).clamp(0.0, 1.0);
    0.3 + 0.7 * near * near * (3.0 - 2.0 * near)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Font;

    struct Fake;
    impl Measure for Fake {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.55, font.size * 1.4)
        }
    }

    const AREA: Rect = Rect::new(0, 0, 1920, 1032);

    fn apart(all: &[Rect]) -> bool {
        let meets = |a: &Rect, b: &Rect| a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
        all.iter().enumerate().all(|(i, a)| all[i + 1..].iter().all(|b| !meets(a, b)))
    }

    #[test]
    fn ninguna_tapa_a_otra_ni_se_sale() {
        let sizes = [(944, 1016), (468, 504), (468, 504), (320, 180), (1900, 1000), (700, 900), (240, 900)];
        for n in 1..=24 {
            for scale in [1.0, 1.5] {
                let windows: Vec<Rect> = (0..n)
                    .map(|i| {
                        let (w, h) = sizes[i % sizes.len()];
                        Rect::new((i as i32 * 137) % 900, (i as i32 * 71) % 500, w, h)
                    })
                    .collect();
                let area = Rect::new(1920, 40, 1920, 1032);
                let all = spread(&windows, area, scale);
                assert_eq!(all.len(), n);
                assert!(apart(&all), "{n} a {scale}: {all:?}");
                let head = (HEAD * scale) as i32 - 1;
                let inside = Rect::new(area.x, area.y + head, area.w, area.h - head);
                assert!(all.iter().all(|r| inside.covers(r)), "{n} a {scale}: {all:?}");
                // Conservan la forma.
                for (a, b) in windows.iter().zip(&all) {
                    let (was, now) = (a.w as f32 / a.h as f32, b.w as f32 / b.h as f32);
                    assert!(b.h < 20 || (was / now - 1.0).abs() < 0.06, "{a:?} {b:?}");
                }
            }
        }
        assert!(spread(&[], AREA, 1.0).is_empty());
    }

    #[test]
    fn en_mosaico_cada_una_encoge_en_su_sitio() {
        // Una grande a la izquierda y tres apiladas a la derecha.
        let left = Rect::new(8, 8, 948, 1016);
        let right = [0, 1, 2].map(|i| Rect::new(964, 8 + 341 * i, 948, 333));
        let windows = [left, right[0], right[1], right[2]];
        let all = spread(&windows, AREA, 1.0);
        assert!(all[1..].iter().all(|r| r.x > all[0].right()), "{all:?}");
        assert!(all[1].bottom() < all[2].y && all[2].bottom() < all[3].y, "{all:?}");
        assert!(apart(&all) && all.iter().zip(windows).all(|(b, a)| b.w < a.w && b.w > a.w / 2), "{all:?}");
        // Una sola, casi a su tamaño.
        let one = spread(&[Rect::new(8, 8, 1904, 1016)], AREA, 1.0)[0];
        assert!(one.w > 1400 && (one.center().0 - 960).abs() <= 1, "{one:?}");
        // Una pequeña y suelta no se va al centro.
        let small = spread(&[Rect::new(1400, 700, 400, 260)], AREA, 1.0)[0];
        assert!(small.x > 1300 && small.y > 600, "{small:?}");
    }

    #[test]
    fn las_que_se_tapan_van_en_filas() {
        // Dos maximizadas y una pequeña encima de ellas.
        let windows = [Rect::new(0, 0, 1920, 1032), Rect::new(0, 0, 1920, 1032), Rect::new(700, 400, 500, 300)];
        let all = spread(&windows, AREA, 1.0);
        assert!(apart(&all), "{all:?}");
        assert_eq!(all[0].w, all[1].w, "a la misma escala");
        assert!(all[0].w > 700, "{all:?}");
        // Las de un lado siguen en ese lado.
        let two = spread(&[Rect::new(900, 8, 1000, 1016), Rect::new(8, 8, 1000, 1016)], AREA, 1.0);
        assert!(two[1].right() < two[0].x && two[0].y == two[1].y, "{two:?}");
    }

    #[test]
    fn el_tabulador_va_como_se_lee() {
        // Una grande a la izquierda y tres apiladas a la derecha: la grande, y las otras de arriba abajo.
        let mosaic = [
            Rect::new(500, 660, 400, 240),
            Rect::new(500, 100, 400, 240),
            Rect::new(40, 100, 400, 800),
            Rect::new(500, 380, 400, 240),
        ];
        assert_eq!(reading_order(&mosaic), vec![2, 1, 3, 0]);
        // Dos filas centradas, con alturas distintas.
        let rows = [
            Rect::new(600, 420, 300, 200),
            Rect::new(100, 120, 300, 200),
            Rect::new(200, 400, 300, 240),
            Rect::new(500, 100, 300, 240),
        ];
        assert_eq!(reading_order(&rows), vec![1, 3, 2, 0]);
        assert!(reading_order(&[]).is_empty());
    }

    #[test]
    fn los_grupos_salen_parejos() {
        assert_eq!(share(&[5, 5, 5, 5], 2), vec![0..2, 2..4]);
        assert_eq!(share(&[9, 1, 1, 1], 2), vec![0..1, 1..4]);
        assert_eq!(share(&[1, 1, 1], 9), vec![0..1, 1..2, 2..3]);
        assert_eq!(share(&[3], 4), vec![0..1]);
    }

    fn view() -> View {
        let shown = |i: usize| Shown {
            title: "Un título bastante largo para lo que mide".into(),
            image: i as u64,
            at: RectF::new(60.0 + 330.0 * i as f32, 200.0, 300.0, 180.0),
        };
        let space = |index, images: Vec<u64>, active| Space { index, images, active, new: false };
        View {
            size: (1280.0, 700.0),
            windows: (0..3).map(shown).collect(),
            spaces: vec![
                space(1, vec![0, 1, 2, 3, 4, 5, 6], true),
                space(2, vec![], false),
                Space { index: 3, new: true, ..Default::default() },
            ],
            spanish: true,
            ..Default::default()
        }
    }

    #[test]
    fn se_elige_se_cierra_y_se_cambia_de_escritorio() {
        let look = crate::config::Settings::parse(crate::config::DEFAULT).unwrap().look;
        let mut v = view();
        let s = draw(&v, &look, &Fake);
        let at = |s: &Scene, x, y| s.at(x, y).map(|i| s.hits[i].command.clone());
        assert_eq!(at(&s, 200.0, 300.0), Some(Command::Pick(0)));
        assert_eq!(at(&s, 200.0, 600.0), None, "entre ventanas no hay nada que pulsar");
        let chips: Vec<_> = s.hits.iter().filter(|h| matches!(h.command, Command::Workspace(_))).collect();
        assert_eq!(chips.len(), 3);
        assert!(chips.windows(2).all(|c| c[0].rect.right() < c[1].rect.x));
        let (first, last) = (chips[0].rect.x, chips[2].rect.right());
        assert!((first + last - 1280.0).abs() < 2.0, "centrada: {first} {last}");
        // El botón de cerrar sale con el puntero encima, y tapa la esquina de la ventana.
        (v.over, v.pointed) = (Some(1), true);
        let s = draw(&v, &look, &Fake);
        let w = v.windows[1].at;
        assert_eq!(at(&s, w.right() - 4.0, w.y + 4.0), Some(Command::Pick(4)));
        assert!(s.hits.iter().all(|h| h.rect.w > 0.0));
        // La que se lleva agarrada no se queda también en su sitio.
        v.held = Some(1);
        let s = draw(&v, &look, &Fake);
        assert!(!s.hits.iter().any(|h| matches!(h.command, Command::Pick(1 | 4))));
    }

    #[test]
    fn encoge_al_acercarse_a_la_tira() {
        assert!((shrink(HEAD) - 0.3).abs() < 1e-3 && (shrink(0.0) - 0.3).abs() < 1e-3);
        assert_eq!(shrink(900.0), 1.0);
        assert!(shrink(200.0) < shrink(240.0));
    }
}
