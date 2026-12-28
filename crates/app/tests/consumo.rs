//! Mide el programa con la configuración de serie y falla si incumple las metas
//! de consumo. Solo tiene sentido con `--release`.
#![cfg(all(windows, not(debug_assertions)))]

mod comun;

use comun::*;
use std::time::Duration;
use tessera_core::config::DEFAULT;

/// Muy por debajo de los 80 MB que son la meta, para notar pronto si algo engorda.
const RAM_MB: f64 = 8.0;
/// Lo que puede quedar de más, en MB, tras usar los paneles y cerrarlos.
const LEFT_MB: f64 = 2.0;
const CPU_PERCENT: f64 = 0.5;

#[test]
fn cumple_las_metas() {
    // Con el widget de ejemplo encendido, que es más exigente que la base.
    let on = DEFAULT.replace("enabled = false\nanchor", "enabled = true\nlayer = \"top\"\nanchor");
    assert_ne!(on, DEFAULT);
    let t = Tessera::start(&on);
    let (a, b) = (window("a", false), window("b", false));
    until("mosaico", || settled(&t, a) && settled(&t, b));
    std::thread::sleep(Duration::from_secs(3));

    let n = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
    let before = t.ask("query stats");
    let secs = 40.0;
    std::thread::sleep(Duration::from_secs_f64(secs));
    let idle = t.ask("query stats");
    let cpu = (n(&idle, "cpu_ms") - n(&before, "cpu_ms")) / (secs * 10.0);
    let wakeups = (n(&idle, "wakeups") - n(&before, "wakeups")) / secs;
    assert_eq!(idle["frames"], before["frames"], "el animador debe dormir en reposo");

    for _ in 0..10 {
        t.ask("swap main");
        t.ask("focus next");
        std::thread::sleep(Duration::from_millis(400));
    }
    let after = t.ask("query stats");
    let moves = n(&after, "animations") - n(&idle, "animations");
    let private = n(&after, "private_working_set_mb").max(n(&after, "private_mb"));

    // Lo que cargan los paneles se va con ellos.
    let own = |v: &serde_json::Value| n(v, "private_working_set_mb");
    let mut most = 0f64;
    for i in 0..12 {
        let panel = ["toggle launcher", "toggle controls", "toggle notices", "toggle tray"][i % 4];
        t.ask(panel);
        std::thread::sleep(Duration::from_millis(900));
        most = most.max(own(&t.ask("query stats")));
        t.ask(panel);
        std::thread::sleep(Duration::from_millis(600));
    }
    std::thread::sleep(Duration::from_secs(2));
    let rest = own(&t.ask("query stats"));
    println!("Paneles: de {} MB a {most} abiertos y {rest} al cerrarlos", own(&after));

    println!("CPU en reposo: {cpu:.3} % de un núcleo; {wakeups:.2} despertares/s");
    println!("RAM: {private} MB privados, {} MB de conjunto de trabajo", after["working_set_mb"]);
    println!("Transiciones: {moves}");
    let script = "Get-Process tessera | % { '{0} {1:n1} MB privados, {2:n1} MB de trabajo, {3} ms de CPU' -f \
        $_.Id,($_.PrivateMemorySize64/1MB),($_.WorkingSet64/1MB),$_.TotalProcessorTime.TotalMilliseconds }";
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).status();
    println!("{after}");
    if let Some(p) = std::env::var_os("TESSERA_CAPTURA") {
        // Además del archivo, una versión reducida en el registro de la CI.
        let script = r#"Add-Type -A System.Windows.Forms,System.Drawing
            $b=[Windows.Forms.SystemInformation]::VirtualScreen
            $i=New-Object Drawing.Bitmap $b.Width,$b.Height
            [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size)
            $i.Save($env:TESSERA_CAPTURA)
            $m=New-Object IO.MemoryStream; $i.Save($m,[Drawing.Imaging.ImageFormat]::Jpeg)
            'JPG:'+[Convert]::ToBase64String($m.ToArray())"#;
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", script]).status();
        println!("captura: {}", p.display());
    }
    assert!(private < RAM_MB, "{private} MB");
    assert!(rest < own(&after) + LEFT_MB, "{rest} MB tras cerrar los paneles");
    assert!(cpu < CPU_PERCENT, "{cpu} %");
    assert!(moves > 0.0);
    close(a);
    close(b);
}
