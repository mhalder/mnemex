//! Read-only memories.
//!
//! A memory whose frontmatter holds `read-only: true` on disk is protected: no
//! authoring verb writes, moves or removes it, and the pre-write hook refuses
//! an editing tool's write to it. The
//! flag can be set by a verb but never cleared by one: only a human clears it,
//! in an editor. Absent means `false`.
//!
//! The judgement fails closed: a value whose text is `true`, quoted or not, a
//! `read-only` stated twice, and a memory that cannot be read or parsed all
//! count, so a spelling `MX111` or `MX002` reports, or a broken block, never
//! unlocks a memory.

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

/// Why a memory file is closed to every writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// Its frontmatter says `read-only: true`, or states `read-only` twice.
    ReadOnly,
    /// It cannot be read, or its frontmatter does not parse, so it may be
    /// read-only: closed until the owner repairs it.
    Unknown,
}

/// One closed memory file: its filename stem and why it is closed.
#[derive(Clone, Debug)]
pub(crate) struct Closed {
    /// The memory's filename stem, its id when the stem is a valid one.
    pub(crate) id: String,
    /// Why it is closed.
    pub(crate) why: Why,
}

impl Closed {
    /// The refusal a verb gives for writing, moving or removing it.
    fn refusal(&self) -> Error {
        let id = self.id.clone();
        match self.why {
            Why::ReadOnly => Error::ReadOnly { id },
            Why::Unknown => Error::MaybeReadOnly { id },
        }
    }
}

/// Whether the memory file at `path` is closed, and why: `None` for one that
/// is open, or not there at all.
pub(crate) fn why_closed(path: &Path) -> Option<Why> {
    let src = match std::fs::read_to_string(path) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(Why::Unknown),
    };
    match crate::frontmatter::parse(&src) {
        Err(_) => Some(Why::Unknown),
        Ok(doc) => is_protected(Kind::Memory, &doc).then_some(Why::ReadOnly),
    }
}

/// Every closed memory file of a vault, by the canonical path a write would
/// land on, so a note that is a symlink to one is caught too.
#[derive(Debug, Default)]
pub(crate) struct Protected {
    /// Canonical path to the closed memory there.
    by_path: BTreeMap<PathBuf, Closed>,
}

impl Protected {
    /// Read every governed memory of the vault at `root`, strays included. A
    /// memory that cannot be read or parsed is listed as [`Why::Unknown`]:
    /// whether it is read-only cannot be told, so it fails closed.
    ///
    /// # Errors
    /// Reports a governed folder that cannot be read.
    pub(crate) fn load(root: &Path) -> Result<Self> {
        let mut by_path = BTreeMap::new();
        for file in vault::governed_files(root)? {
            if file.kind != Kind::Memory {
                continue;
            }
            if let Some(why) = why_closed(&file.path) {
                let id = file.stem;
                by_path.insert(canonical(&file.path), Closed { id, why });
            }
        }
        Ok(Self { by_path })
    }

    /// The closed memory a write to `path` would change, if any.
    pub(crate) fn of(&self, path: &Path) -> Option<&Closed> {
        self.by_path.get(&canonical(path))
    }

    /// Refuse a verb that would write, move or remove `path`.
    ///
    /// # Errors
    /// [`Error::ReadOnly`] or [`Error::MaybeReadOnly`] when `path` is, or
    /// resolves to, a closed memory.
    pub(crate) fn ensure_writable(&self, path: &Path) -> Result<()> {
        self.of(path).map_or(Ok(()), |c| Err(c.refusal()))
    }

    /// Refuse a verb naming `id` when a memory of that id cannot be read: the
    /// index does not hold it, so the verb would otherwise answer that no such
    /// note exists.
    ///
    /// # Errors
    /// [`Error::MaybeReadOnly`] for such a memory.
    pub(crate) fn ensure_id_readable(&self, id: &str) -> Result<()> {
        match self
            .by_path
            .values()
            .find(|c| c.id == id && c.why == Why::Unknown)
        {
            Some(c) => Err(c.refusal()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Through the binary a missing memory is reachable only by a race (deleted
    // between the governed walk and the read), so the not-found arm is pinned
    // here: a file that is not there is open, not possibly read-only.
    #[test]
    fn a_memory_that_is_not_there_is_not_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(why_closed(&dir.path().join("202609081100-gone.md")), None);
    }
}
