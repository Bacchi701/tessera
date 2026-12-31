//! El explorador de archivos: el panel de detalles. Se ve a la derecha, con la foto, el nombre y los datos de lo elegido
//! o, sin nada elegido, de la carpeta. Lo que Windows sabe de un archivo lo da [`crate::browse::Art::facts`].

use crate::browse::{Browse, Drive, Kit, Large, Piece};
use crate::browse_menu::{Act, by_name};
use crate::browse_peek::{CALM, SLOW, STEADY, STILL};
use crate::browse_peek_view::{middle, tally};
use crate::browse_view::{Parts, bar, face, folder, free, mark, piece, rim, used, when};
use crate::brush::Brush;
use crate::disk_view::amount;
use crate::folder::{AWAY, By, Kind, is_seen, turns};
use crate::notes_view::grouped;
use crate::photo_view::SHEER;
use crate::roll::Roll;
use crate::route;
use crate::tab::Place;
use crate::ui::{Align, Color, Font, Op, RectF, Scroll, rows};
use serde::{Deserialize, Serialize};

/// A cuánto de las orillas va todo, y lo que hay entre una cosa y otra.
const SIDE: f32 = 14.0;
const APART: f32 = 10.0;
/// Lo que mide un renglón del nombre y uno de los datos, y lo que se separan estos.
const TITLE: f32 = 20.0;
const LINE: f32 = 18.0;
const GAP: f32 = 4.0;
/// Lo que ocupa a lo ancho lo que es cada dato, de 0 a 1.
const LABEL: f32 = 0.42;
/// Lo que puede medir de alto el hueco de la imagen, y el lado de los iconos que van en él.
const HIGH: (f32, f32) = (48.0, 240.0);
const ICONS: [f32; 2] = [48.0, 96.0];

/// Algo que sabe Windows de un archivo: lo que es, como lo llama él por dentro y en la lengua de la persona, y lo que dice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub key: String,
    pub name: String,
    pub text: String,
}

/// Lo que ya se sabe por la lista.
const OURS: [&str; 8] = [
    "System.Size",
    "System.DateModified",
    "System.DateCreated",
    "System.ItemType",
    "System.ItemTypeText",
    "System.OfflineAvailability",
    "System.OfflineStatus",
    "System.StorageProviderState",
];
/// Lo que mide una foto, lo ancho y lo alto de un vídeo, y lo que dura.
const SIZE: &str = "System.Image.Dimensions";
const FRAME: [&str; 2] = ["System.Video.FrameWidth", "System.Video.FrameHeight"];
const LONG: &str = "System.Media.Duration";
/// Cuántos se enseñan, y cuántas letras de cada uno.
const MANY: usize = 40;
const LETTERS: usize = 300;

/// De todo lo que cuenta Windows de un archivo, lo que se puede leer y no se sabe ya.
pub fn tidy(all: Vec<Fact>) -> Vec<Fact> {
    let plain = |text: &str| {
        let own = text.chars().filter(|c| !turns(*c) && !matches!(c, '\u{200E}' | '\u{200F}'));
        let own: String = own.map(|c| if c.is_control() { ' ' } else { c }).collect();
        own.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LETTERS).collect::<String>()
    };
    let mut out: Vec<Fact> = vec![];
    for own in all {
        let own = Fact { key: plain(&own.key), name: plain(&own.name), text: plain(&own.text) };
        let is_known = OURS.contains(&own.key.as_str()) || out.iter().any(|o| o.key == own.key);
        if !is_known && !own.name.is_empty() && !own.text.is_empty() {
            out.push(own);
        }
    }
    out.truncate(MANY);
    out
}

fn get<'a>(all: &'a [Fact], key: &str) -> Option<&'a str> {
    all.iter().find(|own| own.key == key).map(|own| own.text.as_str())
}

/// Lo que mide a lo ancho y a lo alto una foto o un vídeo.
pub(crate) fn measures(all: &[Fact]) -> Option<String> {
    let frame = || Some(format!("{} × {}", get(all, FRAME[0])?, get(all, FRAME[1])?));
    get(all, SIZE).map(|own| own.replace(" x ", " × ")).or_else(frame)
}

/// Lo que dura.
pub(crate) fn lasts(all: &[Fact]) -> Option<&str> {
    get(all, LONG)
}

/// El panel: por dónde va, y desde cuándo se ve lo que se ve en él.
#[derive(Default)]
pub(crate) struct Facts {
    pub roll: Roll,
    /// Lo que se ve: su ruta, cuándo cambió y lo que ocupa. Nada, si son varios.
    of: Option<(String, i64, u64)>,
    /// Cuándo se ha empezado a ver, y cuándo se puede pedir lo suyo.
    since: Option<f64>,
    at: f64,
    /// Lo más que puede medir su imagen y, si ha cambiado, desde cuándo es eso.
    hall: (u32, u32),
    steady: Option<f64>,
}

/// Lo que se lee: cómo se llama, lo que hay ocupado si es una unidad, y lo que es cada dato con lo que dice.
struct Told {
    title: String,
    used: Option<f32>,
    rows: Vec<(String, String)>,
}

/// Todo, partido en renglones y cada uno en su sitio, contando desde arriba.
#[derive(Default)]
struct Sheet {
    texts: Vec<(RectF, String, Font, Color)>,
    used: Option<(RectF, f32)>,
    long: f32,
}

/// El hueco de la imagen, contando desde la esquina del panel. No depende de lo que se vea: así el nombre no se mueve.
fn hole(p: &Parts) -> RectF {
    let wide = p.facts.w - 2.0 * SIDE;
    let high = (wide * 0.75).min(HIGH.1).min(p.facts.h / 2.0).max(HIGH.0);
    RectF::new(SIDE, SIDE, wide, high.floor())
}

