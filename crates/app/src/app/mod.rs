//! Hilo principal: recibe eventos, actualiza el modelo y aplica el resultado.

mod apps;
mod bars;
mod carry;
mod dials;
mod menu;
mod news;
mod overview;
mod panel;
mod preview;
mod start;
mod transitions;

use crate::animator::{self, Batch, Msg, STATS};
use crate::glass::Style;
use crate::glazier::{Glazier, NoGlass};
use crate::index::Index;
use crate::input::{self, Keys, Shortcut, TILED};
use crate::programs::Own;
use crate::recovery::{self, Mark};
use crate::sample::{self, Sampler};
use crate::stage::Stage;
use crate::surface::{self, Renderer, Surface};
use crate::tray::Tray;
use crate::win::{self, Kind, Screen, id, wide};
use crate::{
    autostart, bridge, copies, folders, guard, helper, ipc, log, notify, openers, paths, programs, replace, tweaks,
};
use bars::{PATIENCE, Placed, What};
use menu::{About, At};
use serde_json::json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Weak;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tessera_core::anim::Easing;
use tessera_core::bridge::State;
use tessera_core::center::Known;
use tessera_core::command::{Command, Media, Panel, Power};
use tessera_core::config::{self, Corners, Layer, Settings};
use tessera_core::cpu::{Counts, Past};
use tessera_core::geom::{Dir, Rect};
use tessera_core::keys::{self, Chord};
use tessera_core::layout::Layout;
use tessera_core::notices::Notice;
use tessera_core::panels::Look;
use tessera_core::policy::Activity;
use tessera_core::rules;
use tessera_core::template::Source;
use tessera_core::ui::Data;
use tessera_core::wm::{Limit, Outcome, Wm};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Power::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemServices::{GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, PCWSTR, w};

pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_IPC: u32 = WM_APP + 2;
/// Una ventana rechazó moverse por ser de un proceso con más privilegios.
pub const WM_DENIED: u32 = WM_APP + 3;
const WM_APPBAR: u32 = WM_APP + 4;
const WM_PROGRAM: u32 = WM_APP + 5;
const WM_INDEX: u32 = WM_APP + 6;
/// Hay algo de quien le pregunta a Windows lo que enseñan el centro de control y los avisos.
const WM_CENTER: u32 = WM_APP + 7;
pub const WM_KEYS: u32 = WM_APP + 8;
const WM_ELEVATED: u32 = WM_APP + 9;
const WM_VOLUME: u32 = WM_APP + 10;
/// Cambió un icono de notificación mientras se veían.
const WM_ICONS: u32 = WM_APP + 11;
/// Contestó un programa al que se preguntó por el tamaño mínimo de su ventana.
const WM_ANSWER: u32 = WM_APP + 12;
/// Terminó de ponerse o quitarse el reemplazo de las herramientas de Windows.
const WM_REPLACED: u32 = WM_APP + 13;
/// Hay una respuesta de quien busca los archivos.
const WM_FILES: u32 = WM_APP + 14;
/// Ya se sabe si queda algún aviso sin ver.
const WM_NEWS: u32 = WM_APP + 15;
/// Alguien empieza o deja de capturar la pantalla.
const WM_CAPTURES: u32 = WM_APP + 16;

pub(crate) const CLASS_MAIN: PCWSTR = w!("TesseraMain");

const T_CLOCK: usize = 1;
const T_SAMPLE: usize = 2;
const T_CHECK: usize = 3;
const T_FULLSCREEN: usize = 4;
const T_RELOAD: usize = 5;
const T_SCREENS: usize = 6;
const T_TASKBAR: usize = 7;
const T_STAGE: usize = 8;
const T_VERIFY: usize = 9;
const T_APPS: usize = 10;
const T_PANEL: usize = 11;
const T_SWITCH: usize = 12;
const T_HELPER: usize = 13;
const T_FOLLOW: usize = 14;
const T_MENU: usize = 15;
const T_TUCK: usize = 16;
const T_PREVIEW: usize = 17;
const T_GLASS: usize = 18;
const T_FRONT: usize = 19;
const T_FILES: usize = 20;
const T_NEWS: usize = 21;

/// La calculadora de Tessera. Se usa encima de otra cosa: colocarla con las demás les quitaría sitio.
const CALCULATOR: &str = "TesseraCalculadora";

/// Lo que se da a un programa ocupado para enseñar u ocultar su ventana.
const TURN: Duration = Duration::from_secs(5);
/// Veces que se mira si ya llegó el ayudante, cada 80 ms.
const HELPER_TRIES: u8 = 40;

enum Event {
    Message(HWND, u32, usize, isize),
    Power(GUID, u32),
    Window(u32, isize),
    /// Algo se mueve en la ventana activa, y no es ella.
    Noise,
}

/// Resultados de los programas externos: nombre y valor.
type Channel = (Sender<(String, String)>, Receiver<(String, String)>);

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn push(e: Event) {
    // `try_with` por si llega un mensaje mientras el hilo se está cerrando.
    let _ = EVENTS.try_with(|q| q.borrow_mut().push_back(e));
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE if win::style(h).1.contains(WS_EX_NOACTIVATE) => return LRESULT(MA_NOACTIVATE as isize),
        WM_ENDSESSION if wp.0 != 0 => {
            // Windows termina el proceso al volver de aquí.
            recovery::rescue();
            let _ = folders::leave();
            return LRESULT(0);
        }
        WM_POWERBROADCAST if wp.0 as u32 == PBT_POWERSETTINGCHANGE && lp.0 != 0 => {
            let s = unsafe { &*(lp.0 as *const POWERBROADCAST_SETTING) };
            if s.DataLength >= 4 {
                let v = unsafe { std::ptr::read_unaligned(s.Data.as_ptr() as *const u32) };
                push(Event::Power(s.PowerSetting, v));
            }
            return LRESULT(1);
        }
        WM_CLOSE => {
            push(Event::Message(h, msg, 0, 0));
            return LRESULT(0);
        }
        _ => {}
    }
    if msg == WM_MOUSEMOVE || win::presses(msg) {
        push(Event::Message(h, WM_MOUSEMOVE, unsafe { GetMessagePos() } as usize, lp.0));
    }
    if msg != WM_MOUSEMOVE {
        push(Event::Message(h, msg, wp.0, lp.0));
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Dónde de la pantalla estaba el puntero al hacer un movimiento, por el `wp` que le pone `wndproc`. Windows también
/// dice que se mueve cuando está quieto y lo que se mueve, o sale, es la ventana que tiene debajo; y si se le
/// pregunta al atenderlo, el puntero puede estar ya en otro sitio.
fn moved_to(wp: usize) -> (i32, i32) {
    (wp as i16 as i32, (wp >> 16) as i16 as i32)
}

unsafe extern "system" fn on_win_event(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == 0 && !h.is_invalid() {
        push(Event::Window(event, id(h)));
    } else if event == EVENT_OBJECT_LOCATIONCHANGE {
        push(Event::Noise);
    }
}

/// Punto de entrada. Devuelve el código de salida.
pub fn run() -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(only) = CreateMutexW(None, true, w!(r"Local\Tessera")) else { return 1 };
        if GetLastError() == ERROR_ALREADY_EXISTS && !take_over(only) {
            return 0;
        }
        if let Err(e) = paths::ensure() {
            fatal(&format!("No se pudo preparar la carpeta de configuración: {e}"));
            return 1;
        }
        std::panic::set_hook(Box::new(|info| {
            recovery::rescue_emergency();
            log::line(&format!("fallo interno: {info}"));
            // Con un hilo menos el programa quedaría a medias; mejor cerrarse con
            // todo devuelto a su sitio.
            std::process::exit(101);
        }));
        unsafe extern "system" fn crashed(
            _: *const windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
        ) -> i32 {
            recovery::rescue_emergency();
            0
        }
        windows::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(crashed));

        // Restos de un cierre forzado anterior.
        recovery::rescue_from_disk();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let mut app = match App::new() {
            Ok(a) => a,
            Err(e) => {
                log::line(&e);
                fatal(&e);
                return 1;
            }
        };
        app.start();
        app.pump();
        app.stop();
    }
    0
}

/// Con otra copia en marcha, la recién abierta ocupa su lugar: para actualizar basta con
/// abrir la versión nueva. Si es la misma, no hay nada que hacer.
fn take_over(only: HANDLE) -> bool {
    let wait = |h: HANDLE| [WAIT_OBJECT_0, WAIT_ABANDONED].contains(&unsafe { WaitForSingleObject(h, 15_000) });
    // Sin ventana no es otra copia, sino el repaso de una que acaba de cerrarse.
    let Ok(other) = (unsafe { FindWindowW(CLASS_MAIN, None) }) else { return wait(only) };
    let (running, me) = (win::exe_path(other), std::env::current_exe().unwrap_or_default());
    if running.is_empty() || running.eq_ignore_ascii_case(&me.display().to_string()) {
        return false;
    }
    log::line("se abrió otra copia de Tessera y ocupa el lugar de esta");
    let free = unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, win::pid(other));
        let _ = ipc::request("quit");
        // Hasta que no termina del todo, el canal de control sigue siendo suyo.
        let gone = process.is_ok_and(|p| {
            let gone = wait(p);
            let _ = CloseHandle(p);
            gone
        });
        gone && wait(only)
    };
    if !free {
        fatal(
            "Ya hay otra copia de Tessera abierta y no se pudo cerrar. Ciérrala desde su icono y vuelve a abrir esta.",
        );
    }
    free
}

fn fatal(text: &str) {
    win::say(text, MB_ICONERROR | MB_OK);
}

