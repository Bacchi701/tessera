//! Lo que se elige una vez en el explorador y se recuerda: cómo se ve cada carpeta, las columnas, los paneles y las
//! carpetas ancladas.

use crate::folder::{By, Order, Show};
use crate::route;
use crate::tab::{Form, Place, View};
use serde::{Deserialize, Serialize};

/// Los tamaños que puede tener un icono, en puntos.
pub const SIZES: [u16; 6] = [48, 64, 96, 128, 192, 256];
/// Las columnas que puede haber además del nombre, en su orden.
pub const COLUMNS: [By; 4] = [By::Changed, By::Kind, By::Size, By::Made];
/// Lo que puede medir una de ellas, el panel de al lado y el de detalles.
pub const WIDE: (f32, f32) = (60.0, 800.0);
const SIDE: (f32, f32) = (140.0, 480.0);
pub(crate) const FACTS: (f32, f32) = (200.0, 480.0);
/// Las carpetas de las que se recuerda cómo se ven.
const OWN: usize = 300;

/// Una carpeta de las que hace Windows para cada persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Known {
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
}

/// Dónde está una de ellas y cómo se llama.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usual {
    pub what: Known,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// Se ve.
    pub on: bool,
    pub wide: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    changed: Column,
    kind: Column,
    size: Column,
    made: Column,
}

impl Default for Columns {
    fn default() -> Self {
        let column = |on, wide| Column { on, wide };
        Self {
            changed: column(true, 150.0),
            kind: column(true, 160.0),
            size: column(true, 90.0),
            made: column(false, 150.0),
        }
    }
}

impl Columns {
    /// Ninguna para el nombre, que se ve siempre y se queda con lo que sobre.
    pub fn get(&self, by: By) -> Option<Column> {
        Some(match by {
            By::Name => return None,
            By::Changed => self.changed,
            By::Kind => self.kind,
            By::Size => self.size,
            By::Made => self.made,
        })
    }

    pub fn change(&mut self, by: By, f: impl FnOnce(&mut Column)) {
        let own = match by {
            By::Name => return,
            By::Changed => &mut self.changed,
            By::Kind => &mut self.kind,
            By::Size => &mut self.size,
            By::Made => &mut self.made,
        };
        f(own);
        let usual = Self::default().get(by).map_or(WIDE.0, |c| c.wide);
        own.wide = within(own.wide, WIDE, usual);
    }
}

/// Cómo se ve una carpeta, si se ha cambiado.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    path: String,
    form: Form,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// La que se ha cambiado la última, al final.
    forms: Vec<Own>,
    /// Cómo se ven todas las demás, si se ha pedido que sean iguales.
    form: Option<Form>,
    pub columns: Columns,
    /// El panel de al lado, y el de detalles.
    pub side: bool,
    pub side_wide: f32,
    pub facts: bool,
    pub facts_wide: f32,
    /// Las ancladas. Mientras no se toquen, las que haya en el explorador de Windows.
    pins: Option<Vec<String>>,
    /// Lo que se enseña, y si en el inicio salen los archivos recientes. Mientras no se toque, como esté puesto en
    /// Windows.
    hidden: Option<bool>,
    exts: Option<bool>,
    recent: Option<bool>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            forms: vec![],
            form: None,
            columns: Columns::default(),
            side: true,
            side_wide: 200.0,
            facts: false,
            facts_wide: 260.0,
            pins: None,
            hidden: None,
            exts: None,
            recent: None,
        }
    }
}

/// Lo que viene de un archivo puede no ser ni un número.
fn within(v: f32, (least, most): (f32, f32), usual: f32) -> f32 {
    if v.is_finite() { v.clamp(least, most) } else { usual }
}

