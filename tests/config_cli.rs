//! The machine-local `config.toml` through the binary: where it is read from,
//! what a broken one does to each verb that reads it.

mod support;

use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use assert_cmd::prelude::*;
use support::Vault;

const LISTED: &str = "202609061846-gone";

fn mnemex(v: &Vault) -> Command {
    let mut c = Command::cargo_bin("mnemex").expect("binary");
    c.current_dir(v.root()).env("MNEMEX_VAULT", v.root());
    v.isolate(&mut c);
    c
}

/// Run and return `(code, stdout, stderr)`.
fn run(c: &mut Command) -> (i32, String, String) {
    let out = c.output().expect("run");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn hook(c: &mut Command, payload: &str) -> Output {
    let mut child = c
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(payload.as_bytes())
        .expect("write");
    child.wait_with_output().expect("wait")
}

fn missing_project(v: &Vault) -> std::path::PathBuf {
    v.note("projects", LISTED, "status: active\npath: not-here\n")
}

fn listed() -> String {
    format!("absent = [\"{LISTED}\"]\n")
}

#[test]
fn check_honours_the_default_config() {
    let v = Vault::new();
    missing_project(&v);
    let (code, out, _) = run(mnemex(&v).arg("check"));
    assert!(out.contains("warning[MX403]"), "{out}");
    assert_eq!(code, 0);

    v.config(&listed());
    let (code, out, _) = run(mnemex(&v).arg("check"));
    assert_eq!(out, "clean, 1 note\n");
    assert_eq!(code, 0);
}

#[test]
fn check_honours_the_file_mnemex_config_names() {
    let v = Vault::new();
    missing_project(&v);
    let path = v.raw("elsewhere", "machine.toml", &listed());
    let (code, out, _) = run(mnemex(&v).arg("check").env("MNEMEX_CONFIG", &path));
    assert_eq!(out, "clean, 1 note\n");
    assert_eq!(code, 0);
}

#[test]
fn a_list_finding_names_the_config_entry() {
    let v = Vault::new();
    let path = v.config("absent = [\n  \"dotfiles\",\n]\n");
    let (code, out, _) = run(mnemex(&v).arg("check"));
    assert!(
        out.starts_with(&format!("{}:2:3: warning[MX410]: ", path.display())),
        "{out}"
    );
    assert_eq!(code, 0);
}

#[test]
fn check_path_honours_the_list_and_skips_its_findings() {
    let v = Vault::new();
    let p = missing_project(&v);
    v.config(&format!("absent = [\"{LISTED}\", \"x\"]\n"));
    let (code, out, _) = run(mnemex(&v).arg("check").arg("--path").arg(&p));
    assert_eq!(out, "clean, 1 note\n");
    assert_eq!(code, 0);
}

#[test]
fn a_missing_file_mnemex_config_names_exits_two() {
    let v = Vault::new();
    let path = v.root().join("no-such.toml");
    let (code, out, err) = run(mnemex(&v).arg("check").env("MNEMEX_CONFIG", &path));
    assert_eq!(code, 2);
    assert_eq!(out, "");
    assert!(err.contains(&path.display().to_string()), "{err}");
}

#[test]
fn a_broken_config_fails_check_naming_file_and_line() {
    let v = Vault::new();
    let path = v.config("absent = []\nabsnet = []\n");
    let (code, out, err) = run(mnemex(&v).arg("check"));
    assert_eq!(code, 2);
    assert_eq!(out, "");
    assert!(
        err.starts_with(&format!("error: {}:2:", path.display())),
        "{err}"
    );
}

#[test]
fn a_broken_config_fails_an_authoring_verb_before_it_writes() {
    let v = Vault::new();
    v.config("absent = \"x\"\n");
    let (code, _, err) = run(mnemex(&v).args(["new", "project", "p"]));
    assert_eq!(code, 2, "{err}");
    assert!(
        std::fs::read_dir(v.root().join("projects"))
            .expect("projects")
            .next()
            .is_none()
    );
}

#[test]
fn new_project_path_honours_the_list() {
    let v = Vault::new();
    // The id is minted from the clock, so the listed id is read back from the
    // first run's output and the note is written again under the list.
    let (code, out, _) = run(mnemex(&v).args(["new", "project", "gone", "--path", "not-here"]));
    assert_eq!(code, 0);
    assert!(out.contains("MX403"), "{out}");
    let note = std::fs::read_dir(v.root().join("projects"))
        .expect("projects")
        .next()
        .expect("a note")
        .expect("entry")
        .path();
    let id = note
        .file_stem()
        .expect("stem")
        .to_string_lossy()
        .into_owned();
    std::fs::remove_file(&note).expect("remove");
    v.config(&format!("absent = [\"{id}\"]\n"));
    let (code, out, _) = run(mnemex(&v).args(["new", "project", "gone", "--path", "not-here"]));
    assert_eq!(code, 0);
    assert!(!out.contains("MX403"), "{out}");
}

#[test]
fn the_hook_honours_the_list() {
    let v = Vault::new();
    let p = missing_project(&v);
    let payload = serde_json::json!({ "toolName": "write", "input": { "path": p } }).to_string();
    let out = hook(&mut mnemex(&v), &payload);
    assert!(String::from_utf8_lossy(&out.stdout).contains("MX403"));
    v.config(&listed());
    let out = hook(&mut mnemex(&v), &payload);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}

#[test]
fn a_broken_config_does_not_fail_the_hook_and_is_a_debug_note() {
    let v = Vault::new();
    let p = missing_project(&v);
    let path = v.config("absent = [\n");
    let payload = serde_json::json!({ "toolName": "write", "input": { "path": p } }).to_string();

    let out = hook(&mut mnemex(&v), &payload);
    assert_eq!(out.status.code(), Some(0));
    // Without the list the missing checkout shows, which is not silence.
    assert!(String::from_utf8_lossy(&out.stdout).contains("MX403"));
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");

    let out = hook(mnemex(&v).env("MNEMEX_HOOK_DEBUG", "1"), &payload);
    assert_eq!(out.status.code(), Some(0));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!("mnemex hook: config not used: {}", path.display())),
        "{err}"
    );
}
