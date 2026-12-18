//! Unified Diffs für die Vorschau im Chat.

use aiapp_core::{ChangeKind, FileChange};
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

/// Unified Diff im Git-Stil mit 3 Kontextzeilen.
pub fn unified_diff(old_label: &str, new_label: &str, old: &str, new: &str) -> String {
    TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(old_label, new_label)
        .to_string()
}

pub fn diff_stats(old: &str, new: &str) -> DiffStats {
    let mut stats = DiffStats::default();
    for change in TextDiff::from_lines(old, new).iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => stats.added += 1,
            ChangeTag::Delete => stats.removed += 1,
            ChangeTag::Equal => {}
        }
    }
    stats
}

/// Diff einer vorgeschlagenen Dateiänderung.
pub fn change_diff(change: &FileChange) -> String {
    let old = change.old_content.as_deref().unwrap_or("");
    let old_label = match change.kind {
        ChangeKind::Create => "/dev/null".to_owned(),
        ChangeKind::Modify => format!("a/{}", change.path),
    };
    unified_diff(
        &old_label,
        &format!("b/{}", change.path),
        old,
        &change.new_content,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_contains_changes_and_header() {
        let d = unified_diff("a/x.rs", "b/x.rs", "a\nb\nc\n", "a\nB\nc\n");
        assert!(d.starts_with("--- a/x.rs\n+++ b/x.rs\n"));
        assert!(d.contains("-b\n"));
        assert!(d.contains("+B\n"));
        assert_eq!(
            diff_stats("a\nb\nc\n", "a\nB\nc\nd\n"),
            DiffStats {
                added: 2,
                removed: 1
            }
        );
    }
}
