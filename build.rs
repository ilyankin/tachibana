use std::{env, path::Path, process::Command};

fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    if program == "git" {
        command.arg("--no-optional-locks");
    }
    let result = command.args(args).output().ok()?;
    result.status.success().then(|| {
        String::from_utf8_lossy(&result.stdout)
            .trim()
            .replace('\n', " | ")
    })
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Only the evaluation report records the build; an application that depends on the library runs no git here.
    if env::var_os("CARGO_FEATURE_EVAL").is_none() {
        return;
    }
    // Cargo reruns a build script on every build while a watched path is missing, and the published package has no
    // tests, scripts or docs.
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "crates",
        "third_party",
        "tests",
        "examples",
        "scripts",
        "docs",
        "README.md",
        ".github",
    ] {
        if Path::new(path).exists() {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    for path in ["HEAD", "index", "packed-refs"] {
        if let Some(path) = output("git", &["rev-parse", "--git-path", path])
            && Path::new(&path).exists()
        {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    if let Some(reference) = output("git", &["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = output("git", &["rev-parse", "--git-path", &reference])
        && Path::new(&path).exists()
    {
        println!("cargo::rerun-if-changed={path}");
    }
    // These identify the sources and compiler that produced the library, rather than the checkout running eval.
    if let Some(commit) = output("git", &["rev-parse", "HEAD"]) {
        println!("cargo::rustc-env=TACHIBANA_BUILD_COMMIT={commit}");
        if let Some(status) = output(
            "git",
            &["status", "--porcelain", "--untracked-files=normal"],
        ) {
            println!(
                "cargo::rustc-env=TACHIBANA_BUILD_DIRTY={}",
                !status.is_empty()
            );
        }
    }
    if let Ok(rustc) = env::var("RUSTC")
        && let Some(version) = output(&rustc, &["--version", "--verbose"])
    {
        println!("cargo::rustc-env=TACHIBANA_BUILD_RUSTC={version}");
    }
    for variable in ["PROFILE", "TARGET", "OPT_LEVEL", "DEBUG"] {
        if let Ok(value) = env::var(variable) {
            println!("cargo::rustc-env=TACHIBANA_BUILD_{variable}={value}");
        }
    }
}
