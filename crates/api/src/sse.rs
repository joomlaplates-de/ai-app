//! Minimaler Server-Sent-Events-Parser.
//!
//! Arbeitet auf Bytes, damit an Chunk-Grenzen zerteilte UTF-8-Zeichen
//! korrekt zusammengesetzt werden. Kommentare (`: …`) werden ignoriert.

#[derive(Default)]
pub struct SseParser {
    buffer: Vec<u8>,
}

impl SseParser {
    /// Nimmt neue Bytes auf und liefert die `data`-Inhalte aller
    /// vollständig empfangenen Events.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer
            .extend(chunk.iter().copied().filter(|b| *b != b'\r'));
        let mut events = Vec::new();
        while let Some(pos) = find(&self.buffer, b"\n\n") {
            let raw: Vec<u8> = self.buffer.drain(..pos + 2).collect();
            if let Some(data) = event_data(&raw[..pos]) {
                events.push(data);
            }
        }
        events
    }

    /// Liefert ein unvollständiges letztes Event (Stream ohne Abschluss-Leerzeile).
    pub fn finish(&mut self) -> Option<String> {
        let raw = std::mem::take(&mut self.buffer);
        event_data(&raw)
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn event_data(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let lines: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|d| d.strip_prefix(' ').unwrap_or(d))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"data: {\"a\":").is_empty());
        assert_eq!(
            p.push(b"1}\n\ndata: [DONE]\n\n"),
            vec!["{\"a\":1}", "[DONE]"]
        );
    }

    #[test]
    fn ignores_comments_and_handles_crlf_and_multiline() {
        let mut p = SseParser::default();
        let out = p.push(b": OPENROUTER PROCESSING\r\n\r\nevent: x\r\ndata: a\r\ndata: b\r\n\r\n");
        assert_eq!(out, vec!["a\nb"]);
    }

    #[test]
    fn keeps_split_utf8_intact() {
        let mut p = SseParser::default();
        let bytes = "data: Grüße\n\n".as_bytes();
        let (a, b) = bytes.split_at(9); // mitten im „ü“
        assert!(p.push(a).is_empty());
        assert_eq!(p.push(b), vec!["Grüße"]);
    }

    #[test]
    fn finish_returns_trailing_event() {
        let mut p = SseParser::default();
        assert!(p.push(b"data: rest").is_empty());
        assert_eq!(p.finish().as_deref(), Some("rest"));
    }
}
