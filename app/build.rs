//! Puts the icon and version details into the executable.
//! GPUI adds the application manifest itself.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/savebridge.ico");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.replace('.', ",");
    let header = format!("#define APP_VERSION {numbers},0\n#define APP_VERSION_TEXT \"{version}\"\n");
    let folder = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(folder.join("version.h"), header).unwrap();
    embed_resource::compile("app.rc", embed_resource::ParamsIncludeDirs([folder])).manifest_optional().unwrap();
}
