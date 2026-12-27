//! El mapa de una carpeta, hecho en otro hilo: hay que volver a mirar los archivos de las que se
//! ven y pintar cientos de cajas. Mientras tanto, la ventana sigue atendiendo.

use crate::walk::{self, Walk};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tessera_app::board::Picture;
use tessera_app::log;
use tessera_app::surface::{self, Renderer};
use tessera_core::disk::{Id, Kind};
use tessera_core::disk_view::{self, Row};
use tessera_core::panels::Look;
use tessera_core::treemap::{self, Cell, Item, What};
use tessera_core::ui::RectF;
use windows::core::Result;

/// Las filas que hay como mucho en la lista de una carpeta. Lo demás va junto en la última.
const LIST: usize = 1000;
/// Lo que se guarda lo que hace falta para dibujar, por si se pide otro enseguida.
const REST: Duration = Duration::from_secs(10);

/// Lo que se pide dibujar.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// De qué recorrido es la carpeta: sus números no valen en otro.
    pub turn: u32,
    pub id: Id,
    /// El hueco, en puntos, y los píxeles que tiene cada uno.
    pub room: (f32, f32),
    pub scale: f32,
    pub look: Look,
    pub spanish: bool,
    /// Lo que ocupa lo que Windows no deja ver.
    pub hidden: u64,
}

pub struct Made {
    pub ask: Ask,
    pub cells: Vec<Cell>,
    /// Lo que hay en la carpeta, de más a menos.
    pub rows: Vec<Row>,
    pub picture: Picture,
}

#[derive(Default)]
struct Mail {
    asked: Option<(Arc<Walk>, Ask)>,
    made: Option<Made>,
    /// Algo ha cambiado en el disco: lo que se había mirado ya no vale.
    renew: bool,
    stop: bool,
}

struct Shared {
    mail: Mutex<Mail>,
    more: Condvar,
    ready: Box<dyn Fn() + Send + Sync>,
}

/// Quien dibuja. Si se le pide otro mapa antes de acabar uno, solo hace el último.
pub struct Painter(Arc<Shared>);

impl Painter {
    pub fn new(ready: impl Fn() + Send + Sync + 'static) -> Painter {
        let shared = Arc::new(Shared { mail: Mutex::default(), more: Condvar::new(), ready: Box::new(ready) });
        let own = shared.clone();
        let _ = std::thread::Builder::new().name("mapa".into()).spawn(move || own.work());
        Painter(shared)
    }

    pub fn ask(&self, walk: &Arc<Walk>, ask: Ask) {
        self.0.mail().asked = Some((walk.clone(), ask));
        self.0.more.notify_all();
    }

    pub fn renew(&self) {
        self.0.mail().renew = true;
    }

    pub fn take(&self) -> Option<Made> {
        self.0.mail().made.take()
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        self.0.mail().stop = true;
        self.0.more.notify_all();
    }
}

/// Los archivos de cada carpeta que se ha mirado para el último mapa.
#[derive(Default)]
struct Files {
    of: Weak<Walk>,
    all: HashMap<Id, Vec<Item>>,
}

impl Shared {
    fn mail(&self) -> MutexGuard<'_, Mail> {
        self.mail.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work(&self) {
        let (mut renderer, mut files) = (None, Files::default());
        while let Some((walk, ask)) = self.next(&mut renderer, &mut files) {
            let made = match &renderer {
                Some(r) => make(r, &walk, ask, &mut files),
                None => Renderer::new().and_then(|r| make(renderer.insert(r), &walk, ask, &mut files)),
            };
            match made {
                Ok(m) => self.mail().made = Some(m),
                Err(e) => log::line(&format!("mapa: {}", e.message())),
            }
            (self.ready)();
        }
    }