/// Lo mismo, en píxeles.
fn hall(p: &Parts, kit: &Kit) -> (u32, u32) {
    let r = hole(p);
    ((r.w * kit.scale) as u32, (r.h * kit.scale) as u32)
}

impl Browse {
    /// El único elegido.
    fn alone(&self) -> Option<usize> {
        self.these().next().filter(|_| self.many() == 1)
    }

    /// Ya se puede pedir lo de lo que se ve: no se está pasando deprisa a otros, ni hay nada delante.
    fn is_calm(&self, now: f64) -> bool {
        self.seen().is_none() && now >= self.facts.at
    }

    /// Lo que se lee de lo que sabe Windows de un archivo.
    fn more(&self, i: usize, kit: &Kit) -> Vec<(String, String)> {
        let all = kit.art.facts(&piece(self, i, 0.0), self.is_calm(kit.now)).unwrap_or_default();
        let both = measures(&all);
        let own = |own: &Fact| match (own.key.as_str(), &both) {
            (SIZE, Some(both)) => Some((own.name.clone(), both.clone())),
            (key, Some(both)) if key == FRAME[0] => Some((self.say("Dimensiones", "Dimensions").into(), both.clone())),
            (key, Some(_)) if key == FRAME[1] => None,
            _ => Some((own.name.clone(), own.text.clone())),
        };
        all.iter().filter_map(own).collect()
    }

    /// Mira si lo que se ve en el panel ya es otro. Si se va deprisa, lo suyo no se pide hasta que no se para.
    pub(crate) fn mind_facts(&mut self, p: &Parts, kit: &Kit) {
        if p.facts.w == 0.0 {
            self.facts = Facts::default();
            return;
        }
        let folder = || self.tab().source().path().filter(|_| self.many() == 0).map(|path| (path.to_string(), 0, 0));
        let of = self.alone().and_then(|i| self.identity(i)).or_else(folder);
        let (f, now, hall) = (&mut self.facts, kit.now, hall(p, kit));
        if f.hall != hall {
            (f.hall, f.steady) = (hall, f.since.map(|_| now));
        }
        if f.since.is_some() && f.of == of {
            return;
        }
        if f.of.as_ref().map(|own| &own.0) != of.as_ref().map(|own| &own.0) {
            f.roll = Roll::default();
        }
        f.at = if f.since.is_none_or(|since| now - since > CALM) { now } else { now + STILL };
        (f.of, f.since) = (of, Some(now));
    }

    /// Cuándo toca pedir lo de lo que se ve, o dejar de esperar a que llegue.
    pub(crate) fn due_facts(&self, now: f64) -> Option<f64> {
        let (f, since) = (&self.facts, self.facts.since.filter(|_| self.alone().is_some())?);
        let all = [Some(f.at), Some(since + SLOW), f.steady.map(|at| at + STEADY)];
        all.into_iter().flatten().filter(|at| *at > now).min_by(f64::total_cmp)
    }

    /// Lo que se lee en el panel. Nada en el inicio, si no hay nada elegido.
    fn details(&self, kit: &Kit) -> Option<Told> {
        let (t, spanish) = (self.tab(), self.here.spanish);
        let column = |by, text| (by_name(by, spanish), text);
        let size = |bytes| column(By::Size, amount(bytes, spanish));
        let place = |path| (self.say("Ubicación", "Location"), route::parent(path).unwrap_or_default().to_string());
        let space = |d: &Drive| (self.say("Espacio", "Space"), free(self, d));
        let (title, drive, all) = if let Some(i) = self.alone() {
            let (n, path) = (t.shown.all[i], t.path(i).unwrap_or_default());
            let (item, drive) = (t.list.at(n), self.drive(&path));
            let is_apart = *t.source() == Place::Home || t.list.is_deep(n);
            let status = || (self.say("Estado", "Status"), self.say("Solo en la nube", "Only in the cloud").into());
            let all = [
                drive.is_none().then(|| column(By::Kind, t.list.kind(n).name.clone())),
                (!t.list.is_folder(n)).then(|| size(item.size)),
                is_apart.then(|| place(&path)),
                Some(column(By::Changed, when(item.changed, self, kit))),
                Some(column(By::Made, when(item.made, self, kit))),
                (item.bits & AWAY != 0).then(status),
            ];
            (self.label(i).to_string(), drive, all.into_iter().flatten().collect())
        } else if self.many() > 0 {
            let all = || self.these().map(|i| t.shown.all[i]);
            let folders = all().filter(|n| t.list.is_folder(*n)).count();
            let first = t.list.kind(all().next()?);
            let kind = if all().all(|n| t.list.kind(n) == first) {
                first.name.clone()
            } else {
                tally(self, folders, self.many() - folders)
            };
            let many = grouped(self.many(), self.here.group);
            let title = format!("{many} {}", self.say("elementos elegidos", "items selected"));
            // Lo que ocupa una carpeta no se sabe sin recorrerla.
            let size = (folders == 0).then(|| size(all().map(|n| t.list.at(n).size).sum()));
            (title, None, [Some(column(By::Kind, kind)), size].into_iter().flatten().collect())
        } else {
            let (path, show) = (t.source().path()?, self.show());
            let own = (0..t.list.own()).filter(|n| is_seen(t.list.at(*n).bits, show.hidden, show.guarded));
            let (mut folders, mut files, mut bytes) = (0, 0, 0);
            for n in own {
                if t.list.is_folder(n) {
                    folders += 1;
                } else {
                    (files, bytes) = (files + 1, bytes + t.list.at(n).size);
                }
            }
            let mut holds = tally(self, folders, files);
            if files > 0 {
                holds += &format!("  ·  {}", amount(bytes, spanish));
            } else if folders == 0 {
                holds = self.say("Está vacía", "Empty").into();
            }
            let all = vec![place(path), (self.say("Contiene", "Contains"), holds)];
            (self.called(t.source()), self.drive(path), all)
        };
        let drive = drive.filter(|d| d.total > 0);
        let rows = drive.map(space).into_iter().chain(all).filter(|(_, text)| !text.is_empty());
        let rows = rows.map(|(name, text)| (name.into(), text));
        let file = self.alone().filter(|i| !t.list.is_folder(t.shown.all[*i]));
        let rows = rows.chain(file.map(|i| self.more(i, kit)).unwrap_or_default()).collect();
        Some(Told { title, used: drive.map(|d| d.used as f32 / d.total as f32), rows })
    }
}

