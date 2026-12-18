//! Rekursive Dateiliste und Textsuche im Projektordner.
//!
//! Beide beachten `.gitignore` (wie der Dateibaum), überspringen `.git`,
//! folgen keinen Symlinks und haben feste Obergrenzen, damit große
//! Repositories die App nicht blockieren.

use std::fs;
use std::path::Path;

use ignore::WalkBuilder;

use crate::{FsError, MAX_TEXT_BYTES, Result, Sandbox};

/// Ergebnis einer begrenzten Auflistung oder Suche.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub lines: Vec<String>,
    /// `true`, wenn die Obergrenze erreicht wurde.
    pub truncated: bool,
}

impl Listing {
    pub fn render(&self, empty: &str) -> String {
        if self.lines.is_empty() {
            return empty.to_owned();
        }
        let mut out = self.lines.join("\n");
        if self.truncated {
            out.push_str("\n… (gekürzt, Obergrenze erreicht)");
        }
        out
    }
}

/// Löst einen Ordner relativ zum Projekt auf (`""` und `"."` = Projektordner).
fn resolve_dir(sb: &Sandbox, rel: &str) -> Result<std::path::PathBuf> {
    let rel = rel.trim();
    let path = if rel.is_empty() || rel == "." || rel == "./" {
        sb.root().to_path_buf()
    } else {
        sb.resolve(rel)?
    };
    if !path.exists() {
        return Err(FsError::NotFound(rel.to_owned()));
    }
    Ok(path)
}

fn walker(start: &Path, max_depth: Option<usize>) -> ignore::Walk {
    WalkBuilder::new(start)
        .max_depth(max_depth)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .parents(true)
        .follow_links(false)
        .sort_by_file_path(|a, b| a.cmp(b))
        .filter_entry(|e| e.file_name() != ".git")
        .build()
}

/// Listet Dateien und Ordner rekursiv auf (Ordner mit `/` am Ende).
pub fn list_files(
    sb: &Sandbox,
    rel: &str,
    max_depth: usize,
    max_entries: usize,
) -> Result<Listing> {
    let start = resolve_dir(sb, rel)?;
    let mut listing = Listing::default();
    for entry in walker(&start, Some(max_depth.max(1))).flatten() {
        if entry.depth() == 0 {
            continue;
        }
        if listing.lines.len() >= max_entries {
            listing.truncated = true;
            break;
        }
        let Some(rel) = sb.relative(entry.path()) else {
            continue;
        };
        let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
        listing
            .lines
            .push(if is_dir { format!("{rel}/") } else { rel });
    }
    Ok(listing)
}

/// Durchsucht Textdateien nach einer festen Zeichenkette.
///
/// Ausgabe je Treffer: `pfad:zeile: inhalt` (Zeile auf 300 Zeichen gekürzt).
/// Binärdateien, zu große Dateien und Nicht-UTF-8-Dateien werden übersprungen.
pub fn search_text(
    sb: &Sandbox,
    query: &str,
    rel: &str,
    case_sensitive: bool,
    max_matches: usize,
) -> Result<Listing> {
    if query.is_empty() {
        return Err(FsError::Edit("Suchbegriff ist leer".into()));
    }
    let start = resolve_dir(sb, rel)?;
    let needle = if case_sensitive {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    let mut listing = Listing::default();
    'files: for entry in walker(&start, None).flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        if entry
            .metadata()
            .map(|m| m.len() > MAX_TEXT_BYTES)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(bytes) = fs::read(path) else { continue };
        if bytes.iter().take(8192).any(|b| *b == 0) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let Some(rel) = sb.relative(path) else {
            continue;
        };
        for (no, line) in text.lines().enumerate() {
            let hit = if case_sensitive {
                line.contains(&needle)
            } else {
                line.to_lowercase().contains(&needle)
            };
            if !hit {
                continue;
            }
            if listing.lines.len() >= max_matches {
                listing.truncated = true;
                break 'files;
            }
            let shown: String = line.trim().chars().take(300).collect();
            listing.lines.push(format!("{rel}:{}: {shown}", no + 1));
        }
    }
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, Sandbox) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/sub")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join(".gitignore"), "target/\n").unwrap();
        fs::write(
            root.join("src/main.rs"),
            "fn main() {\n    println!(\"Hallo Welt\");\n}\n",
        )
        .unwrap();
        fs::write(root.join("src/sub/lib.rs"), "// hallo\n").unwrap();
        fs::write(root.join("target/out.rs"), "Hallo\n").unwrap();
        fs::write(root.join("bild.bin"), [0u8, 1, 2, b'H']).unwrap();
        let sb = Sandbox::new(root).unwrap();
        (dir, sb)
    }

    #[test]
    fn lists_recursively_with_limits() {
        let (_dir, sb) = project();
        let all = list_files(&sb, "", 5, 100).unwrap();
        assert!(all.lines.contains(&"src/".to_string()));
        assert!(all.lines.contains(&"src/sub/lib.rs".to_string()));
        assert!(!all.lines.iter().any(|l| l.starts_with("target")));
        let shallow = list_files(&sb, ".", 1, 100).unwrap();
        assert!(!shallow.lines.contains(&"src/main.rs".to_string()));
        let limited = list_files(&sb, "", 5, 2).unwrap();
        assert_eq!(limited.lines.len(), 2);
        assert!(limited.truncated);
        assert!(list_files(&sb, "../", 1, 10).is_err());
        assert!(list_files(&sb, "fehlt", 1, 10).is_err());
    }

    #[test]
    fn searches_text_files() {
        let (_dir, sb) = project();
        let hits = search_text(&sb, "hallo", "", false, 50).unwrap();
        assert_eq!(
            hits.lines,
            vec![
                "src/main.rs:2: println!(\"Hallo Welt\");".to_string(),
                "src/sub/lib.rs:1: // hallo".to_string(),
            ]
        );
        let exact = search_text(&sb, "Hallo", "src", true, 50).unwrap();
        assert_eq!(exact.lines.len(), 1);
        assert!(search_text(&sb, "", "", true, 5).is_err());
        let one = search_text(&sb, "hallo", "", false, 1).unwrap();
        assert!(one.truncated);
        assert!(one.render("nichts").ends_with("Obergrenze erreicht)"));
    }
}
