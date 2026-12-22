//! Puts the name and version in the Windows file properties of
//! `clipcraft.exe`. The version numbers come from the Cargo package.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    // Windows shows the description as the app's name, for example in Task
    // Manager, so it is the name rather than the package description.
    winresource::WindowsResource::new()
        .set("ProductName", "ClipCraft")
        .set("FileDescription", "ClipCraft")
        .set("OriginalFilename", "clipcraft.exe")
        .compile()
}
