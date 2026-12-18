//! The write hook for Pi's `mnemex-vault` extension.
//!
//! **The hook exits 0.** It must never fail the write it is reporting on, so
//! every failure it meets — an unparseable payload, no configured vault, a path
//! that is not a note of that vault, an unreadable file — is normally silence.
//! The binary refuses only a vault whose schema it does not support, before
//! any of this runs (see [`vault::ensure_supported`]). The extension may ask for
//! debug notes and decide where to log them.
//!
//! The payload is Pi's tool-result event, cut to `{ "toolName": ..., "input":
//! { "path": ... } }`. Accepted limit, not a defect: the hook only sees writes
//! made through editing tools. A note changed by a shell redirect or `sed` is
//! not reported until the next `mnemex check`. Two things close that, and both
//! belong outside the binary: the skill denies shell writes into the vault, and
//! the Pi extension sweeps with `check` at the end of every turn.
//!
//! **The pre-write check** (`mnemex hook --pre`, [`pre_respond`]) reads the
//! same payload before the write lands, and also exits 0: it prints nothing to
//! allow the write, or `{"decision":"block","reason":"..."}` to refuse it. It
//! refuses a write whose entry path (the parent resolved through symlinks, the
//! final component not), any symlink hop, or final target is a read-only
//! memory (see [`crate::read_only`]), a memory that cannot be read or parsed, a
//! file such a memory resolves to, or anything under the vault's `.git/`; the
//! vault root is resolved too, and each hop is judged by its on-disk spelling. Since a protected
//! memory refuses every write, an edit that would clear `read-only` is refused
//! with the rest. A file that does not exist yet, and a path neither inside the
//! vault nor resolving into it, are allowed. It guards the editing tools only:
//! a shell write, or a hard link outside the vault, is the extension's to
//! refuse.

use std::path::{Component, Path, PathBuf};

use crate::check::{self, Env};
use crate::kind::Kind;
use crate::read_only;
use crate::report::{self, Summary};
use crate::vault;

/// The prelude a post-write blocking reason opens with.
const BLOCKED: &str = "This post-write check found the vault inconsistent. \
                       Fix it with the `mnemex` verbs, or by editing the body:";

/// The written path: the payload's `input.path`.
fn written_path(payload: &str) -> Result<String, &'static str> {
    let parsed: serde_json::Value =
        serde_json::from_str(payload).map_err(|_| "payload is not recognized JSON")?;
    parsed
        .get("input")
        .and_then(|input| input.get("path"))
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or("payload did not name a written path")
}

fn envelope(diagnostics: &[crate::diagnostic::Diagnostic]) -> Option<String> {
    let summary = Summary::of(diagnostics);
    if summary.is_clean() {
        return None;
    }
    let human = report::human(diagnostics);
    let envelope = if summary.has_errors() {
        serde_json::json!({ "decision": "block", "reason": format!("{BLOCKED}\n\n{human}") })
    } else {
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PostToolUse",
                "additionalContext": human,
            }
        })
    };
    Some(envelope.to_string())
}

/// What the hook prints, if anything, for a write judged against the one vault
/// (see [`vault::root`]).
///
/// Errors ask the integration to treat the completed write as blocked; warnings
/// inform; everything else is silence — including a write that is not a note of
/// that vault, and any write at all when no vault is configured.
#[must_use]
pub fn respond(payload: &str, env: Env<'_>) -> Option<String> {
    match vault::root() {
        Ok(root) => respond_at(payload, &root, env).0,
        Err(_) => None,
    }
}

/// What the hook prints plus non-fatal debug notes for an integration log.
///
/// The first tuple item is the normal hook stdout payload. The second is a list
/// of reasons the hook stayed silent or could not run its check.
#[must_use]
pub fn respond_with_debug(payload: &str, env: Env<'_>) -> (Option<String>, Vec<String>) {
    match vault::root() {
        Ok(root) => respond_at(payload, &root, env),
        Err(_) => (
            None,
            vec![
                "no vault is configured: set MNEMEX_VAULT, or keep the vault at ~/mnemex/vault"
                    .to_owned(),
            ],
        ),
    }
}

/// [`respond_with_debug`], against a caller-supplied root, so tests can drive it
/// without mutating the process environment.
#[doc(hidden)]
#[must_use]
pub fn respond_at(payload: &str, root: &Path, env: Env<'_>) -> (Option<String>, Vec<String>) {
    let path = match written_path(payload) {
        Ok(path) => PathBuf::from(path),
        Err(reason) => return (None, vec![reason.to_owned()]),
    };
    if vault::governed_file(root, &path).is_none() {
        return (
            None,
            vec![format!(
                "{} is not a note of the vault at {}",
                path.display(),
                root.display()
            )],
        );
    }
    if !path.is_file() {
        return (None, vec![format!("{} is not a file", path.display())]);
    }
    let diagnostics = match check::path(&path, root, env) {
        Ok(diagnostics) => diagnostics,
        Err(err) => {
            return (
                None,
                vec![format!("could not check {}: {err}", path.display())],
            );
        }
    };
    (envelope(&diagnostics), Vec::new())
}

// --- the pre-write check ----------------------------------------------------

/// How many symlinks [`chain`] follows before giving up on a cycle, as the
/// kernel's own `ELOOP` limit does.
const MAX_LINKS: usize = 40;

