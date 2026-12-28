//! Cómo se ve el explorador de archivos y qué se puede pulsar en él, en puntos. Lo que hace cada cosa está
//! en [`crate::browse`].

use crate::browse::{Browse, Focus, HINTS, Kit, Piece, Spot};
use crate::browse_menu::{Act, Field, Menu, by_name};
use crate::browse_prefs::{COLUMNS, Known};
use crate::brush::{Brush, Face, ROUND, SHORT};
use crate::dates::Date;
use crate::disk_view::amount;
use crate::folder::{AWAY, By};
use crate::notes_view::grouped;
use crate::pad::Ink;
use crate::roll::Roll;
use crate::route;
use crate::tab::{Place, Trouble, View};
use crate::ui::{Align, Color, Op, RectF, Scene, Scroll, rows};

/// Lo que mide la ventana, como mínimo y la primera vez.
pub const MIN: (f32, f32) = (420.0, 300.0);
pub const SIZE: (f32, f32) = (1000.0, 640.0);

/// Las filas de arriba: las pestañas, a dónde se va y lo que se puede hacer. Y lo que miden sus botones.
const HEAD: f32 = 40.0;
const WAY: f32 = 40.0;
const TOOLS: f32 = 40.0;
const CAP: f32 = 30.0;
/// Lo que dejan las pestañas a su derecha: el botón de una nueva y el de verlas todas.
const ENDS: f32 = 72.0;
/// Lo que mide una pestaña además de su nombre: su símbolo y la «x».
const TAB: f32 = 62.0;
const CROSS: f32 = 22.0;
/// Lo que puede medir el campo de buscar.
const FIND: (f32, f32) = (120.0, 240.0);
/// El ancho de la ventana con el que cabe el panel de al lado, y lo que le deja a la lista.
const WITH_SIDE: f32 = 520.0;
const LEAST: f32 = 300.0;
/// La fila de un sitio del panel, y lo que ocupa una raya entre dos.
const SPOT: f32 = 30.0;
const APART: f32 = 11.0;
/// Los títulos de las columnas, y lo mínimo que mide la del nombre.
const HEADS: f32 = 30.0;
pub(crate) const NAME: f32 = 180.0;
const STATUS: f32 = 28.0;
const BAR: f32 = 12.0;
const GAP: f32 = 8.0;
/// El icono de una fila y el de una tarjeta del inicio, y dónde empieza el nombre en cada una.
const SMALL: f32 = 18.0;
const LARGE: f32 = 40.0;
const AFTER_SMALL: f32 = 36.0;
const AFTER_LARGE: f32 = 64.0;
/// Un renglón del nombre de un icono, y lo mínimo que mide el campo en el que se cambia.
const LINE: f32 = 17.0;
const EDIT: f32 = 160.0;
/// Un aviso, y lo que se dice en medio de la lista.
const NOTE: f32 = 460.0;
const SAYS: f32 = 380.0;

/// Dónde va cada cosa. Lo que no se ve no mide nada.
#[derive(Clone, Copy, Debug, Default)]
pub struct Parts {
    pub strip: RectF,
    /// A dónde se va y lo que se busca, y dentro de cada hueco, su renglón.
    pub path: RectF,
    pub address: RectF,
    pub find: RectF,
    pub seek: RectF,
    pub tools: RectF,
    /// El panel de al lado, y la barra para bajar por él.
    pub side: RectF,
    pub side_down: RectF,
    pub heads: RectF,
    pub list: RectF,
    pub down: RectF,
    pub status: RectF,
}

/// El renglón de un campo, en medio de su hueco.
fn row(r: &RectF, (left, right): (f32, f32), kit: &Kit) -> RectF {
    let high = kit.field.size().0 as f32 / kit.scale;
    let (x, end) = (kit.snap(r.x + left), kit.snap(r.right() - right));
    RectF::new(x, kit.snap(r.y + (r.h - high) / 2.0), end - x, high)
}

pub fn parts(b: &Browse, kit: &Kit) -> Parts {
    let ((w, h), t) = (kit.room, b.tab());
    let mut p = Parts { strip: RectF::new(GAP, (HEAD - CAP) / 2.0, w - ENDS - GAP, CAP), ..Parts::default() };
    let y = HEAD + (WAY - CAP) / 2.0;
    let find = (w * 0.28).clamp(FIND.0, FIND.1).floor();
    p.find = RectF::new(w - GAP - find, y, find, CAP);
    p.seek = row(&p.find, (30.0, CAP), kit);
    let x = GAP + 4.0 * (CAP + 4.0) + 4.0;
    p.path = RectF::new(x, y, p.find.x - GAP - x, CAP);
    p.address = row(&p.path, (32.0, 10.0), kit);
    p.tools = RectF::new(0.0, HEAD + WAY, w, TOOLS);
    let top = p.tools.bottom();
    let high = (h - top - STATUS).max(0.0);
    p.status = RectF::new(0.0, top + high, w, STATUS);
    if b.prefs.side && w >= WITH_SIDE {
        p.side = RectF::new(0.0, top, kit.snap(b.prefs.side_wide.min(w - LEAST)), high);
        p.side_down = RectF::new(p.side.w - BAR, top, BAR, high);
    }
    let has_heads = t.form.view == View::Rows && *t.source() != Place::Home && t.trouble.is_none();
    let heads = if has_heads { HEADS.min(high) } else { 0.0 };
    p.list = RectF::new(p.side.w + GAP, kit.snap(top + heads), w - p.side.w - GAP - BAR, high - heads);
    p.heads = RectF { y: top, h: heads, ..p.list };
    p.down = RectF::new(w - BAR, p.list.y, BAR, p.list.h);
    p
}

