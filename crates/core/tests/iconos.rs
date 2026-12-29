//! Los iconos de los programas.

use std::path::Path;

/// Los pequeños van sin comprimir, que es lo que se lee al abrir una ventana: para uno en PNG Windows carga en cada
/// programa todo lo que lee imágenes. El grande sí, porque suelto ocupa un cuarto de mega.
#[test]
fn los_pequenos_van_sin_comprimir() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut seen = 0;
    for own in crates.read_dir().unwrap() {
        for file in own.unwrap().path().join("recursos").read_dir().into_iter().flatten() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "ico") {
                continue;
            }
            let data = std::fs::read(&path).unwrap();
            let count = usize::from(data[4]);
            for entry in data[6..].as_chunks::<16>().0.iter().take(count) {
                // El de 256 se apunta como 0.
                let (side, from) = (entry[0], u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize);
                assert_eq!(data[from..].starts_with(b"\x89PNG"), side == 0, "{} de {}", side, path.display());
            }
            seen += 1;
        }
    }
    assert!(seen >= 6, "{seen}");
}
