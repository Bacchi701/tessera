//! Menús de acciones rápidas, los que salen con el clic derecho. Aquí está cómo son
//! y cómo se recorren con el teclado; qué hace cada elemento lo decide quien lo abre.

use crate::command::Command;
use crate::geom::Rect;
use crate::panels::{Look, glyph};
use crate::ui::{Align, Color, Measure, Op, RectF, Scene};

#[derive(Clone, Debug, PartialEq)]
pub enum Does<A> {
    Act(A),
    /// Una opción que está puesta o no.
    Switch(bool, A),
    /// Abre otro menú al lado.
    More(Vec<Item<A>>),
    /// No hace nada ahora mismo.
    Nothing,
    Title,
    Line,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item<A> {
    /// Nombre de su símbolo, si tiene.
    pub icon: &'static str,
    pub text: String,
    /// Muestra de un color, en lugar del símbolo.
    pub swatch: Option<Color>,
    /// Su dibujo, en lugar del símbolo: el número de su imagen, si ya se tiene.
    pub image: Option<u64>,
    /// Atajo de teclado que hace lo mismo.
    pub keys: String,
    pub danger: bool,
    pub does: Does<A>,
}

impl<A> Item<A> {
    fn with(icon: &'static str, text: impl Into<String>, does: Does<A>) -> Self {
        Self { icon, text: text.into(), swatch: None, image: None, keys: String::new(), danger: false, does }
    }
    pub fn new(icon: &'static str, text: impl Into<String>, act: A) -> Self {
        Self::with(icon, text, Does::Act(act))
    }
    pub fn switch(icon: &'static str, text: impl Into<String>, on: bool, act: A) -> Self {
        Self::with(icon, text, Does::Switch(on, act))
    }
    pub fn more(icon: &'static str, text: impl Into<String>, items: Vec<Item<A>>) -> Self {
        Self::with(icon, text, Does::More(items))
    }
    pub fn title(text: impl Into<String>) -> Self {
        Self::with("", text, Does::Title)
    }
    pub fn line() -> Self {
        Self::with("", "", Does::Line)
    }
    pub fn keys(self, keys: impl Into<String>) -> Self {
        Self { keys: keys.into(), ..self }
    }
    pub fn swatch(self, color: Color) -> Self {
        Self { swatch: Some(color), ..self }
    }
    pub fn image(self, image: Option<u64>) -> Self {
        Self { image, ..self }
    }
    pub fn danger(self) -> Self {
        Self { danger: true, ..self }
    }
    /// Lo deja a la vista pero apagado si ahora mismo no sirve.
    pub fn only_if(self, useful: bool) -> Self {
        if useful { self } else { Self { does: Does::Nothing, ..self } }
    }
    /// Se puede elegir.
    pub fn active(&self) -> bool {
        matches!(self.does, Does::Act(_) | Does::Switch(..) | Does::More(_))
    }
    fn height(&self) -> f32 {
        match self.does {
            Does::Line => 9.0,
            Does::Title => 26.0,
            _ => ROW,
        }
    }
}

/// Quita las líneas que no separan nada: al principio, al final y repetidas.
pub fn tidy<A>(items: Vec<Item<A>>) -> Vec<Item<A>> {
    let line = |i: &Item<A>| matches!(i.does, Does::Line);
    let mut out: Vec<Item<A>> = vec![];
    for i in items {
        if !line(&i) || out.last().is_some_and(|l| !line(l)) {
            out.push(i);
        }
    }
    while out.last().is_some_and(line) {
        out.pop();
    }
    out
}

const ROW: f32 = 31.0;
const PAD: f32 = 6.0;
/// De la orilla del elemento al texto, con sitio para el símbolo.
const TEXT: f32 = 38.0;
const RIGHT: f32 = 12.0;

/// El menú y su tamaño, en puntos. Cada elemento que se puede elegir responde con
/// [`Command::Pick`] y su posición.
pub fn draw<A>(items: &[Item<A>], selected: Option<usize>, k: &Look, m: &dyn Measure) -> ((f32, f32), Scene) {
    let k = &Look { radius: 12.0, ..k.clone() };
    let (font, small) = (k.font(13.0, 400), k.font(11.5, 400));
    let symbols = items.iter().any(|i| !i.icon.is_empty() || i.swatch.is_some());
    let left = if symbols { TEXT } else { RIGHT + 2.0 };
    let side = |i: &Item<A>| match i.does {
        Does::Switch(..) | Does::More(_) => 34.0,
        _ if i.keys.is_empty() => 0.0,
        _ => 26.0 + m.text(&i.keys, &small).0,
    };
    let wide = items.iter().map(|i| m.text(&i.text, &font).0 + side(i)).fold(0.0, f32::max);
    let w = (left + wide + RIGHT + 2.0 * PAD).clamp(190.0, 400.0).ceil();
    let h = items.iter().map(Item::height).sum::<f32>() + 2.0 * PAD;
    let mut s = k.frame(w, h);
    let mut y = PAD;
    for (n, i) in items.iter().enumerate() {
        let row = RectF::new(PAD, y, w - 2.0 * PAD, i.height());
        y += row.h;
        let line = |x: f32, right: f32| RectF::new(row.x + x, row.y, row.w - x - right, row.h);
        match i.does {
            Does::Line => {
                s.rect(RectF::new(row.x + 8.0, row.y + 4.0, row.w - 16.0, 1.0), 0.0, k.text.faded(0.12));
                continue;
            }
            Does::Title => {
                s.text(line(RIGHT, RIGHT), i.text.clone(), &k.font(11.5, 600), k.dim, Align::Left);
                continue;
            }
            _ => {}
        }
        if i.active() {
            s.click(row, 7.0, Command::Pick(n));
            if selected == Some(n) {
                s.rect(row, 7.0, k.hover());
            }
        }
        let color = match (i.active(), i.danger) {
            (false, _) => k.dim.faded(0.6),
            (true, true) => k.danger,
            _ => k.text,
        };
        if let Some(c) = i.swatch {
            s.rect(RectF::new(row.x + 12.0, row.y + (row.h - 14.0) / 2.0, 14.0, 14.0), 7.0, c);
        } else if let Some(image) = i.image {
            let rect = RectF::new(row.x + 11.0, row.y + (row.h - 16.0) / 2.0, 16.0, 16.0);
            s.ops.push(Op::Image { rect, image, alpha: 1.0 });
        } else if !i.icon.is_empty() {
            s.text(RectF::new(row.x + 8.0, row.y, 22.0, row.h), glyph(i.icon), &k.symbols(14.0), color, Align::Center);
        }
        s.text(line(left, RIGHT + side(i)), i.text.clone(), &font, color, Align::Left);
        let mark = |s: &mut Scene, name, color| {
            s.text(
                RectF::new(row.right() - 30.0, row.y, 22.0, row.h),
                glyph(name),
                &k.symbols(12.0),
                color,
                Align::Center,
            );
        };
        match &i.does {
            Does::Switch(true, _) => mark(&mut s, "check", k.ink()),
            Does::More(_) => mark(&mut s, "forward", k.dim),
            _ if !i.keys.is_empty() => {
                s.text(line(left, RIGHT), i.keys.clone(), &small, k.dim, Align::Right);
            }
            _ => {}
        }
    }
    ((w, h), s)
}

/// El mismo menú con otra forma de decir lo que hace cada elemento, también los de los submenús.
pub fn map<A, B>(items: Vec<Item<A>>, to: &mut impl FnMut(A) -> B) -> Vec<Item<B>> {
    let mut out = Vec::with_capacity(items.len());
    for Item { icon, text, swatch, image, keys, danger, does } in items {
        let does = match does {
            Does::Act(a) => Does::Act(to(a)),
            Does::Switch(on, a) => Does::Switch(on, to(a)),
            Does::More(v) => Does::More(map(v, to)),
            Does::Nothing => Does::Nothing,
            Does::Title => Does::Title,
            Does::Line => Does::Line,
        };
        out.push(Item { icon, text, swatch, image, keys, danger, does });
    }
    out
}

/// Cambia lo que hace cada elemento por un número, y dice qué era cada uno.
pub fn numbered<A>(items: Vec<Item<A>>) -> (Vec<Item<usize>>, Vec<A>) {
    let mut acts = vec![];
    let items = map(items, &mut |a| {
        acts.push(a);
        acts.len() - 1
    });
    (items, acts)
}

/// Dónde está ahora lo que había en un puesto, si sigue en el menú. Se le conoce por lo que dice y, si lo dicen varios,
/// por cuántos lo decían antes que él.
pub fn follow<A>(was: &[Item<A>], now: &[Item<A>], n: usize) -> Option<usize> {
    let is_it = |i: &Item<A>| i.text == was[n].text;
    let before = was[..n].iter().filter(|i| is_it(i)).count();
    now.iter().enumerate().filter(|(_, i)| is_it(i)).nth(before).map(|(i, _)| i)
}

/// Dicen lo mismo, aunque haya cambiado cómo está algo o lo que hace: se puede poner uno en lugar del
/// otro mientras se mira, sin que nada cambie de sitio.
pub fn alike<A>(a: &[Item<A>], b: &[Item<A>]) -> bool {
    let same = |(a, b): (&Item<A>, &Item<A>)| {
        a.text == b.text
            && match (&a.does, &b.does) {
                (Does::More(a), Does::More(b)) => alike(a, b),
                (Does::More(_), _) | (_, Does::More(_)) => false,
                _ => true,
            }
    };
    a.len() == b.len() && a.iter().zip(b).all(same)
}

/// Dónde va el menú de un botón, que mide eso: debajo, o encima si no cabe. Devuelve si va encima.
pub fn beside(of: Rect, (w, h): (i32, i32), area: Rect, gap: i32) -> (Rect, bool) {
    let x = of.x.min(area.right() - w).max(area.x);
    let (above, below) = (of.y - gap - h, of.bottom() + gap);
    let fits = below + h <= area.bottom();
    let y = if fits || above < area.y { below.min(area.bottom() - h).max(area.y) } else { above };
    (Rect::new(x, y, w, h), !fits && above >= area.y)
}

/// Dónde está un elemento dentro del menú: su altura desde arriba.
pub fn top_of<A>(items: &[Item<A>], n: usize) -> f32 {
    PAD + items.iter().take(n).map(Item::height).sum::<f32>()
}

/// El siguiente elemento que se puede elegir, dando la vuelta.
pub fn step<A>(items: &[Item<A>], from: Option<usize>, by: i32) -> Option<usize> {
    let n = items.len() as i32;
    let start = match from {
        Some(i) => i as i32,
        None if by > 0 => -1,
        None => n,
    };
    (1..=n).map(|k| (start + k * by.signum()).rem_euclid(n) as usize).find(|i| items[*i].active())
}

/// El siguiente que empieza por esa letra, y si es el único.
pub fn by_letter<A>(items: &[Item<A>], from: Option<usize>, letter: char) -> Option<(usize, bool)> {
    let same = |i: &usize| {
        let first = items[*i].text.chars().next();
        items[*i].active() && first.is_some_and(|c| plain(c) == plain(letter))
    };
    let all: Vec<usize> = (0..items.len()).filter(same).collect();
    let next = all.iter().find(|i| from.is_none_or(|f| **i > f)).or(all.first())?;
    Some((*next, all.len() == 1))
}

fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::tests::{Mono, inside, look};
    use crate::ui::Flow;

