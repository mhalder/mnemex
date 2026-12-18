//! Read-only memories: every authoring verb refuses to write, move or remove
//! one, before writing anything.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use assert_cmd::prelude::*;
use mnemex::authoring::{self, Ctx, NewArgs};
use mnemex::kind::Kind;
use support::Vault;

const STAMP: &str = "202609081102";
const PROJECT: &str = "202609061846-p";
const LOCKED: &str = "202609081100-locked";

fn ctx(v: &Vault) -> Ctx<'_> {
    Ctx {
        root: v.root(),
        home: None,
        config: None,
        stamp: STAMP,
    }
}

/// Every file under `dir`, with its bytes, so a refusal can be shown to have
/// left the vault byte-identical.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).expect("read_dir") {
        let path = entry.expect("entry").path();
        let meta = std::fs::symlink_metadata(&path).expect("meta");
        if meta.is_dir() {
            out.extend(files(&path));
        } else if meta.file_type().is_symlink() {
            out.insert(
                path.clone(),
                std::fs::read_link(&path)
                    .expect("link")
                    .into_os_string()
                    .into_encoded_bytes(),
            );
        } else {
            out.insert(path.clone(), std::fs::read(&path).expect("read"));
        }
    }
    out
}

fn refusal(id: &str) -> String {
    format!(
        "`{id}` is a read-only memory: no `mnemex` verb writes, moves or deletes it, and only a human can clear `read-only`, in an editor"
    )
}

/// A vault with a project, a protected memory linking `[[target]]` in its
/// body, and an open plan.
fn vault() -> Vault {
    let v = Vault::new();
    v.note("projects", PROJECT, "status: active\n");
    v.write(
        "memories",
        LOCKED,
        &format!(
            "---\nproject: \"[[{PROJECT}]]\"\nread-only: true\n---\n\n# Locked\n\nSee [[202609070816-plan]].\n"
        ),
    );
    v.note(
        "plans",
        "202609070816-plan",
        &format!("project: \"[[{PROJECT}]]\"\nstatus: open\n"),
    );
    v.note(
        "plans",
        "202609070817-other",
        &format!("project: \"[[{PROJECT}]]\"\nstatus: open\n"),
    );
    v
}

fn set(
    v: &Vault,
    note: &str,
    field: &str,
    values: &[&str],
    clear: bool,
) -> mnemex::error::Result<authoring::Outcome> {
    let values: Vec<String> = values.iter().map(ToString::to_string).collect();
    authoring::set(ctx(v), note, field, &values, clear)
}

#[test]
fn set_refuses_every_field_of_a_protected_memory_and_writes_nothing() {
    let v = vault();
    let before = files(v.root());
    for (field, values, clear) in [
        ("read-only", &["false"][..], false),
        ("read-only", &["true"][..], false),
        ("read-only", &[][..], true),
        ("tags", &["a"][..], false),
        ("tags", &[][..], true),
        ("refs", &["https://github.com/o/n/issues/1"][..], false),
        ("project", &[PROJECT][..], false),
        ("nope", &["x"][..], false),
    ] {
        let e = set(&v, LOCKED, field, values, clear).expect_err(field);
        assert_eq!(e.to_string(), refusal(LOCKED), "{field}");
        assert_eq!(files(v.root()), before, "{field} wrote something");
    }
}

#[test]
fn rename_and_delete_refuse_a_protected_memory_and_write_nothing() {
    let v = vault();
    let before = files(v.root());
    let e = authoring::rename(ctx(&v), LOCKED, "Unlocked").expect_err("rename");
    assert_eq!(e.to_string(), refusal(LOCKED));
    let e = authoring::rename(ctx(&v), LOCKED, "Locked").expect_err("retitle in place");
    assert_eq!(e.to_string(), refusal(LOCKED));
    let e = authoring::rename_preview(ctx(&v), LOCKED, "Unlocked").expect_err("preview");
    assert_eq!(e.to_string(), refusal(LOCKED));
    let e = authoring::delete(ctx(&v), LOCKED).expect_err("delete");
    assert_eq!(e.to_string(), refusal(LOCKED));
    assert_eq!(files(v.root()), before);
}

