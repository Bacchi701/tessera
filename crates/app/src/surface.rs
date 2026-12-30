//! Ventanas propias: barra, widgets y paneles. Se dibujan por CPU sobre un mapa de
//! bits ([`tessera_core::paint`], con las letras de [`crate::letters`]) y se entregan
//! a DWM solo cuando algo cambia, y solo la zona que cambió. No se crea un dispositivo
//! de GPU, que por sí solo ocuparía decenas de MB, y en reposo el coste es cero.

use crate::board::{self, Board, Picture, Place};
use crate::glass::{Glass, Pane, Piece};
use crate::letters::{Letters, Setter};
use crate::log;
use crate::win::{self, wide};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use tessera_core::anim::{Track, steps};
use tessera_core::command::Command;
use tessera_core::geom::Rect;
use tessera_core::paint::{Inks, Paper, Source, Stain, Written, paint};
use tessera_core::ui::{self, Color, Font, Glow, Measure, Op, RectF, Scene};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

pub use tessera_core::paint::Pixels;

/// Lo que el vidrio de una ventana corriente se mete bajo su barra de título, en puntos.
const EAVES: f32 = 16.0;

pub const CLASS: PCWSTR = w!("TesseraSurface");

/// Quien dibuja y mide. Con él se va todo lo que hizo falta cargar: la barra
/// tiene el suyo y cada panel, otro mientras está abierto.
pub struct Renderer {
    letters: Letters,
    images: RefCell<HashMap<u64, Rc<Pixels>>>,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        Ok(Self { letters: Letters::new()?, images: RefCell::default() })
    }

    /// Descarta lo que dependa de una configuración anterior.
    pub fn clear_cache(&self) {
        self.letters.clear();
    }

    pub fn has_image(&self, id: u64) -> bool {
        self.images.borrow().contains_key(&id)
    }

    /// Guarda una imagen en BGRA, con el color multiplicado por la opacidad.
    pub fn add_image(&self, id: u64, mut p: Pixels) {
        if p.side == 0 || p.data.len() != (p.side * p.side * 4) as usize {
            return;
        }
        // Al mezclar se da por hecho que ningún punto tiene más color que opacidad.
        for dot in p.data.as_chunks_mut::<4>().0 {
            *dot = dot.map(|v| v.min(dot[3]));
        }
        self.images.borrow_mut().insert(id, Rc::new(p));
    }

    pub fn keep_images(&self, keep: impl Fn(u64) -> bool) {
        self.images.borrow_mut().retain(|id, _| keep(*id));
    }

    /// Una imagen suelta, para una hoja del tablero.
    pub fn picture(&self, ops: &[Op], size: (i32, i32), scale: f32) -> Result<Picture> {
        let (mut p, all) = (Picture::new(size.0, size.1)?, Rect::new(0, 0, size.0, size.1));
        self.draw(&mut p, all, ops, scale, &[all]);
        Ok(p)
    }

    /// Quien coloca un texto en renglones con esa letra.
    pub fn setter<'a>(&'a self, font: &'a Font, scale: f32) -> Setter<'a> {
        self.letters.setter(font, scale)
    }

    /// Vuelve a pintar unas zonas, en píxeles de la ventana. La imagen tiene de ella `area`.
    fn draw(&self, on: &mut Picture, area: Rect, ops: &[Op], scale: f32, zones: &[Rect]) {
        self.letters.turn();
        let mut on = Paper { dots: on.pixels().as_chunks_mut().0, area };
        zones.iter().for_each(|z| paint(&mut on, ops, scale, *z, self));
    }
}

impl Source for Renderer {
    fn image(&self, id: u64) -> Option<Rc<Pixels>> {
        self.images.borrow().get(&id).cloned()
    }

    fn letters(&self, text: &Written, put: &mut dyn FnMut(&Stain, i32, i32)) {
        self.letters.put(text, put);
    }

    fn inks(&self, color: Color) -> Rc<Inks> {
        self.letters.inks(color)
    }
}

impl Measure for Renderer {
    fn text(&self, text: &str, font: &Font) -> (f32, f32) {
        self.letters.measure(text, font)
    }
}