    fn sample() -> Vec<Item<u8>> {
        vec![
            Item::title("Ventanas"),
            Item::new("window", "Una ventana con un título bastante largo", 1).keys("Alt+1"),
            Item::line(),
            Item::switch("pin", "Anclar", true, 2),
            Item::new("close", "Cerrar", 3).only_if(false),
            Item::more("layout", "Mover a", vec![Item::new("", "Uno", 4)]),
            Item::new("close", "Ámbar", 5).danger(),
        ]
    }

    fn clicks(s: &Scene) -> Vec<usize> {
        s.hits.iter().filter_map(|h| if let Command::Pick(i) = h.command { Some(i) } else { None }).collect()
    }

    #[test]
    fn solo_se_pulsa_lo_que_hace_algo() {
        let ((w, h), s) = draw(&sample(), Some(3), &look(), &Mono);
        inside((w, h), &s);
        assert_eq!(clicks(&s), [1, 3, 5, 6]);
        let at = |i: usize| s.hits.iter().find(|h| h.command == Command::Pick(i)).unwrap().rect.y;
        for i in [1, 3, 5, 6] {
            assert_eq!(at(i), top_of(&sample(), i));
        }
    }

    #[test]
    fn el_atajo_no_pisa_al_texto() {
        let ((w, _), s) = draw(&sample(), None, &look(), &Mono);
        let place = |t: &str| {
            s.ops.iter().find_map(|o| match o {
                Op::Text { rect, text, flow, font, .. } if text.starts_with(t) => {
                    let wide = Mono.text(text, font).0.min(rect.w);
                    Some(if *flow == Flow::Line(Align::Right) {
                        (rect.right() - wide, rect.right())
                    } else {
                        (rect.x, rect.x + wide)
                    })
                }
                _ => None,
            })
        };
        let (text, keys) = (place("Una ventana").unwrap(), place("Alt+1").unwrap());
        assert!(text.1 <= keys.0 && keys.1 <= w, "{text:?} {keys:?}");
    }

