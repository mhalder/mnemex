//! The one vault root, and the governed walk.
//!
//! One vault: `$MNEMEX_VAULT` if set and non-empty, else `$HOME/mnemex/vault`. Nothing
//! validates that the directory "looks like a vault" — a verb that reads fails
//! when the directory does not exist, and `new`/`adopt` create it.

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::kind::Kind;

/// The newest vault schema this mnemex reads and writes.
///
/// A vault declares its schema in [`MANIFEST`]; one without the file is
/// schema 1.
pub const SUPPORTED_SCHEMA: u32 = 1;

/// The optional file at a vault's root that declares its schema, as
/// `schema = <n>`.
pub const MANIFEST: &str = ".mnemex-vault.toml";

/// The schema the vault at `root` declares: its [`MANIFEST`]'s `schema`, or
/// 1 when it has none.
///
/// # Errors
/// [`Error::BadManifest`] for a manifest that is not TOML, lacks `schema`, or
/// holds anything but a positive integer there; [`Error::Io`] for one that is
/// there but cannot be read, a dangling symlink included.
pub fn schema(root: &Path) -> Result<u64> {
    let path = root.join(MANIFEST);
    // Only a manifest that is not there at all is schema 1: one that is there
    // but cannot be read, a dangling symlink included, is a failure.
    if let Err(e) = std::fs::symlink_metadata(&path) {
        return if e.kind() == std::io::ErrorKind::NotFound {
            Ok(1)
        } else {
            Err(Error::io(path, e))
        };
    }
    let src = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
    let bad = |at, message: String| Error::BadManifest {
        path: path.clone(),
        at,
        message,
    };
    let manifest: Manifest = toml::from_str(&src).map_err(|e| {
        bad(
            e.span().map(|s| crate::config::position(&src, s.start)),
            e.message().trim_end().to_owned(),
        )
    })?;
    // TOML integers are `i64`, so every one is read, and any too large for a
    // `u32` is still a newer schema rather than a parse error.
    u64::try_from(manifest.schema)
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| bad(None, format!("`schema` is {}", manifest.schema)))
}

/// Refuse the vault at `root` unless this binary supports its schema.
///
/// # Errors
/// [`Error::UnsupportedSchema`] for a vault newer than [`SUPPORTED_SCHEMA`],
/// and whatever [`schema`] reports.
pub fn ensure_supported(root: &Path) -> Result<()> {
    let found = schema(root)?;
    if found > u64::from(SUPPORTED_SCHEMA) {
        return Err(Error::UnsupportedSchema {
            found,
            supported: SUPPORTED_SCHEMA,
        });
    }
    Ok(())
}

/// The manifest as written. Other keys are left to the schema that defines
/// them.
#[derive(serde::Deserialize)]
struct Manifest {
    schema: i64,
}

/// One file directly inside a governed folder.
#[derive(Clone, Debug)]
pub struct GovernedFile {
    /// The kind its folder gives it.
    pub kind: Kind,
    /// Its path.
    pub path: PathBuf,
    /// Its filename stem, which is its id when the stem is a valid one.
    pub stem: String,
}

/// The one vault root: `$MNEMEX_VAULT` if set and non-empty, else `$HOME/mnemex/vault`.
///
/// # Errors
/// [`Error::NoVault`] when neither `$MNEMEX_VAULT` nor `$HOME` names a vault.
pub fn root() -> Result<PathBuf> {
    root_from(
        std::env::var_os("MNEMEX_VAULT").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// [`root`], with the two environment values passed in, so tests can drive it
/// without mutating the process environment.
#[doc(hidden)]
pub fn root_from(env: Option<&std::ffi::OsStr>, home: Option<&std::ffi::OsStr>) -> Result<PathBuf> {
    if let Some(env) = env.filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(env));
    }
    match home.filter(|p| !p.is_empty()) {
        Some(home) => Ok(PathBuf::from(home).join("mnemex").join("vault")),
        None => Err(Error::NoVault),
    }
}

/// Every `*.md` directly inside a governed folder, in index order: kind in
/// vault-layout order, then filename. Governed folders are flat; the walk does
/// not recurse.
///
/// # Errors
/// Reports a governed folder that exists but cannot be read.
pub fn governed_files(root: &Path) -> Result<Vec<GovernedFile>> {
    let mut out = vec![];
    for kind in Kind::ALL {
        let dir = root.join(kind.folder());
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(Error::io(dir, e)),
        };
        let mut batch = vec![];
        for entry in entries {
            let entry = entry.map_err(|e| Error::io(dir.clone(), e))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            batch.extend(governed_entry(kind, path));
        }
        batch.sort_by(|a, b| a.path.cmp(&b.path));
        out.append(&mut batch);
    }
    Ok(out)
}

/// The governed file `path` names in the vault at `root`, by the rule
/// [`governed_files`] walks with: a `.md` file directly inside one of `root`'s
/// governed folders.
///
/// The folder and the root are compared canonically, so `..` and symlinks do
/// not change the answer. The file itself need not exist.
#[must_use]
pub fn governed_file(root: &Path, path: &Path) -> Option<GovernedFile> {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let folder = canonical(path.parent()?);
    let kind = Kind::from_folder(folder.file_name()?.to_str()?)?;
    if folder.parent() != Some(canonical(root).as_path()) {
        return None;
    }
    governed_entry(kind, folder.join(path.file_name()?))
}

/// `path` as a governed file of `kind`'s folder, if it is a `.md` file with a
/// stem that can be an id at all.
fn governed_entry(kind: Kind, path: PathBuf) -> Option<GovernedFile> {
    if path.extension().is_none_or(|e| e != "md") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.to_owned();
    Some(GovernedFile { kind, path, stem })
}
