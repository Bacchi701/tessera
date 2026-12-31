//! Cómo se ve la vista rápida, en puntos: una tarjeta por encima de toda la ventana. Cuándo se abre y qué se ve en ella
//! está en [`crate::browse_peek`].

use crate::book::Book;
use crate::browse::{Browse, Kit, Large};
use crate::browse_facts::{lasts, measures};
use crate::browse_menu::Act;
use crate::browse_peek::Inside;
use crate::browse_view::{self, BAR, CAP, GAP, above, bar, cap, face, free, piece, rim, when};
use crate::brush::{self, Brush, Face};
use crate::disk_view::amount;
use crate::folder::AWAY;
use crate::notes_view::grouped;
use crate::pad::Ink;
use crate::photo_view::SHEER;
use crate::ui::{Align, Color, Font, Op, RectF, Scroll};

/// Lo que se ve de la ventana alrededor de la tarjeta.
const FAR: f32 = 24.0;
/// Lo que mide arriba, donde están su nombre y los botones, y abajo, donde se dice lo que es.
const HEAD: f32 = 40.0;
const FOOT: f32 = 28.0;
const PAD: f32 = 14.0;
/// El icono de lo que no se puede enseñar, y a cuánto de él va lo que se dice.
const ICON: f32 = 128.0;
const APART: f32 = 16.0;
const LINE: f32 = 20.0;
/// A cuánto de la orilla y de las rayas va un texto.
const SIDE: f32 = 16.0;
const TOP: f32 = 10.0;
/// El color de una página.
const PAPER: Color = Color { r: 255, g: 255, b: 255, a: 255 };

/// La letra de los textos, para [`Kit::page`].
pub fn page_font() -> Font {
    Font::new("Consolas", 13.0, 400)
}

/// La tarjeta y, dentro de ella, el hueco de lo que se enseña.
pub(crate) fn places((w, h): (f32, f32)) -> (RectF, RectF) {
    let far = if w < 520.0 || h < 400.0 { GAP } else { FAR };
    let card = RectF::new(0.0, 0.0, w, h).inset(far);
    (card, RectF { y: card.y + HEAD, h: card.h - HEAD - FOOT, ..card })
}

/// Lo más que puede medir una imagen, en píxeles.
pub(crate) fn hall(kit: &Kit) -> (u32, u32) {
    let r = places(kit.room).1.inset(GAP);
    ((r.w * kit.scale) as u32, (r.h * kit.scale) as u32)
}

/// Dónde se lee un texto y, a su derecha, la barra.
pub(crate) fn sheet(kit: &Kit) -> (RectF, RectF) {
    let inner = places(kit.room).1;
    let bar = RectF { x: inner.right() - BAR, w: BAR, ..inner };
    let (x, y) = (kit.snap(inner.x + SIDE), kit.snap(inner.y + TOP));
    let (right, bottom) = (kit.snap(bar.x - SIDE / 2.0), kit.snap(inner.bottom() - TOP));
    (RectF::new(x, y, right - x, bottom - y), bar)
}

/// Dónde se ven las páginas de un documento. Haya barra o no, van en medio.
pub(crate) fn pages(kit: &Kit) -> RectF {
    let r = places(kit.room).1;
    let [x, y, right, bottom] = [r.x + BAR, r.y, r.right() - BAR, r.bottom()].map(|v| kit.snap(v));
    RectF::new(x, y, right - x, bottom - y)
}

/// La marca de la barra. Si se ve todo, no mide nada.
pub(crate) fn mark(b: &mut Browse, kit: &Kit) -> RectF {
    let all = sheet(kit).1;
    if let Some(book) = b.book() {
        return browse_view::mark(&book.roll, &all, kit);
    }
    let bar = b.sheet_mut().and_then(|pad| pad.view(kit.page).bar());
    let place = |bar| {
        let (y, h) = brush::mark(all.h, bar);
        RectF { y: all.y + y, h, ..all }
    };
    bar.map(place).unwrap_or_default()
}

/// Por encima de la ventana, que se ve apagada. Al pulsar fuera de la tarjeta se cierra.
pub(crate) fn draw(v: &mut Brush<Act>, b: &mut Browse, kit: &Kit) {
    let Some(i) = b.seen() else { return };
    b.open_book(kit);
    let (card, inner) = places(kit.room);
    let all = RectF::new(0.0, 0.0, kit.room.0, kit.room.1);
    v.s.rect(all, 0.0, kit.look.solid().faded(0.65));
    v.area(all, Act::Peek);
    above(v, card);
    v.area(card, Act::Peeked);
    head(v, b, i, &card, kit);
    match b.seen_large(kit) {
        Large::Here { image, size, part, .. } => large(v, &inner, image, size, part, kit),
        got if b.is_bare(got, kit.now) => bare(v, b, i, &inner, kit),
        _ => {}
    }
    if let Some(pad) = b.sheet_mut() {
        let ((r, all), font, text) = (sheet(kit), page_font(), kit.look.text);
        let ink = Ink { font: &font, text, picked: Color::default(), caret: None, found: None, wrong: None };
        pad.draw(&mut v.s, (r.x, r.y), &ink, kit.page);
        bar(v, all, mark(b, kit), Act::PeekBar);
    }
    if let Some(book) = b.book() {
        leaves(v, b, i, book, kit);
        bar(v, sheet(kit).1, mark(b, kit), Act::PeekBar);
    }
    foot(v, b, i, &card, kit);
}

/// Cómo se llama y lo que se puede hacer.
fn head(v: &mut Brush<Act>, b: &Browse, i: usize, card: &RectF, kit: &Kit) {
    let k = kit.look;
    let open = b.say("Abrir", "Open");
    let caps = [
        (CAP, Face::Symbol("close"), Act::Peek),
        (v.wide(open, 13.0) + 2.0 * PAD, Face::Text(open), Act::Open),
        (CAP, Face::Symbol("forward"), Act::PeekOn(true)),
        (CAP, Face::Symbol("back"), Act::PeekOn(false)),
    ];
    let far = (HEAD - CAP) / 2.0;
    let mut right = card.right() - far;
    for (wide, face, act) in caps {
        let r = RectF::new(right - wide, card.y + far, wide, CAP);
        match face {
            Face::Symbol(name) => cap(v, b, kit.now, r, name, act),
            Face::Text(_) => v.cap(r, face, act, false),
        }
        right = r.x - 4.0;
    }
    let name = RectF::new(card.x + PAD, card.y, right - GAP - card.x - PAD, HEAD);
    v.s.text(name, b.label(i), &k.font(13.0, 600), k.text, Align::Left);
    v.line(RectF::new(card.x, card.y + HEAD - 1.0, card.w, 1.0));
}

/// Lo que es y, si hay varios elegidos, cuál de ellos.
fn foot(v: &mut Brush<Act>, b: &Browse, i: usize, card: &RectF, kit: &Kit) {
    let (t, k) = (b.tab(), kit.look);
    let r = RectF::new(card.x + PAD, card.bottom() - FOOT, card.w - 2.0 * PAD, FOOT);
    v.line(RectF { x: card.x, w: card.w, h: 1.0, ..r });
    let (n, mut wide) = (t.shown.all[i], r.w);
    let number = |n: usize| grouped(n, b.here.group);
    if t.pick.many() > 1 {
        let at = number(1 + t.pick.all().take_while(|own| *own < i).count());
        let text = format!("{at} {} {}", b.say("de", "of"), number(t.pick.many()));
        let own = v.wide(&text, 12.0);
        wide -= own + GAP;
        v.text(RectF { x: r.right() - own, w: own, ..r }, &text, 12.0, k.dim, Align::Left);
    }
    let (item, is_drive) = (t.list.at(n), drive(b, i).is_some());
    let size = (!t.list.is_folder(n)).then(|| amount(item.size, b.here.spanish));
    let kind = (!is_drive).then(|| t.list.kind(n).name.clone());
    let goes_on = matches!(b.seen_inside(), Some(Inside::Text { goes_on: true, .. }));
    let begins = goes_on.then(|| b.say("Solo se ve el principio", "Only the beginning is shown").into());
    let part = begins.or_else(|| {
        let ((at, many), moves) = (b.seen_page(kit.now)?, b.book()?.moves());
        Some(match many {
            1 => format!("1 {}", b.say("página", "page")),
            _ if moves => {
                format!("{} {} {} {}", b.say("Página", "Page"), number(at), b.say("de", "of"), number(many))
            }
            _ => format!("{} {}", number(many), b.say("páginas", "pages")),
        })
    });
    let is_picture = b.seen_inside() == Some(&Inside::Picture);
    let facts = is_picture.then(|| kit.art.facts(&piece(b, i, 0.0), true)).flatten().unwrap_or_default();
    let own = [measures(&facts), lasts(&facts).map(String::from)];
    let all = [kind, size, Some(when(item.changed, b, kit)), part].into_iter().chain(own).flatten();
    let all: Vec<_> = all.filter(|text| !text.is_empty()).collect();
    v.text(RectF { w: wide, ..r }, &all.join("  ·  "), 12.0, k.dim, Align::Left);
}