    /// En un menú abierto se sigue en lo mismo aunque cambie lo que lleva. Hay dos tipos de archivo que se llaman igual.
    #[test]
    fn se_sigue_en_lo_mismo() {
        let of = |texts: &str| texts.split(' ').map(|t| Item::new("", t, ())).collect::<Vec<_>>();
        let was = of("a b c b");
        for (now, want) in [
            ("a b c b", [Some(0), Some(1), Some(2), Some(3)]),
            ("x a b b c", [Some(1), Some(2), Some(4), Some(3)]),
            ("b c", [None, Some(0), Some(1), None]),
        ] {
            assert_eq!([0, 1, 2, 3].map(|n| follow(&was, &of(now), n)), want, "{now}");
        }
    }

    /// Lo que tiene su propio dibujo lo enseña donde iría el símbolo, y el símbolo mientras no se tenga.
    #[test]
    fn con_un_dibujo_en_lugar_del_simbolo() {
        let of =
            |image| draw(&[Item::new("file", "Uno", 1).image(image), Item::new("", "Dos", 2)], None, &look(), &Mono);
        let (size, s) = of(Some(7));
        inside(size, &s);
        let symbols =
            |s: &Scene| s.ops.iter().filter(|o| matches!(o, Op::Text { text, .. } if *text == glyph("file"))).count();
        let images = |s: &Scene| -> Vec<_> {
            s.ops
                .iter()
                .filter_map(
                    |o| if let Op::Image { rect, image, alpha } = o { Some((*rect, *image, *alpha)) } else { None },
                )
                .collect()
        };
        let y = top_of(&sample()[..0], 0) + (ROW - 16.0) / 2.0;
        assert_eq!((symbols(&s), images(&s)), (0, vec![(RectF::new(PAD + 11.0, y, 16.0, 16.0), 7, 1.0)]));
        let (without, s) = of(None);
        assert_eq!(
            (symbols(&s), images(&s), without),
            (1, vec![], size),
            "sin él, el símbolo, y todo en el mismo sitio"
        );
    }

