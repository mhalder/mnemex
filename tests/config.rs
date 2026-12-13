//! The machine-local `config.toml`: where it is, what it may hold, and how the
//! `absent` list changes `check`.

mod support;

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mnemex::authoring::{self, Ctx, NewArgs};
use mnemex::check::{self, Env};
use mnemex::config::{self, Config, Entry, Location};
use mnemex::diagnostic::{Code, Diagnostic, Severity};
use mnemex::error::Error;
use mnemex::frontmatter::Position;
use mnemex::hook;
use mnemex::kind::Kind;
use support::Vault;

const LISTED: &str = "202609061846-gone";

/// An environment value that is set, as `location` takes it.
#[allow(clippy::unnecessary_wraps)]
fn os(s: &str) -> Option<&OsStr> {
    Some(OsStr::new(s))
}

/// A location, as `location` answers it.
#[allow(clippy::unnecessary_wraps)]
fn at(path: &str, explicit: bool) -> Option<Location> {
    Some(Location {
        path: PathBuf::from(path),
        explicit,
    })
}

/// A config file in the temp area, parsed.
fn config_of(v: &Vault, text: &str) -> Config {
    let path = v.config(text);
    config::parse(&path, text).expect("config")
}

fn listing(v: &Vault, ids: &[&str]) -> Config {
    let mut entries = String::new();
    for id in ids {
        let _ = writeln!(entries, "  \"{id}\",");
    }
    config_of(v, &format!("absent = [\n{entries}]\n"))
}

fn env(config: &Config) -> Env<'_> {
    Env {
        home: None,
        config: Some(config),
    }
}

fn run(v: &Vault, config: &Config) -> Vec<Diagnostic> {
    check::root(v.root(), env(config)).expect("check")
}

fn codes(ds: &[Diagnostic]) -> Vec<Code> {
    ds.iter().map(|d| d.code).collect()
}

/// A project whose `path` names nothing on this machine.
fn missing_project(v: &Vault, id: &str) -> PathBuf {
    v.note("projects", id, "status: active\npath: not-here\n")
}

fn bad_config(result: Result<Config, Error>) -> (PathBuf, Option<Position>, String) {
    match result {
        Err(Error::BadConfig { path, at, message }) => (path, at, message),
        other => panic!("expected BadConfig, got {other:?}"),
    }
}

// --- location ----------------------------------------------------------------

#[test]
fn mnemex_config_wins_and_is_explicit() {
    assert_eq!(
        config::location(os("/c/m.toml"), os("/xdg"), os("/home/u")),
        at("/c/m.toml", true)
    );
}

#[test]
fn xdg_config_home_comes_next() {
    assert_eq!(
        config::location(None, os("/xdg"), os("/home/u")),
        at("/xdg/mnemex/config.toml", false)
    );
    assert_eq!(
        config::location(os(""), os("/xdg"), os("/home/u")),
        at("/xdg/mnemex/config.toml", false)
    );
}

#[test]
fn home_is_the_fallback_when_xdg_is_unset_or_empty() {
    assert_eq!(
        config::location(None, None, os("/home/u")),
        at("/home/u/.config/mnemex/config.toml", false)
    );
    assert_eq!(
        config::location(None, os(""), os("/home/u")),
        at("/home/u/.config/mnemex/config.toml", false)
    );
}

#[test]
fn nothing_set_is_no_location() {
    assert_eq!(config::location(None, None, None), None);
    assert_eq!(config::location(os(""), os(""), os("")), None);
}

// --- loading -----------------------------------------------------------------

#[test]
fn a_missing_default_file_is_an_empty_list() {
    let v = Vault::new();
    let xdg = v.config_home();
    let config = config::load_from(None, Some(xdg.as_os_str()), None).expect("load");
    assert!(config.absent.is_empty(), "{config:?}");
    assert!(!config.is_absent(LISTED));
}

#[test]
fn no_location_at_all_is_an_empty_list() {
    let config = config::load_from(None, None, None).expect("load");
    assert_eq!(config, Config::default());
}

#[test]
fn the_default_file_is_read_when_it_exists() {
    let v = Vault::new();
    let path = v.config(&format!("absent = [\"{LISTED}\"]\n"));
    let xdg = v.config_home();
    let config = config::load_from(None, Some(xdg.as_os_str()), None).expect("load");
    assert_eq!(config.path, path);
    assert!(config.is_absent(LISTED));
}

#[test]
fn the_file_mnemex_config_names_is_read() {
    let v = Vault::new();
    let path = v.raw(
        "elsewhere",
        "machine.toml",
        &format!("absent = [\"{LISTED}\"]\n"),
    );
    let config = config::load_from(Some(path.as_os_str()), None, None).expect("load");
    assert_eq!(config.path, path);
    assert!(config.is_absent(LISTED));
}

#[test]
fn a_missing_file_mnemex_config_names_is_refused() {
    let v = Vault::new();
    let path = v.root().join("no-such.toml");
    match config::load_from(Some(path.as_os_str()), None, None) {
        Err(Error::NoConfigAt(named)) => assert_eq!(named, path),
        other => panic!("expected NoConfigAt, got {other:?}"),
    }
    let message = Error::NoConfigAt(path.clone()).to_string();
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(message.contains("MNEMEX_CONFIG"), "{message}");
}

