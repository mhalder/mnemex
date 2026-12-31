//! `mnemex brief` — the one command a session runs at start.
//!
//! It reads a project, its spokes, and each note's last-change date, and prints
//! the project body plus the open work, under an output budget. The one `git`
//! spawn in the tool happens here: a single `git log` over the whole vault, used
//! only to rank notes by recency.

use core::fmt::Write as _;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::index::Index;
use crate::kind::Kind;
use crate::markdown::{self, Fences};
use crate::query::{NoteObject, UNTITLED};

/// How many bytes of output `brief` will produce.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Budget {
    /// The limit.
    pub limit: usize,
    /// How many were used.
    pub used: usize,
}

/// Step counts of a plan body.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Steps {
    /// Lines matching `^\s*- \[ \]`.
    pub open: usize,
    /// Open plus lines matching `^\s*- \[[xX]\]`.
    pub total: usize,
}

/// Follow-ups across a project's closed plans.
///
/// The brief carries this count and nothing else: a closed plan's item text is
/// read on demand with `follow-ups`, never injected into a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FollowUps {
    /// Every bullet of every closed plan.
    pub items: usize,
    /// Closed plans carrying at least one.
    pub plans: usize,
}

/// One spoke of the project, read for the brief.
#[derive(Clone, Debug)]
pub struct Spoke {
    /// The note.
    pub note: NoteObject,
    /// Its last-change date, `YYYY-MM-DD`.
    pub changed: String,
    /// Step counts, for a plan.
    pub steps: Option<Steps>,
    /// Its body below the heading, for a context.
    pub body: String,
    /// Whether the context's body fit under the budget.
    pub body_included: bool,
}

/// What `brief` found.
#[derive(Clone, Debug)]
pub struct Brief {
    /// The owning project.
    pub project: NoteObject,
    /// How the project was found to own the directory: `"path"` or `"repo"`.
    pub via: &'static str,
    /// The project's body below its heading.
    pub project_body: String,
    /// Last-change date of every spoke, by id.
    pub changed: BTreeMap<String, String>,
    /// Open plans, in id order.
    pub plans: Vec<Spoke>,
    /// Memories, newest first.
    pub memories: Vec<Spoke>,
    /// ADRs: accepted, then proposed, then deprecated; id order within.
    pub adrs: Vec<Spoke>,
    /// Contexts, newest first.
    pub contexts: Vec<Spoke>,
    /// The `Next` block.
    pub next: Vec<String>,
    /// Follow-ups across the closed plans.
    pub follow_ups: FollowUps,
    /// The budget and what was used.
    pub budget: Budget,
    /// The rendered human output.
    pub human: String,
}

/// Who the brief is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// A session that owns the work: every section.
    #[default]
    Full,
    /// A subagent briefed by an orchestrator that owns the plans: no open
    /// plans, follow-ups or `Next`.
    Subagent,
}

/// By hand rather than derived, so `--help` lists the values on one line
/// instead of a paragraph per variant.
impl clap::ValueEnum for Mode {
    fn value_variants<'a>() -> &'a [Self] {
        &[Mode::Full, Mode::Subagent]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        Some(clap::builder::PossibleValue::new(match self {
            Mode::Full => "full",
            Mode::Subagent => "subagent",
        }))
    }
}

/// What a context's list line ends with when its body is over budget.
const OMITTED: &str = " (body omitted, over budget)";

/// The `brief` output budget default, in bytes.
pub const DEFAULT_BUDGET: usize = 16384;

/// Build a brief in `mode` for the project that owns `dir`.
///
/// # Errors
/// Reports a vault that cannot be read, or a directory no project owns.
pub fn run(
    root: &Path,
    dir: &Path,
    home: Option<&Path>,
    budget: usize,
    mode: Mode,
) -> Result<Brief> {
    let (project, via) = owner(root, dir, home)?;
    build(root, project, via, budget, mode)
}

/// The project that owns `dir`, refusing as every project-scoped verb does.
///
/// # Errors
/// Reports a vault that cannot be read, or a directory no project owns.
pub fn project_at(root: &Path, dir: &Path, home: Option<&Path>) -> Result<NoteObject> {
    owner(root, dir, home).map(|(project, _)| project)
}

