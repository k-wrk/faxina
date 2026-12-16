# faxina

A terminal UI for **safe project cleanup**. `faxina` scans folders for projects, inspects their git state, and moves selected projects to the system trash — pushing commits and verifying the remote first when needed.

> **Destructive tool by nature.** It never runs `rm -rf`, never force-pushes, and never deletes anything without a review screen and typing `DELETE`. Re-read the [Safety guarantees](#safety-guarantees) before using it on important folders.

## Features

- **Home screen** with a short animated logo, **How it works** documentation and folder picker (`~` and `Tab` completion).
- **Project discovery** by `.git` or common project markers (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, etc.).
- **Git state classification**: `SYNCED`, `AHEAD`, `DIRTY`, `NO_GIT`, plus blocked states (`NO_REMOTE`, `NO_UPSTREAM`, `DIVERGED`, `BEHIND`, `STASHED`, `DETACHED`, `ERROR`).
- **Verified push-then-trash** for branches ahead of upstream: explicit refspec push (no force), SHA verification with `git ls-remote`, clean-tree revalidation, then move to trash.
- **Blocked items never touch disk**: dirty trees and other risky states are listed in a pending-actions report with `git status` and suggested commands.
- **System trash only** (via the `trash` crate), with guards against deleting `/`, home, ancestors, symlinks or paths outside configured roots.
- **Catppuccin Mocha** TUI with sortable table (size / updated / name / state), filters, search, selectable bulk actions, review, confirmation modal, progress and results screens.
- **Reports and audit log** written on every execution.

## Requirements

- Rust toolchain (stable) to build.
- `git` available in `PATH` for git inspection and push.
- Tested on macOS; the CI runs tests on macOS and Linux. Windows should work (system trash via `trash`), but is not tested.

## Installation

### Homebrew (macOS)

```bash
brew tap k-wrk/tap
brew install --formula k-wrk/tap/faxina
```

Using `--formula k-wrk/tap/faxina` explicitly avoids ambiguity with similarly named formulas/casks in other taps.

### From source

```bash
# from the repository
cargo install --path .

# or build a release binary at target/release/faxina
cargo build --release
```

## Usage

```bash
faxina                     # opens the Home screen (default target: ~/Project, or cwd if missing)
faxina .                   # scans the given folder immediately
faxina ~/Projects          # scans the given folder immediately
faxina --root ~/Project --root ~/work
faxina --depth 6           # max discovery depth (default: 4)
faxina scan                # headless table (no TUI)
faxina scan --json         # JSON output
faxina scan . --json       # subcommands also accept PATH
```

The default target is `~/Project` when it exists, otherwise the current directory. Passing a folder (`faxina .`) or `--root DIR` skips the Home screen and starts scanning right away. On the Home screen, press `c` (or **Choose folder…**) to change the target.

### States

| Badge | Meaning | Action |
| --- | --- | --- |
| `✓ SYNCED` | Clean working tree, branch in sync with upstream | Move to trash |
| `↑ AHEAD n` | Clean working tree, `n` commits ahead of upstream | Push, verify remote SHA, revalidate, move to trash |
| `⚠ DIRTY n` | Uncommitted, staged or untracked changes | Blocked; listed in pending report |
| `✗ NO_GIT` | Not a git repository | Blocked by default; `x` enables an explicit override |
| `✗ NO_REMOTE` | No git remote configured | Blocked |
| `✗ NO_UPSTREAM` | Current branch has no upstream | Blocked |
| `✗ DIVERGED` | Branch has both ahead and behind commits | Blocked |
| `✗ BEHIND n` | Branch only behind upstream | Blocked |
| `✗ STASHED n` | Local stashes exist | Blocked |
| `✗ DETACHED` | Detached HEAD | Blocked |
| `✗ ERROR` | Git inspection failed | Blocked |

### Keys

**Home**

| Key | Action |
| --- | --- |
| `↑`/`↓` or `j`/`k` | Navigate menu |
| `Enter` | Select |
| `c` | Choose target folder (prompt supports `~` and `Tab` completion) |
| `?` | Open documentation |
| `q` | Quit |

**Project list**

| Key | Action |
| --- | --- |
| `↑`/`↓` or `j`/`k`, `g`/`G`, `PgUp`/`PgDn` | Move cursor |
| `space` | Mark/unmark project |
| `S` or `a` | Select all ready (SYNCED/AHEAD) visible projects |
| `c` | Clear selection |
| `x` | Toggle explicit override for a `NO_GIT` item |
| `/` | Search |
| `f` | Cycle filter (`all`, `synced`, `ahead`, `dirty`, `blocked`, `no git`) |
| `o` / `O` | Cycle sort key / reverse sort direction |
| `Enter` | Open review (dry-run) |
| `r` | Rescan |
| `?` | Documentation |
| `q` | Quit |
| `Esc` | Clear search, then reset filter |

**Review → Confirm → Results**

- Review: `j`/`k` scroll, `Enter` continue, `Esc` back.
- Confirm: type `DELETE` (uppercase) and press `Enter`; `Backspace` erases; `Esc` goes back.
- Results: `j`/`k` scroll, `r` rescan, `q` quit.

**Documentation**: `j`/`k` scroll, `PgUp`/`PgDn` page, `g`/`G` top/bottom, `Esc` back.

## How it works

```
HOME -> SCAN -> SELECT -> REVIEW (dry-run) -> CONFIRM (type DELETE) -> EXECUTE -> RESULTS
```

For each selected project:

1. `SYNCED` → state is revalidated, then the project is moved to the OS trash.
2. `AHEAD` → push is executed with `git push <remote> refs/heads/<branch>:<merge_ref>` (no force, `GIT_TERMINAL_PROMPT=0`, 180s timeout), then `git ls-remote` must report the same SHA as local `HEAD`; the repository is revalidated as clean/synced and only then moved to trash.
3. `NO_GIT` with explicit override → revalidated as still not a git repo, then moved to trash.
4. Any failure or state change since the scan aborts that project's deletion; it is reported and never deleted.

## Safety guarantees

- No deletion without the review screen and typing `DELETE`.
- Push is explicit and never forced; timeout-bounded; no interactive credential prompts.
- Remote SHA is verified against local `HEAD` before deletion.
- Repository state is rechecked right before trashing (TOCTOU protection).
- Dirty trees, local stashes, missing remote/upstream, diverged/behind branches and detached HEAD are blocked.
- `NO_GIT` folders require an explicit per-item override.
- Everything goes to the operating system trash, never `rm -rf`.
- Trash guards refuse `/`, home/ancestors of home, symlinks, non-directories and paths outside configured roots.
- Every execution writes reports and append-only JSONL audit entries.

## Sorting and update time

`UPDATED` is the time since the most recent file modification in the project, ignoring `.git` and common artifact/dependency folders (`node_modules`, `target`, `dist`, `build`, `vendor`, `Pods`, `DerivedData`, `__pycache__`, `venv`, `.venv`, `.next`, `.nuxt`, `.gradle`, `.dart_tool`, `.idea`, `.vscode`).

`o` cycles `size -> updated -> name -> state`; `O` reverses the current direction. Defaults: size (largest first), updated (oldest first), name (A-Z), state (ready first).

## Reports and audit

- `~/.faxina/reports/execution-<timestamp>.md` — actions executed and results.
- `~/.faxina/reports/pending-<timestamp>.md` — blocked or failed projects with current `git status` and suggested commands.
- `~/.faxina/audit.jsonl` — append-only audit log of every outcome.
- Set `FAXINA_HOME=/some/dir` to override the `~/.faxina` base directory.

## Limitations

- Only the current branch is inspected/pushed. Other local branches and tags are not checked.
- Branches must have an upstream configured; `NO_UPSTREAM` is blocked and the pending report suggests `git push -u origin <branch>`.
- Untracked files are reported as `DIRTY`, so they must be committed or removed manually before deletion.
- Discovery only reports directories that contain `.git` or a known project marker, up to `--depth` levels (default 4).
- SSH passphrase prompts cannot be answered while the TUI is running; make sure your SSH agent/credentials are ready before pushing.

## Development

```bash
cargo run
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The test suite uses temporary git repositories and local bare remotes; it never pushes to real remotes. The ignored test below moves a temporary directory to the real system trash and can be run explicitly:

```bash
cargo test --test git_flow -- --ignored
```

## License

MIT — see [LICENSE](LICENSE).
