//! HTTP-Client für OpenAI-kompatible Endpunkte (inkl. OpenRouter).

use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;

use crate::sse::SseParser;
use crate::stream::{ToolCallAccumulator, parse_chunk};
use crate::{ApiError, ChatRequest, ModelInfo, Result, StreamEvent, ToolCall};

/// Ergebnis einer vollständig empfangenen Antwort.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamResult {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
}

#[derive(Clone)]
pub struct ApiClient {
    http: Client,
    base_url: String,
    api_key: Option<String>,
    openrouter: bool,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // API-Key bewusst nicht ausgeben.
        f.debug_struct("ApiClient")
            .field("base_url", &self.base_url)
            .field("has_key", &self.api_key.is_some())
            .finish()
    }
}

impl ApiClient {
    pub fn new(base_url: &str, api_key: Option<String>, openrouter: bool) -> Result<Self> {
        let base_url = base_url.trim().trim_end_matches('/').to_owned();
        if !(base_url.starts_with("https://") || base_url.starts_with("http://")) {
            return Err(ApiError::Config(format!("ungültige Basis-URL: {base_url}")));
        }
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(180))
            .user_agent(concat!("ai-app/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base_url,
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            openrouter,
        })
    }

    fn request(&self, builder: RequestBuilder) -> RequestBuilder {
        let mut builder = builder;
        if let Some(key) = &self.api_key {
            builder = builder.bearer_auth(key);
        }
        if self.openrouter {
            builder = builder.header("X-Title", "ai-app");
        }
        builder
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path)
    }

    /// Lädt die Modellliste (`GET /models`).
    pub async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let response = self
            .request(self.http.get(self.url("models")))
            .timeout(Duration::from_secs(30))
            .send()
            .await?;
        let response = check_status(response).await?;
        let body = response.text().await?;
        parse_models(&body)
    }

    /// Sendet eine Chat-Anfrage und streamt die Antwort.
    pub async fn chat_stream(
        &self,
        request: &ChatRequest,
        mut on_event: impl FnMut(StreamEvent),
    ) -> Result<StreamResult> {
        let response = self
            .request(self.http.post(self.url("chat/completions")))
            .json(request)
            .send()
            .await?;
        let response = check_status(response).await?;

        let mut parser = SseParser::default();
        let mut acc = ToolCallAccumulator::default();
        let mut result = StreamResult::default();
        let mut bytes = response.bytes_stream();

        'outer: while let Some(chunk) = bytes.next().await {
            let chunk = chunk?;
            for data in parser.push(&chunk) {
                if data.trim() == "[DONE]" {
                    break 'outer;
                }
                handle_data(&data, &mut acc, &mut result, &mut on_event)?;
            }
        }
        if let Some(data) = parser.finish()
            && data.trim() != "[DONE]"
        {
            handle_data(&data, &mut acc, &mut result, &mut on_event)?;
        }
        result.tool_calls = acc.finish();
        Ok(result)
    }
}

fn handle_data(
    data: &str,
    acc: &mut ToolCallAccumulator,
    result: &mut StreamResult,
    on_event: &mut impl FnMut(StreamEvent),
) -> Result<()> {
    let parsed = parse_chunk(data)?;
    if let Some(text) = parsed.text {
        result.text.push_str(&text);
        on_event(StreamEvent::Text(text));
    }
    for delta in &parsed.tool_deltas {
        if let Some(name) = acc.apply(delta) {
            on_event(StreamEvent::ToolCallStarted { name });
        }
    }
    if parsed.finish_reason.is_some() {
        result.finish_reason = parsed.finish_reason;
    }
    Ok(())
}

async fn check_status(response: reqwest::Response) -> Result<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await.unwrap_or_default();
    Err(ApiError::Http {
        status: status.as_u16(),
        message: error_message(&body),
    })
}

/// Holt die Fehlermeldung aus einem JSON-Fehlerkörper (gekürzt).
fn error_message(body: &str) -> String {
    #[derive(Deserialize)]
    struct Wrapper {
        error: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        message: Option<String>,
    }
    let message = serde_json::from_str::<Wrapper>(body)
        .ok()
        .and_then(|w| w.error.message)
        .unwrap_or_else(|| body.trim().to_owned());
    let message: String = message.chars().take(500).collect();
    if message.is_empty() {
        "(keine Details)".into()
    } else {
        message
    }
}

