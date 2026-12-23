//! `clipcraft.exe` starts on a Windows that lacks the Visual C++ runtime.
#![cfg(windows)]

#[test]
fn the_app_does_not_need_the_visual_c_runtime() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_clipcraft")).expect("the built app");
    // The names of imported DLLs, as Microsoft's libraries write them.
    for dll in ["VCRUNTIME", "MSVCP"] {
        let found = exe.windows(dll.len()).any(|bytes| bytes == dll.as_bytes());
        assert!(!found, "clipcraft.exe names {dll}*.dll; see .cargo/config.toml");
    }
}