/// Devuelve a Windows la memoria que los montones guardan por si vuelve a hacer
/// falta. Se llama después de soltar algo grande.
pub fn give_back() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    use windows::Win32::System::SystemServices::*;
    let what = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    let size = size_of_val(&what);
    let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&what as *const _ as _), size) };
}

/// Imagen en la que se pinta la superficie, o un trozo de ella.
struct Canvas {
    dc: HDC,
    picture: Picture,
    old: HGDIOBJ,
    /// Lo que cubre de la ventana, en píxeles.
    area: Rect,
}

impl Canvas {
    fn new(area: Rect) -> Result<Self> {
        let picture = Picture::new(area.w, area.h)?;
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            let old = SelectObject(dc, picture.bitmap.into());
            Ok(Self { dc, picture, old, area })
        }
    }

    /// Dónde cae en él una zona de la ventana.
    fn own(&self, z: Rect) -> Rect {
        Rect { x: z.x - self.area.x, y: z.y - self.area.y, ..z }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            // La imagen se borra después, ya sin nadie que la tenga elegida.
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Lo que tarda en encenderse y en apagarse lo que hay bajo el puntero, en segundos.
const GLOW_IN: f32 = 0.16;
const GLOW_OUT: f32 = 0.32;

/// Un elemento que está respondiendo al ratón.
struct Touched {
    /// Su orden y cuál es entre los que la comparten.
    key: (Command, usize),
    hover: Track,
    press: Track,
}

impl Touched {
    fn moves(&self, now: f64) -> bool {
        self.hover.moves(now) || self.press.moves(now)
    }
}

pub struct Surface {
    pub hwnd: HWND,
    pub monitor: isize,
    pub scale: f32,
    pub visible: bool,
    pub scene: Scene,
    pub rect: Rect,
    /// Color con el que se marca lo que hay bajo el puntero.
    pub hover: Color,
    /// Responde al ratón poco a poco en vez de golpe.
    pub animated: bool,
    /// Opacidad y desplazamiento vertical, para aparecer y desaparecer.
    pub alpha: u8,
    pub offset: i32,
    /// Con qué se hace el vidrio de detrás, si se puede.
    pub glass: Option<Rc<Glass>>,
    /// Está pegada al borde de la pantalla: lo que falta en las puntas hasta sus botones.
    pub reach: Option<f32>,
    /// Lo que enseña está cambiando poco a poco: enseguida habrá otro dibujo.
    pub lively: bool,
    /// Está encima de las ventanas y les da sombra.
    floats: bool,
    pane: Option<Pane>,
    /// Un panel cambia a menudo y dura poco: conserva su mapa de bits. La barra
    /// solo lo tiene mientras se mueve algo.
    lasting: bool,
    /// Dónde está el puntero, sobre qué elemento y cuáles siguen respondiendo.
    pointer: Option<(f32, f32)>,
    /// La lista se está moviendo: hasta que pare no se enciende nada.
    sliding: bool,
    lit: Option<(Command, usize)>,
    touched: Vec<Touched>,
    /// Queda algo por dibujar.
    stale: bool,
    /// Lo que tiene Windows, que lo conserva, y qué trozo de la ventana es. Aún nada si es cero.
    drawn: Vec<Op>,
    given: Rect,
    canvas: Option<Canvas>,
    /// Es una ventana corriente, con el marco de Windows, y no una capa.
    framed: bool,
    host: Option<Host>,
}

/// El dibujo no va en la ventana, sino en una hoja de un tablero que está en ella, y ocupa solo
/// el trozo en el que hay algo.
struct Host {
    board: Rc<RefCell<Board>>,
    layer: u8,
    /// La hoja y dónde empieza.
    sheet: Cell<Option<(board::Id, i32, i32)>>,
}

impl Host {
    /// Lo nuevo va siempre en otra hoja si cambia de sitio o de tamaño: así no se ve nunca lo
    /// viejo donde va lo nuevo.
    fn deliver(&self, canvas: Option<&Canvas>, zone: Option<Rect>, alpha: u8) -> Result<()> {
        let mut b = self.board.borrow_mut();
        let old = self.sheet.get();
        let Some(c) = canvas else {
            return old.map_or(Ok(()), |(id, x, y)| b.place(id, Place::at(x, y, alpha as f32 / 255.0)));
        };
        let (Rect { x, y, w, h }, opacity) = (c.area, alpha as f32 / 255.0);
        if let (Some(z), Some(to)) = (zone, old.and_then(|(id, ..)| b.window(id))) {
            return board::give(to, c.dc, (w, h), Some(c.own(z)));
        }
        let new = b.add(self.layer)?;
        let given = b.window(new).map_or(Ok(()), |to| board::give(to, c.dc, (w, h), None));
        let done = given.and_then(|_| b.filled(new, (w, h))).and_then(|_| b.place(new, Place::at(x, y, opacity)));
        if done.is_err() {
            b.remove(new);
            return done;
        }
        if let Some((id, ..)) = self.sheet.replace(Some((new, x, y))) {
            b.retire(id);
        }
        Ok(())
    }

    fn clear(&self) {
        if let Some((id, ..)) = self.sheet.take() {
            self.board.borrow_mut().remove(id);
        }
    }
}

impl Surface {
    pub fn new(monitor: isize, scale: f32, top: bool) -> Result<Self> {
        let top = if top { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
        Self::create(monitor, scale, WS_EX_NOACTIVATE | top)
    }

    /// Panel o menú, encima de todo. `keyboard` si recibe el teclado.
    pub fn panel(monitor: isize, scale: f32, keyboard: bool) -> Result<Self> {
        let quiet = if keyboard { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
        let mut s = Self::create(monitor, scale, WS_EX_TOPMOST | quiet)?;
        (s.lasting, s.floats) = (true, true);
        Ok(s)
    }

    /// Ventana corriente, con el marco de Windows. `at` es su zona de dibujo en la
    /// pantalla. Se crea oculta. Con `bare` no guarda dibujo propio: es para [`Surface::host`].
    pub fn framed(class: PCWSTR, title: &str, at: Rect, scale: f32, bare: bool) -> Result<Self> {
        let title = wide(title);
        let mut all = win::to_rect(at);
        let hwnd = unsafe {
            let (style, dpi) = (WS_OVERLAPPEDWINDOW, (scale * 96.0).round() as u32);
            AdjustWindowRectExForDpi(&mut all, style, false, WINDOW_EX_STYLE(0), dpi)?;
            let r = win::from_rect(all);
            let (title, me) = (PCWSTR(title.as_ptr()), Some(win::instance()));
            let ex = if bare { WS_EX_NOREDIRECTIONBITMAP } else { WINDOW_EX_STYLE(0) };
            CreateWindowExW(ex, class, title, style, r.x, r.y, r.w, r.h, None, None, me, None)?
        };
        let mut s = Self::around(hwnd, win::monitor_of(hwnd), scale);
        (s.lasting, s.framed, s.rect) = (true, true, at);
        Ok(s)
    }

    /// Desde ahora el dibujo va en una capa de ese tablero, que está en esta misma ventana.
    pub fn host(&mut self, board: Rc<RefCell<Board>>, layer: u8) {
        self.host = Some(Host { board, layer, sheet: Cell::new(None) });
    }

    fn create(monitor: isize, scale: f32, ex: WINDOW_EX_STYLE) -> Result<Self> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | ex,
                CLASS,
                w!("Tessera"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(win::instance()),
                None,
            )?
        };
        Ok(Self::around(hwnd, monitor, scale))
    }

    fn around(hwnd: HWND, monitor: isize, scale: f32) -> Self {
        Self {
            hwnd,
            monitor,
            scale,
            visible: false,
            scene: Scene::default(),
            rect: Rect::default(),
            hover: Color::default(),
            animated: true,
            alpha: 255,
            offset: 0,
            glass: None,
            reach: None,
            floats: false,
            pane: None,
            lasting: false,
            lively: false,
            pointer: None,
            sliding: false,
            lit: None,
            touched: vec![],
            stale: false,
            drawn: vec![],
            given: Rect::default(),
            canvas: None,
            framed: false,
            host: None,
        }
    }

    /// Cambia lo que se enseña y pinta solo lo distinto. Devuelve si hubo trabajo.
    pub fn present(&mut self, r: &Renderer, rect: Rect, scene: Scene, now: f64) -> Result<bool> {
        let (moved, resized) = (rect != self.rect, (rect.w, rect.h) != (self.rect.w, self.rect.h));
        self.rect = rect;
        if scene != self.scene {
            self.scene = scene;
            self.stale = true;
            self.aim(now);
        }
        self.stale |= resized;
        let fresh = self.glaze();
        let drawn = self.draw(r, now)?;
        if (moved || fresh) && !drawn {
            self.place()?;
        }
        Ok(drawn)
    }

    /// Pone vidrio donde lo pide el dibujo. Devuelve si es otro y aún no está en su sitio.
    fn glaze(&mut self) -> bool {
        let Some(glass) = self.glass.as_ref().filter(|_| self.framed || !self.scene.glass.is_empty()) else {
            self.pane = None;
            return false;
        };
        let (scale, front) = (self.scale, self.hwnd);
        let whole = self.framed.then(|| {
            // Las esquinas de abajo, como las redondea Windows. Las de arriba quedan tapadas.
            let square = unsafe { IsZoomed(front) }.as_bool();
            (
                RectF::new(0.0, 0.0, self.rect.w as f32 / scale, self.rect.h as f32 / scale + EAVES),
                if square { 0.0 } else { 8.0 },
            )
        });
        let piece = |(r, radius): &(RectF, f32)| Piece {
            rect: RectF::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale),
            radius: radius * scale,
        };
        let pieces: Vec<Piece> = self.scene.glass.iter().chain(&whole).map(piece).collect();
        let old = self.pane.take().filter(|p| p.is_from(glass));
        let fresh = old.is_none();
        let shaped = match old {
            Some(p) => Ok(p),
            None => Pane::new(glass, front, scale, self.floats).inspect(|p| p.show(self.visible)),
        };
        match shaped.and_then(|mut p| p.shape(&pieces).map(|_| p)) {
            Ok(p) => self.pane = Some(p),
            Err(e) => log::line(&format!("vidrio: {}", e.message())),
        }
        fresh
    }

    /// Orden de un elemento y cuál es entre los que la comparten.
    fn key(&self, i: usize) -> (Command, usize) {
        let c = &self.scene.hits[i].command;
        (c.clone(), self.scene.hits[..i].iter().filter(|h| h.command == *c).count())
    }

    /// Enciende lo que hay bajo el puntero y va apagando lo demás.
    fn aim(&mut self, now: f64) {
        let on = self.pointer.filter(|_| !self.sliding).and_then(|(x, y)| self.over(x, y));
        let lit = on.map(|i| self.key(i));
        if lit == self.lit {
            return;
        }
        self.lit = lit;
        self.stale = true;
        let (quick, slow) = if self.animated { (GLOW_IN, GLOW_OUT) } else { (0.0, 0.0) };
        if let Some(key) = &self.lit
            && !self.touched.iter().any(|t| t.key == *key)
        {
            self.touched.push(Touched { key: key.clone(), hover: Track::new(0.0), press: Track::new(0.0) });
        }
        for t in &mut self.touched {
            if Some(&t.key) == self.lit.as_ref() {
                t.hover.go(1.0, now, quick);
            } else {
                t.hover.go(0.0, now, slow);
                t.press.go(0.0, now, slow);
            }
        }
    }

    /// Sigue al puntero, en píxeles de la ventana. `None` cuando sale.
    pub fn point(&mut self, at: Option<(i32, i32)>, now: f64) {
        self.pointer = at.map(|(x, y)| (x as f32 / self.scale, y as f32 / self.scale));
        self.aim(now);
    }

    /// Desplaza la lista que haya en la superficie.
    pub fn scroll(&mut self, by: f32, moving: bool, now: f64) {
        self.stale |= self.scene.scroll(by);
        self.sliding = moving;
        self.aim(now);
    }

    /// La lista no se va a mover más, aunque nadie haya dicho que ha llegado.
    pub fn settle(&mut self, now: f64) {
        if std::mem::take(&mut self.sliding) {
            self.aim(now);
        }
    }

    /// Se pulsa o se suelta el botón sobre lo que hay bajo el puntero.
    pub fn press(&mut self, down: bool, now: f64) {
        let seconds = match (self.animated, down) {
            (true, true) => GLOW_IN * 0.7,
            (true, false) => GLOW_OUT,
            _ => 0.0,
        };
        for t in self.touched.iter_mut().filter(|t| Some(&t.key) == self.lit.as_ref()) {
            t.press.go(f32::from(u8::from(down)), now, seconds);
            self.stale = true;
        }
    }

    /// Lo que está bajo el puntero, si se puede pulsar.
    pub fn under(&self) -> Option<&Command> {
        self.lit.as_ref().map(|(c, _)| c)
    }

    /// De puntos de la ventana a píxeles de la pantalla.
    pub fn on_screen(&self, r: RectF) -> Rect {
        let px = |v: f32| (v * self.scale).round() as i32;
        Rect::new(self.rect.x + px(r.x), self.rect.y + px(r.y), px(r.w), px(r.h))
    }

    /// Dónde está en la pantalla el botón que da una orden.
    pub fn place_of(&self, c: &Command) -> Option<Rect> {
        self.scene.hits.iter().find(|h| h.command == *c).and_then(|h| Some(self.on_screen(h.seen()?)))
    }

    /// Cuál de los elementos pulsables hay en un punto.
    fn over(&self, x: f32, y: f32) -> Option<usize> {
        let width = self.rect.w as f32 / self.scale;
        self.scene.at(x, y).or_else(|| self.scene.along(x, width, self.reach?))
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&ui::Hit> {
        self.over(x as f32 / self.scale, y as f32 / self.scale).map(|i| &self.scene.hits[i])
    }

    /// Algo sigue moviéndose: hay que dibujar también el próximo cuadro.
    pub fn busy(&self) -> bool {
        self.stale
    }

    /// Dibuja lo que haya cambiado hasta este instante. Devuelve si hubo trabajo.
    pub fn draw(&mut self, r: &Renderer, now: f64) -> Result<bool> {
        if !self.stale {
            self.rest();
            return Ok(false);
        }
        // Si algo falla no se insiste en cada cuadro: se espera al próximo cambio.
        self.stale = false;
        let ops = if self.touched.is_empty() {
            self.scene.ops.clone()
        } else {
            self.scene.lit(self.hover, |i| {
                let key = self.key(i);
                let t = self.touched.iter().find(|t| t.key == key)?;
                Some(Glow { hover: steps(t.hover.at(now)), press: steps(t.press.at(now)) })
            })
        };
        let moving = self.touched.iter().any(|t| t.moves(now));
        self.touched.retain(|t| t.moves(now) || t.hover.goal() > 0.0);

        let whole = Rect::new(0, 0, self.rect.w.clamp(1, 16384), self.rect.h.clamp(1, 16384));
        let all = match &self.host {
            None => whole,
            Some(host) => match ui::extent(&ops).and_then(|z| self.pixels(z, whole)) {
                Some(used) => used,
                // Nada que enseñar: ni hoja ni lienzo.
                None => {
                    host.clear();
                    self.canvas = None;
                    self.drawn = ops;
                    return Ok(std::mem::take(&mut self.given) != Rect::default());
                }
            },
        };
        let kept = self.canvas.as_ref().is_some_and(|c| c.area == all);
        // Lo que hay que pintar y lo que hay que entregar, que incluye lo que solo se movió;
        // ninguna zona es entero. En un lienzo recién hecho solo vale lo que se pinte ahora,
        // así que cada parte se entrega por su cuenta.
        let (zones, give) = if self.given != all {
            (vec![all], vec![None])
        } else {
            // Solo los paneles tienen pintado el lienzo entero, que es lo que se puede mover.
            let shifts = kept && self.lasting && self.host.is_none();
            let (list, mut parts) = if shifts { self.shift(&ops) } else { (None, vec![]) };
            ui::changed(&self.drawn, &ops).into_iter().for_each(|z| ui::add_zone(&mut parts, z));
            let px = |z: RectF| self.pixels(z, all);
            let zones: Vec<Rect> = parts.iter().copied().filter_map(px).collect();
            let give = match list {
                Some(list) => vec![px(parts.into_iter().fold(list, |a, b| a.union(&b)))],
                None => zones.iter().copied().map(Some).collect(),
            };
            (zones, give)
        };
        if !kept && !zones.is_empty() {
            // Primero se suelta el de antes: nunca hay dos a la vez.
            self.canvas = None;
            self.canvas = Some(Canvas::new(all)?);
        }
        if let Some(c) = &mut self.canvas {
            r.draw(&mut c.picture, c.area, &ops, self.scale, &zones);
        }
        let drawn = !give.is_empty();
        self.given = all;
        for zone in give {
            self.deliver(Some(zone)).inspect_err(|_| self.given = Rect::default())?;
        }
        self.drawn = ops;
        self.stale = moving;
        self.rest();
        Ok(drawn)
    }

    /// La próxima vez se entrega entera, por si Windows ha perdido lo que tenía.
    pub fn renew(&mut self) {
        (self.given, self.stale) = (Rect::default(), true);
    }

    /// Suelta el lienzo si no va a hacer falta enseguida.
    fn rest(&mut self) {
        if !self.stale && !self.lasting && !self.lively {
            self.canvas = None;
        }
    }

    /// Si una lista se ha desplazado, mueve lo que ya estaba pintado en vez de volver
    /// a pintarlo. Devuelve su hueco y las franjas que asoman y faltan por pintar.
    fn shift(&mut self, ops: &[Op]) -> (Option<RectF>, Vec<RectF>) {
        let list = |l: &[Op]| l.iter().find_map(|o| if let Op::Scroll(s) = o { *s } else { None });
        let (Some(old), Some(new), Some(canvas)) = (list(&self.drawn), list(ops), &self.canvas) else {
            return (None, vec![]);
        };
        let (clip, by) = (new.clip, (new.by - old.by) * self.scale);
        // Solo píxeles que están enteros dentro del hueco.
        let (x, right) = ((clip.x * self.scale).ceil() as i32, (clip.right() * self.scale).floor() as i32);
        let (y, bottom) = ((clip.y * self.scale).ceil() as i32, (clip.bottom() * self.scale).floor() as i32);
        let (w, h, dy) = (right - x, bottom - y, by.round() as i32);
        if old.clip != clip || dy == 0 || (by - dy as f32).abs() > 0.02 || dy.abs() >= h || w <= 0 {
            return (None, vec![]);
        }
        let (from, to) = (y + dy.max(0), y + (-dy).max(0));
        if unsafe { BitBlt(canvas.dc, x, to, w, h - dy.abs(), Some(canvas.dc), x, from, SRCCOPY) }.is_err() {
            return (None, vec![]);
        }
        for op in &mut self.drawn {
            if let Op::Scroll(Some(s)) = op {
                s.by = new.by;
            }
        }
        // Los bordes pueden caer en medio de un píxel: se repasan con la franja.
        let one = 1.0 / self.scale;
        let row = |y: f32, h: f32| RectF::new(clip.x - one, y - one, clip.w + 2.0 * one, h + 2.0 * one);
        let long = dy.abs() as f32 / self.scale;
        let fresh = if dy > 0 { row(clip.bottom() - long, long) } else { row(clip.y, long) };
        let other = if dy > 0 { clip.y } else { clip.bottom() };
        let whole = |v: f32| (v * self.scale).fract() == 0.0;
        let exact = [clip.x, clip.y, clip.right(), clip.bottom()].into_iter().all(whole);
        let mut parts = vec![fresh];
        if !exact {
            parts.push(row(other, 0.0));
        }
        (Some(clip), parts)
    }

    /// Pasa una zona de puntos a píxeles enteros, sin salirse de `all`.
    fn pixels(&self, z: RectF, all: Rect) -> Option<Rect> {
        let (x, y) = ((z.x * self.scale).floor() as i32, (z.y * self.scale).floor() as i32);
        let (right, bottom) = ((z.right() * self.scale).ceil() as i32, (z.bottom() * self.scale).ceil() as i32);
        Rect::new(x, y, right - x, bottom - y).overlap(&all)
    }

    /// Aplica la opacidad y el sitio actuales sin volver a copiar el dibujo.
    pub fn place(&self) -> Result<()> {
        self.deliver(None)
    }

    /// Entrega a Windows el dibujo, entero o solo una zona, o nada más que su
    /// sitio y su opacidad.
    fn deliver(&self, picture: Option<Option<Rect>>) -> Result<()> {
        if let Some(host) = &self.host {
            let canvas = self.canvas.as_ref().filter(|_| picture.is_some());
            host.deliver(canvas, picture.flatten(), self.alpha)?;
        }
        if self.framed {
            if let (Some(zone), Some(c), None) = (picture, &self.canvas, &self.host) {
                let zone = zone.unwrap_or(c.area);
                let dc = unsafe { GetDC(Some(self.hwnd)) };
                self.expose(dc, zone);
                unsafe { ReleaseDC(Some(self.hwnd), dc) };
            }
            let up = (EAVES * self.scale).round() as i32;
            let at = Rect::new(self.rect.x, self.rect.y - up, self.rect.w, self.rect.h + up);
            return self.pane.as_ref().map_or(Ok(()), |p| p.place(at, 0, 1.0));
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: self.alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let at = POINT { x: self.rect.x, y: self.rect.y + self.offset };
        let mut info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            pptDst: &at,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            ..Default::default()
        };
        let (mut size, zero, mut dirty) = (SIZE::default(), POINT::default(), RECT::default());
        if let (Some(zone), Some(c)) = (picture, &self.canvas) {
            size = SIZE { cx: c.area.w, cy: c.area.h };
            info.hdcSrc = c.dc;
            info.pptSrc = &zero;
            info.psize = &size;
            if let Some(z) = zone {
                dirty = win::to_rect(z);
                info.prcDirty = &dirty;
            }
        }
        let done = unsafe { UpdateLayeredWindowIndirect(self.hwnd, &info) }.ok();
        let _ = (size, dirty);
        if let Some(p) = &self.pane {
            // La barra que asoma sí va dejando ver lo que tiene detrás en cada momento.
            let off = if self.floats { self.offset } else { 0 };
            p.place(Rect { x: at.x, y: at.y, ..self.rect }, off, self.alpha as f32 / 255.0)?;
        }
        done
    }

    /// Repone una zona desde el lienzo. Lo pide `WM_PAINT`. Devuelve si había de dónde.
    pub fn expose(&self, dc: HDC, zone: Rect) -> bool {
        if self.host.is_some() {
            return true;
        }
        let Some(c) = &self.canvas else { return false };
        let (from, at) = (Some(c.dc), (zone.x, zone.y));
        unsafe { BitBlt(dc, at.0, at.1, zone.w, zone.h, from, at.0, at.1, SRCCOPY) }.is_ok()
    }

    /// Con marco: si se ve, para que su vidrio la acompañe.
    pub fn follow(&mut self, seen: bool) {
        if std::mem::replace(&mut self.visible, seen) != seen
            && let Some(p) = &self.pane
        {
            p.show(seen);
        }
        if let Some(p) = &self.pane {
            p.under(self.hwnd);
        }
    }

    /// Se empieza a mover o a estirar con el ratón, o se suelta.
    pub fn drag(&self, on: bool) {
        if let Some(p) = &self.pane {
            p.drag(on);
        }
    }

    /// Suelta el lienzo mientras no se ve.
    pub fn sleep(&mut self) {
        self.canvas = None;
        self.renew();
    }

    pub fn show(&mut self, on: bool) {
        if self.visible != on {
            self.visible = on;
            // Lo que va por encima de las ventanas sale delante de todo, también de una
            // transición en marcha. Lo que va detrás sale donde estaba.
            if on && win::style(self.hwnd).1.contains(WS_EX_TOPMOST) {
                self.stack(HWND_TOPMOST);
            }
            if let Some(p) = &self.pane {
                p.show(on);
            }
            win::set_visible(self.hwnd, on);
        }
    }

    /// La más baja de sus ventanas: la del vidrio, si lo tiene.
    pub fn lowest(&self) -> HWND {
        self.pane.as_ref().map_or(self.hwnd, Pane::window)
    }

    pub fn stack(&self, after: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = unsafe { SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, flags) };
        if let Some(p) = &self.pane {
            p.under(self.hwnd);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_core::paint::Dot;
    use tessera_core::ui::Align;

    /// Una isla de la barra con un poco de todo.
    fn island(r: &Renderer) -> Vec<Op> {
        r.add_image(7, Pixels { side: 24, data: (0..24 * 24 * 4).map(|i| (i % 97) as u8).collect() });
        let c = |r, g, b, a| Color { r, g, b, a };
        let (tint, light) = (c(16, 20, 30, 77), c(235, 238, 245, 255));
        let mut s = Scene::default();
        s.solid(RectF::new(0.0, 0.0, 300.0, 56.0));
        s.glass(RectF::new(8.0, 0.0, 284.0, 48.0), 14.0, tint, light);
        s.rect(RectF::new(20.5, 6.0, 38.0, 36.0), 8.0, light.faded(0.2));
        s.ops.push(Op::Image { rect: RectF::new(27.0, 12.0, 24.0, 24.0), image: 7, alpha: 0.8 });
        s.rect(RectF::new(32.3, 39.5, 14.0, 3.0), 1.5, light);
        let f = Font::new("Segoe UI Variable Text", 13.0, 500);
        s.text(RectF::new(80.0, 14.0, 200.0, 20.0), "sáb 26 dic, 04:19 🙂", &f, light, Align::Right);
        let runs = vec![vec![(60.0, 40.0), (90.0, 6.0), (120.0, 44.0)], vec![(130.0, 20.0), (300.0, 24.5)]];
        s.ops.push(Op::Line { runs, width: 2.0, color: light, clip: RectF::new(70.0, 8.0, 200.0, 36.0) });
        s.ops
    }

    fn dots(p: &mut Picture) -> Vec<Dot> {
        p.pixels().as_chunks().0.to_vec()
    }

    /// Por zonas, en un lienzo que solo cubre un trozo o en otro hilo con su propio `Renderer`.
    #[test]
    fn el_dibujo_es_el_mismo_se_pinte_como_se_pinte() {
        let r = Renderer::new().unwrap();
        let ops = island(&r);
        for scale in [1.0, 1.25, 1.5] {
            let (w, h) = ((300.0 * scale) as i32, (56.0 * scale) as i32);
            let mut whole = r.picture(&ops, (w, h), scale).unwrap();
            let whole = dots(&mut whole);
            assert!(whole.iter().any(|p| p[3] > 200), "se pintó algo");
            // Tampoco si la imagen lo traía mal: al mezclarlo saldría otro color.
            assert!(whole.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])), "más color que opacidad");

            let all = Rect::new(0, 0, w, h);
            let cell = |i: i32| Rect::new(i % 9 * 53, i / 9 * 11, 53, 11);
            let zones: Vec<Rect> = (0..9 * 8).filter_map(|i| cell(i).overlap(&all)).collect();
            let mut parts = Picture::new(w, h).unwrap();
            r.draw(&mut parts, all, &ops, scale, &zones);
            assert!(dots(&mut parts) == whole, "por zonas, a {scale}");

            let area = Rect::new(17, 9, 260, 43);
            let mut alone = Picture::new(area.w, area.h).unwrap();
            r.draw(&mut alone, area, &ops, scale, &[area]);
            for (i, now) in dots(&mut alone).iter().enumerate() {
                let (x, y) = (area.x + i as i32 % area.w, area.y + i as i32 / area.w);
                assert_eq!(*now, whole[(y * w + x) as usize], "un trozo suelto, a {scale}: ({x}, {y})");
            }

            let elsewhere = std::thread::spawn(move || {
                let r = Renderer::new().unwrap();
                r.picture(&island(&r), (w, h), scale).unwrap()
            });
            assert!(dots(&mut elsewhere.join().unwrap()) == whole, "en otro hilo, a {scale}");
        }
    }
}
