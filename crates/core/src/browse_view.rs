//! Cómo se ve el explorador de archivos y qué se puede pulsar en él, en puntos. Lo que hace cada cosa está
//! en [`crate::browse`].

use crate::album::What;
use crate::browse::{Browse, Drive, Focus, HINTS, Kit, Picture, Piece, Spot};
use crate::browse_facts;
use crate::browse_menu::{Act, Field, Menu, by_name};
use crate::browse_name::{Fate, Naming};
use crate::browse_peek_view;
use crate::browse_prefs::{COLUMNS, FACTS, Known};
use crate::brush::{self, Brush, Face, ROUND};
use crate::dates::Date;
use crate::disk_view::amount;
use crate::folder::{AWAY, By};
use crate::notes_view::grouped;
use crate::pad::Ink;
use crate::panels::Look;
use crate::roll::Roll;
use crate::route;
use crate::tab::{Place, Stage, Trouble, View};
use crate::ui::{Align, Color, Font, Op, RectF, Scene, Scroll, rows};

/// Lo que mide la ventana, como mínimo y la primera vez.
pub const MIN: (f32, f32) = (420.0, 300.0);
pub const SIZE: (f32, f32) = (1000.0, 640.0);

/// Las filas de arriba: las pestañas, a dónde se va y lo que se puede hacer. Y lo que miden sus botones.
pub(crate) const HEAD: f32 = 40.0;
const WAY: f32 = 40.0;
const TOOLS: f32 = 40.0;
pub(crate) const CAP: f32 = 30.0;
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
/// Lo más ancho que es el nombre de lo que se lleva con el ratón.
const NAMED: f32 = 220.0;
const STATUS: f32 = 28.0;
pub(crate) const BAR: f32 = 12.0;
pub(crate) const GAP: f32 = 8.0;
/// El icono de una fila y el de una tarjeta del inicio, y dónde empieza el nombre en cada una.
const SMALL: f32 = 16.0;
const LARGE: f32 = 40.0;
const AFTER_SMALL: f32 = 34.0;
const AFTER_LARGE: f32 = 64.0;
/// Un renglón del nombre de un icono, y lo mínimo que mide el campo en el que se cambia.
const LINE: f32 = 17.0;
const EDIT: f32 = 160.0;
/// Lo mínimo que tiene que quedar detrás de un nombre para que se lea en qué carpeta está.
const WHERE: f32 = 40.0;
/// Un aviso, y lo que se dice en medio de la lista.
const NOTE: f32 = 460.0;
const SAYS: f32 = 380.0;

/// La letra de los campos, para [`Kit::field`].
pub fn field_font(look: &Look) -> Font {
    look.font(13.0, 400)
}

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
    /// El botón del panel de detalles.
    pub info: RectF,
    /// El panel de al lado y el de detalles, y las barras para bajar por ellos.
    pub side: RectF,
    pub side_down: RectF,
    pub facts: RectF,
    pub facts_down: RectF,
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
    let room = w - p.side.w - LEAST;
    if room >= FACTS.0 && (p.side.w > 0.0 || !b.prefs.side) {
        p.info = RectF::new(w - GAP - CAP, p.tools.y + (TOOLS - CAP) / 2.0, CAP, CAP);
        if b.prefs.facts {
            let wide = kit.snap(b.prefs.facts_wide.min(room));
            p.facts = RectF::new(w - wide, top, wide, high);
            p.facts_down = RectF::new(w - BAR, top, BAR, high);
        }
    }
    let end = w - p.facts.w;
    let has_heads = t.form.view == View::Rows && *t.source() != Place::Home && t.trouble.is_none();
    let heads = if has_heads { HEADS.min(high) } else { 0.0 };
    let y = kit.snap(top + heads);
    p.list = RectF::new(p.side.w + GAP, y, end - p.side.w - GAP - BAR, p.status.y - y);
    p.heads = RectF { y: top, h: heads, ..p.list };
    p.down = RectF::new(end - BAR, p.list.y, BAR, p.list.h);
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
    let (y, h) = brush::mark(all.h, (roll.at(kit.now, kit.scale) / most, all.h / (all.h + most)));
    RectF { y: all.y + y, h, ..*all }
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

/// Dónde se cambia un nombre, contando desde el principio de la lista.
pub(crate) fn name_spot(b: &Browse, p: &Parts) -> Option<RectF> {
    let c = cell(b, b.find(b.naming.as_ref()?.name())?, columns(b, p)[0].1.w);
    if b.tab().form.view == View::Rows {
        return Some(c.name);
    }
    let wide = c.name.w.max(EDIT).min(p.list.w - 2.0 * GAP);
    let x = (c.whole.x + (c.whole.w - wide) / 2.0).min(p.list.w - GAP - wide).max(GAP);
    Some(RectF::new(x, c.name.y - 2.0, wide, LINE + 6.0))
}

/// El renglón en el que se cambia un nombre, si se ve.
pub(crate) fn name_line(b: &Browse, p: &Parts, kit: &Kit) -> Option<RectF> {
    let (r, by) = (name_spot(b, p)?, b.tab().roll.at(kit.now, kit.scale));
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

/// Dónde está el cursor de escribir, si se ve.
pub fn caret(b: &mut Browse, kit: &Kit) -> Option<RectF> {
    let Focus::Field(field) = b.focus else { return None };
    let p = b.fit(kit);
    let r = line(b, field, &p, kit);
    let c = b.pad_mut(field)?.caret(kit.field)?;
    (r.w > 0.0).then(|| RectF::new(r.x + c.x, r.y + c.y, c.w, c.h))
}

/// Dónde está lo que atiende al teclado, para que su menú salga al lado. Si no se ve, la esquina de la lista.
pub fn focused(b: &mut Browse, kit: &Kit) -> RectF {
    let p = b.fit(kit);
    let t = b.tab();
    let within = |r: RectF, all: &RectF, roll: &Roll| {
        RectF { x: all.x + r.x, y: all.y + r.y - roll.at(kit.now, kit.scale), ..r }.common(all)
    };
    let own = match b.focus {
        Focus::Field(_) => caret(b, kit),
        Focus::Side(at) => spots(&b.spots(), p.side.w).get(at).and_then(|r| within(*r, &p.side, &b.side_roll)),
        Focus::List => {
            let last = t.pick.focus().filter(|i| t.pick.has(*i));
            last.or_else(|| t.pick.all().next()).and_then(|i| within(name_place(b, i, &p, kit), &p.list, &t.roll))
        }
    };
    own.unwrap_or(RectF::new(p.list.x, p.list.y, 0.0, 0.0))
}

// -------------------------------------------------------------------------- lo que se dice

/// Cuándo fue. Lo de hoy y lo de ayer, con palabras.
pub(crate) fn when(at: i64, b: &Browse, kit: &Kit) -> String {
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
        let what = &t.filter;
        match t.stage(kit.now) {
            Stage::Begun => None,
            Stage::Going => Some((say(format!("Buscando «{what}»…"), format!("Searching for “{what}”…")), None)),
            Stage::Done | Stage::Full => Some((
                say(format!("Nada se llama «{what}»."), format!("Nothing is called “{what}”.")),
                Some((b.say("Ver todo", "Show everything"), Act::Unseek)),
            )),
        }
    } else {
        Some((b.say("Esta carpeta está vacía.", "This folder is empty.").into(), None))
    }
}

/// Al cambiar varios nombres a la vez, cuántos cambian y, si el que se escribe no va a quedar así, cómo queda.
fn changes(b: &Browse, names: &Naming) -> String {
    let number = |n: usize| grouped(n, b.here.group);
    let (all, new) = (number(names.many()), number(names.changed));
    let says = match (names.changed, b.here.spanish) {
        (0, true) if names.is_same() => format!("{all} nombres a la vez  ·  # pone un número"),
        (0, false) if names.is_same() => format!("{all} names at once  ·  # adds a number"),
        (0, _) => b.say("No cambia ningún nombre", "No name will change").into(),
        (n, true) if n == names.many() => format!("Cambian {all} nombres"),
        (n, false) if n == names.many() => format!("{all} names will change"),
        (1, true) => format!("Cambia 1 de {all} nombres"),
        (_, true) => format!("Cambian {new} de {all} nombres"),
        (_, false) => format!("{new} of {all} names will change"),
    };
    match (names.other(), b.here.spanish) {
        (None, _) => says,
        (Some(own), true) => format!("{says}  ·  Este queda «{own}»"),
        (Some(own), false) => format!("{says}  ·  This one becomes “{own}”"),
    }
}

/// Cuántos hay, cuántos están elegidos y lo que ocupan, y cómo va lo que se busca.
fn counts(b: &Browse, now: f64) -> String {
    let t = b.tab();
    if t.is_blank(now) || t.trouble.is_some() {
        return String::new();
    }
    if let Some(names) = b.naming.as_ref().filter(|n| n.many() > 1) {
        return changes(b, names);
    }
    let is_home = *t.source() == Place::Home;
    let number = |n: usize| grouped(n, b.here.group);
    let mut all = vec![];
    if !is_home {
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
        if !is_home && !picked.clone().any(|n| t.list.is_folder(n)) {
            all.push(amount(picked.map(|n| t.list.at(n).size).sum(), b.here.spanish));
        }
    }
    all.extend(match t.stage(now) {
        Stage::Begun | Stage::Done => None,
        Stage::Going => Some(b.say("Buscando en las carpetas de dentro…", "Searching in subfolders…").into()),
        Stage::Full => Some(b.say("Hay más en las carpetas de dentro", "There is more in subfolders").into()),
    });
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
    browse_facts::draw(&mut v, b, &p, kit);
    head(&mut v, b, &p, kit);
    way(&mut v, b, &p, kit);
    tools(&mut v, b, &p, kit.now);
    status(&mut v, b, &p, kit.now);
    browse_peek_view::draw(&mut v, b, kit);
    note(&mut v, b, &p);
    hints(&mut v, b, &p);
    (v.s, v.acts)
}

/// Lo que hay escrito en un campo.
fn write(v: &mut Brush<Act>, b: &mut Browse, field: Field, p: &Parts, kit: &Kit) {
    let (k, r) = (kit.look, line(b, field, p, kit));
    let is_on = b.focus == Focus::Field(field);
    let font = field_font(k);
    let caret = (is_on && b.is_lit(kit.now)).then_some(k.text);
    // Lo elegido solo se enseña en el campo en el que se escribe.
    let picked = if is_on { k.accent.faded(0.38) } else { Color::default() };
    let ink = Ink { font: &font, text: k.text, picked, caret, found: None, wrong: None };
    if let Some(pad) = b.pad_mut(field) {
        pad.draw(&mut v.s, (r.x, r.y), &ink, kit.field);
    }
}

pub(crate) fn bar(v: &mut Brush<Act>, all: RectF, mark: RectF, act: Act) {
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
        // El que se escribe, si se ve entero el hueco en el que se escribe.
        let own = b.naming.as_ref().filter(|_| name_line(b, p, kit).is_some()).map(Naming::name);
        for i in t.spread.between(by, p.list.h) {
            let (c, is_named) = (cell(b, i, columns[0].1.w), own == Some(t.name(i)));
            let c = Cell { whole: place(c.whole), icon: place(c.icon), name: place(c.name) };
            item(v, b, i, &c, &columns, is_named, kit);
        }
        if let Some(r) = b.swept(p, kit).map(place) {
            v.s.rect(r, 2.0, k.accent.faded(0.16));
            v.s.edge(r, 2.0, 1.0, [k.accent.faded(0.7); 4]);
        }
    }
    v.s.end_list(k.dim);
    if b.is_aimed_here() {
        v.s.edge(p.list.inset(1.0), ROUND, 1.0, [k.accent.faded(0.7); 4]);
    }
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

/// Si es donde caería lo que lleva el ratón, se ve.
fn aim(v: &mut Brush<Act>, b: &Browse, a: &Act, r: RectF) {
    if b.is_aimed(a, &r) {
        let accent = v.look.accent;
        v.s.rect(r, ROUND, accent.faded(0.28));
        v.s.edge(r, ROUND, 1.0, [accent.faded(0.7); 4]);
    }
}

/// De qué es la imagen de uno.
fn what(b: &Browse, i: usize) -> What {
    let t = b.tab();
    if !t.list.is_folder(t.shown.all[i]) {
        return What::Kind;
    }
    let path = t.source().path().map_or_else(|| t.name(i).into(), |folder| route::join(folder, t.name(i)));
    folder(b, &path)
}

/// Y la de una carpeta.
pub(crate) fn folder(b: &Browse, path: &str) -> What {
    let disk = || b.drive(path).map(|d| What::Disk(d.disk));
    b.known(path).map(What::Known).or_else(disk).unwrap_or(What::Folder)
}

/// De lo que hace falta la imagen para enseñar uno, con ese lado.
pub(crate) fn piece(b: &Browse, i: usize, side: f32) -> Piece<'_> {
    let (t, what) = (b.tab(), what(b, i));
    let n = t.shown.all[i];
    let (item, kind) = (Some(t.list.at(n)), t.list.kind(n));
    Piece { folder: t.source().path(), name: t.name(i), what, item, kind, side }
}

/// El icono de uno, puesto en un hueco.
pub(crate) fn face(v: &mut Brush<Act>, own: &Piece, r: RectF, is_low: bool, faint: f32, kit: &Kit) {
    if let Some(a) = kit.art.of(own) {
        return picture(v, &r, &a, is_low, faint, kit);
    }
    let (name, color) = match own.what {
        What::Kind => ("file", kit.look.dim),
        // Solo las hay en el inicio, con toda su ruta.
        _ if own.folder.is_none() && route::is_root(own.name) => ("disk", kit.look.accent),
        _ => ("folder", kit.look.accent),
    };
    v.symbol(r, name, (r.w * 0.88).round(), color.faded(faint));
}

/// La raya que rodea a las fotos, para que se vea dónde acaban, sean del color que sean.
pub(crate) fn rim(v: &mut Brush<Act>, r: RectF, alpha: f32, kit: &Kit) {
    let line = kit.scale.floor().max(1.0) / kit.scale;
    v.s.edge(r, 0.0, line, [kit.look.text.faded(0.16 * alpha); 4]);
}

/// La imagen de uno, en píxeles enteros para que no se vea borrosa. Las fotos apaisadas van en medio de su hueco o,
/// si el nombre está debajo, abajo del todo.
fn picture(v: &mut Brush<Act>, icon: &RectF, a: &Picture, is_low: bool, alpha: f32, kit: &Kit) {
    let side = (icon.w * kit.scale).round();
    let rect = RectF::new(kit.snap(icon.x), kit.snap(icon.y), side / kit.scale, side / kit.scale);
    if let Some((wide, high)) = a.photo {
        let [w, h] = [wide, high].map(|part| (side * part).round());
        let [x, y] = [w, h].map(|long| ((side - long) / 2.0).floor());
        let down = if is_low { side - h - y } else { 0.0 };
        let at = |x: f32, y: f32, w: f32, h: f32| {
            let [x, y, w, h] = [x, y, w, h].map(|v| v / kit.scale);
            RectF::new(rect.x + x, rect.y + y, w, h)
        };
        v.s.ops.push(Op::Image { rect: at(0.0, down, side, side), image: a.image, alpha });
        rim(v, at(x, down + y, w, h), alpha, kit);
    } else {
        v.s.ops.push(Op::Image { rect, image: a.image, alpha });
    }
    if let Some(image) = a.over {
        v.s.ops.push(Op::Image { rect, image, alpha });
    }
}