fn parse_models(body: &str) -> Result<Vec<ModelInfo>> {
    #[derive(Deserialize)]
    struct List {
        data: Vec<Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        context_length: Option<u64>,
        #[serde(default)]
        architecture: Option<Architecture>,
        #[serde(default)]
        supported_parameters: Option<Vec<String>>,
    }
    #[derive(Deserialize)]
    struct Architecture {
        #[serde(default)]
        input_modalities: Option<Vec<String>>,
    }

    let list: List =
        serde_json::from_str(body).map_err(|e| ApiError::Decode(format!("Modellliste: {e}")))?;
    let mut models: Vec<ModelInfo> = list
        .data
        .into_iter()
        .map(|m| ModelInfo {
            name: m.name.unwrap_or_else(|| m.id.clone()),
            supports_images: m
                .architecture
                .and_then(|a| a.input_modalities)
                .map(|mods| mods.iter().any(|x| x == "image")),
            supports_tools: m
                .supported_parameters
                .map(|params| params.iter().any(|p| p == "tools")),
            context_length: m.context_length,
            id: m.id,
        })
        .collect();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openrouter_and_openai_model_lists() {
        let openrouter = r#"{"data":[
            {"id":"b/model","name":"B","context_length":8192,
             "architecture":{"input_modalities":["text","image"]},
             "supported_parameters":["tools","temperature"]},
            {"id":"a/model"}]}"#;
        let models = parse_models(openrouter).unwrap();
        assert_eq!(models[0].id, "a/model");
        assert_eq!(models[0].name, "a/model");
        assert_eq!(models[0].supports_images, None);
        assert_eq!(models[1].supports_images, Some(true));
        assert_eq!(models[1].supports_tools, Some(true));
        assert_eq!(models[1].context_length, Some(8192));

        let openai = r#"{"object":"list","data":[{"id":"gpt-x","object":"model","owned_by":"o"}]}"#;
        assert_eq!(parse_models(openai).unwrap().len(), 1);
        assert!(parse_models("<html>").is_err());
    }

    #[test]
    fn extracts_error_messages() {
        assert_eq!(
            error_message(r#"{"error":{"message":"Invalid key"}}"#),
            "Invalid key"
        );
        assert_eq!(error_message("Bad Gateway"), "Bad Gateway");
        assert_eq!(error_message(""), "(keine Details)");
    }

    #[test]
    fn rejects_invalid_base_url() {
        assert!(ApiClient::new("ftp://x", None, false).is_err());
        let c = ApiClient::new("https://example.org/v1/", Some("  ".into()), true).unwrap();
        assert_eq!(c.url("models"), "https://example.org/v1/models");
        assert!(!format!("{c:?}").contains("  "));
    }

    /// Minimaler HTTP-Server für genau eine Anfrage; liefert die Anfrage zurück.
    fn serve_once(
        status: &str,
        content_type: &str,
        body: String,
    ) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let status = status.to_owned();
        let content_type = content_type.to_owned();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request);
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (url, handle)
    }

    #[tokio::test]
    async fn streams_text_and_tool_calls_end_to_end() {
        let events = [
            r#"{"choices":[{"delta":{"role":"assistant","content":"Ich "}}]}"#,
            r#"{"choices":[{"delta":{"content":"lese."}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.rs\"}"}}]},"finish_reason":"tool_calls"}]}"#,
        ];
        let mut body = String::from(": OPENROUTER PROCESSING\n\n");
        for e in events {
            body.push_str(&format!("data: {e}\n\n"));
        }
        body.push_str("data: [DONE]\n\n");
        let (url, server) = serve_once("200 OK", "text/event-stream", body);

        let client = ApiClient::new(&url, Some("sk-test".into()), true).unwrap();
        let request = ChatRequest {
            model: "test/model".into(),
            messages: vec![crate::ChatMessage::user("Hallo")],
            tools: vec![crate::ToolDefinition::function(
                "read_file",
                "liest",
                serde_json::json!({"type":"object"}),
            )],
            stream: true,
            temperature: None,
        };
        let mut seen = Vec::new();
        let result = client
            .chat_stream(&request, |e| seen.push(e))
            .await
            .unwrap();

        assert_eq!(result.text, "Ich lese.");
        assert_eq!(result.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(result.tool_calls.len(), 1);
        assert_eq!(
            result.tool_calls[0].function.arguments,
            r#"{"path":"a.rs"}"#
        );
        assert_eq!(
            seen,
            vec![
                StreamEvent::Text("Ich ".into()),
                StreamEvent::Text("lese.".into()),
                StreamEvent::ToolCallStarted {
                    name: "read_file".into()
                },
            ]
        );

        let raw = server.join().unwrap();
        assert!(raw.starts_with("POST /v1/chat/completions"));
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: bearer sk-test")
        );
        assert!(raw.contains("\"stream\":true"));
        assert!(raw.contains("\"tools\""));
    }

    #[tokio::test]
    async fn reports_http_errors_and_lists_models() {
        let (url, server) = serve_once(
            "401 Unauthorized",
            "application/json",
            r#"{"error":{"message":"No auth credentials found"}}"#.into(),
        );
        let client = ApiClient::new(&url, None, false).unwrap();
        let err = client.list_models().await.unwrap_err();
        assert!(
            matches!(&err, ApiError::Http { status: 401, message } if message == "No auth credentials found"),
            "{err}"
        );
        let raw = server.join().unwrap();
        assert!(raw.starts_with("GET /v1/models"));
        assert!(!raw.to_ascii_lowercase().contains("authorization"));

        let (url, server) = serve_once(
            "200 OK",
            "application/json",
            r#"{"data":[{"id":"llama3"},{"id":"qwen"}]}"#.into(),
        );
        let client = ApiClient::new(&url, None, false).unwrap();
        let models = client.list_models().await.unwrap();
        assert_eq!(models.len(), 2);
        server.join().unwrap();
    }
}
