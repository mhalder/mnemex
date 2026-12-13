//! The vault's schema version guard: `.mnemex-vault.toml` at the vault root.

mod support;

use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use assert_cmd::prelude::*;
use mnemex::vault::{MANIFEST, SUPPORTED_SCHEMA};
use support::Vault;

const PROJECT: &str = "202609061846-p";
const NOTE: &str = "202609081100-m";

fn mnemex(v: &Vault) -> Command {
    let mut c = Command::cargo_bin("mnemex").expect("binary");
    c.current_dir(v.root()).env("MNEMEX_VAULT", v.root());
    v.isolate(&mut c);
    c
}

/// Run `args`, feeding `stdin`, and return the output.
fn run(v: &Vault, args: &[&str], stdin: &str) -> Output {
    run_bytes(v, args, stdin.as_bytes())
}

/// [`run`], feeding raw bytes.
fn run_bytes(v: &Vault, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = mnemex(v)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write");
    child.wait_with_output().expect("wait")
}

/// A vault with a project owning `work` and one memory, declaring `manifest`.
fn vault(manifest: Option<&str>) -> Vault {
    let v = Vault::new();
    v.dir("work");
    v.note("projects", PROJECT, "status: active\npath: work\n");
    v.note("memories", NOTE, &format!("project: \"[[{PROJECT}]]\"\n"));
    if let Some(text) = manifest {
        std::fs::write(v.root().join(MANIFEST), text).expect("manifest");
    }
    v
}

/// Every verb that reads or writes the vault, with what it reads on stdin.
fn verbs(v: &Vault) -> Vec<(Vec<String>, String)> {
    let note = v.root().join(format!("memories/{NOTE}.md"));
    let stray = v.root().join("stray.md");
    std::fs::write(&stray, "# Stray\n").expect("stray");
    let work = v.root().join("work").display().to_string();
    let payload = serde_json::json!({ "toolName": "write", "input": { "path": note } }).to_string();
    let args: [&[&str]; 13] = [
        &["check"],
        &["new", "memory", "Fresh", "--project", PROJECT],
        &["set", NOTE, "tags", "a"],
        &["rename", NOTE, "Renamed"],
        &["delete", NOTE],
        &[
            "adopt",
            stray.to_str().unwrap(),
            "--kind",
            "memory",
            "--project",
            PROJECT,
        ],
        &["hook"],
        &["brief", "--for", &work],
        &["list"],
        &["show", NOTE],
        &["resolve", NOTE],
        &["project", "--for", &work],
        &["follow-ups", "--project", PROJECT],
    ];
    args.iter()
        .map(|a| {
            let stdin = if a[0] == "hook" {
                payload.clone()
            } else {
                String::new()
            };
            (a.iter().map(ToString::to_string).collect(), stdin)
        })
        .collect()
}

/// Every file under the vault root with its contents.
fn snapshot(v: &Vault) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push((path.clone(), std::fs::read(&path).expect("read")));
            }
        }
    }
    let mut out = vec![];
    walk(v.root(), &mut out);
    out.sort();
    out
}

#[test]
fn a_vault_without_a_manifest_or_declaring_the_supported_schema_works() {
    for manifest in [None, Some(format!("schema = {SUPPORTED_SCHEMA}\n"))] {
        let v = vault(manifest.as_deref());
        let out = run(&v, &["check"], "");
        assert_eq!(out.status.code(), Some(0), "{manifest:?}: {out:?}");
        let out = run(&v, &["new", "memory", "Fresh", "--project", PROJECT], "");
        assert_eq!(out.status.code(), Some(0), "{manifest:?}: {out:?}");
    }
}

#[test]
fn a_newer_vault_schema_is_refused_by_every_verb_that_touches_the_vault() {
    let newer = SUPPORTED_SCHEMA + 1;
    let v = vault(Some(&format!("schema = {newer}\n")));
    let want = format!(
        "vault uses schema v{newer}; this mnemex supports up to v{SUPPORTED_SCHEMA} — upgrade mnemex"
    );
    for (args, stdin) in verbs(&v) {
        let before = snapshot(&v);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run(&v, &args, &stdin);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains(&want), "{args:?}: {stderr}");
        assert_eq!(out.stdout, b"", "{args:?}");
        assert!(snapshot(&v) == before, "{args:?} changed the vault");
    }
}