#[test]
fn a_rename_that_would_rewrite_a_protected_body_link_is_refused() {
    let v = vault();
    let before = files(v.root());
    let want = format!(
        "renaming `202609070816-plan` would rewrite its link in `{LOCKED}`, a read-only memory: no `mnemex` verb writes it, and only a human can clear `read-only`, in an editor"
    );
    let e = authoring::rename(ctx(&v), "202609070816-plan", "Moved").expect_err("rename");
    assert_eq!(e.to_string(), want);
    let e = authoring::rename_preview(ctx(&v), "202609070816-plan", "Moved").expect_err("preview");
    assert_eq!(e.to_string(), want);
    assert_eq!(files(v.root()), before);
}

#[test]
fn a_project_rename_that_would_rewrite_a_protected_project_field_is_refused() {
    let v = vault();
    let before = files(v.root());
    let e = authoring::rename(ctx(&v), PROJECT, "Renamed").expect_err("rename");
    assert_eq!(
        e.to_string(),
        format!(
            "renaming `{PROJECT}` would rewrite its link in `{LOCKED}`, a read-only memory: no `mnemex` verb writes it, and only a human can clear `read-only`, in an editor"
        )
    );
    assert_eq!(files(v.root()), before, "no spoke may be rewritten either");
}

#[test]
fn a_rename_the_protected_memory_does_not_link_goes_ahead() {
    let v = vault();
    authoring::rename(ctx(&v), "202609070817-other", "Elsewhere").expect("rename");
    // The project link is rewritten only for a project rename, so a retitle in
    // place of the project is fine too.
    authoring::rename(ctx(&v), PROJECT, "p").expect("same id");
}

#[test]
fn an_unprotected_memory_can_be_protected_and_then_nothing_more() {
    let v = vault();
    let m = v.note(
        "memories",
        "202609081101-open",
        &format!("project: \"[[{PROJECT}]]\"\nread-only: false\n"),
    );
    set(&v, "202609081101-open", "tags", &["a"], false).expect("an open memory is writable");
    set(&v, "202609081101-open", "read-only", &["true"], false).expect("protect it");
    let src = std::fs::read_to_string(&m).expect("read");
    assert!(src.contains("\nread-only: true\n"), "{src}");
    let before = files(v.root());
    let e = set(&v, "202609081101-open", "read-only", &["false"], false).expect_err("unprotect");
    assert_eq!(e.to_string(), refusal("202609081101-open"));
    assert_eq!(files(v.root()), before);
}

#[test]
fn only_a_plain_true_on_disk_protects() {
    let v = vault();
    for (i, written) in ["\"true\"", "True", "yes"].iter().enumerate() {
        let id = format!("20260908110{}-m", i + 2);
        v.note(
            "memories",
            &id,
            &format!("project: \"[[{PROJECT}]]\"\nread-only: {written}\n"),
        );
        let protected = set(&v, &id, "tags", &["a"], false).is_err();
        // A quoted `"true"` is the text `true` on disk: fail closed.
        assert_eq!(protected, i == 0, "{written}");
    }
}

#[test]
fn adopt_refuses_to_move_a_protected_stray_but_copies_a_protected_note() {
    let v = vault();
    let stray = v.raw(
        "memories",
        "stray.md",
        &format!("---\nproject: \"[[{PROJECT}]]\"\nread-only: true\n---\n\n# Stray\n"),
    );
    let before = files(v.root());
    let args = NewArgs {
        project: Some(PROJECT),
        ..NewArgs::default()
    };
    let e = authoring::adopt(ctx(&v), Kind::Memory, &stray, args).expect_err("adopt");
    assert_eq!(e.to_string(), refusal("stray"));
    assert_eq!(files(v.root()), before);

    let locked = v.root().join(format!("memories/{LOCKED}.md"));
    let out =
        authoring::adopt(ctx(&v), Kind::Plan, &locked, args).expect("a copy writes no memory");
    assert!(locked.is_file());
    assert_ne!(out.path, locked);
}

