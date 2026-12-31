//! Puts the icon and version details into the executable.
//! GPUI adds the application manifest itself.
fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/savebridge.ico");
    let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let numbers = format!("APP_VERSION={},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    embed_resource::compile("app.rc", &[numbers]).manifest_optional().unwrap();
}