    #[test]
    fn el_teclado_salta_lo_que_no_se_puede_elegir() {
        let m = sample();
        assert_eq!(step(&m, None, 1), Some(1));
        assert_eq!(step(&m, Some(1), 1), Some(3));
        assert_eq!(step(&m, Some(3), 1), Some(5));
        assert_eq!(step(&m, Some(6), 1), Some(1));
        assert_eq!(step(&m, None, -1), Some(6));
        assert_eq!(step(&m, Some(1), -1), Some(6));
        assert_eq!(step(&[Item::<u8>::line()], None, 1), None);
    }

    #[test]
    fn por_la_primera_letra() {
        let m = sample();
        assert_eq!(by_letter(&m, None, 'A'), Some((3, false)));
        assert_eq!(by_letter(&m, Some(3), 'a'), Some((6, false)));
        assert_eq!(by_letter(&m, Some(6), 'á'), Some((3, false)));
        assert_eq!(by_letter(&m, None, 'm'), Some((5, true)));
        assert_eq!(by_letter(&m, None, 'c'), None);
    }

    #[test]
    fn cada_elemento_con_su_numero() {
        let (items, acts) = numbered(sample());
        assert_eq!(acts, [1, 2, 4, 5]);
        let same = |a: &Item<usize>, b: &Item<u8>| (&a.text, a.icon, a.danger) == (&b.text, b.icon, b.danger);
        assert_eq!(numbered(vec![Item::new("", "Uno", 1).image(Some(7))]).0[0].image, Some(7));
        assert!(items.len() == 7 && items.iter().zip(&sample()).all(|(a, b)| same(a, b)));
        assert_eq!((&items[1].does, &items[3].does), (&Does::Act(0), &Does::Switch(true, 1)));
        // Lo apagado sigue apagado, y los del submenú siguen la cuenta.
        assert_eq!(items[4].does, Does::Nothing);
        assert!(matches!(&items[5].does, Does::More(v) if v[0].does == Does::Act(2)), "{:?}", items[5]);
        assert_eq!(items[6].does, Does::Act(3));
    }

