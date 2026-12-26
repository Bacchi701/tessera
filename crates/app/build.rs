//! Icono, versión y manifiesto de los ejecutables.
fn main() {
    println!("cargo::rerun-if-changed=recursos/tessera.ico");
    println!("cargo::rerun-if-changed=recursos/tessera.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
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