struct App {
    main: HWND,
    settings: Settings,
    config_text: String,
    config_error: Option<String>,
    watch: Option<HANDLE>,
    wm: Wm,
    screens: Vec<Screen>,
    data: Data,
    sampler: Sampler,
    /// Lo que se ha usado el procesador hasta hace poco, para que lo que se abra lo diga desde el principio.
    past: Past<Counts>,
    renderer: Renderer,
    glazier: Glazier,
    /// Ya está previsto mirar qué tiene detrás el vidrio.
    glass_due: bool,
    /// Lo que impedía el vidrio la última vez que se miró.
    no_glass: Option<NoGlass>,
    /// El aspecto de los paneles, que cambia si van sobre vidrio.
    look: Look,
    placed: Vec<Placed>,
    tray: Tray,
    animator: Option<Sender<Msg>>,
    animator_thread: Option<std::thread::JoinHandle<()>>,
    activity: Activity,
    /// Ventana que ocupa toda la pantalla ahora mismo.
    fullscreen: Option<isize>,
    hooks: Vec<HWINEVENTHOOK>,
    /// Avisos de la ventana activa: su título y si se mueve.
    title_hook: Option<HWINEVENTHOOK>,
    moves_hook: Option<HWINEVENTHOOK>,
    /// Dónde estaba al dejar de escuchar si se mueve.
    seen_at: Option<Rect>,
    foreground: isize,
    /// Si hay que volver a mirar cuál está delante aún otra vez.
    look_twice: bool,
    hotkeys: Vec<Command>,
    /// Los que atiende el gancho del teclado, porque Windows no deja registrarlos.
    hooked: Vec<(Chord, Command)>,
    hidden: HashSet<isize>,
    /// Las que se ha mandado enseñar u ocultar y aún no lo han hecho, y desde cuándo.
    turning: HashMap<isize, Instant>,
    /// Monitor en el que se midió y bordes invisibles de cada ventana.
    shadows: HashMap<isize, (isize, [i32; 4])>,
    /// Ventanas recién añadidas: se colocan aunque sigan maximizadas.
    fresh: HashSet<isize>,
    denied: HashSet<isize>,
    /// Ventanas de administrador a la espera del ayudante.
    elevated: HashSet<isize>,
    helper_tries: u8,
    /// Ya se explicó cómo activar el ayudante.
    hinted: bool,
    /// Opacidad fija pedida por una regla.
    opacity: HashMap<isize, f32>,
    /// Ventanas por revisar y cuántas veces se ha intentado.
    pending: HashMap<isize, u8>,
    retile_soon: bool,
    /// Un escenario por monitor, creado la primera vez que hace falta.
    stages: HashMap<isize, Stage>,
    /// El sistema no permite el escenario: se anima solo la posición.
    no_stage: bool,
    /// Ventanas de otro escritorio que se ocultan cuando acabe la transición.
    leaving: Vec<isize>,
    /// Ventana que el usuario tiene agarrada con el ratón.
    dragging: Option<isize>,
    dragged_at: Instant,
    /// Cómo era al agarrarla, y si lo que se mueve es solo uno de sus bordes.
    grabbed: Option<Rect>,
    pulling: bool,
    /// Ventanas que no quedaron donde se les pidió y cuántas veces.
    stubborn: HashMap<isize, u8>,
    /// Lo preguntado al programa de cada ventana desde que se colocó.
    asked: HashMap<isize, transitions::Question>,
    /// Acabada la transición, se puede esperar a los que están cargando.
    patient: bool,
    /// Cuándo debería estar todo en su sitio.
    settle: Instant,
    /// Límite para ventanas cuyos bordes nunca llegan a conocerse.
    retile_tries: u8,
    bars_on: bool,
    widgets_on: bool,
    /// Los widgets de escritorio están por encima de él y no al fondo.
    raised: bool,
    /// Superficie propia sobre la que está el puntero.
    pointer_in: Option<isize>,
    /// Última ejecución de cada programa y testigo de que sigue en marcha.
    program_runs: Vec<Option<(Instant, Weak<()>)>>,
    program_out: Channel,
    taskbar_created: u32,
    /// Con lo que Windows avisa a las barras de tareas.
    shell_hook: u32,
    /// Ventanas que piden atención: cuándo avisaron por última vez y cuántas van.
    calls: HashMap<isize, (Instant, u32)>,
    /// Proceso del Explorador, para notar que se reinició.
    explorer: u32,
    /// Quien recibe los iconos de notificación.
    icons: Option<notify::Host>,
    /// Programas instalados, sin sus iconos.
    index: Index,
    indexing: bool,
    pins: Option<Vec<String>>,
    apps: Vec<apps::Entry>,
    owners: HashMap<isize, apps::Owner>,
    /// Ventanas por uso, la última primero.
    recent: Vec<isize>,
    panel: Option<panel::Open>,
    /// Lo que se sabía del equipo la última vez que se abrió el centro de control.
    known: Option<Known>,
    /// Los avisos que quedaban la última vez que se vieron. Solo están aquí, y no en ningún archivo.
    notices: Option<Vec<Notice>>,
    dot: news::Dot,
    menu: Option<menu::Menu>,
    /// Las ventanas de un programa, sobre su botón, y el programa bajo el puntero.
    preview: Option<preview::Preview>,
    hovered: Option<usize>,
    /// El de la barra que se tiene cogido con el ratón.
    carried: Option<carry::Carried>,
    /// La pulsación de la barra que aún no se ha soltado ya no vale como clic.
    spent: bool,
    /// Todas las ventanas a la vista.
    overview: Option<overview::Overview>,
    clock: Option<animator::Clock>,
    /// Lo que cambió desde la última vez que se dibujó.
    stale: bool,
    panel_stale: bool,
    keys: Option<Keys>,
    /// La barra de Windows está a la vista a petición del usuario.
    peeking: bool,
    started: Instant,
    paints: u64,
    wakeups: u64,
    quit: bool,
    /// Además de salir, quitar lo que se puso en Windows.
    traceless: bool,
}

