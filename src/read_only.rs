//! Read-only memories.
//!
//! A memory whose frontmatter holds `read-only: true` on disk is protected: no
//! authoring verb writes, moves or removes it, and the pre-write hook refuses
//! an editing tool's write to it. The
//! flag can be set by a verb but never cleared by one: only a human clears it,
//! in an editor. Absent means `false`.
//!
//! The judgement is by text: the value whose text is `true`, quoted or not, is
//! protected, so a spelling `MX111` reports still fails closed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::frontmatter::Document;
use crate::kind::Kind;
use crate::spec::READ_ONLY;
use crate::vault;

/// Whether a note of `kind` with frontmatter `doc` is a protected memory.
///
/// A `read-only` stated more than once is protected whatever its values: the
/// parser keeps only the last, so a `false` after a `true` must not unlock it.
#[must_use]
pub fn is_protected(kind: Kind, doc: &Document) -> bool {
    kind == Kind::Memory
        && (doc.duplicates.iter().any(|(key, _)| key == READ_ONLY)
            || doc
                .get(READ_ONLY)
                .and_then(|f| f.value.as_scalar())
                .is_some_and(|v| v == "true"))
}

/// `path` with `..` and symlinks resolved, or as given when it cannot be.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Every protected memory file of a vault, by the canonical path a write
/// would land on, so a note that is a symlink to one is caught too.
#[derive(Debug, Default)]
pub(crate) struct Protected {
    /// Canonical path to the protected memory's filename stem.
    by_path: BTreeMap<PathBuf, String>,
}

impl Protected {
    /// Read every governed memory of the vault at `root`, strays included. A
    /// memory that cannot be read or parsed is not listed: no verb rewrites
    /// one.
    ///
    /// # Errors
    /// Reports a governed folder that cannot be read.
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let mut by_path = BTreeMap::new();
        for file in vault::governed_files(root)? {
            if file.kind != Kind::Memory {
                continue;
            }
            let protected = std::fs::read_to_string(&file.path)
                .ok()
                .and_then(|src| crate::frontmatter::parse(&src).ok())
                .is_some_and(|doc| is_protected(file.kind, &doc));
            if protected {
                by_path.insert(canonical(&file.path), file.stem);
            }
        }
        Ok(Self { by_path })
    }

    /// The protected memory a write to `path` would change, if any.
    pub(crate) fn of(&self, path: &Path) -> Option<&str> {
        self.by_path.get(&canonical(path)).map(String::as_str)
    }

    /// Refuse a verb that would write, move or remove `path`.
    ///
    /// # Errors
    /// [`Error::ReadOnly`] when `path` is, or resolves to, a protected memory.
    pub(crate) fn ensure_writable(&self, path: &Path) -> Result<()> {
        match self.of(path) {
            Some(id) => Err(Error::ReadOnly { id: id.to_owned() }),
            None => Ok(()),
        }
    }
}