    #[test]
    fn el_mismo_menu_con_otra_forma_de_decir_lo_que_hace() {
        let ten = map(sample(), &mut |n| u32::from(n) * 10);
        let (items, acts) = numbered(sample());
        assert_eq!(numbered(ten), (items, acts.into_iter().map(|n| u32::from(n) * 10).collect()));
    }

    #[test]
    fn sin_lineas_de_mas() {
        let line = Item::<u8>::line;
        let one = || Item::new("", "x", 1);
        let n = |v| tidy(v).iter().map(|i| matches!(i.does, Does::Line)).collect::<Vec<_>>();
        assert_eq!(n(vec![line(), one(), line(), line(), one(), line()]), [false, true, false]);
        assert!(n(vec![line()]).is_empty());
    }

    #[test]
    fn es_el_mismo_menu_mientras_diga_lo_mismo() {
        let of = |on: bool, inner: &str| {
            let own = vec![Item::new("", "Uno", 1), Item::new("", inner, 2)];
            vec![Item::switch("wifi", "Wi-Fi", on, u8::from(on)), Item::line(), Item::more("", "Más", own)]
        };
        let is = of(true, "Dos");
        assert!(alike(&is, &of(true, "Dos")));
        assert!(alike(&is, &of(false, "Dos")), "puede cambiar cómo está y lo que hace");
        assert!(!alike(&is, &of(true, "Tres")), "también cuentan los submenús");
        assert!(!alike(&is, &is[..2]) && !alike(&is[..2], &is));
        let closed = vec![is[0].clone(), is[1].clone(), Item::new("", "Más", 1)];
        assert!(!alike(&is, &closed) && !alike(&closed, &is), "uno se abre y el otro no");
    }

    #[test]
    fn el_de_un_boton_va_debajo_o_encima_si_no_cabe() {
        let area = Rect::new(10, 20, 1000, 800);
        let of = |x, y, h| beside(Rect::new(x, y, 150, 50), (200, h), area, 4);
        assert_eq!(of(100, 100, 300), (Rect::new(100, 154, 200, 300), false));
        assert_eq!(of(100, 700, 300), (Rect::new(100, 396, 200, 300), true));
        // Justo, sin que sobre nada.
        assert_eq!(of(100, 466, 300), (Rect::new(100, 520, 200, 300), false));
        assert_eq!(of(100, 467, 300), (Rect::new(100, 163, 200, 300), true));
        // Sin salirse por los lados.
        assert_eq!((of(900, 100, 300).0.x, of(-50, 100, 300).0.x), (810, 10));
        // Donde no cabe ni encima ni debajo, tapando el botón.
        assert_eq!(of(100, 400, 700), (Rect::new(100, 120, 200, 700), false));
        assert_eq!(of(100, 400, 900).0.y, 20, "lo primero, que se vea dónde empieza");
    }
}
