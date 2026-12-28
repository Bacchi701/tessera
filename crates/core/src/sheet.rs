//! Hoja de atajos: qué hace cada tecla, sacado de la configuración de cada uno para que
//! diga siempre la verdad.

use crate::command::{Command, Panel, Power};
use crate::config::Settings;
use crate::keys::{self, Chord};
use crate::panels::Look;
use crate::ui::{Align, Measure, RectF, Scene};

/// Una explicación y las combinaciones que la hacen, cada una con sus teclas.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    pub combos: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

const TESSERA: usize = 0;
const APPS: usize = 1;
const WINDOWS: usize = 2;
const SPACES: usize = 3;
const SYSTEM: usize = 4;

/// Lo que sigue haciendo Windows por su cuenta y conviene recordar.
const KEPT: [(&str, &str, &str); 8] = [
    ("win+e", "Explorador de archivos", "File Explorer"),
    ("win+i", "Configuración de Windows", "Windows settings"),
    ("ctrl+shift+esc", "Administrador de tareas", "Task Manager"),
    ("win+shift+s", "Capturar la pantalla", "Screenshot"),
    ("win+v", "Lo último que copiaste", "Clipboard history"),
    ("win+period", "Emojis y símbolos", "Emoji and symbols"),
    ("win+d", "Mostrar el escritorio", "Show the desktop"),
    ("win+l", "Bloquear", "Lock"),
];

/// Grupo y explicación de una orden. Las que solo se distinguen en un número o en una
/// dirección comparten la suya.
fn about(c: &Command, spanish: bool) -> Option<(usize, String)> {
    let tr = |es: &str, en: &str| if spanish { es.to_string() } else { en.to_string() };
    let stem = |s: &str| {
        let name = s.rsplit(['\\', '/']).next().unwrap_or(s);
        name.strip_suffix(".exe").unwrap_or(name).to_string()
    };
    Some(match c {
        Command::Panel(Panel::Launcher) => (TESSERA, tr("Inicio y búsqueda", "Start and search")),
        Command::Overview => (TESSERA, tr("Todas las ventanas a la vista", "See every window")),
        Command::Panel(Panel::Controls) => (TESSERA, tr("Centro de control", "Control center")),
        Command::Panel(Panel::Notices) => (TESSERA, tr("Notificaciones y calendario", "Notifications and calendar")),
        Command::Panel(Panel::Tray) => (TESSERA, tr("Iconos ocultos", "Hidden icons")),
        Command::QuickMenu => (TESSERA, tr("Herramientas de Windows", "Windows tools")),
        Command::Panel(Panel::Keys) => (TESSERA, tr("Esta hoja", "This sheet")),
        Command::ToggleBar => (TESSERA, tr("Quitar o poner la barra", "Toggle the bar")),
        Command::ToggleWidgets => (TESSERA, tr("Quitar o poner los widgets", "Toggle the widgets")),
        Command::PeekTaskbar => (TESSERA, tr("Barra de Windows", "Windows taskbar")),
        Command::DarkMode => (TESSERA, tr("Modo oscuro", "Dark mode")),
        Command::Reload => (TESSERA, tr("Recargar la configuración", "Reload the configuration")),
        Command::Quit => (TESSERA, tr("Salir de Tessera", "Quit Tessera")),
        Command::Volume(_) => (TESSERA, tr("Subir o bajar el volumen", "Volume")),
        Command::Mute => (TESSERA, tr("Silenciar", "Mute")),
        Command::Media(_) => (TESSERA, tr("Música", "Music")),
        Command::Power(p) => (
            TESSERA,
            match p {
                Power::Lock => tr("Bloquear", "Lock"),
                Power::Sleep => tr("Suspender", "Sleep"),
                Power::Restart => tr("Reiniciar", "Restart"),
                Power::ShutDown => tr("Apagar", "Shut down"),
                Power::SignOut => tr("Cerrar sesión", "Sign out"),
            },
        ),
        Command::App(_) => (APPS, tr("Abrir un programa de la barra", "Open an app from the bar")),
        Command::NewWindow(_) => (APPS, tr("Abrir otra ventana suya", "Open another window of it")),
        // Así se llama el programa de la terminal de Windows.
        Command::Exec(argv) if argv.first().is_some_and(|a| stem(a) == "wt") => {
            (APPS, tr("Abrir la terminal", "Open the terminal"))
        }
        Command::Exec(argv) => (APPS, format!("{} {}", tr("Abrir", "Open"), stem(argv.first()?))),
        Command::Open(target) => (APPS, format!("{} {}", tr("Abrir", "Open"), stem(target))),
        Command::Focus(_) | Command::FocusStep(_) => (WINDOWS, tr("Ir a la ventana de al lado", "Focus a neighbor")),
        Command::Snap(_) => (WINDOWS, tr("Mover la ventana o ampliarla", "Move or enlarge the window")),
        Command::Move(_) => (WINDOWS, tr("Mover la ventana", "Move the window")),
        Command::Resize(_) => (WINDOWS, tr("Agrandar o encoger", "Grow or shrink")),
        Command::Balance => (WINDOWS, tr("Igualar los tamaños", "Even out sizes")),
        Command::SwapMain => (WINDOWS, tr("Hacerla la principal", "Make it the main one")),
        Command::ToggleMonocle => (WINDOWS, tr("Una a la vez", "One at a time")),
        Command::ToggleFloat => (WINDOWS, tr("Dentro o fuera del mosaico", "Tile or float")),
        Command::NextLayout | Command::SetLayout(_) => (WINDOWS, tr("Cambiar la disposición", "Change the layout")),
        Command::Close => (WINDOWS, tr("Cerrar la ventana", "Close the window")),
        Command::TogglePause => (WINDOWS, tr("Mosaico sí o no", "Tiling on or off")),
        Command::Retile => (WINDOWS, tr("Recolocar todo", "Tile everything again")),
        Command::Workspace(_) => (SPACES, tr("Ir a un escritorio", "Go to a desktop")),
        Command::WorkspaceStep(_) => (SPACES, tr("Al anterior o al siguiente", "Previous or next")),
        Command::Send(_) => (SPACES, tr("Llevar la ventana a otro", "Send the window to another")),
        Command::FocusMonitor(_) => (SPACES, tr("Ir a otra pantalla", "Go to another screen")),
        Command::SendMonitor(_) => (SPACES, tr("Llevar la ventana a otra pantalla", "Send to another screen")),
        Command::Pick(_) | Command::Fold(_) | Command::VolumeSlider | Command::Scrollbar | Command::Dial(_) => {
            return None;
        }
    })
}

