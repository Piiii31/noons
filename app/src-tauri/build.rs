fn main() {
    // Windows gives the main thread 1 MB of stack, Mac and Linux 8 MB. The larger commands,
    // such as sending a chat message, need more than 1 MB there in a release build.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
    tauri_build::build()
}