/// What `mnemex hook --pre` prints, if anything, for a write about to happen,
/// judged against the one vault (see [`vault::root`]).
///
/// Nothing allows the write; a block envelope refuses it. No configured vault
/// allows every write.
#[must_use]
pub fn pre_respond(payload: &str) -> Option<String> {
    pre_respond_at(payload, &vault::root().ok()?)
}

/// [`pre_respond`], against a caller-supplied root, so tests can drive it
/// without mutating the process environment.
///
/// A payload that names no path has no write to judge, and is allowed.
#[doc(hidden)]
#[must_use]
pub fn pre_respond_at(payload: &str, root: &Path) -> Option<String> {
    let path = PathBuf::from(written_path(payload).ok()?);
    let reason = pre_reason(&path, root)?;
    Some(serde_json::json!({ "decision": "block", "reason": reason }).to_string())
}

/// Why a write to `path` is refused, if it is: its entry path (the parent
/// resolved, the final component not), any link it passes through, or its
/// final target is a closed memory or lies under the vault's `.git/`.
///
/// Each hop is judged as spelled and, when it exists, by its canonical path,
/// which on a case-insensitive filesystem is the on-disk spelling. A file a
/// governed memory resolves to is judged by the same canonical-target table
/// the verbs use (see [`read_only`]), so the two never disagree about which
/// files a protected memory backs.
fn pre_reason(path: &Path, root: &Path) -> Option<String> {
    let root = resolve(root, true);
    let git = root.join(".git");
    // A `.git` that is a link to the git directory guards its target too.
    let git_target = resolve(&git, true);
    let memories = resolve(&root.join(Kind::Memory.folder()), true);
    // A governed folder that cannot be read leaves only the direct checks.
    let protected = read_only::Protected::load(&root).unwrap_or_default();
    chain(path).into_iter().find_map(|hop| {
        let canonical = std::fs::canonicalize(&hop).ok();
        let forms = std::iter::once(hop).chain(canonical.clone());
        forms
            .into_iter()
            .find_map(|form| {
                if form.starts_with(&git) || form.starts_with(&git_target) {
                    return Some(format!(
                        "`{}` is inside the vault's `.git/`: only the owner changes it, through git",
                        form.display()
                    ));
                }
                memory_reason(&form, &memories)
            })
            .or_else(|| canonical.and_then(|c| protected.of(&c).map(closed_reason)))
    })
}

/// The reason a block gives for a closed memory.
fn closed_reason(closed: &read_only::Closed) -> String {
    let id = &closed.id;
    match closed.why {
        read_only::Why::ReadOnly => read_only_reason(id),
        read_only::Why::Unknown => format!(
            "`{id}` is a memory whose frontmatter cannot be read, so it may be read-only: only the owner can change it, in an editor"
        ),
    }
}

fn read_only_reason(id: &str) -> String {
    format!(
        "`{id}` is a read-only memory: only the owner can change it, by clearing `read-only` in an editor; read and cite it, never edit, move or delete it"
    )
}

/// Why `path` is a memory no editing tool may write, if it is one: a file
/// directly inside the vault's memories folder, named `*.md`, that is
/// protected or whose protection cannot be read. A file that is not there is
/// allowed: it protects nothing yet.
fn memory_reason(path: &Path, memories: &Path) -> Option<String> {
    // The extension is compared without case: on a case-insensitive
    // filesystem `.MD` opens the same file.
    if path.parent() != Some(memories)
        || path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("md"))
    {
        return None;
    }
    let id = path.file_stem()?.to_string_lossy();
    let unknown = |how: &str, why: String| {
        Some(format!(
            "`{id}` is a memory whose frontmatter cannot be {how} ({why}), so it may be read-only: only the owner can change it, in an editor"
        ))
    };
    let src = match std::fs::read_to_string(path) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return unknown("read", e.to_string()),
    };
    match crate::frontmatter::parse(&src) {
        Err(e) => unknown("parsed", e.message),
        Ok(doc) if read_only::is_protected(Kind::Memory, &doc) => Some(read_only_reason(&id)),
        Ok(_) => None,
    }
}

/// `path` made absolute, with every directory component resolved through
/// symlinks, and the final one too when `last` is set.
///
/// A component that does not exist stays as written, and so does everything
/// after it, since nothing below a missing directory can be a link; a `..`
/// after it still climbs, because what it climbs from is canonical.
fn resolve(path: &Path, last: bool) -> PathBuf {
    let absolute =
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path));
    let components: Vec<Component<'_>> = absolute.components().collect();
    let mut out = PathBuf::new();
    for (i, component) in components.iter().enumerate() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                out.push(name);
                if (last || i + 1 < components.len())
                    && let Ok(canonical) = std::fs::canonicalize(&out)
                {
                    out = canonical;
                }
            }
            Component::Prefix(_) | Component::RootDir => out.push(component.as_os_str()),
        }
    }
    out
}

/// Every path a write to `path` passes through: its entry path, then each
/// symlink hop to the final target, dangling ones included, since a write
/// through a dangling link creates its target.
fn chain(path: &Path) -> Vec<PathBuf> {
    let mut hops = vec![resolve(path, false)];
    for _ in 0..MAX_LINKS {
        let current = hops.last().expect("the entry path");
        let Ok(link) = std::fs::read_link(current) else {
            break;
        };
        let base = current.parent().map(Path::to_path_buf).unwrap_or_default();
        hops.push(resolve(&base.join(link), false));
    }
    hops
}