/// Las teclas de varias combinaciones con los mismos modificadores, en una sola.
fn joined(chords: &[Chord], spanish: bool) -> Vec<String> {
    let mut caps = chords[0].caps(spanish);
    caps.pop();
    let mut all: Vec<Chord> = chords.to_vec();
    let numbers = all.iter().all(|c| (0x31..=0x39).contains(&c.vk));
    if numbers && all.len() > 2 {
        all.sort_by_key(|c| c.vk);
        caps.push(format!("{}…{}", all[0].vk - 0x30, all[all.len() - 1].vk - 0x30));
    } else if all.len() == 4 && all.iter().all(|c| (0x25..=0x28).contains(&c.vk)) {
        caps.push("← ↑ ↓ →".into());
    } else {
        caps.extend(all.iter().filter_map(|c| c.caps(spanish).pop()));
    }
    caps
}

/// Los atajos que hay puestos, por grupos.
pub fn groups(s: &Settings) -> Vec<Group> {
    let es = s.spanish;
    let tr = |a: &'static str, b: &'static str| if es { a } else { b };
    // Cada explicación con sus combinaciones, en el orden en que aparecen.
    let mut found: Vec<(usize, String, Vec<Chord>)> = vec![];
    for (chord, c) in s.win_keys.iter().chain(&s.keys) {
        let Some((group, text)) = about(c, es) else { continue };
        match found.iter_mut().find(|f| f.0 == group && f.1 == text) {
            Some(f) => f.2.push(*chord),
            None => found.push((group, text, vec![*chord])),
        }
    }
    let mut rows: Vec<Vec<Row>> = vec![vec![]; 5];
    for (group, text, chords) in found {
        let mut mods: Vec<u32> = vec![];
        chords.iter().for_each(|c| {
            if !mods.contains(&c.mods) {
                mods.push(c.mods)
            }
        });
        let same = |m: &u32| chords.iter().filter(|c| c.mods == *m).copied().collect::<Vec<_>>();
        rows[group].push(Row { text, combos: mods.iter().map(|m| joined(&same(m), es)).collect() });
    }
    let row = |text: &str, caps: &[&str]| Row {
        text: text.into(),
        combos: vec![caps.iter().map(|c| c.to_string()).collect()],
    };
    if s.keyboard.alt_tab {
        rows[TESSERA].insert(0, row(tr("Cambiar de ventana", "Switch windows"), &["Alt", "Tab"]));
    }
    if s.keyboard.win {
        let start = about(&Command::Panel(Panel::Launcher), es).map(|a| a.1).unwrap_or_default();
        match rows[TESSERA].iter().position(|r| r.text == start) {
            Some(i) => rows[TESSERA][i].combos.insert(0, vec!["Win".into()]),
            None => rows[TESSERA].insert(0, row(&start, &["Win"])),
        }
    }
    for (keys, a, b) in KEPT {
        let Ok(chord) = keys::parse(keys) else { continue };
        if !s.keys.iter().any(|(c, _)| *c == chord) {
            rows[SYSTEM].push(Row { text: tr(a, b).into(), combos: vec![chord.caps(es)] });
        }
    }
    let titles =
        ["Tessera", tr("Programas", "Apps"), tr("Ventanas", "Windows"), tr("Escritorios", "Desktops"), "Windows"];
    let all = titles.into_iter().zip(rows).map(|(title, rows)| Group { title, rows });
    all.filter(|g| !g.rows.is_empty()).collect()
}

