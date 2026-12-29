use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=RUSTFLAGS");
    println!("cargo:rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");

    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_owned());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_owned());
    println!("cargo:rustc-env=BUILD_TARGET={target}");
    println!("cargo:rustc-env=BUILD_PROFILE={profile}");

    if let Some(commit) = first_line("git", &["rev-parse", "--short", "HEAD"]) {
        println!("cargo:rustc-env=GIT_COMMIT={commit}");
    }

    if let Some(rustc) = first_line("rustc", &["--version"]) {
        println!("cargo:rustc-env=RUSTC_VERSION={rustc}");
    }

    let cc_bin = std::env::var("CC").unwrap_or_else(|_| "cc".to_owned());
    let cc_cmd = cc_bin.split_whitespace().find(|tok| *tok != "sccache").unwrap_or("cc");
    let cc_version = first_line(cc_cmd, &["--version"]).unwrap_or_else(|| cc_bin.clone());
    println!("cargo:rustc-env=BUILD_CC={cc_version}");

    let linker_version = detect_linker(&target, cc_cmd);
    println!("cargo:rustc-env=BUILD_LINKER={linker_version}");
}

fn detect_linker(target: &str, cc_bin: &str) -> String {
    // 1. Check -fuse-ld=<name> in RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS
    let rustflags = std::env::var("CARGO_ENCODED_RUSTFLAGS")
        .or_else(|_| std::env::var("RUSTFLAGS"))
        .unwrap_or_default();

    for token in rustflags.split(['\x1f', ' ']) {
        if let Some(ld) = token
            .strip_prefix("-fuse-ld=")
            .or_else(|| token.strip_prefix("-C").and_then(|s| s.strip_prefix("link-arg=-fuse-ld=")))
            .or_else(|| token.strip_prefix("link-arg=-fuse-ld="))
        {
            if let Some(ver) = first_line(ld, &["--version"]) {
                return ver;
            }
            return ld.to_owned();
        }
    }

    // 2. Check CARGO_TARGET_<UPPER_TARGET>_LINKER
    let target_env =
        format!("CARGO_TARGET_{}_LINKER", target.to_ascii_uppercase().replace('-', "_"));
    if let Ok(linker) = std::env::var(&target_env) {
        if let Some(ver) =
            first_line(&linker, &["-Wl,--version"]).or_else(|| first_line(&linker, &["--version"]))
        {
            return ver;
        }
        return linker;
    }

    // 3. Fallback: ask the C compiler driver or `ld` directly
    first_line(cc_bin, &["-Wl,--version"])
        .or_else(|| first_line("ld", &["--version"]))
        .unwrap_or_else(|| "unknown".to_owned())
}

fn first_line(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned)
}
