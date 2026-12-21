fn main() {
    // In unoptimized builds clap's generated dispatch for the full command tree
    // exceeds Windows' default 1 MiB main stack, even for "kq diff --help".
    // Reserve the same space as a typical Linux main thread. Pages commit on use.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg-bin=kq=/STACK:8388608"),
            Ok("gnu") => println!("cargo:rustc-link-arg-bin=kq=-Wl,--stack,8388608"),
            _ => {}
        }
    }
}
