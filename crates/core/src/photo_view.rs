//! Lo que el visor pone alrededor de la foto: los botones, su nombre a pantalla completa y los
//! avisos. En puntos. La foto no se dibuja aquí.

use crate::command::Command;
use crate::menu::Item;
use crate::panels::{Look, glyph};
use crate::photo::{Go, MOST};
use crate::ui::{Align, Color, Font, Measure, RectF, Scene};

/// Detrás de lo transparente: se distinguen en él tanto lo blanco como lo negro.
pub const SHEER: Color = Color { r: 0x76, g: 0x76, b: 0x76, a: 255 };

/// Lo que se puede pedir. Los botones responden con [`Command::Pick`] y su posición en la lista
/// que devuelve [`draw`], y el menú con la suya.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// El hueco entre los botones: que no se agarre la foto por él.
    Nothing,
    Go(Go),
    Larger,
    Smaller,
    /// Entera, punto por punto, o de lo uno a lo otro.
    Fit,
    Actual,
    Other,
    Right,
    Left,
    Full,
    Menu,
    Choose,
    With,
    Folder,
    Copy,
    Print,
    Wallpaper,
    Delete,
}

/// Por qué no se ve la foto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No se ha pedido ninguna.
    Empty,
    Gone,
    Denied,
    /// Windows no trae con qué abrirla.
    Unknown,
    Broken,
    Huge,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub name: String,
    /// Cuál es, contando desde uno, y cuántas hay en la carpeta.
    pub place: Option<(usize, usize)>,
    /// El aumento, si ya se ve.
    pub zoom: Option<f32>,
    /// Se ve entera.
    pub fits: bool,
    pub full: bool,
    /// Los botones están a la vista.
    pub bar: bool,
    /// Tarda en abrirse.
    pub slow: bool,
    pub trouble: Option<Trouble>,
    /// Lo que acaba de pasar, como que se ha copiado.
    pub note: String,
    pub spanish: bool,
}

impl Shown {
    fn say(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.spanish { es } else { en }
    }
    /// «12 de 148», si hay más de una.
    fn position(&self) -> Option<String> {
        let (n, all) = self.place.filter(|p| p.1 > 1)?;
        Some(format!("{n} {} {all}", self.say("de", "of")))
    }
    /// Hay un archivo, aunque no se pueda ver.
    fn has_file(&self) -> bool {
        !matches!(self.trouble, Some(Trouble::Empty | Trouble::Gone))
    }
}

