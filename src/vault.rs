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
/// holds anything but a positive integer there; [`Error::Io`] for one that
/// cannot be read.
pub fn schema(root: &Path) -> Result<u32> {
    let path = root.join(MANIFEST);
    let src = match std::fs::read_to_string(&path) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(1),
        Err(e) => return Err(Error::io(path, e)),
    };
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
    if manifest.schema == 0 {
        return Err(bad(None, "`schema` is 0".to_owned()));
    }
    Ok(manifest.schema)
}

/// Refuse the vault at `root` unless this binary supports its schema.
///
/// # Errors
/// [`Error::UnsupportedSchema`] for a vault newer than [`SUPPORTED_SCHEMA`],
/// and whatever [`schema`] reports.
pub fn ensure_supported(root: &Path) -> Result<()> {
    let found = schema(root)?;
    if found > SUPPORTED_SCHEMA {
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
    schema: u32,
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