/// [`project_at`], with how the project was found: `"path"` or `"repo"`.
fn owner(root: &Path, dir: &Path, home: Option<&Path>) -> Result<(NoteObject, &'static str)> {
    let answer = crate::query::project(root, dir, home)?;
    let Some(project) = answer.note else {
        let message = answer
            .issue
            .or_else(|| {
                (!answer.candidates.is_empty()).then(|| {
                    let ids = answer
                        .candidates
                        .iter()
                        .map(|n| n.id.clone())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("more than one project owns `{}`: {ids}", dir.display())
                })
            })
            .unwrap_or_else(|| format!("no project owns `{}`", dir.display()));
        return Err(Error::NoProjectOwns(message));
    };
    Ok((project, answer.via.unwrap_or_default()))
}

/// Build the brief from an already-resolved project.
fn build(
    root: &Path,
    project: NoteObject,
    via: &'static str,
    budget: usize,
    mode: Mode,
) -> Result<Brief> {
    let mut spokes = read_spokes(root, &project.id)?;

    let project_body = read_body(&project.path);
    // Only memories and contexts are ranked by date, so without either the
    // vault walk and its `git log` are skipped.
    let ranked = spokes
        .iter()
        .any(|s| matches!(s.note.kind, Kind::Memory | Kind::Context));
    let changed_dates = if ranked {
        last_change_dates(root)?
    } else {
        BTreeMap::new()
    };
    for spoke in &mut spokes {
        spoke.changed = changed_dates
            .get(&spoke.note.path)
            .cloned()
            .unwrap_or_default();
    }

    // A subagent's plan is its orchestrator's, so its brief carries none.
    let full = mode == Mode::Full;
    let mut plans: Vec<Spoke> = spokes
        .iter()
        .filter(|s| full && s.note.kind == Kind::Plan && status_of(s) != Some("done"))
        .cloned()
        .collect();
    plans.sort_by(|a, b| a.note.id.cmp(&b.note.id));

    let mut memories: Vec<Spoke> = spokes
        .iter()
        .filter(|s| s.note.kind == Kind::Memory)
        .cloned()
        .collect();
    sort_newest(&mut memories);

    let mut adrs: Vec<Spoke> = spokes
        .iter()
        .filter(|s| s.note.kind == Kind::Adr)
        .cloned()
        .collect();
    adrs.sort_by(|a, b| {
        adr_rank(status_of(a))
            .cmp(&adr_rank(status_of(b)))
            .then_with(|| a.note.id.cmp(&b.note.id))
    });

    let mut contexts: Vec<Spoke> = spokes
        .iter()
        .filter(|s| s.note.kind == Kind::Context)
        .cloned()
        .collect();
    sort_newest(&mut contexts);

    let next = next_lines(&plans);
    let follow_ups = if full {
        count_follow_ups(&spokes)
    } else {
        FollowUps::default()
    };

    // Nor does a subagent's brief name a plan through its dates.
    let changed: BTreeMap<String, String> = spokes
        .iter()
        .filter(|s| full || s.note.kind != Kind::Plan)
        .map(|s| (s.note.id.clone(), s.changed.clone()))
        .collect();

    // Decide which context bodies fit, then render once. The prefix, the
    // contexts list and `Next` are always emitted, so they are paid for first.
    let prefix = prefix_text(
        &project,
        &project_body,
        full.then_some((plans.as_slice(), follow_ups)),
        &memories,
        &adrs,
    );
    fit_bodies(
        prefix.len() + render_tail(String::new(), &contexts, &next).len(),
        &mut contexts,
        budget,
    );
    let human = render_tail(prefix, &contexts, &next);

    Ok(Brief {
        project,
        via,
        project_body,
        changed,
        plans,
        memories,
        adrs,
        contexts,
        next,
        follow_ups,
        budget: Budget {
            limit: budget,
            used: human.len(),
        },
        human,
    })
}

/// Every spoke of `project`, read for the brief and not yet dated.
fn read_spokes(root: &Path, project: &str) -> Result<Vec<Spoke>> {
    let index = Index::build(root)?;
    Ok(index
        .spokes_of(project)
        .into_iter()
        .map(|n| {
            let (title, fields, body) = read_spoke(&n.path, n.kind);
            Spoke {
                note: NoteObject {
                    id: n.id.clone(),
                    kind: n.kind,
                    path: n.path.clone(),
                    title,
                    fields,
                },
                changed: String::new(),
                steps: (n.kind == Kind::Plan).then(|| count_steps(&body)),
                body,
                body_included: false,
            }
        })
        .collect())
}

