//! Avisos de Windows y calendario: cómo se juntan por programa, cuáles se ven, qué se quita y qué mes
//! se mira. Cómo se ve está en [`crate::notices_view`].
//!
//! Lo que dicen los avisos solo está en la memoria.

use crate::center::{Ask, Dial, Do, Tell, image_of};
use crate::command::Command;
use crate::dates::Date;
use crate::menu::Item;
use crate::notices_view::Stage;
use crate::panels::{Board, Kit};
use crate::reach::{Hand, Key};
use crate::roll::Roll;
use crate::template::Time;
use crate::ui::Scene;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: u32,
    /// Cómo se llama su programa y con qué nombre lo conoce Windows.
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Cuándo llegó: los segundos desde 1970 en la hora del equipo.
    pub at: i64,
    /// Su programa se puede abrir.
    pub opens: bool,
}

/// Lo que se pulsa en este panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Un aviso: abre su programa.
    Open(u32),
    Dismiss(u32),
    /// Todos los de un programa, por [`image_of`] su nombre.
    DismissApp(u64),
    DismissAll,
    /// Ver todos los de un programa, o solo los últimos.
    More(u64),
    /// La página donde se deja leerlos, y la de los avisos.
    Allow,
    Settings,
    /// Otro mes, y volver al de hoy.
    Month(i8),
    Today,
}

/// Un renglón de la lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Row {
    /// El nombre de un programa, uno de sus avisos, y el botón para verlos todos.
    Name(u64),
    Card(u32),
    More(u64),
    /// Lo que se dice si no hay ninguno, y si no se pueden leer.
    Empty,
    Locked,
}

impl Row {
    /// De qué aviso es, si es de uno.
    pub fn card(self) -> Option<u32> {
        if let Row::Card(id) = self { Some(id) } else { None }
    }
}

/// Un aviso, mientras se ve y mientras se va.
struct Card {
    notice: Notice,
    /// [`image_of`] el nombre de su programa.
    app: u64,
    /// Windows aún lo tiene, y desde cuándo se le ha pedido que lo quite.
    there: bool,
    asked: Option<f64>,
}

impl Card {
    /// No se ha quitado, ni aquí ni en Windows.
    fn stays(&self) -> bool {
        self.there && self.asked.is_none()
    }

    /// Por dónde va: el último, primero.
    fn rank(&self) -> Reverse<(i64, u32)> {
        Reverse((self.notice.at, self.notice.id))
    }
}

/// Los que se ven de cada programa sin pedir más.
const FEW: usize = 3;
/// Lo que se espera a que Windows quite uno antes de volver a enseñarlo, en segundos.
const PATIENCE: f64 = 5.0;

pub struct Notices {
    pub spanish: bool,
    /// Los programas de los que ya se tiene el icono, por [`image_of`] su nombre.
    pub images: BTreeSet<u64>,
    /// Lo que tiene marcado el teclado.
    pub hand: Hand,
    now: Time,
    /// El primer día del mes que se mira.
    month: Date,
    cards: Vec<Card>,
    /// Ninguno hasta que Windows contesta.
    allowed: Option<bool>,
    /// Los programas, en su orden: el que tuvo el último va primero, aunque se haya quitado.
    apps: Vec<(u64, Reverse<(i64, u32)>)>,
    /// Los programas de los que se ven todos.
    open: BTreeSet<u64>,
    pub(crate) stage: Stage,
}

/// 1970, en los días de [`Date::number`].
const EPOCH: i64 = 719_162;
const DAY: i64 = 86_400;

/// El primer día que hay, para cuando Windows da una hora imposible.
const FIRST: Date = Date { year: 1, month: 1, day: 1 };

fn date(t: &Time) -> Date {
    Date::new(t.year.into(), t.month.into(), t.day.into()).unwrap_or(FIRST)
}

/// Los segundos desde 1970 de una hora del equipo.
pub fn stamp(t: &Time) -> i64 {
    let seconds = i64::from(t.hour) * 3600 + i64::from(t.minute) * 60 + i64::from(t.second);
    (date(t).number() - EPOCH) * DAY + seconds
}

