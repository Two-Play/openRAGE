/// The stack of the main thread on Windows, in bytes: what it has on Linux.
const WINDOWS_STACK: u32 = 8 * 1024 * 1024;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // The logo as the program icon in Explorer.
        winresource::WindowsResource::new()
            .set_icon("../../packaging/openrage.ico")
            .compile()
            .expect("Windows resources must compile");
        // Windows gives the main thread 1 MiB of stack unless the program asks for more, and a debug build
        // needs nearly 2 MiB before it has read its arguments: unoptimized, the function clap derives for the
        // commands keeps every argument it builds in a stack slot of its own (1.5 MiB for `Command`). Only
        // address space is reserved; memory is used as the stack grows.
        if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
            println!("cargo:rustc-link-arg-bins=/STACK:{WINDOWS_STACK}");
        }
    }
}
