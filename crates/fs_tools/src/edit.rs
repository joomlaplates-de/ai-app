//! Suchen-/Ersetzen-Edits auf Textinhalten.
//!
//! Jeder Suchtext muss genau einmal vorkommen (außer bei `replace_all`),
//! damit eine Änderung nie unbeabsichtigt an der falschen Stelle landet.

use crate::{FsError, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub old: String,
    pub new: String,
    pub replace_all: bool,
}

impl Edit {
    pub fn new(old: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            old: old.into(),
            new: new.into(),
            replace_all: false,
        }
    }
}

/// Wendet alle Edits der Reihe nach an.
pub fn apply_edits(content: &str, edits: &[Edit]) -> Result<String> {
    let mut out = content.to_owned();
    for (i, edit) in edits.iter().enumerate() {
        let n = i + 1;
        if edit.old.is_empty() {
            return Err(FsError::Edit(format!("Edit {n}: Suchtext ist leer")));
        }
        if edit.old == edit.new {
            return Err(FsError::Edit(format!(
                "Edit {n}: Such- und Ersatztext sind identisch"
            )));
        }
        let count = out.matches(edit.old.as_str()).count();
        out = match (count, edit.replace_all) {
            (0, _) => {
                return Err(FsError::Edit(format!("Edit {n}: Suchtext nicht gefunden")));
            }
            (1, _) => out.replacen(edit.old.as_str(), &edit.new, 1),
            (_, true) => out.replace(edit.old.as_str(), &edit.new),
            (count, false) => {
                return Err(FsError::Edit(format!(
                    "Edit {n}: Suchtext kommt {count}-mal vor – bitte eindeutiger machen \
                     oder replace_all verwenden"
                )));
            }
        };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_unique_edit() {
        let out = apply_edits("a = 1;\nb = 2;\n", &[Edit::new("b = 2", "b = 3")]).unwrap();
        assert_eq!(out, "a = 1;\nb = 3;\n");
    }

    #[test]
    fn rejects_ambiguous_missing_and_empty() {
        assert!(apply_edits("x x", &[Edit::new("x", "y")]).is_err());
        assert!(apply_edits("x", &[Edit::new("z", "y")]).is_err());
        assert!(apply_edits("x", &[Edit::new("", "y")]).is_err());
        assert!(apply_edits("x", &[Edit::new("x", "x")]).is_err());
    }

    #[test]
    fn replace_all_and_sequence() {
        let edits = [
            Edit {
                replace_all: true,
                ..Edit::new("x", "y")
            },
            Edit::new("y y", "z"),
        ];
        assert!(apply_edits("x x", &edits).is_ok_and(|s| s == "z"));
    }
}
