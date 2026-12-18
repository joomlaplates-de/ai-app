//! Dateibaum eines Projektordners.

use std::io;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

/// Ein Eintrag im Dateibaum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileNode {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Verzeichnisse, die nie angezeigt werden.
const ALWAYS_HIDDEN: &[&str] = &[".git"];

/// Listet die direkten Kinder von `dir` auf.
///
/// - `.gitignore`, `.ignore` und globale Git-Excludes werden beachtet,
///   auch wenn der Ordner (noch) kein Git-Repository ist.
/// - Versteckte Dateien (z. B. `.gitignore`) werden angezeigt, `.git` nicht.
/// - Sortierung: Ordner zuerst, dann alphabetisch ohne Groß-/Kleinschreibung.
/// - Symlinks werden nicht verfolgt.
pub fn list_dir(dir: &Path) -> io::Result<Vec<FileNode>> {
    if !dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("kein Ordner: {}", dir.display()),
        ));
    }

    let walker = WalkBuilder::new(dir)
        .max_depth(Some(1))
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .parents(true)
        .follow_links(false)
        .filter_entry(|e| {
            !ALWAYS_HIDDEN
                .iter()
                .any(|h| e.file_name() == std::ffi::OsStr::new(h))
        })
        .build();

    let mut nodes = Vec::new();
    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            // Einzelne unlesbare Einträge überspringen statt den ganzen Baum zu verwerfen.
            Err(_) => continue,
        };
        if entry.depth() == 0 {
            continue; // der Ordner selbst
        }
        let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
        nodes.push(FileNode {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: entry.into_path(),
            is_dir,
        });
    }

    nodes.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(nodes: &[FileNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.name.as_str()).collect()
    }

    #[test]
    fn lists_sorted_and_respects_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join("target")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join("b.txt"), "").unwrap();
        fs::write(root.join("A.md"), "").unwrap();
        fs::write(root.join("debug.log"), "").unwrap();

        let nodes = list_dir(root).unwrap();
        assert_eq!(names(&nodes), vec!["src", ".gitignore", "A.md", "b.txt"]);
        assert!(nodes[0].is_dir);
    }

    #[test]
    fn parent_gitignore_applies_to_subdir() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "*.secret\n").unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/ok.rs"), "").unwrap();
        fs::write(root.join("sub/key.secret"), "").unwrap();

        let nodes = list_dir(&root.join("sub")).unwrap();
        assert_eq!(names(&nodes), vec!["ok.rs"]);
    }

    #[test]
    fn missing_dir_is_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list_dir(&dir.path().join("fehlt")).is_err());
    }
}
