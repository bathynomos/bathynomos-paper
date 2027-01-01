//! Builds the decoders of FFmpeg that Symphonia does not have into the program.
//! `kindle/package/dependencies.sh` fetches it. Without it, a computer that only develops
//! Paper does not play what needs them.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Nothing else of FFmpeg is built: neither its files, nor its network, nor its programs.
const PARTS: [&str; 15] = [
    "--disable-everything",
    "--disable-autodetect",
    "--disable-programs",
    "--disable-doc",
    "--disable-debug",
    "--disable-network",
    "--disable-avdevice",
    "--disable-avfilter",
    "--disable-avformat",
    "--disable-swscale",
    "--disable-x86asm",
    "--enable-swresample",
    "--enable-decoder=aac,ac3,eac3,opus",
    "--enable-pic",
    // It knows neither the compiler nor its level.
    "--optflags=-O3",
];

/// In the order that the linker needs.
const LIBRARIES: [&str; 3] = ["avcodec", "swresample", "avutil"];

fn main() {
    println!("cargo::rustc-check-cfg=cfg(ffmpeg)");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/ffmpeg.c");
    println!("cargo::rerun-if-env-changed=FFMPEG_SOURCE");
    // The processor of every e-reader.
    let is_device = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm");
    match env::var_os("FFMPEG_SOURCE").map(PathBuf::from) {
        Some(source) => {
            // Another revision is another file there.
            println!(
                "cargo::rerun-if-changed={}",
                source.join(".git/HEAD").display()
            );
            if let Err(why) = build(&source, is_device) {
                println!("cargo::error=FFmpeg does not build: {why}");
            }
        }
        None if is_device => {
            println!("cargo::error=FFMPEG_SOURCE does not tell where the source of FFmpeg is");
        }
        None => {}
    }
}

fn build(source: &Path, is_device: bool) -> Result<(), String> {
    let missing = |name| format!("{name} is not set");
    let out = env::var_os("OUT_DIR").map(PathBuf::from);
    let out = out.ok_or_else(|| missing("OUT_DIR"))?.join("ffmpeg");
    std::fs::create_dir_all(&out).map_err(|error| error.to_string())?;

    let mut configure = Command::new(source.join("configure"));
    configure.current_dir(&out).args(PARTS);
    if is_device {
        let compiler = cc::Build::new().get_compiler();
        let archiver = cc::Build::new().get_archiver();
        let option = |name: &str, value: &Path| {
            let mut option = OsString::from(name);
            option.push(value);
            option
        };
        configure
            .args(["--enable-cross-compile", "--target-os=linux"])
            .args(["--arch=arm", "--cpu=cortex-a9"])
            .arg(option("--cc=", compiler.path()))
            .arg(option("--ar=", Path::new(archiver.get_program())))
            // The archiver does it.
            .arg("--ranlib=true");
    }
    run(&mut configure)?;
    let jobs = env::var("NUM_JOBS").map_err(|_| missing("NUM_JOBS"))?;
    run(Command::new("make").current_dir(&out).args(["-j", &jobs]))?;

    cc::Build::new()
        .file("src/ffmpeg.c")
        .include(source)
        .include(&out)
        .compile("bathynomos_sound_ffmpeg");
    for library in LIBRARIES {
        let directory = out.join(format!("lib{library}"));
        println!("cargo::rustc-link-search=native={}", directory.display());
        println!("cargo::rustc-link-lib=static={library}");
    }
    println!("cargo::rustc-link-lib=m");
    println!("cargo::rustc-cfg=ffmpeg");
    Ok(())
}

fn run(command: &mut Command) -> Result<(), String> {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{command:?}: {status}")),
        Err(error) => Err(format!("{command:?}: {error}")),
    }
}
