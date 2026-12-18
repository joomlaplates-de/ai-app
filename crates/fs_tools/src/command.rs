//! Shell-Befehle im Projektordner ausführen – nur nach Freigabe.
//!
//! - [`classify`] stuft einen Befehl als rein lesend oder kritisch ein.
//!   Die Einstufung ist bewusst konservativ: Alles, was nicht eindeutig auf
//!   der Positivliste steht, gilt als kritisch.
//! - [`run_command`] führt den Befehl mit `sh -c` im Projektordner aus,
//!   mit Timeout, begrenzter Ausgabe und ohne Standardeingabe. Der Befehl
//!   läuft in einer eigenen Prozessgruppe, die bei Timeout oder Abbruch
//!   (Drop des Futures) vollständig beendet wird.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::Sandbox;

/// Maximal gespeicherte Ausgabe je Kanal (stdout/stderr).
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandRisk {
    /// Nur lesende Befehle aus der Positivliste.
    ReadOnly,
    /// Benötigt immer eine Freigabe; enthält die Gründe.
    Critical(Vec<String>),
}

impl CommandRisk {
    pub fn is_read_only(&self) -> bool {
        matches!(self, CommandRisk::ReadOnly)
    }
}

/// Programme, die ohne Nebenwirkungen nur lesen.
const READ_ONLY_PROGRAMS: &[&str] = &[
    "ls", "cat", "head", "tail", "wc", "grep", "rg", "pwd", "echo", "file", "stat", "du", "tree",
    "which", "find", "diff", "sort", "uniq", "cut", "nl",
];

/// Lesende Unterbefehle von git.
const READ_ONLY_GIT: &[&str] = &[
    "status",
    "log",
    "diff",
    "show",
    "rev-parse",
    "ls-files",
    "blame",
];

/// Stuft einen Befehl ein.
pub fn classify(command: &str) -> CommandRisk {
    let mut reasons = Vec::new();
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return CommandRisk::Critical(vec!["leerer Befehl".into()]);
    }
    for (pattern, reason) in [
        (">", "Ausgabeumleitung in eine Datei"),
        ("`", "Befehlsersetzung"),
        ("$(", "Befehlsersetzung"),
        ("<(", "Prozessersetzung"),
        ("\n", "mehrzeiliger Befehl"),
        ("sudo", "Rechteerhöhung"),
    ] {
        if trimmed.contains(pattern) && !reasons.iter().any(|r| r == reason) {
            reasons.push(reason.to_owned());
        }
    }
    for segment in trimmed.split(['|', ';', '&']) {
        let words: Vec<&str> = segment.split_whitespace().collect();
        let Some(&program) = words.first() else {
            continue;
        };
        let program = program.rsplit('/').next().unwrap_or(program);
        let read_only = if program == "git" {
            words.get(1).is_some_and(|sub| READ_ONLY_GIT.contains(sub))
                && !words
                    .iter()
                    .any(|w| *w == "--output" || w.starts_with("--output="))
        } else if program == "find" {
            !words.iter().any(|w| {
                matches!(
                    *w,
                    "-delete"
                        | "-exec"
                        | "-execdir"
                        | "-ok"
                        | "-okdir"
                        | "-fprint"
                        | "-fprintf"
                        | "-fls"
                )
            })
        } else {
            READ_ONLY_PROGRAMS.contains(&program)
        };
        if !read_only {
            reasons.push(format!(
                "`{}` ist nicht als rein lesend bekannt",
                words.join(" ")
            ));
        }
    }
    if reasons.is_empty() {
        CommandRisk::ReadOnly
    } else {
        CommandRisk::Critical(reasons)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// `None`, wenn der Prozess durch ein Signal oder Timeout beendet wurde.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub truncated: bool,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }

    /// Kompakte Textform für Chat und Modell.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if !self.stdout.is_empty() {
            out.push_str(&self.stdout);
        }
        if !self.stderr.is_empty() {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&self.stderr);
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if self.truncated {
            out.push_str("… (Ausgabe gekürzt)\n");
        }
        match (self.timed_out, self.exit_code) {
            (true, _) => out.push_str("[Abgebrochen: Zeitlimit überschritten]"),
            (false, Some(code)) => out.push_str(&format!("[Exit-Code {code}]")),
            (false, None) => out.push_str("[Durch Signal beendet]"),
        }
        out
    }
}

