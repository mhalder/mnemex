---
name: mnemex
description: Record and query notes in the governed markdown vault with mnemex. Use for every write into the vault, and to navigate it.
---

# mnemex

`mnemex schema` is the schema — kinds, fields, closed enums, defaults, and body
scaffolds. `<verb> --help` is the surface. Never restate either, and never grep
the vault: `mnemex show`, `mnemex list --project`, `mnemex list --tag` (notes
carrying every given tag), `mnemex project --for`, and `mnemex brief --for`
answer from outside. `mnemex resolve <id>`
finds one note by id and prints `kind: title`, then its path on the next line;
`mnemex resolve <id> --json | jq -r .note.path` gives the path alone. Read the
body from there.

## Workflow

1. Read the scaffold for the kind from `mnemex schema`, then
   `mnemex new <kind> <title> --project <id>`.
2. Edit the body below the frontmatter fence with the editing tools.
3. Run `mnemex check` before finishing. `mnemex set <plan> status done`
   closes a plan.

Where Pi offers a `vault` tool, its `bash` mounts the vault read-only, so run
the authoring verbs (`new`, `set`, `rename`, `delete`, `adopt`) as
`vault({ kind: "mnemex", args: [...] })` and vault git sync (`add`, `commit`,
`pull --rebase`, `push`, `fetch`) as `vault({ kind: "git", args: [...] })`.
Queries (`show`, `list`, `resolve`, `check`, `project`, `brief`,
`follow-ups`) work through either. Body edits stay with `read`, `edit` and
`write`.

## What belongs in a note

Admit a note only when one of three rules says so:

- **the repo knows it** — nothing a fresh clone plus `git log` can tell goes
  into a note.
- **the README says it** — a project body holds purpose and boundaries only.
- **the ADR decides it** — if violating it later would be a bug, it is an ADR;
  otherwise it is text in a plan.

A replaced ADR is set `deprecated`; the replacing ADR links it in its Context.

A plan is one task a few sessions can close, usually one change or merge
request. Work beyond its goal is a plain bullet under the follow-ups
heading, never a box, since the scaffold's box is a step. A bullet opens
with a short imperative summary and holds that work alone: no history, no
scope fence (Goal or the body owns it), no pending step toward the goal. Mint
it as its own plan only when its work starts, then delete the bullet — the
new plan links where it came from — and delete one that is dropped. Close a
plan once its goal is met, follow-ups and all: a done plan leaves the brief and
is read only on demand. A plan that cannot close is too big, so split it.
`mnemex follow-ups` lists a project's closed-plan bullets.

A plan may record its decisions under a `## Decisions` heading, each with
its reason, but only choices that end with the task. One that must outlive
the task leaves the plan before it closes: to the repo when the repo keeps
such decisions (its docs, its own ADRs), otherwise to an ADR.

## Conventions

- Titles under eight words.
- A note that records a tracker item carries that item's URL as a ref — `--ref`
  on the mint, `mnemex set <id> refs <url>...` later. Paste any spelling; the
  tool normalises it.
- `mnemex set` on a list field replaces the whole list: give it every value,
  old and new.

## Hard rules

- Never hand-edit frontmatter.
- Never write into the vault from the shell.
- Never remove a field to silence a diagnostic.
- Authoring verbs one at a time.
- With a `vault` tool present, authoring verbs and vault git go through it,
  never `bash`.
- A memory marked `read-only` is read and cited, never edited, renamed,
  deleted or unprotected: ask the owner. `mnemex set <memory> read-only true`
  protects one.

## Updating

This skill is one file in the tool's repository. The skills CLI installs it
(`skills add mhalder/mnemex -g -a pi -y`) and `skills update`
refreshes it from the repository's default branch.

## Exit codes

`0` clean; `1` errors present or a query that found nothing; `2` a refused
verb, usage error, or I/O failure. A refused verb names the alternative in its
message.
