//! Correr lo que ya está pintado. Al mover una lista, casi todo lo que se ve de ella estaba ya en el lienzo unos
//! píxeles más arriba o más abajo: se copia de ahí y solo se pinta la franja que asoma.

use crate::geom::Rect;
use crate::ui::{Op, RectF, Scroll, add_zone};

/// El trozo del lienzo que corre, en píxeles, y cuántos sube; si baja, es negativo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub area: Rect,
    pub up: i32,
    /// La lista, como queda.
    pub list: Scroll,
}

fn first(ops: &[Op]) -> Option<Scroll> {
    ops.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None })
}

/// Pinta lo mismo en todo ese hueco, o nada.
fn is_even(op: &Op, clip: &RectF) -> bool {
    match op {
        Op::Rect { rect, radius, .. } => *radius == 0.0 && rect.union(clip) == *rect || clip.inside(rect, *radius),
        Op::Edge { rect, radius, line, .. } => clip.inside(&rect.inset(*line), radius - line),
        _ => false,
    }
}

impl Slide {
    /// Lo que corre la primera lista de un dibujo al otro, si son píxeles justos y queda algo que aprovechar.
    pub fn between(old: &[Op], new: &[Op], scale: f32) -> Option<Self> {
        let (old, list) = (first(old)?, first(new)?);
        let (clip, by) = (list.clip, list.pixels(scale) - old.pixels(scale));
        // Solo los que están enteros dentro del hueco.
        let (x, right) = ((clip.x * scale).ceil() as i32, (clip.right() * scale).floor() as i32);
        let (y, bottom) = ((clip.y * scale).ceil() as i32, (clip.bottom() * scale).floor() as i32);
        let (area, up) = (Rect::new(x, y, right - x, bottom - y), by as i32);
        let fits = old.clip == clip && up != 0 && by.fract() == 0.0 && up.abs() < area.h && area.w > 0;
        fits.then_some(Self { area, up, list })
    }

    /// Lo que hay que pintar después de correrlo, en puntos. `drawn`, que es lo que había en el lienzo, queda como
    /// si la lista ya hubiese estado en su sitio nuevo.
    pub fn settle(&self, drawn: &mut [Op], scale: f32) -> Vec<RectF> {
        let (clip, own, up) = (self.list.clip, self.area, self.up);
        // La franja que asoma y, si el hueco acaba en medio de un píxel, los del borde, que no corren.
        let all = clip.pixels(scale);
        let part = |x: i32, y: i32, right: i32, bottom: i32| {
            let [x, y, w, h] = [x, y, right - x, bottom - y].map(|v| v as f32 / scale);
            RectF::new(x, y, w, h)
        };
        let row = |y, bottom| part(all.x, y, all.right(), bottom);
        let column = |x, right| part(x, all.y, right, all.bottom());
        let rows = [row(all.y, own.y + (-up).max(0)), row(own.bottom() - up.max(0), all.bottom())];
        let columns = [column(all.x, own.x), column(own.right(), all.right())];
        let mut parts = vec![];
        rows.into_iter().chain(columns).filter(|r| r.area() > 0.0).for_each(|r| add_zone(&mut parts, r));

        let up = up as f32 / scale;
        let (mut within, mut is_past) = (None, false);
        for op in drawn {
            if let Op::Scroll(s) = op {
                if let Some(s) = s.as_mut().filter(|_| !is_past) {
                    (s.by, is_past) = (self.list.by, true);
                    within = Some((*s, true));
                } else {
                    within = s.map(|s| (s, false));
                }
                continue;
            }
            // Lo que no es de la lista y se veía en su hueco ha corrido con ella, y no debía: falta donde estaba y
            // sobra donde ha ido a parar.
            let r = op.bounds();
            let seen = match within {
                Some((_, true)) => None,
                Some((s, false)) => s.seen(&r),
                None => (!is_even(op, &clip)).then_some(r),
            };
            if let Some(r) = seen.and_then(|r| r.common(&clip)) {
                let gone = RectF { y: r.y - up, ..r }.common(&clip);
                [Some(r), gone].into_iter().flatten().for_each(|r| add_zone(&mut parts, r));
            }
        }
        parts
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::paint::tests::Toys;
    use crate::paint::{Dot, Paper, paint};
    use crate::text::tests::Dice;
    use crate::ui::{Align, Color, Flow, Font, changed};

    /// Un lienzo que se pone al día como el de una ventana: corre lo que se puede y pinta lo demás.
    pub struct Sheet {
        size: (i32, i32),
        scale: f32,
        dots: Vec<Dot>,
        drawn: Vec<Op>,
        /// Los píxeles que ha habido que pintar la última vez.
        pub painted: i32,
    }

    impl Sheet {
        pub fn new(size: (i32, i32), scale: f32) -> Self {
            Self { size, scale, dots: vec![[3; 4]; (size.0 * size.1) as usize], drawn: vec![], painted: 0 }
        }

        fn all(&self) -> Rect {
            Rect::new(0, 0, self.size.0, self.size.1)
        }

        fn copy(&mut self, s: &Slide) {
            let Rect { x, y, w, h } = s.area;
            let was = self.dots.clone();
            let at = |x: i32, y: i32| (y * self.size.0 + x) as usize;
            for row in (y..y + h).filter(|row| (y..y + h).contains(&(row + s.up))) {
                self.dots[at(x, row)..at(x + w, row)].copy_from_slice(&was[at(x, row + s.up)..at(x + w, row + s.up)]);
            }
        }

        /// Pone otro dibujo. Tiene que quedar como si se hubiese pintado entero.
        pub fn show(&mut self, ops: Vec<Op>, what: &str) {
            let (all, scale) = (self.all(), self.scale);
            let mut parts = if self.drawn.is_empty() {
                vec![RectF::new(0.0, 0.0, self.size.0 as f32 / scale, self.size.1 as f32 / scale)]
            } else if let Some(s) = Slide::between(&self.drawn, &ops, scale) {
                self.copy(&s);
                s.settle(&mut self.drawn, scale)
            } else {
                vec![]
            };
            changed(&self.drawn, &ops).into_iter().for_each(|z| add_zone(&mut parts, z));
            let zones: Vec<Rect> = parts.iter().filter_map(|z| z.pixels(scale).overlap(&all)).collect();
            self.painted = zones.iter().map(|z| z.w * z.h).sum();
            zones.iter().for_each(|z| paint(&mut Paper { dots: &mut self.dots, area: all }, &ops, scale, *z, &Toys));
            let mut whole = vec![[9; 4]; self.dots.len()];
            paint(&mut Paper { dots: &mut whole, area: all }, &ops, scale, all, &Toys);
            // Un color puede bailar un paso: lo que ha subido la lista no siempre se redondea igual.
            let is_other = |(a, b): (&Dot, &Dot)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 2);
            if let Some(i) = whole.iter().zip(&self.dots).position(is_other) {
                let at = (i as i32 % self.size.0, i as i32 / self.size.0);
                panic!("{what}: en {at:?} hay {:?} y no {:?}; se pintó {zones:?}", self.dots[i], whole[i]);
            }
            self.drawn = ops;
        }
    }

