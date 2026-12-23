//! `clipcraft.exe` starts on a Windows that lacks the Visual C++ runtime.
#![cfg(windows)]

#[test]
fn the_app_does_not_need_the_visual_c_runtime() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_clipcraft")).expect("the built app");
    let exe = String::from_utf8_lossy(&exe);
    // The names of imported DLLs, as Microsoft's libraries write them.
    for dll in ["VCRUNTIME", "MSVCP"] {
        assert!(!exe.contains(dll), "clipcraft.exe names {dll}*.dll; see .cargo/config.toml");
    }
}
