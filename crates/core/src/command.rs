use crate::catalog::Group;
use crate::center::Dial;
use crate::geom::Dir;
use crate::layout::Layout;
use serde::{Deserialize, Serialize};

pub const WORKSPACES: u8 = 9;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Focus(Dir),
    FocusStep(i32),
    FocusMonitor(i32),
    Move(Dir),
    /// Como [`Command::Move`], y sin sitio al que ir hace lo que Win+flecha en Windows:
    /// arriba ocupa todo y abajo vuelve o se minimiza.
    Snap(Dir),
    Workspace(u8),
    /// El escritorio con ventanas que va después o antes.
    WorkspaceStep(i32),
    /// Envía la ventana enfocada a otro escritorio.
    Send(u8),
    SendMonitor(i32),
    SetLayout(Layout),
    NextLayout,
    ToggleFloat,
    ToggleMonocle,
    Resize(f32),
    Balance,
    SwapMain,
    Close,
    Retile,
    Reload,
    TogglePause,
    ToggleBar,
    ToggleWidgets,
    Quit,
    /// Cambio de volumen en puntos porcentuales.
    Volume(i32),
    Mute,
    Media(Media),
    /// Programa y argumentos. Nunca pasa por un intérprete de comandos.
    Exec(Vec<String>),
    /// Abre un archivo, carpeta o dirección con la aplicación asociada.
    Open(String),
    /// Abre o cierra un panel.
    Panel(Panel),
    /// Deja a la vista la barra de Windows hasta que se use otra ventana.
    PeekTaskbar,
    Power(Power),
    DarkMode,
    /// Programa de la barra, por posición.
    App(usize),
    /// Otra ventana de un programa de la barra.
    NewWindow(usize),
    /// Las herramientas de Windows, como Win+X.
    QuickMenu,
    /// Todas las ventanas a la vista, sin taparse.
    Overview,
    /// Elemento del panel abierto, por posición. Solo lo generan los clics.
    Pick(usize),
    /// Pliega o despliega un grupo del inicio. Solo lo generan los clics.
    Fold(Group),
    /// Control deslizante del volumen. Solo lo generan los clics.
    VolumeSlider,
    /// Margen por el que se arrastra una lista. Solo lo generan los clics.
    Scrollbar,
    /// Algo del centro de control. Solo lo generan los clics.
    Dial(Dial),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Launcher,
    Controls,
    /// Los avisos de Windows y el calendario.
    Notices,
    /// Iconos de notificación de los programas.
    Tray,
    /// Los atajos de teclado.
    Keys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    Restart,
    ShutDown,
    SignOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Media {
    PlayPause,
    Next,
    Previous,
}

impl Command {
    /// Lanzar programas solo se permite desde la configuración del usuario, no
    /// desde el canal de control.
    pub fn allowed_over_ipc(&self) -> bool {
        !matches!(
            self,
            Command::Exec(_)
                | Command::Open(_)
                | Command::Power(_)
                | Command::App(_)
                | Command::NewWindow(_)
                | Command::Pick(_)
                | Command::Dial(_)
        )
    }