/// Cuándo llegó algo, dicho como se diría ahora.
pub fn ago(at: i64, now: &Time, spanish: bool) -> String {
    let Some(day) = Date::from_number((at.div_euclid(DAY)).saturating_add(EPOCH)) else { return String::new() };
    let second = at.rem_euclid(DAY);
    let time = Time {
        year: day.year as u16,
        month: day.month as u16,
        day: day.day as u16,
        weekday: day.weekday() as u16,
        hour: (second / 3600) as u16,
        minute: (second / 60 % 60) as u16,
        second: (second % 60) as u16,
    };
    let hour = time.format(if spanish { "%H:%M" } else { "%I:%M %p" }, spanish);
    let hour = if spanish { &hour } else { hour.trim_start_matches('0') };
    match (stamp(now) - at, date(now).number() - day.number()) {
        (..60, _) => if spanish { "Ahora" } else { "Now" }.into(),
        (s @ ..3600, _) => format!("{} min", s / 60),
        (_, 0) => hour.into(),
        (_, 1) => format!("{} {hour}", if spanish { "Ayer" } else { "Yesterday" }),
        (_, ..7) => format!("{} {hour}", time.format("%a", spanish)),
        _ => time.format(
            match (spanish, time.year == now.year) {
                (true, true) => "%e %b",
                (true, false) => "%e %b %Y",
                (false, true) => "%b %e",
                (false, false) => "%b %e, %Y",
            },
            spanish,
        ),
    }
}

fn open(target: &str) -> Do {
    Do::Run(Command::Open(target.into()))
}

impl Notices {
    pub fn new(spanish: bool, now: Time) -> Self {
        Self {
            spanish,
            images: BTreeSet::new(),
            hand: Hand::default(),
            now,
            month: Date { day: 1, ..date(&now) },
            cards: vec![],
            allowed: None,
            apps: vec![],
            open: BTreeSet::new(),
            stage: Stage::default(),
        }
    }

    fn say(&self, es: &str, en: &str) -> String {
        if self.spanish { es.into() } else { en.into() }
    }

    pub(crate) fn now(&self) -> &Time {
        &self.now
    }

    fn card(&self, id: u32) -> Option<&Card> {
        self.cards.iter().find(|c| c.notice.id == id)
    }

    pub(crate) fn notice(&self, id: u32) -> Option<&Notice> {
        self.card(id).map(|c| &c.notice)
    }

    /// Lo han quitado, aquí o en Windows.
    pub(crate) fn left(&self, id: u32) -> bool {
        self.card(id).is_none_or(|c| !c.stays())
    }

    /// Cómo se llama un programa.
    pub(crate) fn name(&self, app: u64) -> &str {
        self.cards.iter().find(|c| c.app == app).map_or("", |c| &c.notice.app)
    }

    /// Los que tiene de más un programa y no se ven. Ninguno si se ven siempre todos.
    pub(crate) fn extra(&self, app: u64) -> Option<usize> {
        let all = self.cards.iter().filter(|c| c.app == app && c.stays()).count();
        (all > FEW).then(|| if self.open.contains(&app) { 0 } else { all - FEW })
    }

    /// Los renglones de la lista, de arriba abajo, y si tienen que verse: también están los que se
    /// acaban de ir, en su sitio.
    pub(crate) fn rows(&self) -> Vec<(Row, bool)> {
        let mut rows = vec![];
        for (app, _) in &self.apps {
            let mut own: Vec<&Card> = self.cards.iter().filter(|c| c.app == *app).collect();
            own.sort_by_key(|c| c.rank());
            let most = if self.open.contains(app) { usize::MAX } else { FEW };
            rows.push((Row::Name(*app), own.iter().any(|c| c.stays())));
            let mut seen = 0;
            for c in own {
                seen += usize::from(c.stays());
                rows.push((Row::Card(c.notice.id), c.stays() && seen <= most));
            }
            rows.push((Row::More(*app), self.extra(*app).is_some()));
        }
        rows.push((Row::Empty, self.allowed == Some(true) && !self.any()));
        rows.push((Row::Locked, self.allowed == Some(false)));
        rows
    }

    /// Hay algún aviso.
    pub(crate) fn any(&self) -> bool {
        self.cards.iter().any(Card::stays)
    }

    /// Los que hay, para enseñarlos la próxima vez mientras Windows contesta. Nada si no se sabe.
    pub fn kept(&self) -> Option<Vec<Notice>> {
        let own = self.cards.iter().filter(|c| c.stays());
        (self.allowed == Some(true)).then(|| own.map(|c| c.notice.clone()).collect())
    }

    /// Olvida los que ya no están ni se ven.
    pub(crate) fn sweep(&mut self, seen: impl Fn(u32) -> bool) {
        self.cards.retain(|c| c.there || seen(c.notice.id));
        self.apps.retain(|(app, _)| self.cards.iter().any(|c| c.app == *app));
    }