/// Dónde va, en píxeles enteros, lo de ese tamaño en medio de un hueco. Solo es esa parte de una imagen; lo segundo, dónde
/// va ella entera.
pub(crate) fn middle(r: &RectF, (w, h): (f32, f32), part: (f32, f32), kit: &Kit) -> (RectF, RectF) {
    let place = |x: f32, y: f32, w: f32, h: f32| {
        let [x, y, w, h] = [x, y, w, h].map(|v| v / kit.scale);
        RectF::new(x, y, w, h)
    };
    let middle = |at: f32, long: f32, own: f32| ((at + long / 2.0) * kit.scale - own / 2.0).round();
    let (x, y) = (middle(r.x, r.w, w), middle(r.y, r.h, h));
    let (wide, high) = ((w / part.0).round(), (h / part.1).round());
    (place(x, y, w, h), place(x - ((wide - w) / 2.0).floor(), y - ((high - h) / 2.0).floor(), wide, high))
}

/// Una imagen en medio. Solo se ve esa parte de ella.
fn large(v: &mut Brush<Act>, r: &RectF, image: u64, size: (f32, f32), part: (f32, f32), kit: &Kit) {
    let (own, rect) = middle(r, size, part, kit);
    v.s.rect(own, 0.0, SHEER);
    v.s.list(Scroll { clip: own, by: 0.0, long: 0.0 });
    v.s.ops.push(Op::Image { rect, image, alpha: 1.0 });
    v.s.end_list(Color::default());
    rim(v, own, 1.0, kit);
}

/// Las páginas que se ven de un documento, cada una con una raya alrededor. Las que aún no están, en blanco.
fn leaves(v: &mut Brush<Act>, b: &Browse, i: usize, book: &Book, kit: &Kit) {
    let (r, now, of, asks) = (pages(kit), kit.now, piece(b, i, 0.0), b.is_steady(kit));
    let image = |n: usize| kit.art.page(&of, n as u32, book.size(n), asks);
    let seen = book.seen(now, 0.0);
    v.s.list(Scroll { clip: r, by: book.by(now), long: 0.0 });
    for n in seen.clone() {
        let own = book.place(n, now);
        let own = RectF { x: r.x + own.x, y: r.y + own.y, ..own };
        match image(n) {
            Some(image) => v.s.ops.push(Op::Image { rect: own, image, alpha: 1.0 }),
            None => v.s.rect(own, 0.0, PAPER),
        }
        rim(v, own, 1.0, kit);
    }
    v.s.end_list(Color::default());
    // Las que están a punto de verse, para que no salgan en blanco.
    book.seen(now, r.h / 2.0).filter(|n| !seen.contains(n)).for_each(|n| _ = image(n));
}

/// Lo que no se puede enseñar: su icono y lo que se sabe de ello. El renglón tiene su sitio aunque aún no se sepa nada,
/// para que el icono no se mueva al llegar.
fn bare(v: &mut Brush<Act>, b: &Browse, i: usize, r: &RectF, kit: &Kit) {
    let y = r.y + ((r.h - ICON - APART - LINE) / 2.0).round();
    face(v, &piece(b, i, ICON), RectF::new(r.x + (r.w - ICON) / 2.0, y, ICON, ICON), false, 1.0, kit);
    let line = RectF::new(r.x + PAD, y + ICON + APART, r.w - 2.0 * PAD, LINE);
    v.text(line, &known(b, i), 13.0, kit.look.dim, Align::Center);
}

/// La unidad que es, si es una.
fn drive(b: &Browse, i: usize) -> Option<&crate::browse::Drive> {
    b.drive(&b.tab().path(i)?)
}

/// De una unidad, lo que le queda; de una carpeta, lo que lleva dentro; de un archivo, si está vacío.
fn known(b: &Browse, i: usize) -> String {
    let t = b.tab();
    if let Some(d) = drive(b, i) {
        return free(b, d);
    }
    if t.list.at(t.shown.all[i]).bits & AWAY != 0 {
        return b.say("Solo en la nube", "Only in the cloud").into();
    }
    let (folders, files, bytes, is_over) = match b.seen_inside() {
        Some(Inside::Folder { folders, files, bytes, is_over }) => (folders, files, bytes, is_over),
        // Un texto que no se lee.
        Some(Inside::Text { .. }) => return b.say("Está vacío", "Empty").into(),
        Some(Inside::Pages) if b.is_locked() => {
            return b.say("Está protegido y aquí no se puede ver", "Protected, so it can't be shown here").into();
        }
        _ => return String::new(),
    };
    let all = tally(b, *folders, *files);
    let size = if *files > 0 { format!("  ·  {}", amount(*bytes, b.here.spanish)) } else { String::new() };
    match (all.is_empty(), is_over) {
        (true, true) => b.say("Está vacía", "Empty").into(),
        (true, false) => String::new(),
        (false, _) => format!("{all}{size}{}", if *is_over { "" } else { "…" }),
    }
}