    const INK: Color = Color { r: 200, g: 100, b: 50, a: 255 };

    /// Lo que se ve en una ventana inventada: una lista, otra que va por su cuenta al lado o encima y, a veces, más
    /// cosas encima.
    #[derive(Clone, Debug)]
    struct Toy {
        clip: RectF,
        side: RectF,
        by: f32,
        side_by: f32,
        lit: Option<usize>,
        /// Una caja encima de las listas.
        note: Option<RectF>,
        /// Una marca que se queda quieta debajo de los renglones.
        below: bool,
        many: usize,
    }

    impl Toy {
        fn ops(&self) -> Vec<Op> {
            let text = |rect, text: String| {
                let (font, flow) = (Font::new("", 13.0, 400), Flow::Line(Align::Left));
                Op::Text { rect, text, font, color: INK, flow }
            };
            let rect = |rect, radius, a| Op::Rect { rect, radius, color: Color { a, ..INK } };
            let mut ops = vec![rect(RectF::new(0.0, 0.0, 300.0, 200.0), 0.0, 90)];
            if self.below {
                ops.push(rect(RectF::new(self.clip.x + 20.0, self.clip.y + 30.0, 20.0, 9.0), 3.0, 200));
            }
            for (n, (clip, by)) in [(self.clip, self.by), (self.side, self.side_by)].into_iter().enumerate() {
                ops.push(Op::Scroll(Some(Scroll { clip, by, long: 0.0 })));
                for i in 0..self.many {
                    let own = RectF::new(clip.x, clip.y + 22.0 * i as f32, clip.w, 22.0);
                    if own.bottom() <= clip.y + by || own.y >= clip.bottom() + by {
                        continue;
                    }
                    if n == 0 && self.lit == Some(i) {
                        ops.push(rect(own, 4.0, 60));
                    }
                    ops.push(Op::Image { rect: RectF::new(own.x + 3.0, own.y + 3.0, 4.0, 4.0), image: 1, alpha: 1.0 });
                    ops.push(text(RectF::new(own.x + 20.0, own.y, 60.0, 22.0), format!("fila {i}")));
                }
                ops.push(Op::Scroll(None));
            }
            ops.push(rect(RectF::new(self.clip.right() + 2.0, self.clip.y + self.by / 9.0, 3.0, 20.0), 1.5, 255));
            if let Some(r) = self.note {
                ops.push(rect(r, 6.0, 255));
                ops.push(Op::Edge { rect: r, radius: 6.0, line: 1.0, light: [Color { a: 80, ..INK }; 4] });
                ops.push(text(r.inset(4.0), "aviso!".into()));
            }
            ops
        }
    }

