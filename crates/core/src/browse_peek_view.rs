//! Cómo se ve la vista rápida, en puntos: una tarjeta por encima de toda la ventana. Cuándo se abre y qué se ve en ella
//! está en [`crate::browse_peek`].

use crate::browse::{Browse, Kit};
use crate::browse_menu::Act;
use crate::browse_peek::Inside;
use crate::browse_view::{CAP, GAP, above, cap, face, free, piece, when};
use crate::brush::{Brush, Face};
use crate::disk_view::amount;
use crate::folder::AWAY;
use crate::notes_view::grouped;
use crate::route;
use crate::ui::{Align, RectF};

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

/// La tarjeta y, dentro de ella, el hueco de lo que se enseña.
pub(crate) fn places((w, h): (f32, f32)) -> (RectF, RectF) {
    let far = if w < 520.0 || h < 400.0 { GAP } else { FAR };
    let card = RectF::new(0.0, 0.0, w, h).inset(far);
    (card, RectF { y: card.y + HEAD, h: card.h - HEAD - FOOT, ..card })
}

/// Por encima de la ventana, que se ve apagada. Al pulsar fuera de la tarjeta se cierra.
pub(crate) fn draw(v: &mut Brush<Act>, b: &Browse, kit: &Kit) {
    let Some(i) = b.seen() else { return };
    let (card, inner) = places(kit.room);
    let all = RectF::new(0.0, 0.0, kit.room.0, kit.room.1);
    v.s.rect(all, 0.0, kit.look.solid().faded(0.65));
    v.area(all, Act::Peek);
    above(v, card);
    v.area(card, Act::Peeked);
    head(v, b, i, &card, kit);
    if b.is_bare(kit.now) {
        bare(v, b, i, &inner, kit);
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
    if t.pick.many() > 1 {
        let number = |n: usize| grouped(n, b.here.group);
        let at = number(1 + t.pick.all().take_while(|own| *own < i).count());
        let text = format!("{at} {} {}", b.say("de", "of"), number(t.pick.many()));
        let own = v.wide(&text, 12.0);
        wide -= own + GAP;
        v.text(RectF { x: r.right() - own, w: own, ..r }, &text, 12.0, k.dim, Align::Left);
    }
    let (item, is_drive) = (t.list.at(n), drive(b, i).is_some());
    let size = (!t.list.is_folder(n)).then(|| amount(item.size, b.here.spanish));
    let kind = (!is_drive).then(|| t.list.kind(n).name.clone());
    let all = [kind, size, Some(when(item.changed, b, kit))].into_iter().flatten();
    let all: Vec<_> = all.filter(|text| !text.is_empty()).collect();
    v.text(RectF { w: wide, ..r }, &all.join("  ·  "), 12.0, k.dim, Align::Left);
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
    let path = b.tab().path(i).filter(|path| route::is_root(path))?;
    b.drives.iter().find(|d| route::is_same(&d.path, &path))
}

/// De una unidad, lo que le queda; de una carpeta, lo que lleva dentro.
fn known(b: &Browse, i: usize) -> String {
    let t = b.tab();
    if let Some(d) = drive(b, i) {
        return free(b, d);
    }
    if t.list.at(t.shown.all[i]).bits & AWAY != 0 {
        return b.say("Solo en la nube", "Only in the cloud").into();
    }
    let Some(Inside::Folder { folders, files, bytes, is_over }) = b.seen_inside() else { return String::new() };
    let part = |n: usize, (one, many): (&str, &str)| {
        (n > 0).then(|| format!("{} {}", grouped(n, b.here.group), if n == 1 { one } else { many }))
    };
    let (file, folder) = match b.here.spanish {
        true => (("archivo", "archivos"), ("carpeta", "carpetas")),
        false => (("file", "files"), ("folder", "folders")),
    };
    let all: Vec<_> = [part(*files, file), part(*folders, folder)].into_iter().flatten().collect();
    let size = if *files > 0 { format!("  ·  {}", amount(*bytes, b.here.spanish)) } else { String::new() };
    match (all.is_empty(), is_over) {
        (true, true) => b.say("Está vacía", "Empty").into(),
        (true, false) => String::new(),
        (false, _) => format!("{}{size}{}", all.join(", "), if *is_over { "" } else { "…" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Ask;
    use crate::browse::tests::{Desk, all};
    use crate::browse_peek::Inside;
    use crate::browse_view::MIN;
    use crate::browse_view::tests::*;
    use crate::panels::tests::paints;
    use crate::tab::View;
    use crate::ui::{Align, Color, Op, Scene};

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

    /// Nada se sale de la tarjeta ni se tapa, en todos los tamaños.
    #[test]
    fn todo_cabe_en_la_tarjeta() {
        type Ready = fn() -> Desk;
        let all: [(&str, Ready); 6] = [
            ("un archivo", || with("acta.docx")),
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
        // Lo demás no se enseña con él.
        d.wait(1.0);
        d.key("end");
        d.tells(Inside::Picture);
        d.wait(1.0);
        assert_eq!(icons(&mut d), []);
        // Sin imágenes, su símbolo.
        let mut d = with("Facturas");
        let sign = read(&card(&mut d)).1.into_iter().find(|w| w.text == "folder").unwrap();
        assert_eq!((sign.at, sign.color, sign.align), (own, d.look.accent, Align::Center));
    }
}
