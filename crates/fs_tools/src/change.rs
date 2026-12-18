//! Änderungsvorschläge: erst Diff zeigen, dann nach Freigabe anwenden.

use aiapp_core::{ChangeKind, ChangeStatus, FileChange};

use crate::ops::{WriteMode, read_text, read_text_opt, write_text};
use crate::{Edit, FsError, Result, Sandbox, apply_edits};

/// Schlägt vor, eine Datei mit `new_content` anzulegen bzw. zu ersetzen.
/// Es wird noch nichts geschrieben.
pub fn propose_write(sb: &Sandbox, rel: &str, new_content: &str) -> Result<FileChange> {
    let path = sb.resolve(rel)?;
    sb.check_writable(&path)?;
    let display = sb
        .relative(&path)
        .ok_or_else(|| FsError::InvalidPath(rel.to_owned()))?;
    let old_content = read_text_opt(sb, &display)?;
    if old_content.as_deref() == Some(new_content) {
        return Err(FsError::Edit("Keine Änderung gegenüber der Datei".into()));
    }
    Ok(FileChange {
        path: display,
        kind: if old_content.is_some() {
            ChangeKind::Modify
        } else {
            ChangeKind::Create
        },
        old_content,
        new_content: new_content.to_owned(),
        status: ChangeStatus::Pending,
    })
}

/// Schlägt Suchen-/Ersetzen-Edits an einer bestehenden Datei vor.
pub fn propose_edit(sb: &Sandbox, rel: &str, edits: &[Edit]) -> Result<FileChange> {
    let old = read_text(sb, rel)?;
    let new = apply_edits(&old, edits)?;
    propose_write(sb, rel, &new)
}

/// Wendet einen freigegebenen Vorschlag an.
///
/// Hat sich die Datei seit dem Vorschlag verändert (oder wurde sie
/// inzwischen angelegt/gelöscht), wird mit [`FsError::Conflict`] abgebrochen.
pub fn apply_change(sb: &Sandbox, change: &FileChange) -> Result<()> {
    if change.status != ChangeStatus::Pending {
        return Err(FsError::Edit(
            "Diese Änderung wartet nicht mehr auf Freigabe".into(),
        ));
    }
    let current = read_text_opt(sb, &change.path)?;
    if current != change.old_content {
        return Err(FsError::Conflict(change.path.clone()));
    }
    let mode = match change.kind {
        ChangeKind::Create => WriteMode::CreateNew,
        ChangeKind::Modify => WriteMode::Overwrite,
    };
    write_text(sb, &change.path, &change.new_content, mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, Sandbox) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("lib.rs"), "pub fn a() {}\n").unwrap();
        let sb = Sandbox::new(dir.path()).unwrap();
        (dir, sb)
    }

    #[test]
    fn propose_and_apply_modify() {
        let (dir, sb) = setup();
        let change = propose_edit(&sb, "./lib.rs", &[Edit::new("a()", "b()")]).unwrap();
        assert_eq!(change.path, "lib.rs");
        assert_eq!(change.kind, ChangeKind::Modify);
        // Vor der Freigabe ist nichts geschrieben.
        assert_eq!(
            fs::read_to_string(dir.path().join("lib.rs")).unwrap(),
            "pub fn a() {}\n"
        );
        apply_change(&sb, &change).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("lib.rs")).unwrap(),
            "pub fn b() {}\n"
        );
    }

    #[test]
    fn propose_and_apply_create() {
        let (dir, sb) = setup();
        let change = propose_write(&sb, "src/neu.rs", "// neu\n").unwrap();
        assert_eq!(change.kind, ChangeKind::Create);
        assert_eq!(change.old_content, None);
        apply_change(&sb, &change).unwrap();
        assert!(dir.path().join("src/neu.rs").exists());
    }

    #[test]
    fn detects_conflicts() {
        let (dir, sb) = setup();
        let change = propose_write(&sb, "lib.rs", "neu\n").unwrap();
        fs::write(dir.path().join("lib.rs"), "von außen geändert\n").unwrap();
        assert!(matches!(
            apply_change(&sb, &change),
            Err(FsError::Conflict(_))
        ));

        let create = propose_write(&sb, "spaeter.rs", "x\n").unwrap();
        fs::write(dir.path().join("spaeter.rs"), "schon da\n").unwrap();
        assert!(matches!(
            apply_change(&sb, &create),
            Err(FsError::Conflict(_))
        ));
    }

    #[test]
    fn refuses_non_pending_and_noop() {
        let (_dir, sb) = setup();
        let mut change = propose_write(&sb, "lib.rs", "neu\n").unwrap();
        change.status = ChangeStatus::Expired;
        assert!(apply_change(&sb, &change).is_err());
        assert!(propose_write(&sb, "lib.rs", "pub fn a() {}\n").is_err());
        assert!(propose_write(&sb, "../x.rs", "x").is_err());
    }
}