impl Prefs {
    /// Con todo en su sitio: el archivo del que sale lo puede cambiar cualquiera.
    pub fn tidy(mut self) -> Self {
        COLUMNS.iter().for_each(|by| self.columns.change(*by, |_| {}));
        self.side_to(self.side_wide);
        self.facts_to(self.facts_wide);
        for own in std::mem::take(&mut self.forms) {
            self.remember(own.path, tidy(own.form));
        }
        self.form = self.form.map(tidy);
        if let Some(pins) = self.pins.take() {
            self.pins = Some(vec![]);
            pins.iter().for_each(|p| self.pin(p, true, &[]));
        }
        self
    }

    pub fn side_to(&mut self, wide: f32) {
        self.side_wide = within(wide, SIDE, Self::default().side_wide);
    }

    pub fn facts_to(&mut self, wide: f32) {
        self.facts_wide = within(wide, FACTS, Self::default().facts_wide);
    }

    // ---------------------------------------------------------------- cómo se ve una carpeta

    /// Cómo se vería sin haberla tocado: lo descargado, lo último primero; las fotos y los vídeos, en
    /// grande; lo demás, en filas.
    fn usual(&self, path: &str, known: &[Usual]) -> Form {
        let is_in = |what: Known| known.iter().any(|k| k.what == what && route::is_in(path, &k.path));
        let is = |what: Known| known.iter().any(|k| k.what == what && route::is_same(path, &k.path));
        if let Some(form) = self.form {
            form
        } else if is(Known::Downloads) {
            Form { order: Order { by: By::Changed, up: false, group: Some(By::Changed) }, ..Form::default() }
        } else if is_in(Known::Pictures) || is_in(Known::Videos) {
            Form { view: View::Icons(128), ..Form::default() }
        } else {
            Form::default()
        }
    }

    pub fn form(&self, place: &Place, known: &[Usual]) -> Form {
        let Some(path) = place.path() else { return Form::default() };
        let own = self.forms.iter().find(|o| route::is_same(&o.path, path));
        own.map_or_else(|| self.usual(path, known), |o| o.form)
    }

    /// Recuerda cómo se ve ahora una. Devuelve si hay algo que guardar.
    pub fn set_form(&mut self, place: &Place, form: Form, known: &[Usual]) -> bool {
        let Some(path) = place.path().filter(|_| self.form(place, known) != form) else { return false };
        self.forms.retain(|o| !route::is_same(&o.path, path));
        if self.usual(path, known) != form {
            self.remember(path.into(), form);
        }
        true
    }

    fn remember(&mut self, path: String, form: Form) {
        self.forms.retain(|o| !route::is_same(&o.path, &path));
        self.forms.push(Own { path, form });
        let more = self.forms.len().saturating_sub(OWN);
        self.forms.drain(..more);
    }

    /// Todas se ven así.
    pub fn is_same(&self, form: Form) -> bool {
        self.form == Some(form) && self.forms.is_empty()
    }

    /// Que se vean todas así o, si ya lo hacen, cada una como venga de serie.
    pub fn same(&mut self, form: Form) {
        self.form = (!self.is_same(form)).then_some(form);
        self.forms.clear();
    }

    // ---------------------------------------------------------------- lo que se enseña

    pub fn show(&self, windows: Show) -> Show {
        let hidden = self.hidden.unwrap_or(windows.hidden);
        Show { hidden, exts: self.exts.unwrap_or(windows.exts), ..windows }
    }

    /// Enseña los ocultos, o deja de hacerlo. Si queda como en Windows, vuelve a seguirlo.
    pub fn turn_hidden(&mut self, windows: Show) {
        let on = !self.show(windows).hidden;
        self.hidden = (on != windows.hidden).then_some(on);
    }

    pub fn turn_exts(&mut self, windows: Show) {
        let on = !self.show(windows).exts;
        self.exts = (on != windows.exts).then_some(on);
    }

    pub fn has_recent(&self, windows: bool) -> bool {
        self.recent.unwrap_or(windows)
    }

    pub fn turn_recent(&mut self, windows: bool) {
        let on = !self.has_recent(windows);
        self.recent = (on != windows).then_some(on);
    }