impl App {
    fn new() -> Result<App, String> {
        let text = paths::read_config(&paths::config());
        let (settings, config_text, config_error) = match text.and_then(|t| Settings::parse(&t).map(|s| (s, t))) {
            Ok((s, t)) => (s, t, None),
            Err(e) => (Settings::parse(config::DEFAULT)?, String::new(), Some(e)),
        };
        let err = |e: windows::core::Error| e.message();
        unsafe {
            for (name, cursor) in [(CLASS_MAIN, IDC_ARROW), (surface::CLASS, IDC_ARROW)] {
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wndproc),
                    hInstance: win::instance(),
                    hCursor: LoadCursorW(None, cursor).unwrap_or_default(),
                    lpszClassName: name,
                    ..Default::default()
                });
            }
            // Ventana normal y oculta: las de solo mensajes no reciben los avisos
            // generales del sistema.
            let main = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS_MAIN,
                w!("Tessera"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(win::instance()),
                None,
            )
            .map_err(err)?;
            let renderer = Renderer::new().map_err(|e| format!("No se pudieron cargar las letras: {}", e.message()))?;
            let (animator, animator_thread) = animator::spawn(id(main));
            let mut sampler = Sampler::default();
            sampler.audio.listen(main, WM_VOLUME);
            let dir = wide(&paths::config_dir().display().to_string());
            let changes = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
            Ok(App {
                main,
                wm: Wm::new(settings.tuning),
                screens: vec![],
                data: Data::default(),
                sampler,
                past: Past::new(0, 1000..=120_000),
                renderer,
                glazier: Glazier::new("vidrio.json", main, WM_CAPTURES),
                glass_due: false,
                no_glass: None,
                look: settings.look.clone(),
                placed: vec![],
                tray: Tray::new(main, settings.borders.active),
                animator: Some(animator),
                animator_thread: Some(animator_thread),
                activity: Activity { battery_saver: sample::battery_saver(), ..Default::default() },
                fullscreen: None,
                hooks: vec![],
                title_hook: None,
                moves_hook: None,
                seen_at: None,
                foreground: 0,
                look_twice: false,
                hotkeys: vec![],
                hooked: vec![],
                hidden: HashSet::new(),
                turning: HashMap::new(),
                shadows: HashMap::new(),
                fresh: HashSet::new(),
                denied: HashSet::new(),
                elevated: HashSet::new(),
                helper_tries: 0,
                hinted: false,
                opacity: HashMap::new(),
                pending: HashMap::new(),
                retile_soon: false,
                stages: HashMap::new(),
                no_stage: false,
                leaving: vec![],
                dragging: None,
                dragged_at: Instant::now(),
                grabbed: None,
                pulling: false,
                stubborn: HashMap::new(),
                asked: HashMap::new(),
                patient: false,
                settle: Instant::now(),
                retile_tries: 0,
                bars_on: true,
                widgets_on: true,
                raised: false,
                pointer_in: None,
                program_runs: vec![None; settings.programs.len()],
                program_out: channel(),
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                shell_hook: RegisterWindowMessageW(w!("SHELLHOOK")),
                calls: HashMap::new(),
                explorer: win::taskbar().map_or(0, win::pid),
                icons: None,
                index: Index::default(),
                indexing: false,
                pins: None,
                apps: vec![],
                owners: HashMap::new(),
                recent: vec![],
                panel: None,
                known: None,
                notices: None,
                dot: news::Dot::default(),
                menu: None,
                preview: None,
                hovered: None,
                carried: None,
                spent: false,
                overview: None,
                clock: None,
                stale: false,
                panel_stale: false,
                keys: None,
                peeking: false,
                started: Instant::now(),
                paints: 0,
                wakeups: 0,
                quit: false,
                traceless: false,
                watch: FindFirstChangeNotificationW(PCWSTR(dir.as_ptr()), false, changes).ok(),
                settings,
                config_text,
                config_error,
            })
        }
    }

    fn start(&mut self) {
        log::line(&format!("Tessera {} iniciado", env!("CARGO_PKG_VERSION")));
        if let Err(e) = ipc::serve(id(self.main)) {
            log::line(&format!("canal de control no disponible: {e}"));
        }
        unsafe {
            let _ = WTSRegisterSessionNotification(self.main, NOTIFY_FOR_THIS_SESSION);
            // Para saber qué programas piden atención.
            let _ = RegisterShellHookWindow(self.main);
            for g in [GUID_CONSOLE_DISPLAY_STATE, GUID_POWER_SAVING_STATUS] {
                let _ = RegisterPowerSettingNotification(HANDLE(self.main.0), &g, DEVICE_NOTIFY_WINDOW_HANDLE);
            }
            // Rangos estrechos: cada evento despierta el proceso. Los cambios de
            // posición y título solo se siguen en la ventana activa.
            for (a, b) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ] {
                let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                self.hooks.push(SetWinEventHook(a, b, None, Some(on_win_event), 0, 0, flags));
            }
        }
        if let Some(e) = self.config_error.clone() {
            log::line(&format!("configuración: {e}"));
            self.tray.notify("Configuración con errores", &format!("Se usa la de serie. {e}"));
        }
        self.apply_system();
        self.register_keys();
        if self.settings.taskbar.hide {
            self.hide_taskbar();
        }
        self.refresh_glass();
        self.refresh_screens(true);
        for h in win::top_level().into_iter().rev() {
            self.try_add(id(h));
        }
        self.on_foreground(unsafe { GetForegroundWindow() });
        self.arrange(false);
        self.load_index();
        self.update_index();
        self.paint();
        self.flush();
        self.watch_keys();
        self.host_icons();
        self.follow_news();
        if let Err(e) = guard::start() {
            log::line(&format!("sin proceso guardián: {e}"));
        }
        if let Err(e) = autostart::follow() {
            log::line(&format!("inicio con Windows: {e}"));
        }
    }

    fn stop(&mut self) {
        log::line("cierre");
        self.keys = None;
        (self.panel, self.menu, self.preview, self.overview) = (None, None, None, None);
        // Lo primero, para que lo demás hable directamente con el Explorador.
        self.icons = None;
        self.stages.clear();
        // Se espera al animador: si aún tuviera ventanas por ocultar, lo haría
        // después de haberlas recuperado.
        self.animator = None;
        if let Some(t) = self.animator_thread.take() {
            let _ = t.join();
        }
        self.unregister_keys();
        for h in self.hooks.drain(..).chain(self.title_hook.take()).chain(self.moves_hook.take()) {
            let _ = unsafe { UnhookWinEvent(h) };
        }
        self.clear_surfaces();
        recovery::rescue();
        if let Err(e) = folders::leave() {
            log::line(&format!("carpetas: {e}"));
        }
        if self.traceless {
            if let Err(e) = tweaks::revert_all() {
                log::line(&e);
            }
            // Está en sitios de administrador: lo confirma el usuario, una sola vez.
            if helper::installed() || replace::state() != State::Off {
                helper::elevate(replace::LEAVE, self.main);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    fn pump(&mut self) {
        let mut boosted = false;
        while !self.quit {
            let moving = self.moving();
            if moving || boosted {
                let clock = self.clock.get_or_insert_with(animator::Clock::new);
                if moving != boosted {
                    clock.boost(moving);
                    boosted = moving;
                }
                if moving {
                    // Mientras algo se mueve se va cuadro a cuadro.
                    clock.tick();
                    self.step();
                }
            }
            unsafe {
                let handles: Vec<HANDLE> = self.watch.into_iter().chain(self.dot.event()).collect();
                let some = (!handles.is_empty()).then_some(handles.as_slice());
                let wait = if moving { 0 } else { INFINITE };
                let r = MsgWaitForMultipleObjectsEx(some, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                self.wakeups += 1;
                let jumped = handles.get((r.0 - WAIT_OBJECT_0.0) as usize).copied();
                if r == WAIT_FAILED {
                    // Alguno dejó de ser válido; se sigue sin vigilar.
                    (self.watch, self.dot) = (None, news::Dot::default());
                } else if let Some(w) = jumped.filter(|j| self.watch == Some(*j)) {
                    self.timer(T_RELOAD, 150);
                    if FindNextChangeNotification(w).is_err() {
                        self.watch = None;
                    }
                } else if jumped.is_some() {
                    self.news_came();
                }
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
                self.handle(e);
            }
            self.flush();
        }
    }

    /// Reloj de las animaciones, en segundos.
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Lo que dura un cambio en la barra; cero si se apagaron las animaciones.
    fn pace(&self) -> f32 {
        let a = &self.settings.animations;
        if a.enabled && self.activity.animations() { a.duration_ms as f32 / 1000.0 } else { 0.0 }
    }

    /// Hay algo en marcha: el hilo principal sigue el ritmo del monitor.
    fn moving(&self) -> bool {
        self.panel_moving()
            || self.menu_moving()
            || self.preview_moving()
            || self.overview_moving()
            || self.activity.sampling() && self.placed.iter().any(Placed::busy)
    }

    /// Un cuadro de todo lo que se esté moviendo.
    fn step(&mut self) {
        self.step_panel();
        self.step_menu();
        self.step_preview();
        self.step_overview();
        if self.activity.sampling() {
            let now = self.now();
            self.step_bars(now);
            for i in 0..self.placed.len() {
                if self.placed[i].live.busy() {
                    self.show_placed(i, now);
                } else if self.placed[i].surface.busy() {
                    let drawn = self.placed[i].surface.draw(&self.renderer, now);
                    self.count(drawn);
                }
            }
        }
    }

    /// Dibuja una vez lo que hayan cambiado todos los avisos que se atendieron.
    fn flush(&mut self) {
        if std::mem::take(&mut self.panel_stale) {
            self.show_panel();
        }
        if std::mem::take(&mut self.stale) {
            let f = self.foreground;
            let tiled = self.activity.tiling() && self.wm.is_managed(f) && !self.wm.is_floating(f);
            TILED.store(tiled, Relaxed);
            self.follow();
            self.show_overview();
        }
    }

    fn count(&mut self, drawn: windows::core::Result<bool>) {
        match drawn {
            Ok(true) => self.paints += 1,
            Ok(false) => {}
            Err(e) => log::line(&format!("dibujo: {}", e.message())),
        }
    }

    fn timer(&self, which: usize, ms: u32) {
        // La tolerancia deja que Windows agrupe despertares con los de otros.
        unsafe { SetCoalescableTimer(Some(self.main), which, ms, None, (ms / 10).min(200)) };
    }

    fn stop_timer(&self, which: usize) {
        let _ = unsafe { KillTimer(Some(self.main), which) };
    }

    fn handle(&mut self, e: Event) {
        match e {
            Event::Window(event, h) => self.on_window(event, h),
            Event::Noise => self.rest_from_moves(),
            Event::Power(g, v) => {
                if g == GUID_CONSOLE_DISPLAY_STATE {
                    self.activity.display_off = v == 0;
                } else if g == GUID_POWER_SAVING_STATUS {
                    self.activity.battery_saver = v != 0;
                }
                self.activity_changed();
            }
            Event::Message(h, msg, wp, lp) if h == self.main => self.on_main(msg, wp, lp),
            Event::Message(h, WM_CAPTURECHANGED, ..) if win::has_mouse(h) => {}
            Event::Message(h, WM_CAPTURECHANGED, ..) if self.placed.iter().any(|p| p.surface.hwnd == h) => {
                self.cancel_carry();
            }
            // Con uno en la mano, los demás botones no hacen nada.
            Event::Message(_, WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP, ..)
                if self.carrying().is_some() => {}
            Event::Message(h, WM_MOUSEMOVE | WM_LBUTTONDOWN, ..) if self.touch_edge(h) => {}
            Event::Message(h, msg @ (WM_MOUSEMOVE | WM_MOUSELEAVE), wp, lp) => {
                let at = (msg == WM_MOUSEMOVE).then_some((lp as i16 as i32, (lp >> 16) as i16 as i32));
                self.on_pointer(h, at);
                self.on_menu(h, msg, wp, lp);
                if self.is_preview(h) {
                    self.on_preview(msg, lp);
                } else if self.is_overview(h) {
                    self.on_overview(msg, wp, lp);
                } else if self.panel.as_ref().is_some_and(|p| p.surface.hwnd == h) {
                    self.on_panel(msg, wp, lp);
                }
            }
            Event::Message(h, msg, _, lp) if self.is_preview(h) => self.on_preview(msg, lp),
            Event::Message(h, msg, wp, lp) if self.is_overview(h) => self.on_overview(msg, wp, lp),
            Event::Message(h, msg, wp, lp) if self.panel.as_ref().is_some_and(|p| p.surface.hwnd == h) => {
                self.on_panel(msg, wp, lp);
            }
            Event::Message(h, msg, wp, lp) if self.menu.as_ref().is_some_and(|m| m.level(h).is_some()) => {
                self.on_menu(h, msg, wp, lp);
            }
            Event::Message(h, msg @ (WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN), _, lp) => {
                // Pulsar en la barra no activa nada: el menú abierto se cierra aquí.
                self.close_menu(true);
                self.drop_preview();
                if msg == WM_LBUTTONDOWN {
                    self.on_press(h, true);
                    self.grab_app(h, (lp as i16 as i32, (lp >> 16) as i16 as i32));
                }
            }
            Event::Message(h, msg @ (WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP), _, lp) => {
                let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                self.on_press(h, false);
                if msg == WM_LBUTTONUP && self.drop_app(h, (x, y)) {
                    return;
                }
                let from = self.placed.iter().find(|p| p.surface.hwnd == h);
                match (msg, from.and_then(|p| p.surface.hit(x, y)).map(|h| h.command.clone())) {
                    // En el escritorio en el que ya se está, todas sus ventanas.
                    (WM_LBUTTONUP, Some(Command::Workspace(n))) if n == self.wm.active() => {
                        self.run_command(&Command::Overview);
                    }
                    (WM_LBUTTONUP, Some(cmd)) => self.run_command(&cmd),
                    (WM_MBUTTONUP, Some(Command::App(i))) => self.new_window(i),
                    (WM_RBUTTONUP, _) => self.surface_menu(h, x, y),
                    _ => {}
                }
            }
            Event::Message(h, WM_MOUSEWHEEL, wp, lp) => {
                let mut p = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p) };
                let from = self.placed.iter().find(|p| p.surface.hwnd == h);
                let on = from.and_then(|s| s.surface.hit(p.x, p.y)).map(|h| h.command.clone());
                let up = (wp >> 16) as i16 > 0;
                // Sobre los escritorios, la rueda pasa de uno a otro; en el resto, volumen.
                match on {
                    Some(Command::Workspace(_)) => self.step_workspace(if up { -1 } else { 1 }),
                    Some(Command::Panel(Panel::Controls | Panel::Notices)) => {
                        self.run_command(&Command::Volume(if up { 2 } else { -2 }));
                    }
                    _ => {}
                }
            }
            Event::Message(_, WM_APPBAR, wp, _) => match wp as u32 {
                ABN_FULLSCREENAPP => self.timer(T_FULLSCREEN, 50),
                ABN_POSCHANGED => self.timer(T_SCREENS, 200),
                _ => {}
            },
            Event::Message(..) => {}
        }
    }

    fn on_main(&mut self, msg: u32, wp: usize, lp: isize) {
        match msg {
            WM_HOTKEY => {
                if let Some(cmd) = self.hotkeys.get(wp).cloned() {
                    self.run_command(&cmd);
                }
            }
            WM_TIMER => self.on_timer(wp),
            WM_IPC => self.serve_requests(),
            WM_PROGRAM => {
                while let Ok((name, value)) = self.program_out.1.try_recv() {
                    self.data.snap.custom.insert(name, value);
                }
                self.paint();
            }
            WM_INDEX => self.index_ready(wp != 0),
            WM_KEYS => self.on_keys(wp),
            WM_VOLUME => {
                self.sampler.audio.heard();
                self.refresh_volume();
            }
            WM_CENTER => self.hear_dials(),
            WM_NEWS => self.hear_news(),
            WM_ELEVATED => {
                let text = match (wp != 0, helper::installed()) {
                    (false, _) => "No se hizo ningún cambio.",
                    (true, true) => "Listo: los programas de administrador también se colocan en el mosaico.",
                    (true, false) => "Ayudante retirado.",
                };
                self.tray.notify("Programas de administrador", text);
                // Las que se dejaron por imposibles merecen otra oportunidad.
                self.helper_tries = 0;
                self.denied.clear();
                for h in win::top_level().into_iter().rev() {
                    self.try_add(id(h));
                }
                self.arrange(true);
            }
            WM_REPLACED => {
                if let Some(o) = replace::Outcome::ALL.get(wp) {
                    self.tray.notify("Herramientas de Windows", &o.text());
                }
            }
            WM_DENIED => {
                self.elevated.insert(wp as isize);
                self.ask_helper();
            }
            WM_TRAY if matches!(lp as u32, WM_RBUTTONUP | WM_LBUTTONUP) => {
                let (x, y) = win::pointer();
                self.open_menu(About::Tessera, At::Point(x, y));
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => self.timer(T_SCREENS, 200),
            WM_DWMCOMPOSITIONCHANGED => {
                self.glazier.fell();
                self.timer(T_SCREENS, 200);
            }
            WM_CAPTURES => self.refresh_glass(),
            WM_WTSSESSION_CHANGE => {
                match wp as u32 {
                    WTS_SESSION_LOCK => self.activity.locked = true,
                    WTS_SESSION_UNLOCK => self.activity.locked = false,
                    _ => return,
                }
                self.activity_changed();
            }
            WM_ICONS => self.refresh_icons(),
            WM_FILES => self.files_found(),
            WM_ANSWER => self.answered(wp as isize, (lp >= 0).then_some((lp as u16 as i32, (lp >> 16) as i32))),
            m if m == self.shell_hook => {
                if wp as u32 == HSHELL_REDRAW | HSHELL_HIGHBIT {
                    self.on_call(lp);
                }
            }
            m if m == self.taskbar_created => {
                self.tray.add();
                if let Some(i) = &self.icons {
                    i.called();
                }
                let explorer = win::taskbar().map_or(0, win::pid);
                // El aviso también lo da Tessera, para conocer los iconos.
                if std::mem::replace(&mut self.explorer, explorer) != explorer {
                    log::line("el Explorador se reinició");
                    if self.settings.taskbar.hide {
                        self.hide_taskbar();
                    }
                    self.refresh_screens(true);
                    self.arrange(false);
                }
            }
            _ => {}
        }
    }

    fn on_timer(&mut self, which: usize) {
        match which {
            T_CLOCK => {
                self.glance();
                self.data.snap.time = sample::now();
                self.schedule_clock();
                self.paint();
                self.follow_glass();
            }
            T_SAMPLE => {
                self.sample();
                self.paint();
                // Ya que está despierto: solo avisa de cómo se mueve la ventana activa.
                self.follow_glass();
            }
            T_CHECK => {
                self.stop_timer(T_CHECK);
                let list = std::mem::take(&mut self.pending);
                let mut changed = std::mem::take(&mut self.retile_soon);
                for (h, tries) in list {
                    changed |= self.check(h, tries);
                }
                if changed {
                    self.arrange(true);
                }
            }
            T_FULLSCREEN => {
                self.stop_timer(T_FULLSCREEN);
                self.check_fullscreen();
            }
            T_RELOAD => {
                self.stop_timer(T_RELOAD);
                self.reload(false);
            }
            T_TASKBAR => {
                self.stop_timer(T_TASKBAR);
                if self.settings.taskbar.hide && !self.peeking {
                    recovery::keep_taskbar_hidden();
                }
            }
            T_APPS => {
                self.stop_timer(T_APPS);
                self.refresh_apps();
                self.paint();
            }
            T_PANEL => self.tick_dials(),
            T_FOLLOW => self.follow_moves(),
            T_HELPER => {
                self.stop_timer(T_HELPER);
                self.ask_helper();
            }
            T_SWITCH => self.show_switcher(),
            T_MENU => self.menu_waited(),
            T_TUCK => self.tuck_bars(),
            T_PREVIEW => self.preview_due(),
            T_GLASS => self.follow_glass(),
            T_FILES => self.enter_now(),
            T_NEWS => self.look_news(),
            T_STAGE => self.end_transition(),
            T_VERIFY => {
                self.stop_timer(T_VERIFY);
                self.verify();
                self.recheck_foreground();
                self.follow_glass();
            }
            T_FRONT => {
                self.stop_timer(T_FRONT);
                self.recheck_foreground();
                // Si su programa está ocupado, tarda más.
                if std::mem::take(&mut self.look_twice) {
                    self.timer(T_FRONT, 500);
                }
            }
            T_SCREENS => {
                self.stop_timer(T_SCREENS);
                self.refresh_glass();
                self.refresh_screens(false);
                self.refresh_own();
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- ventanas

    fn on_window(&mut self, event: u32, h: isize) {
        match event {
            // Pasar a una ventana que ya se conoce no cambia cuáles hay.
            EVENT_SYSTEM_FOREGROUND if self.owners.contains_key(&h) => {}
            EVENT_SYSTEM_FOREGROUND
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED => self.app_window_changed(h),
            _ => {}
        }
        match (event, &self.glazier.glass) {
            (EVENT_OBJECT_NAMECHANGE, _) | (_, None) => {}
            // Lo que pasa dentro de una ventana no cambia cuáles hay.
            _ if win::style(win::hwnd(h)).0.contains(WS_CHILD) => {}
            (EVENT_OBJECT_LOCATIONCHANGE, Some(g)) if g.moved(win::hwnd(h)).is_ok() => {}
            (EVENT_SYSTEM_MOVESIZESTART, Some(g)) if g.drag(Some(win::hwnd(h))).is_ok() => {}
            (EVENT_SYSTEM_MOVESIZEEND, Some(g)) => {
                let _ = g.drag(None);
                self.glance_soon();
            }
            _ => self.glance_soon(),
        }
        // Ya ha hecho lo que se le mandó.
        if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE)
            && self.hidden.contains(&h) == (event == EVENT_OBJECT_HIDE)
        {
            self.turning.remove(&h);
        }
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                let now = unsafe { GetForegroundWindow() };
                self.on_foreground(now);
                // A veces avisa antes de que la ventana esté delante, y no lo repite.
                if id(now) != h {
                    self.look_twice = true;
                    self.timer(T_FRONT, 60);
                }
            }
            EVENT_OBJECT_DESTROY => {
                if self.forget(h) || self.overview_shows(h) {
                    self.arrange(true);
                }
                if self.fullscreen == Some(h) {
                    self.timer(T_FULLSCREEN, 50);
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED | EVENT_SYSTEM_MINIMIZEEND => {
                if !self.wm.is_managed(h) && self.try_add(h) {
                    if id(unsafe { GetForegroundWindow() }) == h {
                        self.on_foreground(win::hwnd(h));
                    }
                    self.arrange(true);
                } else if self.hidden.contains(&h) {
                    self.check_later(h, 0);
                } else if self.settings.taskbar.hide
                    && !self.peeking
                    && matches!(win::class(win::hwnd(h)).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
                {
                    self.timer(T_TASKBAR, 100);
                }
            }
            EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED | EVENT_SYSTEM_MINIMIZESTART => {
                if self.wm.is_managed(h) {
                    self.check_later(h, 0);
                } else if self.overview_shows(h) {
                    self.arrange(true);
                }
                if self.fullscreen == Some(h) {
                    self.timer(T_FULLSCREEN, 50);
                }
            }
            EVENT_SYSTEM_MOVESIZESTART => {
                self.hurry();
                self.follow_moves();
                if self.wm.tile_of(h).is_some() && !self.activity.paused {
                    let w = win::hwnd(h);
                    self.dragging = Some(h);
                    // De una maximizada no se tira: se encoge ella sola al empezar a moverla.
                    self.grabbed = win::visible_rect(w).filter(|_| !unsafe { IsZoomed(w) }.as_bool());
                    self.pulling = false;
                }
            }
            EVENT_SYSTEM_MOVESIZEEND => self.on_drag_end(h),
            EVENT_OBJECT_LOCATIONCHANGE if self.dragging == Some(h) => self.on_drag(h),
            EVENT_OBJECT_LOCATIONCHANGE if h == self.foreground => {
                self.timer(T_FULLSCREEN, 120);
                if unsafe { IsZoomed(win::hwnd(h)) }.as_bool() {
                    self.hurry();
                }
                // Muchos programas recuperan su último sitio o cambian de tamaño
                // cuando ya llevan un momento abiertos.
                if self.dragging.is_none() && self.wm.is_managed(h) {
                    self.timer(T_VERIFY, 350);
                }
            }
            EVENT_OBJECT_NAMECHANGE if h == self.foreground => {
                // Algunas se enseñan sin título y lo ponen cuando acaban de cargar.
                if !self.wm.is_managed(h) {
                    self.check_later(h, 5);
                }
                if self.settings.sources.contains(&Source::Title) {
                    self.data.snap.title = win::title(win::hwnd(h));
                    self.paint();
                }
            }
            _ => {}
        }
    }

    fn check_later(&mut self, h: isize, tries: u8) {
        self.pending.insert(h, tries);
        self.timer(T_CHECK, 60);
    }

    /// Se le mandó enseñarse u ocultarse y todavía no ha tenido tiempo: primero sale el
    /// escenario y después lo hace su programa. Hasta entonces, que se vea o no no dice nada.
    fn is_turning(&self, h: isize) -> bool {
        self.turning.get(&h).is_some_and(|t| t.elapsed() < TURN)
    }

    /// No se ve porque la ocultó Tessera o porque aún no ha vuelto, pero sigue abierta.
    fn is_away(&self, h: isize) -> bool {
        self.hidden.contains(&h) || self.is_turning(h)
    }

    /// Compara una ventana con lo que sabemos de ella. Se hace con un pequeño
    /// retraso porque ocultar y mostrar es asíncrono y los avisos llegan tarde.
    fn check(&mut self, h: isize, tries: u8) -> bool {
        let w = win::hwnd(h);
        if !unsafe { IsWindow(Some(w)) }.as_bool() {
            return self.forget(h);
        }
        let visible = unsafe { IsWindowVisible(w) }.as_bool();
        let hidden = self.hidden.contains(&h);
        if visible == hidden && self.is_turning(h) {
            self.check_later(h, tries);
            return false;
        }
        if hidden {
            // El programa se mostró por su cuenta: se va a su escritorio.
            return visible && !unsafe { IsHungAppWindow(w) }.as_bool() && self.wm.on_focus(h);
        }
        match (win::classify(w), self.wm.is_managed(h)) {
            (Kind::Skip, true) => {
                self.app_window_changed(h);
                self.forget(h)
            }
            (Kind::Tile | Kind::Fixed | Kind::Float, false) => self.try_add(h),
            (Kind::Untitled, false) if tries < 5 => {
                self.check_later(h, tries + 1);
                false
            }
            _ => false,
        }
    }

    fn try_add(&mut self, h: isize) -> bool {
        if self.wm.is_managed(h) || self.denied.contains(&h) {
            return false;
        }
        let w = win::hwnd(h);
        let kind = win::classify(w);
        let float = match kind {
            Kind::Tile | Kind::Fixed => false,
            Kind::Float => true,
            Kind::Untitled => {
                if !self.pending.contains_key(&h) {
                    self.check_later(h, 1);
                }
                return false;
            }
            Kind::Skip => return false,
        };
        let class = win::class(w);
        let v = rules::evaluate(&self.settings.rules, &win::exe(w), &class, &win::title(w));
        if v.ignore {
            return false;
        }
        let float = v.float.unwrap_or(float || class == CALCULATOR) || win::is_fullscreen(w);
        self.wm.add(h, Some(win::monitor_of(w)), float, v.workspace);
        if !float {
            let fixed = kind == Kind::Fixed;
            let min = if fixed { win::without_shadow(w, win::normal_size(w)) } else { (0, 0) };
            self.wm.set_limit(h, Limit { min, fixed });
            self.ask(h);
        }
        self.fresh.insert(h);
        self.retile_tries = 0;
        if let Some(o) = v.opacity {
            self.opacity.insert(h, o);
        }
        self.style(h, h == self.foreground);
        if !float && self.settings.tuning.tiling && unsafe { IsZoomed(w) }.as_bool() {
            unsafe {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                if GetWindowPlacement(w, &mut p).is_ok() {
                    p.showCmd = SW_SHOWNOACTIVATE.0 as u32;
                    p.flags |= WPF_ASYNCWINDOWPLACEMENT;
                    let _ = SetWindowPlacement(w, &p);
                }
            }
        }
        true
    }

    /// Hay ventanas de administrador sin colocar: arranca el ayudante y espera a
    /// que esté listo, o las deja a su aire si no está instalado.
    fn ask_helper(&mut self) {
        if self.elevated.is_empty() {
            return;
        }
        if helper::alive().is_some() {
            self.elevated.clear();
            self.helper_tries = 0;
            helper::catch_up();
            return self.arrange(false);
        }
        let installed = helper::installed();
        if installed && self.helper_tries < HELPER_TRIES {
            if self.helper_tries == 0
                && let Err(e) = helper::start()
            {
                log::line(&format!("ayudante de administrador: {e}"));
            }
            self.helper_tries += 1;
            return self.timer(T_HELPER, 80);
        }
        let mut removed = false;
        for h in std::mem::take(&mut self.elevated) {
            self.denied.insert(h);
            removed |= self.wm.remove(h);
        }
        if removed {
            self.arrange(true);
        }
        if !installed && !std::mem::replace(&mut self.hinted, true) {
            self.tray.notify(
                "Programa de administrador",
                "Windows no deja moverlo. Para incluirlo en el mosaico, pulsa el icono de Tessera y activa «Colocar también los programas de administrador».",
            );
        }
    }

    fn forget(&mut self, h: isize) -> bool {
        self.elevated.remove(&h);
        helper::forget(h);
        self.shadows.remove(&h);
        self.fresh.remove(&h);
        self.denied.remove(&h);
        self.opacity.remove(&h);
        self.pending.remove(&h);
        self.stubborn.remove(&h);
        self.asked.remove(&h);
        self.turning.remove(&h);
        self.leaving.retain(|l| *l != h);
        if let Some(a) = &self.animator {
            let _ = a.send(Msg::Forget(h));
        }
        if self.hidden.remove(&h) {
            let _ = recovery::update(|s| s.hidden.retain(|m| m.hwnd != h));
        }
        self.wm.remove(h)
    }

    /// Mientras se arrastra, las demás ventanas se van adaptando.
    fn on_drag(&mut self, h: isize) {
        // Más seguido solo daría trabajo a las aplicaciones: tienen que redibujarse.
        if self.dragged_at.elapsed() >= Duration::from_millis(12) {
            self.dragged_at = Instant::now();
            if self.follow_drag(h) {
                self.arrange(true);
            }
        }
    }

    fn on_drag_end(&mut self, h: isize) {
        self.timer(T_FULLSCREEN, 50);
        if self.dragging.take() == Some(h) {
            self.follow_drag(h);
            self.arrange(true);
        }
    }

    /// Si se tira de un borde se ajusta el reparto; si se mueve entera, se intercambia con la
    /// ventana sobre la que está el puntero. Devuelve si cambió algo.
    fn follow_drag(&mut self, h: isize) -> bool {
        let (Some(old), Some(new)) = (self.wm.tile_of(h), win::visible_rect(win::hwnd(h))) else { return false };
        // Comparar con su hueco no basta: al cruzarse con otra recibe el de esa, que puede ser
        // de otro tamaño, y ella conserva el suyo hasta que se suelta.
        let far = |a: i32, b: i32| (a - b).abs() > 4;
        self.pulling =
            self.grabbed.is_some_and(|g| g.keeps_corner(&new) && (self.pulling || far(g.w, new.w) || far(g.h, new.h)));
        if self.pulling {
            let snap = |a: i32, b: i32| if (a - b).abs() <= 4 { a } else { b };
            let (l, t) = (snap(old.x, new.x), snap(old.y, new.y));
            let (r, b) = (snap(old.right(), new.right()), snap(old.bottom(), new.bottom()));
            self.wm.resized(h, Rect::new(l, t, r - l, b - t));
            return self.wm.tile_of(h) != Some(old);
        }
        let (x, y) = win::pointer();
        match self.wm.tile_at(x, y).filter(|o| *o != h) {
            Some(other) => {
                self.wm.swap(h, other);
                self.wm.on_focus(h);
                true
            }
            None => false,
        }
    }

    /// Mira cuál es la ventana activa, por si su aviso aún no ha llegado o llegó antes de tiempo.
    /// Hace falta antes de actuar sobre ella y antes de anotar a cuál devolver el teclado.
    pub(super) fn recheck_foreground(&mut self) {
        let w = unsafe { GetForegroundWindow() };
        // Una que se acaba de ocultar puede seguir siendo la activa un momento. Atenderla ahora
        // desharía el cambio de escritorio que la ocultó.
        if id(w) != self.foreground && !self.hidden.contains(&id(w)) {
            self.on_foreground(w);
        }
    }

    /// `w` es la ventana activa.
    fn on_foreground(&mut self, w: HWND) {
        folders::mind();
        let pid = win::pid(w);
        // Ninguna o una propia: nada que cambiar.
        if pid == 0 || pid == std::process::id() || win::class(w) == programs::OWNER {
            return;
        }
        self.glance();
        let h = id(w);
        // Al ocultar la activa, Windows elige otra, que puede ser la siguiente por ocultar. No
        // la ha pedido nadie, y volver a su escritorio desharía el cambio.
        if self.hidden.contains(&h) && self.is_turning(h) {
            return;
        }
        self.leave_panel();
        self.leave_overview(Some(h));
        if let Some(i) = &self.icons {
            i.keep_first();
        }
        if self.peeking && !win::is_shell(w) {
            self.end_peek();
        }
        if h != self.foreground {
            self.recent.retain(|r| *r != h);
            self.recent.insert(0, h);
            self.recent.truncate(64);
            self.calls.remove(&h);
            // La última usada de cada programa es la que sale al pulsarlo.
            if let Some(a) = self.apps.iter_mut().find(|a| a.windows.contains(&h)) {
                a.windows.retain(|w| *w != h);
                a.windows.insert(0, h);
            }
            let previous = std::mem::replace(&mut self.foreground, h);
            if !self.asked.contains_key(&h) {
                self.hurry();
            }
            self.used_news();
            listen(&mut self.title_hook, EVENT_OBJECT_NAMECHANGE, w);
            listen(&mut self.moves_hook, EVENT_OBJECT_LOCATIONCHANGE, w);
            if self.wm.is_managed(previous) {
                self.style(previous, false);
            }
        }
        let added = self.try_add(h);
        let switched = self.wm.on_focus(h);
        if self.wm.is_managed(h) {
            self.style(h, true);
        }
        if win::is_desktop(w) {
            self.raise_widgets(w);
        } else if self.raised && !win::is_shell(w) {
            self.lower_widgets();
        }
        self.data.snap.title = if win::is_shell(w) { String::new() } else { win::title(w) };
        self.check_fullscreen();
        if added || switched {
            self.arrange(true);
        } else {
            self.paint();
        }
        self.land();
    }

    /// Windows avisa de la ventana activa con lo mismo que del puntero que pasa por
    /// ella, hasta mil veces por segundo. Al primer aviso que no es suyo se deja de
    /// escuchar un momento, y después se mira si se ha movido.
    fn rest_from_moves(&mut self) {
        if self.dragging.is_some() {
            return;
        }
        if let Some(hook) = self.moves_hook.take() {
            let _ = unsafe { UnhookWinEvent(hook) };
            self.seen_at = win::window_rect(win::hwnd(self.foreground));
            self.timer(T_FOLLOW, 250);
        }
    }

    fn follow_moves(&mut self) {
        self.stop_timer(T_FOLLOW);
        let (h, w) = (self.foreground, win::hwnd(self.foreground));
        if self.moves_hook.is_none() && unsafe { IsWindow(Some(w)) }.as_bool() {
            listen(&mut self.moves_hook, EVENT_OBJECT_LOCATIONCHANGE, w);
            if win::window_rect(w) != self.seen_at.take() {
                self.on_window(EVENT_OBJECT_LOCATIONCHANGE, h);
            }
        }
    }

    /// Al mostrar el escritorio, los widgets quedarían tapados por él.
    fn raise_widgets(&mut self, desktop: HWND) {
        self.raised = true;
        let after = unsafe { GetWindow(desktop, GW_HWNDPREV) }.unwrap_or(HWND_TOP);
        for p in &self.placed {
            if let What::Widget(i) = p.what
                && self.settings.widgets[i].layer == Layer::Desktop
                && p.surface.hwnd != after
            {
                p.surface.stack(after);
            }
        }
    }

    /// Al volver a una ventana, los widgets no deben quedar por encima de ella.
    fn lower_widgets(&mut self) {
        self.raised = false;
        for p in &self.placed {
            if let What::Widget(i) = p.what
                && self.settings.widgets[i].layer == Layer::Desktop
            {
                p.surface.stack(HWND_BOTTOM);
            }
        }
    }

    /// Ocupa la pantalla porque quiere, y no porque la colocamos así: sin barra que respetar
    /// ni separación, a una ventana normal que esté sola le toca todo.
    fn takes_screen(&self, w: HWND) -> bool {
        let placed = || self.wm.tile_of(id(w)).is_some_and(|t| win::visible_rect(w) == Some(t));
        let own = win::pid(w) == std::process::id();
        !own && win::is_fullscreen(w) && !(win::style(w).0.contains(WS_CAPTION | WS_THICKFRAME) && placed())
    }

    fn check_fullscreen(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        let now = if self.takes_screen(fg) {
            Some(id(fg))
        } else {
            // Sigue contando mientras el foco esté en otro monitor.
            self.fullscreen.filter(|f| {
                let w = win::hwnd(*f);
                self.takes_screen(w) && (fg.is_invalid() || win::monitor_of(fg) != win::monitor_of(w))
            })
        };
        if now == self.fullscreen {
            return;
        }
        let left = self.fullscreen.is_some() && now.is_none();
        let previous = std::mem::replace(&mut self.fullscreen, now);
        if let Some(h) = now {
            self.fade(h, 1.0);
            self.hurry();
        }
        if let Some(h) = previous.filter(|h| self.wm.is_managed(*h)) {
            self.style(h, h == self.foreground);
        }
        self.activity.fullscreen = now.is_some() && self.settings.performance.pause_fullscreen;
        self.activity_changed();
        if left {
            self.arrange(false);
        }
    }

    fn activity_changed(&mut self) {
        self.drop_preview();
        if self.fullscreen.is_some() || self.activity.locked || self.activity.display_off {
            self.drop_overview();
        }
        self.refresh_glass();
        self.update_visibility();
        self.watch_keys();
        if self.activity.sampling() {
            self.placed.iter_mut().for_each(|p| p.surface.renew());
            self.sampler.forget();
            self.sample();
            self.schedule();
            self.wait_news();
            self.paint();
        } else {
            self.stop_timer(T_CLOCK);
            self.stop_timer(T_SAMPLE);
        }
    }

    // -------------------------------------------------------------- disposición

    /// Bordes invisibles de una ventana que va a estar en `monitor`. Dependen de
    /// la escala, así que solo valen si se midieron en ese mismo monitor.
    fn shadow(&mut self, h: isize, monitor: isize) -> [i32; 4] {
        let cached = self.shadows.get(&h).copied();
        if let Some((m, s)) = cached
            && m == monitor
        {
            return s;
        }
        let w = win::hwnd(h);
        // Maximizada, los bordes son otros; se mide cuando termine de restaurarse.
        if !unsafe { IsZoomed(w) }.as_bool()
            && win::monitor_of(w) == monitor
            && let Some(s) = win::shadow(w)
        {
            self.shadows.insert(h, (monitor, s));
            return s;
        }
        if !self.retile_soon && self.retile_tries < 5 {
            self.retile_soon = true;
            self.retile_tries += 1;
            self.timer(T_CHECK, 120);
        }
        cached.map_or([0; 4], |c| c.1)
    }

    fn arrange(&mut self, animated: bool) {
        let plan = self.wm.plan();
        let show: Vec<isize> = plan.show.iter().copied().filter(|h| self.hidden.contains(h)).collect();
        let mut hide: Vec<isize> = plan.hide.iter().copied().filter(|h| !self.hidden.contains(h)).collect();
        if !show.is_empty() || !hide.is_empty() {
            let marks: Vec<Mark> = hide.iter().map(|h| Mark { hwnd: *h, pid: win::pid(win::hwnd(*h)) }).collect();
            let saved = recovery::update(|s| {
                s.hidden.retain(|m| !show.contains(&m.hwnd));
                s.hidden.extend(marks);
            });
            if let Err(e) = saved {
                // Sin constancia en disco no se oculta nada.
                log::line(&format!("no se pudo guardar el estado: {e}"));
                hide.clear();
            }
            self.hidden.retain(|h| !show.contains(h));
            self.hidden.extend(&hide);
            // Las que aún se estaban yendo no llegaron a ocultarse: ya están a la vista.
            self.turning.retain(|h, _| !show.contains(h));
            let back = show.iter().filter(|h| !self.leaving.contains(h));
            self.turning.extend(back.chain(&hide).map(|h| (*h, Instant::now())));
        }

        let mut moves = Vec::with_capacity(plan.place.len());
        let mut goals = Vec::with_capacity(plan.place.len());
        if self.activity.tiling() {
            for (h, r) in plan.place {
                let w = win::hwnd(h);
                let zoomed = unsafe { IsZoomed(w) }.as_bool();
                let held = self.dragging == Some(h);
                if held || self.fullscreen == Some(h) || (zoomed && !self.fresh.contains(&h)) {
                    continue;
                }
                let (cx, cy) = r.center();
                let monitor = self.screens.iter().find(|s| s.full.contains(cx, cy)).map_or(0, |s| s.id);
                let [l, t, rr, b] = self.shadow(h, monitor);
                let mut outer = Rect::new(r.x - l, r.y - t, r.w + l + rr, r.h + t + b);
                let limit = self.wm.limit(h);
                if limit.fixed && limit.min == (r.w, r.h) {
                    // Su tamaño lo decide el programa: solo se mueve.
                    (outer.w, outer.h) = win::normal_size(w);
                }
                moves.push((h, outer));
                goals.push((h, r));
            }
        }
        let a = &self.settings.animations;
        let mut animate = (animated && a.enabled && a.duration_ms > 0 && self.activity.animations())
            .then_some((a.duration_ms, a.easing));
        // Lo que ya se iba y sigue fuera se oculta con el resto.
        self.leaving.retain(|h| !show.contains(h));
        hide.extend(std::mem::take(&mut self.leaving));
        // La vista general se pone al día aunque no haya animaciones.
        let travel = animate.or(self.overview_on().map(|_| (0, Easing::Linear)));
        let mut after = vec![];
        if let Some((ms, easing)) = travel
            && self.dragging.is_none()
            && let Some(curtains) = self.transition(&goals, &show, &hide, ms, easing)
        {
            (animate, after) = (None, curtains);
            self.leaving = std::mem::take(&mut hide);
        }
        if !self.retile_soon {
            self.fresh.clear();
        }
        if !goals.is_empty() {
            // Lo que se contestó antes de esto ya no dice si se atendió.
            self.asked.retain(|_, q| !q.answered);
            let ms = 300 + if animated { a_ms(&self.settings.animations) } else { 0 };
            self.settle = Instant::now() + Duration::from_millis(ms as u64);
            self.timer(T_VERIFY, ms);
        }
        if let Some(tx) = &self.animator {
            let _ = tx.send(Msg::Place(Batch { after, moves, animate, show, hide }));
        }
        self.paint();
    }

    fn focus(&mut self, h: Option<isize>) {
        let target = match h {
            Some(h) => win::hwnd(h),
            // Escritorio vacío: el teclado no debe seguir en una ventana oculta.
            None => unsafe { GetShellWindow() },
        };
        if target.is_invalid() {
            return;
        }
        win::to_front(target);
        if h.is_some_and(|h| self.wm.is_floating(h)) {
            let how = SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
            let _ = unsafe { SetWindowPos(target, Some(HWND_TOP), 0, 0, 0, 0, how) };
        }
    }

    // --------------------------------------------------------------- apariencia

    fn style(&self, h: isize, active: bool) {
        let w = win::hwnd(h);
        // A pantalla completa Windows entrega los cuadros sin pasar por el
        // compositor; cualquier efecto se lo impediría al juego.
        if win::is_fullscreen(w) {
            return;
        }
        let b = &self.settings.borders;
        if b.enabled || b.corners != Corners::Default {
            let known = recovery::get(|s| s.styled.iter().any(|m| m.hwnd == h));
            if !known {
                let mark = Mark { hwnd: h, pid: win::pid(w) };
                let _ = recovery::update(|s| {
                    s.styled.retain(|m| unsafe { IsWindow(Some(win::hwnd(m.hwnd))) }.as_bool());
                    s.styled.push(mark);
                });
                let c = match b.corners {
                    Corners::Default => DWMWCP_DEFAULT,
                    Corners::Round => DWMWCP_ROUND,
                    Corners::Small => DWMWCP_ROUNDSMALL,
                    Corners::Square => DWMWCP_DONOTROUND,
                };
                win::set_dwm(w, DWMWA_WINDOW_CORNER_PREFERENCE, c.0 as u32);
            }
            if b.enabled {
                win::set_dwm(w, DWMWA_BORDER_COLOR, win::colorref(if active { b.active } else { b.inactive }));
            }
        }
        let o = &self.settings.opacity;
        let alpha = match self.opacity.get(&h) {
            Some(v) => *v,
            None if o.enabled && !active => o.inactive,
            None => 1.0,
        };
        self.fade(h, alpha);
    }

    fn fade(&self, h: isize, alpha: f32) {
        let w = win::hwnd(h);
        let ours = recovery::get(|s| s.faded.iter().any(|m| m.hwnd == h));
        if alpha >= 1.0 {
            if ours {
                recovery::unfade(w);
                let _ = recovery::update(|s| s.faded.retain(|m| m.hwnd != h));
            }
            return;
        }
        let (_, ex) = win::style(w);
        if !ours {
            // La ventana ya gestiona su propia transparencia.
            if ex.contains(WS_EX_LAYERED) {
                return;
            }
            let mark = Mark { hwnd: h, pid: win::pid(w) };
            if recovery::update(|s| s.faded.push(mark)).is_err() {
                return;
            }
            unsafe { SetWindowLongPtrW(w, GWL_EXSTYLE, (ex | WS_EX_LAYERED).0 as isize) };
        }
        let _ = unsafe { SetLayeredWindowAttributes(w, COLORREF(0), (alpha * 255.0) as u8, LWA_ALPHA) };
    }

    fn apply_system(&self) {
        let system = self.settings.system.clone();
        let nothing = system == Default::default() && recovery::get(|s| s.tweaks.is_empty());
        let tools = self.settings.tools.clone();
        // Avisar a las demás ventanas puede tardar; no debe frenar la interfaz.
        std::thread::spawn(move || {
            if !nothing && let Err(e) = tweaks::apply(&system) {
                log::line(&format!("ajustes de Windows: {e}"));
            }
            if let Err(e) = openers::apply(&tools) {
                log::line(&format!("con qué se abren los archivos: {e}"));
            }
            if let Err(e) = folders::apply(&tools) {
                log::line(&format!("carpetas: {e}"));
            }
        });
    }

    /// Lo que impide ahora mismo que haya vidrio, aunque esté pedido.
    fn no_glass(&self) -> Option<NoGlass> {
        NoGlass::now(self.activity.battery_saver)
    }

    /// Ha cambiado qué ventanas hay. Suelen venir varios avisos seguidos: se mira una vez.
    fn glance_soon(&mut self) {
        if !std::mem::replace(&mut self.glass_due, true) {
            self.timer(T_GLASS, 30);
        }
    }

    /// Mira qué ventanas hay detrás del vidrio.
    fn follow_glass(&mut self) {
        self.stop_timer(T_GLASS);
        self.glass_due = false;
        match self.glazier.look() {
            Ok(g) if g.soon => self.timer(T_GLASS, 1000),
            Ok(_) => {}
            Err(e) => {
                log::line(&format!("vidrio: {e}"));
                self.refresh_glass();
            }
        }
    }

    /// Pone o quita el vidrio, según lo que se pida y lo que Windows permita ahora.
    fn refresh_glass(&mut self) {
        let g = self.settings.glass;
        let why = self.no_glass().filter(|_| g.enabled);
        let changed = why != self.no_glass;
        if changed {
            self.no_glass = why;
            log::line(&format!("vidrio: {}", why.map_or("nada lo impide", NoGlass::reason)));
        }
        let style = Style { kind: g.style, tone: self.settings.look.background, saturation: g.saturation };
        let other = self.glazier.set((g.enabled && why.is_none()).then_some(style));
        if self.overview.is_some() {
            self.show_through();
        }
        if self.glazier.glass.is_some() {
            // Para comprobar que se ha puesto bien; lo de detrás ya lo ha mirado.
            self.glass_due = false;
            self.timer(T_GLASS, 1000);
        } else if g.enabled && self.glazier.is_waiting() {
            self.timer(T_SCREENS, 2000);
        }
        let solid = &self.settings.look;
        let look = match &self.glazier.glass {
            Some(made) => solid.over_glass(made.style.kind.tint(g.panels)),
            None => solid.clone(),
        };
        let old = std::mem::replace(&mut self.look, look);
        self.dress();
        for s in self.panel.iter_mut().map(|p| &mut p.surface).chain(self.overview.iter_mut().map(|o| &mut o.surface)) {
            (s.glass, s.hover) = (self.glazier.glass.clone(), self.look.hover());
        }
        if old != self.look || other {
            self.paint();
            self.refresh_panel();
        }
        if old != self.look || other || changed {
            self.refresh_menu();
        }
    }

    // --------------------------------------------------------- barra y widgets

    fn hide_taskbar(&self) {
        recovery::hide_taskbar();
        self.timer(T_TASKBAR, 500);
    }

    /// Empieza o deja de recibir los iconos de notificación.
    fn host_icons(&mut self) {
        if !self.settings.taskbar.icons {
            self.icons = None;
        } else if self.icons.is_none() {
            match notify::Host::start(id(self.main), WM_ICONS) {
                Ok(h) => self.icons = Some(h),
                Err(e) => log::line(&format!("iconos de notificación: {e}")),
            }
        }
    }

    // ---------------------------------------------------------------- comandos

    fn report(&self, r: Result<(), String>) {
        if let Err(e) = r {
            log::line(&e);
            self.tray.notify("Tessera", &e);
        }
    }

    /// Abre algo elegido en la barra, el inicio o un menú: con el programa de Tessera que
    /// ocupa su lugar, si lo hay.
    fn open(&self, how: programs::How, target: &str) -> Result<(), String> {
        if how != programs::How::Normal || !self.open_own(target, false) {
            programs::open_as(how, target)?;
        }
        Ok(())
    }

    /// Otra ventana de un programa que ya tiene alguna.
    fn open_another(&self, target: &str) -> Result<(), String> {
        if self.open_own(target, true) { Ok(()) } else { programs::open(target) }
    }

    fn open_own(&self, target: &str, another: bool) -> bool {
        let Some((own, original)) = self.stand_in(target) else { return false };
        let Some(exe) = own.path() else { return false };
        let args = if another && own.tabs { vec![copies::NEW.into()] } else { vec![] };
        let original = original.to_string();
        programs::open_own(exe, args, move || programs::open_windows(&original));
        true
    }

    /// El de Tessera que se abre en vez de ese, y a cuál de Windows reemplaza.
    fn stand_in<'a>(&'a self, target: &'a str) -> Option<(&'static Own, &'a str)> {
        let on = |o: &&Own| (o.enabled)(&self.settings.tools) && o.path().is_some();
        let own = |t| Some((Own::instead_of(t).filter(on)?, t));
        own(target).or_else(|| own(self.index.exe_of(target)))
    }

    fn run_command(&mut self, cmd: &Command) {
        self.recheck_foreground();
        // Con la vista general abierta, lo que no sea cosa del sonido sale antes de ella.
        let stays = matches!(cmd, Command::Overview | Command::Volume(_) | Command::Mute | Command::Media(_));
        if !stays {
            self.leave_overview(None);
        }
        self.obey(cmd);
        if !stays {
            self.land();
        }
        self.refresh_own();
    }

    fn obey(&mut self, cmd: &Command) {
        match cmd {
            Command::Exec(argv) => self.report(programs::launch(argv)),
            Command::Open(t) => self.report(programs::open(t)),
            Command::Close => {
                if let Some(h) = self.wm.focused().filter(|h| *h == self.foreground) {
                    let _ = unsafe { PostMessageW(Some(win::hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            Command::Reload => self.reload(true),
            Command::Quit => self.quit = true,
            Command::TogglePause => {
                self.activity.paused = !self.activity.paused;
                self.arrange(true);
            }
            Command::ToggleBar | Command::ToggleWidgets => {
                if *cmd == Command::ToggleBar {
                    self.bars_on = !self.bars_on;
                } else {
                    self.widgets_on = !self.widgets_on;
                }
                self.refresh_screens(true);
            }
            Command::Volume(by) => {
                self.sampler.audio.change(*by);
                self.refresh_volume();
            }
            Command::Mute => {
                self.sampler.audio.toggle_mute();
                self.refresh_volume();
            }
            Command::Media(m) => input::tap(match m {
                Media::PlayPause => VK_MEDIA_PLAY_PAUSE,
                Media::Next => VK_MEDIA_NEXT_TRACK,
                Media::Previous => VK_MEDIA_PREV_TRACK,
            }),
            // Sin panel de iconos, los enseña la barra de Windows.
            Command::Panel(Panel::Tray) if !self.icons.as_ref().is_some_and(notify::Host::ready) => self.peek_taskbar(),
            Command::Panel(p) => self.toggle_panel(*p),
            Command::PeekTaskbar => self.peek_taskbar(),
            Command::DarkMode => {
                let on = !tweaks::is_dark();
                self.report(tweaks::set_dark(on));
            }
            Command::Power(p) => self.power(*p),
            Command::App(i) => self.click_app(*i),
            Command::NewWindow(i) => self.new_window(*i),
            Command::QuickMenu => self.windows_menu(),
            Command::Snap(to) => self.snap(*to),
            Command::WorkspaceStep(by) => self.step_workspace(*by),
            Command::Overview => self.toggle_overview(),
            Command::Pick(_) | Command::Fold(_) | Command::Dial(_) | Command::Scrollbar => {}
            _ => {
                let Outcome { relayout, focus } = self.wm.run(cmd);
                // Primero el foco: al ocultar la ventana activa, Windows elegiría
                // otra por su cuenta.
                if focus.is_some() || matches!(cmd, Command::Workspace(_) | Command::Send(_)) {
                    self.focus(focus);
                }
                if *cmd == Command::Retile {
                    self.shadows.clear();
                    self.fresh.extend(self.wm.windows());
                }
                if relayout {
                    self.retile_tries = 0;
                    self.arrange(true);
                } else {
                    self.paint();
                }
            }
        }
    }

    /// Pasa al escritorio con ventanas de al lado. Detrás del último hay siempre uno vacío.
    fn step_workspace(&mut self, by: i32) {
        let used: Vec<u8> = self.offered(0).iter().map(|w| w.index).collect();
        let at = used.iter().position(|w| *w == self.wm.active()).unwrap_or(0);
        if let Some(to) = at.checked_add_signed(by as isize).and_then(|i| used.get(i)).copied() {
            self.run_command(&Command::Workspace(to));
        }
    }

    /// Mueve la ventana por el mosaico y, si no queda sitio, la amplía o la minimiza.
    fn snap(&mut self, to: Dir) {
        let one = self.wm.ws(self.wm.active()).layout == Layout::Monocle;
        if one && to == Dir::Up {
            return;
        }
        if one {
            self.wm.run(&Command::ToggleMonocle);
        }
        let moved = !(one && to == Dir::Down) && self.wm.run(&Command::Move(to)).relayout;
        match to {
            Dir::Up if !moved && !one => self.wm.run(&Command::ToggleMonocle),
            Dir::Down if !moved && !one => return self.show_window(self.foreground, SW_MINIMIZE),
            _ => Outcome::default(),
        };
        self.retile_tries = 0;
        self.arrange(true);
    }

    /// Resalta lo que hay bajo el puntero.
    fn on_pointer(&mut self, h: HWND, at: Option<(i32, i32)>) {
        if at.is_some() && self.pointer_in != Some(id(h)) {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                ..Default::default()
            };
            let _ = unsafe { TrackMouseEvent(&mut t) };
        }
        match at {
            Some(_) => self.pointer_in = Some(id(h)),
            None => {
                // El aviso de salir de una llega cuando ya se está en otra.
                self.pointer_in = self.pointer_in.filter(|p| *p != id(h));
                self.tuck_soon(PATIENCE);
            }
        }
        if at.map_or(self.carrying().is_some(), |(x, _)| self.carry_app(h, x)) {
            return;
        }
        let now = self.now();
        if let Some(s) = self.surface(h) {
            s.point(at, now);
            let app = if let Some(Command::App(i)) = s.under() { Some(*i) } else { None };
            self.hover_app(app);
        }
    }

    /// Lo que hay bajo el puntero cede mientras se mantiene pulsado.
    fn on_press(&mut self, h: HWND, down: bool) {
        let now = self.now();
        if let Some(s) = self.surface(h) {
            s.press(down, now);
        }
    }

    fn surface(&mut self, h: HWND) -> Option<&mut Surface> {
        let panel = self.panel.iter_mut().map(|p| &mut p.surface);
        let preview = self.preview.iter_mut().map(|p| &mut p.surface);
        let overview = self.overview.iter_mut().map(|o| &mut o.surface);
        panel.chain(preview).chain(overview).chain(self.placed.iter_mut().map(|p| &mut p.surface)).find(|s| s.hwnd == h)
    }

    /// Pone o quita la vigilancia de las teclas especiales. En un juego no hay
    /// ninguna, para no añadir ni un microsegundo a sus pulsaciones.
    fn watch_keys(&mut self) {
        let k = &self.settings.keyboard;
        let own = |o: &Own| (o.enabled)(&self.settings.tools) && o.path().is_some();
        let [tasks, calculator, explorer] = [&programs::TASKS, &programs::CALCULATOR, &programs::EXPLORER].map(own);
        let some = k.win || k.alt_tab || k.hold_for_help || tasks || calculator || explorer || !self.hooked.is_empty();
        if !some || self.fullscreen.is_some() || self.activity.locked {
            self.keys = None;
        } else if self.keys.is_none() {
            let one = |(chord, c): &(Chord, Command)| Shortcut { chord: *chord, tiled: matches!(c, Command::Snap(_)) };
            let shortcuts = self.hooked.iter().map(one).collect();
            let (win, alt_tab, help) = (k.win, k.alt_tab, k.hold_for_help);
            let watch = input::Watch { win, alt_tab, help, tasks, calculator, explorer, shortcuts };
            self.keys = Keys::new(id(self.main), watch);
            if self.keys.is_none() {
                log::line("no se pudieron vigilar la tecla Windows y Alt+Tab");
            }
        }
    }

    fn peek_taskbar(&mut self) {
        if !self.settings.taskbar.hide {
            return;
        }
        if self.peeking {
            return self.end_peek();
        }
        self.peeking = true;
        self.update_visibility();
        recovery::peek_taskbar();
    }

    fn end_peek(&mut self) {
        self.peeking = false;
        recovery::keep_taskbar_hidden();
        self.update_visibility();
    }

    fn power(&mut self, what: Power) {
        let r = match what {
            Power::Lock => unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.map_err(|e| e.message()),
            Power::Sleep => {
                // La llamada no vuelve hasta que el equipo despierta.
                std::thread::spawn(|| unsafe { SetSuspendState(0, 0, 0) });
                Ok(())
            }
            Power::ShutDown => programs::system_tool("shutdown.exe", &["/s", "/hybrid", "/t", "0"]),
            Power::Restart => programs::system_tool("shutdown.exe", &["/r", "/t", "0"]),
            Power::SignOut => programs::system_tool("shutdown.exe", &["/l"]),
        };
        self.report(r);
    }

    /// El volumen cambió, desde aquí o desde otro programa.
    fn refresh_volume(&mut self) {
        let now = self.sampler.audio.level();
        self.show_volume(now);
        let shown = now.map(sample::shown);
        if self.data.snap.volume != shown {
            self.data.snap.volume = shown;
            self.paint();
        }
    }

    /// Instala, actualiza o quita el ayudante de administrador.
    fn change_helper(&self, what: &'static str) {
        let main = id(self.main);
        // La confirmación de Windows espera al usuario; Tessera, no.
        std::thread::spawn(move || {
            let main = win::hwnd(main);
            let ok = helper::elevate(what, main);
            let _ = unsafe { PostMessageW(Some(main), WM_ELEVATED, WPARAM(ok as usize), LPARAM(0)) };
        });
    }

    /// Pone o quita el reemplazo de las herramientas de Windows.
    fn change_tools(&self, on: bool) {
        let main = id(self.main);
        std::thread::spawn(move || {
            let main = win::hwnd(main);
            let done = replace::change(on, main) as usize;
            let _ = unsafe { PostMessageW(Some(main), WM_REPLACED, WPARAM(done), LPARAM(0)) };
        });
    }

    fn unregister_keys(&mut self) {
        for i in 0..self.hotkeys.len() {
            let _ = unsafe { UnregisterHotKey(Some(self.main), i as i32) };
        }
        self.hotkeys.clear();
    }

    fn register_keys(&mut self) {
        self.unregister_keys();
        self.hooked.clone_from(&self.settings.win_keys);
        bridge::allow(&self.settings.tools);
        let mut taken = 0;
        for (chord, cmd) in &self.settings.keys {
            let i = self.hotkeys.len() as i32;
            // Al redimensionar o subir el volumen sí interesa la repetición.
            let repeat = matches!(cmd, Command::Resize(_) | Command::Volume(_));
            let mods = HOT_KEY_MODIFIERS(chord.mods) | if repeat { HOT_KEY_MODIFIERS(0) } else { MOD_NOREPEAT };
            let free = unsafe { RegisterHotKey(Some(self.main), i, mods, chord.vk) }.is_ok();
            if !free && chord.mods & keys::MOD_WIN != 0 {
                self.hooked.push((*chord, cmd.clone()));
            } else if !free {
                taken += 1;
                log::line(&format!(
                    "atajo ocupado por otro programa: modificadores {} tecla {:#x}",
                    chord.mods, chord.vk
                ));
            }
            // Se conserva el hueco para que el índice coincida con el identificador.
            self.hotkeys.push(cmd.clone());
        }
        if taken > 0 {
            self.tray.notify("Atajos ocupados", &format!("Otro programa ya usa {taken} de los atajos configurados."));
        }
    }

    fn reload(&mut self, force: bool) {
        let text = match paths::read_config(&paths::config()) {
            Ok(t) => t,
            // Muchos editores borran y vuelven a crear el archivo al guardar.
            Err(_) if !force => return,
            Err(e) => return self.report(Err(e)),
        };
        if text == self.config_text && !force {
            return;
        }
        self.config_text.clone_from(&text);
        let new = match Settings::parse(&text) {
            Ok(s) => s,
            Err(e) => {
                log::line(&format!("configuración: {e}"));
                self.tray.notify("Configuración con errores", &format!("Se mantiene la anterior. {e}"));
                self.config_error = Some(e);
                return;
            }
        };
        self.config_error = None;
        let old = std::mem::replace(&mut self.settings, new);
        self.program_runs = vec![None; self.settings.programs.len()];
        self.data.snap.custom.clear();
        self.wm.retune(self.settings.tuning);
        self.renderer.clear_cache();
        self.register_keys();
        self.apply_system();
        match self.settings.taskbar.hide {
            hide if hide == old.taskbar.hide => {}
            true => self.hide_taskbar(),
            false => recovery::restore_taskbar(),
        }
        self.host_icons();
        self.follow_news();
        self.restyle();
        self.refresh_glass();
        self.keys = None;
        self.watch_keys();
        self.refresh_apps();
        if self.settings.shape() == old.shape() {
            // Mismas ventanas en los mismos sitios: basta con volver a dibujarlas.
            self.sample();
            self.schedule();
            self.arrange(true);
        } else {
            self.refresh_screens(true);
        }
        self.refresh_own();
        log::line("configuración aplicada");
    }

    fn restyle(&mut self) {
        // Se parte de cero para que quitar un estilo también tenga efecto.
        let styled = recovery::update(|s| std::mem::take(&mut s.styled)).unwrap_or_default();
        for m in styled {
            win::set_dwm(win::hwnd(m.hwnd), DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
            win::set_dwm(win::hwnd(m.hwnd), DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
        }
        self.opacity.clear();
        for h in self.wm.windows() {
            let w = win::hwnd(h);
            let v = rules::evaluate(&self.settings.rules, &win::exe(w), &win::class(w), &win::title(w));
            if let Some(o) = v.opacity {
                self.opacity.insert(h, o);
            }
            self.style(h, h == self.foreground);
        }
    }

    // ----------------------------------------------------------- canal de control

    fn serve_requests(&mut self) {
        for r in ipc::drain() {
            let reply = match r.line.trim() {
                "query state" => json!({"data": self.state()}),
                "query stats" => json!({"data": self.stats()}),
                line => match Command::parse(line) {
                    Ok(c) if !c.allowed_over_ipc() => {
                        json!({"error": "por seguridad, abrir programas solo se permite desde la configuración"})
                    }
                    Ok(c) => {
                        self.run_command(&c);
                        match (&c, &self.config_error) {
                            (Command::Reload, Some(e)) => json!({"error": e}),
                            _ => json!({"ok": true}),
                        }
                    }
                    Err(e) => json!({"error": e}),
                },
            };
            let _ = r.reply.send(reply);
        }
    }

    fn state(&self) -> serde_json::Value {
        let plan = self.wm.plan();
        let tiles: Vec<_> = plan.place.iter().map(|(h, r)| json!({"window": h, "rect": r})).collect();
        let surfaces: Vec<_> = self
            .placed
            .iter()
            .map(|p| json!({"window": id(p.surface.hwnd), "visible": p.surface.visible, "appbar": p.appbar}))
            .collect();
        let apps: Vec<_> = self
            .apps
            .iter()
            .map(|a| json!({"name": a.name, "key": a.key, "windows": a.windows, "calls": self.calls_of(a)}))
            .collect();
        // Dónde está cada botón, en píxeles de pantalla.
        let above = self.panel.iter().map(|p| &p.surface).chain(self.preview.iter().map(|p| &p.surface));
        let above = above.chain(self.overview.iter().map(|o| &o.surface));
        let own = above.chain(self.placed.iter().map(|p| &p.surface));
        let buttons: Vec<_> = own
            .flat_map(|s| s.scene.hits.iter().filter_map(|h| Some((&h.command, s.on_screen(h.seen()?)))))
            .map(|(c, r)| json!({"does": format!("{c:?}"), "rect": r}))
            .collect();
        json!({
            "wm": self.wm,
            "tiles": tiles,
            "hidden": self.hidden,
            "surfaces": surfaces,
            "apps": apps,
            "installed": self.index.apps.len(),
            "panel": self.panel.as_ref().map(|p| id(p.surface.hwnd)),
            "shows": self.describe_panel(),
            "menu": self.describe_menu(),
            "preview": self.describe_preview(),
            "overview": self.describe_overview(),
            "icons": self.icon_names(),
            "hosting": self.icons.as_ref().is_some_and(notify::Host::ready),
            "buttons": buttons,
            "moving": self.moving(),
            "news": self.dot.on(),
            "foreground": self.foreground,
            "config_error": self.config_error,
        })
    }

    fn stats(&self) -> serde_json::Value {
        let (private_set, working_set, private) = memory();
        let mut times: [FILETIME; 4] = Default::default();
        let [a, b, c, d] = &mut times;
        let _ = unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d) };
        let ms = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10_000.0;
        json!({
            "uptime_s": self.started.elapsed().as_secs(),
            "working_set_mb": working_set,
            "private_working_set_mb": private_set,
            "private_mb": private,
            "cpu_ms": ms(times[2]) + ms(times[3]),
            "wakeups": self.wakeups,
            "paints": self.paints,
            "animations": STATS.animations.load(Relaxed),
            "frames": STATS.frames.load(Relaxed),
            "last_frame_us": STATS.last_interval_us.load(Relaxed),
            "activity": self.activity,
            "glass": self.glazier.glass.is_some(),
            "glass_style": self.glazier.glass.as_ref().map(|g| format!("{:?}", g.style.kind).to_lowercase()),
            "shared": self.glazier.is_shared(),
            "glass_aims": self.glazier.glass.as_ref().map(|g| g.aims()),
            "no_glass": self.no_glass.map(NoGlass::reason),
        })
    }
}

/// Escucha un tipo de aviso de la ventana `w`, y deja de escuchar el que hubiera.
fn listen(hook: &mut Option<HWINEVENTHOOK>, event: u32, w: HWND) {
    unsafe {
        if let Some(old) = hook.take() {
            let _ = UnhookWinEvent(old);
        }
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(w, Some(&mut pid));
        if thread == 0 {
            // Ya no existe. Sin decir de quién, avisarían todas.
            return;
        }
        let new = SetWinEventHook(event, event, None, Some(on_win_event), pid, thread, WINEVENT_OUTOFCONTEXT);
        *hook = (!new.is_invalid()).then_some(new);
    }
}

/// Conjunto privado, conjunto de trabajo y memoria privada propios, en MB.
fn memory() -> (f32, f32, f32) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
    unsafe {
        let me = GetCurrentProcess();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(me, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size).is_err() {
            // Windows anteriores a 11 22H2 no informan del conjunto privado.
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let _ = GetProcessMemoryInfo(me, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size);
        }
    }
    let mb = |b: usize| (b as f32 / 1_048_576.0 * 10.0).round() / 10.0;
    (mb(m.PrivateWorkingSetSize), mb(m.WorkingSetSize), mb(m.PrivateUsage))
}

fn a_ms(a: &config::Animations) -> u32 {
    if a.enabled { a.duration_ms } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_movimiento_lleva_el_punto_en_que_se_hizo() {
        let class = w!("TesseraPruebaMovimientos");
        unsafe {
            let of = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: win::instance(),
                lpszClassName: class,
                ..Default::default()
            };
            assert_ne!(RegisterClassExW(&of), 0);
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let (x, y) = (100, 100);
            let h = CreateWindowExW(ex, class, None, WS_POPUP, x, y, 300, 300, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            // El movimiento se saca con el puntero en un sitio y se atiende con el puntero en otro.
            let mut m = MSG::default();
            let start = Instant::now();
            while (m.lParam.0 as i16, (m.lParam.0 >> 16) as i16) != (20, 30) {
                assert!(start.elapsed() < Duration::from_secs(10), "no llega el movimiento");
                SetCursorPos(x + 20, y + 30).unwrap();
                let _ = PeekMessageW(&mut m, Some(h), WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE);
            }
            SetCursorPos(x + 200, y + 200).unwrap();
            assert_eq!(win::pointer(), (x + 200, y + 200));
            EVENTS.take();
            DispatchMessageW(&m);
            let heard: Vec<_> = EVENTS.take().into();
            DestroyWindow(h).unwrap();
            let [Event::Message(_, WM_MOUSEMOVE, wp, _)] = heard[..] else { panic!("{} mensajes", heard.len()) };
            assert_eq!(moved_to(wp), (x + 20, y + 30));
        }
        assert_eq!(moved_to(0xFFFB_0007), (7, -5), "en una pantalla de encima");
    }
}
