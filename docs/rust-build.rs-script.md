# Understanding Rust `build.rs` Scripts

`build.rs` is a standard Rust/Cargo convention known as a **build script**.
Cargo automatically recognizes a file named `build.rs` in the same directory
as `Cargo.toml`; no explicit invocation or Cargo configuration is required.

When running a command such as:

```bash
cargo build
cargo build --release
cargo run
cargo test
```

Cargo follows this general sequence:

```text
compile build.rs
       ↓
run the compiled build script
       ↓
interpret its cargo:... output
       ↓
compile the application
```

## How This Project Uses `build.rs`

For this project, a release build follows this flow:

```text
cargo build --release
       ↓
build.rs reads .build-number
       ↓
increments and writes the number
       ↓
prints cargo:rustc-env=BUILD_NUMBER=N
       ↓
Cargo compiles main.rs with BUILD_NUMBER=N
       ↓
the application version becomes 0.1.0+build.N
```

### Forcing the Build Script to Run

The script prints this Cargo instruction:

```rust
println!("cargo:rerun-if-changed=.force-release-build-number");
```

The specified file intentionally does not exist. This makes Cargo consider the
build-script input dirty on subsequent invocations, so the script runs again
even when the Rust source has not changed.

### Reading the Counter

The script reads the local counter from `.build-number`:

```rust
let current = fs::read_to_string(".build-number")
    .ok()
    .and_then(|contents| contents.trim().parse::<u64>().ok())
    .unwrap_or(0);
```

If the file is missing, unreadable, empty, or does not contain a valid `u64`,
the counter starts at zero.

### Detecting a Release Build

Cargo supplies the active build profile through the `PROFILE` environment
variable. The script checks it with:

```rust
if env::var("PROFILE").as_deref() == Ok("release")
```

For the `release` profile, the script increments and persists the counter:

```rust
fs::write(path, format!("{next}\n"))
```

A debug build uses the current counter without incrementing it.

Commands besides `cargo build` can also use the release profile. For example,
`cargo run --release`, `cargo test --release`, and `cargo check --release` can
cause the counter to increment when the build script runs.

### Passing the Number to Rust

The final line printed by the script is another Cargo instruction:

```rust
println!("cargo:rustc-env=BUILD_NUMBER={build_number}");
```

Cargo interprets this as: define the `BUILD_NUMBER` environment variable while
compiling this package.

The application combines that value with the package version:

```rust
const APP_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "+build.",
    env!("BUILD_NUMBER")
);
```

- `CARGO_PKG_VERSION` is supplied automatically from `Cargo.toml`.
- `BUILD_NUMBER` is supplied by `build.rs`.
- `env!` reads these values during compilation, not when the application runs.

The resulting value is compiled directly into the binary.

## Practical Behavior

A debug build uses the existing number:

```bash
cargo build
```

A release build increments and embeds a new number:

```bash
cargo build --release
```

The generated version can then be inspected with:

```bash
./target/release/bluetooth-battery-monitor --version
```

Example output:

```text
bluetooth-battery-monitor 0.1.0+build.4
```

## Persistence and Source Control

The `.build-number` file is stored in the project root and ignored by Git.
Consequently:

- every checkout or development machine has its own local counter;
- the number is not a globally unique release identifier;
- `cargo clean` does not reset it because that command removes `target/`, not
  files in the project root;
- deleting `.build-number` manually resets the next release number to `1`.

The `build.rs` file itself must be committed. Without it, a clean checkout does
not define `BUILD_NUMBER`, and compilation fails at `env!("BUILD_NUMBER")`.

## General Build-Script Notes

Although this project uses its build script to generate version metadata,
`build.rs` is commonly used to:

- compile native C or C++ dependencies;
- generate Rust source code or bindings;
- locate system libraries;
- emit linker arguments;
- expose build-time metadata through environment variables;
- tell Cargo which files or environment variables should trigger a rebuild.

Build scripts run during the build and should communicate with Cargo by writing
supported `cargo:...` instructions to stdout. Diagnostic messages should be
written to stderr or emitted using Cargo's warning instruction.
