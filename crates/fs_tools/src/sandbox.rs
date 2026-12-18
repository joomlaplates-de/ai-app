//! Pfad-Sandbox: Jeder Zugriff wird auf den Projektordner begrenzt.
//!
//! Schutzmechanismen:
//! - `..` darf den Projektordner nicht verlassen (lexikalisch geprüft)
//! - absolute Pfade nur, wenn sie im Projektordner liegen
//! - Symlinks werden aufgelöst; zeigt einer nach außen, wird abgelehnt
//! - `.git/` ist nie beschreibbar

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::{FsError, Result, io_err};

/// Verzeichnisnamen, in die nie geschrieben wird.
const PROTECTED_DIRS: &[&str] = &[".git"];

#[derive(Clone, Debug)]
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// Erstellt eine Sandbox für einen existierenden Ordner.
    pub fn new(root: &Path) -> Result<Self> {
        let root = root.canonicalize().map_err(io_err(root))?;
        if !root.is_dir() {
            return Err(FsError::InvalidPath(format!(
                "{} ist kein Ordner",
                root.display()
            )));
        }
        Ok(Self { root })
    }

    /// Kanonischer Projektordner.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Anzeigepfad relativ zum Projektordner (mit `/`).
    pub fn relative(&self, abs: &Path) -> Option<String> {
        let rel = abs.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        (!parts.is_empty()).then(|| parts.join("/"))
    }

    /// Löst einen (relativen oder absoluten) Pfad sicher auf.
    ///
    /// Das Ergebnis ist ein absoluter Pfad im Projektordner. Existierende
    /// Teile sind kanonisch (Symlinks aufgelöst), noch nicht existierende
    /// Teile werden angehängt.
    pub fn resolve(&self, input: &str) -> Result<PathBuf> {
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(FsError::InvalidPath(input.to_owned()));
        }
        let outside = || FsError::OutsideRoot(input.to_owned());

        let path = Path::new(trimmed);
        let rel: &Path = if path.is_absolute() {
            path.strip_prefix(&self.root).map_err(|_| outside())?
        } else {
            path
        };

        // 1. Lexikalisch normalisieren, ohne den Ordner zu verlassen.
        let mut parts: Vec<OsString> = Vec::new();
        for component in rel.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    if parts.pop().is_none() {
                        return Err(outside());
                    }
                }
                Component::Normal(part) => parts.push(part.to_owned()),
                Component::RootDir | Component::Prefix(_) => return Err(outside()),
            }
        }
        if parts.is_empty() {
            return Err(FsError::InvalidPath(format!(
                "{input} (Projektordner selbst)"
            )));
        }

        // 2. Tiefsten existierenden Vorfahren kanonisieren (löst Symlinks auf).
        let mut existing = self.root.clone();
        let mut index = 0;
        while index < parts.len() {
            let candidate = existing.join(&parts[index]);
            if candidate.symlink_metadata().is_err() {
                break;
            }
            existing = candidate
                .canonicalize()
                .map_err(|_| FsError::InvalidPath(format!("{input} (defekter Symlink)")))?;
            if !existing.starts_with(&self.root) {
                return Err(outside());
            }
            index += 1;
        }

        // 3. Fehlende Teile anhängen.
        let mut resolved = existing;
        for part in &parts[index..] {
            resolved.push(part);
        }
        Ok(resolved)
    }

    /// Prüft, ob in diesen (aufgelösten) Pfad geschrieben werden darf.
    pub fn check_writable(&self, abs: &Path) -> Result<()> {
        let rel = abs
            .strip_prefix(&self.root)
            .map_err(|_| FsError::OutsideRoot(abs.display().to_string()))?;
        let protected = rel.components().any(|c| {
            PROTECTED_DIRS
                .iter()
                .any(|p| c.as_os_str() == std::ffi::OsStr::new(p))
        });
        if protected {
            return Err(FsError::Protected(rel.display().to_string()));
        }
        Ok(())
    }
}

/// Dateien, deren Inhalt vertraulich sein dürfte (Schlüssel, `.env` …).
/// Ab Meilenstein 3 verlangt das Lesen solcher Dateien durch den Agenten
/// eine ausdrückliche Freigabe.
pub fn is_sensitive(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    name == ".env"
        || name.starts_with(".env.")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name.starts_with("credentials")
        || name.starts_with("secrets")
        || [".pem", ".key", ".p12", ".pfx", ".keystore", ".kdbx"]
            .iter()
            .any(|ext| name.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, Sandbox) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("src/main.rs"), "fn main() {}").unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        (dir, sb)
    }

    #[test]
    fn resolves_inside_paths() {
        let (_dir, sb) = setup();
        let p = sb.resolve("src/main.rs").unwrap();
        assert_eq!(p, sb.root().join("src/main.rs"));
        assert_eq!(sb.resolve("./src/../src/main.rs").unwrap(), p);
        assert_eq!(
            sb.resolve("neu/datei.txt").unwrap(),
            sb.root().join("neu/datei.txt")
        );
        let abs = sb.root().join("src/main.rs");
        assert_eq!(sb.resolve(abs.to_str().unwrap()).unwrap(), p);
        assert_eq!(sb.relative(&p).as_deref(), Some("src/main.rs"));
    }

    #[test]
    fn rejects_traversal_and_foreign_absolute_paths() {
        let (_dir, sb) = setup();
        for bad in ["../x", "src/../../x", "/etc/passwd", "a/b/../../../etc"] {
            assert!(
                matches!(sb.resolve(bad), Err(FsError::OutsideRoot(_))),
                "sollte abgelehnt werden: {bad}"
            );
        }
        assert!(matches!(sb.resolve(""), Err(FsError::InvalidPath(_))));
        assert!(matches!(sb.resolve("."), Err(FsError::InvalidPath(_))));
    }

    #[test]
    fn rejects_symlink_escape() {
        let (dir, sb) = setup();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("geheim.txt"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        assert!(matches!(
            sb.resolve("link/geheim.txt"),
            Err(FsError::OutsideRoot(_))
        ));
        assert!(matches!(
            sb.resolve("link/neu.txt"),
            Err(FsError::OutsideRoot(_))
        ));
    }

    #[test]
    fn allows_symlink_inside_root() {
        let (dir, sb) = setup();
        std::os::unix::fs::symlink(dir.path().join("src"), dir.path().join("alias")).unwrap();
        assert_eq!(
            sb.resolve("alias/main.rs").unwrap(),
            sb.root().join("src/main.rs")
        );
    }

    #[test]
    fn git_dir_is_protected() {
        let (_dir, sb) = setup();
        let p = sb.resolve(".git/config").unwrap();
        assert!(matches!(sb.check_writable(&p), Err(FsError::Protected(_))));
        let ok = sb.resolve("src/main.rs").unwrap();
        assert!(sb.check_writable(&ok).is_ok());
    }

    #[test]
    fn detects_sensitive_files() {
        for name in [".env", ".env.local", "server.pem", "id_rsa", "Secrets.json"] {
            assert!(is_sensitive(Path::new(name)), "{name}");
        }
        for name in ["main.rs", "README.md", "env.rs", "keyboard.rs"] {
            assert!(!is_sensitive(Path::new(name)), "{name}");
        }
    }
}
