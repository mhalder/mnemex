//! The pre-write hook: what it blocks before an editing tool writes, and what
//! it lets through.

mod support;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use assert_cmd::prelude::*;
use mnemex::hook;
use support::Vault;

const PROJECT: &str = "202609061846-p";
const LOCKED: &str = "202609081100-locked";

fn payload(path: &Path) -> String {
    serde_json::json!({ "toolName": "edit", "input": { "path": path } }).to_string()
}

fn locked_text() -> String {
    format!("---\nproject: \"[[{PROJECT}]]\"\nread-only: true\n---\n\n# Locked\n")
}

/// A vault with a project and a protected memory.
fn vault() -> (Vault, PathBuf) {
    let v = Vault::new();
    v.note("projects", PROJECT, "status: active\n");
    let m = v.write("memories", LOCKED, &locked_text());
    (v, m)
}

/// The reason a block carries, or `None` when the write is allowed.
fn reason(root: &Path, path: &Path) -> Option<String> {
    let out = hook::pre_respond_at(&payload(path), root)?;
    let v: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert_eq!(v["decision"], "block", "{out}");
    assert_eq!(v.as_object().map(serde_json::Map::len), Some(2), "{out}");
    Some(v["reason"].as_str().expect("reason").to_owned())
}

fn protected_reason(id: &str) -> String {
    format!(
        "`{id}` is a read-only memory: only the owner can change it, by clearing `read-only` in an editor; read and cite it, never edit, move or delete it"
    )
}

#[test]
fn a_protected_memory_is_blocked_and_named() {
    let (v, m) = vault();
    assert_eq!(reason(v.root(), &m), Some(protected_reason(LOCKED)));
    // A path spelled through `..` is the same memory.
    let dotted = v.root().join(format!("plans/../memories/{LOCKED}.md"));
    assert_eq!(reason(v.root(), &dotted), Some(protected_reason(LOCKED)));
}

#[test]
fn an_unprotected_memory_and_other_notes_are_allowed() {
    let (v, _) = vault();
    for (folder, id, fm) in [
        (
            "memories",
            "202609081101-open",
            format!("project: \"[[{PROJECT}]]\"\n"),
        ),
        (
            "memories",
            "202609081102-false",
            format!("project: \"[[{PROJECT}]]\"\nread-only: false\n"),
        ),
        (
            "plans",
            "202609081103-plan",
            format!("project: \"[[{PROJECT}]]\"\nstatus: open\nread-only: true\n"),
        ),
    ] {
        let p = v.note(folder, id, &fm);
        assert_eq!(reason(v.root(), &p), None, "{id}");
    }
    let stray = v.raw("memories", "notes.txt", "read-only: true\n");
    assert_eq!(reason(v.root(), &stray), None);
}

#[test]
fn a_stray_protected_memory_is_blocked_by_its_stem() {
    let (v, _) = vault();
    let stray = v.raw("memories", "stray.md", &locked_text());
    assert_eq!(reason(v.root(), &stray), Some(protected_reason("stray")));
}

#[test]
fn a_file_that_does_not_exist_is_allowed() {
    let (v, _) = vault();
    assert_eq!(
        reason(v.root(), &v.root().join("memories/202609081109-new.md")),
        None
    );
    assert_eq!(
        reason(v.root(), &v.root().join("nowhere/deeper/x.md")),
        None
    );
}

#[test]
fn a_path_outside_the_vault_is_allowed() {
    let (v, _) = vault();
    let other = Vault::new();
    let p = other.write("memories", LOCKED, &locked_text());
    assert_eq!(reason(v.root(), &p), None);
    assert_eq!(reason(v.root(), Path::new("relative/x.md")), None);
}

