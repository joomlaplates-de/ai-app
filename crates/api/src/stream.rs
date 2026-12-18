//! Auswertung gestreamter Chat-Completion-Chunks.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{ApiError, FunctionCall, Result, ToolCall};

/// Ereignisse während einer gestreamten Antwort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// Neuer Textabschnitt der Antwort.
    Text(String),
    /// Das Modell hat begonnen, ein Werkzeug aufzurufen.
    ToolCallStarted { name: String },
}

#[derive(Default, Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
    #[serde(default)]
    error: Option<ErrorBody>,
}

#[derive(Default, Deserialize)]
struct ChunkChoice {
    #[serde(default)]
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolCallDelta>,
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct ToolCallDelta {
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    function: Option<FunctionDelta>,
}

#[derive(Clone, Default, Deserialize)]
struct FunctionDelta {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ErrorBody {
    #[serde(default)]
    pub message: Option<String>,
}

/// Inhalt eines einzelnen Chunks.
#[derive(Default)]
pub(crate) struct ParsedChunk {
    pub text: Option<String>,
    pub tool_deltas: Vec<ToolCallDelta>,
    pub finish_reason: Option<String>,
}

pub(crate) fn parse_chunk(data: &str) -> Result<ParsedChunk> {
    let chunk: Chunk =
        serde_json::from_str(data).map_err(|e| ApiError::Decode(format!("{e} in {data:.200}")))?;
    if let Some(err) = chunk.error {
        return Err(ApiError::Provider(
            err.message.unwrap_or_else(|| "unbekannter Fehler".into()),
        ));
    }
    let mut parsed = ParsedChunk::default();
    for choice in chunk.choices {
        if let Some(text) = choice.delta.content.filter(|t| !t.is_empty()) {
            parsed.text.get_or_insert_with(String::new).push_str(&text);
        }
        parsed.tool_deltas.extend(choice.delta.tool_calls);
        if choice.finish_reason.is_some() {
            parsed.finish_reason = choice.finish_reason;
        }
    }
    Ok(parsed)
}

#[derive(Default)]
struct PartialCall {
    id: Option<String>,
    name: String,
    arguments: String,
}

/// Setzt Tool-Calls aus vielen kleinen Deltas zusammen.
#[derive(Default)]
pub struct ToolCallAccumulator {
    calls: BTreeMap<usize, PartialCall>,
    last_index: Option<usize>,
}

impl ToolCallAccumulator {
    /// Nimmt ein Delta auf. Liefert den Namen, wenn ein neuer Call beginnt.
    pub(crate) fn apply(&mut self, delta: &ToolCallDelta) -> Option<String> {
        // Manche Anbieter lassen `index` weg: neuer Call, wenn eine neue ID kommt.
        let index = delta.index.unwrap_or_else(|| {
            let current = self.last_index.and_then(|i| self.calls.get(&i));
            match (&delta.id, current) {
                (Some(id), Some(call)) if call.id.as_ref() != Some(id) => self.calls.len(),
                (_, Some(_)) => self.last_index.unwrap_or(0),
                (_, None) => self.calls.len(),
            }
        });
        self.last_index = Some(index);
        let is_new = !self.calls.contains_key(&index);
        let call = self.calls.entry(index).or_default();
        if let Some(id) = &delta.id
            && !id.is_empty()
        {
            call.id = Some(id.clone());
        }
        let mut started = None;
        if let Some(function) = &delta.function {
            if let Some(name) = &function.name
                && !name.is_empty()
            {
                if call.name.is_empty() {
                    started = Some(name.clone());
                }
                call.name.push_str(name);
            }
            if let Some(args) = &function.arguments {
                call.arguments.push_str(args);
            }
        }
        if is_new && started.is_none() && !call.name.is_empty() {
            started = Some(call.name.clone());
        }
        started
    }

    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    /// Fertige Tool-Calls in Reihenfolge. Fehlende IDs werden erzeugt.
    pub fn finish(self) -> Vec<ToolCall> {
        self.calls
            .into_iter()
            .filter(|(_, c)| !c.name.is_empty())
            .map(|(index, c)| ToolCall {
                id: c.id.unwrap_or_else(|| format!("call_{index}")),
                kind: "function".into(),
                function: FunctionCall {
                    name: c.name,
                    arguments: if c.arguments.trim().is_empty() {
                        "{}".into()
                    } else {
                        c.arguments
                    },
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_all(chunks: &[&str]) -> (String, Vec<ToolCall>, Option<String>) {
        let mut text = String::new();
        let mut acc = ToolCallAccumulator::default();
        let mut finish = None;
        for c in chunks {
            let p = parse_chunk(c).unwrap();
            if let Some(t) = p.text {
                text.push_str(&t);
            }
            for d in &p.tool_deltas {
                acc.apply(d);
            }
            finish = p.finish_reason.or(finish);
        }
        (text, acc.finish(), finish)
    }

    #[test]
    fn collects_text() {
        let (text, calls, finish) = apply_all(&[
            r#"{"choices":[{"delta":{"role":"assistant","content":"Hal"}}]}"#,
            r#"{"choices":[{"delta":{"content":"lo"}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
        ]);
        assert_eq!(text, "Hallo");
        assert!(calls.is_empty());
        assert_eq!(finish.as_deref(), Some("stop"));
    }

    #[test]
    fn accumulates_parallel_tool_calls() {
        let (_, calls, _) = apply_all(&[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","type":"function","function":{"name":"read_file","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"list_dir","arguments":"{}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"x.rs\"}"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].id, "a");
        assert_eq!(calls[0].function.arguments, r#"{"path":"x.rs"}"#);
        assert_eq!(calls[1].function.name, "list_dir");
    }

    #[test]
    fn handles_missing_index_and_id() {
        let (_, calls, _) = apply_all(&[
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"x","function":{"name":"a","arguments":"{"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"y","function":{"name":"b"}}]}}]}"#,
        ]);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].function.arguments, "{}");
        assert_eq!(calls[1].id, "y");
        assert_eq!(calls[1].function.arguments, "{}");
    }

    #[test]
    fn reports_provider_errors() {
        let err = parse_chunk(r#"{"error":{"message":"Rate limit","code":429}}"#);
        assert!(matches!(err, Err(ApiError::Provider(m)) if m == "Rate limit"));
        assert!(parse_chunk("kein json").is_err());
    }
}