    // ---------------------------------------------------------------- las ancladas

    /// `first` son las del explorador de Windows.
    pub fn pins<'a>(&'a self, first: &'a [String]) -> &'a [String] {
        self.pins.as_deref().unwrap_or(first)
    }

    pub fn is_pinned(&self, path: &str, first: &[String]) -> bool {
        self.pins(first).iter().any(|p| route::is_same(p, path))
    }

    pub fn pin(&mut self, path: &str, on: bool, first: &[String]) {
        if on == self.is_pinned(path, first) || path.is_empty() {
            return;
        }
        let pins = self.pins.get_or_insert_with(|| first.to_vec());
        if on { pins.push(path.into()) } else { pins.retain(|p| !route::is_same(p, path)) }
    }

    /// Cambia una de puesto.
    pub fn bring(&mut self, from: usize, to: usize, first: &[String]) {
        let pins = self.pins.get_or_insert_with(|| first.to_vec());
        if from < pins.len() && to < pins.len() {
            let pin = pins.remove(from);
            pins.insert(to, pin);
        }
    }
}

/// Una forma de las que hay.
pub(crate) fn tidy(form: Form) -> Form {
    let view = match form.view {
        View::Rows => View::Rows,
        View::Icons(side) => View::Icons(SIZES.into_iter().min_by_key(|s| s.abs_diff(side)).unwrap_or(side)),
    };
    Form { view, ..form }
}

