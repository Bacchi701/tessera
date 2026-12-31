//! Lo que ha costado hacer y puede volver a hacer falta, hasta un tope.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::Hash;

struct Kept<V> {
    what: V,
    size: usize,
    /// En qué vuelta se usó por última vez.
    last: Cell<u32>,
}

/// Al pasar del tope tira lo que no se ha usado ni en esta vuelta ni en la anterior. Lo que está en uso
/// se queda aunque no quepa: tirarlo sería volver a hacerlo en cada una.
pub struct Shelf<K, V> {
    all: HashMap<K, Kept<V>>,
    size: usize,
    most: usize,
    /// Cuánto puede llegar a ocupar antes de la próxima limpieza.
    limit: usize,
    turn: u32,
}

impl<K: Eq + Hash, V: Clone> Shelf<K, V> {
    pub fn new(most: usize) -> Self {
        Self { all: HashMap::new(), size: 0, most, limit: most, turn: 0 }
    }

    /// Lo que ocupa todo.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Empieza otra vuelta: un dibujo nuevo.
    pub fn turn(&mut self) {
        self.turn = self.turn.wrapping_add(1);
    }

    pub fn get(&self, k: &K) -> Option<V> {
        let kept = self.all.get(k)?;
        kept.last.set(self.turn);
        Some(kept.what.clone())
    }

    /// Guarda algo que ocupa `size`, y lo devuelve.
    pub fn put(&mut self, k: K, what: V, size: usize) -> V {
        if self.size + size > self.limit {
            let turn = self.turn;
            self.all.retain(|_, kept| turn.wrapping_sub(kept.last.get()) < 2);
            self.size = self.all.values().map(|kept| kept.size).sum();
            // Con mucho en uso, limpiar cada vez que llega algo no serviría de nada.
            self.limit = self.most.max(2 * (self.size + size));
        }
        let kept = Kept { what: what.clone(), size, last: Cell::new(self.turn) };
        self.size += size - self.all.insert(k, kept).map_or(0, |old| old.size);
        what
    }

    pub fn clear(&mut self) {
        self.all.clear();
        (self.size, self.limit) = (0, self.most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Usa unas cuantas en una vuelta, y dice cuántas ha tenido que hacer.
    fn draw(s: &mut Shelf<u32, u32>, keys: impl Iterator<Item = u32>) -> usize {
        s.turn();
        let mut made = 0;
        for k in keys {
            let v = s.get(&k).unwrap_or_else(|| {
                made += 1;
                s.put(k, k * 10, 1)
            });
            assert_eq!(v, k * 10);
        }
        made
    }

    #[test]
    fn se_guarda_lo_ultimo_y_no_pasa_del_tope() {
        let mut s = Shelf::new(20);
        for i in 0..50 {
            assert_eq!(draw(&mut s, i..i + 5), if i == 0 { 5 } else { 1 }, "vuelta {i}");
            assert!(s.size() <= 20 && s.size() == s.all.len(), "{}", s.size());
        }
        s.clear();
        assert_eq!((s.size(), s.get(&50)), (0, None));
    }

    #[test]
    fn lo_que_esta_en_uso_se_queda_aunque_no_quepa() {
        let mut s = Shelf::new(20);
        assert_eq!(draw(&mut s, 0..100), 100);
        for _ in 0..30 {
            assert_eq!(draw(&mut s, 0..100), 0);
        }
        // Cuando deja de hacer falta tanto, se va.
        for i in 0..300 {
            draw(&mut s, 1000 + i..1005 + i);
        }
        assert!(s.size() <= 20, "{}", s.size());
    }
}
