mod common;

use common::*;
use std::fs;
use std::process::Command;

#[test]
fn scan_accepts_positional_path_and_json() {
    let temp = TempDir::new("cli");
    let project = temp.path.join("myproj");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("Cargo.toml"), "[package]\n").unwrap();

    let bin = env!("CARGO_BIN_EXE_faxina");

    let out = Command::new(bin)
        .arg("scan")
        .arg("--json")
        .arg(&temp.path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["projects"][0]["name"], "myproj");
    assert!(json["projects"][0].get("updated_unix").is_some());
    assert_eq!(json["projects"][0]["state"]["kind"], "no_git");

    let out2 = Command::new(bin)
        .arg("scan")
        .arg(&temp.path)
        .output()
        .unwrap();
    assert!(out2.status.success());
    let text = String::from_utf8_lossy(&out2.stdout);
    assert!(text.contains("PROJECT"));
    assert!(text.contains("UPDATED"));
    assert!(text.contains("myproj"));

    // accepts a top-level PATH (e.g. faxina .) without conflicting with subcommands
    let help = Command::new(bin)
        .arg(&temp.path)
        .arg("--help")
        .output()
        .unwrap();
    assert!(
        help.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&help.stderr)
    );
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("Usage:"));
    assert!(help_text.contains("PATH"));
}