#[cfg(unix)]
#[test]
fn a_note_that_is_a_symlink_to_a_protected_memory_is_refused_too() {
    let v = vault();
    let link = v.root().join("plans/202609070818-alias.md");
    std::os::unix::fs::symlink(v.root().join(format!("memories/{LOCKED}.md")), &link)
        .expect("symlink");
    let before = files(v.root());
    let e = set(&v, "202609070818-alias", "tags", &["a"], false).expect_err("alias");
    assert_eq!(e.to_string(), refusal(LOCKED));
    let e = authoring::delete(ctx(&v), "202609070818-alias").expect_err("alias");
    assert_eq!(e.to_string(), refusal(LOCKED));
    assert_eq!(files(v.root()), before);
}

#[test]
fn the_binary_refuses_with_exit_2_and_names_the_way_out() {
    let v = vault();
    let before = files(v.root());
    let mut c = Command::cargo_bin("mnemex").expect("binary");
    v.isolate(&mut c);
    let out = c
        .args(["set", LOCKED, "read-only", "false"])
        .env("MNEMEX_VAULT", v.root())
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("error: {}\n", refusal(LOCKED))
    );
    assert!(out.stdout.is_empty());
    let mut after = files(v.root());
    after.retain(|p, _| !p.starts_with(v.config_home()));
    assert_eq!(after, before);
}

#[test]
fn a_memory_stating_read_only_twice_is_protected() {
    let v = vault();
    v.note(
        "memories",
        "202609081103-twice",
        &format!("project: \"[[{PROJECT}]]\"\nread-only: true\nread-only: false\n"),
    );
    let before = files(v.root());
    let e = authoring::delete(ctx(&v), "202609081103-twice").expect_err("delete");
    assert_eq!(e.to_string(), refusal("202609081103-twice"));
    assert_eq!(files(v.root()), before);
}

fn unknown(id: &str) -> String {
    format!(
        "`{id}` is a memory whose frontmatter cannot be read, so it may be read-only: no `mnemex` verb writes, moves or deletes it until the owner repairs it in an editor"
    )
}

#[test]
fn adopt_refuses_to_move_a_stray_memory_whose_frontmatter_does_not_parse() {
    let v = vault();
    let stray = v.raw(
        "memories",
        "api-rules.md",
        "---\nread-only: true\ntitle: API Rules: Auth\n---\n\n# API Rules\n",
    );
    let before = files(v.root());
    let args = NewArgs {
        project: Some(PROJECT),
        ..NewArgs::default()
    };
    let e = authoring::adopt(ctx(&v), Kind::Memory, &stray, args).expect_err("adopt");
    assert_eq!(e.to_string(), unknown("api-rules"));
    assert_eq!(files(v.root()), before);
}

#[test]
fn every_verb_refuses_a_memory_whose_frontmatter_does_not_parse() {
    let v = vault();
    let id = "202609081104-broken";
    v.write(
        "memories",
        id,
        "---\nread-only: true\ntitle: a: b\n---\n\n# Broken\n",
    );
    let before = files(v.root());
    let errors = [
        set(&v, id, "tags", &["a"], false).expect_err("set"),
        authoring::rename(ctx(&v), id, "Fixed").expect_err("rename"),
        authoring::rename_preview(ctx(&v), id, "Fixed").expect_err("preview"),
        authoring::delete(ctx(&v), id).expect_err("delete"),
    ];
    for e in errors {
        assert_eq!(e.to_string(), unknown(id));
    }
    assert_eq!(files(v.root()), before);
}

#[cfg(unix)]
#[test]
fn delete_refuses_a_memory_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let v = vault();
    let m = v.root().join(format!("memories/{LOCKED}.md"));
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read(&m).is_ok() {
        return; // Root reads it anyway: nothing to prove.
    }
    let e = authoring::delete(ctx(&v), LOCKED).expect_err("delete");
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o644)).expect("chmod back");
    assert_eq!(e.to_string(), unknown(LOCKED));
    assert!(m.is_file());
}
