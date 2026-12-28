//! What is copied stays on the computer: no library that could send it is part
//! of the program. Building it is another matter, as that downloads Tesseract.

use std::process::Command;

#[test]
fn the_app_holds_no_network_library() {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "--package", "clipcraft", "--edges", "normal", "--prefix", "none", "--format", "{p}"])
        .args(["--locked", "--offline"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let tree = String::from_utf8(output.stdout).unwrap();
    let packages: Vec<&str> = tree.lines().filter_map(|line| line.split(' ').next()).collect();
    assert!(packages.contains(&"tesseract-rs"), "the list is complete");
    for library in ["reqwest", "hyper", "ureq", "curl", "isahc", "rustls", "native-tls", "tokio", "socket2"] {
        assert!(!packages.contains(&library), "clipcraft contains {library}");
    }
}
