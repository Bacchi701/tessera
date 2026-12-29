//! Lo primero que enseña el Administrador de tareas: la lista enseguida, y ninguna cifra que cuente lo que cuesta
//! abrirlo. Y los nombres de los programas, que recuerda de una vez para otra.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use std::time::Instant;
use tessera_core::config::DEFAULT;

/// Lo que se lee de esta misma prueba.
fn own(v: &Value) -> Option<Value> {
    let me = json!([std::process::id()]);
    v["rows"].as_array()?.iter().find(|r| r["pids"] == me).cloned()
}

#[test]
fn al_abrirse() {
    let t = Tessera::start(DEFAULT);
    // Todos los núcleos están ocupados mientras se abre, y un rato más.
    let mut busy = Some(Busy::new());
    let tm = Aparte::tareas(DEFAULT);
    let (start, mut seen) = (Instant::now(), vec![]);
    while start.elapsed().as_millis() < 3500 {
        if start.elapsed().as_millis() > 400 {
            busy = None;
        }
        let v = tm.view();
        if let Some(row) = own(&v) {
            let read = [&v["count"], &row["cpu"], &row["cells"]].map(|v| v.to_string());
            if seen.last().is_none_or(|(_, last)| *last != read) {
                seen.push((start.elapsed().as_millis(), read));
            }
        }
        wait(20);
    }
    drop(busy);
    seen.iter().for_each(|s| println!("{s:?}"));
    // La primera lista no espera a saber cuánto gasta cada uno, y no lo inventa.
    let (_, [count, cpu, cells]) = &seen[0];
    assert!(count == "1" && cpu == "null" && cells.starts_with("[\"–\",") && cells.ends_with("\"–\"]"), "{seen:?}");
    let known: Vec<f64> = seen.iter().filter_map(|(_, r)| r[1].parse().ok()).collect();
    assert!(known.len() >= 2 && known.iter().all(|v| *v < 30.0), "{known:?}");
    drop(tm);

    // Cómo se llama cada uno se queda apuntado, y la siguiente vez ya no se mira el archivo.
    let kept = t.dir.join("nombres.json");
    let mut names: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    let files = names["files"].as_object_mut().unwrap();
    println!("{} nombres apuntados", files.len());
    let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_lowercase();
    let entry = files.iter_mut().find(|(path, _)| path.to_lowercase().ends_with(&me)).unwrap();
    entry.1["text"] = "Un nombre apuntado".into();
    std::fs::write(&kept, names.to_string()).unwrap();
    let tm = Aparte::tareas(DEFAULT);
    tm.when("con el nombre apuntado", |v| own(v).is_some_and(|r| r["name"] == "Un nombre apuntado"));
}
