//! Icono, versión y manifiesto, y cuándo carga las bibliotecas de Windows.

/// Las que se cargan la primera vez que se usan y no al arrancar. Con una ventana abierta, abrir otra carpeta arranca
/// un proceso que solo se lo dice a ella, y así trabaja casi la mitad. También los que buscan iconos, copian o le piden
/// algo a Windows. Que salgan de System32 lo dice `win::system_libraries_only`, que tiene que ir antes que nada.
const LATER: [&str; 19] = [
    "advapi32",
    "api-ms-win-core-winrt-l1-1-0",
    "api-ms-win-shcore-scaling-l1-1-1",
    "api-ms-win-shcore-stream-winrt-l1-1-0",
    "cfgmgr32",
    "combase",
    "coremessaging",
    "dcomp",
    "dwmapi",
    "dwrite",
    "gdi32",
    "imm32",
    "ole32",
    "oleaut32",
    "sechost",
    "shell32",
    "shlwapi",
    "user32",
    "wtsapi32",
];

fn main() {
    println!("cargo::rerun-if-changed=recursos/explorador.ico");
    println!("cargo::rerun-if-changed=../app/recursos/tessera.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo::rustc-link-arg-bin=tessera-explorador=delayimp.lib");
        LATER.iter().for_each(|l| println!("cargo::rustc-link-arg-bin=tessera-explorador=/DELAYLOAD:{l}.dll"));
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("recursos/explorador.ico")
        .set_manifest_file("../app/recursos/tessera.manifest")
        .set("ProductName", "Tessera")
        .set("FileDescription", "Explorador de archivos de Tessera");
    if let Err(e) = r.compile() {
        println!("cargo::error=no se pudieron incrustar los recursos: {e}");
    }
}