    /// Si lo que marcaba el teclado se ha quitado, lo mismo del siguiente que quede; y si no hay, del
    /// anterior.
    fn settle(&mut self) {
        let Some(Dial::Note(on)) = self.hand.on else { return };
        let (row, same): (Row, fn(Row) -> Option<Note>) = match on {
            Note::Open(id) => (Row::Card(id), |r| r.card().map(Note::Open)),
            Note::Dismiss(id) => (Row::Card(id), |r| r.card().map(Note::Dismiss)),
            Note::DismissApp(app) => {
                (Row::Name(app), |r| if let Row::Name(app) = r { Some(Note::DismissApp(app)) } else { None })
            }
            Note::DismissAll if !self.any() => {
                self.hand.on = None;
                return;
            }
            _ => return,
        };
        let rows = self.rows();
        let at = rows.iter().position(|r| r.0 == row).unwrap_or_default();
        let (above, below) = rows.split_at(at);
        let near = below.iter().chain(above.iter().rev()).filter(|r| r.1);
        self.hand.on = near.filter_map(|r| same(r.0)).next().map(Dial::Note);
        self.stage.follow = true;
    }

    /// Quita esos, y se le pide a Windows que lo haga.
    fn dismiss(&mut self, now: f64, which: impl Fn(&Card) -> bool) -> Vec<Do> {
        let mut ids = vec![];
        for c in self.cards.iter_mut().filter(|c| c.stays() && which(c)) {
            c.asked = Some(now);
            ids.push(c.notice.id);
        }
        if ids.is_empty() { vec![] } else { vec![Do::Ask(Ask::Dismiss(ids))] }
    }

    /// El primer día del mes que se mira, y hoy.
    pub fn month(&self) -> Date {
        self.month
    }

    pub fn today(&self) -> Date {
        date(&self.now)
    }

    pub(crate) fn turn_to(&mut self, d: Date) {
        self.month = Date { day: 1, ..d };
    }

    /// Qué hora es. Si se mira el mes de hoy, al pasar al siguiente se sigue mirando el de hoy.
    pub fn tick(&mut self, now: Time) {
        let here = self.month == Date { day: 1, ..self.today() };
        self.now = now;
        self.stage.forget();
        if here {
            self.turn_to(self.today());
        }
    }
}

impl Board for Notices {
    fn draw(&mut self, k: &Kit) -> ((f32, f32), Scene) {
        self.show(k)
    }

    fn hand(&mut self) -> &mut Hand {
        &mut self.hand
    }

    fn list(&mut self) -> &mut Roll {
        &mut self.stage.list
    }

    fn stirs(&self) -> bool {
        self.stage.moving
    }

    fn rolls(&self) -> bool {
        self.stage.list.slides()
    }

    fn hear(&mut self, t: Tell, now: f64) {
        let list = match t {
            Tell::Notices(list) => list,
            Tell::Failed(Ask::Dismiss(ids)) => {
                self.cards.iter_mut().filter(|c| ids.contains(&c.notice.id)).for_each(|c| c.asked = None);
                return;
            }
            _ => return,
        };
        self.allowed = Some(list.is_some());
        let list = list.unwrap_or_default();
        for c in &mut self.cards {
            c.there = list.iter().any(|n| n.id == c.notice.id);
            // Si vuelve después de haberse ido, es otro. Y si no se quita, se enseña otra vez.
            c.asked = c.asked.filter(|at| c.there && now - at <= PATIENCE);
        }
        for n in list {
            let app = image_of(&n.aumid);
            let rank = Reverse((n.at, n.id));
            match self.apps.iter_mut().find(|a| a.0 == app) {
                Some(a) => a.1 = a.1.min(rank),
                None => self.apps.push((app, rank)),
            }
            match self.cards.iter_mut().find(|c| c.notice.id == n.id) {
                Some(c) => (c.app, c.notice) = (app, n),
                None => self.cards.push(Card { notice: n, app, there: true, asked: None }),
            }
        }
        self.apps.sort_by_key(|a| a.1);
        self.stage.forget();
        self.settle();
    }

