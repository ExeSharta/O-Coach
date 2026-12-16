//! A guard against regressions of the project's hard rules. It reads the
//! workspace's own source (test modules excluded) and fails if:
//! - anything outside the allowed files can write, rename or delete files;
//! - anything starts a process other than the .osz hand-off and the lazer
//!   reader helper;
//! - any process-memory, hooking or input-injection API shows up at all.

use std::path::{Path, PathBuf};

const WRITE_APIS: &[&str] = &[
    "fs::write",
    "File::create",
    "OpenOptions",
    "remove_file",
    "fs::rename",
    "create_dir_all",
    "fs::copy",
    "remove_dir",
    "set_permissions",
];

/// Files allowed to write, and what they write to.
const WRITE_ALLOWED: &[&str] = &[
    "crates/ocoach-readers/src/safe_fs.rs", // read-only opens; snapshot copies into O!Coach's cache only
    "crates/ocoach-store/src/lib.rs",       // O!Coach's own database and its backup
    "crates/ocoach-core/src/lib.rs",        // O!Coach's data and cache folders
    "crates/ocoach-core/src/covers.rs",     // thumbnails in the cache
    "crates/ocoach-core/src/import.rs",     // .osz copies in the cache for the client's importer
];

const PROCESS_ALLOWED: &[&str] = &["crates/ocoach-core/src/import.rs", "crates/ocoach-readers/src/lazer.rs"];

const FORBIDDEN: &[&str] = &[
    "ReadProcessMemory",
    "WriteProcessMemory",
    "OpenProcess",
    "VirtualAllocEx",
    "CreateRemoteThread",
    "SetWindowsHookEx",
    "SendInput",
    "keybd_event",
    "mouse_event",
    "process_vm_readv",
    "ptrace",
    "/proc/self/mem",
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if name != "target" && name != "tests" && name != "node_modules" && !name.starts_with('.') {
                sources(&p, out);
            }
        } else if name.ends_with(".rs") || name.ends_with(".cs") {
            out.push(p);
        }
    }
}

/// The file without its `#[cfg(test)]` modules (kept at the end of each file)
/// and without the fixture builders.
fn production_code(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("#[cfg(test)]") || t.starts_with("#[cfg(any(test, feature = \"fixtures\"))]") {
            break;
        }
        if t.starts_with("//") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn hard_rules_hold_in_the_source() {
    let root = workspace();
    let mut files = Vec::new();
    for d in ["crates", "app/src-tauri/src", "tools/lazer-export"] {
        let p = root.join(d);
        if p.is_dir() {
            sources(&p, &mut files);
        }
    }
    assert!(files.len() > 20, "found only {} source files", files.len());
    let mut problems = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel.contains("/obj/") || rel.contains("/bin/") || rel.contains("/publish/") {
            continue;
        }
        let code = production_code(&std::fs::read_to_string(f).unwrap());
        if rel.ends_with(".rs") {
            for api in WRITE_APIS {
                if code.contains(api) && !WRITE_ALLOWED.contains(&rel.as_str()) {
                    problems.push(format!("{rel}: uses {api}"));
                }
            }
            if (code.contains("Command::new") || code.contains("process::Command")) && !PROCESS_ALLOWED.contains(&rel.as_str()) {
                problems.push(format!("{rel}: starts a process"));
            }
        }
        for api in FORBIDDEN {
            if code.contains(api) {
                problems.push(format!("{rel}: mentions {api}"));
            }
        }
    }
    assert!(problems.is_empty(), "hard-rule violations:\n{}", problems.join("\n"));
}

#[test]
fn lazer_helper_writes_nothing() {
    // The C# helper only prints JSON. It refuses any realm that is not a
    // snapshot copy, and only its test-fixture builder writes files.
    let p = workspace().join("tools/lazer-export/Program.cs");
    let code = std::fs::read_to_string(p).unwrap();
    let main_part = code.split("static class Fixture").next().unwrap();
    for api in ["File.Write", "File.Delete", "File.Move", "File.Copy", "Directory.Delete", "File.Create"] {
        assert!(!main_part.contains(api), "lazer-export uses {api} outside the fixture builder");
    }
    assert!(main_part.contains("\"lazer-snapshot\""), "lazer-export must refuse realms outside a snapshot folder");
}
