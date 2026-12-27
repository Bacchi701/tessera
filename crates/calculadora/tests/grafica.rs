//! La página de gráficas con el programa de verdad: se escriben funciones, se lee lo que valen y se
//! mueven y se acercan con el ratón.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use tessera_core::config::DEFAULT;
use tessera_core::geom::Rect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

/// El trozo del plano que se ve: su centro, lo que hay a cada lado y lo que se estira a lo alto. Y dónde
/// está en la pantalla.
#[derive(Clone, Copy, Debug)]
struct Plane {
    r: Rect,
    view: [f64; 4],
}

const HOME: [f64; 4] = [0.0, 0.0, 10.0, 1.0];

fn view(v: &Value) -> [f64; 4] {
    std::array::from_fn(|i| v["graph"]["view"][i].as_f64().unwrap())
}

fn close_to<const N: usize>(a: [f64; N], b: [f64; N], by: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

impl Plane {
    fn of(c: &Aparte) -> Plane {
        Plane { r: c.place("Graph(Plane)").unwrap(), view: view(&c.view()) }
    }
    /// Lo que vale un punto de la pantalla.
    fn per(&self) -> [f64; 2] {
        let x = 2.0 * self.view[2] / f64::from(self.r.w);
        [x, x * self.view[3]]
    }
    fn center(&self) -> [f64; 2] {
        [f64::from(self.r.x) + f64::from(self.r.w) / 2.0, f64::from(self.r.y) + f64::from(self.r.h) / 2.0]
    }
    /// Dónde se ve un punto del plano.
    fn place(&self, x: f64, y: f64) -> (i32, i32) {
        let (per, center) = (self.per(), self.center());
        let at = [center[0] + (x - self.view[0]) / per[0], center[1] - (y - self.view[1]) / per[1]];
        (at[0].floor() as i32, at[1].floor() as i32)
    }
    /// Qué punto del plano hay en un sitio de la pantalla.
    fn value(&self, at: (i32, i32)) -> [f64; 2] {
        let (per, center) = (self.per(), self.center());
        [self.view[0] + (f64::from(at.0) - center[0]) * per[0], self.view[1] - (f64::from(at.1) - center[1]) * per[1]]
    }
    /// Lo que se ve tras arrastrarlo eso.
    fn dragged(&self, (x, y): (i32, i32)) -> [f64; 4] {
        let ([wide, high], v) = (self.per(), self.view);
        [v[0] - f64::from(x) * wide, v[1] + f64::from(y) * high, v[2], v[3]]
    }
}

/// Espera a que se vea ese trozo.
fn sees(c: &Aparte, what: &str, want: [f64; 4]) -> Value {
    c.when(&format!("{what}: {want:?}"), |v| close_to(view(v), want, 1e-6))
}

/// Espera a que bajo el puntero se lea eso de la primera curva. Lo último que hizo el puntero puede
/// llegar después de la pregunta.
fn reads(c: &Aparte, want: [f64; 2], by: f64) -> Value {
    let at = |v: &Value| [0, 1].map(|i| v["graph"]["under"]["at"][i].as_f64().unwrap_or(f64::NAN));
    c.when(&format!("{want:?}"), |v| v["graph"]["under"]["curve"] == 0 && close_to(at(v), want, by))
}

fn add(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0 + b.0, a.1 + b.1)
}