#[test]
fn an_unparseable_memory_is_blocked() {
    let (v, _) = vault();
    let p = v.write(
        "memories",
        "202609081104-broken",
        "---\nread-only: [true\n---\n",
    );
    let r = reason(v.root(), &p).expect("blocked");
    assert!(
        r.starts_with("`202609081104-broken` is a memory whose frontmatter cannot be parsed ("),
        "{r}"
    );
    assert!(
        r.ends_with("), so it may be read-only: only the owner can change it, in an editor"),
        "{r}"
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_memory_is_blocked() {
    use std::os::unix::fs::PermissionsExt as _;
    let (v, m) = vault();
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read(&m).is_ok() {
        // Running as root: permissions do not stop a read, so there is nothing
        // to prove here.
        return;
    }
    let r = reason(v.root(), &m);
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o644)).expect("chmod back");
    let r = r.expect("blocked");
    assert!(
        r.starts_with(&format!(
            "`{LOCKED}` is a memory whose frontmatter cannot be read ("
        )),
        "{r}"
    );
}

#[test]
fn anything_under_the_vaults_git_directory_is_blocked() {
    let (v, _) = vault();
    v.raw(".git", "config", "[core]\n");
    let git = v.root().join(".git");
    for p in [
        git.join("config"),
        git.join("hooks/new/pre-commit"),
        v.root().join("nowhere/../.git/HEAD"),
        v.root().join(".git"),
    ] {
        let r = reason(v.root(), &p).unwrap_or_else(|| panic!("{} allowed", p.display()));
        assert!(
            r.ends_with("is inside the vault's `.git/`: only the owner changes it, through git"),
            "{r}"
        );
    }
    // A `.git` elsewhere is no business of this hook.
    assert_eq!(reason(v.root(), &v.root().join("plans/.git/config")), None);
}

#[cfg(unix)]
mod symlinks {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_memory_that_links_a_protected_file_outside_the_vault_is_blocked() {
        let (v, _) = vault();
        let outside = tempfile::tempdir().expect("tempdir");
        let target = outside.path().join("kept.md");
        std::fs::write(&target, locked_text()).expect("write");
        let link = v.root().join("memories/202609081105-linked.md");
        symlink(&target, &link).expect("symlink");
        assert_eq!(
            reason(v.root(), &link),
            Some(protected_reason("202609081105-linked"))
        );
    }

    #[test]
    fn a_link_outside_the_vault_to_a_protected_memory_is_blocked() {
        let (v, m) = vault();
        let outside = tempfile::tempdir().expect("tempdir");
        let link = outside.path().join("alias.md");
        symlink(&m, &link).expect("symlink");
        assert_eq!(reason(v.root(), &link), Some(protected_reason(LOCKED)));
        // Through a chain of links, and through a linked directory, too.
        let hop = outside.path().join("hop.md");
        symlink(&link, &hop).expect("symlink");
        assert_eq!(reason(v.root(), &hop), Some(protected_reason(LOCKED)));
        let dir = outside.path().join("mems");
        symlink(v.root().join("memories"), &dir).expect("symlink");
        assert_eq!(
            reason(v.root(), &dir.join(format!("{LOCKED}.md"))),
            Some(protected_reason(LOCKED))
        );
    }

    #[test]
    fn a_dangling_link_into_the_git_directory_is_blocked() {
        let (v, _) = vault();
        let outside = tempfile::tempdir().expect("tempdir");
        let link = outside.path().join("hook");
        symlink(v.root().join(".git/hooks/pre-commit"), &link).expect("symlink");
        assert!(reason(v.root(), &link).is_some());
        // A relative link resolves from its own directory.
        let rel = v.root().join("plans/rel.md");
        symlink("../.git/config", &rel).expect("symlink");
        assert!(reason(v.root(), &rel).is_some());
    }

    #[test]
    fn a_git_directory_that_is_a_link_is_guarded_at_its_target() {
        let (v, _) = vault();
        let gitdir = tempfile::tempdir().expect("tempdir");
        std::fs::write(gitdir.path().join("config"), "[core]\n").expect("write");
        symlink(gitdir.path(), v.root().join(".git")).expect("symlink");
        assert!(reason(v.root(), &v.root().join(".git/config")).is_some());
        assert!(reason(v.root(), &gitdir.path().join("config")).is_some());
    }

    #[test]
    fn a_protected_memory_backed_by_another_vault_file_is_blocked_there() {
        let (v, _) = vault();
        let kept = v.raw("archive", "kept.md", &locked_text());
        symlink(
            "../archive/kept.md",
            v.root().join("memories/202609081105-linked.md"),
        )
        .expect("symlink");
        assert_eq!(
            reason(v.root(), &kept),
            Some(protected_reason("202609081105-linked"))
        );
    }