/// Lo reparte en renglones de lo que mide el hueco de ancho, debajo de él.
fn lay(told: Told, hole: &RectF, kit: &Kit) -> Sheet {
    let (k, wide, mut y, mut s) = (kit.look, hole.w, hole.bottom() + APART, Sheet::default());
    let font = k.font(14.0, 600);
    for line in rows(&told.title, wide, &font, kit.measure, 3) {
        s.texts.push((RectF::new(SIDE, y, wide, TITLE), line, font.clone(), k.text));
        y += TITLE;
    }
    y += APART;
    if let Some(part) = told.used {
        s.used = Some((RectF::new(SIDE, y, wide, 4.0), part));
        y += 4.0 + APART;
    }
    let (font, label) = (k.font(12.5, 400), (wide * LABEL).floor());
    let own = [(SIDE, label - 2.0 * GAP, k.dim, 3), (SIDE + label, wide - label, k.text, 8)];
    for (name, text) in told.rows {
        let mut most = 0;
        for ((x, wide, color, many), text) in own.into_iter().zip([name, text]) {
            let lines = rows(&text, wide, &font, kit.measure, many);
            most = most.max(lines.len());
            for (n, line) in lines.into_iter().enumerate() {
                s.texts.push((RectF::new(x, y + LINE * n as f32, wide, LINE), line, font.clone(), color));
            }
        }
        y += LINE * most as f32 + GAP;
    }
    s.long = y - GAP + SIDE;
    s
}

/// La imagen de lo que se ve, en su hueco: la foto, si tiene una, y si no, su icono.
fn show(v: &mut Brush<Act>, b: &Browse, r: &RectF, hall: (u32, u32), kit: &Kit) {
    let side = ICONS[usize::from(r.h >= ICONS[1])];
    let place = RectF::new(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side);
    let Some(i) = b.alone() else {
        if b.many() > 0 {
            return v.symbol(*r, "copy", side * 0.6, kit.look.dim);
        }
        let Some(path) = b.tab().source().path() else { return };
        let (what, kind) = (folder(b, path), Kind::default());
        let own = Piece { folder: None, name: path, what, item: None, kind: &kind, side };
        return face(v, &own, place, false, 1.0, kit);
    };
    let own = piece(b, i, side);
    if !kit.art.shows(&own) {
        return face(v, &own, place, false, 1.0, kit);
    }
    let (f, now) = (&b.facts, kit.now);
    let is_steady = f.hall == hall && f.steady.is_none_or(|at| now >= at + STEADY);
    match kit.art.large(&own, hall, b.is_calm(now) && is_steady) {
        Large::Here { image, size, part, .. } => {
            let (own, rect) = middle(r, size, part, kit);
            v.s.rect(own, 0.0, SHEER);
            v.s.ops.push(Op::Image { rect, image, alpha: 1.0 });
            rim(v, own, 1.0, kit);
        }
        Large::Soon if f.since.is_none_or(|since| now < since + SLOW) => {}
        // El de su tipo: la suya es la que se espera.
        _ => face(v, &Piece { item: None, ..own }, place, false, 1.0, kit),
    }
}

/// Lo que se lee sin nada elegido en el inicio.
fn hint(v: &mut Brush<Act>, b: &Browse, r: &RectF, kit: &Kit) {
    let (text, wide) = (b.say("Elige algo para ver aquí sus datos", "Select something to see its details here"), r.w);
    let font = kit.look.font(13.0, 400);
    let y = r.y + (r.h * 0.3).round();
    for (n, line) in (0..).zip(rows(text, wide - 2.0 * SIDE, &font, kit.measure, 4)) {
        let own = RectF::new(r.x + SIDE, y + TITLE * n as f32, wide - 2.0 * SIDE, TITLE);
        v.text(own, &line, 13.0, kit.look.dim, Align::Center);
    }
}

