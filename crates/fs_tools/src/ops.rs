//! Textdateien lesen und schreiben – immer über die Sandbox.

use std::fs;
use std::path::Path;

use crate::{FsError, Result, Sandbox, io_err};

/// Maximale Größe für Textdateien, die gelesen oder bearbeitet werden.
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// Für die Binär-Erkennung geprüfter Anfang der Datei.
const BINARY_PROBE: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    /// Schlägt fehl, wenn die Datei schon existiert.
    CreateNew,
    /// Schlägt fehl, wenn die Datei noch nicht existiert.
    Overwrite,
}

/// Liest eine UTF-8-Textdatei aus dem Projektordner.
pub fn read_text(sb: &Sandbox, rel: &str) -> Result<String> {
    read_text_opt(sb, rel)?.ok_or_else(|| FsError::NotFound(rel.to_owned()))
}

/// Wie [`read_text`], liefert aber `None`, wenn die Datei nicht existiert.
pub fn read_text_opt(sb: &Sandbox, rel: &str) -> Result<Option<String>> {
    let path = sb.resolve(rel)?;
    read_resolved(&path, rel)
}

fn read_resolved(path: &Path, display: &str) -> Result<Option<String>> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err(path)(e)),
    };
    if !meta.is_file() {
        return Err(FsError::InvalidPath(format!("{display} ist keine Datei")));
    }
    if meta.len() > MAX_TEXT_BYTES {
        return Err(FsError::TooLarge {
            size: meta.len(),
            max: MAX_TEXT_BYTES,
        });
    }
    let bytes = fs::read(path).map_err(io_err(path))?;
    if bytes[..bytes.len().min(BINARY_PROBE)].contains(&0) {
        return Err(FsError::NotText(display.to_owned()));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| FsError::NotText(display.to_owned()))
}

/// Schreibt eine Textdatei atomar (temporäre Datei + Umbenennen).
/// Fehlende Unterordner werden angelegt, Dateirechte bleiben erhalten.
pub fn write_text(sb: &Sandbox, rel: &str, content: &str, mode: WriteMode) -> Result<()> {
    let path = sb.resolve(rel)?;
    sb.check_writable(&path)?;
    if content.len() as u64 > MAX_TEXT_BYTES {
        return Err(FsError::TooLarge {
            size: content.len() as u64,
            max: MAX_TEXT_BYTES,
        });
    }

    let existing = match fs::metadata(&path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_err(&path)(e)),
    };
    match (mode, &existing) {
        (WriteMode::CreateNew, Some(_)) => return Err(FsError::AlreadyExists(rel.to_owned())),
        (WriteMode::Overwrite, None) => return Err(FsError::NotFound(rel.to_owned())),
        (_, Some(meta)) if !meta.is_file() => {
            return Err(FsError::InvalidPath(format!("{rel} ist keine Datei")));
        }
        _ => {}
    }

    let parent = path
        .parent()
        .ok_or_else(|| FsError::InvalidPath(rel.to_owned()))?;
    fs::create_dir_all(parent).map_err(io_err(parent))?;

    let file_name = path
        .file_name()
        .ok_or_else(|| FsError::InvalidPath(rel.to_owned()))?
        .to_string_lossy()
        .into_owned();
    let tmp = parent.join(format!(".{file_name}.ai-app-tmp"));
    fs::write(&tmp, content).map_err(io_err(&tmp))?;
    if let Some(meta) = existing {
        // Rechte der Originaldatei übernehmen (z. B. ausführbare Skripte).
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(&path)(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn setup() -> (tempfile::TempDir, Sandbox) {
        let dir = tempfile::tempdir().unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        (dir, sb)
    }

    #[test]
    fn write_and_read_roundtrip() {
        let (_dir, sb) = setup();
        write_text(&sb, "a/b/neu.txt", "Hallo ✓", WriteMode::CreateNew).unwrap();
        assert_eq!(read_text(&sb, "a/b/neu.txt").unwrap(), "Hallo ✓");
        assert!(matches!(
            write_text(&sb, "a/b/neu.txt", "x", WriteMode::CreateNew),
            Err(FsError::AlreadyExists(_))
        ));
        write_text(&sb, "a/b/neu.txt", "geändert", WriteMode::Overwrite).unwrap();
        assert_eq!(read_text(&sb, "a/b/neu.txt").unwrap(), "geändert");
        assert!(matches!(
            write_text(&sb, "fehlt.txt", "x", WriteMode::Overwrite),
            Err(FsError::NotFound(_))
        ));
    }

    #[test]
    fn keeps_permissions_and_leaves_no_temp_file() {
        let (dir, sb) = setup();
        let script = dir.path().join("run.sh");
        fs::write(&script, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        write_text(&sb, "run.sh", "#!/bin/sh\necho hi\n", WriteMode::Overwrite).unwrap();
        let mode = fs::metadata(&script).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("ai-app-tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn rejects_binary_and_missing() {
        let (dir, sb) = setup();
        fs::write(dir.path().join("bild.bin"), [0u8, 159, 146, 150]).unwrap();
        assert!(matches!(
            read_text(&sb, "bild.bin"),
            Err(FsError::NotText(_))
        ));
        assert!(matches!(
            read_text(&sb, "nix.txt"),
            Err(FsError::NotFound(_))
        ));
        assert_eq!(read_text_opt(&sb, "nix.txt").unwrap(), None);
    }

    #[test]
    fn rejects_too_large() {
        let (dir, sb) = setup();
        fs::write(
            dir.path().join("gross.txt"),
            vec![b'a'; MAX_TEXT_BYTES as usize + 1],
        )
        .unwrap();
        assert!(matches!(
            read_text(&sb, "gross.txt"),
            Err(FsError::TooLarge { .. })
        ));
    }

    #[test]
    fn refuses_writes_outside_or_into_git() {
        let (_dir, sb) = setup();
        assert!(matches!(
            write_text(&sb, "../boese.txt", "x", WriteMode::CreateNew),
            Err(FsError::OutsideRoot(_))
        ));
        assert!(matches!(
            write_text(&sb, ".git/hooks/pre-commit", "x", WriteMode::CreateNew),
            Err(FsError::Protected(_))
        ));
    }
}
