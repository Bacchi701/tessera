//! Icono, versión y manifiesto.
fn main() {
    println!("cargo::rerun-if-changed=recursos/explorador.ico");
    println!("cargo::rerun-if-changed=../app/recursos/tessera.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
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
