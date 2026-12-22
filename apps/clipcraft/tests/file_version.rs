//! The built `clipcraft.exe` carries the Cargo version in its file properties.
#![cfg(windows)]

/// The value stored after `key` in the version resource, which holds
/// null-terminated UTF-16 strings padded with more nulls.
fn version_string(exe: &[u8], key: &str) -> Option<String> {
    let key: Vec<u8> = key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let start = exe.windows(key.len()).position(|bytes| bytes == key)? + key.len();
    let units = exe[start..].as_chunks().0.iter().map(|&pair| u16::from_le_bytes(pair));
    let value: Vec<u16> = units.skip_while(|&unit| unit == 0).take_while(|&unit| unit != 0).collect();
    String::from_utf16(&value).ok()
}

#[test]
fn file_properties_carry_the_cargo_version() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_clipcraft")).expect("the built app");
    for key in ["FileVersion", "ProductVersion"] {
        assert_eq!(version_string(&exe, key).as_deref(), Some(env!("CARGO_PKG_VERSION")), "{key}");
    }
}