#[test]
fn an_unreadable_file_is_an_io_failure_naming_it() {
    let v = Vault::new();
    // A directory where the file should be cannot be read as one.
    let path = v.dir(".config-home/mnemex/config.toml");
    let xdg = v.config_home();
    match config::load_from(None, Some(xdg.as_os_str()), None) {
        Err(Error::Io { path: named, .. }) => assert_eq!(named, path),
        other => panic!("expected Io, got {other:?}"),
    }
}

// --- parsing -----------------------------------------------------------------

#[test]
fn entries_keep_their_text_and_position() {
    let config = config::parse(
        Path::new("/c.toml"),
        "# Projects this machine does not check out.\nabsent = [\n  \"202609061846-a\",\n    \"202609061846-b\",\n]\n",
    )
    .expect("parse");
    assert_eq!(
        config.absent,
        [
            Entry {
                id: "202609061846-a".into(),
                at: Position::new(3, 3),
            },
            Entry {
                id: "202609061846-b".into(),
                at: Position::new(4, 5),
            },
        ]
    );
    assert_eq!(config.path, Path::new("/c.toml"));
    assert!(config.is_absent("202609061846-b"));
    assert!(!config.is_absent("202609061846-c"));
}

#[test]
fn an_empty_file_lists_nothing() {
    let config = config::parse(Path::new("/c.toml"), "").expect("parse");
    assert!(config.absent.is_empty());
}

#[test]
fn invalid_toml_is_refused_with_its_position() {
    let (path, at, message) = bad_config(config::parse(
        Path::new("/c.toml"),
        "# fine\nabsent = [\"a\"\n",
    ));
    assert_eq!(path, Path::new("/c.toml"));
    assert_eq!(at.map(|p| p.line), Some(2), "{message}");
    assert!(!message.is_empty());
}

#[test]
fn absent_that_is_not_an_array_of_strings_is_refused() {
    for (text, line) in [
        ("absent = \"202609061846-a\"\n", 1),
        ("\nabsent = [1, 2]\n", 2),
    ] {
        let (_, at, message) = bad_config(config::parse(Path::new("/c.toml"), text));
        assert_eq!(at.map(|p| p.line), Some(line), "{text}: {message}");
    }
}

#[test]
fn an_unknown_key_is_refused_naming_it() {
    let (_, at, message) = bad_config(config::parse(
        Path::new("/c.toml"),
        "absent = []\nabsnet = []\n",
    ));
    assert_eq!(at.map(|p| p.line), Some(2), "{message}");
    assert!(message.contains("absnet"), "{message}");
}

#[test]
fn a_bad_config_message_names_file_line_and_column() {
    let e = Error::BadConfig {
        path: "/c.toml".into(),
        at: Some(Position::new(2, 1)),
        message: "unknown field".into(),
    };
    assert_eq!(e.to_string(), "/c.toml:2:1: unknown field");
    let e = Error::BadConfig {
        path: "/c.toml".into(),
        at: None,
        message: "unknown field".into(),
    };
    assert_eq!(e.to_string(), "/c.toml: unknown field");
}

#[test]
fn columns_count_characters_not_bytes() {
    let config = config::parse(
        Path::new("/c.toml"),
        "absent = [\"é\", \"202609061846-a\"]\n",
    )
    .expect("parse");
    assert_eq!(config.absent[1].at, Position::new(1, 16));
}

// --- check -------------------------------------------------------------------

#[test]
fn a_listed_missing_project_does_not_warn_mx403() {
    let v = Vault::new();
    missing_project(&v, LISTED);
    let config = listing(&v, &[LISTED]);
    assert_eq!(run(&v, &config), []);
}

#[test]
fn an_unlisted_missing_project_still_warns_mx403() {
    let v = Vault::new();
    missing_project(&v, LISTED);
    missing_project(&v, "202609061846-other");
    let config = listing(&v, &[LISTED]);
    let ds = run(&v, &config);
    assert_eq!(codes(&ds), [Code::Mx403]);
    assert!(ds[0].path.ends_with("202609061846-other.md"), "{ds:?}");
}

#[test]
fn a_listed_project_is_otherwise_still_checked() {
    let v = Vault::new();
    v.note(
        "projects",
        LISTED,
        "status: maybe\npath: not-here\nrepo: git@github.com:o/n.git\n",
    );
    let config = listing(&v, &[LISTED]);
    assert_eq!(codes(&run(&v, &config)), [Code::Mx102, Code::Mx108]);
}

