//! El orden de los programas de la barra, y el que se coge con el ratón para cambiarlo de sitio.

use crate::ui::RectF;

/// Lo que hay que mover el ratón para que deje de ser un clic, en puntos.
const STEP: f32 = 5.0;

/// Une la lista nueva con lo que ya no está en ella, que sigue al lado de quien tenía delante. Si no le queda
/// nadie delante, va antes del primero que conozca, y si no conoce a nadie, detrás de todos.
pub fn merge<T: Clone>(old: &[T], mut new: Vec<T>, same: impl Fn(&T, &T) -> bool) -> Vec<T> {
    for (i, gone) in old.iter().enumerate() {
        if new.iter().any(|n| same(n, gone)) {
            continue;
        }
        let find = |p: &T| new.iter().position(|n| same(n, p));
        let before = old[..i].iter().rev().find_map(find).map(|b| b + 1);
        let at = before.or_else(|| old[i + 1..].iter().find_map(find)).unwrap_or(new.len());
        new.insert(at, gone.clone());
    }
    new
}

/// Los anclados, en el orden en que se ven en la barra. Uno que no se vea sigue junto a quien tenía.
pub fn pinned(pins: &[String], shown: &[String]) -> Vec<String> {
    let same = |a: &String, b: &String| a.to_lowercase() == b.to_lowercase();
    let seen = shown.iter().filter_map(|s| pins.iter().find(|p| same(p, s)).cloned());
    merge(pins, seen.collect(), same)
}

/// Qué puesto le queda al que tenía el `n` cuando uno pasa del `from` al `to`.
pub fn after_move(n: usize, from: usize, to: usize) -> usize {
    match n {
        _ if n == from => to,
        _ if from < n && n <= to => n - 1,
        _ if to <= n && n < from => n + 1,
        _ => n,
    }
}

/// Un programa cogido con el ratón. Las distancias, en puntos de la barra.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    from: f32,
    /// Por dónde de su casilla se cogió, de 0 a 1.
    grip: f32,
    moved: bool,
}

impl Hold {
    pub fn new(x: f32, cell: RectF) -> Self {
        Self { from: x, grip: ((x - cell.x) / cell.w.max(1.0)).clamp(0.0, 1.0), moved: false }
    }

    /// El ratón está ahí. Devuelve si ya se lo lleva, y no es solo un clic.
    pub fn drag(&mut self, x: f32) -> bool {
        self.moved |= (x - self.from).abs() >= STEP;
        self.moved
    }

    pub fn moved(&self) -> bool {
        self.moved
    }

    /// Por qué casilla va con el ratón en `x`, si se ve en `cell` cuando va por la casilla `slot`. Son `many`.
    pub fn place(&self, x: f32, cell: RectF, slot: f32, many: usize) -> f32 {
        let first = cell.x - slot * cell.w;
        let at = (x - first) / cell.w.max(1.0) - self.grip;
        at.min(many.saturating_sub(1) as f32).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &str) -> Vec<String> {
        all.split_whitespace().map(String::from).collect()
    }
    fn seated(old: &str, new: &str) -> String {
        merge(&names(old), names(new), |a, b| a == b).join(" ")
    }

    #[test]
    fn lo_que_falta_en_la_lista_nueva_sigue_junto_a_quien_tenia() {
        assert_eq!(seated("a x b y", "a b"), "a x b y");
        assert_eq!(seated("a x y b", "a b"), "a x y b");
        assert_eq!(seated("x a b", "a b"), "x a b");
        assert_eq!(seated("x y a b", "a b"), "x y a b");
        // Uno que llega de nuevas va donde diga la lista nueva.
        assert_eq!(seated("a x b", "a b c"), "a x b c");
        // Si no conoce a nadie, detrás de todos.
        assert_eq!(seated("x y", "a b"), "a b x y");
        assert_eq!(seated("", "a b"), "a b");
    }

    #[test]
    fn los_anclados_quedan_en_el_orden_en_que_se_ven() {
        let order = |pins: &str, shown: &str| pinned(&names(pins), &names(shown)).join(" ");
        assert_eq!(order("a b c", "c a b"), "c a b");
        assert_eq!(order("a b", "b x a"), "b a", "los que solo están abiertos no se anclan");
        // Uno que no se ve, porque ya no está en el equipo, no se pierde.
        assert_eq!(order("a z b", "b a"), "b a z");
        assert_eq!(order("z a b", "b a"), "b z a");
        // La barra los tiene en minúsculas y se guardan como estaban.
        assert_eq!(order("Uno ÑU", "ñu uno"), "ÑU Uno");
    }

    #[test]
    fn lo_que_se_ve_no_cambia_al_volver_a_mirar() {
        let pins = names("a b c");
        for shown in ["x a b y c", "a x y b c z", "c x a b", "x y c b a"] {
            let pins = pinned(&pins, &names(shown));
            assert_eq!(seated(shown, &pins.join(" ")), shown);
        }
    }

    #[test]
    fn al_mover_uno_los_de_en_medio_se_corren_un_puesto() {
        for (from, to) in [(0, 3), (3, 0), (1, 2), (2, 2), (4, 1)] {
            let mut all: Vec<usize> = (0..5).collect();
            let one = all.remove(from);
            all.insert(to, one);
            for n in 0..5 {
                assert_eq!(all[after_move(n, from, to)], n, "{from} a {to}");
            }
        }
    }

    #[test]
    fn coger_uno_no_es_moverlo() {
        let cell = RectF::new(100.0, 0.0, 40.0, 40.0);
        let mut h = Hold::new(110.0, cell);
        assert!(!h.drag(114.0) && !h.drag(106.0), "un clic con el pulso regular");
        assert!(h.drag(116.0));
        assert!(h.drag(110.0), "volver al principio sigue siendo llevarlo");
    }

    #[test]
    fn el_que_se_lleva_no_se_despega_del_raton() {
        // Es el tercero de cuatro, y la primera casilla empieza en el 20.
        let cell = RectF::new(100.0, 0.0, 40.0, 40.0);
        let h = Hold::new(110.0, cell);
        assert_eq!(h.place(110.0, cell, 2.0, 4), 2.0);
        assert_eq!(h.place(90.0, cell, 2.0, 4), 1.5);
        // Da igual dónde se viera la última vez: cuenta dónde está el ratón.
        assert_eq!(h.place(90.0, RectF::new(60.0, 0.0, 40.0, 40.0), 1.0, 4), 1.5);
        // La barra se ha corrido media casilla porque se ha abierto otro programa.
        assert_eq!(h.place(90.0, RectF::new(80.0, 0.0, 40.0, 40.0), 2.0, 5), 2.0);
        // No se sale de la lista.
        assert_eq!((h.place(-500.0, cell, 2.0, 4), h.place(900.0, cell, 2.0, 4)), (0.0, 3.0));
        // Cogido desde la orilla de la pantalla, fuera de su casilla.
        assert_eq!(Hold::new(90.0, cell).place(100.0, cell, 2.0, 4), 2.0);
    }
}