    #[test]
    fn a_memory_backed_by_an_unparseable_vault_file_is_blocked_there() {
        let (v, _) = vault();
        let broken = v.raw(
            "archive",
            "broken.md",
            "---\nread-only: true\nt: a: b\n---\n",
        );
        symlink(
            "../archive/broken.md",
            v.root().join("memories/202609081107-broken.md"),
        )
        .expect("symlink");
        assert_eq!(
            reason(v.root(), &broken),
            Some(
                "`202609081107-broken` is a memory whose frontmatter cannot be read, so it may be read-only: only the owner can change it, in an editor"
                    .to_owned()
            )
        );
    }

    #[test]
    fn every_hop_of_a_link_chain_is_judged() {
        let (v, _) = vault();
        let outside = tempfile::tempdir().expect("tempdir");
        let ext = outside.path().join("ext.md");
        std::fs::write(&ext, locked_text()).expect("write");
        symlink(&ext, v.root().join("memories/202609081106-extlink.md")).expect("symlink");
        let alias = v.root().join("plans/202609070818-alias.md");
        symlink("../memories/202609081106-extlink.md", &alias).expect("symlink");
        assert_eq!(
            reason(v.root(), &alias),
            Some(protected_reason("202609081106-extlink"))
        );

        let script = outside.path().join("hook.sh");
        std::fs::write(&script, "#!/bin/sh\n").expect("write");
        v.dir(".git/hooks");
        symlink(&script, v.root().join(".git/hooks/pre-commit")).expect("symlink");
        let hop = v.root().join("plans/hop.md");
        symlink("../.git/hooks/pre-commit", &hop).expect("symlink");
        let r = reason(v.root(), &hop).expect("a hop through .git/ is blocked");
        assert!(r.contains("is inside the vault's `.git/`"), "{r}");
    }

    #[test]
    fn a_linked_directory_inside_the_git_directory_is_still_guarded() {
        let (v, m) = vault();
        let shared = tempfile::tempdir().expect("tempdir");
        v.dir(".git");
        symlink(shared.path(), v.root().join(".git/hooks")).expect("symlink");
        for p in [
            v.root().join(".git/hooks/pre-commit"),
            v.root().join(".git/./hooks/new/../pre-commit"),
        ] {
            let r = reason(v.root(), &p).unwrap_or_else(|| panic!("{} allowed", p.display()));
            assert!(r.contains("is inside the vault's `.git/`"), "{r}");
        }
        // The shared directory itself, written directly, is outside the vault.
        assert_eq!(reason(v.root(), &shared.path().join("pre-commit")), None);
        // The verbs' table still judges the memories as before.
        assert_eq!(reason(v.root(), &m), Some(protected_reason(LOCKED)));
    }

    #[test]
    fn a_link_cycle_is_not_followed_forever() {
        let (v, _) = vault();
        let a = v.root().join("plans/a.md");
        let b = v.root().join("plans/b.md");
        symlink(&b, &a).expect("symlink");
        symlink(&a, &b).expect("symlink");
        assert_eq!(reason(v.root(), &a), None);
    }

    #[test]
    fn a_vault_reached_through_a_symlinked_ancestor_is_still_the_vault() {
        let (v, m) = vault();
        let outside = tempfile::tempdir().expect("tempdir");
        let alias = outside.path().join("alias");
        symlink(v.root(), &alias).expect("symlink");
        let via_alias = alias.join(format!("memories/{LOCKED}.md"));
        // The root spelled through the link, the path spelled for real...
        assert_eq!(reason(&alias, &m), Some(protected_reason(LOCKED)));
        // ...and the other way round.
        assert_eq!(reason(v.root(), &via_alias), Some(protected_reason(LOCKED)));
        assert!(reason(&alias, &alias.join(".git/config")).is_some());
    }

    #[test]
    fn a_symlinked_memories_folder_is_still_the_memories_folder() {
        let v = Vault::new();
        let outside = tempfile::tempdir().expect("tempdir");
        std::fs::remove_dir(v.root().join("memories")).expect("rmdir");
        symlink(outside.path(), v.root().join("memories")).expect("symlink");
        let m = v.write("memories", LOCKED, &locked_text());
        assert_eq!(reason(v.root(), &m), Some(protected_reason(LOCKED)));
    }
}