/// Tantos archivos y tantas carpetas, sin los que no haya.
pub(crate) fn tally(b: &Browse, folders: usize, files: usize) -> String {
    let part = |n: usize, (one, many): (&str, &str)| {
        (n > 0).then(|| format!("{} {}", grouped(n, b.here.group), if n == 1 { one } else { many }))
    };
    let (file, folder) = match b.here.spanish {
        true => (("archivo", "archivos"), ("carpeta", "carpetas")),
        false => (("file", "files"), ("folder", "folders")),
    };
    [part(files, file), part(folders, folder)].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::album::What;
    use crate::browse::tests::{Desk, all};
    use crate::browse::{Art, Ask, Pages, Picture, Piece};
    use crate::browse_facts::Fact;
    use crate::browse_peek::Inside;
    use crate::browse_view::MIN;
    use crate::browse_view::tests::*;
    use crate::panels::tests::paints;
    use crate::slide::tests::Sheet;
    use crate::tab::View;
    use crate::ui::{Align, Color, Flow, Op, Scene};
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    fn window(d: &Desk) -> RectF {
        RectF::new(0.0, 0.0, d.room.0, d.room.1)
    }

    /// El color con el que se tapa la ventana.
    fn veil() -> Color {
        paints().background.faded(0.65)
    }

    /// Elige uno y lo ve.
    fn see(d: &mut Desk, name: &str) {
        let i = d.b.find(name).unwrap();
        d.click(Act::Item(i));
        d.key("space");
        assert_eq!(d.b.seen(), Some(i));
    }

    fn with(name: &str) -> Desk {
        let mut d = full();
        see(&mut d, name);
        d
    }

    /// Lo que se pinta de la tarjeta, sin lo que tiene debajo.
    fn card(d: &mut Desk) -> Scene {
        let mut s = d.draw().0;
        let own = |o: &Op| matches!(o, Op::Rect { color, .. } if *color == veil());
        let at = s.ops.iter().position(own).expect("la vista rápida no se ve");
        s.ops.drain(..=at);
        s
    }

    /// Lo que se lee en ella: arriba, en medio y abajo. A la derecha, después de una raya.
    fn says(d: &mut Desk) -> [String; 3] {
        let (_, inner) = places(d.room);
        let mut out = [const { String::new() }; 3];
        let mut all = read(&card(d)).0;
        all.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
        for w in all {
            let own = &mut out[if w.at.bottom() <= inner.y {
                0
            } else if w.at.y >= inner.bottom() {
                2
            } else {
                1
            }];
            if !own.is_empty() {
                own.push_str(" | ");
            }
            own.push_str(&w.text);
        }
        out
    }

    /// Los iconos y las imágenes que hay en ella: dónde, y de cuál.
    fn icons(d: &mut Desk) -> Vec<(RectF, u64)> {
        let own = |o: &Op| if let Op::Image { rect, image, .. } = o { Some((*rect, *image)) } else { None };
        card(d).ops.iter().filter_map(own).collect()
    }

    fn folder(folders: usize, files: usize, bytes: u64, is_over: bool) -> Inside {
        Inside::Folder { folders, files, bytes, is_over }
    }

    /// Un texto de tantas líneas: «línea 0», «línea 1»…
    fn text(lines: usize, goes_on: bool) -> Inside {
        Inside::Text { start: (0..lines).map(|i| format!("línea {i}\n")).collect(), goes_on }
    }

    /// Con un texto de cien líneas.
    fn long() -> Desk {
        let mut d = with("acta.docx");
        d.tells(text(100, false));
        d
    }

    /// Los renglones que se leen: el primero, el último y cuántos son.
    fn lines(d: &mut Desk) -> (String, String, usize) {
        let own = |o: &Op| match o {
            Op::Text { text, font, .. } if font.family == "Consolas" => Some(text.clone()),
            _ => None,
        };
        let all: Vec<_> = card(d).ops.iter().filter_map(own).collect();
        (all.first().cloned().unwrap_or_default(), all.last().cloned().unwrap_or_default(), all.len())
    }

    fn first(d: &mut Desk) -> String {
        lines(d).0
    }

    /// Nada se sale de la tarjeta ni se tapa, en todos los tamaños.
    #[test]
    fn todo_cabe_en_la_tarjeta() {
        type Ready = fn() -> Desk;
        let all: [(&str, Ready); 9] = [
            ("un archivo", || with("acta.docx")),
            ("un documento", || paper(&[(794.0, 1123.0); 12345]).0),
            ("una página", || paper(&[(20.0, 10.0)]).0),
            ("un texto", || {
                let mut d = with("acta.docx");
                d.tells(Inside::Text { start: "Un renglón de los largos. ".repeat(12), goes_on: true });
                d
            }),
            ("un nombre largo", || {
                with("un nombre larguísimo que no cabe en la columna del nombre de ninguna manera.mp3")
            }),
            ("una carpeta", || {
                let mut d = with("Facturas");
                d.tells(folder(1_234_567, 12_345_678, 1 << 50, false));
                d
            }),
            ("de la nube", || with("apuntes 2.pdf")),
            ("de varios", || {
                let mut d = with("acta.docx");
                d.key("ctrl+a");
                d
            }),
            ("una unidad", || {
                let mut d = Desk::home();
                d.look = Box::leak(Box::new(paints()));
                see(&mut d, r"C:\");
                d
            }),
        ];
        for room in ROOMS {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for (name, ready) in &all {
                    for spanish in [true, false] {
                        let mut d = ready();
                        (d.room, d.scale, d.b.here.spanish) = (room, scale, spanish);
                        d.wait(1.0);
                        eprintln!("{name}, {room:?}, {scale}, {spanish}");
                        let (card_place, inner) = places(room);
                        let is_in = |r: &RectF, all: &RectF| {
                            r.x >= all.x && r.y >= all.y && r.right() <= all.right() && r.bottom() <= all.bottom()
                        };
                        assert!(is_in(&card_place, &window(&d)) && is_in(&inner, &card_place) && inner.h >= 200.0);
                        let s = card(&mut d);
                        let (words, signs) = read(&s);
                        assert!(words.len() >= 3, "{words:?}");
                        let all: Vec<_> = words.iter().chain(&signs).collect();
                        for (i, a) in all.iter().enumerate() {
                            assert!(is_in(&a.at, &card_place) && a.at.w >= 10.0 && a.at.h >= 10.0, "{a:?}");
                            let mut rest = all[i + 1..].iter();
                            assert!(rest.all(|b| !a.at.inset(0.5).meets(&b.at.inset(0.5))), "{a:?}: {all:?}");
                        }
                        let whole = window(&d);
                        let own = acts(&mut d, whole);
                        assert!(own.contains(&Act::Peek) && own.contains(&Act::Open), "{own:?}");
                    }
                }
            }
        }
    }

    /// La ventana se ve apagada, y la tarjeta no deja ver lo que tiene debajo. Tampoco sobre vidrio.
    #[test]
    fn va_por_encima_de_todo() {
        let mut d = with("acta.docx");
        let (own, all) = (places(d.room).0, window(&d));
        assert_eq!(own, RectF::new(24.0, 24.0, 952.0, 592.0));
        for _ in 0..2 {
            assert_eq!(boxes(&mut d, veil()), [all]);
            assert!(is_above(&mut d, own));
            over_glass(&mut d);
        }
        d.key("space");
        assert_eq!(boxes(&mut d, veil()), []);
        // En una ventana pequeña se le deja más sitio.
        for (room, far) in [(MIN, 8.0), ((519.0, 900.0), 8.0), ((900.0, 399.0), 8.0), ((520.0, 400.0), 24.0)] {
            assert_eq!(places(room).0, RectF::new(0.0, 0.0, room.0, room.1).inset(far), "{room:?}");
        }
    }

    #[test]
    fn lo_que_se_puede_pulsar() {
        let mut d = full();
        d.act(Act::New);
        let (other, all) = (d.b.tabs()[0].id, window(&d));
        let tab = d.place(&Act::Tab(other));
        d.act(Act::Tab(other));
        let new = d.b.tabs()[1].id;
        let away = d.place(&Act::Tab(new));
        see(&mut d, "acta.docx");
        let (own, inner) = places(d.room);
        assert_eq!(acts(&mut d, all), [Act::Peeked, Act::Peek, Act::Open, Act::PeekOn(true), Act::PeekOn(false)]);
        // De un archivo a otro.
        for (on, name) in [(true, "apuntes 2.pdf"), (true, "apuntes 10.pdf"), (false, "apuntes 2.pdf")] {
            d.click(Act::PeekOn(on));
            assert_eq!(d.b.seen(), d.b.find(name));
        }
        // En ella, si no es en un botón, no pasa nada. Ni con el botón derecho.
        let middle = (inner.x + inner.w / 2.0, inner.y + inner.h / 2.0);
        let before = d.says();
        for at in [middle, (own.x + 5.0, own.y + 5.0), (own.right() - 5.0, own.bottom() - 5.0)] {
            assert_eq!(d.on(at), Some(Act::Peeked));
            d.click_at(at, false, false);
            assert_eq!(d.b.aim(&Act::Peeked, at, &d.kit()), None);
            assert_eq!((d.says(), d.b.seen()), (before.clone(), d.b.find("apuntes 2.pdf")));
        }
        // Fuera se cierra, y no hace nada más, haya lo que haya debajo.
        for at in [away, tab, (400.0, 620.0), (5.0, 300.0)] {
            assert_eq!(d.on(at), Some(Act::Peek));
            d.click_at(at, false, false);
            assert_eq!((d.b.seen(), d.b.tab().id, d.says()), (None, other, before.clone()), "{at:?}");
            d.key("space");
        }
        d.click(Act::Open);
        assert_eq!((d.asks(), d.b.seen()), (vec![Ask::Open(all_of("apuntes 2.pdf"))], None));
        // En los extremos no hay más a donde ir.
        for (key, on) in [("home", false), ("end", true)] {
            d.keys(&format!("{key} space"));
            assert_eq!((d.find(&Act::PeekOn(on)), d.find(&Act::PeekOn(!on)).is_some()), (None, true), "{key}");
            let signs = read(&card(&mut d)).1;
            let sign = signs.iter().find(|w| w.text == if on { "forward" } else { "back" }).unwrap();
            assert_eq!(sign.color, d.look.dim.faded(0.4));
            d.key("space");
        }
    }

    fn all_of(name: &str) -> Vec<String> {
        all(&[&format!(r"{TREE}\{name}")])
    }

    /// La lista, que está debajo, no se mueve ni cambia de tamaño.
    #[test]
    fn la_rueda_no_llega_a_lo_de_debajo() {
        let mut d = full();
        (0..60).for_each(|i| d.put(&format!(r"{TREE}\hoja {i}.txt"), Default::default()));
        d.arrive();
        d.act(Act::View(View::Icons(96)));
        see(&mut d, "acta.docx");
        let spots = [(5.0, 300.0), (500.0, 300.0), (100.0, 20.0)];
        for (at, ctrl) in spots.into_iter().flat_map(|at| [(at, false), (at, true)]) {
            d.b.wheel(-3.0, 3.0, ctrl, at, &d.kit());
            d.wait(1.0);
            assert_eq!((d.b.tab().roll.goal(), d.b.tab().form.view), (0.0, View::Icons(96)), "{at:?}, {ctrl}");
        }
        d.key("space");
        d.b.wheel(-3.0, 3.0, false, (500.0, 300.0), &d.kit());
        assert!(d.b.tab().roll.goal() > 0.0);
    }

    /// Arriba, cómo se llama, como en la lista. Abajo, lo que es.
    #[test]
    fn lo_que_se_lee() {
        let mut d = with("acta.docx");
        d.tells(Inside::Nothing);
        assert_eq!(says(&mut d), ["acta.docx | Abrir", "", "Archivo DOCX  ·  48 KB  ·  Hoy, 8:00"]);
        // De varios, cuál es de ellos.
        d.key("ctrl+a");
        assert_eq!(says(&mut d)[2], "Archivo DOCX  ·  48 KB  ·  Hoy, 8:00 | 3 de 6");
        d.key("end");
        assert!(says(&mut d)[2].ends_with(" | 6 de 6"));
        // Lo que ocupa una carpeta se dice cuando se ha contado. De lo que no se sabe la fecha, nada.
        d.keys("esc home space");
        assert_eq!(says(&mut d), ["Facturas | Abrir", "", "Carpeta de archivos  ·  Ayer, 8:00"]);
        d.key("esc");
        d.act(Act::Hidden);
        d.act(Act::Exts);
        d.b.here.spanish = false;
        d.act(Act::Again);
        see(&mut d, "oculto.txt");
        d.tells(Inside::Nothing);
        assert_eq!(says(&mut d), ["oculto | Open", "", "Documento de texto  ·  1 KB  ·  3/3/2026 8:00"]);
        d.key("ctrl+a");
        assert!(says(&mut d)[2].ends_with(" | 6 of 7"));
        d.put(&format!(r"{TREE}\0.txt"), Default::default());
        d.arrive();
        d.key("esc");
        see(&mut d, "0.txt");
        assert_eq!(says(&mut d)[2], "Documento de texto  ·  0 KB");
    }

    /// Debajo del icono, lo que se sabe de lo que no se puede enseñar.
    #[test]
    fn lo_que_se_lee_debajo_del_icono() {
        let mut d = with("Facturas");
        for (got, es, en) in [
            (folder(0, 0, 0, false), "", ""),
            (folder(1, 0, 0, false), "1 carpeta…", "1 folder…"),
            (folder(2, 1, 3 << 30, false), "1 archivo, 2 carpetas  ·  3,00 GB…", "1 file, 2 folders  ·  3.00 GB…"),
            (folder(1, 1234, 5 << 10, true), "1.234 archivos, 1 carpeta  ·  5 KB", "1.234 files, 1 folder  ·  5 KB"),
            (folder(0, 2, 0, true), "2 archivos  ·  0 KB", "2 files  ·  0 KB"),
            (folder(3, 0, 0, true), "3 carpetas", "3 folders"),
            (folder(0, 0, 0, true), "Está vacía", "Empty"),
        ] {
            d.tells(got.clone());
            for (spanish, text) in [(true, es), (false, en)] {
                d.b.here.spanish = spanish;
                assert_eq!(says(&mut d)[1], text, "{got:?}");
            }
        }
        for (spanish, text) in [(true, "Solo en la nube"), (false, "Only in the cloud")] {
            let mut d = with("apuntes 2.pdf");
            d.b.here.spanish = spanish;
            assert_eq!(says(&mut d)[1], text);
        }
        // De una unidad, lo que le queda. No es una carpeta más.
        let mut d = Desk::home();
        d.look = Box::leak(Box::new(paints()));
        see(&mut d, r"C:\");
        assert_eq!(says(&mut d), ["Windows (C:) | Abrir", "40,0 GB libres de 100 GB", ""]);
        d.b.here.spanish = false;
        assert_eq!(says(&mut d)[1], "40.0 GB free of 100 GB");
        d.key("home");
        assert_eq!(says(&mut d), ["Descargas | Open", "", "Carpeta de archivos"]);
    }

    /// Con letra de máquina y en renglones que caben. Empieza un poco por debajo de la raya.
    #[test]
    fn un_texto_se_lee_en_ella() {
        let mut d = with("acta.docx");
        d.tells(Inside::Text { start: "hola\n\n\tadiós\n".into(), goes_on: false });
        let (_, inner) = places(d.room);
        let own = |o: &Op| match o {
            Op::Text { rect, text, font, color, flow } if font.family == "Consolas" => {
                assert_eq!((font.size, *color), (13.0, d.look.text));
                Some((*rect, text.clone(), *flow))
            }
            _ => None,
        };
        let all: Vec<_> = card(&mut d).ops.iter().filter_map(own).collect();
        let (x, y, w) = (inner.x + 16.0, inner.y + 10.0, inner.w - 16.0 - 12.0 - 8.0);
        let flow = Flow::Rows(Some(w));
        assert_eq!(
            all,
            [
                (RectF::new(x, y, w, 20.0), "hola".into(), flow),
                (RectF::new(x, y + 40.0, w, 20.0), "\tadiós".into(), flow)
            ]
        );
        assert_eq!((icons(&mut d), d.find(&Act::PeekBar)), (vec![], None));
        let own = says(&mut d)[2].clone();
        assert_eq!(own, "Archivo DOCX  ·  48 KB  ·  Hoy, 8:00");
        // De los muy largos no se lee todo.
        d.tells(text(3, true));
        assert_eq!(says(&mut d)[2], own.clone() + "  ·  Solo se ve el principio");
        d.b.here.spanish = false;
        assert!(says(&mut d)[2].ends_with("  ·  Only the beginning is shown"));
        // Si no hay nada escrito, se dice.
        d.tells(Inside::Text { start: String::new(), goes_on: false });
        assert_eq!((says(&mut d)[1].as_str(), lines(&mut d).2), ("Empty", 0));
        d.b.here.spanish = true;
        assert_eq!(says(&mut d)[1], "Está vacío");
        d.art = &All;
        assert_eq!(icons(&mut d).len(), 1);
    }

    /// Con la rueda, esté donde esté el ratón, y con las teclas de página. Las flechas llevan a otro archivo.
    #[test]
    fn un_texto_largo_se_mueve() {
        let mut d = long();
        // Caben 504 puntos: veinticinco renglones y un poco de otro.
        assert_eq!(lines(&mut d), ("línea 0".into(), "línea 25".into(), 26));
        for (at, turns, line) in [((5.0, 5.0), -1.0, 3), ((500.0, 300.0), -2.0, 9), ((980.0, 300.0), 1.0, 6)] {
            d.b.wheel(turns, 3.0, false, at, &d.kit());
            d.wait(1.0);
            assert_eq!(first(&mut d), format!("línea {line}"), "{at:?}");
        }
        d.b.wheel(-1.0, 3.0, true, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        assert_eq!(first(&mut d), "línea 6", "con Ctrl no hace nada");
        d.b.wheel(9.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        assert_eq!(first(&mut d), "línea 0");
        // Una página menos un renglón: 484 puntos.
        for (key, line) in [("pagedown", 24), ("pagedown", 48), ("pageup", 24), ("pageup", 0), ("pageup", 0)] {
            d.key(key);
            d.wait(1.0);
            assert_eq!(first(&mut d), format!("línea {line}"), "{key}");
        }
        d.keys("pagedown pagedown pagedown pagedown pagedown pagedown");
        d.wait(1.0);
        assert_eq!((lines(&mut d).1, d.b.seen()), ("línea 99".into(), d.b.find("acta.docx")));
        assert_eq!(d.b.tab().roll.goal(), 0.0);
        // Poco a poco, si las cosas se mueven.
        let mut d = long();
        d.moves = true;
        d.key("pagedown");
        assert!(d.step());
        d.now += 0.05;
        assert!(d.step());
        let line: usize = first(&mut d)["línea ".len()..].parse().unwrap();
        assert!((1..24).contains(&line), "{line}");
        d.wait(1.0);
        assert!(!d.step() && first(&mut d) == "línea 24");
        // A otro archivo. El de vuelta empieza por el principio.
        d.key("up");
        assert_eq!((d.b.seen(), lines(&mut d).2), (d.b.find("Proyecto"), 0));
        d.wait(1.0);
        d.key("down");
        d.tells(text(100, false));
        assert_eq!(first(&mut d), "línea 0");
        // Si cabe entero, las de página son las de la lista.
        d.tells(text(3, false));
        d.key("pagedown");
        assert_eq!(d.b.seen(), Some(d.b.tab().shown.all.len() - 1));
    }

    #[test]
    fn la_barra_de_un_texto() {
        let mut d = long();
        let (_, inner) = places(d.room);
        let bar = RectF { x: inner.right() - 12.0, w: 12.0, ..inner };
        assert_eq!(d.find(&Act::PeekBar), Some(bar));
        // Se ve una cuarta parte, más o menos.
        let mark = |d: &mut Desk| {
            let own = |o: &Op| matches!(o, Op::Rect { rect, radius: 3.0, .. } if bar.contains(rect.x, rect.y));
            card(d).ops.iter().find(|o| own(o)).unwrap().bounds().inset(1.0)
        };
        let own = mark(&mut d);
        assert_eq!((own.x, own.y, own.w), (bar.x + 3.0, bar.y + 2.0, 6.0));
        assert!((0.2..0.3).contains(&((own.h + 4.0) / bar.h)), "{own:?}");
        let x = bar.x + 6.0;
        // Cogida por donde sea, va con el ratón.
        d.down((x, own.y + 20.0), false, false);
        assert_eq!(mark(&mut d), own);
        d.to((x, own.y + 60.0));
        assert!((mark(&mut d).y - own.y - 40.0).abs() < 1.0);
        d.to((x + 300.0, 2000.0));
        assert_eq!(lines(&mut d).1, "línea 99");
        d.to((x, 0.0));
        assert_eq!(first(&mut d), "línea 0");
        d.up();
        d.to((x, 2000.0));
        assert_eq!(first(&mut d), "línea 0");
        // Fuera de la marca, la marca va al ratón.
        d.click_at((x, bar.y + 300.0), false, false);
        assert!((mark(&mut d).y + own.h / 2.0 - bar.y - 300.0).abs() < 1.0);
        // Sigue abierta, y elegido lo mismo.
        assert_eq!((d.b.seen(), d.b.tab().pick.many()), (d.b.find("acta.docx"), 1));
        // Si deja de haber texto con ella cogida, no pasa nada.
        d.down((x, bar.y + 300.0), false, false);
        d.tells(Inside::Nothing);
        d.to((x, bar.y + 100.0));
        d.up();
        assert_eq!(d.find(&Act::PeekBar), None);
    }

    /// Si el archivo cambia mientras se lee, se sigue por donde se iba.
    #[test]
    fn el_texto_que_cambia() {
        let mut d = long();
        d.key("pagedown");
        d.wait(1.0);
        d.tells(text(200, false));
        assert_eq!((first(&mut d), lines(&mut d).2), ("línea 24".into(), 26));
        d.tells(text(10, false));
        assert_eq!(lines(&mut d), ("línea 0".into(), "línea 9".into(), 10));
        // Al cambiar de tamaño la ventana, también.
        let mut d = long();
        d.key("pagedown");
        d.wait(1.0);
        d.room = (700.0, 500.0);
        d.step();
        assert_eq!(first(&mut d), "línea 24");
    }

    /// Al moverlo solo se pinta lo que asoma: ni él entero ni lo que tapa la tarjeta.
    #[test]
    fn mover_un_texto_cuesta_poco() {
        let mut d = long();
        d.moves = true;
        let mut s = Sheet::new((1000, 640), 1.0);
        s.show(d.draw().0.ops, "al empezar");
        d.b.wheel(-3.0, 3.0, false, (500.0, 300.0), &d.kit());
        let mut before = 0.0;
        for n in 0.. {
            let goes_on = d.step();
            let s1 = d.draw().0;
            let own = |o: &Op| if let Op::Scroll(Some(s)) = o { Some(s.by) } else { None };
            let by = s1.ops.iter().rev().find_map(own).unwrap();
            let far = by - before;
            before = by;
            s.show(s1.ops, &format!("cuadro {n}"));
            // La franja, el renglón que asoma y la barra.
            assert!(s.painted as f32 <= (far + 30.0) * 930.0 + 12.0 * 200.0, "{n}: {far}, {}", s.painted);
            if !goes_on {
                break;
            }
            d.now += 0.01;
        }
        assert_eq!(first(&mut d), "línea 9");
    }

    /// Quien tiene las imágenes en grande, lo que se le ha pedido y el hueco que se le dijo la última vez. De los
    /// documentos, lo que sabe de sus páginas y si están hechas.
    #[derive(Default)]
    pub struct Wall {
        here: RefCell<HashMap<String, Large>>,
        pub asked: RefCell<Vec<String>>,
        pub room: Cell<(u32, u32)>,
        papers: RefCell<HashMap<String, Pages>>,
        /// Lo que sabe Windows de cada uno, y de cuáles se le ha preguntado.
        facts: RefCell<HashMap<String, Rc<[Fact]>>>,
        pub doubts: RefCell<Vec<String>>,
        made: RefCell<HashSet<u32>>,
        /// La primera de todas. Las demás van detrás.
        all: Cell<Option<u64>>,
    }

    /// La que se ve en grande.
    pub const LARGE: u64 = 7;
    /// La de un archivo, y las que valen para muchos: la de su tipo, las de las carpetas y las de las unidades.
    pub const FILE: u64 = 1;
    pub const KIND: u64 = 2;
    pub const FOLDER: u64 = 3;
    pub const KNOWN: u64 = 4;
    pub const DISK: u64 = 5;

    impl Art for Wall {
        fn of(&self, p: &Piece) -> Option<Picture> {
            let image = match p.what {
                What::Folder => FOLDER,
                What::Known(_) => KNOWN,
                What::Disk(_) => DISK,
                _ if p.item.is_none() => KIND,
                _ => FILE,
            };
            Some(Picture { image, photo: None, over: None })
        }

        fn shows(&self, p: &Piece) -> bool {
            p.item.is_some() && matches!(p.kind.ext.as_str(), "jpg" | "png")
        }

        fn large(&self, p: &Piece, (w, h): (u32, u32), asks: bool) -> Large {
            self.room.set((w, h));
            let got = self.here.borrow().get(p.name).copied().unwrap_or(Large::Soon);
            let says = format!("{} {w}×{h}", p.name);
            let is_over = matches!(got, Large::Never | Large::Here { is_own: true, .. });
            if asks && !is_over && !self.asked.borrow().contains(&says) {
                self.asked.borrow_mut().push(says);
            }
            got
        }

        fn facts(&self, p: &Piece, asks: bool) -> Option<Rc<[Fact]>> {
            let got = self.facts.borrow().get(p.name).cloned();
            if asks && got.is_none() {
                self.doubts.replace(vec![p.name.into()]);
            }
            got
        }

        fn pages(&self, p: &Piece) -> Pages {
            let got = self.papers.borrow().get(p.name).cloned();
            if got.is_none() {
                self.asked.borrow_mut().push(format!("{} entero", p.name));
            }
            got.unwrap_or(Pages::Soon)
        }

        fn page(&self, p: &Piece, n: u32, (w, h): (u32, u32), asks: bool) -> Option<u64> {
            let is_here = self.all.get().is_some() || self.made.borrow().contains(&n);
            if asks && !is_here {
                self.asked.borrow_mut().push(format!("{} {n} {w}×{h}", p.name));
            }
            is_here.then(|| self.all.get().unwrap_or(100) + u64::from(n))
        }
    }

    impl Wall {
        /// Las páginas de un documento.
        fn opens(&self, name: &str, what: Pages) {
            self.papers.borrow_mut().insert(name.into(), what);
        }

        /// Lo que sabe Windows: lo que es cada cosa, como lo llama él por dentro y como se lee, y lo que dice.
        pub fn tells(&self, name: &str, all: &[[&str; 3]]) {
            let own = |[key, name, text]: &[&str; 3]| Fact {
                key: format!("System.{key}"),
                name: name.to_string(),
                text: text.to_string(),
            };
            self.facts.borrow_mut().insert(name.into(), all.iter().map(own).collect());
        }

        pub fn put(&self, name: &str, what: Large) {
            self.here.borrow_mut().insert(name.into(), what);
        }

        /// La suya, de ese tamaño.
        pub fn has(&self, name: &str, w: f32, h: f32) {
            self.put(name, Large::Here { image: LARGE, size: (w, h), part: (1.0, 1.0), is_own: true });
        }
    }

    /// Lo que se ha pedido en grande desde la última vez, si se dibuja ahora.
    pub fn asked(d: &mut Desk, wall: &Wall) -> Vec<String> {
        d.draw();
        wall.asked.take()
    }

    /// Una carpeta con fotos y algo más.
    pub fn photos() -> (Desk, &'static Wall) {
        let mut d = Desk::new(r"C:\uno", "a.jpg b.jpg c.txt d.jpg e.png f.png");
        let wall: &Wall = Box::leak(Box::default());
        (d.look, d.art) = (Box::leak(Box::new(paints())), wall);
        (d, wall)
    }

    /// En medio de la tarjeta y a su tamaño. Detrás, un color en el que se distinguen lo blanco y lo negro, por si es
    /// transparente, y alrededor una raya fina.
    #[test]
    fn una_imagen_se_ve_en_ella() {
        for (scale, size, side) in [
            (1.0, (300.0, 200.0), None),
            (1.0, (301.0, 1.0), None),
            (1.25, (936.0, 635.0), None),
            (1.5, (301.0, 203.0), None),
            (2.0, (16.0, 17.0), None),
            // La pequeña de los iconos: es cuadrada, y ella está en medio.
            (1.0, (64.0, 31.0), Some(128.0)),
            (1.5, (63.0, 32.0), Some(96.0)),
            (1.0, (667.0, 500.0), Some(667.0)),
        ] {
            let (mut d, wall) = photos();
            d.scale = scale;
            let all = side.map_or(size, |side| (side, side));
            let part = (size.0 / all.0, size.1 / all.1);
            wall.put("a.jpg", Large::Here { image: LARGE, size, part, is_own: true });
            see(&mut d, "a.jpg");
            d.tells(Inside::Picture);
            let ops = card(&mut d).ops;
            let at = ops.iter().position(|o| matches!(o, Op::Image { image: LARGE, .. })).expect("no se ve");
            let px = |r: &RectF| {
                let all = [r.x, r.y, r.w, r.h].map(|v| v * scale);
                assert!(all.iter().all(|v| (v - v.round()).abs() < 0.01), "{all:?}");
                all.map(f32::round)
            };
            let own = |o: &Op| match o {
                Op::Rect { rect, radius: 0.0, color } if *color == SHEER => Some(px(rect)),
                _ => None,
            };
            let [x, y, w, h] = ops[..at].iter().find_map(own).expect("sin fondo");
            assert_eq!((w, h), size);
            let (_, inner) = places(d.room);
            assert!((x + w / 2.0 - (inner.x + inner.w / 2.0) * scale).abs() <= 0.5, "{x}, {scale}");
            assert!((y + h / 2.0 - (inner.y + inner.h / 2.0) * scale).abs() <= 0.5, "{y}, {scale}");
            // Lo que le sobra a la imagen no se ve.
            let Op::Image { rect, alpha: 1.0, .. } = &ops[at] else { panic!() };
            let [left, top] = [(all.0 - w) / 2.0, (all.1 - h) / 2.0].map(f32::floor);
            assert_eq!(px(rect), [x - left, y - top, all.0, all.1]);
            let Op::Scroll(Some(list)) = &ops[at - 1] else { panic!("no se corta") };
            assert_eq!((px(&list.clip), list.by, &ops[at + 1]), ([x, y, w, h], 0.0, &Op::Scroll(None)));
            let Op::Edge { rect, radius: 0.0, light, .. } = &ops[at + 2] else { panic!("sin raya") };
            assert_eq!((px(rect), light[0]), ([x, y, w, h], d.look.text.faded(0.16)));
            assert_eq!(icons(&mut d).len(), 1);
        }
    }

    /// La más grande que se pide no llega a las rayas ni a las orillas.
    #[test]
    fn la_mas_grande_cabe() {
        for (room, scale) in ROOMS.iter().flat_map(|room| [1.0, 1.25, 1.5, 1.75, 2.0].map(|scale| (*room, scale))) {
            let (mut d, wall) = photos();
            (d.room, d.scale) = (room, scale);
            let (w, h) = hall(&d.kit());
            wall.has("a.jpg", w as f32, h as f32);
            see(&mut d, "a.jpg");
            d.tells(Inside::Picture);
            let [(own, LARGE)] = icons(&mut d)[..] else { panic!("{room:?}, {scale}") };
            let inner = places(room).1.inset(GAP - 1.0);
            assert!(inner.contains(own.x, own.y), "{room:?}, {scale}: {own:?}");
            assert!(own.right() <= inner.right() && own.bottom() <= inner.bottom(), "{room:?}, {scale}: {own:?}");
        }
    }

    /// Cuando se sabe que es una imagen, del tamaño del hueco. Si ya está, también la siguiente: así no hay que
    /// esperarla.
    #[test]
    fn cuando_se_pide_una_imagen() {
        let (mut d, wall) = photos();
        see(&mut d, "a.jpg");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), ["a.jpg 936×508"]);
        // Otra que se parece no es la suya.
        wall.put("a.jpg", Large::Here { image: LARGE, size: (9.0, 9.0), part: (1.0, 1.0), is_own: false });
        assert_eq!(asked(&mut d, wall), ["a.jpg 936×508"]);
        wall.has("a.jpg", 900.0, 500.0);
        assert_eq!(asked(&mut d, wall), ["b.jpg 936×508"]);
        // Aunque no se pueda ver, la siguiente quizá sí.
        wall.put("a.jpg", Large::Never);
        assert_eq!(asked(&mut d, wall), ["b.jpg 936×508"]);
        // Se ve en cuanto se va a ella, sin saber aún lo que es.
        wall.has("b.jpg", 300.0, 200.0);
        d.wait(1.0);
        d.key("right");
        assert_eq!((icons(&mut d)[0].1, asked(&mut d, wall)), (LARGE, vec![]));
        // La siguiente no es de las que se sabe que son imágenes.
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        // Hacia atrás, la de antes.
        d.wait(1.0);
        d.key("end");
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), ["f.png 936×508"]);
        wall.has("f.png", 300.0, 200.0);
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        d.wait(1.0);
        d.key("left");
        d.tells(Inside::Picture);
        wall.has("e.png", 300.0, 200.0);
        // De otro tipo, pero de los que ya se han visto.
        assert_eq!(asked(&mut d, wall), ["d.jpg 936×508"]);
        // Con varios elegidos, la que toca de ellos.
        d.keys("esc home");
        let b = d.b.find("b.jpg").unwrap();
        d.click(Act::Item(b));
        d.keys("ctrl+down ctrl+down ctrl+space ctrl+home ctrl+down space");
        assert_eq!((d.b.seen(), d.b.tab().pick.many()), (Some(b), 2));
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), ["d.jpg 936×508"]);
        // Al cerrarla, ninguna.
        d.key("esc");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        // Lo que mide el hueco, en píxeles.
        let (mut d, wall) = photos();
        (d.room, d.scale) = (MIN, 1.5);
        see(&mut d, "a.jpg");
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), ["a.jpg 582×300"]);
    }

    /// Abajo, también lo que mide y lo que dura, cuando se sabe que es una imagen.
    #[test]
    fn lo_que_mide_y_lo_que_dura() {
        let (mut d, wall) = photos();
        see(&mut d, "a.jpg");
        d.draw();
        assert_eq!(wall.doubts.take(), Vec::<String>::new());
        d.tells(Inside::Picture);
        let foot = |d: &mut Desk| says(d)[2].clone();
        assert_eq!(foot(&mut d), "Archivo JPG  ·  0 KB");
        assert_eq!(wall.doubts.take(), ["a.jpg"]);
        wall.tells("a.jpg", &[["Title", "Título", "Una"], ["Image.Dimensions", "Dimensiones", "3840 x 2400"]]);
        assert_eq!(foot(&mut d), "Archivo JPG  ·  0 KB  ·  3840 × 2400");
        // De un vídeo.
        let (wide, high) = (["Video.FrameWidth", "Ancho", "1920"], ["Video.FrameHeight", "Alto", "1080"]);
        wall.tells("a.jpg", &[["Media.Duration", "Duración", "00:00:10"], wide, high]);
        assert_eq!(foot(&mut d), "Archivo JPG  ·  0 KB  ·  1920 × 1080  ·  00:00:10");
        // Con uno de los dos no se sabe.
        wall.tells("a.jpg", &[wide]);
        assert_eq!(foot(&mut d), "Archivo JPG  ·  0 KB");
    }

    /// Mientras cambia el tamaño de la ventana se estira la que haya. La de ese tamaño se pide cuando se para.
    #[test]
    fn al_cambiar_de_tamano_la_ventana() {
        let (mut d, wall) = photos();
        see(&mut d, "a.jpg");
        d.tells(Inside::Picture);
        asked(&mut d, wall);
        wall.put("a.jpg", Large::Here { image: LARGE, size: (9.0, 9.0), part: (1.0, 1.0), is_own: false });
        for wide in [990.0, 980.0, 970.0] {
            d.now += 0.05;
            d.room.0 = wide;
            d.serve();
            assert_eq!((asked(&mut d, wall), icons(&mut d)[0].1), (vec![], LARGE), "{wide}");
        }
        assert_eq!(d.b.due(d.now), Some(d.now + 0.2));
        d.now += 0.19;
        d.serve();
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        d.now += 0.02;
        d.serve();
        assert_eq!(asked(&mut d, wall), ["a.jpg 906×508"]);
        // Aunque se dibuje antes de darse cuenta de que ha cambiado, tiene que caber.
        d.room.0 = 700.0;
        assert_eq!((asked(&mut d, wall), wall.room.get()), (vec![], (636, 508)));
        // Al abrirla ya está quieta.
        d.key("esc");
        d.room.0 = 1000.0;
        d.key("space");
        d.tells(Inside::Picture);
        assert_eq!(asked(&mut d, wall), ["a.jpg 936×508"]);
    }

    /// El icono, si no se puede ver o si tarda bastante más de lo normal.
    #[test]
    fn cuando_sale_el_icono_de_una_imagen() {
        let (mut d, wall) = photos();
        let all = |d: &mut Desk| icons(d).iter().map(|own| own.1).collect::<Vec<_>>();
        see(&mut d, "a.jpg");
        d.tells(Inside::Picture);
        assert_eq!((all(&mut d), d.b.due(d.now)), (vec![], Some(d.now + 0.5)));
        d.wait(0.45);
        assert_eq!(all(&mut d), []);
        d.wait(0.1);
        assert_eq!((all(&mut d), d.b.due(d.now)), (vec![1], None));
        wall.has("a.jpg", 300.0, 200.0);
        assert_eq!(all(&mut d), [LARGE]);
        // Si de la siguiente se sabe que no se puede, al momento.
        wall.put("b.jpg", Large::Never);
        d.wait(1.0);
        d.key("right");
        d.tells(Inside::Picture);
        assert_eq!(all(&mut d), [1]);
        // Mientras se va deprisa se ven las que ya se tienen, y de las demás, nada.
        d.wait(1.0);
        d.keys("end left");
        assert_eq!(all(&mut d), []);
        wall.has("d.jpg", 300.0, 200.0);
        d.key("left");
        assert_eq!((all(&mut d), d.b.seen_inside()), (vec![LARGE], None));
        d.wait(0.1);
        assert_eq!(all(&mut d), [LARGE]);
        // Lo que no es una imagen no se enseña así, aunque pudiera hacerse.
        wall.has("c.txt", 300.0, 200.0);
        for got in [Inside::Nothing, text(3, false), text(0, false)] {
            d.wait(1.0);
            d.keys("home down down");
            d.wait(1.0);
            let is_text = matches!(&got, Inside::Text { start, .. } if !start.is_empty());
            d.tells(got);
            assert_eq!(all(&mut d), if is_text { vec![] } else { vec![1] });
        }
    }

    fn sized(all: &[(f32, f32)]) -> Pages {
        Pages::Here(all.into())
    }

    /// Una carpeta con documentos y algo más, y a la vista el primero, con esas páginas. De ninguna está la imagen.
    fn paper(all: &[(f32, f32)]) -> (Desk, &'static Wall) {
        let mut d = Desk::new(r"C:\uno", "a.pdf b.pdf c.txt");
        let wall: &Wall = Box::leak(Box::default());
        (d.look, d.art) = (Box::leak(Box::new(paints())), wall);
        wall.opens("a.pdf", sized(all));
        see(&mut d, "a.pdf");
        d.tells(Inside::Pages);
        d.draw();
        (d, wall)
    }

    /// Doce páginas de 400 × 600, con todas las imágenes: de la 100 a la 111. Caben casi 524 puntos.
    fn twelve() -> (Desk, &'static Wall) {
        let (d, wall) = paper(&[(400.0, 600.0); 12]);
        wall.all.set(Some(100));
        (d, wall)
    }

    /// Las páginas que se ven: dónde, en píxeles, y su imagen. Sin ella, en blanco.
    fn leaves(d: &mut Desk) -> Vec<([f32; 4], Option<u64>)> {
        let (ops, scale) = (card(d).ops, d.scale);
        let Some(from) = ops.iter().position(|o| matches!(o, Op::Scroll(Some(_)))) else { return vec![] };
        let Op::Scroll(Some(list)) = &ops[from] else { unreachable!() };
        let px = |r: &RectF| {
            let all = [r.x * scale, r.y * scale - (list.by * scale).round(), r.w * scale, r.h * scale];
            assert!(all.iter().all(|v| (v - v.round()).abs() < 0.01), "{all:?}");
            all.map(f32::round)
        };
        let (mut all, mut rims) = (vec![], vec![]);
        for o in ops[from + 1..].iter().take_while(|o| **o != Op::Scroll(None)) {
            match o {
                Op::Image { rect, image, alpha: 1.0 } => all.push((px(rect), Some(*image))),
                Op::Rect { rect, radius: 0.0, color: Color { r: 255, g: 255, b: 255, a: 255 } } => {
                    all.push((px(rect), None))
                }
                Op::Edge { rect, radius: 0.0, light, .. } => {
                    assert_eq!(light[0], d.look.text.faded(0.16));
                    rims.push(px(rect));
                }
                _ => panic!("{o:?}"),
            }
        }
        assert_eq!(all.iter().map(|own| own.0).collect::<Vec<_>>(), rims, "cada una con su raya");
        all
    }

    /// La primera que se ve y a qué altura empieza, contando desde arriba del hueco.
    fn upper(d: &mut Desk) -> (u64, f32) {
        let all = leaves(d);
        (all[0].1.unwrap(), all[0].0[1] - 64.0 * d.scale)
    }

    /// Lo que se dice de sus páginas, abajo.
    fn number(d: &mut Desk) -> String {
        says(d)[2].split("  ·  ").last().unwrap().into()
    }

    /// Una debajo de otra, a su tamaño y en medio. Las que aún no están, en blanco. Si se han hecho de otro tamaño, se
    /// estiran.
    #[test]
    fn un_documento_se_ve_por_paginas() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (mut d, wall) = paper(&[(400.0, 300.0), (200.0, 100.0), (900.0, 500.0), (100.0, 100.0)]);
            d.scale = scale;
            let all = [[300.0, 72.0, 400.0, 300.0], [400.0, 380.0, 200.0, 100.0], [50.0, 488.0, 900.0, 500.0]];
            let all = all.map(|own| own.map(|v: f32| (v * scale).floor()));
            assert_eq!(leaves(&mut d), all.map(|own| (own, None)), "{scale}");
            wall.made.borrow_mut().extend([1, 2, 3]);
            let made = [(all[0], None), (all[1], Some(101)), (all[2], Some(102))];
            assert_eq!(leaves(&mut d), made, "{scale}");
            // No llegan a la barra ni a las rayas.
            let own = |o: &Op| if let Op::Scroll(Some(list)) = o { Some((list.clip, list.long)) } else { None };
            let clip = card(&mut d).ops.iter().find_map(own).unwrap();
            assert_eq!(clip, (RectF::new(36.0, 64.0, 928.0, 524.0), 0.0));
        }
        // Si no caben a lo ancho, encogidas todas igual.
        let (mut d, _) = paper(&[(1824.0, 200.0), (912.0, 200.0)]);
        assert_eq!(leaves(&mut d), [([44.0, 222.0, 912.0, 100.0], None), ([272.0, 330.0, 456.0, 100.0], None)]);
    }

    /// Por cuál se va, si hay que moverlas. Si no, cuántas son.
    #[test]
    fn lo_que_se_dice_de_sus_paginas() {
        for (all, es, en) in [
            (vec![(20.0, 10.0)], "1 página", "1 page"),
            (vec![(20.0, 10.0); 2], "2 páginas", "2 pages"),
            (vec![(20.0, 900.0)], "1 página", "1 page"),
            (vec![(20.0, 900.0); 1234], "Página 1 de 1.234", "Page 1 of 1,234"),
        ] {
            let (mut d, _) = paper(&all);
            assert_eq!(number(&mut d), es);
            d.b.here.spanish = false;
            d.b.here.group = Some(',');
            assert_eq!(number(&mut d), en);
        }
        let (mut d, wall) = twelve();
        assert_eq!(says(&mut d), ["a.pdf | Abrir", "", "Archivo PDF  ·  0 KB  ·  Página 1 de 12"]);
        for (turns, n) in [(-6.0, 2), (-6.0, 3), (-99.0, 12), (6.0, 11), (99.0, 1)] {
            d.b.wheel(turns, 3.0, false, (500.0, 300.0), &d.kit());
            d.wait(1.0);
            assert_eq!(number(&mut d), format!("Página {n} de 12"), "{turns}");
        }
        // Hasta que no se sabe, nada.
        wall.opens("a.pdf", Pages::Soon);
        assert_eq!(says(&mut d), ["a.pdf | Abrir", "", "Archivo PDF  ·  0 KB"]);
    }

    /// Cuando se sabe que es un documento, lo que miden. Después, las que se ven y las que están a punto de verse.
    #[test]
    fn cuando_se_piden_las_paginas() {
        let mut d = Desk::new(r"C:\uno", "a.pdf b.pdf c.txt");
        let wall: &Wall = Box::leak(Box::default());
        (d.look, d.art) = (Box::leak(Box::new(paints())), wall);
        see(&mut d, "a.pdf");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        d.tells(Inside::Pages);
        assert_eq!(asked(&mut d, wall), ["a.pdf entero"]);
        assert_eq!((leaves(&mut d), asked(&mut d, wall).len()), (vec![], 2));
        wall.opens("a.pdf", sized(&[(400.0, 600.0); 12]));
        // La primera va de 8 a 608, la segunda de 616 a 1216, y se ven 524.
        assert_eq!(asked(&mut d, wall), ["a.pdf 0 400×600", "a.pdf 1 400×600"]);
        wall.made.borrow_mut().insert(0);
        assert_eq!(asked(&mut d, wall), ["a.pdf 1 400×600"]);
        // Donde se empieza a ver la tercera. La de arriba ya no está cerca.
        d.b.wheel(-9.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        wall.made.borrow_mut().clear();
        assert_eq!(asked(&mut d, wall), ["a.pdf 1 400×600", "a.pdf 2 400×600"]);
        // Primero las que se ven, y después las de los lados.
        d.b.wheel(-3.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        assert_eq!(asked(&mut d, wall), ["a.pdf 2 400×600", "a.pdf 1 400×600", "a.pdf 3 400×600"]);
        // Mientras cambia el tamaño de la ventana, ninguna.
        for wide in [900.0, 440.0, 420.0] {
            d.now += 0.05;
            d.room.0 = wide;
            d.serve();
            assert_eq!(asked(&mut d, wall), Vec::<String>::new(), "{wide}");
        }
        assert_eq!(d.b.due(d.now), Some(d.now + 0.2));
        d.wait(0.21);
        assert!(asked(&mut d, wall).iter().all(|own| own.ends_with(" 364×546")));
        // Al pasar a otro, nada hasta que se sepa lo que es. Al cerrarla, tampoco.
        d.wait(1.0);
        d.key("right");
        assert_eq!((leaves(&mut d), asked(&mut d, wall)), (vec![], vec![]));
        d.tells(Inside::Pages);
        assert_eq!(asked(&mut d, wall), ["b.pdf entero"]);
        d.key("esc");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
    }

    /// Como un texto: con la rueda, esté donde esté el ratón, y con las teclas de página.
    #[test]
    fn un_documento_se_mueve() {
        let (mut d, _) = twelve();
        assert_eq!(upper(&mut d), (100, 8.0));
        for (at, turns, y) in [((5.0, 5.0), -1.0, -94.0), ((500.0, 300.0), -2.0, -298.0), ((980.0, 300.0), 1.0, -196.0)]
        {
            d.b.wheel(turns, 3.0, false, at, &d.kit());
            d.wait(1.0);
            assert_eq!(upper(&mut d), (100, y), "{at:?}");
        }
        d.b.wheel(-1.0, 3.0, true, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        assert_eq!(upper(&mut d), (100, -196.0), "con Ctrl no hace nada");
        d.b.wheel(9.0, 3.0, false, (500.0, 300.0), &d.kit());
        d.wait(1.0);
        // Una página de la ventana menos un renglón de la rueda: 490 puntos.
        for (key, n, y) in [
            ("pagedown", 100, -482.0),
            ("pagedown", 101, -364.0),
            ("pageup", 100, -482.0),
            ("pageup", 100, 8.0),
            ("pageup", 100, 8.0),
        ] {
            d.key(key);
            d.wait(1.0);
            assert_eq!(upper(&mut d), (n, y), "{key}");
        }
        (0..20).for_each(|_| d.key("pagedown"));
        d.wait(1.0);
        // La última, entera hasta el final y con su margen.
        assert_eq!((upper(&mut d), d.b.seen()), ((111, 524.0 - 608.0), d.b.find("a.pdf")));
        assert_eq!(d.b.tab().roll.goal(), 0.0);
        // Poco a poco, si las cosas se mueven.
        let (mut d, _) = twelve();
        d.moves = true;
        d.key("pagedown");
        assert!(d.step());
        d.now += 0.05;
        assert!(d.step());
        let (_, y) = upper(&mut d);
        assert!(-482.0 < y && y < 8.0, "{y}");
        d.wait(1.0);
        assert!(!d.step() && upper(&mut d) == (100, -482.0));
        // A otro archivo. El de vuelta empieza por el principio.
        d.key("down");
        assert_eq!((d.b.seen(), leaves(&mut d)), (d.b.find("b.pdf"), vec![]));
        d.wait(1.0);
        d.key("up");
        d.tells(Inside::Pages);
        assert_eq!(upper(&mut d), (100, 8.0));
        // Si caben, las de página son las de la lista.
        let (mut d, _) = paper(&[(400.0, 200.0); 2]);
        d.key("pagedown");
        assert_eq!(d.b.seen(), d.b.find("c.txt"));
    }

    #[test]
    fn la_barra_de_un_documento() {
        let (mut d, _) = twelve();
        let bar = RectF::new(964.0, 64.0, 12.0, 524.0);
        assert_eq!(d.find(&Act::PeekBar), Some(bar));
        let mark = |d: &mut Desk| {
            let own = |o: &Op| matches!(o, Op::Rect { rect, radius: 3.0, .. } if bar.contains(rect.x, rect.y));
            card(d).ops.iter().find(|o| own(o)).unwrap().bounds().inset(1.0)
        };
        let (own, x) = (mark(&mut d), bar.x + 6.0);
        assert_eq!((own.x, own.y, own.w), (bar.x + 3.0, bar.y + 2.0, 6.0));
        // Cogida por donde sea, va con el ratón.
        d.down((x, own.y + 20.0), false, false);
        assert_eq!(mark(&mut d), own);
        d.to((x, own.y + 60.0));
        assert!((mark(&mut d).y - own.y - 40.0).abs() < 1.0);
        d.to((x + 300.0, 2000.0));
        assert_eq!(upper(&mut d), (111, -84.0));
        d.to((x, 0.0));
        assert_eq!(upper(&mut d), (100, 8.0));
        d.up();
        d.to((x, 2000.0));
        assert_eq!(upper(&mut d), (100, 8.0));
        // Fuera de la marca, la marca va al ratón.
        d.click_at((x, bar.y + 300.0), false, false);
        assert!((mark(&mut d).y + own.h / 2.0 - bar.y - 300.0).abs() < 1.0);
        assert_eq!((d.b.seen(), d.b.tab().pick.many()), (d.b.find("a.pdf"), 1));
        // Si se deja de ver con ella cogida, no pasa nada.
        d.down((x, bar.y + 300.0), false, false);
        d.tells(Inside::Nothing);
        d.to((x, bar.y + 100.0));
        d.up();
        assert_eq!(d.find(&Act::PeekBar), None);
        // Si caben, no hay.
        let (mut d, _) = paper(&[(400.0, 200.0); 2]);
        assert_eq!(d.find(&Act::PeekBar), None);
    }

    /// Si cambia el archivo o la ventana mientras se ve, se sigue por donde se iba.
    #[test]
    fn el_documento_que_cambia() {
        let (mut d, wall) = twelve();
        let go = |d: &mut Desk| {
            d.keys("pagedown pagedown pagedown");
            d.wait(1.0);
            assert_eq!(upper(d), (102, -246.0));
        };
        go(&mut d);
        wall.opens("a.pdf", sized(&[(400.0, 600.0); 30]));
        assert_eq!((upper(&mut d), number(&mut d)), ((102, -246.0), "Página 3 de 30".into()));
        // Mientras se escribe puede que no se pueda abrir.
        for what in [Pages::Never, Pages::Soon, Pages::Locked] {
            wall.opens("a.pdf", what);
            assert_eq!(leaves(&mut d), []);
        }
        wall.opens("a.pdf", sized(&[(400.0, 600.0); 40]));
        assert_eq!((upper(&mut d), number(&mut d)), ((102, -246.0), "Página 3 de 40".into()));
        d.tells(Inside::Pages);
        assert_eq!(upper(&mut d), (102, -246.0));
        // Con menos, hasta donde se pueda.
        wall.opens("a.pdf", sized(&[(400.0, 600.0)]));
        assert_eq!(upper(&mut d), (100, 524.0 - 608.0));
        // Al cambiar de tamaño la ventana. Las páginas se quedan en 312 de ancho.
        let (mut d, _) = twelve();
        go(&mut d);
        d.room = (400.0, 640.0);
        let (n, y) = upper(&mut d);
        let part = (y - 8.0 + 24.0) / 507.0;
        assert_eq!(n, 102);
        assert!((part + 246.0 / 600.0).abs() < 0.1, "{y}");
        // Y si se mueve antes de volver a dibujarla.
        d.room = (1000.0, 640.0);
        d.key("pageup");
        d.wait(1.0);
        assert_eq!(upper(&mut d).0, 101);
    }

    /// Al moverlo solo se pinta lo que asoma, también a otras escalas.
    #[test]
    fn mover_un_documento_cuesta_poco() {
        for scale in [1.0, 1.25, 1.5] {
            // Una imagen de cuatro puntos por cuatro, y las demás en blanco.
            let (mut d, wall) = paper(&[(400.0, 300.0); 50]);
            (d.moves, d.scale) = (true, scale);
            wall.made.borrow_mut().insert(1);
            wall.all.set(None);
            let mut s = Sheet::new(((1000.0 * scale) as i32, (640.0 * scale) as i32), scale);
            s.show(d.draw().0.ops, "al empezar");
            d.b.wheel(-3.0, 3.0, false, (500.0, 300.0), &d.kit());
            let (mut before, mut page) = (0.0, d.b.seen_page(d.now));
            for n in 0.. {
                let goes_on = d.step();
                let s1 = d.draw().0;
                let own = |o: &Op| if let Op::Scroll(Some(s)) = o { Some(s.by) } else { None };
                let by = s1.ops.iter().rev().find_map(own).unwrap();
                let far = by - before;
                before = by;
                s.show(s1.ops, &format!("a {scale}, cuadro {n}"));
                // La franja, las rayas de la página que asoma y la barra. Al pasar a otra página, también lo que se dice.
                let was = std::mem::replace(&mut page, d.b.seen_page(d.now));
                let foot = if was == page { 0.0 } else { 36.0 };
                let most = ((far + 10.0 + foot) * 940.0 + 12.0 * 200.0) * scale * scale;
                assert!(s.painted as f32 <= most, "a {scale}, {n}: {far}, {}", s.painted);
                if !goes_on {
                    break;
                }
                d.now += 0.01;
            }
            assert_eq!(before, (306.0 * scale).round() / scale);
        }
    }

    /// Si no se puede ver, y si tarda. Debajo se dice por qué, si es porque está protegido.
    #[test]
    fn cuando_sale_el_icono_de_un_documento() {
        let (mut d, wall) = paper(&[(400.0, 300.0)]);
        assert_eq!((icons(&mut d), says(&mut d)[1].clone()), (vec![], String::new()));
        wall.opens("a.pdf", Pages::Never);
        assert_eq!((icons(&mut d).len(), says(&mut d)[1].clone(), leaves(&mut d)), (1, String::new(), vec![]));
        wall.opens("a.pdf", Pages::Locked);
        assert_eq!((icons(&mut d).len(), says(&mut d)[1].as_str()), (1, "Está protegido y aquí no se puede ver"));
        d.b.here.spanish = false;
        assert_eq!(says(&mut d)[1], "Protected, so it can't be shown here");
        d.wait(1.0);
        d.key("right");
        d.tells(Inside::Pages);
        assert_eq!((icons(&mut d), d.b.due(d.now)), (vec![], Some(d.now + 0.5)));
        d.wait(0.45);
        assert_eq!(icons(&mut d), []);
        d.wait(0.1);
        assert_eq!((icons(&mut d).len(), d.b.due(d.now)), (1, None));
        wall.opens("b.pdf", sized(&[(400.0, 300.0)]));
        assert_eq!((icons(&mut d), leaves(&mut d).len()), (vec![], 1));
    }

    /// De un documento no se ve antes la miniatura: luego no se parece.
    #[test]
    fn la_miniatura_de_un_documento() {
        let (mut d, wall) = photos();
        d.add(r"C:\uno", "0.pdf 0.PDF.jpg");
        d.arrive();
        for (name, has) in [("0.pdf", false), ("0.PDF.jpg", true), ("a.jpg", true)] {
            wall.put(name, Large::Here { image: LARGE, size: (9.0, 9.0), part: (1.0, 1.0), is_own: false });
            see(&mut d, name);
            assert_eq!(icons(&mut d).len(), usize::from(has), "{name}");
            d.key("esc");
        }
    }

    /// De un archivo, solo cuando se sabe que no hay más que enseñar, o si tarda en saberse.
    #[test]
    fn cuando_sale_el_icono() {
        let mut d = full();
        d.art = &All;
        see(&mut d, "acta.docx");
        assert_eq!((icons(&mut d), d.b.due(d.now)), (vec![], Some(d.now + 0.15)));
        d.wait(0.1);
        assert_eq!(icons(&mut d), []);
        d.wait(0.1);
        let (_, inner) = places(d.room);
        // En medio del hueco, contando el renglón de debajo.
        let own =
            RectF::new(inner.x + (inner.w - ICON) / 2.0, inner.y + ((inner.h - ICON - 36.0) / 2.0).round(), ICON, ICON);
        assert_eq!((icons(&mut d), d.b.due(d.now)), (vec![(own, 31_128_009)], None));
        d.key("right");
        // De lo que está en la nube no se va a saber más. De una carpeta, solo cuánto tiene.
        assert_eq!(icons(&mut d), [(own, 31_128_013)]);
        d.wait(1.0);
        d.key("right");
        assert_eq!(icons(&mut d), []);
        d.tells(Inside::Nothing);
        assert_eq!(icons(&mut d), [(own, 31_128_014)]);
        d.wait(1.0);
        d.key("home");
        assert_eq!(icons(&mut d), [(own, 11_128_008)]);
        d.tells(folder(1, 2, 3, true));
        assert_eq!(icons(&mut d), [(own, 11_128_008)]);
        // Sin imágenes, su símbolo.
        let mut d = with("Facturas");
        let sign = read(&card(&mut d)).1.into_iter().find(|w| w.text == "folder").unwrap();
        assert_eq!((sign.at, sign.color, sign.align), (own, d.look.accent, Align::Center));
    }
}