#[test]
fn a_manifest_that_does_not_declare_a_usable_schema_is_refused() {
    let cases = [
        ("schema = ", ":1:10: "),
        ("other = 1\n", "missing field `schema`"),
        ("schema = \"1\"\n", "invalid type"),
        ("schema = 1.5\n", "invalid type"),
        ("schema = -1\n", "`schema` is -1"),
        ("schema = 0\n", "`schema` is 0"),
    ];
    for (text, reason) in cases {
        let v = vault(Some(text));
        for args in [
            &["check"][..],
            &["list"],
            &["new", "memory", "X", "--project", PROJECT],
        ] {
            let out = run(&v, args, "");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{text:?} {args:?}: {stderr}");
            let path = v.root().join(MANIFEST).display().to_string();
            assert!(stderr.contains(&path), "{text:?}: {stderr}");
            assert!(stderr.contains(reason), "{text:?}: {stderr}");
            assert!(
                stderr.contains("a vault manifest declares `schema = <n>`"),
                "{text:?}: {stderr}"
            );
        }
    }
}

#[test]
fn the_declared_schema_is_read_from_the_manifest() {
    let v = Vault::new();
    assert_eq!(mnemex::vault::schema(v.root()).expect("absent"), 1);
    std::fs::write(v.root().join(MANIFEST), "schema = 7\nnote = \"later\"\n").expect("write");
    assert_eq!(mnemex::vault::schema(v.root()).expect("declared"), 7);
    assert!(matches!(
        mnemex::vault::ensure_supported(v.root()),
        Err(mnemex::error::Error::UnsupportedSchema {
            found: 7,
            supported: SUPPORTED_SCHEMA
        })
    ));
}

#[test]
fn a_manifest_that_cannot_be_read_is_an_io_failure() {
    let v = Vault::new();
    std::fs::create_dir(v.root().join(MANIFEST)).expect("mkdir");
    assert!(matches!(
        mnemex::vault::schema(v.root()),
        Err(mnemex::error::Error::Io { .. })
    ));
    let out = run(&v, &["check"], "");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}

/// The upgrade message for a vault declaring `found`.
fn upgrade(found: u64) -> String {
    format!(
        "vault uses schema v{found}; this mnemex supports up to v{SUPPORTED_SCHEMA} — upgrade mnemex"
    )
}

#[cfg(unix)]
#[test]
fn a_dangling_manifest_symlink_is_an_io_failure_not_schema_one() {
    let v = vault(None);
    let manifest = v.root().join(MANIFEST);
    std::os::unix::fs::symlink(v.root().join("gone.toml"), &manifest).expect("symlink");
    assert!(matches!(
        mnemex::vault::schema(v.root()),
        Err(mnemex::error::Error::Io { .. })
    ));
    let out = run(&v, &["check"], "");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(&manifest.display().to_string()), "{stderr}");
}

#[test]
fn a_schema_beyond_u32_is_still_a_newer_schema() {
    let v = vault(Some("schema = 4294967296\n"));
    let out = run(&v, &["check"], "");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(&upgrade(4_294_967_296)), "{stderr}");
}

#[test]
fn the_hook_refuses_a_newer_vault_even_when_stdin_is_not_utf8() {
    let v = vault(Some(&format!("schema = {}\n", SUPPORTED_SCHEMA + 1)));
    let out = run_bytes(&v, &["hook"], &[0xff, 0xfe]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains(&upgrade(u64::from(SUPPORTED_SCHEMA) + 1)),
        "{stderr}"
    );

    // On a supported vault, stdin that is not UTF-8 is still silence.
    let v = vault(None);
    let out = run_bytes(&v, &["hook"], &[0xff, 0xfe]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"");
}

#[test]
fn a_manifest_whose_path_cannot_be_examined_is_an_io_failure() {
    // A root that is a file makes the manifest's path name nothing that can
    // exist, which is not the same as a manifest that is absent.
    let v = Vault::new();
    let file = v.root().join("not-a-dir");
    std::fs::write(&file, "").expect("write");
    assert!(matches!(
        mnemex::vault::schema(&file),
        Err(mnemex::error::Error::Io { .. })
    ));
}