    /// Lo siguiente que hay que dibujar. Si tarda en llegar, suelta lo que guardaba.
    fn next(&self, renderer: &mut Option<Renderer>, files: &mut Files) -> Option<(Arc<Walk>, Ask)> {
        let mut mail = self.mail();
        loop {
            if mail.stop {
                return None;
            }
            if let Some(asked) = mail.asked.take() {
                if std::mem::take(&mut mail.renew) || !std::ptr::eq(files.of.as_ptr(), Arc::as_ptr(&asked.0)) {
                    *files = Files { of: Arc::downgrade(&asked.0), all: HashMap::new() };
                }
                return Some(asked);
            }
            if renderer.is_some() {
                let (next, waited) = self.more.wait_timeout(mail, REST).unwrap_or_else(|e| e.into_inner());
                mail = next;
                if waited.timed_out() && mail.asked.is_none() {
                    drop(mail);
                    (*renderer, *files) = (None, Files::default());
                    surface::give_back();
                    mail = self.mail();
                }
            } else {
                mail = self.more.wait(mail).unwrap_or_else(|e| e.into_inner());
            }
        }
    }
}

fn make(r: &Renderer, walk: &Walk, ask: Ask, files: &mut Files) -> Result<Made> {
    let mut before = std::mem::take(&mut files.all);
    let mut inside = |id: Id| {
        let (mut all, path) = {
            let s = walk.state();
            let folder = |c: Id| Item {
                what: What::Folder(c),
                name: s.tree.name(c).into(),
                size: s.tree.size(c),
                files: s.tree.files(c),
            };
            (s.tree.children(id).map(folder).collect::<Vec<_>>(), s.path(id))
        };
        let own = before.remove(&id).unwrap_or_else(|| {
            let file = |(name, size): (std::ffi::OsString, u64)| {
                let name = name.as_encoded_bytes();
                Item { what: What::File(Kind::of(name)), name: name.into(), size, files: 1 }
            };
            walk::files(&path).into_iter().map(file).collect()
        });
        all.extend_from_slice(&own);
        files.all.insert(id, own);
        all
    };
    let mut top = inside(ask.id);
    if ask.hidden > 0 {
        top.push(Item { what: What::Hidden, name: Box::default(), size: ask.hidden, files: 0 });
    }
    top.sort_by(|a, b| (Reverse(a.size), &a.name).cmp(&(Reverse(b.size), &b.name)));
    let rows = rows(ask.id, &top);
    let cells = treemap::nest(RectF::new(0.0, 0.0, ask.room.0, ask.room.1), top, &mut inside);
    let px = |v: f32| ((v * ask.scale).round() as i32).max(1);
    let ops = disk_view::map(&cells, ask.spanish, &ask.look, r);
    let picture = r.picture(&ops, (px(ask.room.0), px(ask.room.1)), ask.scale)?;
    Ok(Made { ask, cells, rows, picture })
}