    pub fn parse(text: &str) -> Result<Command, String> {
        let words = split_words(text)?;
        let w: Vec<&str> = words.iter().map(String::as_str).collect();
        let bad = || format!("comando no reconocido: «{text}»");
        let place = |n: &str| n.parse::<usize>().ok().filter(|n| (1..=99).contains(n)).map(|n| n - 1).ok_or_else(bad);
        Ok(match w.as_slice() {
            ["focus", "next"] => Command::FocusStep(1),
            ["focus", "prev"] => Command::FocusStep(-1),
            ["focus", "monitor", s] => Command::FocusMonitor(step(s).ok_or_else(bad)?),
            ["focus", d] => Command::Focus(dir(d).ok_or_else(bad)?),
            ["move", d] => Command::Move(dir(d).ok_or_else(bad)?),
            ["snap", d] => Command::Snap(dir(d).ok_or_else(bad)?),
            ["workspace", s @ ("next" | "prev")] => Command::WorkspaceStep(step(s).ok_or_else(bad)?),
            ["workspace", n] => Command::Workspace(workspace(n)?),
            ["send", "monitor", s] => Command::SendMonitor(step(s).ok_or_else(bad)?),
            ["send", n] => Command::Send(workspace(n)?),
            ["layout", "next"] => Command::NextLayout,
            ["layout", l] => Command::SetLayout(Layout::parse(l).ok_or_else(bad)?),
            ["toggle", "float"] => Command::ToggleFloat,
            ["toggle", "monocle"] => Command::ToggleMonocle,
            ["toggle", "pause"] => Command::TogglePause,
            ["toggle", "bar"] => Command::ToggleBar,
            ["toggle", "widgets"] => Command::ToggleWidgets,
            ["resize", pct] => {
                let v: f32 = pct.parse().map_err(|_| bad())?;
                if !v.is_finite() || v.abs() > 50.0 {
                    return Err("resize admite entre -50 y 50".into());
                }
                Command::Resize(v / 100.0)
            }
            ["balance"] => Command::Balance,
            ["swap", "main"] => Command::SwapMain,
            ["close"] => Command::Close,
            ["retile"] => Command::Retile,
            ["reload"] => Command::Reload,
            ["volume", "mute"] => Command::Mute,
            ["volume", v] => Command::Volume(v.parse().ok().filter(|v| (-100..=100).contains(v)).ok_or_else(bad)?),
            ["media", "play"] => Command::Media(Media::PlayPause),
            ["media", "next"] => Command::Media(Media::Next),
            ["media", "prev"] => Command::Media(Media::Previous),
            ["toggle", "launcher"] => Command::Panel(Panel::Launcher),
            ["toggle", "controls"] => Command::Panel(Panel::Controls),
            ["toggle", "notices"] => Command::Panel(Panel::Notices),
            ["toggle", "tray"] => Command::Panel(Panel::Tray),
            ["toggle", "taskbar"] => Command::PeekTaskbar,
            ["toggle", "dark"] => Command::DarkMode,
            ["power", "lock"] => Command::Power(Power::Lock),
            ["power", "sleep"] => Command::Power(Power::Sleep),
            ["power", "restart"] => Command::Power(Power::Restart),
            ["power", "shutdown"] => Command::Power(Power::ShutDown),
            ["power", "signout"] => Command::Power(Power::SignOut),
            ["app", n] => Command::App(place(n)?),
            ["app", "new", n] => Command::NewWindow(place(n)?),
            ["toggle", "menu"] => Command::QuickMenu,
            ["toggle", "overview"] => Command::Overview,
            ["toggle", "keys"] => Command::Panel(Panel::Keys),
            ["quit"] => Command::Quit,
            ["exec", rest @ ..] if !rest.is_empty() => Command::Exec(rest.iter().map(|s| s.to_string()).collect()),
            ["open", target] => Command::Open(target.to_string()),
            _ => return Err(bad()),
        })
    }
}

fn dir(s: &str) -> Option<Dir> {
    Some(match s {
        "left" => Dir::Left,
        "right" => Dir::Right,
        "up" => Dir::Up,
        "down" => Dir::Down,
        _ => return None,
    })
}

fn step(s: &str) -> Option<i32> {
    match s {
        "next" => Some(1),
        "prev" => Some(-1),
        _ => None,
    }
}

fn workspace(s: &str) -> Result<u8, String> {
    match s.parse::<u8>() {
        Ok(n) if (1..=WORKSPACES).contains(&n) => Ok(n),
        _ => Err(format!("el escritorio debe estar entre 1 y {WORKSPACES}: «{s}»")),
    }
}

/// Separa por espacios respetando comillas dobles. La barra invertida es literal
/// porque aparece en todas las rutas de Windows.
fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err(format!("comillas sin cerrar: «{text}»"));
    }
    if started {
        out.push(cur);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comandos_validos() {
        assert_eq!(Command::parse("focus left"), Ok(Command::Focus(Dir::Left)));
        assert_eq!(Command::parse("  send   3 "), Ok(Command::Send(3)));
        assert_eq!(Command::parse("resize -5"), Ok(Command::Resize(-0.05)));
        assert_eq!(Command::parse("workspace prev"), Ok(Command::WorkspaceStep(-1)));
        assert_eq!(Command::parse("app new 3"), Ok(Command::NewWindow(2)));
        assert_eq!(Command::parse("snap up"), Ok(Command::Snap(Dir::Up)));
        assert_eq!(Command::parse("toggle notices"), Ok(Command::Panel(Panel::Notices)));
        assert_eq!(
            Command::parse(r#"exec "C:\Program Files\a.exe" --x "a b""#),
            Ok(Command::Exec(vec![r"C:\Program Files\a.exe".into(), "--x".into(), "a b".into()]))
        );
    }

    #[test]
    fn comandos_invalidos() {
        for s in [
            "",
            "workspace 0",
            "workspace 10",
            "resize NaN",
            "resize 900",
            "focus",
            "exec",
            "exec \"a",
            "layout x",
            "app 0",
        ] {
            assert!(Command::parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn el_canal_de_control_no_lanza_programas() {
        assert!(!Command::parse("power shutdown").unwrap().allowed_over_ipc());
        assert!(!Command::parse("app 1").unwrap().allowed_over_ipc());
        assert!(!Command::parse("app new 1").unwrap().allowed_over_ipc());
        assert!(!Command::parse("exec cmd").unwrap().allowed_over_ipc());
        assert!(!Command::parse("open https://example.com").unwrap().allowed_over_ipc());
        assert!(Command::parse("focus left").unwrap().allowed_over_ipc());
    }
}