/// Mark the context bodies that fit under `budget`: the longest run of them,
/// newest first, whose output stays within it. `fixed` is the output with
/// every body omitted; including a body adds its section and drops its line's
/// omission suffix. A heading-only section is shorter than that suffix, so the
/// size is not monotonic in the run's length and every run is weighed.
fn fit_bodies(fixed: usize, contexts: &mut [Spoke], budget: usize) {
    let mut size = fixed;
    let mut fits = 0;
    for (i, c) in contexts.iter().enumerate() {
        // `size` holds this context's omitted line, suffix included.
        size = size + context_section(c).len() - OMITTED.len();
        if size <= budget {
            fits = i + 1;
        }
    }
    for c in &mut contexts[..fits] {
        c.body_included = true;
    }
}

/// Read a spoke's title, fields and body below its heading.
pub(crate) fn read_spoke(
    path: &Path,
    kind: Kind,
) -> (String, Option<Vec<crate::frontmatter::Field>>, String) {
    let Ok(src) = std::fs::read_to_string(path) else {
        return (UNTITLED.to_owned(), None, String::new());
    };
    let body = crate::frontmatter::body_after_block(&src);
    let title = markdown::first_heading(body.lines()).unwrap_or_else(|| UNTITLED.to_owned());
    let fields = crate::frontmatter::parse(&src)
        .ok()
        .map(|doc| crate::query::canonical_fields(kind, &doc));
    (title, fields, body_below_heading(body))
}

/// The body of a note below its first `# ` heading, verbatim otherwise.
fn read_body(path: &Path) -> String {
    let Ok(src) = std::fs::read_to_string(path) else {
        return String::new();
    };
    body_below_heading(crate::frontmatter::body_after_block(&src))
}

/// Drop the first `# ` heading line of a body, so a project's body is shown
/// without restating its title.
fn body_below_heading(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut fences = Fences::default();
    let mut removed = false;
    for line in body.split_inclusive('\n') {
        if fences.is_prose(line) && !removed && markdown::heading(line).is_some() {
            removed = true;
            continue;
        }
        out.push_str(line);
    }
    out
}

/// Count open and total step lines of a plan body.
fn count_steps(body: &str) -> Steps {
    let mut steps = Steps::default();
    for line in body.lines() {
        let line = line.trim_start();
        if line.starts_with("- [ ]") {
            steps.open += 1;
            steps.total += 1;
        } else if line.starts_with("- [x]") || line.starts_with("- [X]") {
            steps.total += 1;
        }
    }
    steps
}

/// Count the follow-up items of the closed plans, and the plans carrying them.
fn count_follow_ups(spokes: &[Spoke]) -> FollowUps {
    let mut counts = FollowUps::default();
    for spoke in spokes {
        if spoke.note.kind != Kind::Plan || status_of(spoke) != Some("done") {
            continue;
        }
        let items = crate::followups::items(&spoke.body).len();
        if items > 0 {
            counts.items += items;
            counts.plans += 1;
        }
    }
    counts
}

/// A note's `status` scalar.
fn status_of(spoke: &Spoke) -> Option<&str> {
    spoke
        .note
        .fields
        .as_ref()?
        .iter()
        .find(|f| f.key == "status")
        .and_then(|f| f.value.as_scalar())
}

/// The ADR ordering: accepted first, then proposed, deprecated last.
fn adr_rank(status: Option<&str>) -> u8 {
    match status {
        Some("accepted") => 0,
        Some("deprecated") => 2,
        _ => 1,
    }
}

/// Sort newest first by `changed`, ties broken by id.
fn sort_newest(spokes: &mut [Spoke]) {
    spokes.sort_by(|a, b| {
        b.changed
            .cmp(&a.changed)
            .then_with(|| a.note.id.cmp(&b.note.id))
    });
}