/// Uno de la lista. Con `is_named`, encima se está escribiendo su nombre.
fn item(v: &mut Brush<Act>, b: &Browse, i: usize, c: &Cell, columns: &[(By, RectF)], is_named: bool, kit: &Kit) {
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
    aim(v, b, &Act::Item(i), c.whole);
    v.click(c.whole, Act::Item(i));
    if is_lively && t.pick.focus() == Some(i) && !(t.pick.has(i) && t.pick.many() == 1) {
        v.s.edge(c.whole, ROUND, 1.0, [k.text.faded(0.4); 4]);
    }
    // Lo cortado y lo oculto, más apagados.
    let faint = if b.is_cut(i) || t.list.is_hidden(n) { 0.5 } else { 1.0 };
    face(v, &piece(b, i, c.icon.w), c.icon, c.name.y >= c.icon.bottom(), faint, kit);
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
    let label = if is_named { "" } else { b.label(i) };
    // Al cambiar varios a la vez, cuáles cambian y cuáles no pueden.
    let ink = match b.naming.as_ref().and_then(|own| own.fate(t.name(i))) {
        Some(Fate::Stays) => dim,
        Some(Fate::Bad) => k.danger.faded(faint),
        None => text,
    };
    if is_home {
        return card(v, b, i, c, label);
    }
    // De lo que está en las carpetas de dentro, en cuál.
    let folder = t.list.folder(n).filter(|_| !is_named);
    if t.form.view != View::Rows {
        let most = if folder.is_some() { 1 } else { 2 };
        let own = rows(label, name.w, &k.font(12.5, 400), v.measure, most).into_iter().map(|line| (line, ink));
        for (n, (line, color)) in (0..).zip(own.chain(folder.map(|folder| (folder, dim)))) {
            let r = RectF::new(name.x, name.y + LINE * n as f32, name.w, LINE);
            v.text(r, &line, 12.5, color, Align::Center);
        }
        return;
    }
    let mut after = None;
    if let Some(folder) = folder {
        let own = v.wide(label, 13.0) + 12.0;
        if name.w - own >= WHERE {
            after = Some((RectF { x: name.x + own, w: name.w - own, ..name }, folder));
            name.w = own;
        }
    }
    v.text(name, label, 13.0, ink, Align::Left);
    if let Some((r, folder)) = after {
        v.text(r, &folder, 13.0, dim, Align::Left);
    }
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
    let drive = b.drive(path).filter(|d| d.total > 0);
    let below = |y: f32, h: f32| RectF::new(c.name.x, c.name.y + y, c.name.w, h);
    v.text(
        if drive.is_some() { RectF { y: c.name.y - 3.0, ..c.name } } else { c.name },
        label,
        13.0,
        k.text,
        Align::Left,
    );
    let Some(d) = drive else {
        let folder = route::shorten(route::parent(path).unwrap_or(path), |own| v.wide(own, 12.0) <= c.name.w);
        return v.text(below(22.0, 18.0), &folder, 12.0, k.dim, Align::Left);
    };
    used(v, below(20.0, 4.0), d.used as f32 / d.total as f32);
    v.text(below(28.0, 18.0), &free(b, d), 12.0, k.dim, Align::Left);
}

/// Lo que le queda libre a una unidad.
pub(crate) fn free(b: &Browse, d: &Drive) -> String {
    let [free, all] = [d.total.saturating_sub(d.used), d.total].map(|n| amount(n, b.here.spanish));
    if b.here.spanish { format!("{free} libres de {all}") } else { format!("{free} free of {all}") }
}

/// Cuánto hay ocupado de una unidad.
pub(crate) fn used(v: &mut Brush<Act>, r: RectF, part: f32) {
    let k = v.look;
    v.s.rect(r, r.h / 2.0, k.text.faded(0.16));
    let color = if part > 0.9 { k.danger } else { k.accent };
    v.s.rect(RectF { w: (r.w * part).clamp(r.h.min(r.w), r.w), ..r }, r.h / 2.0, color);
}

/// Lo que va junto al puntero mientras se llevan los elegidos: el icono y el nombre de uno de ellos y, si son más,
/// cuántos. Devuelve también lo que mide, en puntos.
pub fn parcel(b: &Browse, many: usize, kit: &Kit) -> (Scene, (f32, f32)) {
    let (k, pick) = (kit.look, &b.tab().pick);
    let mut v = Brush { look: k, measure: kit.measure, s: Scene::default(), acts: vec![] };
    let Some(i) = pick.focus().filter(|i| pick.has(*i)).or_else(|| pick.all().next()) else { return (v.s, (0.0, 0.0)) };
    // Con el que ya se tiene. A la mitad justa se ve bien.
    let own = cell(b, i, 0.0).icon.w;
    let side = if own > 48.0 { (own / 2.0).min(64.0) } else { own };
    let (label, high) = (b.label(i), (side + 12.0).max(32.0));
    let name = RectF::new(GAP + side + GAP, 0.0, v.wide(label, 13.0).min(NAMED), high);
    let count = (many > 1).then(|| grouped(many, b.here.group));
    let badge = count.as_ref().map(|t| {
        let wide = (v.wide(t, 12.0) + 12.0).max(20.0);
        RectF::new(name.right() + GAP, (high - 20.0) / 2.0, wide, 20.0)
    });
    let whole = RectF::new(0.0, 0.0, badge.map_or(name.right(), |r| r.right()) + GAP, high);
    v.s.rect(whole, ROUND, k.solid());
    v.s.edge(whole, ROUND, 1.0, [k.text.faded(0.16); 4]);
    face(&mut v, &piece(b, i, own), RectF::new(GAP, (high - side) / 2.0, side, side), false, 1.0, kit);
    v.text(name, label, 13.0, k.text, Align::Left);
    if let (Some(count), Some(r)) = (count, badge) {
        v.s.rect(r, r.h / 2.0, k.accent.faded(0.28));
        v.text(r, &count, 12.0, k.text, Align::Center);
    }
    (v.s, (whole.w, whole.h))
}