pub(crate) fn draw(v: &mut Brush<Act>, b: &mut Browse, p: &Parts, kit: &Kit) {
    let r = p.facts;
    if r.w == 0.0 {
        return;
    }
    if !b.tab().is_blank(kit.now) && b.tab().trouble.is_none() {
        let hole = hole(p);
        match b.details(kit).map(|told| lay(told, &hole, kit)) {
            Some(s) => {
                b.facts.roll.fit(s.long, r.h);
                v.s.list(Scroll { clip: r, by: b.facts.roll.at(kit.now, kit.scale), long: 0.0 });
                let place = |own: RectF| RectF { x: r.x + own.x, y: r.y + own.y, ..own };
                show(v, b, &place(hole), hall(p, kit), kit);
                for (at, text, font, color) in &s.texts {
                    v.s.text(place(*at), text, font, *color, Align::Left);
                }
                if let Some((at, part)) = s.used {
                    used(v, place(at), part);
                }
                v.s.end_list(kit.look.dim);
            }
            None => hint(v, b, &r, kit),
        }
    }
    bar(v, p.facts_down, mark(&b.facts.roll, &p.facts_down, kit), Act::FactsBar);
    v.line(RectF { w: 1.0, ..r });
    v.area(RectF::new(r.x - 4.0, r.y, 8.0, r.h), Act::FactsEdge);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album::Disk;
    use crate::browse::tests::{Desk, Thing};
    use crate::browse::{Drive, Large};
    use crate::browse_peek_view::tests::{DISK, FILE, FOLDER, KIND, KNOWN, LARGE, Wall, asked, photos};
    use crate::browse_view::tests::{ROOMS, TREE, acts, boxes, full, lines, pictures, read};
    use crate::folder::HIDDEN;

    /// Con el panel, tan ancho que nada necesita dos renglones, y eso elegido.
    fn with(mut d: Desk, name: &str) -> Desk {
        d.room.0 = 1400.0;
        d.b.prefs.facts = true;
        d.b.prefs.facts_to(480.0);
        pick(&mut d, name);
        d
    }

    /// Elige uno y, si no se dice cuál, ninguno.
    fn pick(d: &mut Desk, name: &str) {
        d.act(Act::Unpick);
        if !name.is_empty() {
            let i = d.b.find(name).unwrap_or_else(|| panic!("no está «{name}»"));
            // En una ventana pequeña puede no verse.
            d.b.choose().go(i, false, false);
            d.step();
        }
    }

    /// Lo que se lee en él, de arriba abajo.
    fn says(d: &mut Desk) -> Vec<String> {
        let r = d.b.fit(&d.kit()).facts;
        lines(d, r)
    }

    #[test]
    fn de_un_archivo_y_de_una_carpeta() {
        let mut d = with(full(), "acta.docx");
        let own = ["Tipo | Archivo DOCX", "Tamaño | 48 KB", "Modificado | Hoy, 8:00", "Creado | Hoy, 8:00"];
        assert_eq!(says(&mut d), [&["acta.docx"][..], &own].concat());
        // Lo que ocupa una carpeta no se sabe sin recorrerla.
        pick(&mut d, "Facturas");
        let own = ["Facturas", "Tipo | Carpeta de archivos", "Modificado | Ayer, 8:00", "Creado | Ayer, 8:00"];
        assert_eq!(says(&mut d), own);
        pick(&mut d, "apuntes 2.pdf");
        let own = ["Tipo | Archivo PDF", "Tamaño | 3,6 MB", "Modificado | Ayer, 8:00", "Creado | Ayer, 8:00"];
        assert_eq!(says(&mut d), [&["apuntes 2.pdf"], &own[..], &["Estado | Solo en la nube"]].concat());
        d.b.here.spanish = false;
        let own = ["Type | Archivo PDF", "Size | 3.6 MB", "Modified | Yesterday, 8:00", "Created | Yesterday, 8:00"];
        assert_eq!(says(&mut d), [&["apuntes 2.pdf"], &own[..], &["Status | Only in the cloud"]].concat());
        // El nombre, como en la lista.
        d.act(Act::Hidden);
        d.act(Act::Exts);
        pick(&mut d, "oculto.txt");
        assert_eq!(says(&mut d)[0], "oculto");
    }

    /// Dónde está, solo si no es en la carpeta que se ve.
    #[test]
    fn de_lo_que_esta_en_otro_sitio() {
        let mut d = with(full(), "");
        d.put(&format!(r"{TREE}\Proyecto\acta 3.docx"), Thing { size: 2048, ..Thing::default() });
        d.key("ctrl+f");
        d.write("acta");
        d.wait(1.0);
        pick(&mut d, r"Proyecto\acta 3.docx");
        let own = format!(r"Ubicación | {TREE}\Proyecto");
        assert_eq!(says(&mut d), ["acta 3.docx", "Tipo | Archivo DOCX", "Tamaño | 2 KB", &own]);
        // En el inicio, siempre.
        d.recent = vec![r"C:\uno\a.txt".into()];
        d.go("");
        pick(&mut d, r"C:\uno\a.txt");
        assert_eq!(says(&mut d), ["a.txt", "Tipo | Documento de texto", "Tamaño | 0 KB", r"Ubicación | C:\uno"]);
        pick(&mut d, r"C:\Users\yo\Downloads");
        assert_eq!(says(&mut d), ["Descargas", "Tipo | Carpeta de archivos", r"Ubicación | C:\Users\yo"]);
        // De una unidad, lo que le queda.
        pick(&mut d, r"D:\");
        assert_eq!(says(&mut d), ["Datos (D:)", "Espacio | 5,00 GB libres de 100 GB"]);
        let r = place(&mut d);
        let bar = |d: &mut Desk| {
            let danger = d.look.danger;
            let all = boxes(d, danger).into_iter().filter(|own| own.x > r.x);
            all.map(|own| ((own.w / (r.w - 28.0) * 100.0).round(), own.h)).collect::<Vec<_>>()
        };
        assert_eq!(bar(&mut d), [(95.0, 4.0)]);
        // De un lector sin nada dentro no se sabe.
        let (path, name) = (r"E:\".to_string(), "Lector (E:)".to_string());
        d.b.set_drives(vec![Drive { path, name, disk: Disk::Removable, used: 0, total: 0, ejects: true }]);
        d.go(r"C:\uno");
        d.go("");
        pick(&mut d, r"E:\");
        assert_eq!((says(&mut d), bar(&mut d)), (vec!["Lector (E:)".to_string()], vec![]));
    }

    /// De varios, cuántos son de cada cosa y lo que ocupan, si se sabe.
    #[test]
    fn de_varios() {
        let mut d = with(full(), "acta.docx");
        d.keys("ctrl+down ctrl+space");
        assert_eq!(d.b.tab().pick.many(), 2);
        let own = ["2 elementos elegidos", "Tipo | 2 archivos", "Tamaño | 3,7 MB"];
        assert_eq!(says(&mut d), own);
        // Todos de lo mismo.
        pick(&mut d, "apuntes 2.pdf");
        d.key("shift+down");
        let own = ["2 elementos elegidos", "Tipo | Archivo PDF", "Tamaño | 9,2 MB"];
        assert_eq!(says(&mut d), own);
        d.key("ctrl+a");
        assert_eq!(says(&mut d), ["6 elementos elegidos", "Tipo | 4 archivos, 2 carpetas"]);
        d.keys("home shift+down");
        assert_eq!(says(&mut d), ["2 elementos elegidos", "Tipo | Carpeta de archivos"]);
        d.b.here.spanish = false;
        assert_eq!(says(&mut d), ["2 items selected", "Type | Carpeta de archivos"]);
        d.key("ctrl+a");
        assert_eq!(says(&mut d), ["6 items selected", "Type | 4 files, 2 folders"]);
    }

    /// Sin nada elegido, la carpeta: lo que tiene, contado como en la lista.
    #[test]
    fn de_la_carpeta() {
        let mut d = with(full(), "");
        let holds = |d: &mut Desk| {
            let all = says(d);
            assert_eq!(all[..2], ["Trabajo", r"Ubicación | C:\Users\yo\Documents"]);
            all[2..].join(" / ")
        };
        assert_eq!(holds(&mut d), "Contiene | 4 archivos, 2 carpetas · 9,2 MB");
        // Los ocultos, si se ven.
        d.act(Act::Hidden);
        assert_eq!(holds(&mut d), "Contiene | 5 archivos, 2 carpetas · 9,2 MB");
        // Lo que se busca no cambia lo que tiene.
        d.key("ctrl+f");
        d.write("acta");
        assert_eq!(holds(&mut d), "Contiene | 5 archivos, 2 carpetas · 9,2 MB");
        d.put(r"C:\sola\vacía", Thing { is_folder: true, ..Thing::default() });
        d.go(r"C:\sola\vacía");
        assert_eq!(says(&mut d), ["vacía", r"Ubicación | C:\sola", "Contiene | Está vacía"]);
        // De una unidad, además lo que le queda.
        d.put(r"D:\oculto.txt", Thing { bits: HIDDEN, size: 5, ..Thing::default() });
        d.go(r"D:\");
        let own = ["Datos (D:)", "Espacio | 5,00 GB libres de 100 GB", "Contiene | 1 archivo · 1 KB"];
        assert_eq!(says(&mut d), own);
        // En el inicio no hay nada que contar.
        d.go("");
        pick(&mut d, "");
        assert_eq!(says(&mut d), ["Elige algo para ver aquí sus datos"]);
        d.b.here.spanish = false;
        assert_eq!(says(&mut d), ["Select something to see its details here"]);
    }

    /// Mientras no se sabe lo que hay, o si no se puede ver, nada.
    #[test]
    fn de_lo_que_no_se_ve() {
        let mut d = with(full(), "acta.docx");
        d.slow = true;
        d.go(r"D:\");
        assert_eq!(says(&mut d)[0], "acta.docx");
        d.wait(0.2);
        assert_eq!(says(&mut d), Vec::<String>::new());
        d.arrive();
        assert_eq!(says(&mut d)[0], "Datos (D:)");
        d.slow = false;
        d.go(r"C:\no está");
        assert_eq!(says(&mut d), Vec::<String>::new());
    }

    /// Con el panel de serie, en una carpeta con fotos y algo más, y eso elegido.
    fn album(name: &str) -> (Desk, &'static Wall) {
        let (mut d, wall) = photos();
        d.b.prefs.facts = true;
        d.wait(1.0);
        pick(&mut d, name);
        (d, wall)
    }

    fn place(d: &mut Desk) -> RectF {
        d.b.fit(&d.kit()).facts
    }

    /// Dónde empieza su barra.
    fn p_bar(d: &mut Desk) -> f32 {
        d.b.fit(&d.kit()).facts_down.x
    }

    /// Las imágenes que se ven en él, y dónde.
    fn all(d: &mut Desk) -> Vec<(RectF, u64)> {
        let r = place(d);
        pictures(d).into_iter().filter(|own| own.0.x >= r.x).collect()
    }

    fn ids(d: &mut Desk) -> Vec<u64> {
        all(d).iter().map(|own| own.1).collect()
    }

    /// Por dónde se ve su primer renglón.
    fn title(d: &mut Desk) -> RectF {
        let r = place(d);
        read(&d.draw().0).0.into_iter().find(|w| w.at.x > r.x && w.at.y > r.y).expect("no se lee nada").at
    }

    /// Lo que se ve va en medio de su hueco y en píxeles enteros. Mida lo que mida, el nombre está donde estaba.
    #[test]
    fn donde_va_la_foto() {
        for (room, wide) in [((1000.0, 640.0), 260.0), ((1400.0, 900.0), 480.0), ((500.0, 300.0), 200.0)] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let (mut d, wall) = album("a.jpg");
                (d.room, d.scale, d.b.prefs.side) = (room, scale, false);
                d.b.prefs.facts_to(wide);
                d.wait(1.0);
                let (r, name) = (place(&mut d), title(&mut d));
                let (w, h) = wall.room.get();
                assert!(w as f32 <= (r.w - 28.0) * scale && h >= 48, "{r:?}, {scale}: {w}×{h}");
                let hole = RectF::new(r.x + 14.0, r.y + 14.0, r.w - 28.0, name.y - APART - r.y - 14.0);
                assert!((hole.h * scale - h as f32).abs() <= 1.0, "{r:?}, {scale}: {hole:?}, {h}");
                for (w, h) in [(w, h), (w, 3), (5, h), (1, 1)] {
                    wall.has("a.jpg", w as f32, h as f32);
                    let [(at, LARGE)] = all(&mut d)[..] else { panic!("{scale}: {w}×{h}") };
                    assert!(boxes(&mut d, SHEER).contains(&at), "{scale}: lo transparente no se ve");
                    let [x, y, wide, high] = [at.x, at.y, at.w, at.h].map(|v| v * scale);
                    assert!([x, y].iter().all(|v| (v - v.round()).abs() < 0.01), "{scale}: {at:?}");
                    assert_eq!((wide.round(), high.round()), (w as f32, h as f32));
                    let far = |at: f32, long: f32, from: f32, all: f32| (at + long / 2.0 - (from + all / 2.0)).abs();
                    assert!(far(at.x, at.w, hole.x, hole.w).max(far(at.y, at.h, hole.y, hole.h)) <= 1.0, "{at:?}");
                    assert_eq!(title(&mut d), name);
                }
                // Lo que no se ve así, con su icono, que mide siempre lo mismo.
                for own in ["c.txt", "a.jpg"] {
                    wall.put("a.jpg", Large::Never);
                    pick(&mut d, own);
                    let [(at, _)] = all(&mut d)[..] else { panic!("{own}") };
                    assert!((at.w - at.h).abs() < 0.01, "{own}, {scale}: {at:?}");
                    assert!((at.w - if hole.h < 96.0 { 48.0 } else { 96.0 }).abs() <= 0.5, "{own}, {scale}: {at:?}");
                    assert!((at.x + at.w / 2.0 - (hole.x + hole.w / 2.0)).abs() <= 1.0, "{own}, {scale}: {at:?}");
                    assert!((at.y + at.h / 2.0 - (hole.y + hole.h / 2.0)).abs() <= 1.0, "{own}, {scale}: {at:?}");
                    assert_eq!(title(&mut d), name);
                }
            }
        }
    }

    /// Nada se sale del panel ni se tapa, mida lo que mida y vaya por donde vaya. Ningún renglón se queda a medias.
    #[test]
    fn todo_cabe_en_el_panel() {
        const LONG: &str = "un nombre larguísimo que no cabe en el panel de ninguna manera, ni con tres renglones.jpg";
        let sides = [(1.0, 200.0), (1.25, 260.0), (1.5, 333.0), (2.0, 480.0)];
        for (room, (scale, wide)) in ROOMS.iter().flat_map(|room| sides.map(|own| (*room, own))) {
            for what in ["a.jpg", LONG, "c.txt", "todo", "", r"D:\"] {
                let (mut d, wall) = album("");
                (d.room, d.scale, d.b.prefs.side) = (room, scale, room.0 >= 700.0);
                d.b.prefs.facts_to(wide);
                d.put(&format!(r"C:\uno\{LONG}"), Thing { size: 1 << 50, changed: 1 << 30, ..Thing::default() });
                d.arrive();
                match what {
                    "todo" => d.key("ctrl+a"),
                    r"D:\" => {
                        d.go("");
                        pick(&mut d, what);
                    }
                    _ => pick(&mut d, what),
                }
                let own = ["Author", "Todos los autores que ha tenido", "Donaudampfschifffahrtsgesellschaftskapitän"];
                wall.tells(LONG, &[["Comment", "Comentarios", &"Largo y tendido. ".repeat(17)], own]);
                let r = place(&mut d);
                if r.w == 0.0 {
                    continue;
                }
                let (w, h) = wall.room.get();
                wall.has(LONG, w as f32, h as f32);
                for turn in 0..9 {
                    eprintln!("{what}, {room:?}, {scale}, {turn}");
                    let (words, signs) = read(&d.draw().0);
                    let mut all: Vec<_> = words.iter().chain(&signs).filter(|w| w.at.x > r.x).map(|w| w.at).collect();
                    for (n, w) in words.iter().filter(|w| w.at.x > r.x && r.contains(w.at.x, w.at.y)).enumerate() {
                        assert!(w.at.x >= r.x + SIDE - 0.01 && w.at.right() <= r.right() - SIDE + 0.01, "{n}: {w:?}");
                        assert!(w.at.right() <= p_bar(&mut d), "{n}: {w:?}");
                    }
                    all.extend(pictures(&mut d).into_iter().filter(|own| own.0.x > r.x).map(|own| own.0));
                    for (n, a) in all.iter().enumerate().filter(|(_, a)| a.y < r.bottom() && a.bottom() > r.y) {
                        assert!(a.y >= r.y && a.bottom() <= r.bottom(), "{n}: {a:?}");
                        assert!(all[n + 1..].iter().all(|b| !a.inset(0.5).meets(&b.inset(0.5))), "{n}: {all:?}");
                    }
                    d.b.wheel(-1.0, 3.0, false, (r.x + 20.0, r.y + 20.0), &d.kit());
                    d.wait(1.0);
                }
            }
        }
    }

    /// Al ir de una a otra, la de donde se para, y del tamaño del hueco cuando deja de cambiar.
    #[test]
    fn cuando_se_pide_la_foto() {
        let (mut d, wall) = album("a.jpg");
        assert_eq!(asked(&mut d, wall), ["a.jpg 232×174"]);
        d.wait(1.0);
        d.key("down");
        assert_eq!(asked(&mut d, wall), ["b.jpg 232×174"]);
        // Deprisa.
        for key in ["end", "up", "up"] {
            d.now += 0.1;
            d.key(key);
            assert_eq!((asked(&mut d, wall), d.b.due(d.now)), (vec![], Some(d.now + 0.12)), "{key}");
        }
        d.now += 0.13;
        d.step();
        assert_eq!(asked(&mut d, wall), ["d.jpg 232×174"]);
        // De un texto no se pide nada, ni de varios, ni sin nada elegido.
        d.wait(1.0);
        d.key("up");
        assert_eq!((says(&mut d)[0].as_str(), asked(&mut d, wall)), ("c.txt", vec![]));
        d.wait(1.0);
        d.key("ctrl+a");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        pick(&mut d, "");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        // Al estirar el panel.
        d.wait(1.0);
        pick(&mut d, "a.jpg");
        assert_eq!(asked(&mut d, wall), ["a.jpg 232×174"]);
        d.wait(1.0);
        wall.asked.take();
        for wide in [270.0, 280.0, 300.0] {
            d.now += 0.05;
            d.b.prefs.facts_to(wide);
            d.step();
            assert_eq!((asked(&mut d, wall), d.b.due(d.now)), (vec![], Some(d.now + 0.2)), "{wide}");
        }
        d.now += 0.21;
        d.step();
        assert_eq!(asked(&mut d, wall), ["a.jpg 272×204"]);
        // Con la vista rápida abierta, la suya. Y sin el panel, ninguna.
        d.wait(1.0);
        wall.asked.take();
        d.key("space");
        assert_eq!(asked(&mut d, wall), Vec::<String>::new());
        d.key("space");
        d.act(Act::Facts);
        d.wait(1.0);
        d.key("down");
        assert_eq!((asked(&mut d, wall), d.b.due(d.now)), (vec![], None));
    }

    /// Mientras llega una foto no se ve nada, y si tarda, el icono de su tipo.
    #[test]
    fn mientras_llega_la_foto() {
        let (mut d, wall) = album("a.jpg");
        assert_eq!((ids(&mut d), d.b.due(d.now)), (vec![], Some(d.now + 0.5)));
        d.wait(0.45);
        assert_eq!(ids(&mut d), []);
        d.wait(0.1);
        assert_eq!((ids(&mut d), d.b.due(d.now)), (vec![KIND], None));
        wall.has("a.jpg", 200.0, 100.0);
        assert_eq!(ids(&mut d), [LARGE]);
        // La que se tenga de antes, mientras tanto.
        d.wait(1.0);
        wall.put("b.jpg", Large::Here { image: LARGE, size: (9.0, 9.0), part: (1.0, 1.0), is_own: false });
        d.key("down");
        assert_eq!(ids(&mut d), [LARGE]);
        // Si ya se sabe que no se puede, al momento.
        d.wait(1.0);
        wall.put("d.jpg", Large::Never);
        pick(&mut d, "d.jpg");
        assert_eq!(ids(&mut d), [KIND]);
        // De los demás, el suyo.
        pick(&mut d, "c.txt");
        assert_eq!(ids(&mut d), [FILE]);
    }

    /// Detrás de lo demás, lo que sabe Windows. Se pide como la foto, pero da igual lo que mida el hueco.
    #[test]
    fn lo_que_sabe_windows() {
        fn more<'a>(all: &[&'a str]) -> Vec<&'a str> {
            [&["c.txt", "Tipo | Documento de texto", "Tamaño | 0 KB"], all].concat()
        }
        let (mut d, wall) = album("c.txt");
        let doubts = |d: &mut Desk| {
            d.draw();
            wall.doubts.take()
        };
        let none = Vec::<String>::new;
        assert_eq!(says(&mut d), more(&[]));
        assert_eq!(doubts(&mut d), ["c.txt"]);
        wall.tells("c.txt", &[["Title", "Título", "Una carta"], ["Author", "Autores", "Alguien"]]);
        assert_eq!(says(&mut d), more(&["Título | Una carta", "Autores | Alguien"]));
        assert_eq!(doubts(&mut d), none());
        // Lo ancho y lo alto, juntos.
        wall.tells("c.txt", &[["Image.Dimensions", "Medidas", "3840 x 2400"], ["Title", "Título", "2 x 1"]]);
        assert_eq!(says(&mut d), more(&["Medidas | 3840 × 2400", "Título | 2 x 1"]));
        let (wide, high) = (["Video.FrameWidth", "Ancho", "1920"], ["Video.FrameHeight", "Alto", "1080"]);
        wall.tells("c.txt", &[["Title", "Título", "Uno"], wide, high, ["Media.Duration", "Duración", "00:00:10"]]);
        assert_eq!(says(&mut d), more(&["Título | Uno", "Dimensiones | 1920 × 1080", "Duración | 00:00:10"]));
        d.b.here.spanish = false;
        assert!(says(&mut d).contains(&"Dimensions | 1920 × 1080".to_string()));
        d.b.here.spanish = true;
        wall.tells("c.txt", &[high]);
        assert_eq!(says(&mut d), more(&["Alto | 1080"]));
        // Al ir deprisa no se pide.
        d.now += 1.0;
        d.key("down");
        assert_eq!(doubts(&mut d), ["d.jpg"]);
        d.now += 0.1;
        d.key("down");
        assert_eq!(doubts(&mut d), none());
        d.now += 0.13;
        d.step();
        assert_eq!(doubts(&mut d), ["e.png"]);
        // Mientras se estira el panel, sí.
        d.b.prefs.facts_to(300.0);
        d.step();
        assert_eq!(doubts(&mut d), ["e.png"]);
        // De una carpeta, de varios y con la vista rápida delante no se pregunta.
        for keys in ["ctrl+a", "space"] {
            d.now += 1.0;
            d.keys(keys);
            assert_eq!(doubts(&mut d), none(), "{keys}");
        }
        d.key("space");
        d.now += 1.0;
        pick(&mut d, "");
        wall.doubts.take();
        assert_eq!(doubts(&mut d), none());
    }

    /// De todo lo que cuenta Windows, lo que se lee.
    #[test]
    fn lo_que_no_hace_falta() {
        let fact = |key: &str, name: &str, text: &str| Fact {
            key: format!("System.{key}"),
            name: name.into(),
            text: text.into(),
        };
        let all = [
            // Ya se sabe por la lista.
            fact("Size", "Tamaño", "3 MB"),
            fact("ItemTypeText", "Tipo", "Archivo"),
            fact("DateCreated", "Creado", "\u{200e}4/\u{200e}1/\u{200e}2024 \u{200f}\u{200e}7:00"),
            fact("DateModified", "Modificado", "4/1/2024"),
            fact("OfflineAvailability", "Disponibilidad", "Sin conexión"),
            // No dicen nada.
            fact("Title", "Título", ""),
            fact("Subject", "Asunto", " \u{200e}\r\n"),
            fact("Raro", "", "algo"),
            // Con signos que no se ven, y en varios renglones.
            fact("Image.Dimensions", "Dimensiones", "\u{202a}3840 x 2400\u{202c}"),
            fact("Comment", "Comentarios\t", " Uno\r\ny \u{202e}dos\u{0}  "),
            // Está dos veces.
            fact("Title", "Título", "Una canción"),
            fact("Title", "Título", "Otra"),
            fact("SharedWith", "Compartido con", "ñ".repeat(1000).as_str()),
        ];
        let own = [
            fact("Image.Dimensions", "Dimensiones", "3840 x 2400"),
            fact("Comment", "Comentarios", "Uno y dos"),
            fact("Title", "Título", "Una canción"),
            fact("SharedWith", "Compartido con", "ñ".repeat(300).as_str()),
        ];
        assert_eq!(tidy(all.to_vec()), own);
        // Aunque venga de otro programa, cada cosa tiene su largo.
        let long = "a".repeat(1000);
        let cut = |own: &Fact| [&own.key, &own.name, &own.text].map(String::len);
        assert_eq!(tidy(vec![fact(&long, &long, &long)]).iter().map(cut).collect::<Vec<_>>(), [[300; 3]]);
        // Como mucho, cuarenta.
        let many: Vec<_> = (0..100).map(|n| fact(&n.to_string(), "a", "b")).collect();
        assert_eq!(tidy(many.clone()), many[..40]);
    }

    /// Lo de varios, y lo de una carpeta: la que se elige y en la que se está.
    #[test]
    fn otras_imagenes() {
        let (mut d, _) = album("");
        assert_eq!(ids(&mut d), [FOLDER]);
        d.key("ctrl+a");
        let r = place(&mut d);
        let signs = |d: &mut Desk| {
            let all = read(&d.draw().0).1.into_iter().filter(|w| r.contains(w.at.x, w.at.y));
            all.map(|w| w.text).collect::<Vec<_>>()
        };
        assert_eq!((ids(&mut d), signs(&mut d)), (vec![], vec!["copy".to_string()]));
        d.go(r"C:\Users\yo");
        d.wait(1.0);
        pick(&mut d, "");
        assert_eq!((ids(&mut d), signs(&mut d)), (vec![FOLDER], vec![]));
        pick(&mut d, "Documents");
        assert_eq!(ids(&mut d), [KNOWN]);
        d.go(r"C:\Users\yo\Documents");
        assert_eq!(ids(&mut d), [KNOWN]);
        d.go(r"D:\");
        assert_eq!(ids(&mut d), [DISK]);
        d.go("");
        pick(&mut d, r"D:\");
        assert_eq!(ids(&mut d), [DISK]);
        pick(&mut d, "");
        assert_eq!((ids(&mut d), signs(&mut d)), (vec![], vec![]));
    }

    /// Lo que no cabe corre, con la foto. Al ver otro se empieza por arriba; si es el mismo, que ha cambiado, no.
    #[test]
    fn lo_que_no_cabe_corre() {
        let (mut d, wall) = album("a.jpg");
        d.room = (700.0, 330.0);
        d.wait(1.0);
        d.draw();
        let (r, (w, h)) = (place(&mut d), wall.room.get());
        let own = Thing { changed: 1 << 30, ..Thing::default() };
        for name in ["a.jpg", "b.jpg"] {
            wall.has(name, w as f32, h as f32);
            d.put(&format!(r"C:\uno\{name}"), own);
        }
        d.arrive();
        assert!(acts(&mut d, r).contains(&Act::FactsBar));
        let name = title(&mut d);
        let [(photo, LARGE)] = all(&mut d)[..] else { panic!() };
        let wheel = |d: &mut Desk, turns: f32| {
            d.b.wheel(turns, 1.0, false, (r.x + 20.0, r.y + 20.0), &d.kit());
            d.wait(1.0);
        };
        wheel(&mut d, -1.0);
        let by = 34.0;
        assert_eq!(title(&mut d).y, name.y - by);
        assert_eq!(all(&mut d), [(RectF { y: r.y, h: photo.bottom() - by - r.y, ..photo }, LARGE)]);
        // Hasta el final, que tiene la misma orilla que por arriba.
        wheel(&mut d, -9.0);
        let last = read(&d.draw().0).0.into_iter().rfind(|w| r.contains(w.at.x, w.at.y + 1.0)).unwrap();
        assert_eq!(last.at.bottom(), r.bottom() - 14.0);
        // El mismo.
        d.put(r"C:\uno\a.jpg", Thing { size: 7, ..own });
        d.arrive();
        d.wait(1.0);
        assert!(says(&mut d).contains(&"Tamaño | 1 KB".to_string()));
        assert_ne!(all(&mut d), [(photo, LARGE)]);
        // Otro.
        pick(&mut d, "b.jpg");
        assert_eq!((title(&mut d), all(&mut d)), (name, vec![(photo, LARGE)]));
        // También de una carpeta a otra, y al cerrarlo y volver a abrirlo.
        d.put(r"C:\dos\f.txt", own);
        d.room.1 = 270.0;
        pick(&mut d, "");
        d.wait(1.0);
        let name = title(&mut d);
        for turn in ["go", "facts"] {
            wheel(&mut d, -9.0);
            assert!(title(&mut d).y < name.y, "{turn}");
            if turn == "go" {
                d.go(r"C:\dos");
            } else {
                d.act(Act::Facts);
                d.act(Act::Facts);
            }
            d.wait(1.0);
            assert_eq!(title(&mut d).y, name.y, "{turn}");
        }
        // Si cabe todo, no hay barra ni se mueve.
        d.room = (1000.0, 640.0);
        d.wait(1.0);
        let r = place(&mut d);
        assert!(!acts(&mut d, r).contains(&Act::FactsBar));
    }
}
