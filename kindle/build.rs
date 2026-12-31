//! Builds FBInk, which knows how the screen of each Kindle is refreshed, into the
//! program. `kindle/package/dependencies.sh` fetches it.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=src/screen.c");
    println!("cargo::rerun-if-changed=src/bluetooth/remotes.c");
    println!("cargo::rerun-if-env-changed=FBINK_SOURCE");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("arm") {
        return;
    }
    let Some(fbink) = env::var_os("FBINK_SOURCE").map(PathBuf::from) else {
        println!("cargo::error=FBINK_SOURCE does not tell where the source of FBInk is");
        return;
    };
    let sources = ["fbink.c", "cutef8/utf8.c", "cutef8/dfa.c"];
    cc::Build::new()
        .files(sources.map(|name| fbink.join(name)))
        .define("_GNU_SOURCE", None)
        .define("FBINK_FOR_KINDLE", None)
        .define("FBINK_MINIMAL", None)
        .define("FBINK_VERSION", "\"bathynomos\"")
        .warnings(false)
        .compile("fbink");
    cc::Build::new()
        .file("src/screen.c")
        .include(&fbink)
        .define("FBINK_FOR_KINDLE", None)
        .compile("screen");
    build_remotes();
}

/// Unlike the program, it is loaded in one of the system, and follows its libraries.
fn build_remotes() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    let built = Command::new("cargo-zigbuild")
        .args(["zig", "cc", "--", "-target", "arm-linux-gnueabi.2.19"])
        .args([
            "-mcpu=cortex_a7",
            "-D_GNU_SOURCE",
            "-Os",
            "-s",
            "-fPIC",
            "-shared",
        ])
        .args([
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fvisibility=hidden",
            "-Wl,-z,lazy",
        ])
        .args(["src/bluetooth/remotes.c", "-ldl", "-lpthread", "-o"])
        .arg(out.join("remotes.so"))
        .status();
    match built {
        Ok(status) if status.success() => {}
        Ok(status) => println!("cargo::error=remotes.c does not build: {status}"),
        Err(error) => println!("cargo::error=cargo-zigbuild does not run: {error}"),
    }
}
