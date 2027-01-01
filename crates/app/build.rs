//! Icono, versión y manifiesto de los ejecutables, y cuándo carga Tessera las bibliotecas de Windows.

/// Las que se cargan la primera vez que se usan y no al arrancar. Tessera arranca otro proceso para abrir un
/// programa o enseñar el centro de control, y cargarlas todas cuesta cada vez doce milésimas de procesador. Que
/// salgan de System32 lo dice `win::system_libraries_only`, que tiene que ir antes que nada.
const LATER: [&str; 21] = [
    "advapi32",
    "api-ms-win-core-winrt-l1-1-0",
    "api-ms-win-shcore-scaling-l1-1-1",
    "api-ms-win-shcore-stream-winrt-l1-1-0",
    "combase",
    "coremessaging",
    "dcomp",
    "dwmapi",
    "dwrite",
    "gdi32",
    "iphlpapi",
    "ole32",
    "oleaut32",
    "powrprof",
    "propsys",
    "psapi",
    "sechost",
    "shell32",
    "shlwapi",
    "user32",
    "wtsapi32",
];

fn main() {
    println!("cargo::rerun-if-changed=recursos/tessera.ico");
    println!("cargo::rerun-if-changed=recursos/tessera.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // `tesserac` no: no limita de dónde salen, y las que se cargan tarde se buscan también en su carpeta.
        println!("cargo::rustc-link-arg-bin=tessera=delayimp.lib");
        LATER.iter().for_each(|l| println!("cargo::rustc-link-arg-bin=tessera=/DELAYLOAD:{l}.dll"));
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("recursos/tessera.ico")
        .set_manifest_file("recursos/tessera.manifest")
        .set("ProductName", "Tessera")
        .set("FileDescription", "Tessera");
    if let Err(e) = r.compile() {
        println!("cargo::error=no se pudieron incrustar los recursos: {e}");
    }
}