/// The `Next` block: which plans to read, and which to close.
fn next_lines(plans: &[Spoke]) -> Vec<String> {
    let mut out = vec![];
    let mut stale = 0usize;
    for plan in plans {
        let open = plan.steps.map_or(0, |s| s.open);
        if open > 0 {
            out.push(format!(
                "read plans/{}.md before starting: {open} open {}",
                plan.note.id,
                crate::report::plural(open, "step")
            ));
        } else {
            stale += 1;
        }
    }
    if stale > 0 {
        out.push(if stale == 1 {
            "1 plan has no open steps: set it done".to_owned()
        } else {
            format!("{stale} plans have no open steps: set them done")
        });
    }
    out
}

/// The sections that are always emitted, before the budget cuts in: the
/// header, the project body, open plans and their follow-up count when `plans`
/// is given, memories, and ADRs.
fn prefix_text(
    project: &NoteObject,
    project_body: &str,
    plans: Option<(&[Spoke], FollowUps)>,
    memories: &[Spoke],
    adrs: &[Spoke],
) -> String {
    // A blank scalar reads as absent, as it does when the project is resolved.
    let field = |key: &str| {
        project
            .fields
            .as_ref()
            .and_then(|fs| fs.iter().find(|f| f.key == key))
            .and_then(|f| f.value.as_scalar())
            .filter(|v| !v.trim().is_empty())
    };

    let mut out = String::new();
    let _ = writeln!(out, "# mnemex project: {}", project.title);
    // A repo-only project, found by its checkout, has no path worth naming.
    match (field("path"), field("repo")) {
        (None, Some(repo)) => {
            let _ = writeln!(out, "{} · {repo}", project.id);
        }
        (path, repo) => {
            let path = path.unwrap_or("no path");
            let repo = repo.unwrap_or("no repo");
            let _ = writeln!(out, "{} · {path} · {repo}", project.id);
        }
    }
    out.push('\n');
    out.push_str(project_body);
    if !project_body.ends_with('\n') {
        out.push('\n');
    }

    if let Some((plans, follow_ups)) = plans {
        plans_section(&mut out, plans, follow_ups);
    }

    out.push_str("\n## Memories\n");
    for m in memories {
        let _ = writeln!(out, "- {} {} — {}", m.changed, m.note.id, m.note.title);
    }

    out.push_str("\n## ADRs\n");
    for a in adrs {
        let status = status_of(a).unwrap_or("");
        let _ = writeln!(out, "- {} — {} ({status})", a.note.id, a.note.title);
    }

    out
}

/// The `Open plans` section and the follow-up count that closes it.
fn plans_section(out: &mut String, plans: &[Spoke], follow_ups: FollowUps) {
    out.push_str("\n## Open plans\n");
    for plan in plans {
        let steps = plan.steps.unwrap_or_default();
        let mut line = format!(
            "- {} — {} ({} of {} {} open)",
            plan.note.id,
            plan.note.title,
            steps.open,
            steps.total,
            crate::report::plural(steps.total, "step")
        );
        for r in refs_of(&plan.note) {
            let _ = write!(line, " · {r}");
        }
        let _ = writeln!(out, "{line}");
    }
    // One fact, and no command: naming one here would invite a session to run
    // it at start, which would inject the items after all.
    if follow_ups.items > 0 {
        let _ = writeln!(
            out,
            "Follow-ups: {} in {} closed {}.",
            follow_ups.items,
            follow_ups.plans,
            crate::report::plural(follow_ups.plans, "plan")
        );
    }
}

/// Append the contexts list, the fitting context bodies, and `Next` to a
/// rendered prefix.
fn render_tail(mut out: String, contexts: &[Spoke], next: &[String]) -> String {
    out.push_str("\n## Contexts\n");
    for c in contexts {
        let suffix = if c.body_included { "" } else { OMITTED };
        let _ = writeln!(out, "- {} — {}{}", c.note.id, c.note.title, suffix);
    }
    for c in contexts {
        if c.body_included {
            out.push_str(&context_section(c));
        }
    }
    if !next.is_empty() {
        out.push_str("\n## Next\n");
        for line in next {
            let _ = writeln!(out, "- {line}");
        }
    }
    out
}