const COLUMN: f32 = 392.0;
const PAD: f32 = 26.0;
const GAP: f32 = 34.0;
const ROW: f32 = 30.0;
const TITLE: f32 = 34.0;
const BETWEEN: f32 = 14.0;

fn tall(g: &Group) -> f32 {
    TITLE + ROW * g.rows.len() as f32
}

fn long(c: &[&Group]) -> f32 {
    c.iter().map(|g| tall(g) + BETWEEN).sum::<f32>() - BETWEEN
}

/// Los grupos en `n` columnas del alto más parecido posible. Son tan pocos que se prueban
/// todos los repartos; a igual alto gana el que menos los cambia de orden.
fn columns(groups: &[Group], n: usize) -> Vec<Vec<&Group>> {
    let share = |mut way: usize| {
        let mut out: Vec<Vec<&Group>> = vec![vec![]; n];
        let mut moved = 0;
        let mut last = 0;
        for g in groups {
            moved += usize::from(way % n < last);
            last = way % n;
            out[last].push(g);
            way /= n;
        }
        (out.iter().map(|c| long(c)).fold(0.0, f32::max), moved, out)
    };
    let all = (0..n.pow(groups.len() as u32)).map(share);
    all.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map_or(vec![], |b| b.2)
}

/// La hoja y su tamaño, en puntos. `room` es el sitio del que se dispone: en una pantalla
/// pequeña se reduce entera hasta que cabe.
pub fn draw(groups: &[Group], room: (f32, f32), k: &Look, m: &dyn Measure) -> ((f32, f32), Scene) {
    let size = |c: &[Vec<&Group>]| {
        let h = c.iter().map(|c| long(c)).fold(0.0, f32::max) + 2.0 * PAD;
        (c.len() as f32 * (COLUMN + GAP) - GAP + 2.0 * PAD, h)
    };
    let fits = |c: &[Vec<&Group>]| (room.0 / size(c).0).min(room.1 / size(c).1).min(1.0);
    let ways = (1..=groups.len().clamp(1, 3)).map(|n| columns(groups, n));
    let columns = ways.max_by(|a, b| fits(a).total_cmp(&fits(b))).unwrap_or_default();
    let z = fits(&columns);
    let (w, h) = ((size(&columns).0 * z).floor(), (size(&columns).1 * z).floor());
    let mut s = k.frame(w, h);
    let (font, cap) = (k.font(13.0 * z, 400), k.font(11.5 * z, 500));
    for (i, column) in columns.iter().enumerate() {
        let (x, mut y) = ((PAD + i as f32 * (COLUMN + GAP)) * z, PAD * z);
        for g in column {
            let title = RectF::new(x, y, COLUMN * z, (TITLE - 10.0) * z);
            s.text(title, g.title, &k.font(12.0 * z, 600), k.ink(), Align::Left);
            y += TITLE * z;
            for r in &g.rows {
                let mut right = x + COLUMN * z;
                for (n, combo) in r.combos.iter().rev().enumerate() {
                    if n > 0 {
                        right -= 12.0 * z;
                    }
                    for name in combo.iter().rev() {
                        let wide = (m.text(name, &cap).0 + 14.0 * z).max(24.0 * z).ceil();
                        let key = RectF::new(right - wide, y + 3.0 * z, wide, 22.0 * z);
                        s.rect(key, 6.0 * z, k.text.faded(0.1));
                        s.text(key, name.clone(), &cap, k.text, Align::Center);
                        right -= wide + 4.0 * z;
                    }
                }
                let text = RectF::new(x, y, (right - x - 6.0 * z).max(0.0), (ROW - 2.0) * z);
                s.text(text, r.text.clone(), &font, k.text, Align::Left);
                y += ROW * z;
            }
            y += BETWEEN * z;
        }
    }
    ((w, h), s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT;
    use crate::panels::tests::{Mono, inside, look};
    use crate::ui::Op;

    fn row<'a>(g: &'a [Group], text: &str) -> &'a Row {
        g.iter().flat_map(|g| &g.rows).find(|r| r.text == text).unwrap_or_else(|| panic!("falta «{text}»"))
    }

    #[test]
    fn junta_lo_que_se_parece() {
        let g = groups(&Settings::parse(DEFAULT).unwrap());
        assert_eq!(row(&g, "Ir a un escritorio").combos, [["Alt", "1…9"]]);
        assert_eq!(row(&g, "Llevar la ventana a otro").combos, [["Alt", "Mayús", "1…9"]]);
        assert_eq!(row(&g, "Abrir un programa de la barra").combos, [["Win", "1…9"]]);
        assert_eq!(row(&g, "Mover la ventana o ampliarla").combos, [["Win", "← ↑ ↓ →"]]);
        assert_eq!(row(&g, "Ir a la ventana de al lado").combos, [["Alt", "H", "J", "K", "L"]]);
        assert_eq!(row(&g, "Inicio y búsqueda").combos[..2], [vec!["Win"], vec!["Win", "S", "Q"]]);
        assert_eq!(row(&g, "Abrir la terminal").combos, [["Alt", "Intro"]]);
        assert_eq!(row(&g, "Cambiar de ventana").combos, [["Alt", "Tab"]]);
    }

    #[test]
    fn dice_la_verdad_si_se_cambia_o_se_apaga() {
        let text = "[keyboard]\nwin_shortcuts = false\nalt_tab = false\n[keys]\n\"win+e\" = \"close\"";
        let g = groups(&Settings::parse(text).unwrap());
        assert_eq!(row(&g, "Cerrar la ventana").combos, [["Win", "E"]]);
        let all: Vec<&str> = g.iter().flat_map(|g| &g.rows).map(|r| r.text.as_str()).collect();
        assert!(!all.contains(&"Explorador de archivos") && !all.contains(&"Cambiar de ventana"), "{all:?}");
        assert!(all.contains(&"Bloquear"));
    }

    #[test]
    fn cabe_en_cualquier_pantalla_sin_pisarse() {
        let g = groups(&Settings::parse(DEFAULT).unwrap());
        // De un monitor corriente a un portátil pequeño con todo ampliado.
        for (room, least) in
            [((1900.0, 1000.0), 1.0), ((1350.0, 704.0), 1.0), ((1008.0, 688.0), 0.9), ((840.0, 420.0), 0.5)]
        {
            let ((w, h), s) = draw(&g, room, &look(), &Mono);
            inside((w, h), &s);
            assert!(w <= room.0 && h <= room.1, "{w} x {h} en {room:?}");
            let z = s.ops.iter().filter_map(|o| if let Op::Text { font, .. } = o { Some(font.size) } else { None });
            let z = z.fold(0.0, f32::max) / 13.0;
            assert!(z >= least, "{z} en {room:?}");
            let keys: Vec<RectF> = s
                .ops
                .iter()
                .filter_map(|o| match o {
                    Op::Rect { rect, .. } => ((rect.h - 22.0 * z).abs() < 0.1).then_some(*rect),
                    _ => None,
                })
                .collect();
            assert!(keys.len() > 60);
            for (i, a) in keys.iter().enumerate() {
                for b in &keys[i + 1..] {
                    let apart = a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                    assert!(apart, "{a:?} {b:?}");
                }
            }
        }
    }
}