    fn click(&mut self, d: Dial, now: f64) -> Vec<Do> {
        let Dial::Note(what) = d else { return vec![] };
        let does = match what {
            Note::Open(id) => {
                let card = self.card(id).filter(|c| c.stays() && c.notice.opens);
                let Some(target) = card.map(|c| format!("shell:AppsFolder\\{}", c.notice.aumid)) else {
                    return vec![];
                };
                let mut does = self.dismiss(now, |c| c.notice.id == id);
                does.push(open(&target));
                does
            }
            Note::Dismiss(id) => self.dismiss(now, |c| c.notice.id == id),
            Note::DismissApp(app) => self.dismiss(now, |c| c.app == app),
            Note::DismissAll => self.dismiss(now, |_| true),
            Note::More(app) => {
                if !self.open.remove(&app) {
                    self.open.insert(app);
                }
                vec![]
            }
            Note::Allow => vec![open("ms-settings:privacy-notifications")],
            Note::Settings => vec![open("ms-settings:notifications")],
            Note::Month(by) => {
                self.month.after(0, by.into(), 0).into_iter().for_each(|m| self.turn_to(m));
                vec![]
            }
            Note::Today => {
                self.turn_to(self.today());
                vec![]
            }
        };
        self.settle();
        does
    }

    fn menu(&self, d: Dial, _now: f64) -> Vec<Item<Do>> {
        let Dial::Note(what) = d else { return vec![] };
        let page = |icon, es, en, target| Item::new(icon, self.say(es, en), open(target));
        let note = |icon, text: String, n| Item::new(icon, text, Do::Note(n));
        let mut v = vec![];
        let app = match what {
            Note::Open(id) | Note::Dismiss(id) => {
                let card = self.card(id).filter(|c| c.stays());
                if let Some(n) = card.map(|c| &c.notice).filter(|n| n.opens) {
                    v.push(note("new", format!("{} {}", self.say("Abrir", "Open"), n.app), Note::Open(id)));
                }
                v.extend(card.map(|_| note("close", self.say("Quitar", "Dismiss"), Note::Dismiss(id))));
                card.map(|c| c.app)
            }
            Note::DismissApp(app) | Note::More(app) => Some(app),
            Note::Month(_) | Note::Today => {
                return vec![page("clock", "Fecha y hora", "Date and time", "ms-settings:dateandtime")];
            }
            _ => None,
        };
        if let Some(c) = app.and_then(|a| self.cards.iter().find(|c| c.stays() && c.app == a)) {
            let text = format!("{} {}", self.say("Quitar los de", "Dismiss all from"), c.notice.app);
            v.push(note("delete", text, Note::DismissApp(c.app)));
        } else if self.any() {
            v.push(note("delete", self.say("Quitar todos", "Dismiss all"), Note::DismissAll));
        }
        v.extend([
            Item::line(),
            page("window", "Ver en Windows", "See them in Windows", "ms-actioncenter:"),
            page("bell", "Notificaciones", "Notifications", "ms-settings:notifications"),
        ]);
        v
    }

    fn there(&self, d: Dial, _now: f64) -> bool {
        match d {
            Dial::Note(Note::Open(id) | Note::Dismiss(id)) => !self.left(id),
            Dial::Note(Note::DismissApp(app) | Note::More(app)) => self.cards.iter().any(|c| c.app == app && c.stays()),
            _ => true,
        }
    }

    fn key(&mut self, k: Key, now: f64, _moves: bool) -> Vec<Do> {
        let what = match (k, self.hand.on) {
            (Key::Escape, _) => return vec![Do::Close],
            (Key::More, Some(d)) => return vec![Do::Menu(d)],
            (Key::Act, Some(d)) => return self.click(d, now),
            (Key::PageUp, _) => Note::Month(-1),
            (Key::PageDown, _) => Note::Month(1),
            (Key::Delete, Some(Dial::Note(Note::Open(id) | Note::Dismiss(id)))) => Note::Dismiss(id),
            (Key::Delete, Some(Dial::Note(n @ Note::DismissApp(_)))) => n,
            (Key::Delete | Key::Back, _) => return vec![],
            (_, on) => {
                // Lo primero que se marca es un aviso, y no el botón que los borra todos.
                let first = self.rows().into_iter().filter(|r| r.1).find_map(|r| r.0.card());
                match first.filter(|_| on.is_none() && !matches!(k, Key::Previous | Key::End)) {
                    Some(id) => self.hand.on = Some(Dial::Note(Note::Open(id))),
                    None => _ = self.hand.go(k),
                }
                self.stage.follow = true;
                return vec![];
            }
        };
        self.click(Dial::Note(what), now)
    }