/// A context's body section, as it would be appended.
fn context_section(c: &Spoke) -> String {
    let mut out = format!("\n## Context: {}\n", c.note.title);
    out.push_str(&c.body);
    if !c.body.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// A note's `refs` entries, in order.
fn refs_of(note: &NoteObject) -> Vec<&str> {
    note.fields
        .as_ref()
        .and_then(|fs| fs.iter().find(|f| f.key == "refs"))
        .and_then(|f| f.value.as_list())
        .map(|items| items.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

/// The last-change date of every governed note: from one `git log` when the
/// vault is a git repository, else file mtime.
pub(crate) fn last_change_dates(root: &Path) -> Result<BTreeMap<PathBuf, String>> {
    let git = if root.join(".git").exists() {
        git_dates(root)
    } else {
        None
    };
    let mut out = BTreeMap::new();
    for file in crate::vault::governed_files(root)? {
        let date = git
            .as_ref()
            .and_then(|map| map.get(&file.path).cloned())
            .or_else(|| mtime_date(&file.path));
        out.insert(file.path, date.unwrap_or_default());
    }
    Ok(out)
}

/// Run `git log` once over the vault, mapping each path to its latest commit
/// date.
fn git_dates(root: &Path) -> Option<BTreeMap<PathBuf, String>> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["log", "--format=%ad", "--date=short", "--name-only"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut map = BTreeMap::new();
    let mut current = String::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if is_short_date(line) {
            current.clear();
            current.push_str(line);
        } else {
            let path = root.join(line);
            map.entry(path).or_insert_with(|| current.clone());
        }
    }
    Some(map)
}

/// Whether `s` is `YYYY-MM-DD`.
fn is_short_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// A file's modification time as `YYYY-MM-DD`, in local time.
fn mtime_date(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let timestamp = jiff::Timestamp::try_from(modified).ok()?;
    let zoned = timestamp.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(zoned.strftime("%Y-%m-%d").to_string())
}

// --- JSON ---------------------------------------------------------------

#[derive(Serialize)]
struct StepsJson {
    open: usize,
    total: usize,
}

#[derive(Serialize)]
struct PlanJson<'a> {
    #[serde(flatten)]
    note: crate::report::NoteJson<'a>,
    steps: StepsJson,
}

#[derive(Serialize)]
struct ContextJson<'a> {
    #[serde(flatten)]
    note: crate::report::NoteJson<'a>,
    body_included: bool,
}

#[derive(Serialize)]
struct BriefJson<'a> {
    version: u32,
    project: crate::report::NoteJson<'a>,
    /// The project's id without its stamp.
    slug: &'a str,
    /// How the project was found: `"path"` or `"repo"`.
    via: &'a str,
    changed: BTreeMap<String, String>,
    plans: Vec<PlanJson<'a>>,
    memories: Vec<crate::report::NoteJson<'a>>,
    adrs: Vec<crate::report::NoteJson<'a>>,
    contexts: Vec<ContextJson<'a>>,
    next: Vec<String>,
    follow_ups: FollowUps,
    budget: Budget,
    /// The human output of this same run, so a reader that injects the text
    /// and shows the lists needs one run, not two that can disagree.
    text: &'a str,
}

/// The `brief --json` envelope.
#[must_use]
pub fn json(brief: &Brief) -> String {
    crate::report::envelope(&BriefJson {
        version: crate::report::VERSION,
        project: (&brief.project).into(),
        slug: crate::id::slug(&brief.project.id).unwrap_or(&brief.project.id),
        via: brief.via,
        changed: brief.changed.clone(),
        plans: brief
            .plans
            .iter()
            .map(|s| PlanJson {
                note: (&s.note).into(),
                steps: StepsJson {
                    open: s.steps.unwrap_or_default().open,
                    total: s.steps.unwrap_or_default().total,
                },
            })
            .collect(),
        memories: brief.memories.iter().map(|s| (&s.note).into()).collect(),
        adrs: brief.adrs.iter().map(|s| (&s.note).into()).collect(),
        contexts: brief
            .contexts
            .iter()
            .map(|s| ContextJson {
                note: (&s.note).into(),
                body_included: s.body_included,
            })
            .collect(),
        next: brief.next.clone(),
        follow_ups: brief.follow_ups,
        budget: brief.budget,
        text: &brief.human,
    })
}
