# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.1](https://github.com/mhalder/mnemex/compare/v0.11.0...v0.11.1) - 2026-12-31

### Fixed

- *(brief)* omit 'no path' from the header of a repo-only project

## [0.11.0](https://github.com/mhalder/mnemex/compare/v0.10.0...v0.11.0) - 2026-12-19

### Added

- *(hook)* add mnemex hook --pre, the pre-write check
- *(authoring)* refuse to write, move or delete a read-only memory
- *(spec)* add the optional memory field read-only, a boolean

### Fixed

- *(hook)* name a case-folded symlink by its own name
- *(hook)* judge case-folded memory by on-disk spelling
- *(hook)* judge each path as spelled, not only as resolved
- *(hook)* judge every link hop and the verbs' table in hook --pre
- *(authoring)* refuse a memory whose frontmatter cannot be read
- *(read-only)* a memory stating read-only twice is protected
- *(check)* MX111 accepts only a plain, untagged boolean scalar

## [0.10.0](https://github.com/mhalder/mnemex/compare/v0.9.1...v0.10.0) - 2026-12-15

### Added

- refuse a vault whose schema this mnemex does not support
- *(brief)* add via and slug to the JSON envelope
- *(brief)* add --mode subagent

### Changed

- *(brief)* skip dating notes when none is ranked by date
- [**breaking**] drop the extension verb and Claude Code support

### Fixed

- *(brief)* weigh every run of context bodies, and keep plan ids out of subagent dates
- *(complete)* offer nothing from a vault with an unsupported schema
- *(vault)* close three gaps in the schema guard
- *(brief)* count the contexts list and Next block against the budget

## [0.9.1](https://github.com/mhalder/mnemex/compare/v0.9.0...v0.9.1) - 2026-12-06

### Fixed

- read a remote section header in any case, as git does

## [0.9.0](https://github.com/mhalder/mnemex/compare/v0.8.0...v0.9.0) - 2026-11-29

### Added

- *(check)* let a machine list the projects it does not check out

## [0.8.0](https://github.com/mhalder/mnemex/compare/v0.7.0...v0.8.0) - 2026-11-28

### Added

- *(follow-ups)* keep item text multi-line, as written
- *(follow-ups)* list the follow-ups of a project's closed plans

### Fixed

- *(follow-ups)* never cut a blank line at the item's indent
- *(follow-ups)* let a blank line inside an item's block pass
- *(follow-ups)* end an item at a fence marker at column zero
- *(follow-ups)* keep a fenced block in an item, and count no empty bullet
- *(deps)* port jiff 1.0's renamed zoned types

## [0.7.0](https://github.com/mhalder/mnemex/compare/v0.6.2...v0.7.0) - 2026-11-14

### Added

- *(brief)* carry the rendered text in the json envelope

## [0.6.2](https://github.com/mhalder/mnemex/compare/v0.6.1...v0.6.2) - 2026-11-13

### Fixed

- *(hooks)* show the end-of-turn sweep as one line of counts

## [0.6.1](https://github.com/mhalder/mnemex/compare/v0.6.0...v0.6.1) - 2026-11-13

### Fixed

- *(brief)* count a lone step in the singular

## [0.6.0](https://github.com/mhalder/mnemex/compare/v0.5.0...v0.6.0) - 2026-11-05

### Added

- scope plans to one closable task with a follow-ups section

## [0.5.0](https://github.com/mhalder/mnemex/compare/v0.4.0...v0.5.0) - 2026-10-14

### Added

- *(list)* filter by tag with a repeatable --tag

### Changed

- [**breaking**] drop the skill verb and the embedded skill

## [0.4.0](https://github.com/mhalder/mnemex/compare/v0.3.0...v0.4.0) - 2026-10-09

### Added

- check Obsidian types.json against the schema ([#13](https://github.com/mhalder/mnemex/pull/13))

## [0.3.0](https://github.com/mhalder/mnemex/compare/v0.2.2...v0.3.0) - 2026-10-09

### Added

- rewrite the body links a rename moves ([#11](https://github.com/mhalder/mnemex/pull/11))

## [0.2.2](https://github.com/mhalder/mnemex/compare/v0.2.1...v0.2.2) - 2026-10-08

### Fixed

- default the vault to ~/mnemex/vault ([#8](https://github.com/mhalder/mnemex/pull/8))

## [0.2.1](https://github.com/mhalder/mnemex/compare/v0.2.0...v0.2.1) - 2026-10-07

### Fixed

- default the vault to ~/mnemex-vault

## [0.2.0](https://github.com/mhalder/mnemex/compare/v0.1.2...v0.2.0) - 2026-10-07

### Added

- slug hints on every id-taking verb, body-link reports on delete, and message repairs ([#5](https://github.com/mhalder/mnemex/pull/5))

## [0.1.2](https://github.com/mhalder/mnemex/compare/v0.1.1...v0.1.2) - 2026-10-07

### Fixed

- read MNEMEX_VAULT and default to ~/mnemex

## [0.1.1](https://github.com/mhalder/mnemex/compare/v0.1.0...v0.1.1) - 2026-10-07

### Fixed

- accept a schemeless host/path spelling for a ref

## [0.1.0] - 2026-10-06

### Added

- Initial release: author and validate notes in a governed markdown vault,
  with shell completion, an embedded agent skill, and Pi/Claude write hooks.
