//! The machine-local `config.toml`.
//!
//! The vault is shared by machines that check out different sets of projects,
//! so what is true of one machine lives outside it: in
//! `$XDG_CONFIG_HOME/mnemex/config.toml` (`~/.config/mnemex/config.toml` when
//! `XDG_CONFIG_HOME` is unset or empty), or the file `MNEMEX_CONFIG` names.
//!
//! The one key is `absent`, the ids of the projects this machine does not check
//! out, so `check` does not report their missing `path` as drift (`MX403`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::frontmatter::Position;

/// The parsed config. The default is an empty one: no file, nothing listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// The file it was read from, which its findings name.
    pub path: PathBuf,
    /// The `absent` entries, in file order.
    pub absent: Vec<Entry>,
}

/// One `absent` entry, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The text of the entry, which should be a project id.
    pub id: String,
    /// Where it is in the file.
    pub at: Position,
}

/// Where the config is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The file.
    pub path: PathBuf,
    /// Whether `MNEMEX_CONFIG` named it, so its absence is a failure rather
    /// than an empty config.
    pub explicit: bool,
}

impl Config {
    /// Whether `id` is listed as absent here.
    #[must_use]
    pub fn is_absent(&self, id: &str) -> bool {
        self.absent.iter().any(|e| e.id == id)
    }
}

/// The config file: `MNEMEX_CONFIG` if set and non-empty, else
/// `$XDG_CONFIG_HOME/mnemex/config.toml` if that is set and non-empty, else
/// `$HOME/.config/mnemex/config.toml`; none when not even `HOME` is set.
#[must_use]
pub fn location(
    mnemex_config: Option<&OsStr>,
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Option<Location> {
    let set = |v: Option<&OsStr>| v.filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(path) = set(mnemex_config) {
        return Some(Location {
            path,
            explicit: true,
        });
    }
    let dir = set(xdg_config_home).or_else(|| set(home).map(|h| h.join(".config")))?;
    Some(Location {
        path: dir.join("mnemex").join("config.toml"),
        explicit: false,
    })
}

/// The config of this process's environment.
///
/// # Errors
/// See [`load_from`].
pub fn load() -> Result<Config> {
    load_from(
        std::env::var_os("MNEMEX_CONFIG").as_deref(),
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// [`load`], with the three environment values passed in, so tests can drive
/// it without mutating the process environment.
///
/// # Errors
/// A file `MNEMEX_CONFIG` names that does not exist, a file that cannot be
/// read, and one that [`parse`] refuses.
pub fn load_from(
    mnemex_config: Option<&OsStr>,
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<Config> {
    let Some(Location { path, explicit }) = location(mnemex_config, xdg_config_home, home) else {
        return Ok(Config::default());
    };
    match std::fs::read_to_string(&path) {
        Ok(src) => parse(&path, &src),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && explicit => {
            Err(Error::NoConfigAt(path))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(Error::io(path, e)),
    }
}

/// Parse the config text `src`, read from `path`.
///
/// # Errors
/// Invalid TOML, an `absent` that is not an array of strings, and an unknown
/// key, each naming the file and, where the parser gives one, the position.
pub fn parse(path: &Path, src: &str) -> Result<Config> {
    let raw: Raw = toml::from_str(src).map_err(|e| Error::BadConfig {
        path: path.to_path_buf(),
        at: e.span().map(|s| position(src, s.start)),
        message: e.message().trim_end().to_owned(),
    })?;
    let absent = raw
        .absent
        .into_iter()
        .map(|entry| Entry {
            at: position(src, entry.span().start),
            id: entry.into_inner(),
        })
        .collect();
    Ok(Config {
        path: path.to_path_buf(),
        absent,
    })
}

/// The file as written: one optional key, and no other.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(default)]
    absent: Vec<toml::Spanned<String>>,
}

/// The one-based line and column of byte `offset` in `src`, counting
/// characters, as a note's positions do. An offset inside a character is
/// placed after it.
pub(crate) fn position(src: &str, offset: usize) -> Position {
    let (mut line, mut column) = (1, 1);
    for (_, ch) in src.char_indices().take_while(|(i, _)| *i < offset) {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    Position::new(line, column)
}