    #[test]
    fn lo_que_en_el_hueco_es_todo_igual() {
        let (all, clip) = (RectF::new(0.0, 0.0, 100.0, 100.0), RectF::new(5.0, 5.0, 90.0, 90.0));
        let filled = |rect, radius| is_even(&Op::Rect { rect, radius, color: INK }, &clip);
        assert!(filled(clip, 0.0) && filled(all, 14.0));
        assert!(!filled(clip.inset(0.1), 0.0) && !filled(clip, 1.0) && !filled(all, 15.0), "le falta algo");
        // Dentro de un borde no hay nada pintado.
        let edged = |radius, line| is_even(&Op::Edge { rect: all, radius, line, light: [INK; 4] }, &clip);
        assert!(edged(0.0, 4.0) && edged(9.0, 2.0));
        assert!(!edged(0.0, 4.5) && !edged(10.0, 2.0));
        assert!(!is_even(&Op::Image { rect: all, image: 1, alpha: 1.0 }, &clip));
    }

    #[test]
    fn corra_lo_que_corra_queda_como_pintado_entero() {
        // Con `VUELTAS=2000` se prueban muchas más.
        let many = std::env::var("VUELTAS").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
        for seed in 0..many {
            let mut d = Dice::new(seed);
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                // Los huecos, a veces en medio de un píxel.
                let mut part = |to: usize| d.below(to * 4) as f32 / if seed % 2 == 0 { 4.0 } else { 4.0 * scale };
                let clip = RectF::new(45.0 + part(5), 10.0 + part(10), 70.0 + part(20), 60.0 + part(20));
                let wide = if part(2) < 0.5 { 70.0 } else { 35.0 };
                let side = RectF::new(part(5), 10.0 + part(5), wide, 60.0 + part(10));
                let mut t = Toy { clip, side, by: 0.0, side_by: 0.0, lit: None, note: None, below: false, many: 40 };
                let mut s = Sheet::new(((150.0 * scale) as i32, (100.0 * scale) as i32), scale);
                s.show(t.ops(), "al empezar");
                for n in 0..12 {
                    let was = t.clone();
                    let px = |v: usize| v as f32 / scale;
                    match d.below(9) {
                        0 => t.side_by = px(d.below(60)),
                        1 => t.lit = Some(d.below(8)),
                        2 => t.note = Some(RectF::new(px(d.below(100)), px(d.below(90)), 45.0, 20.0)),
                        3 => t.note = None,
                        4 => t.below = !t.below,
                        5 => t.many = 5 + d.below(35),
                        _ => {}
                    }
                    if d.below(4) > 0 {
                        t.by = (t.by + px(d.below(80)) - px(40)).max(0.0);
                    }
                    s.show(t.ops(), &format!("número {seed} a {scale}, vuelta {n}: de {was:?} a {t:?}"));
                }
            }
        }
    }

    /// Lo que cuesta es pintar: la lista de al lado y lo que no ha cambiado se quedan como están.
    #[test]
    fn al_correr_una_lista_solo_se_pinta_lo_que_asoma() {
        let (clip, side) = (RectF::new(100.0, 10.0, 150.0, 176.0), RectF::new(0.0, 10.0, 90.0, 180.0));
        let mut t = Toy { clip, side, by: 0.0, side_by: 30.0, lit: Some(4), note: None, below: false, many: 90 };
        let mut s = Sheet::new((300, 200), 1.0);
        s.show(t.ops(), "al empezar");
        for (n, by) in [5.0, 22.0, 24.0, 47.0, 90.0, 88.0, 66.0, 63.0, 20.0, 0.0].into_iter().enumerate() {
            let far = (by - t.by).abs();
            t.by = by;
            s.show(t.ops(), &format!("vuelta {n}"));
            // La franja, lo que asoma de la que se va y la marca de por dónde va.
            let most = (far + 2.0 + 5.0 + 24.0) * 152.0;
            assert!(s.painted as f32 <= most, "vuelta {n}, {far} píxeles: pintados {} y no {most}", s.painted);
        }
    }
}