#[test]
fn a_listed_project_whose_directory_is_here_warns_mx408_at_the_entry() {
    let v = Vault::new();
    v.dir("work");
    v.note("projects", LISTED, "status: active\npath: work\n");
    let config = listing(&v, &[LISTED]);
    let ds = run(&v, &config);
    assert_eq!(codes(&ds), [Code::Mx408]);
    assert_eq!(ds[0].path, config.path);
    assert_eq!(ds[0].span, Some(Position::new(2, 3)));
    assert_eq!(ds[0].severity, Severity::Warning);
    let dir = v.root().join("work").display().to_string();
    assert!(ds[0].message.contains(LISTED), "{}", ds[0].message);
    assert!(ds[0].message.contains(&dir), "{}", ds[0].message);
}

#[test]
fn a_listed_project_without_a_path_warns_mx408() {
    let v = Vault::new();
    v.note("projects", LISTED, "status: active\n");
    v.note(
        "projects",
        "202609061846-blank",
        "status: active\npath: \"\"\n",
    );
    let config = listing(&v, &[LISTED, "202609061846-blank"]);
    let ds = run(&v, &config);
    assert_eq!(codes(&ds), [Code::Mx408, Code::Mx408], "{ds:?}");
    assert!(ds[0].message.contains("no `path`"), "{}", ds[0].message);
    assert_eq!(ds[1].span, Some(Position::new(3, 3)));
}

#[test]
fn an_entry_naming_no_project_warns_mx409() {
    let v = Vault::new();
    v.note("projects", "202609061846-owner", "status: active\n");
    v.note(
        "plans",
        "202609061846-plan",
        "project: \"[[202609061846-owner]]\"\nstatus: open\n",
    );
    let config = listing(&v, &["202609061846-typo", "202609061846-plan"]);
    let ds = run(&v, &config);
    assert_eq!(codes(&ds), [Code::Mx409, Code::Mx409], "{ds:?}");
    assert!(ds.iter().all(|d| d.path == config.path));
    assert!(
        ds[0].message.contains("`202609061846-typo` names no note"),
        "{}",
        ds[0].message
    );
    assert!(
        ds[1].message.contains("`202609061846-plan` is a plan"),
        "{}",
        ds[1].message
    );
}

#[test]
fn an_entry_that_is_not_an_id_warns_mx410() {
    let v = Vault::new();
    let config = listing(&v, &["dotfiles"]);
    let ds = run(&v, &config);
    assert_eq!(codes(&ds), [Code::Mx410]);
    assert_eq!(ds[0].span, Some(Position::new(2, 3)));
    assert!(ds[0].message.contains("`dotfiles`"), "{}", ds[0].message);
}

#[test]
fn a_listed_project_whose_note_does_not_parse_is_not_judged() {
    // Its `path` cannot be read, so the entry can be neither stale nor right;
    // the note's own `MX001` is the finding.
    let v = Vault::new();
    v.write("projects", LISTED, "---\nstatus: [\n---\n");
    let config = listing(&v, &[LISTED]);
    assert_eq!(codes(&run(&v, &config)), [Code::Mx001]);
}

#[test]
fn a_home_relative_path_with_no_home_is_not_judged() {
    let v = Vault::new();
    v.note("projects", LISTED, "status: active\npath: ~/work\n");
    let config = listing(&v, &[LISTED]);
    assert_eq!(run(&v, &config), []);
}

#[test]
fn list_findings_follow_the_notes_in_entry_order() {
    let v = Vault::new();
    missing_project(&v, "202609061846-other");
    let config = listing(&v, &["x", "202609061846-typo"]);
    assert_eq!(
        codes(&run(&v, &config)),
        [Code::Mx403, Code::Mx410, Code::Mx409]
    );
}

#[test]
fn without_a_config_nothing_is_skipped() {
    let v = Vault::new();
    missing_project(&v, LISTED);
    let ds = check::root(v.root(), Env::default()).expect("check");
    assert_eq!(codes(&ds), [Code::Mx403]);
}

#[test]
fn check_path_honours_the_list_but_does_not_report_on_it() {
    let v = Vault::new();
    let p = missing_project(&v, LISTED);
    let config = listing(&v, &[LISTED, "x"]);
    assert_eq!(check::path(&p, v.root(), env(&config)).expect("check"), []);
}

#[test]
fn the_hook_honours_the_list() {
    let v = Vault::new();
    let p = missing_project(&v, LISTED);
    let payload = serde_json::json!({ "toolName": "write", "input": { "path": p } }).to_string();
    let config = listing(&v, &[LISTED]);
    assert_eq!(hook::respond_at(&payload, v.root(), env(&config)).0, None);
    let unlisted = Config::default();
    let out = hook::respond_at(&payload, v.root(), env(&unlisted)).0;
    assert!(out.is_some_and(|o| o.contains("MX403")));
}

#[test]
fn authoring_honours_the_list() {
    let v = Vault::new();
    let config = config_of(&v, "absent = [\"202609081102-gone\"]\n");
    let ctx = Ctx {
        root: v.root(),
        home: None,
        config: Some(&config),
        stamp: "202609081102",
    };
    let out = authoring::new(
        ctx,
        Kind::Project,
        "gone",
        NewArgs {
            path: Some("not-here"),
            ..NewArgs::default()
        },
    )
    .expect("new");
    assert_eq!(out.diagnostics, []);
}