/// Las de la lista de una carpeta, que van de más a menos.
fn rows(at: Id, all: &[Item]) -> Vec<Row> {
    let row = |i: &Item| Row { item: i.clone(), at, note: String::new() };
    if all.len() <= LIST {
        return all.iter().map(row).collect();
    }
    let (seen, few) = all.split_at(LIST - 1);
    let (size, files) = (few.iter().map(|i| i.size).sum(), few.iter().map(|i| i.files).sum());
    let rest = Item { what: What::Rest, name: Box::default(), size, files };
    seen.iter().chain([&rest]).map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::Place;
    use std::time::{Duration, Instant};
    use tessera_core::config::{DEFAULT, Settings};
    use tessera_core::disk::ROOT;
    use tessera_core::disk_view::Group;
    use tessera_core::treemap::{What, under};

    const ROOM: (f32, f32) = (400.0, 300.0);

    fn look() -> Look {
        Settings::parse(DEFAULT).unwrap().look
    }

    fn ask(id: Id) -> Ask {
        Ask { turn: 1, id, room: ROOM, scale: 1.5, look: look(), spanish: true, hidden: 0 }
    }

    fn painter() -> (Painter, Arc<Mutex<u32>>) {
        let told = Arc::new(Mutex::new(0));
        let t = told.clone();
        (Painter::new(move || *t.lock().unwrap() += 1), told)
    }

    fn wait(p: &Painter) -> Made {
        let start = Instant::now();
        loop {
            if let Some(m) = p.take() {
                return m;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no llega");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn name(r: &Row) -> String {
        String::from_utf8_lossy(&r.item.name).into()
    }

    fn walked(root: &std::path::Path) -> Arc<Walk> {
        let walk = Walk::new(root, vec![], || {});
        while !walk.state().done {
            std::thread::sleep(Duration::from_millis(5));
        }
        Arc::new(walk)
    }

    #[test]
    fn dibuja_lo_que_hay_en_la_carpeta() {
        let p = Place::new("mapa");
        p.dir("dentro");
        p.put(r"dentro\viaje.mp4", 600_000);
        p.put("cosas.zip", 300_000);
        p.put("vacío.txt", 0);
        let walk = walked(&p.0);
        let (painter, told) = painter();
        painter.ask(&walk, ask(ROOT));
        let mut m = wait(&painter);
        assert_eq!((m.ask.id, *told.lock().unwrap()), (ROOT, 1));
        let rows: Vec<_> = m.rows.iter().map(|r| (name(r), r.item.files)).collect();
        assert_eq!(rows, [("dentro".into(), 1), ("cosas.zip".into(), 1), ("vacío.txt".into(), 1)]);
        assert_eq!(m.picture.size, (600, 450));
        // La carpeta va abierta, y se ve de qué es cada cosa.
        let look = look();
        for kind in [Kind::Video, Kind::Packed] {
            let cell = m.cells.iter().find(|c| c.item.what == What::File(kind)).unwrap();
            let (x, y) = (cell.rect.x + cell.rect.w / 2.0, cell.rect.bottom() - 9.0);
            assert_eq!(under(&m.cells, x, y).map(|n| m.cells[n].item.what), Some(What::File(kind)));
            let at = (y * 1.5) as usize * m.picture.stride() + (x * 1.5) as usize * 4;
            let c = Group::of(kind).color(&look);
            assert_eq!(m.picture.pixels()[at..at + 4], [c.b, c.g, c.r, 255], "{kind:?}");
        }
    }

    #[test]
    fn de_varias_peticiones_vale_la_ultima() {
        let p = Place::new("varias");
        p.dir("una");
        p.put(r"una\a.bin", 100_000);
        p.put("b.bin", 100_000);
        let walk = walked(&p.0);
        let inside = walk.state().tree.children(ROOT).next().unwrap();
        let (painter, _) = painter();
        for _ in 0..50 {
            painter.ask(&walk, ask(ROOT));
        }
        painter.ask(&walk, ask(inside));
        let mut last = wait(&painter);
        while last.ask.id != inside {
            last = wait(&painter);
        }
        assert_eq!(last.rows.iter().map(name).collect::<Vec<_>>(), ["a.bin"]);
        std::thread::sleep(Duration::from_millis(100));
        assert!(painter.take().is_none(), "sigue dibujando las de antes");
    }

    #[test]
    fn vuelve_a_mirar_cuando_se_le_dice() {
        let p = Place::new("cambia");
        p.put("a.bin", 100_000);
        let gone = p.put("b.bin", 200_000);
        let walk = walked(&p.0);
        let (painter, _) = painter();
        painter.ask(&walk, ask(ROOT));
        assert_eq!(wait(&painter).rows.len(), 2);
        std::fs::remove_file(gone).unwrap();
        painter.renew();
        painter.ask(&walk, ask(ROOT));
        assert_eq!(wait(&painter).rows.len(), 1);
    }

    #[test]
    fn lo_que_no_se_deja_ver_y_lo_que_no_cabe_en_la_lista_van_juntos() {
        let p = Place::new("muchos");
        for i in 0..LIST + 20 {
            p.put(&format!("{i}.txt"), 10);
        }
        let walk = walked(&p.0);
        let (painter, _) = painter();
        painter.ask(&walk, Ask { hidden: 1 << 30, ..ask(ROOT) });
        let m = wait(&painter);
        assert_eq!((m.rows[0].item.what, m.rows[0].item.size), (What::Hidden, 1 << 30));
        assert_eq!(m.rows.len(), LIST);
        let rest = &m.rows.last().unwrap().item;
        assert_eq!((rest.what, rest.files), (What::Rest, 22));
        assert!(m.cells.iter().any(|c| c.item.what == What::Hidden));
    }
}