#[test]
fn an_unparseable_payload_is_allowed() {
    let (v, _) = vault();
    for p in ["", "not json", "{}", "{\"input\": {\"path\": 3}}"] {
        assert_eq!(hook::pre_respond_at(p, v.root()), None, "{p:?}");
    }
}

fn run_pre(v: &Vault, input: &str) -> std::process::Output {
    let mut c = Command::cargo_bin("mnemex").expect("binary");
    v.isolate(&mut c);
    let mut child = c
        .args(["hook", "--pre"])
        .env("MNEMEX_VAULT", v.root())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("write");
    child.wait_with_output().expect("wait")
}

#[test]
fn the_binary_prints_the_block_and_exits_0() {
    let (v, m) = vault();
    let before = std::fs::read(&m).expect("read");
    let out = run_pre(&v, &payload(&m));
    assert_eq!(out.status.code(), Some(0));
    let expected = serde_json::json!({ "decision": "block", "reason": protected_reason(LOCKED) });
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{expected}\n")
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&m).expect("read"), before);
}

#[test]
fn the_binary_prints_nothing_to_allow() {
    let (v, _) = vault();
    let open = v.note(
        "memories",
        "202609081101-open",
        &format!("project: \"[[{PROJECT}]]\"\n"),
    );
    for input in [payload(&open), "not json".to_owned()] {
        let out = run_pre(&v, &input);
        assert_eq!(out.status.code(), Some(0));
        assert!(
            out.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

#[test]
fn the_binary_refuses_an_unsupported_vault_with_exit_2() {
    let (v, m) = vault();
    std::fs::write(v.root().join(".mnemex-vault.toml"), "schema = 2\n").expect("write");
    let out = run_pre(&v, &payload(&m));
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

#[test]
fn a_memory_stating_read_only_twice_is_blocked() {
    let (v, _) = vault();
    let p = v.note(
        "memories",
        "202609081106-twice",
        &format!("project: \"[[{PROJECT}]]\"\nread-only: true\nread-only: false\n"),
    );
    assert_eq!(
        reason(v.root(), &p),
        Some(protected_reason("202609081106-twice"))
    );
}

#[test]
fn a_memory_named_with_an_upper_case_extension_is_still_a_memory() {
    let (v, _) = vault();
    let p = v.root().join("memories/202609081108-shout.MD");
    std::fs::write(&p, locked_text()).expect("write");
    assert_eq!(
        reason(v.root(), &p),
        Some(protected_reason("202609081108-shout"))
    );
}

/// A symlink inside the memories folder is named by its own name, however
/// its target is spelled, even when the name is a case-folded spelling of
/// the memory: the on-disk spelling belongs to the case-folded path itself,
/// which only a case-insensitive filesystem creates (see the macOS test).
/// The host must allow the case-distinct sibling name, so not macOS.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_symlink_named_with_a_case_folded_spelling_is_named_by_its_own_name() {
    let (v, _) = vault();
    let folded = v
        .root()
        .join(format!("memories/{}.MD", LOCKED.to_uppercase()));
    std::os::unix::fs::symlink(format!("{LOCKED}.md"), &folded).expect("symlink");
    assert_eq!(
        reason(v.root(), &folded),
        Some(protected_reason(&LOCKED.to_uppercase()))
    );
}

/// On a case-insensitive filesystem a case-folded spelling opens the same
/// file, so it is judged by the on-disk spelling.
#[cfg(target_os = "macos")]
#[test]
fn a_case_folded_path_is_judged_by_its_on_disk_spelling() {
    let (v, _) = vault();
    v.raw(".git", "config", "[core]\n");
    let folded = v
        .root()
        .join(format!("MEMORIES/{}.MD", LOCKED.to_uppercase()));
    assert_eq!(reason(v.root(), &folded), Some(protected_reason(LOCKED)));
    assert!(reason(v.root(), &v.root().join(".GIT/config")).is_some());
    assert!(reason(v.root(), &v.root().join(".GIT")).is_some());
}