/// El título de la ventana.
pub fn title(s: &Shown) -> String {
    if s.name.is_empty() {
        return s.say("Fotos", "Photos").into();
    }
    [Some(s.name.clone()), s.position()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn share(zoom: f32, spanish: bool) -> String {
    let n = (zoom * 100.0).round();
    let n = if n < 1.0 { "<1".into() } else { format!("{n:.0}") };
    n + if spanish { " %" } else { "%" }
}

const HIGH: f32 = 48.0;
const BUTTON: f32 = 40.0;
const PAD: f32 = 4.0;
/// Entre un grupo de botones y otro, con su raya en medio.
const APART: f32 = 9.0;
/// De los botones al borde de la ventana.
const MARGIN: f32 = 16.0;

struct Button {
    act: Act,
    icon: &'static str,
    w: f32,
    /// Hace algo ahora mismo.
    on: bool,
    group: u8,
    /// En una ventana estrecha se quitan primero los de número más alto.
    rank: u8,
}

fn buttons(s: &Shown, room: f32) -> Vec<Button> {
    let button = |group, rank, icon, act, on| Button { act, icon, w: BUTTON, on, group, rank };
    let seen = s.zoom.is_some();
    let (first, last) = s.place.map_or((true, true), |(n, all)| (n <= 1, n >= all));
    let step = |icon, act, on| Button { w: 34.0, ..button(1, 4, icon, act, on) };
    let mut all = vec![
        button(0, 0, "back", Act::Go(Go::Previous), !first),
        button(0, 0, "forward", Act::Go(Go::Next), !last),
        step("minus", Act::Smaller, seen && !s.fits),
        Button { w: 60.0, ..button(1, 2, "", Act::Other, seen) },
        step("add", Act::Larger, s.zoom.is_some_and(|z| z < MOST * 0.999)),
        button(2, 3, "turn", Act::Right, seen),
        button(2, 2, if s.full { "restore" } else { "full" }, Act::Full, true),
        button(2, 1, "delete", Act::Delete, s.has_file()),
        button(2, 0, "more", Act::Menu, true),
    ];
    for rank in (0..4).rev() {
        if long(&all) <= room {
            break;
        }
        all.retain(|b| b.rank <= rank);
    }
    all
}

fn long(all: &[Button]) -> f32 {
    let groups = all.windows(2).filter(|b| b[0].group != b[1].group).count();
    2.0 * PAD + all.iter().map(|b| b.w).sum::<f32>() + APART * groups as f32
}

/// Un fondo que se distingue sobre una foto clara y sobre una oscura.
fn card(s: &mut Scene, r: RectF, k: &Look) {
    let radius = r.h.min(HIGH) / 2.0;
    s.rect(r, radius, Color { a: 240, ..k.background });
    s.edge(r, radius, 1.0, k.text.shades([0.16; 4]));
}

pub fn draw(s: &Shown, room: (f32, f32), k: &Look, m: &dyn Measure) -> (Scene, Vec<Act>) {
    let (mut out, mut acts) = (Scene::default(), vec![]);
    let top = room.1 - MARGIN - HIGH;
    if s.bar {
        let all = buttons(s, room.0 - MARGIN);
        let w = long(&all);
        let bar = RectF::new(((room.0 - w) / 2.0).round(), top, w, HIGH);
        out.area(bar, Command::Pick(0));
        acts.push(Act::Nothing);
        card(&mut out, bar, k);
        let mut x = bar.x + PAD;
        for (i, b) in all.iter().enumerate() {
            if i > 0 && all[i - 1].group != b.group {
                out.rect(RectF::new(x + (APART - 1.0) / 2.0, top + 14.0, 1.0, HIGH - 28.0), 0.0, k.text.faded(0.14));
                x += APART;
            }
            let r = RectF::new(x, top + PAD, b.w, HIGH - 2.0 * PAD);
            x += b.w;
            if b.on {
                pick(&mut out, &mut acts, r, r.w.min(r.h) / 2.0, b.act);
            }
            let color = if b.on { k.text } else { k.text.faded(0.3) };
            if b.act == Act::Other {
                let text = s.zoom.map_or("–".into(), |z| share(z, s.spanish));
                out.text(r, text, &k.font(13.0, 500), color, Align::Center);
            } else {
                out.text(r, glyph(b.icon), &k.symbols(if b.w < BUTTON { 12.0 } else { 15.0 }), color, Align::Center);
            }
        }
    }
    let above = (top - 44.0).max(0.0);
    if !s.note.is_empty() {
        let font = k.font(13.0, 400);
        let r = middle(room.0, above, m.text(&s.note, &font).0 + 32.0);
        card(&mut out, r, k);
        out.text(r, s.note.clone(), &font, k.text, Align::Center);
    } else if s.bar && s.full && !s.name.is_empty() {
        name(&mut out, s, room.0, above, k, m);
    }
    // A pantalla completa el fondo es negro, sea cual sea el tema.
    let white = Color { r: 255, g: 255, b: 255, a: 255 };
    let (text, dim) = if s.full { (white, white.faded(0.65)) } else { (k.text, k.dim) };
    if let Some(t) = s.trouble {
        message(&mut out, &mut acts, s, t, (room.0, top), (text, dim), k, m);
    } else if s.slow {
        let (text, font) = (s.say("Abriendo…", "Opening…"), k.font(13.0, 400));
        let w = (m.text(text, &font).0 + 4.0).ceil().min(room.0);
        let r = RectF::new(((room.0 - w) / 2.0).round(), (room.1 / 2.0 - 12.0).round(), w, 24.0);
        out.text(r, text, &font, dim, Align::Center);
    }
    (out, acts)
}

fn pick(s: &mut Scene, acts: &mut Vec<Act>, r: RectF, radius: f32, act: Act) {
    s.click(r, radius, Command::Pick(acts.len()));
    acts.push(act);
}

/// El sitio de un letrero encima de los botones.
fn middle(room: f32, y: f32, w: f32) -> RectF {
    let w = w.min(room - MARGIN).ceil();
    RectF::new(((room - w) / 2.0).round(), y, w, 34.0)
}

/// Cuál es, para cuando no hay título de ventana. Junto a los botones y no arriba: así todo lo
/// que se dibuja es un trozo pequeño de la pantalla.
fn name(out: &mut Scene, s: &Shown, room: f32, y: f32, k: &Look, m: &dyn Measure) {
    let (strong, plain) = (k.font(13.0, 600), k.font(13.0, 400));
    let place = s.position().unwrap_or_default();
    let side = if place.is_empty() { 0.0 } else { m.text(&place, &plain).0 + 12.0 };
    let r = middle(room, y, m.text(&s.name, &strong).0 + side + 34.0);
    card(out, r, k);
    let line = RectF::new(r.x + 16.0, r.y, r.w - 32.0, r.h);
    out.text(RectF { w: (line.w - side).max(0.0), ..line }, s.name.clone(), &strong, k.text, Align::Left);
    if !place.is_empty() {
        out.text(line, place, &plain, k.dim, Align::Right);
    }
}

/// Parte un texto en renglones que quepan.
fn lines(text: &str, font: &Font, w: f32, m: &dyn Measure) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for word in text.split(' ') {
        match all.last_mut() {
            Some(l) if m.text(&format!("{l} {word}"), font).0 <= w => *l = format!("{l} {word}"),
            _ => all.push(word.into()),
        }
    }
    all
}

/// Por qué no se ve, en el centro, y qué se puede hacer.
#[expect(clippy::too_many_arguments)]
fn message(
    out: &mut Scene,
    acts: &mut Vec<Act>,
    s: &Shown,
    t: Trouble,
    room: (f32, f32),
    (text, dim): (Color, Color),
    k: &Look,
    m: &dyn Measure,
) {
    let with = Some((s.say("Abrir con…", "Open with…"), Act::With));
    let (icon, title, detail, button) = match t {
        Trouble::Empty => (
            "photo",
            s.say("No hay ninguna foto abierta", "No photo is open"),
            s.say("Elige una, o suéltala aquí.", "Choose one, or drop it here."),
            Some((s.say("Abrir una foto…", "Open a photo…"), Act::Choose)),
        ),
        Trouble::Gone => (
            "hide",
            s.say("La foto ya no está", "The photo is gone"),
            s.say("La han movido, borrado o cambiado de nombre.", "It was moved, deleted or renamed."),
            None,
        ),
        Trouble::Denied => (
            "lock",
            s.say("No se puede leer", "It can’t be read"),
            s.say("Tu cuenta no tiene permiso, o la usa otro programa.", "No permission, or another app is using it."),
            None,
        ),
        Trouble::Unknown => (
            "file",
            s.say("Windows no sabe abrir este archivo", "Windows can’t open this file"),
            s.say(
                "Puede que falte una extensión de la tienda de Microsoft.",
                "An extension from the Microsoft Store may be missing.",
            ),
            with,
        ),
        Trouble::Broken => (
            "file",
            s.say("El archivo está dañado", "The file is damaged"),
            s.say("O no es una foto, aunque su nombre lo diga.", "Or it isn’t a photo, whatever its name says."),
            with,
        ),
        Trouble::Huge => (
            "photo",
            s.say("Es demasiado grande", "It’s too large"),
            s.say("Tiene más de 250 millones de píxeles.", "It has more than 250 million pixels."),
            with,
        ),
    };
    let w = (room.0 - 2.0 * MARGIN).clamp(0.0, 460.0);
    let x = ((room.0 - w) / 2.0).round();
    let (strong, plain) = (k.font(17.0, 600), k.font(13.0, 400));
    let (title, detail) = (lines(title, &strong, w, m), lines(detail, &plain, w, m));
    let (tall, short) = (24.0, 19.0);
    let words = tall * title.len() as f32 + 6.0 + short * detail.len() as f32;
    let foot = if button.is_some() { 18.0 + 36.0 } else { 0.0 };
    // En una ventana baja, sin el símbolo.
    let head = if words + foot + 60.0 <= room.1 { 60.0 } else { 0.0 };
    let mut y = ((room.1 - words - foot - head) / 2.0).max(0.0).round();
    if head > 0.0 {
        out.text(RectF::new(x, y, w, 46.0), glyph(icon), &k.symbols(38.0), dim, Align::Center);
        y += head;
    }
    for l in title {
        out.text(RectF::new(x, y, w, tall), l, &strong, text, Align::Center);
        y += tall;
    }
    y += 6.0;
    for l in detail {
        out.text(RectF::new(x, y, w, short), l, &plain, dim, Align::Center);
        y += short;
    }
    if let Some((label, act)) = button {
        let font = k.font(13.0, 500);
        let bw = (m.text(label, &font).0 + 36.0).min(w).ceil();
        let r = RectF::new(((room.0 - bw) / 2.0).round(), y + 18.0, bw, 36.0);
        pick(out, acts, r, 8.0, act);
        out.rect(r, 8.0, text.faded(0.1));
        out.text(r, label, &font, text, Align::Center);
    }
}

pub fn menu(s: &Shown) -> (Vec<Item<usize>>, Vec<Act>) {
    let mut acts = vec![];
    let mut item = |icon, es, en, act, keys: (&str, &str)| {
        acts.push(act);
        Item::new(icon, s.say(es, en), acts.len() - 1).keys(if s.spanish { keys.0 } else { keys.1 })
    };
    let mut all = vec![];
    if s.has_file() {
        all.push(item("copy", "Copiar", "Copy", Act::Copy, ("Ctrl+C", "Ctrl+C")));
        all.push(item("folder", "Abrir su carpeta", "Open its folder", Act::Folder, ("Alt+Intro", "Alt+Enter")));
        all.push(item("new", "Abrir con…", "Open with…", Act::With, ("", "")));
    } else {
        all.push(item("photo", "Abrir una foto…", "Open a photo…", Act::Choose, ("Ctrl+O", "Ctrl+O")));
    }
    all.push(Item::line());
    if let Some(zoom) = s.zoom {
        all.push(item("photo", "Ver entera", "Fit to window", Act::Fit, ("0", "0")).only_if(!s.fits));
        all.push(item("search", "Tamaño real", "Actual size", Act::Actual, ("1", "1")).only_if(zoom != 1.0));
        all.push(item("turn", "Girar a la derecha", "Rotate right", Act::Right, ("R", "R")));
        all.push(item("undo", "Girar a la izquierda", "Rotate left", Act::Left, ("Mayús+R", "Shift+R")));
        all.push(Item::line());
    }
    all.push(if s.full {
        item("restore", "Salir de pantalla completa", "Exit full screen", Act::Full, ("F11", "F11"))
    } else {
        item("full", "Pantalla completa", "Full screen", Act::Full, ("F11", "F11"))
    });
    if s.zoom.is_some() {
        all.push(item("print", "Imprimir…", "Print…", Act::Print, ("Ctrl+P", "Ctrl+P")));
        all.push(item("desktop", "Poner de fondo de escritorio", "Set as wallpaper", Act::Wallpaper, ("", "")));
    }
    all.push(Item::line());
    if s.has_file() {
        all.push(item("delete", "Eliminar", "Delete", Act::Delete, ("Supr", "Del")).danger());
    }
    (all, acts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Does;
    use crate::panels::tests::{Mono, inside, look};
    use crate::ui::{Op, extent};

    const ROOM: (f32, f32) = (900.0, 600.0);
    const ALL: [Trouble; 6] =
        [Trouble::Empty, Trouble::Gone, Trouble::Denied, Trouble::Unknown, Trouble::Broken, Trouble::Huge];

    fn shown() -> Shown {
        Shown {
            name: "IMG_2031.jpg".into(),
            place: Some((12, 148)),
            zoom: Some(0.273),
            fits: true,
            bar: true,
            spanish: true,
            ..Shown::default()
        }
    }
    fn texts(s: &Scene) -> String {
        let text = |o: &Op| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None };
        s.ops.iter().filter_map(text).collect::<Vec<_>>().join("|")
    }
    /// Lo que hace un clic en cada sitio, de izquierda a derecha.
    fn buttons(s: &Scene, acts: &[Act]) -> Vec<(RectF, Act)> {
        let act = |c: &Command| if let Command::Pick(n) = c { acts[*n] } else { panic!("{c:?}") };
        let all = s.hits.iter().map(|h| (h.rect, act(&h.command)));
        let mut all: Vec<_> = all.filter(|(_, a)| *a != Act::Nothing).collect();
        all.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        all
    }
    fn acts(s: &Shown, room: (f32, f32)) -> Vec<Act> {
        let (scene, acts) = draw(s, room, &look(), &Mono);
        inside(room, &scene);
        buttons(&scene, &acts).into_iter().map(|b| b.1).collect()
    }

    #[test]
    fn con_sitio_salen_todos_los_botones() {
        let all = [
            Act::Go(Go::Previous),
            Act::Go(Go::Next),
            Act::Smaller,
            Act::Other,
            Act::Larger,
            Act::Right,
            Act::Full,
            Act::Delete,
            Act::Menu,
        ];
        assert_eq!(acts(&Shown { fits: false, ..shown() }, ROOM), all);
        // Entera no se puede encoger más, y al máximo no se puede ampliar.
        assert!(!acts(&shown(), ROOM).contains(&Act::Smaller));
        assert!(!acts(&Shown { zoom: Some(16.0), fits: false, ..shown() }, ROOM).contains(&Act::Larger));
    }

    #[test]
    fn caben_en_cualquier_ventana_sin_pisarse() {
        for w in [160.0, 220.0, 300.0, 360.0, 420.0, 900.0, 3840.0] {
            for full in [false, true] {
                let s = Shown { full, fits: false, name: "Un nombre larguísimo ".repeat(12), ..shown() };
                let room = (w, 300.0);
                let (scene, list) = draw(&s, room, &look(), &Mono);
                inside(room, &scene);
                let all = buttons(&scene, &list);
                assert!(all.windows(2).all(|b| b[0].0.right() <= b[1].0.x + 0.01), "{w}: {all:?}");
                let has = |a| all.iter().any(|b| b.1 == a);
                assert!(has(Act::Go(Go::Next)) && has(Act::Go(Go::Previous)) && has(Act::Menu), "{w}");
                // Entre los botones no se agarra la foto.
                let bar = scene.hits.iter().find(|h| h.command == Command::Pick(0)).unwrap();
                assert!(list[0] == Act::Nothing && !bar.glows);
                assert!(all.iter().all(|b| bar.rect.union(&b.0) == bar.rect), "{w}");
            }
        }
    }

    #[test]
    fn en_las_puntas_no_hay_mas_alla() {
        let of = |place| acts(&Shown { place: Some(place), ..shown() }, ROOM);
        assert!(!of((1, 3)).contains(&Act::Go(Go::Previous)) && of((1, 3)).contains(&Act::Go(Go::Next)));
        assert!(of((3, 3)).contains(&Act::Go(Go::Previous)) && !of((3, 3)).contains(&Act::Go(Go::Next)));
        // El botón sigue en su sitio, apagado: los demás no se mueven al llegar al final.
        let at = |place| {
            let (s, a) = draw(&Shown { place: Some(place), ..shown() }, ROOM, &look(), &Mono);
            buttons(&s, &a).into_iter().find(|b| b.1 == Act::Menu).unwrap().0
        };
        assert_eq!(at((1, 1)), at((2, 3)));
    }

    /// Sin nada que dibujar no hace falta ni memoria para ello.
    #[test]
    fn con_el_puntero_quieto_solo_queda_la_foto() {
        for full in [false, true] {
            let (s, a) = draw(&Shown { bar: false, full, ..shown() }, ROOM, &look(), &Mono);
            assert!(s.ops.is_empty() && s.hits.is_empty() && a.is_empty());
        }
    }

    #[test]
    fn a_pantalla_completa_dice_cual_es() {
        let text = |full| texts(&draw(&Shown { full, ..shown() }, ROOM, &look(), &Mono).0);
        assert!(text(true).contains("IMG_2031.jpg") && text(true).contains("12 de 148"), "{}", text(true));
        assert!(!text(false).contains("IMG_2031.jpg"), "ya está en el título");
        assert_eq!(title(&shown()), "IMG_2031.jpg · 12 de 148");
        assert_eq!(title(&Shown { spanish: false, ..shown() }), "IMG_2031.jpg · 12 of 148");
        assert_eq!(title(&Shown { place: Some((1, 1)), ..shown() }), "IMG_2031.jpg");
        assert_eq!(title(&Shown { spanish: true, ..Shown::default() }), "Fotos");
    }

    /// Todo va junto abajo: lo que haya que dibujar y guardar es un trozo pequeño de la pantalla.
    #[test]
    fn lo_que_se_dibuja_ocupa_poco() {
        let room = (1920.0, 1080.0);
        for full in [false, true] {
            for note in ["", "Copiada"] {
                let s = Shown { full, note: note.into(), ..shown() };
                let all = extent(&draw(&s, room, &look(), &Mono).0.ops).unwrap();
                assert!(all.w < 480.0 && all.h < 110.0, "{all:?}");
                assert!(all.bottom() < room.1 && all.x > 0.0);
            }
        }
        // El aviso sale en el sitio del nombre, no encima de él.
        let s = Shown { full: true, note: "Copiada".into(), ..shown() };
        let text = texts(&draw(&s, room, &look(), &Mono).0);
        assert!(text.contains("Copiada") && !text.contains("IMG_2031.jpg"), "{text}");
    }

    #[test]
    fn el_aumento_se_lee_de_un_vistazo() {
        let of = |zoom, spanish| texts(&draw(&Shown { zoom: Some(zoom), spanish, ..shown() }, ROOM, &look(), &Mono).0);
        for (zoom, text) in [(0.273, "27 %"), (1.0, "100 %"), (15.996, "1600 %"), (0.004, "<1 %")] {
            assert!(of(zoom, true).split('|').any(|t| t == text), "{}", of(zoom, true));
        }
        assert!(of(0.273, false).split('|').any(|t| t == "27%"));
    }

    #[test]
    fn si_no_se_ve_dice_por_que_y_que_hacer() {
        let mut seen = vec![];
        for trouble in ALL {
            for spanish in [true, false] {
                for room in [(300.0, 240.0), ROOM] {
                    let s = Shown { trouble: Some(trouble), zoom: None, bar: false, spanish, ..shown() };
                    let (scene, list) = draw(&s, room, &look(), &Mono);
                    inside(room, &scene);
                    let text = texts(&scene);
                    if room == ROOM {
                        assert!(!seen.contains(&text), "{text}");
                        seen.push(text);
                    }
                    let does: Vec<Act> = buttons(&scene, &list).into_iter().map(|b| b.1).collect();
                    let can = match trouble {
                        Trouble::Empty => vec![Act::Choose],
                        Trouble::Unknown | Trouble::Broken | Trouble::Huge => vec![Act::With],
                        Trouble::Gone | Trouble::Denied => vec![],
                    };
                    assert_eq!(does, can, "{trouble:?}");
                }
            }
            // Y no deja hacer lo que no puede hacer.
            let s = Shown { trouble: Some(trouble), zoom: None, ..shown() };
            let does = acts(&s, ROOM);
            assert!(does.contains(&Act::Go(Go::Next)) && !does.contains(&Act::Right) && !does.contains(&Act::Other));
            assert_eq!(does.contains(&Act::Delete), !matches!(trouble, Trouble::Empty | Trouble::Gone), "{trouble:?}");
        }
    }

    #[test]
    fn si_tarda_lo_dice_y_lo_que_pasa_tambien() {
        let s = Shown { slow: true, zoom: None, bar: false, ..shown() };
        assert_eq!(texts(&draw(&s, ROOM, &look(), &Mono).0), "Abriendo…");
        let s = Shown { note: "Copiada".into(), bar: false, ..shown() };
        assert_eq!(texts(&draw(&s, ROOM, &look(), &Mono).0), "Copiada");
        // Con los botones a la vista no los tapa.
        let (scene, a) = draw(&Shown { note: "Copiada".into(), ..shown() }, ROOM, &look(), &Mono);
        inside(ROOM, &scene);
        let note = scene.ops.iter().find_map(|o| match o {
            Op::Text { text, rect, .. } if text == "Copiada" => Some(*rect),
            _ => None,
        });
        assert!(buttons(&scene, &a).iter().all(|b| !b.0.meets(&note.unwrap())));
    }

    fn usable(s: &Shown) -> Vec<Act> {
        let (items, acts) = menu(s);
        let act = |i: &Item<usize>| if let Does::Act(n) = i.does { Some(acts[n]) } else { None };
        items.iter().filter_map(act).collect()
    }

    #[test]
    fn el_menu_ofrece_lo_que_se_puede_hacer() {
        let all = usable(&Shown { fits: false, zoom: Some(0.5), ..shown() });
        for a in [
            Act::Copy,
            Act::Folder,
            Act::With,
            Act::Fit,
            Act::Actual,
            Act::Right,
            Act::Left,
            Act::Full,
            Act::Print,
            Act::Wallpaper,
            Act::Delete,
        ] {
            assert_eq!(all.iter().filter(|b| **b == a).count(), 1, "{a:?}");
        }
        assert!(!usable(&shown()).contains(&Act::Fit), "ya se ve entera");
        assert!(!usable(&Shown { zoom: Some(1.0), ..shown() }).contains(&Act::Actual), "ya está al 100 %");
        // Una que no se puede ver todavía se puede abrir con otro programa, borrar o buscar.
        let s = Shown { trouble: Some(Trouble::Unknown), zoom: None, ..shown() };
        assert_eq!(usable(&s), [Act::Copy, Act::Folder, Act::With, Act::Full, Act::Delete]);
        let s = Shown { trouble: Some(Trouble::Empty), spanish: true, ..Shown::default() };
        assert_eq!(usable(&s), [Act::Choose, Act::Full]);
        // Los atajos y los nombres, en los dos idiomas.
        let text = |spanish, full| {
            let (items, _) = menu(&Shown { spanish, full, ..shown() });
            items.into_iter().map(|i| i.text + " " + &i.keys).collect::<Vec<_>>().join("|")
        };
        assert!(text(true, false).contains("Eliminar Supr") && text(false, false).contains("Delete Del"));
        assert!(text(true, true).contains("Salir de pantalla completa") && !text(true, false).contains("Salir"));
    }
}
