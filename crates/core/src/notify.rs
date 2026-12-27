//! Iconos de notificación: lo que los programas piden a la barra de Windows con
//! `Shell_NotifyIcon` y cómo se les avisa de los clics.
//!
//! Windows no documenta la forma de estos mensajes. Dónde va cada dato y qué
//! avisos lleva cada clic se aprendió de WinRust (MIT, © 2026 Lemxy).

/// Lo que ocupa una petición. Windows siempre la manda entera, también la de los
/// programas de 32 bits.
const REQUEST: usize = 964;

/// Nadie tiene tantos: es para que un programa estropeado no llene la memoria.
const MAX_ICONS: usize = 512;

type Guid = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Modify,
    Delete,
    /// Devolver el teclado a la barra tras cerrar un menú.
    Focus,
    Version(u32),
}

/// Con qué se reconoce un icono: por su GUID si tiene uno; si no, por su ventana
/// y su número.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub window: u32,
    pub id: u32,
    pub guid: Option<Guid>,
}

/// Lo que cuenta un programa. `None` es que no dice nada sobre ello.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub action: Action,
    pub key: Key,
    pub callback: Option<u32>,
    /// Cero es quedarse sin dibujo: así parpadean algunos.
    pub icon: Option<u32>,
    pub tip: Option<String>,
    /// Quiere que se enseñe su texto en vez de enseñar una ventana suya.
    pub plain_tip: bool,
    pub hidden: Option<bool>,
}

fn number(d: &[u8], at: usize) -> u32 {
    d.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes)
}

fn guid(d: &[u8], at: usize) -> Option<Guid> {
    d.get(at..at + 16)?.try_into().ok().filter(|g| *g != [0; 16])
}

impl Request {
    /// Lee una petición. La puede mandar cualquier programa: se comprueba todo.
    pub fn read(d: &[u8]) -> Option<Request> {
        if d.len() < REQUEST {
            return None;
        }
        let flags = number(d, 20);
        let told = |bit: u32| flags & bit != 0;
        let tip = || {
            let units = d[32..288].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b));
            String::from_utf16_lossy(&units.take_while(|u| *u != 0).collect::<Vec<_>>())
        };
        Some(Request {
            action: match number(d, 4) {
                0 => Action::Add,
                1 => Action::Modify,
                2 => Action::Delete,
                3 => Action::Focus,
                4 => Action::Version(number(d, 808)),
                _ => return None,
            },
            key: Key { window: number(d, 12), id: number(d, 16), guid: guid(d, 944).filter(|_| told(0x20)) },
            callback: told(1).then(|| number(d, 24)),
            icon: told(2).then(|| number(d, 28)),
            tip: told(4).then(tip),
            plain_tip: told(0x80),
            hidden: (told(8) && number(d, 292) & 1 != 0).then(|| number(d, 288) & 1 != 0),
        })
    }
}

/// Volumen, red y energía: los pone el propio Windows y Tessera ya los tiene.
pub fn is_system(k: &Key) -> bool {
    const REST: [u8; 15] = [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
    k.guid.is_some_and(|g| (0x73..=0x75).contains(&g[0]) && g[1..] == REST)
}

/// Un icono registrado. `P` es el dibujo, que cada sistema guarda a su manera.
#[derive(Debug)]
pub struct Icon<P> {
    pub key: Key,
    /// Proceso que lo registró.
    pub owner: u32,
    pub callback: u32,
    pub version: u32,
    pub picture: Option<P>,
    pub tip: String,
    pub plain_tip: bool,
    pub hidden: bool,
}

#[derive(Debug)]
pub struct Icons<P>(pub Vec<Icon<P>>);

impl<P> Default for Icons<P> {
    fn default() -> Self {
        Icons(vec![])
    }
}

/// Qué pasó con una petición.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub done: bool,
    /// Cambió algo que se ve.
    pub changed: bool,
}

impl<P> Icons<P> {
    pub fn find(&self, k: &Key) -> Option<usize> {
        self.0.iter().position(|i| match k.guid {
            Some(_) => i.key.guid == k.guid,
            None => i.key.guid.is_none() && (i.key.window, i.key.id) == (k.window, k.id),
        })
    }