#[test]
fn se_escribe_se_lee_y_se_mueve() {
    let c = Aparte::calculadora(DEFAULT);
    chord(&[VK_MENU, VK_3]);
    c.when("la página", |v| v["page"] == "graphing");
    write("x^2-4");
    tap(VK_RETURN);
    write("x+1");
    let v = c.when("dos curvas", |v| v["graph"]["drawn"] == 2);
    assert_eq!(v["graph"]["curves"], json!(["x^2 − 4", "x + 1", ""]));
    assert_eq!(view(&v), HOME);

    // Bajo el puntero se lee lo que vale la curva, y cerca de un punto notable, ese.
    let p = Plane::of(&c);
    glide(p.place(1.0, -3.0));
    let v = reads(&c, [1.0, -3.0], 2.0 * p.per()[0]);
    assert!(v["graph"]["under"]["kind"].is_null(), "{v:#}");
    glide(p.place(0.1, -3.9));
    let v = reads(&c, [0.0, -4.0], 1e-6);
    assert_eq!(v["graph"]["under"]["kind"], "Bottom");
    capture("grafica");
    glide(c.button("Graph(Fit)"));
    c.when("encima de un botón, nada", |v| v["graph"]["under"].is_null());

    // Arrastrada va detrás del puntero, y se dibuja sin esperar a que se suelte.
    let (from, by) = (p.place(-6.0, 3.0), (80, -30));
    glide(from);
    press(MOUSEEVENTF_LEFTDOWN);
    glide(add(from, by));
    let there = p.dragged(by);
    sees(&c, "arrastrada", there);
    let line = Plane { view: there, ..p }.place(-5.0, -4.0);
    until("la recta en su nuevo sitio", || looks(line, 0x2466e7));
    press(MOUSEEVENTF_LEFTUP);
    // Soltarla no es un clic en lo que haya debajo: se sigue escribiendo donde se estaba.
    write("2");
    let v = c.when("se sigue escribiendo", |v| v["graph"]["curves"][1] == "x + 12");
    assert!(close_to(view(&v), there, 1e-6), "{v:#}");
    tap(VK_BACK);

    // De un tirón: se queda donde se soltó, aunque Windows avise antes de soltar que de mover.
    for i in 0..12 {
        let by = if i % 2 == 0 { (-90, 35) } else { (70, -50) };
        let now = Plane::of(&c);
        let _ = unsafe { SetCursorPos(from.0, from.1) };
        wait(60);
        press(MOUSEEVENTF_LEFTDOWN);
        wait(40);
        let to = add(from, by);
        let _ = unsafe { SetCursorPos(to.0, to.1) };
        press(MOUSEEVENTF_LEFTUP);
        sees(&c, "de un tirón", now.dragged(by));
        wait(60);
        assert!(close_to(view(&c.view()), now.dragged(by), 1e-6), "se movió después de soltarla");
    }

    // La rueda acerca hacia el puntero; con Mayús, solo a lo ancho.
    c.press("Graph(Home)");
    sees(&c, "como al principio", HOME);
    let at = p.place(6.0, 3.0);
    let was = p.value(at);
    glide(at);
    (0..4).for_each(|_| wheel(-1.0));
    let near = 10.0 / 1.25f64.powi(4);
    c.when("cuatro muescas más cerca", |v| (view(v)[2] - near).abs() < 1e-6);
    assert!(close_to(Plane::of(&c).value(at), was, 1e-6), "se movió lo que hay bajo el puntero");
    capture("cerca");
    key(VK_SHIFT, true);
    wheel(1.0);
    key(VK_SHIFT, false);
    let v = c.when("más ancha", |v| (view(v)[2] - near * 1.25).abs() < 1e-6);
    assert!((view(&v)[3] - 0.8).abs() < 1e-6, "a lo alto se ve lo mismo: {v:#}");
    chord(&[VK_CONTROL, VK_ADD]);
    c.when("con el teclado", |v| (view(v)[2] - near * 1.25 * 0.5f64.sqrt()).abs() < 1e-6);
    // Con el botón derecho, su menú.
    right_click(at.0, at.1);
    c.when("el menú", |v| v["menu"].is_array());
    c.choose("Volver al principio");
    sees(&c, "otra vez como al principio", HOME);

    // Encima de la lista, la rueda la mueve, y se sigue escribiendo en la misma.
    for text in ["x/2", "-x", "sin(x)"] {
        tap(VK_RETURN);
        write(text);
    }
    let v = c.when("cinco funciones", |v| v["graph"]["drawn"] == 5);
    assert_eq!((&v["graph"]["at"], &v["graph"]["first"]), (&4.into(), &2.into()), "{v:#}");
    glide(c.button("Screen"));
    (0..2).for_each(|_| wheel(-1.0));
    c.when("las primeras", |v| v["graph"]["first"] == 0);
    (0..5).for_each(|_| wheel(1.0));
    let v = c.when("las últimas", |v| v["graph"]["first"] == 3);
    assert_eq!((&v["graph"]["at"], view(&v)), (&4.into(), HOME), "{v:#}");
    // Encima de las teclas no hace nada.
    glide(c.button("Key(Digit(5))"));
    wheel(-1.0);
    wait(300);
    let v = c.view();
    assert_eq!((&v["graph"]["first"], view(&v)), (&3.into(), HOME), "{v:#}");
    c.press("Graph(Show(3))");
    c.when("una menos", |v| v["graph"]["drawn"] == 4);
    capture("funciones");

    // Los puntos notables: al elegir uno se señala, y un clic en la gráfica lo quita.
    c.press("Open(true)");
    c.when("la lista", |v| v["open"] == true);
    c.press("Graph(Point(1))");
    c.when("señalado", |v| v["graph"]["shown"].is_array());
    glide((2, 2));
    capture("puntos");
    let (x, y) = p.place(-7.0, 4.0);
    click(x, y);
    let v = c.when("sin señalar", |v| v["graph"]["shown"].is_null());
    assert_eq!((view(&v), &v["graph"]["at"]), (HOME, &4.into()), "{v:#}");
}
