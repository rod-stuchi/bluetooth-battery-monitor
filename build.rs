use std::env;
use std::fs;
use std::path::Path;

const BUILD_NUMBER_FILE: &str = ".build-number";

fn main() {
    // This intentionally points at a file that is never created. Cargo therefore
    // reruns this script even when a release build would otherwise be a no-op.
    println!("cargo:rerun-if-changed=.force-release-build-number");

    let path = Path::new(BUILD_NUMBER_FILE);
    let current = fs::read_to_string(path)
        .ok()
        .and_then(|contents| contents.trim().parse::<u64>().ok())
        .unwrap_or(0);

    let build_number = if env::var("PROFILE").as_deref() == Ok("release") {
        let next = current
            .checked_add(1)
            .expect("release build number overflowed u64");
        fs::write(path, format!("{next}\n")).expect("failed to persist release build number");
        next
    } else {
        current
    };

    println!("cargo:rustc-env=BUILD_NUMBER={build_number}");
}