    /// Cumple una petición. `owner` dice de qué proceso es una ventana, cero si ya
    /// no existe, y `copy` se queda con una copia del dibujo.
    pub fn apply(&mut self, r: &Request, owner: impl Fn(u32) -> u32, copy: impl FnOnce(u32) -> Option<P>) -> Outcome {
        let (yes, no) = (Outcome { done: true, changed: false }, Outcome::default());
        let at = self.find(&r.key);
        let pid = if r.key.window == 0 { 0 } else { owner(r.key.window) };
        // Un GUID es del proceso que lo registró mientras su ventana exista. Quien
        // actualiza el suyo puede no decir desde qué ventana lo hace.
        if let Some(i) = at.map(|i| &self.0[i])
            && r.key.window != 0
            && i.owner != pid
            && owner(i.key.window) != 0
        {
            return no;
        }
        let i = match (r.action, at) {
            (Action::Focus, _) => return yes,
            (Action::Delete, Some(i)) => {
                self.0.remove(i);
                return Outcome { done: true, changed: true };
            }
            // No está, que es lo que se pedía.
            (Action::Delete, None) => return yes,
            (Action::Version(v), Some(i)) => {
                self.0[i].version = v;
                return yes;
            }
            (Action::Version(_), None) => return no,
            (Action::Add | Action::Modify, Some(i)) => i,
            // Sin ventana o sin aviso no habría a quién contarle los clics.
            (Action::Add | Action::Modify, None) if pid == 0 || r.callback.is_none() => return no,
            (Action::Add | Action::Modify, None) => {
                // El programa rehízo su ventana: es el mismo icono de antes.
                let same = |i: &Icon<P>| {
                    i.owner == pid && (i.key.id, i.key.guid) == (r.key.id, r.key.guid) && owner(i.key.window) == 0
                };
                self.0.retain(|i| !same(i));
                if self.0.len() >= MAX_ICONS {
                    return no;
                }
                self.0.push(Icon {
                    key: r.key,
                    owner: pid,
                    callback: 0,
                    version: 0,
                    picture: None,
                    tip: String::new(),
                    plain_tip: false,
                    hidden: false,
                });
                self.0.len() - 1
            }
        };
        let mut changed = at.is_none();
        let icon = &mut self.0[i];
        if pid != 0 {
            (icon.key, icon.owner) = (r.key, pid);
        }
        icon.callback = r.callback.unwrap_or(icon.callback);
        match r.icon {
            Some(0) => changed |= icon.picture.take().is_some(),
            Some(h) => {
                // Si no se pudo copiar vale más el anterior que un hueco.
                if let Some(p) = copy(h) {
                    icon.picture = Some(p);
                    changed = true;
                }
            }
            None => {}
        }
        if let Some(tip) = &r.tip {
            changed |= icon.tip != *tip;
            icon.tip.clone_from(tip);
            icon.plain_tip = r.plain_tip;
        }
        if let Some(h) = r.hidden {
            changed |= icon.hidden != h;
            icon.hidden = h;
        }
        Outcome { done: true, changed }
    }
}

/// A qué ventanas se les pide su icono.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Who {
    #[default]
    Nobody,
    /// Las que no tienen ninguno apuntado. Hay programas que estrenan número cada vez que se les
    /// pide, y saldrían dos veces.
    Unknown,
    All,
}

/// Lo que se pide a las ventanas corrientes y a las que solo reciben mensajes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub usual: Who,
    pub silent: Who,
}

/// Cuándo se pide, para que cada programa conteste una vez. El Explorador llama a todas las ventanas
/// cuando tiene la barra lista, y hasta entonces dice que no a los iconos. Esa llamada no les llega
/// a las que solo reciben mensajes: se la repite Tessera.
#[derive(Debug, Default)]
pub struct Roll {
    begun: bool,
    /// La siguiente llamada que se oiga es la de Tessera.
    own: bool,
    placed: bool,
    called: bool,
}

impl Roll {
    /// Los programas ya encuentran antes a Tessera que al Explorador.
    pub fn placed(&mut self) -> Asked {
        self.placed = true;
        if !std::mem::replace(&mut self.begun, true) {
            self.own = true;
            return Asked { usual: Who::All, silent: Who::All };
        }
        // Si llamó antes, alguna pudo contestarle solo a él.
        if self.called { Asked { usual: Who::Unknown, silent: Who::All } } else { Asked::default() }
    }