/// Las columnas que caben, con el hueco de su título. El nombre se queda con lo que dejan las demás. Si es
/// muy poco, se quitan las últimas.
pub(crate) fn columns(b: &Browse, p: &Parts) -> Vec<(By, RectF)> {
    let wide = |by: By| b.prefs.columns.get(by).filter(|c| c.on).map(|c| (by, c.wide));
    let mut all: Vec<(By, f32)> = COLUMNS.into_iter().filter_map(wide).collect();
    let rest = |all: &[(By, f32)]| p.heads.w - all.iter().map(|c| c.1).sum::<f32>();
    while !all.is_empty() && rest(&all) < NAME {
        all.pop();
    }
    all.insert(0, (By::Name, rest(&all)));
    let mut x = p.heads.x;
    let place = |(by, w)| {
        x += w;
        (by, RectF::new(x - w, p.heads.y, w, p.heads.h))
    };
    all.into_iter().map(place).collect()
}

/// Las pestañas, con lo que les gustaría medir.
pub(crate) fn tabs(b: &Browse, kit: &Kit) -> Vec<(u64, f32)> {
    let wide = |place| kit.measure.text(&b.called(place), &kit.look.font(13.0, 400)).0;
    b.tabs().iter().map(|t| (t.id, TAB + wide(&t.place))).collect()
}

/// La marca de una barra, que no mide nada si no hace falta.
pub(crate) fn mark(roll: &Roll, all: &RectF, kit: &Kit) -> RectF {
    let most = roll.most();
    if most <= 0.0 {
        return RectF::default();
    }
    let own = (all.h * all.h / (all.h + most)).max(SHORT).min(all.h);
    RectF::new(all.x, all.y + (all.h - own) * roll.at(kit.now, kit.scale) / most, all.w, own)
}

// -------------------------------------------------------------------------- lo que hay en la lista

/// Dónde va uno, su icono y su nombre, contando desde el principio de la lista.
struct Cell {
    whole: RectF,
    icon: RectF,
    name: RectF,
}

/// En una fila, `wide` es lo que mide la columna del nombre.
fn cell(b: &Browse, i: usize, wide: f32) -> Cell {
    let t = b.tab();
    let whole = t.spread.place(i);
    let (x, y) = (whole.x, whole.y);
    let icon = |x: f32, side: f32| RectF::new(x, y + (whole.h - side) / 2.0, side, side);
    match (t.source(), t.form.view) {
        (Place::Home, _) => {
            let name = RectF::new(x + AFTER_LARGE, y + 10.0, whole.w - AFTER_LARGE - GAP, 20.0);
            Cell { whole, icon: icon(x + 12.0, LARGE), name }
        }
        (_, View::Rows) => {
            let name = RectF::new(x + AFTER_SMALL, y, wide - AFTER_SMALL - GAP, whole.h);
            Cell { whole, icon: icon(x + GAP, SMALL), name }
        }
        (_, View::Icons(side)) => {
            let side = f32::from(side);
            let icon = RectF::new(x + (whole.w - side) / 2.0, y + 6.0, side, side);
            Cell { whole, icon, name: RectF::new(x + 4.0, icon.bottom() + 4.0, whole.w - 8.0, 2.0 * LINE) }
        }
    }
}

/// De dónde se coge uno para llevárselo: en una fila, del icono o del nombre.
pub(crate) fn name_place(b: &Browse, i: usize, p: &Parts, kit: &Kit) -> RectF {
    let (c, t) = (cell(b, i, columns(b, p)[0].1.w), b.tab());
    if *t.source() == Place::Home || t.form.view != View::Rows {
        return c.whole;
    }
    let wide = kit.measure.text(b.label(i), &kit.look.font(13.0, 400)).0.min(c.name.w);
    RectF { w: c.name.x + wide + GAP - c.whole.x, ..c.whole }
}

/// El renglón en el que se cambia un nombre, si se ve.
pub(crate) fn name_line(b: &Browse, p: &Parts, kit: &Kit) -> Option<RectF> {
    let c = cell(b, b.find(&b.naming.as_ref()?.name)?, columns(b, p)[0].1.w);
    let mut r = c.name;
    if b.tab().form.view != View::Rows {
        let wide = r.w.max(EDIT).min(p.list.w - 2.0 * GAP);
        let x = (c.whole.x + (c.whole.w - wide) / 2.0).min(p.list.w - GAP - wide).max(GAP);
        r = RectF::new(x, r.y - 2.0, wide, LINE + 6.0);
    }
    let by = b.tab().roll.at(kit.now, kit.scale);
    let line = row(&RectF::new(p.list.x + r.x, p.list.y + r.y - by, r.w, r.h), (0.0, 0.0), kit);
    (line.y >= p.list.y && line.bottom() <= p.list.bottom()).then_some(line)
}

/// El renglón de un campo.
pub(crate) fn line(b: &Browse, field: Field, p: &Parts, kit: &Kit) -> RectF {
    match field {
        Field::Address => p.address,
        Field::Seek => p.seek,
        Field::Name => name_line(b, p, kit).unwrap_or_default(),
    }
}