/// Beendet die Prozessgruppe, wenn das Future abgebrochen wird.
struct GroupGuard(Option<i32>);

impl Drop for GroupGuard {
    fn drop(&mut self) {
        if let Some(pgid) = self.0.take() {
            kill_group(pgid);
        }
    }
}

fn kill_group(pgid: i32) {
    if pgid > 0 {
        // Ohne `unsafe`: das Systemprogramm `kill` beendet die ganze Gruppe.
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pgid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Führt `command` im Projektordner aus.
pub async fn run_command(
    sb: &Sandbox,
    command: &str,
    timeout: Duration,
) -> std::io::Result<CommandOutput> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(sb.root())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let mut guard = GroupGuard(child.id().and_then(|id| i32::try_from(id).ok()));

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let work = async {
        let (out, err, status) =
            tokio::join!(read_limited(stdout), read_limited(stderr), child.wait());
        (out, err, status)
    };

    match tokio::time::timeout(timeout, work).await {
        Ok(((stdout, t1), (stderr, t2), status)) => {
            let status = status?;
            // Hintergrundprozesse der Gruppe nicht weiterlaufen lassen.
            if let Some(pgid) = guard.0.take() {
                kill_group(pgid);
            }
            Ok(CommandOutput {
                exit_code: status.code(),
                stdout,
                stderr,
                timed_out: false,
                truncated: t1 || t2,
            })
        }
        Err(_) => {
            if let Some(pgid) = guard.0.take() {
                kill_group(pgid);
            }
            Ok(CommandOutput {
                exit_code: None,
                timed_out: true,
                ..CommandOutput::default()
            })
        }
    }
}

/// Liest höchstens [`MAX_OUTPUT_BYTES`] und verwirft den Rest (damit der
/// Prozess nicht an einer vollen Pipe hängen bleibt).
async fn read_limited(stream: Option<impl AsyncRead + Unpin>) -> (String, bool) {
    let Some(mut stream) = stream else {
        return (String::new(), false);
    };
    let mut kept = Vec::new();
    let mut buf = [0u8; 8192];
    let mut truncated = false;
    loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = MAX_OUTPUT_BYTES.saturating_sub(kept.len());
                if n > room {
                    truncated = true;
                }
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
        }
    }
    (String::from_utf8_lossy(&kept).into_owned(), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_commands() {
        assert!(classify("ls -la src").is_read_only());
        assert!(classify("git status && git diff HEAD~1").is_read_only());
        assert!(classify("grep -rn foo src | head -20").is_read_only());
        assert!(classify("/usr/bin/cat README.md").is_read_only());
        assert!(classify("find . -name '*.rs'").is_read_only());

        for critical in [
            "rm -rf target",
            "cargo build",
            "echo hi > datei.txt",
            "cat $(which sh)",
            "find . -name x -delete",
            "git push",
            "git",
            "ls; curl example.org",
            "sudo ls",
            "",
        ] {
            assert!(!classify(critical).is_read_only(), "{critical}");
        }
        let CommandRisk::Critical(reasons) = classify("echo a > b") else {
            panic!()
        };
        assert!(reasons[0].contains("umleitung"));
    }

    #[tokio::test]
    async fn runs_in_project_dir_with_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x.txt"), "inhalt").unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        let out = run_command(
            &sb,
            "cat x.txt; echo fehler >&2; exit 3",
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        assert_eq!(out.exit_code, Some(3));
        assert_eq!(out.stdout, "inhalt");
        assert_eq!(out.stderr, "fehler\n");
        assert!(!out.success());
        assert!(out.render().ends_with("[Exit-Code 3]"));
    }

    #[tokio::test]
    async fn times_out_and_kills_group() {
        let dir = tempfile::tempdir().unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        let started = std::time::Instant::now();
        let out = run_command(&sb, "sleep 30 & sleep 30", Duration::from_millis(300))
            .await
            .unwrap();
        assert!(out.timed_out);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn truncates_large_output() {
        let dir = tempfile::tempdir().unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        let out = run_command(
            &sb,
            "head -c 200000 /dev/zero | tr '\\0' a",
            Duration::from_secs(10),
        )
        .await
        .unwrap();
        assert!(out.truncated);
        assert_eq!(out.stdout.len(), MAX_OUTPUT_BYTES);
        assert!(out.success());
    }
}