    /// Alguien ha llamado a todas las ventanas.
    pub fn called(&mut self) -> Asked {
        if std::mem::take(&mut self.own) {
            return Asked::default();
        }
        self.called = true;
        if self.placed { Asked { usual: Who::Nobody, silent: Who::All } } else { Asked::default() }
    }

    /// El Explorador se ha cerrado.
    pub fn gone(&mut self) {
        (self.placed, self.called) = (false, false);
    }
}

/// Pregunta de `Shell_NotifyIconGetRect`: dónde está un icono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question {
    pub key: Key,
    /// Quiere su tamaño en vez de su esquina.
    pub size: bool,
}

impl Question {
    pub fn read(d: &[u8]) -> Option<Question> {
        let size = match (d.len() >= 40, number(d, 4)) {
            (true, 1) => false,
            (true, 2) => true,
            _ => return None,
        };
        Some(Question { key: Key { window: number(d, 16), id: number(d, 20), guid: guid(d, 24) }, size })
    }
}

/// Dos coordenadas en un solo número, como las espera Windows.
pub fn pack(x: i32, y: i32) -> i32 {
    (x & 0xFFFF) | y << 16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Left { double: bool },
    Right,
    Middle,
    Enter,
    Leave,
}

impl<P> Icon<P> {
    /// Avisos que recibe el programa, como los mandaría el Explorador: los dos
    /// parámetros de cada mensaje. `at` es el sitio del icono en la pantalla.
    pub fn tell(&self, g: Gesture, at: (i32, i32)) -> Vec<(usize, isize)> {
        let (modern, latest) = (self.version >= 3, self.version >= 4);
        // Con la última versión el programa puede enseñar su propia ventana al
        // pasar por encima, salvo que prefiera el texto.
        let own = latest && !self.plain_tip;
        let events: &[(u32, bool)] = match g {
            Gesture::Left { double } => &[(0x201, true), (0x202, true), (0x400, modern), (0x203, double)],
            Gesture::Right => &[(0x204, true), (0x205, true), (0x7B, modern)],
            Gesture::Middle => &[(0x207, true), (0x208, true)],
            Gesture::Enter => &[(0x200, true), (0x406, own)],
            Gesture::Leave => &[(0x407, own), (0x2A3, !latest)],
        };
        let pair = |event: u32| {
            if latest {
                (pack(at.0, at.1) as u32 as usize, (event | self.key.id << 16) as i32 as isize)
            } else {
                (self.key.id as usize, event as isize)
            }
        };
        events.iter().filter(|e| e.1).map(|e| pair(e.0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Guid = [9; 16];

    /// Petición como las que manda Windows.
    fn raw(action: u32, window: u32, id: u32, flags: u32) -> Vec<u8> {
        let mut d = vec![0u8; REQUEST];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, action);
        put(8, 956);
        put(12, window);
        put(16, id);
        put(20, flags);
        put(24, 0x8001);
        put(28, 77);
        put(288, 1);
        put(292, 1);
        put(808, 4);
        for (i, u) in "Año 😀".encode_utf16().enumerate() {
            d[32 + 2 * i..34 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        d[944..960].copy_from_slice(&G);
        d
    }

    fn req(action: u32, window: u32, id: u32, flags: u32) -> Request {
        Request::read(&raw(action, window, id, flags)).unwrap()
    }

    /// Las ventanas 10 a 19 son del proceso 1, las 20 a 29 del 2; la 13 ya no existe.
    fn pid(w: u32) -> u32 {
        if w == 13 { 0 } else { w / 10 }
    }

    fn apply(l: &mut Icons<u32>, r: &Request) -> (bool, bool) {
        let o = l.apply(r, pid, Some);
        (o.done, o.changed)
    }

    #[test]
    fn lee_solo_lo_que_se_dice() {
        let r = req(0, 10, 3, 0b111);
        assert_eq!((r.action, r.key), (Action::Add, Key { window: 10, id: 3, guid: None }));
        assert_eq!((r.callback, r.icon, r.tip.as_deref()), (Some(0x8001), Some(77), Some("Año 😀")));
        assert_eq!((r.hidden, r.plain_tip), (None, false));
        let r = req(1, 0, 0, 0x20 | 8 | 0x80);
        assert_eq!((r.key.guid, r.hidden, r.plain_tip), (Some(G), Some(true), true));
        assert_eq!((r.callback, r.icon, r.tip), (None, None, None));
        assert_eq!(req(4, 10, 3, 0).action, Action::Version(4));
    }

    #[test]
    fn lo_que_viene_mal_no_pasa() {
        assert_eq!(Request::read(&[]), None);
        assert_eq!(Request::read(&raw(0, 1, 1, 7)[..REQUEST - 1]), None);
        assert_eq!(Request::read(&raw(9, 1, 1, 7)), None);
        // Un texto que llena todo su hueco, sin final.
        let mut d = raw(0, 10, 1, 4);
        d[32..288].fill(b'a');
        assert_eq!(Request::read(&d).unwrap().tip.unwrap().chars().count(), 128);
        assert_eq!(Question::read(&[0; 39]), None);
        assert_eq!(Question::read(&[0; 40]), None);
    }

    #[test]
    fn se_anaden_cambian_y_quitan() {
        let mut l = Icons::default();
        assert_eq!(apply(&mut l, &req(0, 10, 1, 7)), (true, true));
        // Repetir lo mismo solo vuelve a traer el dibujo.
        assert_eq!(apply(&mut l, &req(1, 10, 1, 4)), (true, false));
        assert_eq!(apply(&mut l, &req(1, 10, 1, 8)), (true, true));
        assert!(l.0[0].hidden);
        assert_eq!(apply(&mut l, &req(4, 10, 1, 0)), (true, false));
        assert_eq!((l.0.len(), l.0[0].version, l.0[0].picture), (1, 4, Some(77)));
        // Parpadeo: sin dibujo y con él.
        let mut off = req(1, 10, 1, 2);
        off.icon = Some(0);
        assert_eq!(apply(&mut l, &off), (true, true));
        assert_eq!(l.0[0].picture, None);
        assert_eq!(apply(&mut l, &off), (true, false));
        assert_eq!(apply(&mut l, &req(2, 10, 1, 0)), (true, true));
        assert_eq!(apply(&mut l, &req(2, 10, 1, 0)), (true, false));
        assert!(l.0.is_empty());
    }

    #[test]
    fn uno_desconocido_se_adopta_solo_si_se_le_puede_avisar() {
        let mut l = Icons::default();
        assert_eq!(apply(&mut l, &req(1, 10, 1, 4)), (false, false));
        assert_eq!(apply(&mut l, &req(4, 10, 1, 0)), (false, false));
        assert_eq!(apply(&mut l, &req(0, 0, 1, 7)), (false, false));
        assert_eq!(apply(&mut l, &req(0, 13, 1, 7)), (false, false));
        assert_eq!(apply(&mut l, &req(1, 10, 1, 7)), (true, true));
        assert_eq!(l.0.len(), 1);
    }

    #[test]
    fn el_guid_es_de_quien_lo_registro() {
        let mut l = Icons::default();
        apply(&mut l, &req(0, 10, 1, 0x27));
        // Otro proceso no se lo queda ni lo borra.
        assert_eq!(apply(&mut l, &req(1, 20, 1, 0x27)), (false, false));
        assert_eq!(apply(&mut l, &req(2, 20, 1, 0x20)), (false, false));
        // Sin decir la ventana, vale; y desde otra ventana suya, también.
        assert_eq!(apply(&mut l, &req(1, 0, 0, 0x22)), (true, true));
        assert_eq!(l.0[0].key.window, 10);
        assert_eq!(apply(&mut l, &req(1, 11, 5, 0x27)), (true, true));
        assert_eq!((l.0.len(), l.0[0].key.window, l.0[0].key.id), (1, 11, 5));
        // Con la ventana del dueño cerrada queda libre.
        l.0[0].key.window = 13;
        assert_eq!(apply(&mut l, &req(0, 20, 1, 0x27)), (true, true));
        assert_eq!((l.0.len(), l.0[0].owner), (1, 2));
        // El mismo número sin GUID es otro icono.
        assert_eq!(apply(&mut l, &req(0, 20, 1, 7)), (true, true));
        assert_eq!(l.0.len(), 2);
    }

    #[test]
    fn un_programa_que_rehace_su_ventana_no_duplica_su_icono() {
        let mut l = Icons::default();
        apply(&mut l, &req(0, 10, 1, 7));
        l.0[0].key.window = 13;
        apply(&mut l, &req(0, 12, 1, 7));
        assert_eq!((l.0.len(), l.0[0].key.window), (1, 12));
        // Dos ventanas vivas con el mismo número son dos iconos.
        apply(&mut l, &req(0, 11, 1, 7));
        assert_eq!(l.0.len(), 2);
    }

    #[test]
    fn un_programa_estropeado_no_llena_la_memoria() {
        let mut l = Icons::default();
        for id in 0..2 * MAX_ICONS as u32 {
            assert_eq!(apply(&mut l, &req(0, 10, id, 7)).0, (id as usize) < MAX_ICONS);
        }
        assert_eq!(l.0.len(), MAX_ICONS);
    }

    #[test]
    fn los_clics_llegan_como_los_del_explorador() {
        let mut l = Icons::default();
        apply(&mut l, &req(0, 10, 3, 7));
        let i = &mut l.0[0];
        let left = Gesture::Left { double: false };
        assert_eq!(i.tell(left, (5, 6)), [(3, 0x201), (3, 0x202)]);
        assert_eq!(i.tell(Gesture::Left { double: true }, (5, 6)).last(), Some(&(3, 0x203)));
        assert_eq!(i.tell(Gesture::Leave, (5, 6)), [(3, 0x2A3)]);
        i.version = 3;
        assert_eq!(i.tell(Gesture::Right, (5, 6)), [(3, 0x204), (3, 0x205), (3, 0x7B)]);
        i.version = 4;
        // Un monitor a la izquierda del principal tiene coordenadas negativas.
        let at = pack(-112, 776) as u32 as usize;
        assert_eq!((at as i16, (at >> 16) as i16), (-112, 776));
        assert_eq!(i.tell(left, (-112, 776)), [(at, 0x3_0201), (at, 0x3_0202), (at, 0x3_0400)]);
        assert_eq!(i.tell(Gesture::Enter, (0, 0)), [(0, 0x3_0200), (0, 0x3_0406)]);
        i.plain_tip = true;
        assert_eq!(i.tell(Gesture::Enter, (0, 0)), [(0, 0x3_0200)]);
        assert_eq!(i.tell(Gesture::Leave, (0, 0)), []);
    }

    #[test]
    fn se_pregunta_por_la_esquina_o_por_el_tamano() {
        let mut d = [0u8; 40];
        d[4] = 1;
        d[16] = 10;
        d[20] = 3;
        let key = Key { window: 10, id: 3, guid: None };
        assert_eq!(Question::read(&d), Some(Question { key, size: false }));
        d[4] = 2;
        d[24..40].copy_from_slice(&G);
        assert_eq!(Question::read(&d), Some(Question { key: Key { guid: Some(G), ..key }, size: true }));
        let mut l = Icons::default();
        apply(&mut l, &req(0, 10, 3, 0x27));
        assert_eq!(l.find(&Key { window: 0, id: 0, guid: Some(G) }), Some(0));
        assert_eq!(l.find(&key), None);
    }

    #[test]
    fn se_pregunta_a_cada_programa_una_vez() {
        let (nobody, silent) = (Asked::default(), Asked { usual: Who::Nobody, silent: Who::All });
        // Al empezar, a todos. Tessera oye también esa llamada suya.
        let mut r = Roll::default();
        assert_eq!(r.placed(), Asked { usual: Who::All, silent: Who::All });
        assert_eq!(r.called(), nobody);
        // El Explorador se reinicia. Hasta que llama a todos dice que no a los iconos.
        r.gone();
        assert_eq!(r.placed(), nobody);
        assert_eq!(r.called(), silent);
        // Si llama antes de que Tessera esté delante, pudieron hablar solo con él.
        r.gone();
        assert_eq!(r.called(), nobody);
        assert_eq!(r.placed(), Asked { usual: Who::Unknown, silent: Who::All });
        // Vuelve a llamar sin reiniciarse, y a las de siempre les llega.
        assert_eq!(r.called(), silent);
        // Lo que se oyó del anterior no vale para el siguiente.
        r.gone();
        r.called();
        r.gone();
        assert_eq!(r.placed(), nobody);
    }

    #[test]
    fn se_reconocen_los_iconos_del_propio_windows() {
        // {7820AE74-23E3-4229-82C1-E41CB67D5B9C}
        let red = [0x74, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
        let key = |g| Key { window: 1, id: 1, guid: Some(g) };
        assert!(is_system(&key(red)));
        assert!(!is_system(&key(G)));
        assert!(!is_system(&Key { window: 1, id: 1, guid: None }));
    }
}