/// El tamaño de al lado: de los detalles se pasa a los iconos más pequeños.
pub fn zoom(view: View, up: bool) -> View {
    let at = match view {
        View::Rows => 0,
        View::Icons(side) => 1 + SIZES.iter().take_while(|s| **s < side).count(),
    };
    match if up { (at + 1).min(SIZES.len()) } else { at.saturating_sub(1) } {
        0 => View::Rows,
        n => View::Icons(SIZES[n - 1]),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn known() -> Vec<Usual> {
        let one = |what, path: &str, name: &str| Usual { what, path: path.into(), name: name.into() };
        vec![
            one(Known::Downloads, r"C:\Users\yo\Downloads", "Descargas"),
            one(Known::Pictures, r"C:\Users\yo\Pictures", "Imágenes"),
            one(Known::Videos, r"C:\Users\yo\Videos", "Vídeos"),
            one(Known::Documents, r"C:\Users\yo\Documents", "Documentos"),
        ]
    }

    fn at(path: &str) -> Place {
        Place::Folder(path.into())
    }

    const ICONS: Form = Form { view: View::Icons(64), order: Order { by: By::Size, up: false, group: None } };

    #[test]
    fn cada_carpeta_se_ve_a_su_manera() {
        let (mut p, known) = (Prefs::default(), known());
        let form = |p: &Prefs, path: &str| p.form(&at(path), &known);
        let new = Form { order: Order { by: By::Changed, up: false, group: Some(By::Changed) }, ..Form::default() };
        assert_eq!(form(&p, r"c:\users\YO\downloads"), new);
        assert_eq!(form(&p, r"C:\Users\yo\Downloads\cosas"), Form::default(), "solo ella");
        for path in [r"C:\Users\yo\Pictures", r"C:\Users\yo\Pictures\2026\playa", r"C:\Users\yo\Videos"] {
            assert_eq!(form(&p, path), Form { view: View::Icons(128), ..Form::default() }, "{path}");
        }
        assert_eq!((form(&p, r"C:\"), p.form(&Place::Home, &known)), (Form::default(), Form::default()));
        // La que se cambia, y solo ella.
        assert!(p.set_form(&at(r"C:\uno"), ICONS, &known));
        assert!(!p.set_form(&at(r"C:\UNO"), ICONS, &known), "ya estaba así");
        assert_eq!((form(&p, r"C:\Uno"), form(&p, r"C:\uno\dos")), (ICONS, Form::default()));
        assert!(!p.set_form(&Place::Home, ICONS, &known));
        // Dejarla como venía es olvidarla.
        assert!(p.set_form(&at(r"C:\uno"), Form::default(), &known));
        assert_eq!(p, Prefs::default());
        assert!(p.set_form(&at(r"C:\Users\yo\Downloads"), Form::default(), &known));
        assert_eq!(form(&p, r"C:\Users\yo\Downloads"), Form::default());
        // Se recuerdan las trescientas últimas.
        let mut p = Prefs::default();
        for i in 0..=OWN {
            p.set_form(&at(&format!(r"C:\{i}")), ICONS, &known);
            p.set_form(&at(r"C:\1"), if i % 2 == 0 { ICONS } else { new }, &known);
        }
        assert_eq!((p.forms.len(), form(&p, r"C:\0"), form(&p, r"C:\1")), (OWN, Form::default(), ICONS));
        assert_eq!(form(&p, r"C:\2"), ICONS);
    }

    #[test]
    fn todas_iguales() {
        let (mut p, known) = (Prefs::default(), known());
        p.set_form(&at(r"C:\uno"), Form::default(), &known);
        p.set_form(&at(r"C:\dos"), Form { view: View::Icons(256), ..Form::default() }, &known);
        assert!(!p.is_same(ICONS));
        p.same(ICONS);
        assert!(p.is_same(ICONS) && !p.is_same(Form::default()));
        for path in [r"C:\uno", r"C:\dos", r"C:\Users\yo\Downloads"] {
            assert_eq!(p.form(&at(path), &known), ICONS, "{path}");
        }
        // Si luego se cambia una, ya no lo son.
        p.set_form(&at(r"C:\dos"), Form::default(), &known);
        assert!(!p.is_same(ICONS) && p.form(&at(r"C:\tres"), &known) == ICONS);
        p.same(ICONS);
        // Y otra vez es dejarlo como venía.
        p.same(ICONS);
        assert_eq!(p, Prefs::default());
    }

    #[test]
    fn lo_que_se_ensena_sigue_a_windows_mientras_no_se_toque() {
        let windows = |hidden, exts| Show { hidden, guarded: true, exts };
        let mut p = Prefs::default();
        assert_eq!(p.show(windows(true, false)), windows(true, false));
        p.turn_hidden(windows(false, false));
        assert_eq!(p.show(windows(false, false)), windows(true, false));
        p.turn_exts(windows(false, false));
        assert_eq!(p.show(windows(false, false)), windows(true, true));
        assert_eq!(p.show(windows(false, true)), windows(true, true));
        assert!(p.has_recent(true) && !p.has_recent(false));
        p.turn_recent(true);
        assert!(!p.has_recent(true) && !p.has_recent(false));
        // Al volver a dejarlo como en Windows, vuelve a seguirlo.
        p.turn_hidden(windows(false, false));
        p.turn_exts(windows(false, false));
        p.turn_recent(false);
        assert!(p.has_recent(true) && p.has_recent(false));
        p.turn_recent(false);
        assert_eq!(p, Prefs::default());
    }

    #[test]
    fn las_ancladas() {
        let first = [r"C:\Users\yo\Desktop".to_string(), r"C:\Users\yo\Downloads".to_string()];
        let mut p = Prefs::default();
        assert_eq!(p.pins(&first), first);
        assert!(p.is_pinned(r"c:\users\yo\desktop", &first) && !p.is_pinned(r"C:\x", &first));
        p.pin(r"C:\x", false, &first);
        p.pin(r"C:\users\yo\desktop", true, &first);
        assert_eq!(p, Prefs::default(), "nada que cambiar");
        p.pin(r"C:\x", true, &first);
        assert_eq!(p.pins(&first), [&first[0], &first[1], r"C:\x"]);
        p.pin(r"c:\USERS\yo\desktop", false, &first);
        assert_eq!(p.pins(&first), [&first[1], r"C:\x"]);
        p.bring(0, 1, &first);
        assert_eq!(p.pins(&first), [r"C:\x", &first[1]]);
        p.bring(0, 2, &first);
        p.bring(2, 0, &first);
        assert_eq!(p.pins(&first), [r"C:\x", &first[1]]);
        // Quitarlas todas no es volver a las de Windows, tampoco al leerlo otra vez.
        p.pin(r"C:\x", false, &first);
        p.pin(&first[1], false, &first);
        assert_eq!((p.pins(&first), p.clone().tidy().pins(&first)), (&[][..], &[][..]));
        let mut p = Prefs::default();
        p.bring(1, 0, &first);
        assert_eq!(p.pins(&first), [&*first[1], &*first[0]]);
    }

    #[test]
    fn las_columnas() {
        let mut c = Columns::default();
        assert_eq!((c.get(By::Name), c.get(By::Size)), (None, Some(Column { on: true, wide: 90.0 })));
        c.change(By::Size, |c| c.on = false);
        c.change(By::Made, |c| *c = Column { on: true, wide: 10.0 });
        c.change(By::Kind, |c| c.wide = 5000.0);
        c.change(By::Changed, |c| c.wide = f32::NAN);
        c.change(By::Name, |_| unreachable!());
        let all = COLUMNS.map(|by| c.get(by).map(|c| (c.on, c.wide)));
        assert_eq!(all, [Some((true, 150.0)), Some((true, 800.0)), Some((false, 90.0)), Some((true, 60.0))]);
    }

    #[test]
    fn los_tamanos_de_uno_en_uno() {
        let mut v = View::Rows;
        let mut all = vec![];
        for _ in 0..8 {
            v = zoom(v, true);
            all.push(v);
        }
        let icons = [48, 64, 96, 128, 192, 256, 256, 256].map(View::Icons);
        assert_eq!(all, icons);
        assert_eq!((zoom(View::Icons(96), false), zoom(View::Icons(48), false)), (View::Icons(64), View::Rows));
        assert_eq!(zoom(View::Rows, false), View::Rows);
    }

    /// El archivo lo puede haber tocado cualquiera, o ser de otra versión.
    #[test]
    fn un_archivo_raro() {
        let odd = Form { view: View::Icons(7), ..ICONS };
        let own = |path: &str, form| Own { path: path.into(), form };
        let mut p = Prefs {
            forms: vec![own(r"C:\a", odd), own(r"C:\b", ICONS), own(r"C:\A", Form::default())],
            form: Some(Form { view: View::Icons(1000), ..ICONS }),
            side_wide: 1e30,
            facts_wide: -3.0,
            pins: Some(["C:\\a", "", "c:\\A", "C:\\b"].map(String::from).to_vec()),
            ..Prefs::default()
        };
        p.columns.size.wide = f32::INFINITY;
        p.columns.made.wide = -5.0;
        let p = p.tidy();
        assert_eq!(p.forms, [own(r"C:\b", ICONS), own(r"C:\A", Form::default())]);
        assert_eq!(p.form, Some(Form { view: View::Icons(256), ..ICONS }));
        assert_eq!((p.side_wide, p.facts_wide), (SIDE.1, FACTS.0));
        assert_eq!((p.columns.size.wide, p.columns.made.wide), (90.0, WIDE.0));
        assert_eq!(p.pins(&[]), [r"C:\a", r"C:\b"]);
        let odd_wide = Prefs { side_wide: f32::NAN, facts_wide: f32::NAN, ..Prefs::default() };
        assert_eq!(odd_wide.tidy(), Prefs::default());
        let one = Prefs { forms: vec![own(r"C:\a", odd)], ..Prefs::default() }.tidy();
        assert_eq!(one.forms, [own(r"C:\a", Form { view: View::Icons(48), ..ICONS })]);
        assert_eq!(Prefs::default().tidy(), Prefs::default());
    }
}