// -------------------------------------------------------------------------- el panel de al lado

/// El símbolo de un sitio.
pub(crate) fn icon(b: &Browse, place: &Place) -> &'static str {
    let Some(path) = place.path() else { return "home" };
    match b.known(path) {
        Some(Known::Desktop) => "desktop",
        Some(Known::Documents) => "file",
        Some(Known::Downloads) => "download",
        Some(Known::Music) => "music",
        Some(Known::Pictures) => "photo",
        Some(Known::Videos) => "video",
        None if b.here.cloud.as_ref().is_some_and(|c| route::is_same(c, path)) => "cloud",
        None if route::is_root(path) => "disk",
        None => "folder",
    }
}

/// Dónde va cada sitio, contando desde el principio del panel.
fn spots(all: &[Spot], wide: f32) -> Vec<RectF> {
    let mut y = GAP;
    let place = |s: &Spot| {
        y += SPOT + if s.line { APART } else { 0.0 };
        RectF::new(6.0, y - SPOT, wide - 6.0 - BAR, SPOT)
    };
    all.iter().map(place).collect()
}

/// Lo que mide el panel entero.
pub(crate) fn side_long(b: &Browse) -> f32 {
    spots(&b.spots(), 0.0).last().map_or(0.0, |r| r.bottom() + GAP)
}

/// Mueve el panel lo justo para que se vea uno.
pub(crate) fn reveal_spot(b: &mut Browse, at: usize, kit: &Kit) {
    b.fit(kit);
    if let Some(r) = spots(&b.spots(), 0.0).get(at) {
        b.side_roll.reveal(r.y, r.bottom(), kit.now, kit.moves);
    }
}

// -------------------------------------------------------------------------- lo que se dice

/// Cuándo fue. Lo de hoy y lo de ayer, con palabras.
fn when(at: i64, b: &Browse, kit: &Kit) -> String {
    if at == 0 {
        return String::new();
    }
    let t = (kit.clock.local)(at);
    let day = Date::new(t.year.into(), t.month.into(), t.day.into());
    let near = match day.map(|d| kit.clock.today.number() - d.number()) {
        Some(0) => b.say("Hoy", "Today"),
        Some(1) => b.say("Ayer", "Yesterday"),
        _ => return (kit.date)(at, true),
    };
    format!("{near}, {}", (kit.date)(at, false))
}

