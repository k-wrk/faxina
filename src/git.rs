use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::model::GitState;
use crate::util::short_sha;

struct CmdOutput {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn run_git(dir: &Path, args: &[&str]) -> CmdOutput {
    match Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => CmdOutput {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(err) => CmdOutput {
            ok: false,
            stdout: String::new(),
            stderr: format!("failed to run git: {err}"),
        },
    }
}

fn run_git_timeout(dir: &Path, args: &[&str], timeout: Duration) -> CmdOutput {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return CmdOutput {
                ok: false,
                stdout: String::new(),
                stderr: format!("failed to run git: {err}"),
            }
        }
    };
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(80));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();

    match status {
        Some(status) => CmdOutput {
            ok: status.success(),
            stdout,
            stderr,
        },
        None => CmdOutput {
            ok: false,
            stdout,
            stderr: format!(
                "{}timed out after {}s",
                if stderr.trim().is_empty() { "" } else { " " },
                timeout.as_secs()
            ),
        },
    }
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_string()
}

fn detail(out: &CmdOutput) -> String {
    let line = first_line(&out.stderr);
    if !line.is_empty() {
        return line;
    }
    let line = first_line(&out.stdout);
    if !line.is_empty() {
        return line;
    }
    "no git output".to_string()
}

fn upstream_config(dir: &Path, branch: &str) -> Result<(String, String), String> {
    let remote = run_git(
        dir,
        &["config", "--get", &format!("branch.{branch}.remote")],
    );
    let merge = run_git(dir, &["config", "--get", &format!("branch.{branch}.merge")]);
    if !remote.ok || !merge.ok {
        return Err("no upstream configured".to_string());
    }
    let remote = remote.stdout.trim().to_string();
    let merge_ref = merge.stdout.trim().to_string();
    if remote.is_empty() || remote == "." || merge_ref.is_empty() {
        return Err("no upstream configured".to_string());
    }
    Ok((remote, merge_ref))
}

pub fn preflight(dir: &Path) -> GitState {
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());

    let top = run_git(&dir, &["rev-parse", "--show-toplevel"]);
    if !top.ok {
        return GitState::NoGit;
    }
    let top_path = PathBuf::from(top.stdout.trim());
    let top_canon = fs::canonicalize(&top_path).unwrap_or(top_path);
    if top_canon != dir {
        return GitState::NoGit;
    }

    let branch_out = run_git(&dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if !branch_out.ok {
        let head = run_git(&dir, &["rev-parse", "--verify", "HEAD"]);
        if head.ok {
            return GitState::Detached;
        }
        return GitState::Error {
            message: "could not determine current branch".to_string(),
        };
    }
    let branch = branch_out.stdout.trim().to_string();

    let status = run_git(&dir, &["status", "--porcelain"]);
    if !status.ok {
        return GitState::Error {
            message: format!("git status failed: {}", detail(&status)),
        };
    }
    let changes = status
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    if changes > 0 {
        return GitState::Dirty {
            branch: Some(branch),
            changes,
        };
    }

    let stash = run_git(&dir, &["stash", "list", "--format=%gd"]);
    if stash.ok {
        let count = stash
            .stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count();
        if count > 0 {
            return GitState::Stashed { branch, count };
        }
    }

    let remotes = run_git(&dir, &["remote"]);
    if !remotes.ok || remotes.stdout.lines().all(|line| line.trim().is_empty()) {
        return GitState::NoRemote { branch };
    }

    let (remote, merge_ref) = match upstream_config(&dir, &branch) {
        Ok(pair) => pair,
        Err(_) => return GitState::NoUpstream { branch },
    };
    let upstream_short = merge_ref
        .strip_prefix("refs/heads/")
        .unwrap_or(&merge_ref)
        .to_string();
    let upstream_name = format!("{remote}/{upstream_short}");

    let counts = run_git(
        &dir,
        &["rev-list", "--left-right", "--count", "@{u}...HEAD"],
    );
    if !counts.ok {
        return GitState::Error {
            message: format!("git rev-list failed: {}", detail(&counts)),
        };
    }
    let nums: Vec<usize> = counts
        .stdout
        .split_whitespace()
        .filter_map(|v| v.parse::<usize>().ok())
        .collect();
    if nums.len() != 2 {
        return GitState::Error {
            message: "unexpected git rev-list output".to_string(),
        };
    }
    let (behind, ahead) = (nums[0], nums[1]);

    if ahead > 0 && behind > 0 {
        return GitState::Diverged {
            branch,
            ahead,
            behind,
        };
    }
    if ahead == 0 && behind > 0 {
        return GitState::Behind { branch, behind };
    }
    if ahead == 0 {
        return GitState::Synced {
            branch,
            remote: upstream_name,
        };
    }

    let log = run_git(&dir, &["log", "--oneline", "-n", "8", "@{u}..HEAD"]);
    let commits = if log.ok {
        log.stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToString::to_string)
            .collect()
    } else {
        Vec::new()
    };

    GitState::Ahead {
        branch,
        remote: upstream_name,
        ahead,
        commits,
    }
}

pub struct PushOutcome {
    pub branch: String,
    pub remote: String,
    pub branch_ref: String,
    pub sha: String,
}

pub fn push_and_verify(dir: &Path) -> Result<PushOutcome, String> {
    let state = preflight(dir);
    let branch = match &state {
        GitState::Ahead { branch, .. } => branch.clone(),
        GitState::Synced { branch, .. } => branch.clone(),
        other => {
            return Err(format!(
                "state does not allow safe push: {}",
                other.reason()
            ))
        }
    };

    let (remote, merge_ref) = upstream_config(dir, &branch)?;
    let refspec = format!("refs/heads/{branch}:{merge_ref}");
    let push = run_git_timeout(dir, &["push", &remote, &refspec], Duration::from_secs(180));
    if !push.ok {
        return Err(format!("git push failed: {}", detail(&push)));
    }

    let local = run_git(dir, &["rev-parse", "HEAD"]);
    if !local.ok {
        return Err(format!("could not read local HEAD: {}", detail(&local)));
    }
    let local_sha = local.stdout.trim().to_string();

    let remote_out = run_git_timeout(
        dir,
        &["ls-remote", &remote, &merge_ref],
        Duration::from_secs(60),
    );
    if !remote_out.ok {
        return Err(format!(
            "ls-remote verification failed: {}",
            detail(&remote_out)
        ));
    }
    let remote_sha = remote_out.stdout.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let sha = parts.next()?;
        let reference = parts.next()?;
        if reference == merge_ref {
            Some(sha.to_string())
        } else {
            None
        }
    });
    let Some(remote_sha) = remote_sha else {
        return Err(format!(
            "ref {merge_ref} not found on remote {remote} after push"
        ));
    };
    if remote_sha != local_sha {
        return Err(format!(
            "verification failed: local {} != remote {}",
            short_sha(&local_sha),
            short_sha(&remote_sha)
        ));
    }

    match preflight(dir) {
        GitState::Synced { .. } => {}
        other => {
            return Err(format!(
                "after push the repository is not clean/synced ({}); NOT deleting",
                other.reason()
            ))
        }
    }

    Ok(PushOutcome {
        branch,
        remote,
        branch_ref: merge_ref,
        sha: local_sha,
    })
}

pub fn status_porcelain(dir: &Path) -> String {
    let out = run_git(dir, &["status", "--porcelain"]);
    if out.ok {
        out.stdout.trim_end().to_string()
    } else {
        String::new()
    }
}