/// Lo que va junto al puntero mientras se lleva una pestaña a otra ventana: ella misma, sin su «x».
pub fn ticket(b: &Browse, kit: &Kit) -> (Scene, (f32, f32)) {
    let k = kit.look;
    let mut v = Brush { look: k, measure: kit.measure, s: Scene::default(), acts: vec![] };
    let is_it = |id: u64| Some(id) == b.leaving;
    let place = b.strip.places(kit.now).into_iter().find(|t| is_it(t.0));
    let (Some(t), Some((_, _, wide))) = (b.tabs().iter().find(|t| is_it(t.id)), place) else {
        return (v.s, (0.0, 0.0));
    };
    let whole = RectF::new(0.0, 0.0, wide, CAP);
    v.s.rect(whole, ROUND, k.solid());
    v.s.edge(whole, ROUND, 1.0, [k.text.faded(0.16); 4]);
    called(&mut v, b, &t.place, whole, k.ink(), k.text);
    (v.s, (wide, CAP))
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
        aim(v, b, &spot.act, r);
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

/// El dibujo y el nombre de una pestaña.
fn called(v: &mut Brush<Act>, b: &Browse, place: &Place, r: RectF, sign: Color, text: Color) {
    v.symbol(RectF::new(r.x + 8.0, r.y, 16.0, r.h), icon(b, place), 13.0, sign);
    v.text(RectF::new(r.x + 31.0, r.y, r.w - TAB, r.h), &b.called(place), 13.0, text, Align::Left);
}

/// Las pestañas.
fn head(v: &mut Brush<Act>, b: &Browse, p: &Parts, kit: &Kit) {
    let (k, now) = (kit.look, kit.now);
    v.s.list(Scroll { clip: p.strip, by: 0.0, long: 0.0 });
    v.area(p.strip, Act::Strip);
    let mut places = b.strip.places(now);
    // La que se lleva se pinta la última, encima de las demás.
    places.sort_by_key(|t| Some(t.0) == b.strip.carried());
    let passer = b.passer().map(|t| t.0);
    for (id, x, w) in places {
        let r = RectF::new(p.strip.x + x, p.strip.y, w, p.strip.h);
        if passer == Some(id) {
            // El sitio que se le hace.
            v.s.rect(r, ROUND, k.accent.faded(0.28));
        }
        let Some(t) = b.tabs().iter().find(|t| t.id == id) else { continue };
        if b.strip.carried() == Some(id) {
            v.s.rect(r, ROUND, k.solid());
        }
        let is_shown = id == b.tab().id;
        if is_shown {
            v.s.rect(r, ROUND, k.text.faded(0.1));
        }
        aim(v, b, &Act::Tab(id), r);
        v.click(r, Act::Tab(id));
        // Mientras se abre o se cierra no cabe nada.
        if r.w <= TAB {
            continue;
        }
        let off = k.dim.faded(0.4);
        let (sign, text, cross) = match b.leaving == Some(id) {
            true => (off, off, off),
            false if is_shown => (k.ink(), k.text, k.dim),
            false => (k.dim, k.dim, k.dim),
        };
        called(v, b, &t.place, r, sign, text);
        let close = RectF::new(r.right() - CROSS - 4.0, r.y + (r.h - CROSS) / 2.0, CROSS, CROSS);
        v.click(close, Act::Close(Some(id)));
        v.symbol(close, "close", 8.0, cross);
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
pub(crate) fn cap(v: &mut Brush<Act>, b: &Browse, now: f64, r: RectF, name: &str, act: Act) {
    if b.seems(&act, now) {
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
        cap(v, b, kit.now, RectF::new(GAP + (CAP + 4.0) * n as f32, p.path.y, CAP, CAP), name, act);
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
        aim(v, b, &Act::To(place.clone()), own);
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
fn tools(v: &mut Brush<Act>, b: &Browse, p: &Parts, now: f64) {
    let k = v.look;
    let menus = [
        ("add", b.say("Nuevo", "New"), Menu::New, Act::Folder),
        ("swap", b.say("Ordenar", "Sort"), Menu::Sort, Act::Sort(By::Name)),
        // En el inicio también hay qué elegir.
        ("layout", b.say("Ver", "View"), Menu::View, Act::Side),
    ];
    let caps =
        [("cut", Act::Cut), ("copy", Act::Copy), ("paste", Act::Paste), ("rename", Act::Rename), ("delete", Act::Bin)];
    // Un símbolo, lo que dice y la flecha de que sale un menú.
    let bare = 8.0 + 16.0 + 6.0 + 10.0 + 6.0;
    let texts = menus.each_ref().map(|m| v.wide(m.1, 13.0) + 4.0);
    let rest = 2.0 * GAP + 3.0 * (bare + 4.0) + 6.0 * (CAP + 4.0) + 2.0 * APART;
    let end = if p.info.w > 0.0 { p.info.x } else { p.tools.w };
    let says = rest + texts.iter().sum::<f32>() <= end;
    let (mut x, y) = (GAP, p.tools.y + (TOOLS - CAP) / 2.0);
    let apart = |v: &mut Brush<Act>, x: &mut f32| {
        v.line(RectF::new(*x + (APART - 5.0) / 2.0, y + 6.0, 1.0, CAP - 12.0));
        *x += APART;
    };
    for (n, ((name, text, menu, needs), wide)) in menus.into_iter().zip(texts).enumerate() {
        let r = RectF::new(x, y, bare + if says { wide } else { 0.0 }, CAP);
        let color = if b.seems(&needs, now) {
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
                cap(v, b, now, RectF::new(x, y, CAP, CAP), name, act.clone());
                x += CAP + 4.0;
            }
            apart(v, &mut x);
        }
    }
    v.cap(RectF::new(x, y, CAP, CAP), Face::Symbol("more"), Act::Menu(Menu::More), false);
    if p.info.w > 0.0 {
        v.cap(p.info, Face::Symbol("info"), Act::Facts, b.prefs.facts);
    }
    v.line(RectF::new(0.0, p.tools.bottom() - 1.0, p.tools.w, 1.0));
}

fn status(v: &mut Brush<Act>, b: &Browse, p: &Parts, now: f64) {
    let (k, r) = (v.look, p.status);
    v.line(RectF { h: 1.0, ..r });
    let is_folder = *b.tab().source() != Place::Home;
    let mut right = r.right() - GAP;
    if is_folder {
        let is_rows = b.tab().form.view == View::Rows;
        for (name, view, on) in [("layout", View::Icons(96), !is_rows), ("details", View::Rows, is_rows)] {
            right -= 28.0;
            let own = RectF::new(right, r.y + 3.0, 28.0, r.h - 5.0);
            let act = Act::View(view);
            let color = if !b.seems(&act, now) {
                k.dim.faded(0.4)
            } else {
                if on {
                    v.s.rect(own, ROUND, k.text.faded(0.1));
                }
                v.click(own, act);
                if on { k.ink() } else { k.dim }
            };
            v.symbol(own, name, 11.0, color);
            right -= 2.0;
        }
    }
    v.text(RectF::new(12.0, r.y + 1.0, right - 12.0 - GAP, r.h - 1.0), &counts(b, now), 12.0, k.dim, Align::Left);
}

/// Una caja por encima de lo demás.
pub(crate) fn above(v: &mut Brush<Act>, r: RectF) {
    let k = v.look;
    v.s.rect(r, ROUND, k.solid());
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::album::Disk;
    use crate::browse::tests::{Desk, Thing, all, at};
    use crate::browse::{Art, Ask};
    use crate::browse_prefs::Prefs;
    use crate::command::Command;
    use crate::deeds::Deeds;
    use crate::folder::HIDDEN;
    use crate::panels::tests::paints;
    use crate::panels::{SYMBOLS, symbol};
    use crate::slide::tests::Sheet;
    use crate::ui::{Flow, Hit};

    pub const ROOMS: [(f32, f32); 6] = [MIN, (519.0, 400.0), (520.0, 900.0), (760.0, 330.0), SIZE, (1920.0, 1040.0)];
    const DAY: i64 = 864_000_000_000;
    pub const TREE: &str = r"C:\Users\yo\Documents\Trabajo";

    /// Una carpeta con un poco de todo. De cada cosa: cómo se llama, lo que mide, hace cuántos días que se
    /// cambió y sus marcas.
    pub fn full() -> Desk {
        let mut d = Desk::new(TREE, "");
        // Con un color distinto en cada cosa.
        d.look = Box::leak(Box::new(Look { danger: Color { r: 250, g: 0, b: 0, a: 255 }, ..paints() }));
        let today = d.kit().clock.today.number();
        for (name, size, ago, bits) in [
            ("Facturas/", 0, 1, 0),
            ("Proyecto/", 0, 40, 0),
            ("acta.docx", 48_213, 0, 0),
            ("apuntes 2.pdf", 3_812_441, 1, AWAY),
            ("apuntes 10.pdf", 5_812_441, 9, 0),
            ("oculto.txt", 81, 300, HIDDEN),
            ("un nombre larguísimo que no cabe en la columna del nombre de ninguna manera.mp3", 812, 0, 0),
        ] {
            let (own, is_folder) = name.strip_suffix('/').map_or((name, false), |n| (n, true));
            let changed = (today - ago) * DAY + DAY / 3;
            d.put(&format!(r"{TREE}\{own}"), Thing { is_folder, size, changed, bits, odd: false });
        }
        d.arrive();
        d
    }

    fn whole(d: &Desk) -> Parts {
        parts(&d.b, &d.kit())
    }

    /// Un texto que se ve, por dónde y de qué color. Lo que corta una lista, ya cortado.
    #[derive(Clone, Debug)]
    pub struct Word {
        pub text: String,
        pub at: RectF,
        pub color: Color,
        pub align: Align,
    }

    /// Por dónde se ve algo. Lo de una lista está contado desde su principio.
    fn seen(within: &Option<Scroll>, r: &RectF) -> Option<RectF> {
        within.map_or(Some(*r), |l| RectF { y: r.y - l.by, ..*r }.common(&l.clip))
    }

    /// Lo que se lee, y los símbolos por su nombre.
    pub fn read(s: &Scene) -> (Vec<Word>, Vec<Word>) {
        const SIGNS: [&str; 39] = [
            "add", "above", "back", "close", "cloud", "copy", "cut", "delete", "desktop", "details", "disk", "down",
            "download", "file", "folder", "forward", "home", "layout", "left", "more", "music", "network", "paste",
            "photo", "refresh", "rename", "right", "search", "swap", "up", "video", "window", "check", "terminal",
            "pin", "unpin", "undo", "redo", "info",
        ];
        let (mut words, mut signs, mut within) = (vec![], vec![], None::<Scroll>);
        for o in &s.ops {
            match o {
                Op::Scroll(l) => within = *l,
                Op::Text { rect, text, font, color, flow } if !text.is_empty() => {
                    let Some(at) = seen(&within, rect) else { continue };
                    // Lo que se escribe en un campo va en renglones.
                    let align = if let Flow::Line(align) = *flow { align } else { Align::Left };
                    if font.family == SYMBOLS {
                        let name = SIGNS.iter().find(|n| symbol(n).map(String::from).as_ref() == Some(text));
                        let text = name.unwrap_or_else(|| panic!("{rect:?}")).to_string();
                        signs.push(Word { text, at, color: *color, align });
                    } else {
                        words.push(Word { text: text.clone(), at, color: *color, align });
                    }
                }
                _ => {}
            }
        }
        (words, signs)
    }

    fn words(d: &mut Desk) -> Vec<Word> {
        read(&d.draw().0).0
    }

    /// Los símbolos que hay en un sitio.
    fn signs(d: &mut Desk, r: RectF) -> Vec<String> {
        let all = read(&d.draw().0).1;
        all.into_iter().filter(|w| r.contains(w.at.x + w.at.w / 2.0, w.at.y + w.at.h / 2.0)).map(|w| w.text).collect()
    }

    fn word(d: &mut Desk, text: &str) -> Word {
        let all = words(d);
        let own = all.iter().find(|w| w.text == text);
        own.unwrap_or_else(|| panic!("no se lee «{text}» en {:?}", texts(&all))).clone()
    }

    pub fn texts(all: &[Word]) -> Vec<&str> {
        all.iter().map(|w| w.text.as_str()).collect()
    }

    /// Lo que se lee en un sitio, un renglón por altura.
    pub fn lines(d: &mut Desk, r: RectF) -> Vec<String> {
        let mut out: Vec<(f32, String)> = vec![];
        for w in words(d).into_iter().filter(|w| r.contains(w.at.x + 1.0, w.at.y + w.at.h / 2.0)) {
            let y = w.at.y + w.at.h / 2.0;
            match out.iter_mut().find(|l| (l.0 - y).abs() < 1.0) {
                Some(l) => l.1 += &format!(" | {}", w.text),
                None => out.push((y, w.text)),
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|l| l.1).collect()
    }

    fn list_says(d: &mut Desk) -> Vec<String> {
        let p = whole(d);
        lines(d, p.list)
    }

    /// Los recuadros de un color, por donde se ven.
    pub fn boxes(d: &mut Desk, c: Color) -> Vec<RectF> {
        let (s, mut within, mut out) = (d.draw().0, None::<Scroll>, vec![]);
        for o in &s.ops {
            match o {
                Op::Scroll(l) => within = *l,
                Op::Rect { rect, color, .. } if *color == c => out.extend(seen(&within, rect)),
                _ => {}
            }
        }
        out
    }

    /// Las imágenes que se ven, aunque sea en parte, y por dónde.
    pub fn pictures(d: &mut Desk) -> Vec<(RectF, u64)> {
        let (s, mut within, mut out) = (d.draw().0, None::<Scroll>, vec![]);
        for o in &s.ops {
            match o {
                Op::Scroll(l) => within = *l,
                Op::Image { rect, image, .. } => out.extend(seen(&within, rect).map(|at| (at, *image))),
                _ => {}
            }
        }
        out
    }

    fn edges(d: &mut Desk, c: Color) -> Vec<RectF> {
        let edge = |o: &Op| match o {
            Op::Edge { rect, light, .. } if light[0] == c => Some(*rect),
            _ => None,
        };
        d.draw().0.ops.iter().filter_map(edge).collect()
    }

    /// Si lo que hay ahí no deja ver lo de debajo.
    fn is_solid(d: &mut Desk, r: RectF) -> bool {
        boxes(d, paints().background).contains(&r)
    }

    /// Si ahí hay una caja que no deja ver lo de debajo, con su borde.
    pub fn is_above(d: &mut Desk, r: RectF) -> bool {
        let k = d.look;
        is_solid(d, r) && boxes(d, k.card).contains(&r) && edges(d, k.text.faded(0.16)) == [r]
    }

    /// Sobre vidrio, donde el fondo apenas tapa.
    pub fn over_glass(d: &mut Desk) {
        d.look = Box::leak(Box::new(d.look.over_glass(0.2)));
    }

    /// Lo que se puede pulsar en un sitio, sin lo que esté debajo de otra cosa.
    pub fn acts(d: &mut Desk, r: RectF) -> Vec<Act> {
        let (s, acts) = d.draw();
        let own = |(i, h): (usize, &Hit)| {
            let at = h.seen()?;
            let (x, y) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
            let Command::Pick(n) = h.command else { return None };
            (r.contains(x, y) && s.at(x, y) == Some(i)).then(|| acts[n].clone())
        };
        s.hits.iter().enumerate().filter_map(own).collect()
    }

    // ---------------------------------------------------------------- que quepa

    /// Con todo lo que puede haber a la vista, en todos los tamaños: nada se sale y ningún texto tapa a otro.
    #[test]
    fn todo_cabe() {
        type Ready = fn(&mut Desk);
        let all: [(&str, Ready); 22] = [
            ("filas", |_| {}),
            ("todas las columnas", |d| d.act(Act::Column(By::Made))),
            ("grupos", |d| d.act(Act::Group(Some(By::Changed)))),
            ("iconos pequeños", |d| d.act(Act::View(View::Icons(48)))),
            ("iconos enormes", |d| d.act(Act::View(View::Icons(256)))),
            ("sin panel", |d| d.act(Act::Side)),
            ("panel ancho", |d| d.b.prefs.side_to(480.0)),
            ("los detalles", |d| d.b.prefs.facts = true),
            ("los dos paneles, anchos", |d| {
                d.b.prefs.facts = true;
                d.b.prefs.side_to(480.0);
                d.b.prefs.facts_to(480.0);
            }),
            ("un nombre", |d| d.keys("end f2")),
            ("el nombre de un icono", |d| {
                d.act(Act::View(View::Icons(48)));
                d.keys("end f2");
            }),
            ("la dirección", |d| {
                d.key("ctrl+l");
                d.write(r"C:\Users\yo\D");
            }),
            ("buscar", |d| {
                d.key("ctrl+f");
                d.write("nada que se llame así de largo");
            }),
            ("un aviso", |d| {
                let text = "Un aviso con mucho que contar, que no cabe en un renglón ni en dos de los que hay".into();
                d.b.tell(text, Some(("Deshacer", Act::Undo)), d.now);
            }),
            ("muchas pestañas", |d| {
                (0..12).for_each(|_| d.act(Act::New));
                d.wait(1.0);
            }),
            ("el inicio", |d| {
                d.recent = (0..9).map(|i| format!(r"{TREE}\un nombre larguísimo, el {i}.txt")).collect();
                d.go("");
            }),
            ("no está", |d| d.go(r"C:\una\que no está")),
            ("no se puede abrir", |d| {
                d.broken.insert(TREE.into(), Trouble::Other("Lo que dice Windows, que puede ser largo.".into()));
                d.act(Act::Again);
            }),
            ("abriendo", |d| {
                d.slow = true;
                d.go(r"C:\Users\yo");
                d.wait(0.5);
            }),
            ("lo de dentro", deep),
            ("lo de dentro, con iconos", |d| {
                d.act(Act::View(View::Icons(48)));
                deep(d);
                d.key("ctrl+a");
            }),
            ("buscando", |d| {
                d.slow = true;
                d.key("ctrl+f");
                d.write("algo que no está en ninguna de ellas");
                d.wait(0.5);
            }),
        ];
        for room in ROOMS {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for (name, ready) in &all {
                    let mut d = full();
                    (d.room, d.scale) = (room, scale);
                    d.step();
                    ready(&mut d);
                    // Sale si la prueba falla.
                    eprintln!("{name}, {room:?}, {scale}");
                    let (s, _) = d.draw();
                    // Lo que va por encima sí tapa.
                    let is_over = ["un nombre", "el nombre de un icono", "la dirección", "un aviso"].contains(name);
                    let (all, signs) = read(&s);
                    for (i, a) in all.iter().enumerate().filter(|_| !is_over) {
                        assert!(
                            all[i + 1..].iter().all(|b| !a.at.inset(0.5).meets(&b.at.inset(0.5))),
                            "{a:?}: {all:?}"
                        );
                        assert!(signs.iter().all(|b| !a.at.inset(0.5).meets(&b.at.inset(0.5))), "{a:?}: {signs:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn cada_parte_en_su_sitio() {
        let is_in = |a: &RectF, b: &RectF| {
            a.x >= b.x && a.y >= b.y && a.right() <= b.right() && a.bottom() <= b.bottom() && a.w > 50.0
        };
        for room in ROOMS {
            for (scale, wide) in [(1.0, 140.0), (1.25, 200.0), (1.5, 333.0), (2.0, 480.0)] {
                let mut d = full();
                (d.room, d.scale) = (room, scale);
                d.b.prefs.side_to(wide);
                let p = whole(&d);
                let all = [p.strip, p.path, p.find, p.tools, p.side, p.heads, p.list, p.down, p.status];
                for (i, a) in all.iter().enumerate() {
                    assert!(all[i + 1..].iter().all(|b| !a.meets(b)), "{i} en {room:?}: {p:?}");
                }
                assert!(is_in(&p.address, &p.path) && is_in(&p.seek, &p.find), "{room:?}: {p:?}");
                assert_eq!(p.side.w > 0.0, room.0 >= WITH_SIDE, "{room:?}");
                assert!(p.list.w >= LEAST - GAP - BAR && p.list.h > 60.0, "{room:?}: {p:?}");
                assert!((p.side.w - wide.min(room.0 - LEAST)).abs() < 1.0 || p.side.w == 0.0, "{room:?}: {p:?}");
                assert_eq!((p.status.bottom(), p.down.right(), p.find.right()), (room.1, room.0, room.0 - GAP));
            }
        }
        // El inicio y los iconos no tienen columnas: la lista empieza más arriba.
        let mut d = full();
        assert_eq!((whole(&d).heads.h, whole(&d).list.y), (HEADS, 150.0));
        d.act(Act::View(View::Icons(96)));
        assert_eq!((whole(&d).heads.h, whole(&d).list.y), (0.0, 120.0));
        d.go("");
        assert_eq!(whole(&d).heads.h, 0.0);
        // Ni la que no se puede ver.
        d.go(r"C:\no está");
        assert_eq!(whole(&d).heads.h, 0.0);
    }

    /// Sale si a la lista le queda sitio, y antes va el de al lado.
    #[test]
    fn donde_va_el_panel_de_detalles() {
        for room in ROOMS.into_iter().chain([(499.0, 640.0), (500.0, 640.0), (699.0, 640.0), (700.0, 640.0)]) {
            for (scale, wide, side) in
                [(1.0, 200.0, true), (1.25, 260.0, false), (1.5, 333.0, true), (2.0, 480.0, false)]
            {
                let mut d = full();
                (d.room, d.scale, d.b.prefs.side) = (room, scale, side);
                let bare = whole(&d);
                assert_eq!((bare.facts.w, bare.facts_down.w, bare.down.right()), (0.0, 0.0, room.0));
                d.b.prefs.facts = true;
                d.b.prefs.facts_to(wide);
                let (p, fits) = (whole(&d), room.0 >= if side { 700.0 } else { 500.0 });
                // El botón está si cabe, se vea o no.
                assert_eq!((p.info, p.info.w > 0.0), (bare.info, fits), "{room:?}");
                if !fits {
                    assert_eq!(format!("{p:?}"), format!("{bare:?}"));
                    continue;
                }
                let all = [p.strip, p.path, p.find, p.tools, p.side, p.heads, p.list, p.down, p.facts, p.status];
                for (i, a) in all.iter().enumerate() {
                    assert!(all[i + 1..].iter().all(|b| !a.inset(0.01).meets(b)), "{i} en {room:?}: {p:?}");
                }
                assert_eq!((p.facts.y, p.facts.bottom()), (p.tools.bottom(), p.status.y), "{room:?}");
                for (at, then) in [(p.facts.right(), room.0), (p.down.right(), p.facts.x)] {
                    assert!((at - then).abs() < 0.01, "{room:?}: {p:?}");
                }
                assert_eq!(p.facts_down, RectF::new(room.0 - BAR, p.facts.y, BAR, p.facts.h));
                assert!((p.facts.w - wide.min(room.0 - p.side.w - LEAST)).abs() < 1.0, "{room:?}: {p:?}");
                assert!(p.list.w > LEAST - GAP - BAR - 1.0, "{room:?}: {p:?}");
            }
        }
    }

    #[test]
    fn el_boton_de_los_detalles() {
        let mut d = full();
        let is_lit = |d: &mut Desk| {
            let r = d.find(&Act::Facts).unwrap();
            assert_eq!((r.right(), signs(d, r)), (d.room.0 - GAP, vec!["info".into()]));
            let color = d.look.accent.faded(0.28);
            boxes(d, color).contains(&r)
        };
        assert!(!is_lit(&mut d));
        d.click(Act::Facts);
        assert_eq!((is_lit(&mut d), whole(&d).facts.w, d.asks()), (true, 260.0, vec![Ask::Prefs]));
        // Donde no cabe el panel, tampoco.
        d.room.0 = 699.0;
        assert_eq!(d.find(&Act::Facts), None);
        d.room.0 = 700.0;
        d.click(Act::Facts);
        assert_eq!((is_lit(&mut d), whole(&d).facts.w, d.asks()), (false, 0.0, vec![Ask::Prefs]));
        // En el inicio, igual.
        d.go("");
        d.click(Act::Facts);
        assert_eq!((is_lit(&mut d), whole(&d).facts.w, d.note()), (true, 200.0, ""));
    }

    /// Con las teclas se puede poner en una ventana en la que no cabe, y se dice.
    #[test]
    fn los_detalles_que_no_caben() {
        let mut d = full();
        d.room.0 = 600.0;
        for (key, note) in [("alt+p", true), ("alt+shift+p", false)] {
            d.key(key);
            assert_eq!((d.b.prefs.facts, d.asks()), (note, vec![Ask::Prefs]));
            assert_eq!(d.note().contains("no cabe"), note, "{:?}", d.note());
            d.wait(7.0);
        }
    }

    // ---------------------------------------------------------------- las columnas

    #[test]
    fn las_columnas_que_caben() {
        let mut d = full();
        let all = |d: &Desk| {
            let all = columns(&d.b, &whole(d));
            let list = whole(d).list;
            assert_eq!((all[0].1.x, all.last().unwrap().1.right()), (list.x, list.right()));
            assert!(all.windows(2).all(|c| c[0].1.right() == c[1].1.x), "{all:?}");
            all.iter().map(|c| (c.0, c.1.w)).collect::<Vec<_>>()
        };
        let (name, changed, kind, size) = (By::Name, (By::Changed, 150.0), (By::Kind, 160.0), (By::Size, 90.0));
        assert_eq!(all(&d), [(name, 380.0), changed, kind, size]);
        // Si no caben, se quitan las últimas.
        d.room.0 = 760.0;
        assert_eq!(all(&d), [(name, 230.0), changed, kind]);
        d.room.0 = 420.0;
        assert_eq!(all(&d), [(name, 250.0), changed]);
        d.room.0 = 1200.0;
        d.act(Act::Column(By::Made));
        assert_eq!(all(&d), [(name, 430.0), changed, kind, size, (By::Made, 150.0)]);
        for by in COLUMNS {
            d.b.prefs.columns.change(by, |c| c.on = false);
        }
        assert_eq!(all(&d), [(name, 980.0)]);
    }

    #[test]
    fn los_titulos_de_las_columnas() {
        let mut d = full();
        let heads = whole(&d).heads;
        assert_eq!(lines(&mut d, heads), ["Nombre | Modificado | Tipo | Tamaño"]);
        // La flecha, al lado del que manda y hacia donde va.
        let mark = |d: &mut Desk| {
            let own = signs(d, heads);
            let all = read(&d.draw().0).1;
            let at = all.into_iter().find(|w| heads.contains(w.at.x, w.at.y + 1.0)).unwrap().at;
            let near = words(d).into_iter().filter(|w| heads.contains(w.at.x, w.at.y + 1.0));
            let beside = near.min_by(|a, b| {
                let far = |w: &Word| (at.x - w.at.right()).abs();
                far(a).total_cmp(&far(b))
            });
            (own, beside.unwrap().text)
        };
        assert_eq!(mark(&mut d), (vec!["up".into()], "Nombre".into()));
        for (by, sign, text) in [
            (By::Name, "down", "Nombre"),
            (By::Changed, "down", "Modificado"),
            (By::Size, "down", "Tamaño"),
            (By::Size, "up", "Tamaño"),
            (By::Kind, "up", "Tipo"),
        ] {
            d.click(Act::Sort(by));
            assert_eq!(mark(&mut d), (vec![sign.into()], text.into()), "{by:?}");
            d.wait(1.0);
        }
        let look = d.look;
        assert_eq!((word(&mut d, "Tipo").color, word(&mut d, "Nombre").color), (look.text, look.dim));
        // Entre dos hay un borde del que tirar, salvo a la izquierda de la primera.
        let own = acts(&mut d, heads);
        let (sort, edge) = (Act::Sort, Act::Edge);
        #[rustfmt::skip]
        let all = [
            sort(By::Name), sort(By::Changed), sort(By::Kind), sort(By::Size),
            edge(By::Changed), edge(By::Kind), edge(By::Size),
        ];
        assert_eq!(own, all);
        let r = d.find(&Act::Edge(By::Kind)).unwrap();
        assert_eq!(r.x + r.w / 2.0, columns(&d.b, &whole(&d))[2].1.x);
    }

    // ---------------------------------------------------------------- la lista

    #[test]
    fn lo_que_dice_cada_fila() {
        let mut d = full();
        d.act(Act::Hidden);
        let own = [
            "Facturas | Ayer, 8:00 | Carpeta de archivos",
            "Proyecto | 18/11/2026 8:00 | Carpeta de archivos",
            "acta.docx | Hoy, 8:00 | Archivo DOCX | 48 KB",
            "apuntes 2.pdf | Ayer, 8:00 | Archivo PDF | 3,6 MB",
            "apuntes 10.pdf | 19/12/2026 8:00 | Archivo PDF | 5,5 MB",
            "oculto.txt | 3/3/2026 8:00 | Documento de texto | 1 KB",
            "un nombre larguísimo que no cabe en la columna del nombre de ninguna manera.mp3 | Hoy, 8:00 | \
             Archivo MP3 | 1 KB",
        ];
        assert_eq!(list_says(&mut d), own);
        assert_eq!(word(&mut d, "48 KB").align, Align::Right);
        // Cada cosa, debajo de su título.
        let all = columns(&d.b, &whole(&d));
        for (text, n) in [("acta.docx", 0), ("Hoy, 8:00", 1), ("Archivo DOCX", 2), ("48 KB", 3)] {
            let (at, own) = (word(&mut d, text).at, all[n].1);
            assert!(at.x >= own.x && at.right() <= own.right(), "{text}: {at:?} {own:?}");
        }
        // El título de los tamaños, a la derecha como ellos. Si es el que manda, le deja sitio a la flecha.
        let ends = |d: &mut Desk, text: &str| word(d, text).at.right() + GAP;
        assert_eq!((ends(&mut d, "Tamaño"), ends(&mut d, "48 KB")), (all[3].1.right(), all[3].1.right()));
        d.act(Act::Sort(By::Size));
        assert_eq!(ends(&mut d, "Tamaño"), all[3].1.right() - 16.0);
        d.act(Act::Sort(By::Name));
        // Sin extensiones, menos las de los tipos que no se conocen, y en otra lengua.
        d.act(Act::Exts);
        d.b.here.spanish = false;
        let all = list_says(&mut d);
        let own = [
            "Facturas | Yesterday, 8:00 | Carpeta de archivos",
            "acta.docx | Today, 8:00 | Archivo DOCX | 48 KB",
            "oculto | 3/3/2026 8:00 | Documento de texto | 1 KB",
        ];
        assert_eq!([0, 2, 5].map(|i| all[i].as_str()), own);
        // De lo que no se sabe la fecha no se dice nada.
        d.put(&format!(r"{TREE}\0.txt"), Thing::default());
        d.arrive();
        assert_eq!(list_says(&mut d)[2], "0 | Documento de texto | 0 KB");
    }

    #[test]
    fn lo_elegido_y_el_borde() {
        let mut d = full();
        let k = d.look;
        let (lively, still, edge) = (k.accent.faded(0.28), k.text.faded(0.12), k.text.faded(0.4));
        let at = |d: &mut Desk, i| d.find(&Act::Item(i)).unwrap();
        d.key("home");
        // De uno solo no hace falta borde.
        let one = at(&mut d, 0);
        assert_eq!((boxes(&mut d, lively), edges(&mut d, edge)), (vec![one], vec![]));
        d.keys("shift+down");
        let two = [one, at(&mut d, 1)];
        assert_eq!((boxes(&mut d, lively), edges(&mut d, edge)), (two.to_vec(), vec![two[1]]));
        d.keys("ctrl+down");
        let third = at(&mut d, 2);
        assert_eq!((boxes(&mut d, lively), edges(&mut d, edge)), (two.to_vec(), vec![third]));
        // Con la ventana detrás o el teclado en otra parte, apagado y sin borde.
        d.b.front = false;
        assert_eq!((boxes(&mut d, lively), edges(&mut d, edge)), (vec![], vec![]));
        assert_eq!(boxes(&mut d, still)[..2], two);
        d.b.front = true;
        d.key("ctrl+f");
        assert_eq!((boxes(&mut d, lively), boxes(&mut d, still)[..2].to_vec()), (vec![], two.to_vec()));
        d.key("tab");
        assert_eq!(boxes(&mut d, lively), two);
        // Mientras se cambia el nombre, sigue vivo.
        d.keys("home f2");
        assert_eq!(boxes(&mut d, lively).first(), Some(&one));
    }

    #[test]
    fn lo_cortado_y_lo_oculto_se_ven_menos() {
        let mut d = full();
        d.act(Act::Hidden);
        let k = d.look;
        // Las carpetas se distinguen de lejos.
        let mut sign = |i| {
            let (r, all) = (d.find(&Act::Item(i)).unwrap(), read(&d.draw().0).1);
            all.into_iter().find(|w| r.contains(w.at.x + 1.0, w.at.y + 1.0)).map(|w| (w.text, w.color)).unwrap()
        };
        let own = [("folder", k.accent), ("file", k.dim), ("file", k.dim.faded(0.5))];
        assert_eq!([0, 2, 5].map(&mut sign), own.map(|(name, color)| (name.to_string(), color)));
        assert_eq!(word(&mut d, "acta.docx").color, k.text);
        assert_eq!(word(&mut d, "oculto.txt").color, k.text.faded(0.5));
        d.b.set_copied(&[format!(r"{TREE}\acta.docx")], true);
        assert_eq!(
            (word(&mut d, "acta.docx").color, word(&mut d, "48 KB").color),
            (k.text.faded(0.5), k.dim.faded(0.5))
        );
        // Lo que solo se copia, no.
        d.b.set_copied(&[], true);
        assert_eq!(word(&mut d, "acta.docx").color, k.text);
    }

    #[test]
    fn lo_que_esta_solo_en_la_nube() {
        let mut d = full();
        let clouds = |d: &mut Desk| {
            let list = whole(d).list;
            let all = read(&d.draw().0).1.into_iter();
            all.filter(|w| w.text == "cloud" && list.contains(w.at.x + 1.0, w.at.y + 1.0))
                .map(|w| w.at)
                .collect::<Vec<_>>()
        };
        let r = d.find(&Act::Item(3)).unwrap();
        let [own] = clouds(&mut d)[..] else { panic!() };
        assert!(r.contains(own.x, own.y + own.h / 2.0));
        // El nombre le deja su sitio.
        assert!(word(&mut d, "apuntes 2.pdf").at.right() <= own.x);
        assert!(word(&mut d, "acta.docx").at.right() > own.x);
        d.act(Act::View(View::Icons(96)));
        assert_eq!(clouds(&mut d).len(), 1);
    }

    #[test]
    fn los_grupos_con_su_titulo() {
        let mut d = full();
        d.act(Act::Group(Some(By::Changed)));
        let all = list_says(&mut d);
        let heads: Vec<_> = all.iter().filter(|l| !l.contains('|')).map(String::as_str).collect();
        assert_eq!(heads.first(), Some(&"Hoy"), "{all:?}");
        assert_eq!(heads.len(), d.b.tab().shown.groups.len());
        // Al bajar, el que ya no se ve no se pinta.
        d.room.1 = 300.0;
        d.key("end");
        let all = list_says(&mut d);
        assert!(!all.contains(&"Hoy".to_string()), "{all:?}");
    }

    #[test]
    fn los_iconos() {
        let mut d = full();
        d.act(Act::View(View::Icons(96)));
        // El nombre, en dos renglones como mucho.
        let all = words(&mut d);
        let list = whole(&d).list;
        let long: Vec<_> = all.iter().filter(|w| list.contains(w.at.x, w.at.y) && w.text.contains("larg")).collect();
        assert_eq!(long.len(), 1);
        let r = d.find(&Act::Item(5)).unwrap();
        let own: Vec<_> = all.iter().filter(|w| r.contains(w.at.x + 1.0, w.at.y + 1.0)).collect();
        assert_eq!(own.len(), 2);
        assert!(own[1].text.ends_with('…') && own.iter().all(|w| w.align == Align::Center), "{own:?}");
        // Ni fechas ni tamaños.
        assert!(!all.iter().any(|w| w.text.contains("KB") && list.contains(w.at.x, w.at.y)));
        assert_eq!(signs(&mut d, r), ["file"]);
        let r = d.find(&Act::Item(0)).unwrap();
        assert_eq!(signs(&mut d, r), ["folder"]);
    }

    const LONG: &str = "una nota larguísima que no cabe en la columna del nombre de ninguna manera.txt";

    /// Se busca «nota», que está en la carpeta y en las que tiene dentro.
    fn deep(d: &mut Desk) {
        for (path, is_folder, size) in [
            ("nota.txt", false, 5000),
            (r"Facturas\nota.txt", false, 3000),
            (&format!(r"Facturas\2026\{LONG}"), false, 0),
            (r"Proyecto\notas", true, 0),
        ] {
            d.put(&format!(r"{TREE}\{path}"), Thing { is_folder, size, ..Thing::default() });
        }
        d.arrive();
        d.key("ctrl+f");
        d.write("nota");
        d.wait(0.3);
    }

    /// De lo que está en las carpetas de dentro se lee además en cuál.
    #[test]
    fn en_que_carpeta_esta() {
        let mut d = full();
        deep(&mut d);
        let long = format!("{LONG} | Documento de texto | 0 KB");
        let all = [
            "En esta carpeta",
            "nota.txt | Documento de texto | 5 KB",
            "En las carpetas de dentro",
            &long,
            "nota.txt | Facturas | Documento de texto | 3 KB",
            "notas | Proyecto | Carpeta de archivos",
        ];
        assert_eq!(list_says(&mut d), all);
        // Detrás del nombre y más apagada, sin salirse de su columna. Si casi no queda sitio, no se lee.
        let (k, name) = (d.look, columns(&d.b, &whole(&d))[0].1);
        let (own, start) = (word(&mut d, "Facturas"), name.x + AFTER_SMALL);
        assert_eq!((own.color, own.at.x, own.at.right()), (k.dim, start + 52.0 + 12.0, name.right() - GAP));
        let most = ((name.right() - GAP - start - 12.0 - 40.0) / 6.5) as usize;
        for (long, is_seen) in [(most, true), (most + 1, false)] {
            let own = format!("nota{}", "x".repeat(long - 4));
            d.put(&format!(r"{TREE}\Facturas\{own}"), Thing::default());
            d.act(Act::Again);
            let all = list_says(&mut d);
            let line = all.iter().find(|l| l.starts_with(&own)).unwrap();
            assert_eq!(line.contains("Facturas"), is_seen, "{line}");
            d.drop(&format!(r"{TREE}\Facturas\{own}"));
        }
        d.act(Act::Again);
        // Con lo que se vaya a mover, y mientras se le cambia el nombre.
        d.b.set_copied(&[format!(r"{TREE}\Facturas\nota.txt")], true);
        assert_eq!(word(&mut d, "Facturas").color, k.dim.faded(0.5));
        d.click(Act::Item(2));
        d.key("f2");
        assert_eq!(list_says(&mut d)[4], "Documento de texto | 3 KB | nota.txt");
        d.key("esc");
        // En los iconos, un renglón para cada cosa.
        d.act(Act::View(View::Icons(96)));
        let mut own = |i| {
            let r = d.find(&Act::Item(i)).unwrap();
            words(&mut d).into_iter().filter(|w| r.contains(w.at.x + 1.0, w.at.y + 1.0)).collect::<Vec<_>>()
        };
        assert_eq!(texts(&own(0)), ["nota.txt"]);
        let two = own(2);
        assert_eq!((texts(&two), two[1].align), (vec!["nota.txt", "Facturas"], Align::Center));
        assert_eq!((two[0].color, two[1].color), (k.text.faded(0.5), k.dim.faded(0.5)));
        let two = own(1);
        assert!(two[0].text.ends_with('…') && two[1].text == r"Facturas\2026" && two.len() == 2, "{two:?}");
        assert!(two[1].at.y > two[0].at.y);
        d.key("f2");
        assert!(words(&mut d).iter().all(|w| w.text != "Facturas"));
    }

    /// Las que tienen un nombre corto son como las demás.
    #[test]
    fn solo_las_unidades_llevan_un_disco() {
        let mut d = Desk::new(r"C:\uno", "a/ ab/ abc/ abcd/ a.b");
        let list = whole(&d).list;
        assert_eq!(signs(&mut d, list), ["folder", "folder", "folder", "folder", "file"]);
    }

    /// Las imágenes que hay: dónde va cada una, cuál es y lo que se ve.
    fn images(d: &mut Desk) -> Vec<(RectF, u64, f32)> {
        let own = |o: &Op| if let Op::Image { rect, image, alpha } = o { Some((*rect, *image, *alpha)) } else { None };
        d.draw().0.ops.iter().filter_map(own).collect()
    }

    /// Todo tiene la suya. En el número va por quién se ha preguntado: lo que es, si se sabe su carpeta, lo que
    /// mide y lo largo de su nombre. Los accesos directos llevan la flecha encima, y las fotos son apaisadas.
    pub struct All;

    impl Art for All {
        fn of(&self, p: &Piece) -> Option<Picture> {
            let what = match p.what {
                What::Folder => 1,
                What::Known(known) => 10 + known as u64,
                What::Disk(disk) => 20 + disk as u64,
                What::Kind => 3,
                _ => return None,
            };
            let is_inside = u64::from(p.folder == Some(TREE));
            let image = (what * 10 + is_inside) * 1_000_000 + p.side as u64 * 1000 + p.name.len() as u64;
            let is_photo = p.side > 90.0 && p.what == What::Kind;
            let over = p.name.ends_with(".lnk").then_some(7);
            Some(Picture { image, photo: is_photo.then_some((1.0, 0.5)), over })
        }
    }

    /// La imagen de cada cosa, si ya se tiene, en lugar de su símbolo.
    #[test]
    fn las_imagenes() {
        let mut d = full();
        d.art = &All;
        d.b.set_copied(&[format!(r"{TREE}\acta.docx")], true);
        let (list, all) = (whole(&d).list, images(&mut d));
        let row = d.find(&Act::Item(2)).unwrap();
        let own = RectF::new(row.x + GAP, row.y + (row.h - SMALL) / 2.0, SMALL, SMALL);
        // Dos carpetas y cuatro archivos. Lo cortado, más apagado.
        assert_eq!((all.len(), all[0].1 / 1_000_000, all[2]), (6, 11, (own, 31_016_009, 0.5)));
        assert_eq!((all[3].1, all[3].2), (31_016_013, 1.0));
        // De símbolos, solo el de lo que está en la nube.
        assert_eq!(signs(&mut d, list), ["cloud"]);
        // En iconos, una foto apaisada baja hasta su nombre. Lleva un borde por donde acaba ella, y no su hueco.
        d.act(Act::View(View::Icons(96)));
        let (all, cell) = (images(&mut d), d.find(&Act::Item(2)).unwrap());
        let own = RectF::new(cell.x + (cell.w - 96.0) / 2.0, cell.y + 6.0, 96.0, 96.0);
        assert_eq!(all[2], (RectF { y: own.y + 24.0, ..own }, 31_096_009, 0.5));
        let edge = d.look.text.faded(0.16 * 0.5);
        assert_eq!(edges(&mut d, edge), [RectF { y: own.y + 48.0, h: 48.0, ..own }]);
    }

    /// Las carpetas de la persona y las unidades tienen la suya, estén donde estén.
    #[test]
    fn las_imagenes_de_las_carpetas_y_las_unidades() {
        let mut d = full();
        d.art = &All;
        d.recent = vec![format!(r"{TREE}\acta.docx")];
        d.go("");
        let what = |d: &mut Desk| images(d).into_iter().map(|i| i.1 / 1_000_000).collect::<Vec<_>>();
        let [downloads, documents] = [Known::Downloads, Known::Documents].map(|k| 100 + 10 * k as u64);
        let [windows, fixed] = [Disk::Windows, Disk::Fixed].map(|k| 200 + 10 * k as u64);
        assert_eq!(what(&mut d), [downloads, documents, windows, fixed, 30]);
        d.go(r"C:\Users\yo");
        let all: Vec<_> = (0..d.b.tab().shown.all.len()).map(|i| d.b.tab().name(i).to_string()).collect();
        assert_eq!(all, ["Documents", "Downloads", "OneDrive", "Pictures", "Videos"]);
        let [pictures, videos] = [Known::Pictures, Known::Videos].map(|k| 100 + 10 * k as u64);
        assert_eq!(what(&mut d), [documents, downloads, 10, pictures, videos]);
    }

    /// La flecha de los accesos directos va encima de su icono, igual de grande y de apagada.
    #[test]
    fn la_flecha_de_los_accesos_directos() {
        let mut d = Desk::new(TREE, "a.lnk b.txt");
        d.art = &All;
        d.b.set_copied(&[format!(r"{TREE}\a.lnk")], true);
        let all = images(&mut d);
        assert_eq!(all.iter().map(|i| i.1).collect::<Vec<_>>(), [31_016_005, 7, 31_016_005]);
        assert_eq!((all[0].0, all[0].2, all[1].2), (all[1].0, 0.5, 0.5));
        // La foto baja, y la flecha, que ya está abajo, no.
        d.act(Act::View(View::Icons(96)));
        let all = images(&mut d);
        assert_eq!((all[1].1, all[0].0.y), (7, all[1].0.y + 24.0));
    }

    /// Con cualquier tamaño de letra caen en píxeles enteros, que si no se verían borrosas.
    #[test]
    fn las_imagenes_no_se_ven_borrosas() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.25] {
            let mut d = full();
            (d.art, d.scale) = (&All, scale);
            for view in [View::Rows, View::Icons(48), View::Icons(96)] {
                d.act(Act::View(view));
                d.key("end");
                d.wait(1.0);
                let by = d.b.tab().roll.at(d.now, scale) * scale;
                let is_whole = |v: f32| (v - v.round()).abs() < 0.01;
                let all = images(&mut d);
                assert!(!all.is_empty());
                for (r, id, _) in all {
                    let side = ((id / 1000 % 1000) as f32 * scale).round();
                    assert!(is_whole(r.x * scale) && is_whole(r.y * scale - by), "{r:?} a {scale}");
                    assert!((r.w * scale - side).abs() < 0.01 && r.w == r.h, "{r:?} a {scale}: {side}");
                }
            }
        }
    }

    /// Junto al puntero van el icono y el nombre de uno de ellos y, si son más, cuántos son.
    #[test]
    fn lo_que_se_lleva_el_raton() {
        let mut d = full();
        d.art = &All;
        /// Lo que se lee, dónde va la imagen, cuál es, y lo que mide todo.
        fn see(d: &Desk, many: usize) -> (Vec<String>, RectF, u64, (f32, f32)) {
            let (s, size) = parcel(&d.b, many, &d.kit());
            let whole = RectF::new(0.0, 0.0, size.0, size.1);
            // No se sale nada, ni se puede pulsar.
            let is_in = |r: RectF| r.common(&whole) == Some(r);
            let spare = |o: &Op| if matches!(o, Op::Text { .. }) { 4.0 } else { 1.0 };
            assert!(s.ops.iter().all(|o| is_in(o.bounds().inset(spare(o)))) && s.hits.is_empty(), "{:?}", s.ops);
            let ground = paints().background;
            assert!(matches!(&s.ops[0], Op::Rect { rect, color, .. } if *rect == whole && *color == ground));
            let image = |o: &Op| if let Op::Image { rect, image, .. } = o { Some((*rect, *image)) } else { None };
            let (at, image) = s.ops.iter().find_map(image).unwrap();
            let words = read(&s).0;
            // Uno detrás de otro, sin tocarse.
            let places: Vec<_> = [at].into_iter().chain(words.iter().map(|w| w.at)).collect();
            assert!(places.windows(2).all(|w| w[0].right() + 4.0 <= w[1].x), "{places:?}");
            (words.into_iter().map(|w| w.text).collect(), at, image, size)
        }
        d.click(Act::Item(2));
        let (words, at, image, size) = see(&d, 1);
        assert_eq!((words.as_slice(), image, size.1), (&["acta.docx".to_string()][..], 31_016_009, 32.0));
        assert_eq!(at, RectF::new(GAP, 8.0, SMALL, SMALL));
        // Con más de uno, cuántos.
        d.key("ctrl+a");
        let (words, _, _, more) = see(&d, 12_345);
        assert_eq!(words, ["acta.docx", "12.345"]);
        assert!(more.0 > size.0 && more.1 == size.1);
        // Si en el que se está no va, el primero.
        d.click(Act::Item(0));
        d.keys("ctrl+down ctrl+down");
        assert_eq!(see(&d, 1).0, ["Facturas"]);
        // Un nombre largo se corta.
        d.click(Act::Item(5));
        let (words, _, _, (wide, _)) = see(&d, 3);
        assert!(words[0].starts_with("un nombre") && (NAMED..NAMED + 100.0).contains(&wide), "{wide}");
        // Las grandes, a la mitad o menos, y no más de lo que hace falta para reconocerlas.
        for (side, own) in [(48, 48.0), (96, 48.0), (128, 64.0), (256, 64.0)] {
            d.act(Act::View(View::Icons(side)));
            let (_, at, image, size) = see(&d, 2);
            assert_eq!((at, size.1), (RectF::new(GAP, 6.0, own, own), own + 12.0), "{side}");
            assert_eq!(image / 1000 % 1000, side as u64, "la que ya se tiene");
        }
        // En el inicio.
        d.go("");
        d.click(Act::Item(0));
        assert_eq!(see(&d, 1).1.w, LARGE);
        // También se lee si las ventanas son de vidrio.
        over_glass(&mut d);
        see(&d, 1);
        // Sin ninguno no hay nada que enseñar.
        d.b.choose().none();
        assert_eq!(parcel(&d.b, 1, &d.kit()).0.ops.len(), 0);
    }

    /// Por muchos que haya, cuesta lo mismo.
    #[test]
    fn solo_se_dibuja_lo_que_se_ve() {
        let mut d = full();
        for i in 0..5000 {
            d.files.insert(format!(r"{TREE}\b{i}"), Thing::default());
        }
        d.arrive();
        for view in [View::Rows, View::Icons(48)] {
            d.act(Act::View(view));
            for key in ["home", "end", "pageup"] {
                d.key(key);
                d.wait(1.0);
                let (s, acts) = d.draw();
                let all = acts.iter().filter(|a| matches!(a, Act::Item(_))).count();
                let r = whole(&d).list;
                let own = d.b.tab().spread.place(0);
                let fit = ((r.h / own.h).ceil() + 1.0) * (r.w / own.w).floor().max(1.0);
                assert!(all > 8 && all as f32 <= fit, "{all} con {view:?}: caben {fit}");
                assert!(s.ops.len() < 80 + 12 * all, "{} para {all}", s.ops.len());
            }
        }
    }

    /// Con la rueda, lo que ya se veía no se vuelve a pintar: solo lo que asoma y, si lo hay, el aviso, que está
    /// encima y no corre.
    #[test]
    fn al_correr_la_lista_solo_se_pinta_lo_que_asoma() {
        let (rows, icons) = (Some(View::Rows), Some(View::Icons(48)));
        for (scale, view, says) in
            [(1.0, rows, false), (1.25, rows, true), (1.5, icons, false), (1.25, None, false), (2.0, icons, true)]
        {
            let mut d = full();
            (d.scale, d.room, d.moves) = (scale, (560.0, 330.0), true);
            (0..300).for_each(|i| _ = d.files.insert(format!(r"{TREE}\carta {i}.txt"), Thing::default()));
            d.recent = (0..40).map(|i| format!(r"{TREE}\carta {i}.txt")).collect();
            d.arrive();
            d.act(view.map_or(Act::To(Place::Home), Act::View));
            d.wait(1.0);
            if says {
                d.b.tell("Está en la Papelera".into(), Some(("Deshacer", Act::Undo)), d.now);
            }
            let over = d.find(&Act::Hush).map_or(0.0, |r| 2.0 * r.inset(-8.0).area());
            assert_eq!(over > 0.0, says);
            let r = whole(&d).list;
            let mut s = Sheet::new(((d.room.0 * scale) as i32, (d.room.1 * scale) as i32), scale);
            s.show(d.draw().0.ops, "al empezar");
            for turns in [-3.0, 1.0] {
                d.b.wheel(turns, 3.0, false, (r.x + 50.0, r.y + 50.0), &d.kit());
                let mut goes_on = true;
                while goes_on {
                    let was = d.b.tab().roll.at(d.now, scale);
                    d.now += 0.03;
                    goes_on = d.step();
                    let far = d.b.tab().roll.at(d.now, scale) - was;
                    let what = format!("{view:?} a {scale}, de {was} a {}", was + far);
                    s.show(d.draw().0.ops, &what);
                    let (most, painted) = ((far.abs() + 16.0) * (r.w + 20.0) + over, s.painted as f32 / scale / scale);
                    assert!(painted <= if far == 0.0 { 0.0 } else { most }, "{what}: {painted} y no {most}");
                }
            }
        }
    }

    // ---------------------------------------------------------------- el inicio

    #[test]
    fn las_tarjetas_del_inicio() {
        let mut d = full();
        d.stars = vec![format!(r"{TREE}\ideas.txt")];
        d.recent = vec![format!(r"{TREE}\acta.docx")];
        d.go("");
        let own = [
            "Ancladas",
            "Descargas | Documentos",
            r"C:\Users\yo | C:\Users\yo",
            "Unidades",
            "Windows (C:) | Datos (D:)",
            "40,0 GB libres de 100 GB | 5,00 GB libres de 100 GB",
            "Favoritos",
            "ideas.txt",
            TREE,
            "Recientes",
            "acta.docx",
            TREE,
        ];
        assert_eq!(list_says(&mut d), own);
        let list = whole(&d).list;
        assert_eq!(signs(&mut d, list), ["folder", "folder", "disk", "disk", "file", "file"]);
        // La barra de cada unidad dice lo que lleva ocupado, y se pone roja al llenarse.
        let k = d.look;
        let long = boxes(&mut d, k.text.faded(0.16)).iter().find(|r| r.h == 4.0).unwrap().w;
        let bars = |d: &mut Desk, c| {
            let all = boxes(d, c).into_iter().filter(|r| r.h == 4.0);
            all.map(|r| (100.0 * r.w / long).round()).collect::<Vec<_>>()
        };
        assert_eq!((bars(&mut d, k.accent), bars(&mut d, k.danger)), (vec![60.0], vec![95.0]));
        assert_eq!(boxes(&mut d, k.card).iter().filter(|r| list.contains(r.x + 1.0, r.y + 1.0)).count(), 6);
        d.b.here.spanish = false;
        d.act(Act::Again);
        let says = list_says(&mut d);
        assert_eq!([&says[0], &says[3], &says[6], &says[9]], ["Pinned", "Drives", "Favorites", "Recent"]);
        assert!(says[5].starts_with("40.0 GB free of 100 GB"), "{says:?}");
        // De una ruta que no cabe se lee el final.
        let folder = format!(r"{TREE}\{}\el último", r"una carpeta de en medio\".repeat(3));
        d.recent = vec![format!(r"{folder}\acta.docx")];
        d.act(Act::Again);
        let says = list_says(&mut d);
        assert!(says[11].starts_with(r"C:\…\") && says[11].ends_with(r"\el último"), "{says:?}");
    }

    // ---------------------------------------------------------------- el panel de al lado

    #[test]
    fn el_panel_y_donde_se_esta() {
        let mut d = full();
        let p = whole(&d);
        let own = ["Inicio", "Descargas", "Documentos", "OneDrive", "Windows (C:)", "Datos (D:)", "Red", "Papelera"];
        assert_eq!(lines(&mut d, p.side), own);
        assert_eq!(signs(&mut d, p.side), ["home", "download", "file", "cloud", "disk", "disk", "network", "delete"]);
        let k = d.look;
        let here = |d: &mut Desk| {
            let own: Vec<_> =
                boxes(d, k.text.faded(0.1)).into_iter().filter(|r| p.side.contains(r.x + 1.0, r.y + 1.0)).collect();
            let all = words(d).into_iter().filter(|w| own.iter().any(|r| r.contains(w.at.x + 1.0, w.at.y + 1.0)));
            all.map(|w| w.text).collect::<Vec<_>>()
        };
        // Una raya entre las ancladas, el resto de los sitios y los que son de Windows.
        let rules = |d: &mut Desk| {
            let own = boxes(d, k.text.faded(0.08)).into_iter().filter(|r| r.h == 1.0 && p.side.contains(r.x, r.y));
            own.map(|r| r.y).collect::<Vec<_>>()
        };
        let top = |d: &mut Desk, text: &str| word(d, text).at.y;
        let [first, second] = rules(&mut d)[..] else { panic!("{:?}", rules(&mut d)) };
        assert!(top(&mut d, "Documentos") < first && first < top(&mut d, "OneDrive"));
        assert!(top(&mut d, "Datos (D:)") < second && second < top(&mut d, "Red"));
        assert_eq!(here(&mut d), Vec::<String>::new());
        for (path, name) in [(r"C:\Users\yo\Documents", "Documentos"), ("", "Inicio"), (r"d:\", "Datos (D:)")] {
            d.go(path);
            assert_eq!(here(&mut d), [name]);
        }
        // Sin nube, la suya es una más.
        assert_eq!(icon(&d.b, &at(r"C:\Users\yo\OneDrive")), "cloud");
        let cloud = d.b.here.cloud.take();
        assert_eq!(icon(&d.b, &at(r"C:\Users\yo\OneDrive")), "folder");
        d.b.here.cloud = cloud;
        // Las barras de las unidades.
        let bars = |d: &mut Desk, c| boxes(d, c).into_iter().filter(|r| r.h == 3.0).count();
        assert_eq!((bars(&mut d, k.accent), bars(&mut d, k.danger)), (1, 1));
        // El borde, en el que está el teclado.
        d.keys("tab end");
        let last = d.find(&Act::Windows("shell:RecycleBinFolder".into())).unwrap();
        assert_eq!(edges(&mut d, k.text.faded(0.4)), [last]);
        d.b.front = false;
        assert_eq!(edges(&mut d, k.text.faded(0.4)), []);
    }

    #[test]
    fn un_panel_que_no_cabe_se_puede_bajar() {
        let mut d = full();
        assert_eq!(d.find(&Act::SideBar), None);
        d.room.1 = 330.0;
        d.step();
        let mark = |d: &Desk| mark(&d.b.side_roll, &whole(d).side_down, &d.kit());
        let (first, p) = (mark(&d), whole(&d));
        assert_eq!((first.y, d.find(&Act::SideBar).is_some()), (p.side.y, true));
        let own = p.side.h / side_long(&d.b);
        assert!((first.h / p.side.h - own).abs() < 0.01, "{first:?} {own}");
        d.keys("tab end");
        d.wait(1.0);
        assert!((mark(&d).bottom() - p.side.bottom()).abs() < 0.01, "{:?}", mark(&d));
        assert!(lines(&mut d, p.side).contains(&"Papelera".to_string()));
    }

    // ---------------------------------------------------------------- arriba

    #[test]
    fn el_camino_hasta_aqui() {
        let mut d = full();
        let path = |d: &mut Desk| {
            let r = whole(d).path;
            (lines(d, r).join(" "), acts(d, r))
        };
        let to = |p: &str| Act::To(at(p));
        let own = |d: &mut Desk| path(d).1.into_iter().filter(|a| *a != Act::Blank).collect::<Vec<_>>();
        assert_eq!(path(&mut d).0, "Windows (C:) | Users | yo | Documentos | Trabajo");
        let marks = |d: &mut Desk| {
            let r = whole(d).path;
            signs(d, r).join(" ")
        };
        assert_eq!(marks(&mut d), "home forward forward forward forward forward");
        // A todas se puede ir, menos a la que se ve.
        let all = [to(""), to(r"C:\"), to(r"C:\Users"), to(r"C:\Users\yo"), to(r"C:\Users\yo\Documents")];
        assert_eq!(own(&mut d), all);
        // Lo que no cabe se quita por el principio, y está en un menú.
        d.room.0 = 680.0;
        assert_eq!(path(&mut d).0, "yo | Documentos | Trabajo");
        assert_eq!(own(&mut d), [to(""), Act::Menu(Menu::Path), to(r"C:\Users\yo"), to(r"C:\Users\yo\Documents")]);
        assert_eq!(marks(&mut d), "home forward more forward forward forward");
        d.room.0 = 420.0;
        assert_eq!((path(&mut d).0, own(&mut d)), ("Trabajo".into(), vec![to(""), Act::Menu(Menu::Path)]));
        d.room.0 = 1000.0;
        d.go("");
        assert_eq!((path(&mut d).0, own(&mut d)), ("Inicio".into(), vec![]));
        d.go(r"D:\");
        assert_eq!((path(&mut d).0, own(&mut d)), ("Datos (D:)".into(), vec![to("")]));
        // En cualquier otro sitio de él se empieza a escribir.
        let r = whole(&d).path;
        assert_eq!(d.on((r.right() - 20.0, r.y + 10.0)), Some(Act::Blank));
        d.key("ctrl+l");
        assert_eq!(path(&mut d).0, r"D:\");
        assert_eq!(d.on((r.right() - 20.0, r.y + 10.0)), Some(Act::Field(Field::Address)));
    }

    #[test]
    fn las_pestanas_arriba() {
        let mut d = full();
        d.act(Act::New);
        d.wait(1.0);
        let (strip, k) = (whole(&d).strip, d.look);
        assert_eq!(lines(&mut d, strip), ["Trabajo | Inicio"]);
        assert_eq!(signs(&mut d, strip), ["folder", "close", "home", "close", "add"]);
        // La que se ve, más viva que las demás.
        let name = |d: &mut Desk, text: &str| {
            let own = words(d).into_iter().find(|w| w.text == text && strip.contains(w.at.x, w.at.y + 1.0));
            own.unwrap().color
        };
        assert_eq!((name(&mut d, "Trabajo"), name(&mut d, "Inicio")), (k.dim, k.text));
        let colors: Vec<_> = read(&d.draw().0).1.into_iter().filter(|w| strip.contains(w.at.x, w.at.y + 1.0)).collect();
        assert_eq!((colors[0].color, colors[2].color), (k.dim, k.ink()));
        let (first, second) = (d.id(0), d.id(1));
        let r = d.find(&Act::Tab(second)).unwrap();
        let own = boxes(&mut d, k.text.faded(0.1)).into_iter().filter(|r| strip.contains(r.x, r.y));
        assert_eq!(own.collect::<Vec<_>>(), [r]);
        // El de una nueva va detrás de la última.
        let add = d.find(&Act::New).unwrap();
        assert!(add.x > r.right() && add.x < r.right() + 10.0);
        // Cada «x» está en la suya.
        for id in [first, second] {
            let (own, close) = (d.find(&Act::Tab(id)).unwrap(), d.find(&Act::Close(Some(id))).unwrap());
            assert!(own.contains(close.x, close.y) && own.contains(close.right() - 0.1, close.bottom() - 0.1));
        }
        assert_eq!(d.find(&Act::Menu(Menu::Tabs)), None);
        // Con muchas, sale el botón de verlas todas, y la que se ve está a la vista.
        (0..20).for_each(|_| d.act(Act::New));
        d.wait(1.0);
        let (last, all) = (d.id(21), d.find(&Act::Menu(Menu::Tabs)).unwrap());
        let r = d.find(&Act::Tab(last)).unwrap();
        let add = d.find(&Act::New).unwrap();
        assert!(
            r.right() <= strip.right() + 0.1 && add.x >= r.right() && all.x >= add.right(),
            "{r:?} {add:?} {all:?}"
        );
    }

    /// La que se lleva con el ratón pasa por encima de las demás.
    #[test]
    fn la_pestana_que_se_lleva() {
        let mut d =
            Desk::with(Prefs::default(), &[(r"C:\a", ""), (r"C:\b", ""), (r"C:\c", "")], &[r"C:\a", r"C:\b", r"C:\c"]);
        d.wait(1.0);
        let last = |d: &mut Desk| {
            let strip = whole(d).strip;
            let all: Vec<_> = words(d).into_iter().filter(|w| strip.contains(w.at.x, w.at.y + 1.0)).collect();
            all.last().unwrap().text.clone()
        };
        assert_eq!(last(&mut d), "c");
        let on = d.place(&Act::Tab(d.id(0)));
        d.down((on.0 - 20.0, on.1), false, false);
        d.to((on.0 + 10.0, on.1));
        assert_eq!(last(&mut d), "a");
        // Y no deja ver la que tapa, tampoco sobre vidrio.
        let r = d.find(&Act::Tab(d.id(0))).unwrap();
        d.look = Box::leak(Box::new(paints()));
        assert!(is_solid(&mut d, r));
        over_glass(&mut d);
        assert!(is_solid(&mut d, r));
        d.up();
        assert!(!is_solid(&mut d, r));
        assert_eq!(last(&mut d), "c");
    }

    /// La que se lleva a otra ventana se queda apagada en su sitio, y con el puntero va otra igual.
    #[test]
    fn la_pestana_que_se_va() {
        let mut d = full();
        d.act(Act::New);
        d.wait(1.0);
        let (strip, k, id) = (whole(&d).strip, d.look, d.id(0));
        let own = d.find(&Act::Tab(id)).unwrap();
        let colors = |d: &mut Desk, r: RectF| {
            let (words, signs) = read(&d.draw().0);
            let is_in = |w: &Word| r.contains(w.at.x, w.at.y + 1.0);
            let color = |all: Vec<Word>| all.into_iter().filter(is_in).map(|w| w.color).collect::<Vec<_>>();
            (color(words), color(signs))
        };
        d.down((own.x + 50.0, own.y + 7.0), false, false);
        assert_eq!(colors(&mut d, own), (vec![k.text], vec![k.ink(), k.dim]));
        d.to((500.0, 400.0));
        assert!(matches!(d.asks()[..], [Ask::Tear { .. }]));
        let off = k.dim.faded(0.4);
        assert_eq!(colors(&mut d, own), (vec![off], vec![off, off]));
        // Las demás, como estaban.
        let next = RectF { x: own.right(), ..strip };
        assert_eq!(colors(&mut d, next), (vec![k.dim], vec![k.dim, k.dim, k.text]));

        for is_glass in [false, true] {
            if is_glass {
                over_glass(&mut d);
            }
            let (s, size) = ticket(&d.b, &d.kit());
            let r = RectF::new(0.0, 0.0, own.w, own.h);
            assert_eq!(size, (own.w, own.h));
            // Encima de cualquier cosa se tiene que leer, y no se puede pulsar.
            let ground =
                |o: &Op| matches!(o, Op::Rect { rect, color, .. } if *rect == r && *color == paints().background);
            assert!(ground(&s.ops[0]) && s.hits.is_empty());
            assert!(s.ops.iter().any(|o| matches!(o, Op::Edge { rect, .. } if *rect == r)));
            let (words, signs) = read(&s);
            assert_eq!((texts(&words), texts(&signs)), (vec!["Trabajo"], vec!["folder"]));
            assert_eq!((words[0].color, signs[0].color), (d.look.text, d.look.ink()));
            // En el mismo sitio que en la pestaña.
            let at = |d: &mut Desk| {
                let (words, signs) = read(&d.draw().0);
                let find = |all: Vec<Word>, text| {
                    all.into_iter().find(|w| w.text == text && strip.contains(w.at.x, w.at.y + 1.0))
                };
                (find(words, "Trabajo").unwrap().at, find(signs, "folder").unwrap().at)
            };
            let moved = |r: RectF| RectF { x: r.x + own.x, y: r.y + own.y, ..r };
            assert_eq!((moved(words[0].at), moved(signs[0].at)), at(&mut d));
        }
        // Ya no se va ninguna.
        d.b.torn(false, &d.kit());
        assert_eq!(ticket(&d.b, &d.kit()).0.ops.len(), 0);
        d.look = k;
        assert_eq!(colors(&mut d, own), (vec![k.text], vec![k.ink(), k.dim]));
    }

    #[test]
    fn los_botones_que_ahora_no_sirven() {
        let mut d = full();
        let tools = |d: &mut Desk| {
            let p = whole(d);
            let way = RectF::new(0.0, p.path.y, p.path.x, p.path.h);
            (acts(d, way), acts(d, RectF { w: p.info.x, ..p.tools }))
        };
        let menus = [Act::Menu(Menu::New), Act::Menu(Menu::Sort), Act::Menu(Menu::View), Act::Menu(Menu::More)];
        assert_eq!(tools(&mut d), (vec![Act::Up, Act::Again], menus.to_vec()));
        d.key("home");
        d.b.set_copied(&[], true);
        d.go(r"C:\Users\yo\Documents");
        d.keys("alt+left");
        let [new, sort, view, more] = menus;
        let all = vec![new, Act::Cut, Act::Copy, Act::Paste, Act::Rename, Act::Bin, sort, view, more.clone()];
        assert_eq!(tools(&mut d), (vec![Act::Forth, Act::Up, Act::Again], all));
        d.go("");
        assert_eq!(tools(&mut d), (vec![Act::Back, Act::Again], vec![Act::Menu(Menu::View), more]));
        // Apagados se siguen viendo.
        let p = whole(&d);
        let own = signs(&mut d, p.tools);
        #[rustfmt::skip]
        let all = [
            "add", "down", "cut", "copy", "paste", "rename", "delete", "swap", "down", "layout", "down", "more", "info",
        ];
        assert_eq!(own, all);
        assert_eq!(lines(&mut d, p.tools), ["Nuevo | Ordenar | Ver"]);
        // Con una raya a cada lado de los de los archivos.
        let k = d.look;
        let own = boxes(&mut d, k.text.faded(0.08)).into_iter().filter(|r| r.w == 1.0 && p.tools.contains(r.x, r.y));
        let rules: Vec<_> = own.map(|r| r.x).collect();
        let at = |d: &mut Desk, name: &str| {
            let own =
                read(&d.draw().0).1.into_iter().find(|w| w.text == name && p.tools.contains(w.at.x, w.at.y + 1.0));
            own.unwrap().at.x
        };
        let [first, second] = rules[..] else { panic!("{rules:?}") };
        assert!(word(&mut d, "Nuevo").at.right() < first && first < at(&mut d, "cut"), "{rules:?}");
        assert!(at(&mut d, "delete") < second && second < at(&mut d, "swap"), "{rules:?}");
        // Si no cabe lo que dicen, queda el dibujo. El de los detalles no, porque tampoco caben ellos.
        d.room.0 = 420.0;
        let p = whole(&d);
        assert_eq!((lines(&mut d, p.tools), signs(&mut d, p.tools).join(" ")), (vec![], all[..12].join(" ")));
    }

    #[test]
    fn el_campo_de_buscar() {
        let mut d = full();
        let find = whole(&d).find;
        assert_eq!((lines(&mut d, find), d.find(&Act::Unseek)), (vec!["Buscar aquí".into()], None));
        d.key("ctrl+f");
        d.write("ac");
        assert_eq!(lines(&mut d, find), ["ac"]);
        assert!(find.contains(d.find(&Act::Unseek).unwrap().x, find.y + 1.0));
        d.click(Act::Unseek);
        assert_eq!(lines(&mut d, find), ["Buscar aquí"]);
    }

    /// El cursor y lo elegido, solo en el que se escribe.
    #[test]
    fn en_que_campo_se_escribe() {
        let mut d = full();
        let (p, k) = (whole(&d), d.look);
        // El que está en uso, el cursor y lo elegido en él.
        let on = |d: &mut Desk| {
            let caret = boxes(d, k.text).into_iter().filter(|r| r.w < 3.0).collect::<Vec<_>>();
            (boxes(d, k.accent.faded(0.9)), caret.len(), boxes(d, k.accent.faded(0.38)).len(), caret)
        };
        let is_within = |all: &(Vec<RectF>, usize, usize, Vec<RectF>)| {
            all.3.iter().all(|c| all.0[0].contains(c.x, c.y) && all.0[0].contains(c.x, c.bottom()))
        };
        assert_eq!(on(&mut d), (vec![], 0, 0, vec![]));
        let still = boxes(&mut d, k.text.faded(0.12));
        assert!(still.contains(&p.path) && still.contains(&p.find));
        d.key("ctrl+f");
        d.write("a");
        let own = on(&mut d);
        assert_eq!((&own.0, own.1, own.2), (&vec![p.find], 1, 0));
        assert!(is_within(&own));
        // Al elegir lo escrito se ve elegido, y al salir ya no, aunque lo siga estando.
        d.key("ctrl+a");
        assert_eq!(on(&mut d).2, 1);
        d.key("tab");
        assert_eq!(on(&mut d), (vec![], 0, 0, vec![]));
        assert_eq!(lines(&mut d, p.find), ["a"]);
        d.key("ctrl+l");
        let own = on(&mut d);
        // Se entra con toda la dirección elegida.
        assert_eq!((&own.0, own.1, own.2), (&vec![p.path], 1, 1));
        assert!(is_within(&own));
        d.keys("esc home f2");
        let line = name_line(&d.b, &whole(&d), &d.kit()).unwrap();
        let own = on(&mut d);
        let r = RectF::new(line.x - 6.0, line.y - 3.0, line.w + 12.0, line.h + 6.0);
        assert_eq!((&own.0, own.1, own.2), (&vec![r], 1, 1));
        assert!(is_within(&own));
        // El cursor parpadea.
        d.wait(0.5);
        assert_eq!(on(&mut d).1, 0);
    }

    // ---------------------------------------------------------------- lo que se dice

    /// Al cambiar varios nombres, cuántos cambian y, si el que se escribe no va a quedar así, cómo queda.
    #[test]
    fn abajo_con_varios_nombres() {
        let mut d = Desk::new(r"C:\uno", "IMG_1.txt IMG_2 VID_3 z");
        let status = |d: &mut Desk| {
            let r = whole(d).status;
            lines(d, r).join("")
        };
        let (all, own) = ("Cambian 4 nombres", "4 names will change");
        for (keys, text, spanish, english) in [
            ("end", "", "4 nombres a la vez  ·  # pone un número", "4 names at once  ·  # adds a number"),
            (
                "ctrl+a",
                "Mar",
                &format!("{all}  ·  Este queda «Mar (1).txt»"),
                &format!("{own}  ·  This one becomes “Mar (1).txt”"),
            ),
            (
                "ctrl+a",
                " Mar # ",
                &format!("{all}  ·  Este queda «Mar 1.txt»"),
                &format!("{own}  ·  This one becomes “Mar 1.txt”"),
            ),
            ("home delete delete delete", "Foto", "Cambian 2 de 4 nombres", "2 of 4 names will change"),
            ("end", "x", "Cambia 1 de 4 nombres", "1 of 4 names will change"),
            ("ctrl+a delete", "", "No cambia ningún nombre", "No name will change"),
        ] {
            d.keys("end shift+home f2");
            d.keys(keys);
            d.write(text);
            assert_eq!(status(&mut d), spanish);
            d.b.here.spanish = false;
            assert_eq!(status(&mut d), english);
            d.b.here.spanish = true;
            d.key("esc");
        }
        // Sin su extensión, si no se enseña.
        d.act(Act::Exts);
        d.keys("end shift+home f2");
        d.write("Mar");
        assert_eq!(status(&mut d), "Cambian 4 nombres  ·  Este queda «Mar (1)»");
        // De uno solo no se dice nada.
        d.keys("esc home f2");
        d.write("Mar");
        assert_eq!(status(&mut d), "4 elementos  ·  1 elegido  ·  0 KB");
    }

    #[test]
    fn lo_que_hay_abajo() {
        let mut d = full();
        let status = |d: &mut Desk| {
            let r = whole(d).status;
            lines(d, r).join("")
        };
        assert_eq!(status(&mut d), "6 elementos");
        d.key("home");
        assert_eq!(status(&mut d), "6 elementos  ·  1 elegido", "lo que ocupa una carpeta no se sabe");
        d.write("ac");
        assert_eq!(status(&mut d), "6 elementos  ·  1 elegido  ·  48 KB");
        d.key("shift+end");
        assert_eq!(status(&mut d), "6 elementos  ·  4 elegidos  ·  9,2 MB");
        d.key("ctrl+a");
        assert_eq!(status(&mut d), "6 elementos  ·  6 elegidos");
        d.key("ctrl+f");
        d.write("acta");
        assert_eq!(status(&mut d), "1 elemento  ·  1 elegido  ·  48 KB");
        d.b.here.spanish = false;
        assert_eq!(status(&mut d), "1 item  ·  1 selected  ·  48 KB");
        d.b.here.spanish = true;
        // En el inicio, solo lo elegido.
        d.go("");
        assert_eq!(status(&mut d), "");
        d.key("home");
        assert_eq!(status(&mut d), "1 elegido");
        (0..1234).for_each(|i| _ = d.files.insert(format!(r"C:\Users\yo\Pictures\{i}"), Thing::default()));
        d.go(r"C:\Users\yo\Pictures");
        assert_eq!(status(&mut d), "1.234 elementos");
        // Cómo se ve, con un clic.
        let r = whole(&d).status;
        assert_eq!(acts(&mut d, r), [Act::View(View::Icons(96)), Act::View(View::Rows)]);
        // Con el de ahora, puesto.
        let k = d.look;
        for (view, name) in [(View::Icons(96), "layout"), (View::Rows, "details")] {
            d.click(Act::View(view));
            let own = d.find(&Act::View(view)).unwrap();
            assert_eq!(boxes(&mut d, k.text.faded(0.1)).into_iter().filter(|b| r.meets(b)).collect::<Vec<_>>(), [own]);
            let all = read(&d.draw().0).1.into_iter().filter(|w| r.contains(w.at.x, w.at.y));
            let on: Vec<_> = all.filter(|w| w.color == k.ink()).map(|w| w.text).collect();
            assert_eq!(on, [name]);
        }
        // Sin nada que ver, tampoco hay cómo verlo.
        d.go(r"C:\Users\yo\ninguna");
        let view = |d: &mut Desk| (acts(d, r), signs(d, r).len(), status(d));
        assert_eq!(view(&mut d), (vec![], 2, String::new()));
    }

    /// De una carpeta a otra se tarda muy poco, pero ese poco se ve: mientras sigue a la vista la lista de antes, los
    /// botones y la cuenta de abajo siguen como estaban, en vez de apagarse y volver a encenderse.
    #[test]
    fn de_una_carpeta_a_otra_nada_parpadea() {
        let mut d = full();
        d.b.set_copied(&[], true);
        d.key("home");
        let seen = |d: &mut Desk| {
            let p = whole(d);
            let (words, signs) = read(&d.draw().0);
            let is_in = |at: &RectF| [p.tools, p.status].iter().any(|r| r.contains(at.x + 1.0, at.y + at.h / 2.0));
            let all = words.into_iter().chain(signs).filter(|w| is_in(&w.at)).map(|w| (w.text, w.color));
            (all.collect::<Vec<_>>(), boxes(d, d.look.text.faded(0.1)).into_iter().filter(is_in).collect::<Vec<_>>())
        };
        let before = seen(&mut d);
        d.slow = true;
        d.go(r"C:\Users\yo");
        assert_eq!(seen(&mut d), before);
        d.wait(0.05);
        assert_eq!(seen(&mut d), before);
        // Aunque no hagan nada: aún no se sabe qué hay.
        assert!(!d.b.can(&Act::Cut) && !d.b.can(&Act::Folder) && !d.b.can(&Act::View(View::Rows)));
        d.arrive();
        // Al inicio y a la vuelta, igual.
        for to in ["", TREE] {
            let before = seen(&mut d);
            d.go(to);
            assert_eq!(seen(&mut d), before, "{to}");
            d.arrive();
            assert_ne!(seen(&mut d), before, "{to}");
        }
        // Si tarda, ya no se ve lo de antes, y lo de los botones tampoco vale.
        d.go(r"C:\Users\yo");
        d.wait(0.1);
        let (tools, status) = (whole(&d).tools, whole(&d).status);
        // Lo que no es de ella, sí.
        let own = vec![Act::Menu(Menu::View), Act::Menu(Menu::More), Act::Facts];
        assert_eq!((acts(&mut d, tools), lines(&mut d, status)), (own, vec![]));
    }

    #[test]
    fn lo_que_se_lee_cuando_no_hay_nada_que_ver() {
        let mut d = full();
        let says = |d: &mut Desk| {
            let r = whole(d).list;
            let all = acts(d, r).into_iter().filter(|a| *a != Act::List).collect::<Vec<_>>();
            (lines(d, r).join(" "), all)
        };
        d.add(r"C:\vacía", "");
        d.go(r"C:\vacía");
        assert_eq!(says(&mut d), ("Esta carpeta está vacía.".into(), vec![]));
        d.key("ctrl+f");
        d.write("pan");
        assert_eq!(says(&mut d), (String::new(), vec![]));
        d.wait(0.3);
        assert_eq!(says(&mut d), ("Nada se llama «pan». Ver todo".into(), vec![Act::Unseek]));
        d.click(Act::Unseek);
        assert_eq!(says(&mut d).0, "Esta carpeta está vacía.");
        for (why, text, act) in [
            (
                Trouble::Missing,
                "«vacía» no está. Puede que se haya movido o que falte su unidad. Volver a mirar",
                Act::Again,
            ),
            (Trouble::Denied, "Windows no deja ver «vacía». Abrir con el de Windows", Act::Windows(r"C:\vacía".into())),
            (
                Trouble::Away,
                "No se llega a «vacía». Puede que el equipo esté apagado o que no haya red. Volver a mirar",
                Act::Again,
            ),
            (
                Trouble::Other("Error de datos.\r\n".into()),
                "No se puede abrir «vacía». Error de datos. Volver a mirar",
                Act::Again,
            ),
        ] {
            d.broken.insert(r"C:\vacía".into(), why.clone());
            d.go(r"D:\");
            d.go(r"C:\vacía");
            assert_eq!(says(&mut d), (text.into(), vec![act]), "{why:?}");
            d.go(r"D:\");
        }
    }

    #[test]
    fn mientras_se_busca_en_las_de_dentro() {
        let mut d = full();
        d.slow = true;
        let says = |d: &mut Desk| {
            let p = whole(d);
            (lines(d, p.list).join(" "), lines(d, p.status).join(""))
        };
        let is = |list: &str, status: &str| (list.to_string(), status.to_string());
        d.key("ctrl+f");
        d.write("pan");
        // Casi siempre se acaba antes de que se pueda leer nada.
        assert_eq!(says(&mut d), is("", "0 elementos"));
        d.wait(0.3);
        assert_eq!(says(&mut d), is("", "0 elementos"));
        d.wait(0.2);
        assert_eq!(says(&mut d), is("Buscando «pan»…", "0 elementos  ·  Buscando en las carpetas de dentro…"));
        d.b.here.spanish = false;
        assert_eq!(says(&mut d), is("Searching for “pan”…", "0 items  ·  Searching in subfolders…"));
        d.b.here.spanish = true;
        // Al acabar.
        d.seek();
        assert_eq!(says(&mut d), is("Nada se llama «pan». Ver todo", "0 elementos"));
        // Si va apareciendo algo, se sigue diciendo. Y si hay más de lo que cabe, también.
        d.key("ctrl+a");
        d.write("zz");
        d.wait(0.5);
        d.finds(&all(&[r"Facturas\zz"]), Stage::Going);
        d.key("enter");
        let found = "En las carpetas de dentro zz | Facturas | Archivo | 0 KB";
        let status = "1 elemento  ·  1 elegido  ·  0 KB  ·  ";
        assert_eq!(says(&mut d), is(found, &format!("{status}Buscando en las carpetas de dentro…")));
        d.finds(&[], Stage::Full);
        assert_eq!(says(&mut d), is(found, &format!("{status}Hay más en las carpetas de dentro")));
        d.b.here.spanish = false;
        let r = whole(&d).status;
        assert!(lines(&mut d, r)[0].ends_with("There is more in subfolders"));
        d.b.here.spanish = true;
        // De una carpeta a otra se queda lo que había hasta que se ve la otra.
        d.key("esc");
        assert_eq!(says(&mut d).1, "6 elementos");
    }

    /// Lo que tarda poco no parpadea.
    #[test]
    fn mientras_se_abre_una_que_tarda() {
        let mut d = full();
        d.slow = true;
        let before = list_says(&mut d);
        d.go(r"C:\Users\yo");
        assert_eq!(list_says(&mut d), before);
        d.wait(0.2);
        assert_eq!(list_says(&mut d), Vec::<String>::new());
        d.wait(0.3);
        assert_eq!(list_says(&mut d), ["Abriendo «yo»…"]);
        d.arrive();
        assert_eq!(list_says(&mut d).len(), 5);
    }

    #[test]
    fn los_avisos() {
        let mut d = full();
        let over = |d: &mut Desk| {
            let own = d.find(&Act::Hush);
            own.map(|r| (r, lines(d, r)))
        };
        assert!(over(&mut d).is_none());
        d.b.tell("Está en la Papelera".into(), Some(("Deshacer", Act::Undo)), d.now);
        d.b.deeds = Deeds::fake(["x", ""]);
        d.frozen = true;
        let (r, says) = over(&mut d).unwrap();
        assert_eq!(says, ["Está en la Papelera | Deshacer"]);
        assert!(is_above(&mut d, r));
        over_glass(&mut d);
        assert!(is_above(&mut d, r));
        let list = whole(&d).list;
        assert!(list.contains(r.x, r.y) && list.contains(r.right(), r.bottom()));
        assert!((r.x + r.w / 2.0 - list.x - list.w / 2.0).abs() < 1.0);
        let cap = d.find(&Act::Undo).unwrap();
        assert!(r.contains(cap.x, cap.y) && r.contains(cap.right(), cap.bottom()));
        // El texto llega hasta el botón, y no más.
        assert!(word(&mut d, "Está en la Papelera").at.right() <= cap.x);
        d.click(Act::Undo);
        assert!(over(&mut d).is_none());
        // Tres renglones como mucho.
        d.b.tell("palabra ".repeat(80), None, d.now);
        let (r, says) = over(&mut d).unwrap();
        assert_eq!((says.len(), r.h, says[2].ends_with('…')), (3, 76.0, true));
        d.click(Act::Hush);
        assert!(over(&mut d).is_none());
    }

    #[test]
    fn las_pistas_de_la_direccion() {
        let mut d = full();
        (0..12).for_each(|i| d.add(r"C:\uno", &format!("d{i}/")));
        d.key("ctrl+l");
        d.write(r"C:\uno\d");
        let p = whole(&d);
        let all = RectF::new(p.path.x, p.path.bottom(), p.path.w, 400.0);
        let hints = |d: &mut Desk| {
            let own = acts(d, all).into_iter().filter(|a| matches!(a, Act::Hint(_)));
            own.collect::<Vec<_>>()
        };
        assert_eq!(hints(&mut d), (0..HINTS).map(Act::Hint).collect::<Vec<_>>());
        d.key("down");
        let r = d.find(&Act::Hint(0)).unwrap();
        let accent = d.look.accent.faded(0.28);
        assert_eq!((boxes(&mut d, accent), word(&mut d, "d0").at.y), (vec![r], r.y));
        // Tapan lo de debajo: ahí no se pulsa otra cosa, tampoco en su borde.
        assert_eq!(d.on((r.x + 100.0, r.y + 5.0)), Some(Act::Hint(0)));
        let own = RectF::new(p.path.x, p.path.bottom() + 4.0, p.path.w, HINTS as f32 * CAP + 8.0);
        assert!(is_above(&mut d, own));
        over_glass(&mut d);
        assert!(is_above(&mut d, own));
        assert_eq!(d.on((own.x + 1.0, own.y + 1.0)), Some(Act::Hush));
        assert_eq!(d.on((own.right() - 1.0, own.bottom() - 1.0)), Some(Act::Hush));
        d.key("esc");
        assert_eq!(hints(&mut d), []);
    }

    // ---------------------------------------------------------------- cambiar un nombre

    #[test]
    fn el_campo_del_nombre() {
        let mut d = full();
        let line = |d: &Desk| name_line(&d.b, &whole(d), &d.kit());
        assert_eq!(line(&d), None);
        d.write("ac");
        d.key("f2");
        let (r, row) = (line(&d).unwrap(), d.find(&Act::Item(2)).unwrap());
        assert!(r.y > row.y && r.bottom() < row.bottom() && r.x == row.x + AFTER_SMALL, "{r:?} {row:?}");
        // Debajo no se lee el de antes.
        d.write("nuevo");
        let list = whole(&d).list;
        assert_eq!(lines(&mut d, list)[2], "Hoy, 8:00 | Archivo DOCX | 48 KB | nuevo.docx");
    }

    /// Al cambiar varios a la vez, los que se quedan como están van más apagados, y los que no valen, de otro color.
    #[test]
    fn los_demas_nombres_que_se_cambian() {
        let mut d = Desk::new(r"C:\uno", "IMG_1 IMG_2 VID_3 z");
        d.look = full().look;
        let k = d.look;
        let of = |d: &mut Desk, all: [&str; 3]| all.map(|name| word(d, name).color);
        for view in [View::Rows, View::Icons(48)] {
            d.act(Act::View(view));
            d.keys("end shift+home f2");
            assert_eq!(of(&mut d, ["IMG_2", "VID_3", "z"]), [k.text; 3]);
            d.keys("home delete delete delete");
            d.write("Foto");
            assert_eq!(of(&mut d, ["Foto_2", "VID_3", "z"]), [k.text, k.dim, k.dim]);
            d.key("esc");
            assert_eq!(of(&mut d, ["IMG_2", "VID_3", "z"]), [k.text; 3]);
        }
        let mut d = Desk::new(r"C:\uno", "a.md a.txt b");
        d.look = k;
        d.keys("home shift+down f2");
        d.write("con");
        assert_eq!([word(&mut d, "con.md").color, word(&mut d, "b").color], [k.danger, k.text]);
        // Con que cambie uno, ya se ve que los demás no.
        let mut two = Desk::new(r"C:\uno", "IMG_1 VID_3");
        two.look = k;
        two.keys("end shift+home f2 home delete delete delete");
        two.write("Foto");
        assert_eq!(word(&mut two, "VID_3").color, k.dim);
        // Uno solo no se marca.
        d.keys("esc home f2");
        assert_eq!([word(&mut d, "a.txt").color, word(&mut d, "b").color], [k.text; 2]);
    }

    /// Al mirar los demás, el que se escribe puede no verse entero. Entonces se lee como los otros.
    #[test]
    fn el_que_se_escribe_si_no_se_ve_el_campo() {
        let mut d = Desk::new(r"C:\uno", "");
        (10..90).for_each(|i| d.put(&format!(r"C:\uno\a{i}"), Thing::default()));
        d.arrive();
        d.keys("end shift+home f2");
        d.write("x#");
        let p = whole(&d);
        let field = |d: &Desk| name_line(&d.b, &whole(d), &d.kit());
        assert!(field(&d).is_some());
        word(&mut d, "x#");
        d.b.wheel(-0.1, 3.0, false, (p.list.x + 10.0, p.list.y + 10.0), &d.kit());
        d.step();
        assert_eq!(field(&d), None);
        word(&mut d, "x1");
    }

    /// Mientras se escribe un nombre, se ve lo que se escribe.
    #[test]
    fn el_campo_del_nombre_no_se_esconde() {
        let is_seen = |d: &Desk| name_line(&d.b, &whole(d), &d.kit()).is_some();
        // Al hacer la ventana más baja.
        let mut d = full();
        d.keys("end f2");
        assert!(is_seen(&d));
        d.room.1 = 300.0;
        d.step();
        assert!(is_seen(&d));
        // Ni con unos iconos que no caben enteros.
        d.key("esc");
        d.act(Act::View(View::Icons(256)));
        d.room = MIN;
        d.step();
        for key in ["home", "end"] {
            d.keys(key);
            d.key("f2");
            assert!(is_seen(&d), "{key}");
            d.key("esc");
        }
    }

    #[test]
    fn el_campo_del_nombre_de_un_icono() {
        let mut d = full();
        d.act(Act::View(View::Icons(48)));
        let list = whole(&d).list;
        for key in ["home", "end"] {
            d.keys(key);
            let i = d.b.tab().pick.focus().unwrap();
            let own = d.find(&Act::Item(i)).unwrap();
            d.key("f2");
            let r = name_line(&d.b, &whole(&d), &d.kit()).unwrap();
            assert!(r.w >= EDIT && r.x >= list.x && r.right() <= list.right(), "{key}: {r:?}");
            assert!(
                r.y > own.y + 48.0 && r.x < own.x + own.w / 2.0 && r.right() > own.x + own.w / 2.0,
                "{r:?} {own:?}"
            );
            d.key("esc");
        }
    }

    #[test]
    fn donde_esta_el_cursor_de_escribir() {
        let mut d = full();
        let at = |d: &mut Desk| {
            let kit = d.kit();
            caret(&mut d.b, &kit).map(|r| (r.x, r.y, r.h))
        };
        assert_eq!(at(&mut d), None);
        d.key("ctrl+f");
        d.write("ab");
        let r = whole(&d).seek;
        assert_eq!(at(&mut d), Some((r.x + 16.0, r.y, r.h)));
        d.key("ctrl+l");
        d.write("C");
        let r = whole(&d).address;
        assert_eq!(at(&mut d), Some((r.x + 8.0, r.y, r.h)));
        d.key("esc");
        d.keys("end f2");
        d.key("home");
        let r = name_line(&d.b, &whole(&d), &d.kit()).unwrap();
        assert_eq!(at(&mut d), Some((r.x, r.y, r.h)));
        // En una ventana en la que no cabe el nombre, tampoco.
        d.room.1 = HEAD + WAY + TOOLS + STATUS;
        assert_eq!(at(&mut d), None);
        d.key("esc");
        d.key("tab");
        assert_eq!((at(&mut d), matches!(d.b.focus, Focus::Side(_))), (None, true));
    }

    #[test]
    fn donde_sale_el_menu_de_la_tecla() {
        let mut d = full();
        let at = |d: &mut Desk| {
            let kit = d.kit();
            focused(&mut d.b, &kit)
        };
        let list = whole(&d).list;
        let corner = RectF::new(list.x, list.y, 0.0, 0.0);
        d.act(Act::Unpick);
        assert_eq!(at(&mut d), corner);
        // Debajo del nombre del último al que se ha ido o, si ese ya no está elegido, del primero que lo esté.
        let is_at = |d: &mut Desk, i: usize| {
            let (own, r) = (at(d), d.find(&Act::Item(i)).unwrap());
            assert!((own.x, own.y, own.h) == (r.x, r.y, r.h) && (40.0..r.w).contains(&own.w), "{i}: {own:?} {r:?}");
        };
        d.keys("home shift+down shift+down");
        is_at(&mut d, 2);
        d.key("ctrl+space");
        is_at(&mut d, 0);
        d.act(Act::View(View::Icons(64)));
        d.keys("home right");
        assert_eq!(at(&mut d), d.find(&Act::Item(1)).unwrap());
        d.act(Act::View(View::Rows));
        // Si no se ve, en la esquina; y si se ve a medias, lo que se vea.
        (0..100).for_each(|i| _ = d.files.insert(format!(r"{TREE}\z{i}"), Thing::default()));
        d.arrive();
        d.key("end");
        d.wait(1.0);
        assert!(at(&mut d).y > list.y + 100.0);
        d.b.wheel(1.0, 3.0, false, (list.x + 10.0, list.y + 10.0), &d.kit());
        d.wait(1.0);
        let r = at(&mut d);
        assert!(r == corner || r.bottom() <= list.bottom(), "{r:?}");
        d.b.wheel(100.0, 3.0, false, (list.x + 10.0, list.y + 10.0), &d.kit());
        d.wait(1.0);
        assert_eq!(at(&mut d), corner);
        // En el panel, en el sitio en el que se está. En un campo, en el cursor.
        d.key("tab");
        let Focus::Side(n) = d.b.focus else { panic!("{:?}", d.b.focus) };
        let own = d.b.spots()[n].act.clone();
        assert_eq!(Some(at(&mut d)), d.find(&own));
        d.key("ctrl+f");
        d.write("z");
        let r = whole(&d).seek;
        assert_eq!((at(&mut d).x, at(&mut d).y), (r.x + 8.0, r.y));
    }

    #[test]
    fn la_marca_de_la_barra() {
        let mut d = full();
        let mark = |d: &Desk| mark(&d.b.tab().roll, &whole(d).down, &d.kit());
        assert_eq!((mark(&d).area(), d.find(&Act::Bar)), (0.0, None), "cabe todo");
        (0..5000).for_each(|i| _ = d.files.insert(format!(r"{TREE}\z{i}"), Thing::default()));
        d.arrive();
        let down = whole(&d).down;
        // Por muchos que haya, se puede coger.
        assert_eq!((mark(&d).h, mark(&d).y), (brush::SHORT, down.y));
        d.key("end");
        d.wait(1.0);
        // La lista corre por píxeles enteros.
        assert!((mark(&d).bottom() - down.bottom()).abs() < 0.2, "{:?}", mark(&d));
        assert_eq!(d.find(&Act::Bar), Some(down));
    }
}