    /// Encima del calendario cambia de mes, y en lo demás mueve la lista.
    fn wheel(&mut self, turns: f32, lines: f32, _s: &Scene, at: (f32, f32), now: f64, moves: bool) -> Vec<Do> {
        let s = &mut self.stage;
        if at.1 < s.low {
            s.follow = false;
            s.list.wheel(turns, lines, now, moves);
            return vec![];
        }
        // Un panel táctil manda trozos pequeños: cada mes, una muesca. Al cambiar de sentido, de nuevo.
        let all = if turns * s.turned < 0.0 { turns } else { s.turned + turns };
        s.turned = all.fract();
        self.click(Dial::Note(Note::Month(-all.trunc() as i8)), now)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::menu;

    /// El lunes 28 de diciembre de 2026 a las 15:30.
    pub fn now() -> Time {
        Time { year: 2026, month: 12, day: 28, weekday: 1, hour: 15, minute: 30, second: 0 }
    }

    pub fn notice(id: u32, app: &str, before: i64) -> Notice {
        Notice {
            id,
            app: app.into(),
            aumid: format!("{app}!App"),
            title: format!("Título {id}"),
            body: format!("Cuerpo {id}"),
            at: stamp(&now()) - before,
            opens: true,
        }
    }

    /// Cinco de Correo, uno de Reloj y dos de Chat, que tiene el último.
    pub fn some() -> Vec<Notice> {
        let mut all: Vec<Notice> = (1..=5).map(|i| notice(i, "Correo", 600 * i64::from(i))).collect();
        all.extend([notice(6, "Reloj", 5000), notice(7, "Chat", 5), notice(8, "Chat", 90_000)]);
        all
    }

    pub fn told(all: Vec<Notice>) -> Notices {
        let mut n = Notices::new(true, now());
        n.hear(Tell::Notices(Some(all)), 0.0);
        n
    }

    /// Los que se ven, por programa.
    fn seen(n: &Notices) -> Vec<(String, Vec<u32>)> {
        let mut all: Vec<(String, Vec<u32>)> = vec![];
        for row in n.rows().into_iter().filter(|r| r.1).map(|r| r.0) {
            match row {
                Row::Name(app) => all.push((n.name(app).into(), vec![])),
                Row::Card(id) => all.last_mut().unwrap().1.push(id),
                _ => {}
            }
        }
        all
    }

    fn piles(all: &[(&str, &[u32])]) -> Vec<(String, Vec<u32>)> {
        all.iter().map(|(name, ids)| (name.to_string(), ids.to_vec())).collect()
    }

    /// Los renglones que se ven y no son de un aviso.
    fn others(n: &Notices) -> Vec<Row> {
        let own = |r: &Row| matches!(r, Row::More(_) | Row::Empty | Row::Locked);
        n.rows().into_iter().filter(|r| r.1).map(|r| r.0).filter(own).collect()
    }

    fn act(n: &mut Notices, what: Note) -> Vec<Do> {
        n.click(Dial::Note(what), 0.0)
    }

    fn gone(ids: &[u32]) -> Do {
        Do::Ask(Ask::Dismiss(ids.to_vec()))
    }

    fn of(app: &str) -> u64 {
        image_of(&format!("{app}!App"))
    }

    #[test]
    fn van_por_programa_y_el_ultimo_arriba() {
        let mut n = told(some());
        assert_eq!(seen(&n), piles(&[("Chat", &[7, 8]), ("Correo", &[1, 2, 3]), ("Reloj", &[6])]));
        let more = [Row::More(of("Correo"))];
        assert_eq!((others(&n), n.extra(of("Correo")), n.extra(of("Chat"))), (more.to_vec(), Some(2), None));
        assert_eq!(act(&mut n, Note::More(of("Correo"))), []);
        assert_eq!((seen(&n)[1].1.clone(), others(&n)), (vec![1, 2, 3, 4, 5], more.to_vec()));
        assert_eq!(n.extra(of("Correo")), Some(0), "ya se ven todos");
        act(&mut n, Note::More(of("Correo")));
        assert_eq!(seen(&n)[1].1, [1, 2, 3]);
        // Al quitar los que sobraban deja de ofrecerse ver más.
        act(&mut n, Note::Dismiss(1));
        assert_eq!((seen(&n)[1].1.clone(), n.extra(of("Correo"))), (vec![2, 3, 4], Some(1)));
        act(&mut n, Note::Dismiss(2));
        assert_eq!((seen(&n)[1].1.clone(), others(&n)), (vec![3, 4, 5], vec![]));
    }

    #[test]
    fn el_que_llega_sube_a_su_programa() {
        let mut n = told(some());
        let mut all = some();
        all.push(Notice { at: stamp(&now()) + 1, ..notice(9, "Reloj", 0) });
        n.hear(Tell::Notices(Some(all.clone())), 0.0);
        assert_eq!(seen(&n), piles(&[("Reloj", &[9, 6]), ("Chat", &[7, 8]), ("Correo", &[1, 2, 3])]));
        // De dos que llegan a la vez, el de número más alto.
        all.extend([notice(12, "Chat", 5), notice(11, "Chat", 5)]);
        n.hear(Tell::Notices(Some(all)), 0.0);
        assert_eq!(seen(&n)[1].1, [12, 11, 7]);
    }

    #[test]
    fn se_quita_uno_los_de_un_programa_o_todos() {
        let mut n = told(some());
        assert_eq!(act(&mut n, Note::Dismiss(7)), [gone(&[7])]);
        // Los programas no cambian de sitio aunque se quite el último aviso de uno.
        assert_eq!(seen(&n), piles(&[("Chat", &[8]), ("Correo", &[1, 2, 3]), ("Reloj", &[6])]));
        // También los que no se veían.
        assert_eq!(act(&mut n, Note::DismissApp(of("Correo"))), [gone(&[1, 2, 3, 4, 5])]);
        assert_eq!(seen(&n), piles(&[("Chat", &[8]), ("Reloj", &[6])]));
        assert_eq!(others(&n), []);
        assert_eq!(act(&mut n, Note::DismissAll), [gone(&[6, 8])]);
        assert_eq!((seen(&n), others(&n)), (vec![], vec![Row::Empty]));
        for what in [Note::DismissAll, Note::Dismiss(7), Note::Dismiss(99), Note::DismissApp(of("Correo"))] {
            assert_eq!(act(&mut n, what), [], "{what:?}");
        }
    }

    #[test]
    fn lo_que_se_quita_no_vuelve_a_salir_mientras_windows_lo_hace() {
        let mut n = told(some());
        n.click(Dial::Note(Note::Dismiss(7)), 1.0);
        let ids = |n: &Notices| seen(n).into_iter().flat_map(|p| p.1).collect::<BTreeSet<_>>();
        // Una lista leída antes de quitarlo.
        n.hear(Tell::Notices(Some(some())), 1.1);
        assert!(!ids(&n).contains(&7));
        n.hear(Tell::Notices(Some(some()[..6].to_vec())), 1.5);
        assert!(!ids(&n).contains(&7) && !ids(&n).contains(&8) && ids(&n).contains(&6));
        // Si Windows no quiso, vuelve; y si no dice nada, al cabo de un rato también.
        n.hear(Tell::Notices(Some(some())), 2.0);
        assert!(ids(&n).contains(&7), "es otro con el mismo número");
        n.click(Dial::Note(Note::Dismiss(8)), 3.0);
        n.hear(Tell::Failed(Ask::Dismiss(vec![8])), 3.2);
        assert!(ids(&n).contains(&8));
        n.click(Dial::Note(Note::Dismiss(8)), 4.0);
        n.hear(Tell::Notices(Some(some())), 4.0 + PATIENCE - 0.1);
        assert!(!ids(&n).contains(&8));
        n.hear(Tell::Notices(Some(some())), 4.0 + PATIENCE + 0.1);
        assert!(ids(&n).contains(&8));
        // De un programa que ya no tiene ninguno no queda nada.
        n.hear(Tell::Notices(Some(some()[..6].to_vec())), 15.0);
        n.sweep(|_| false);
        assert!(!n.rows().iter().any(|r| r.0 == Row::Name(of("Chat"))));
        assert_eq!(seen(&n), piles(&[("Correo", &[1, 2, 3]), ("Reloj", &[6])]));
        n.hear(Tell::Notices(Some(some()[5..6].to_vec())), 15.0);
        n.sweep(|_| false);
        assert_eq!(seen(&n), piles(&[("Reloj", &[6])]));
        // Uno que cambia se ve cambiado.
        let mut all = some();
        all[5].title = "Otra cosa".into();
        n.hear(Tell::Notices(Some(all)), 20.0);
        assert_eq!(n.notice(6).unwrap().title, "Otra cosa");
    }

    #[test]
    fn los_que_se_recuerdan_para_la_proxima_vez() {
        // Mientras no se sabe nada, nada.
        let mut n = Notices::new(true, now());
        assert_eq!(n.kept(), None);
        n.hear(Tell::Notices(Some(some())), 0.0);
        assert_eq!(n.kept(), Some(some()));
        // Los que se quitan no, aunque Windows aún no haya contestado, ni los que ya se han ido.
        act(&mut n, Note::Dismiss(8));
        assert_eq!(n.kept(), Some(some()[..7].to_vec()));
        n.hear(Tell::Notices(Some(some()[1..].to_vec())), 0.1);
        assert_eq!(n.kept(), Some(some()[1..7].to_vec()));
        act(&mut n, Note::DismissAll);
        assert_eq!(n.kept(), Some(vec![]));
        // Si ya no se pueden leer, tampoco.
        n.hear(Tell::Notices(None), 0.2);
        assert_eq!(n.kept(), None);
    }

    #[test]
    fn al_pulsar_uno_se_abre_su_programa_y_se_quita() {
        let mut n = told(some());
        let open = Do::Run(Command::Open("shell:AppsFolder\\Reloj!App".into()));
        // Primero se quita: al abrir algo se cierra el panel.
        assert_eq!(act(&mut n, Note::Open(6)), [gone(&[6]), open]);
        assert_eq!(seen(&n).len(), 2);
        // El que no tiene programa que abrir se queda, y el que no está no hace nada.
        let mut all = some();
        all[5].opens = false;
        let mut n = told(all);
        for id in [6, 99] {
            assert_eq!((act(&mut n, Note::Open(id)), seen(&n).len()), (vec![], 3));
        }
    }

    #[test]
    fn sabe_si_windows_deja_leerlos() {
        let mut n = Notices::new(true, now());
        assert_eq!(others(&n), [], "aún no se sabe");
        n.hear(Tell::Notices(None), 0.0);
        assert_eq!((others(&n), seen(&n)), (vec![Row::Locked], vec![]));
        n.hear(Tell::Notices(Some(vec![])), 0.0);
        assert_eq!(others(&n), [Row::Empty]);
        n.hear(Tell::Notices(Some(some())), 0.0);
        assert_eq!((others(&n), seen(&n).len()), (vec![Row::More(of("Correo"))], 3));
        // Si se le quita el permiso, dejan de verse.
        n.hear(Tell::Notices(None), 0.0);
        assert_eq!((others(&n), seen(&n)), (vec![Row::Locked], vec![]));
        let open = |t: &str| vec![Do::Run(Command::Open(t.into()))];
        assert_eq!(act(&mut n, Note::Allow), open("ms-settings:privacy-notifications"));
        assert_eq!(act(&mut n, Note::Settings), open("ms-settings:notifications"));
        // Lo que no es de este panel no hace nada.
        assert_eq!(n.click(Dial::Mute, 0.0), []);
        n.hear(Tell::Light(None), 0.0);
        n.hear(Tell::Failed(Ask::Wifi(true)), 0.0);
        assert_eq!(others(&n), [Row::Locked]);
    }

    #[test]
    fn se_dice_cuando_llego_cada_uno() {
        let t = now();
        let at = |before: i64, spanish| ago(stamp(&t) - before, &t, spanish);
        for (before, es, en) in [
            (0, "Ahora", "Now"),
            (59, "Ahora", "Now"),
            (-30, "Ahora", "Now"),
            (60, "1 min", "1 min"),
            (3599, "59 min", "59 min"),
            (3600, "14:30", "2:30 PM"),
            (15 * 3600 + 30 * 60, "00:00", "12:00 AM"),
            (15 * 3600 + 31 * 60, "Ayer 23:59", "Yesterday 11:59 PM"),
            (2 * 86_400, "sáb 15:30", "Sat 3:30 PM"),
            (6 * 86_400, "mar 15:30", "Tue 3:30 PM"),
            (7 * 86_400, "21 dic", "Dec 21"),
            (300 * 86_400, "3 mar", "Mar 3"),
            (400 * 86_400, "23 nov 2025", "Nov 23, 2025"),
        ] {
            assert_eq!((at(before, true).as_str(), at(before, false).as_str()), (es, en), "{before}");
        }
        // De la hora de hace un rato a la de ahora aunque cambie el día.
        let midnight = Time { hour: 0, minute: 10, ..t };
        assert_eq!(ago(stamp(&midnight) - 1200, &midnight, true), "20 min");
        // Una fecha imposible no rompe nada.
        assert_eq!(ago(i64::MIN, &t, true), "");
        let first = Time { year: 1970, month: 1, day: 2, weekday: 5, hour: 1, minute: 2, second: 3 };
        assert_eq!(stamp(&first), 86_400 + 3723);
    }

    #[test]
    fn el_calendario_pasa_de_mes() {
        let mut n = Notices::new(true, now());
        let month = |n: &Notices| (n.month().year, n.month().month, n.month().day);
        assert_eq!((month(&n), n.today()), ((2026, 12, 1), Date::new(2026, 12, 28).unwrap()));
        act(&mut n, Note::Month(1));
        assert_eq!(month(&n), (2027, 1, 1));
        act(&mut n, Note::Month(-1));
        act(&mut n, Note::Month(-1));
        assert_eq!(month(&n), (2026, 11, 1));
        assert_eq!(act(&mut n, Note::Today), []);
        assert_eq!(month(&n), (2026, 12, 1));
        // En las puntas del calendario se queda.
        n.turn_to(Date::new(9999, 12, 1).unwrap());
        act(&mut n, Note::Month(1));
        assert_eq!(month(&n), (9999, 12, 1));
        n.turn_to(Date::new(1, 1, 1).unwrap());
        act(&mut n, Note::Month(-1));
        assert_eq!(month(&n), (1, 1, 1));
        // Al llegar la medianoche cambia el día, y el mes solo si se estaba viendo el de hoy.
        let mut n = Notices::new(true, Time { day: 31, weekday: 4, ..now() });
        let next = Time { year: 2027, month: 1, day: 1, weekday: 5, ..now() };
        n.tick(next);
        assert_eq!((month(&n), n.today()), ((2027, 1, 1), Date::new(2027, 1, 1).unwrap()));
        act(&mut n, Note::Month(3));
        n.tick(Time { day: 2, weekday: 6, ..next });
        assert_eq!((month(&n), n.today().day), ((2027, 4, 1), 2));
    }

    #[test]
    fn se_sabe_si_un_aviso_o_su_programa_ya_no_estan() {
        let mut n = told(some());
        let (mail, clock) = (of("Correo"), of("Reloj"));
        let all = [Note::Open(6), Note::Dismiss(6), Note::DismissApp(clock), Note::More(clock)];
        let there = |n: &Notices, what: Note| n.there(Dial::Note(what), 0.0);
        all.iter().for_each(|d| assert!(there(&n, *d), "{d:?}"));
        act(&mut n, Note::Dismiss(6));
        all.iter().for_each(|d| assert!(!there(&n, *d), "{d:?}"));
        for d in [Note::Open(1), Note::DismissApp(mail), Note::Settings, Note::DismissAll, Note::Today] {
            assert!(there(&n, d), "{d:?}");
        }
    }

    #[test]
    fn cada_cosa_tiene_su_menu() {
        let n = told(some());
        let items = |d: Dial| menu::tidy(n.menu(d, 0.0));
        let find = |d, text: &str| {
            let item = items(d).into_iter().find(|i| i.text == text).unwrap_or_else(|| panic!("{text}"));
            if let menu::Does::Act(a) = item.does { a } else { panic!("{text}") }
        };
        let open = |t: &str| Do::Run(Command::Open(t.into()));
        let one = Dial::Note(Note::Open(7));
        assert_eq!(find(one, "Abrir Chat"), Do::Note(Note::Open(7)));
        assert_eq!(find(one, "Quitar"), Do::Note(Note::Dismiss(7)));
        assert_eq!(find(one, "Quitar los de Chat"), Do::Note(Note::DismissApp(of("Chat"))));
        assert_eq!(find(one, "Ver en Windows"), open("ms-actioncenter:"));
        assert_eq!(find(Dial::Note(Note::DismissAll), "Quitar todos"), Do::Note(Note::DismissAll));
        assert_eq!(find(Dial::Note(Note::Today), "Fecha y hora"), open("ms-settings:dateandtime"));
        for d in [one, Dial::Note(Note::More(of("Correo"))), Dial::Note(Note::DismissApp(of("Reloj")))] {
            assert_eq!(find(d, "Notificaciones"), open("ms-settings:notifications"));
        }
        // Sin avisos no hay nada que quitar, y todos los dibujos existen.
        let none = told(vec![]);
        assert!(!menu::tidy(none.menu(Dial::Note(Note::DismissAll), 0.0)).iter().any(|i| i.text.starts_with("Quitar")));
        for d in [one, Dial::Note(Note::DismissAll), Dial::Note(Note::Month(1)), Dial::Note(Note::Settings)] {
            let all = items(d);
            assert!(!all.is_empty());
            for i in all {
                assert!(i.icon.is_empty() || crate::panels::symbol(i.icon).is_some(), "{}", i.icon);
            }
        }
    }
}