/// Lo que se lee cuando no hay nada que enseñar, y lo que se puede hacer.
fn nothing(b: &Browse, kit: &Kit) -> Option<(String, Option<(&'static str, Act)>)> {
    let t = b.tab();
    let name = b.called(&t.place);
    let say = |es: String, en: String| if b.here.spanish { es } else { en };
    let again = Some((b.say("Volver a mirar", "Look again"), Act::Again));
    if t.is_stale() {
        let text = || say(format!("Abriendo «{name}»…"), format!("Opening “{name}”…"));
        return t.is_slow(kit.now).then(|| (text(), None));
    }
    if let Some(why) = &t.trouble {
        return Some(match why {
            Trouble::Missing => (
                say(
                    format!("«{name}» no está. Puede que se haya movido o que falte su unidad."),
                    format!("“{name}” is not there. It may have been moved, or its drive may be missing."),
                ),
                again,
            ),
            Trouble::Denied => (
                say(format!("Windows no deja ver «{name}»."), format!("Windows does not let you see “{name}”.")),
                t.place.path().map(|path| {
                    (b.say("Abrir con el de Windows", "Open with the Windows one"), Act::Windows(path.into()))
                }),
            ),
            Trouble::Away => (
                say(
                    format!("No se llega a «{name}». Puede que el equipo esté apagado o que no haya red."),
                    format!("“{name}” can't be reached. The computer may be off, or there may be no network."),
                ),
                again,
            ),
            Trouble::File | Trouble::Other(_) => {
                let more = if let Trouble::Other(more) = why { more.trim() } else { "" };
                (say(format!("No se puede abrir «{name}». {more}"), format!("Can't open “{name}”. {more}")), again)
            }
        });
    }
    if !t.shown.all.is_empty() {
        None
    } else if !t.filter.trim().is_empty() {
        let text = say(format!("Nada se llama «{}».", t.filter), format!("Nothing is called “{}”.", t.filter));
        Some((text, Some((b.say("Ver todo", "Show everything"), Act::Unseek))))
    } else {
        Some((b.say("Esta carpeta está vacía.", "This folder is empty.").into(), None))
    }
}

/// Cuántos hay, cuántos están elegidos y lo que ocupan.
fn counts(b: &Browse) -> String {
    let t = b.tab();
    if t.is_stale() || t.trouble.is_some() {
        return String::new();
    }
    let number = |n: usize| grouped(n, b.here.group);
    let mut all = vec![];
    if t.place != Place::Home {
        let n = t.shown.all.len();
        all.push(format!(
            "{} {}",
            number(n),
            if n == 1 { b.say("elemento", "item") } else { b.say("elementos", "items") }
        ));
    }
    let many = t.pick.many();
    if many > 0 {
        all.push(format!(
            "{} {}",
            number(many),
            match many {
                1 => b.say("elegido", "selected"),
                _ => b.say("elegidos", "selected"),
            }
        ));
        let picked = t.pick.all().map(|i| t.shown.all[i]);
        // Lo que ocupa una carpeta no se sabe sin recorrerla.
        if t.place != Place::Home && !picked.clone().any(|n| t.list.is_folder(n)) {
            all.push(amount(picked.map(|n| t.list.at(n).size).sum(), b.here.spanish));
        }
    }
    all.join("  ·  ")
}

// -------------------------------------------------------------------------- dibujar

pub fn draw(b: &mut Browse, kit: &Kit) -> (Scene, Vec<Act>) {
    let p = b.fit(kit);
    let mut v = Brush::new(kit.look, kit.measure, kit.room);
    list(&mut v, b, &p, kit);
    if let Some(r) = name_line(b, &p, kit) {
        let r = RectF::new(r.x - 6.0, r.y - 3.0, r.w + 12.0, r.h + 6.0);
        v.field(r, true);
        v.area(r, Act::Field(Field::Name));
        write(&mut v, b, Field::Name, &p, kit);
    }
    heads(&mut v, b, &p);
    side(&mut v, b, &p, kit);
    head(&mut v, b, &p, kit);
    way(&mut v, b, &p, kit);
    tools(&mut v, b, &p);
    status(&mut v, b, &p);
    note(&mut v, b, &p);
    hints(&mut v, b, &p);
    (v.s, v.acts)
}

/// Lo que hay escrito en un campo.
fn write(v: &mut Brush<Act>, b: &mut Browse, field: Field, p: &Parts, kit: &Kit) {
    let (k, r) = (kit.look, line(b, field, p, kit));
    let is_on = b.focus == Focus::Field(field);
    let font = k.font(13.0, 400);
    let caret = (is_on && b.is_lit(kit.now)).then_some(k.text);
    // Lo elegido solo se enseña en el campo en el que se escribe.
    let picked = if is_on { k.accent.faded(0.38) } else { Color::default() };
    let ink = Ink { font: &font, text: k.text, picked, caret, found: None, wrong: None };
    if let Some(pad) = b.pad_mut(field) {
        pad.draw(&mut v.s, (r.x, r.y), &ink, kit.field);
    }
}

fn bar(v: &mut Brush<Act>, all: RectF, mark: RectF, act: Act) {
    v.bar(all, mark, RectF::new(mark.x + 3.0, mark.y + 2.0, mark.w - 6.0, mark.h - 4.0), act);
}

fn list(v: &mut Brush<Act>, b: &Browse, p: &Parts, kit: &Kit) {
    let (t, k) = (b.tab(), kit.look);
    v.area(RectF::new(p.list.x - GAP, p.list.y, p.list.w + GAP, p.list.h), Act::List);
    let by = t.roll.at(kit.now, kit.scale);
    let place = |r: RectF| RectF { x: p.list.x + r.x, y: p.list.y + r.y, ..r };
    v.s.list(Scroll { clip: p.list, by, long: 0.0 });
    if !t.is_blank(kit.now) {
        let all = t.spread.heads().zip(&t.shown.groups);
        for (r, g) in all.filter(|(r, _)| r.bottom() > by && r.y < by + p.list.h) {
            let (r, font) = (place(r), k.font(13.0, 600));
            let own = RectF::new(r.x + GAP, r.y + 6.0, r.w - 2.0 * GAP, r.h - 6.0);
            v.s.text(own, &g.title, &font, k.ink(), Align::Left);
            let wide = v.measure.text(&g.title, &font).0.ceil() + 12.0;
            v.line(RectF::new(own.x + wide, own.y + (own.h / 2.0).round(), own.w - wide, 1.0));
        }
        let columns = columns(b, p);
        for i in t.spread.between(by, p.list.h) {
            let c = cell(b, i, columns[0].1.w);
            item(v, b, i, &Cell { whole: place(c.whole), icon: place(c.icon), name: place(c.name) }, &columns, kit);
        }
        if let Some(r) = b.swept(p, kit).map(place) {
            v.s.rect(r, 2.0, k.accent.faded(0.16));
            v.s.edge(r, 2.0, 1.0, [k.accent.faded(0.7); 4]);
        }
    }
    v.s.end_list(k.dim);
    if let Some((text, cap)) = nothing(b, kit) {
        let wide = (p.list.w - 2.0 * GAP).min(SAYS);
        let mut y = p.list.y + (p.list.h * 0.3).round();
        for t in rows(&text, wide, &k.font(13.0, 400), v.measure, 4) {
            v.text(RectF::new(p.list.x + (p.list.w - wide) / 2.0, y, wide, 20.0), &t, 13.0, k.dim, Align::Center);
            y += 20.0;
        }
        if let Some((text, act)) = cap {
            let own = v.wide(text, 13.0) + 28.0;
            v.cap(RectF::new(p.list.x + (p.list.w - own) / 2.0, y + 12.0, own, CAP), Face::Text(text), act, false);
        }
    }
    bar(v, p.down, mark(&t.roll, &p.down, kit), Act::Bar);
}

/// Uno de la lista.
fn item(v: &mut Brush<Act>, b: &Browse, i: usize, c: &Cell, columns: &[(By, RectF)], kit: &Kit) {
    let (t, k) = (b.tab(), kit.look);
    let n = t.shown.all[i];
    let (item, kind, is_folder) = (t.list.at(n), t.list.kind(n), t.list.is_folder(n));
    let is_home = *t.source() == Place::Home;
    let is_lively = b.front && matches!(b.focus, Focus::List | Focus::Field(Field::Name));
    if t.pick.has(i) {
        v.s.rect(c.whole, ROUND, if is_lively { k.accent.faded(0.28) } else { k.text.faded(0.12) });
    } else if is_home {
        v.s.rect(c.whole, ROUND, k.card);
    }
    v.click(c.whole, Act::Item(i));
    if is_lively && t.pick.focus() == Some(i) && !(t.pick.has(i) && t.pick.many() == 1) {
        v.s.edge(c.whole, ROUND, 1.0, [k.text.faded(0.4); 4]);
    }
    // Lo cortado y lo oculto, más apagados.
    let faint = if b.is_cut(i) || t.list.is_hidden(n) { 0.5 } else { 1.0 };
    let own = Piece { folder: t.source().path(), name: t.name(i), is_folder, item, kind, side: c.icon.w };
    match kit.art.of(&own) {
        Some(a) => {
            let (w, h) = (c.icon.w * a.wide, c.icon.h * a.high);
            let rect = RectF::new(c.icon.x + (c.icon.w - w) / 2.0, c.icon.y + (c.icon.h - h) / 2.0, w, h);
            v.s.ops.push(Op::Image { rect, image: a.image, alpha: faint });
        }
        None => {
            let name = if route::is_root(t.name(i)) && is_home {
                "disk"
            } else if is_folder {
                "folder"
            } else {
                "file"
            };
            let color = if is_folder { k.accent } else { k.dim };
            v.symbol(c.icon, name, (c.icon.w * 0.88).round(), color.faded(faint));
        }
    }
    let (text, dim) = (k.text.faded(faint), k.dim.faded(faint));
    let mut name = c.name;
    let is_away = item.bits & AWAY != 0;
    if is_away && !is_home {
        // Está solo en la nube.
        let (x, y) = if t.form.view == View::Rows { (name.right() - 14.0, name.y) } else { (c.icon.x, c.icon.y) };
        let high = if t.form.view == View::Rows { name.h } else { 14.0 };
        v.symbol(RectF::new(x, y, 14.0, high), "cloud", 11.0, dim);
        name.w -= if t.form.view == View::Rows { 20.0 } else { 0.0 };
    }
    let is_named = b.naming.as_ref().is_some_and(|own| own.name == t.name(i));
    let label = if is_named { "" } else { b.label(i) };
    if is_home {
        return card(v, b, i, c, label);
    }
    if t.form.view != View::Rows {
        for (n, line) in (0..).zip(rows(label, name.w, &k.font(12.5, 400), v.measure, 2)) {
            let r = RectF::new(name.x, name.y + LINE * n as f32, name.w, LINE);
            v.text(r, &line, 12.5, text, Align::Center);
        }
        return;
    }
    v.text(name, label, 13.0, text, Align::Left);
    for (by, r) in &columns[1..] {
        let own = RectF::new(r.x + GAP, c.whole.y, r.w - 2.0 * GAP, c.whole.h);
        let (says, align) = match by {
            By::Changed => (when(item.changed, b, kit), Align::Left),
            By::Made => (when(item.made, b, kit), Align::Left),
            By::Kind => (kind.name.clone(), Align::Left),
            By::Size if is_folder => continue,
            By::Size => (amount(item.size, b.here.spanish), Align::Right),
            By::Name => continue,
        };
        v.text(own, &says, 13.0, dim, align);
    }
}

/// Lo que se lee en una tarjeta del inicio: de una unidad, lo que queda libre; de lo demás, dónde está.
fn card(v: &mut Brush<Act>, b: &Browse, i: usize, c: &Cell, label: &str) {
    let (k, path) = (v.look, b.tab().name(i));
    let drive = b.drives.iter().find(|d| d.total > 0 && route::is_same(&d.path, path));
    let below = |y: f32, h: f32| RectF::new(c.name.x, c.name.y + y, c.name.w, h);
    v.text(
        if drive.is_some() { RectF { y: c.name.y - 3.0, ..c.name } } else { c.name },
        label,
        13.0,
        k.text,
        Align::Left,
    );
    let Some(d) = drive else {
        let folder = route::parent(path).unwrap_or(path);
        return v.text(below(22.0, 18.0), folder, 12.0, k.dim, Align::Left);
    };
    used(v, below(20.0, 4.0), d.used as f32 / d.total as f32);
    let (free, all) = (d.total.saturating_sub(d.used), d.total);
    let (free, all) = (amount(free, b.here.spanish), amount(all, b.here.spanish));
    let says = if b.here.spanish { format!("{free} libres de {all}") } else { format!("{free} free of {all}") };
    v.text(below(28.0, 18.0), &says, 12.0, k.dim, Align::Left);
}

/// Cuánto hay ocupado de una unidad.
fn used(v: &mut Brush<Act>, r: RectF, part: f32) {
    let k = v.look;
    v.s.rect(r, r.h / 2.0, k.text.faded(0.16));
    let color = if part > 0.9 { k.danger } else { k.accent };
    v.s.rect(RectF { w: (r.w * part).clamp(r.h.min(r.w), r.w), ..r }, r.h / 2.0, color);
}

/// Los títulos de las columnas.
fn heads(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    if p.heads.h == 0.0 {
        return;
    }
    let (k, order, all) = (v.look, b.tab().form.order, columns(b, p));
    for (by, r) in &all {
        let (name, is_it) = (by_name(*by, b.here.spanish), order.by == *by);
        v.click(*r, Act::Sort(*by));
        let color = if is_it { k.text } else { k.dim };
        let mark = if is_it { 16.0 } else { 0.0 };
        let wide = v.wide(name, 12.5).min(r.w - 2.0 * GAP - mark);
        let x = if *by == By::Size { r.right() - GAP - wide - mark } else { r.x + GAP };
        v.text(RectF::new(x, r.y, wide, r.h), name, 12.5, color, Align::Left);
        if is_it {
            v.symbol(RectF::new(x + wide + 4.0, r.y, 12.0, r.h), if order.up { "up" } else { "down" }, 8.0, k.ink());
        }
    }
    for (by, r) in &all[1..] {
        v.line(RectF::new(r.x, r.y + 8.0, 1.0, r.h - 16.0));
        v.area(RectF::new(r.x - 4.0, r.y, 8.0, r.h), Act::Edge(*by));
    }
}

fn side(v: &mut Brush<Act>, b: &Browse, p: &Parts, kit: &Kit) {
    if p.side.w == 0.0 {
        return;
    }
    let (k, all) = (kit.look, b.spots());
    let by = b.side_roll.at(kit.now, kit.scale);
    v.s.list(Scroll { clip: p.side, by, long: 0.0 });
    for (n, (spot, r)) in all.iter().zip(spots(&all, p.side.w)).enumerate() {
        let r = RectF { x: p.side.x + r.x, y: p.side.y + r.y, ..r };
        if spot.line {
            v.line(RectF::new(r.x + 4.0, r.y - (APART + 1.0) / 2.0, r.w - 8.0, 1.0));
        }
        let is_here = matches!(&spot.act, Act::To(place) if place.is(&b.tab().place));
        if is_here {
            v.s.rect(r, ROUND, k.text.faded(0.1));
        }
        v.click(r, spot.act.clone());
        if b.front && b.focus == Focus::Side(n) {
            v.s.edge(r, ROUND, 1.0, [k.text.faded(0.4); 4]);
        }
        v.symbol(RectF::new(r.x + 8.0, r.y, 16.0, r.h), spot.icon, 14.0, if is_here { k.ink() } else { k.dim });
        let name = RectF::new(r.x + 34.0, r.y, r.w - 34.0 - GAP, r.h - if spot.used.is_some() { 7.0 } else { 0.0 });
        v.text(name, &spot.name, 13.0, k.text, Align::Left);
        if let Some(part) = spot.used {
            used(v, RectF::new(name.x, r.bottom() - 8.0, name.w, 3.0), part);
        }
    }
    v.s.end_list(k.dim);
    bar(v, p.side_down, mark(&b.side_roll, &p.side_down, kit), Act::SideBar);
    v.line(RectF::new(p.side.right() - 1.0, p.side.y, 1.0, p.side.h));
    v.area(RectF::new(p.side.right() - 4.0, p.side.y, 8.0, p.side.h), Act::SideEdge);
}

/// Las pestañas.
fn head(v: &mut Brush<Act>, b: &Browse, p: &Parts, kit: &Kit) {
    let (k, now) = (kit.look, kit.now);
    v.s.list(Scroll { clip: p.strip, by: 0.0, long: 0.0 });
    v.area(p.strip, Act::Strip);
    let mut places = b.strip.places(now);
    // La que se lleva se pinta la última, encima de las demás.
    places.sort_by_key(|t| Some(t.0) == b.strip.carried());
    for (id, x, w) in places {
        let Some(t) = b.tabs().iter().find(|t| t.id == id) else { continue };
        let r = RectF::new(p.strip.x + x, p.strip.y, w, p.strip.h);
        if b.strip.carried() == Some(id) {
            v.s.rect(r, ROUND, k.background);
        }
        let is_shown = id == b.tab().id;
        if is_shown {
            v.s.rect(r, ROUND, k.text.faded(0.1));
        }
        v.click(r, Act::Tab(id));
        let room = r.w - TAB;
        // Mientras se abre o se cierra no cabe nada.
        if room <= 0.0 {
            continue;
        }
        v.symbol(
            RectF::new(r.x + 8.0, r.y, 16.0, r.h),
            icon(b, &t.place),
            13.0,
            if is_shown { k.ink() } else { k.dim },
        );
        let name = RectF::new(r.x + 31.0, r.y, room, r.h);
        v.text(name, &b.called(&t.place), 13.0, if is_shown { k.text } else { k.dim }, Align::Left);
        let close = RectF::new(r.right() - CROSS - 4.0, r.y + (r.h - CROSS) / 2.0, CROSS, CROSS);
        v.click(close, Act::Close(Some(id)));
        v.symbol(close, "close", 8.0, k.dim);
    }
    v.s.end_list(k.dim);
    let x = p.strip.x + b.strip.end(now).clamp(0.0, p.strip.w) + 4.0;
    v.cap(RectF::new(x, p.strip.y, CAP, CAP), Face::Symbol("add"), Act::New, false);
    if b.strip.is_over() {
        let r = RectF::new(kit.room.0 - CAP - 4.0, p.strip.y, CAP, CAP);
        v.cap(r, Face::Symbol("down"), Act::Menu(Menu::Tabs), false);
    }
}

/// Un botón con un símbolo. Si ahora no sirve, se ve apagado y no se puede pulsar.
fn cap(v: &mut Brush<Act>, b: &Browse, r: RectF, name: &str, act: Act) {
    if b.can(&act) {
        v.cap(r, Face::Symbol(name), act, false);
    } else {
        v.symbol(r, name, 12.0, v.look.dim.faded(0.4));
    }
}

/// A dónde se va, por dónde se ha pasado y lo que se busca.
fn way(v: &mut Brush<Act>, b: &mut Browse, p: &Parts, kit: &Kit) {
    let k = kit.look;
    let caps = [("left", Act::Back), ("right", Act::Forth), ("above", Act::Up), ("refresh", Act::Again)];
    for (n, (name, act)) in (0..).zip(caps) {
        cap(v, b, RectF::new(GAP + (CAP + 4.0) * n as f32, p.path.y, CAP, CAP), name, act);
    }
    let is_on = b.focus == Focus::Field(Field::Address);
    v.field(p.path, is_on);
    if b.going.is_some() {
        v.area(p.path, Act::Field(Field::Address));
        v.symbol(RectF::new(p.path.x + 8.0, p.path.y, 16.0, CAP), icon(b, &b.tab().place), 13.0, k.dim);
        write(v, b, Field::Address, p, kit);
    } else {
        v.area(p.path, Act::Blank);
        trail(v, b, p);
    }
    v.field(p.find, b.focus == Focus::Field(Field::Seek));
    v.area(p.find, Act::Field(Field::Seek));
    v.symbol(RectF::new(p.find.x + 8.0, p.find.y, 14.0, CAP), "search", 11.0, k.dim);
    if b.seek.writer.text().is_empty() {
        let hint = RectF { y: p.find.y, h: p.find.h, ..p.seek };
        v.text(hint, b.say("Buscar aquí", "Search here"), 13.0, k.dim.faded(0.8), Align::Left);
    } else {
        let r = RectF::new(p.find.right() - CROSS - 4.0, p.find.y + (CAP - CROSS) / 2.0, CROSS, CROSS);
        v.click(r, Act::Unseek);
        v.symbol(r, "close", 8.0, k.dim);
    }
    write(v, b, Field::Seek, p, kit);
}

/// El camino hasta donde se está. Lo que no cabe se quita por el principio, y sale en un menú.
fn trail(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    const PAD: f32 = 7.0;
    const HOME: f32 = 28.0;
    const NEXT: f32 = 12.0;
    let (k, r) = (v.look, p.path.inset(2.0));
    let whole = RectF::new(r.x, r.y, HOME, r.h);
    let Some(path) = b.tab().place.path() else {
        v.symbol(whole, "home", 13.0, k.ink());
        let own = RectF::new(whole.right() + 4.0, r.y, r.right() - whole.right() - 4.0, r.h);
        return v.text(own, &b.called(&Place::Home), 13.0, k.text, Align::Left);
    };
    v.click(whole, Act::To(Place::Home));
    v.symbol(whole, "home", 13.0, k.dim);
    let named = |c: route::Crumb| {
        let place = Place::Folder(c.path);
        let name = b.called(&place);
        let wide = v.wide(&name, 13.0) + 2.0 * PAD;
        (place, name, wide)
    };
    let mut all: Vec<_> = route::crumbs(path).into_iter().map(named).collect();
    let mut room = r.w - HOME - all.iter().map(|c| c.2 + NEXT).sum::<f32>();
    let mut gone = 0;
    while room < 0.0 && gone + 1 < all.len() {
        // El botón de los que se quitan también ocupa.
        room += all[gone].2 + NEXT - if gone == 0 { HOME + NEXT } else { 0.0 };
        gone += 1;
    }
    let mut x = whole.right();
    let next = |v: &mut Brush<Act>, x: &mut f32| {
        v.symbol(RectF::new(*x, r.y, NEXT, r.h), "forward", 7.0, k.dim);
        *x += NEXT;
    };
    if gone > 0 {
        next(v, &mut x);
        let own = RectF::new(x, r.y, HOME, r.h);
        v.click(own, Act::Menu(Menu::Path));
        v.symbol(own, "more", 12.0, k.dim);
        x = own.right();
    }
    let last = all.pop();
    for (place, name, wide) in all.into_iter().skip(gone) {
        next(v, &mut x);
        let own = RectF::new(x, r.y, wide, r.h);
        v.click(own, Act::To(place));
        v.text(own, &name, 13.0, k.text, Align::Center);
        x = own.right();
    }
    if let Some((_, name, _)) = last {
        next(v, &mut x);
        v.text(RectF::new(x + PAD, r.y, r.right() - x - PAD, r.h), &name, 13.0, k.text, Align::Left);
    }
}

/// Lo que se puede hacer.
fn tools(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    let k = v.look;
    let menus = [
        ("add", b.say("Nuevo", "New"), Menu::New, Act::Folder),
        ("swap", b.say("Ordenar", "Sort"), Menu::Sort, Act::Sort(By::Name)),
        ("layout", b.say("Ver", "View"), Menu::View, Act::Sort(By::Name)),
    ];
    let caps =
        [("cut", Act::Cut), ("copy", Act::Copy), ("paste", Act::Paste), ("rename", Act::Rename), ("delete", Act::Bin)];
    // Un símbolo, lo que dice y la flecha de que sale un menú.
    let bare = 8.0 + 16.0 + 4.0 + 10.0 + 6.0;
    let texts = menus.each_ref().map(|m| v.wide(m.1, 13.0) + 6.0);
    let rest = 2.0 * GAP + 3.0 * (bare + 4.0) + 6.0 * (CAP + 4.0) + 2.0 * APART;
    let says = rest + texts.iter().sum::<f32>() <= p.tools.w;
    let (mut x, y) = (GAP, p.tools.y + (TOOLS - CAP) / 2.0);
    let apart = |v: &mut Brush<Act>, x: &mut f32| {
        v.line(RectF::new(*x + (APART - 5.0) / 2.0, y + 6.0, 1.0, CAP - 12.0));
        *x += APART;
    };
    for (n, ((name, text, menu, needs), wide)) in menus.into_iter().zip(texts).enumerate() {
        let r = RectF::new(x, y, bare + if says { wide } else { 0.0 }, CAP);
        let color = if b.can(&needs) {
            v.click(r, Act::Menu(menu));
            k.text
        } else {
            k.dim.faded(0.4)
        };
        v.symbol(RectF::new(x + 8.0, y, 16.0, CAP), name, 13.0, color);
        if says {
            v.text(RectF::new(x + 30.0, y, wide, CAP), text, 13.0, color, Align::Left);
        }
        v.symbol(RectF::new(r.right() - 16.0, y, 10.0, CAP), "down", 7.0, color);
        x = r.right() + 4.0;
        if n == 0 {
            apart(v, &mut x);
            for (name, act) in caps.iter() {
                cap(v, b, RectF::new(x, y, CAP, CAP), name, act.clone());
                x += CAP + 4.0;
            }
            apart(v, &mut x);
        }
    }
    v.cap(RectF::new(x, y, CAP, CAP), Face::Symbol("more"), Act::Menu(Menu::More), false);
    v.line(RectF::new(0.0, p.tools.bottom() - 1.0, p.tools.w, 1.0));
}

fn status(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    let (k, r) = (v.look, p.status);
    v.line(RectF { h: 1.0, ..r });
    let is_folder = b.tab().place != Place::Home;
    let mut right = r.right() - GAP;
    if is_folder {
        let is_rows = b.tab().form.view == View::Rows;
        for (name, view, on) in [("layout", View::Icons(96), !is_rows), ("details", View::Rows, is_rows)] {
            right -= 28.0;
            let own = RectF::new(right, r.y + 3.0, 28.0, r.h - 5.0);
            if on {
                v.s.rect(own, ROUND, k.text.faded(0.1));
            }
            v.click(own, Act::View(view));
            v.symbol(own, name, 11.0, if on { k.ink() } else { k.dim });
            right -= 2.0;
        }
    }
    v.text(RectF::new(12.0, r.y + 1.0, right - 12.0 - GAP, r.h - 1.0), &counts(b), 12.0, k.dim, Align::Left);
}

/// Una caja por encima de lo demás.
fn above(v: &mut Brush<Act>, r: RectF) {
    let k = v.look;
    v.s.rect(r, ROUND, k.background);
    v.s.rect(r, ROUND, k.card);
    v.s.edge(r, ROUND, 1.0, [k.text.faded(0.16); 4]);
}

/// Lo que se avisa, encima de la lista. Al pulsarlo se quita.
fn note(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    let Some(n) = &b.note else { return };
    let (k, all) = (v.look, (p.list.w - 2.0 * GAP).min(NOTE));
    let own = n.act.as_ref().map_or(0.0, |(text, _)| v.wide(text, 13.0) + 24.0 + GAP);
    let lines = rows(&n.text, all - 2.0 * 14.0 - own, &k.font(13.0, 400), v.measure, 3);
    let high = 20.0 * lines.len() as f32 + 16.0;
    let r = RectF::new(p.list.x + (p.list.w - all) / 2.0, p.list.bottom() - high - 12.0, all, high);
    above(v, r);
    v.area(r, Act::Hush);
    for (i, t) in (0..).zip(&lines) {
        let line = RectF::new(r.x + 14.0, r.y + 8.0 + 20.0 * i as f32, r.w - 28.0 - own, 20.0);
        v.text(line, t, 13.0, k.text, Align::Left);
    }
    if let Some((text, act)) = &n.act {
        let own = RectF::new(r.right() - own - 4.0, r.y + (r.h - 28.0) / 2.0, own - GAP + 4.0, 28.0);
        v.cap(own, Face::Text(text), act.clone(), false);
    }
}

/// Las carpetas que podrían ser la que se está escribiendo.
fn hints(v: &mut Brush<Act>, b: &Browse, p: &Parts) {
    let Some(g) = b.going.as_ref().filter(|g| !g.hints.is_empty()) else { return };
    let k = v.look;
    let many = g.hints.len().min(HINTS);
    let r = RectF::new(p.path.x, p.path.bottom() + 4.0, p.path.w, many as f32 * CAP + 8.0);
    above(v, r);
    v.area(r, Act::Hush);
    for (i, path) in g.hints.iter().take(many).enumerate() {
        let own = RectF::new(r.x + 4.0, r.y + 4.0 + CAP * i as f32, r.w - 8.0, CAP);
        if g.mark == Some(i) {
            v.s.rect(own, ROUND, k.accent.faded(0.28));
        }
        v.click(own, Act::Hint(i));
        v.symbol(RectF::new(own.x + 6.0, own.y, 16.0, own.h), "folder", 13.0, k.dim);
        v.text(RectF::new(own.x + 28.0, own.y, own.w - 34.0, own.h), route::name(path), 13.0, k.text, Align::Left);
    }
}
