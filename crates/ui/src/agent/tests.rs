//! Integrationstests des Agent-Ablaufs gegen einen lokalen Skript-Server.
//!
//! Die App läuft ohne Fenster mit temporären Ordnern und einem reinen
//! Datei-Secret-Store – es werden weder echte Daten noch der Keyring berührt.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aiapp_core::{ModelRef, ProviderConfig, ProviderKind, Role, ToolState};
use aiapp_storage::{AppPaths, SecretStore};
use eframe::egui;
use serde_json::{Value, json};

use crate::app::AiApp;

/// Startet einen Server, der die Antworten der Reihe nach ausliefert und
/// alle Anfrage-Bodys mitschreibt.
fn script_server(responses: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for body in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + len {
                        log.lock().unwrap().push(text[end + 4..].to_owned());
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (url, seen)
}

fn sse(chunks: &[Value]) -> String {
    let mut out = String::new();
    for c in chunks {
        out.push_str(&format!("data: {c}\n\n"));
    }
    out.push_str("data: [DONE]\n\n");
    out
}

fn text_reply(text: &str) -> String {
    sse(&[json!({"choices":[{"delta":{"content":text},"finish_reason":"stop"}]})])
}

fn tool_reply(calls: &[(&str, &str, Value)]) -> String {
    let deltas: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(i, (id, name, args))| {
            json!({"index": i, "id": id, "type": "function",
                   "function": {"name": name, "arguments": args.to_string()}})
        })
        .collect();
    sse(&[json!({"choices":[{"delta":{"tool_calls": deltas},"finish_reason":"tool_calls"}]})])
}

struct Fixture {
    app: AiApp,
    project_dir: tempfile::TempDir,
    _data_dir: tempfile::TempDir,
}

fn fixture(url: &str) -> Fixture {
    let data_dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::under(data_dir.path());
    let secrets = SecretStore::file_only(data_dir.path().join("secrets.json"));
    let mut app = AiApp::with_paths(&egui::Context::default(), Some(paths), Some(secrets));

    app.add_project();
    let pi = app.workspace.projects.len() - 1;
    app.workspace.projects[pi].path = Some(project_dir.path().to_path_buf());
    app.settings.providers.push(ProviderConfig {
        id: "mock".into(),
        name: "Mock".into(),
        kind: ProviderKind::OpenAiCompatible,
        base_url: url.into(),
        enabled: true,
    });
    app.settings.model = Some(ModelRef {
        provider_id: "mock".into(),
        model_id: "test-model".into(),
    });
    Fixture {
        app,
        project_dir,
        _data_dir: data_dir,
    }
}

/// Verarbeitet Hintergrund-Meldungen, bis `done` erfüllt ist.
fn pump(app: &mut AiApp, what: &str, done: impl Fn(&AiApp) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "Zeitüberschreitung: {what}"
        );
        app.poll_agent();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn reads_file_automatically_and_continues() {
    let (url, requests) = script_server(vec![
        tool_reply(&[("c1", "read_file", json!({"path": "a.txt"}))]),
        text_reply("Die Zahl ist 42."),
    ]);
    let mut f = fixture(&url);
    std::fs::write(f.project_dir.path().join("a.txt"), "geheimnis 42\n").unwrap();

    f.app.composer.text = "Was steht in a.txt?".into();
    f.app.send_message();
    pump(&mut f.app, "Agent fertig", |a| a.agent.run.is_none());

    let messages = &f.app.workspace.session().unwrap().messages;
    let roles: Vec<Role> = messages.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        vec![Role::User, Role::Assistant, Role::Tool, Role::Assistant]
    );
    let run = messages[2].meta.tool.as_ref().unwrap();
    assert_eq!(run.state, ToolState::Done);
    assert_eq!(run.result.as_deref(), Some("geheimnis 42"));
    assert_eq!(messages[3].content, "Die Zahl ist 42.");
    assert_eq!(messages[3].meta.model.as_deref(), Some("mock/test-model"));

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let second: Value = serde_json::from_str(&requests[1]).unwrap();
    let last = second["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["role"], "tool");
    assert_eq!(last["tool_call_id"], "c1");
    assert_eq!(last["content"], "geheimnis 42");
    assert!(second["tools"].as_array().unwrap().len() >= 6);
}

#[test]
fn waits_for_approval_then_writes_and_continues() {
    let (url, requests) = script_server(vec![
        tool_reply(&[
            (
                "w1",
                "write_file",
                json!({"path": "neu/datei.txt", "content": "hallo\n"}),
            ),
            ("r1", "run_command", json!({"command": "rm -rf ."})),
        ]),
        text_reply("Erledigt."),
    ]);
    let mut f = fixture(&url);

    f.app.composer.text = "Lege eine Datei an".into();
    f.app.send_message();
    pump(&mut f.app, "Freigaben offen", |a| {
        a.agent.run.as_ref().is_some_and(|r| !r.streaming)
            && a.workspace
                .session()
                .is_some_and(|s| s.messages.iter().filter(|m| m.meta.tool.is_some()).count() == 2)
    });

    // Noch nichts geschrieben, beide Aufrufe warten.
    assert!(!f.project_dir.path().join("neu/datei.txt").exists());
    let ids: Vec<_> = f
        .app
        .workspace
        .session()
        .unwrap()
        .messages
        .iter()
        .filter(|m| m.meta.tool.is_some())
        .map(|m| {
            assert_eq!(
                m.meta.tool.as_ref().unwrap().state,
                ToolState::AwaitingApproval
            );
            m.id
        })
        .collect();

    f.app.approve_tool(ids[0], true);
    assert_eq!(requests.lock().unwrap().len(), 1, "wartet noch auf Befehl");
    f.app.approve_tool(ids[1], false);
    pump(&mut f.app, "Agent fertig", |a| a.agent.run.is_none());

    assert_eq!(
        std::fs::read_to_string(f.project_dir.path().join("neu/datei.txt")).unwrap(),
        "hallo\n"
    );
    let messages = &f.app.workspace.session().unwrap().messages;
    let states: Vec<ToolState> = messages
        .iter()
        .filter_map(|m| m.meta.tool.as_ref().map(|t| t.state))
        .collect();
    assert_eq!(states, vec![ToolState::Done, ToolState::Rejected]);
    assert_eq!(messages.last().unwrap().content, "Erledigt.");

    let second: Value = serde_json::from_str(&requests.lock().unwrap()[1]).unwrap();
    let tool_results: Vec<&Value> = second["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .collect();
    assert_eq!(tool_results.len(), 2);
    assert!(
        tool_results[1]["content"]
            .as_str()
            .unwrap()
            .contains("rejected")
    );
}

#[test]
fn stop_cancels_open_approvals() {
    let (url, requests) = script_server(vec![tool_reply(&[(
        "r1",
        "run_command",
        json!({"command": "echo hi > x"}),
    )])]);
    let mut f = fixture(&url);
    f.app.composer.text = "Schreib was".into();
    f.app.send_message();
    pump(&mut f.app, "Freigabe offen", |a| {
        a.agent.run.as_ref().is_some_and(|r| !r.streaming)
            && a.workspace
                .session()
                .is_some_and(|s| s.messages.iter().any(|m| m.meta.tool.is_some()))
    });
    f.app.cancel_run();
    assert!(f.app.agent.run.is_none());
    let run = f
        .app
        .workspace
        .session()
        .unwrap()
        .messages
        .iter()
        .find_map(|m| m.meta.tool.clone())
        .unwrap();
    assert_eq!(run.state, ToolState::Cancelled);
    assert!(!f.project_dir.path().join("x").exists());
    assert_eq!(requests.lock().unwrap().len(), 1);
}

/// Liefert eine kleine HTML-Seite (beliebig viele Anfragen).
fn html_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = "<!doctype html><title>Agentenseite</title><p>Geheimer Text 7</p>\
                        <button>Absenden</button>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    url
}

fn last_tool(app: &AiApp) -> Option<(aiapp_core::MessageId, ToolState)> {
    app.workspace
        .session()?
        .messages
        .iter()
        .rev()
        .find_map(|m| m.meta.tool.as_ref().map(|t| (m.id, t.state)))
}

/// Browser-Werkzeuge mit echtem Chrome (headless, temporäres Profil);
/// übersprungen, wenn kein Chrome installiert ist.
#[test]
fn browser_tools_respect_approvals() {
    if aiapp_browser::find_executable("").is_none() {
        eprintln!("kein Chrome gefunden – Test übersprungen");
        return;
    }
    let page = html_server();
    let (url, requests) = script_server(vec![
        tool_reply(&[("b1", "browser_open", json!({"url": page}))]),
        tool_reply(&[("b2", "browser_read", json!({}))]),
        tool_reply(&[("b3", "browser_click", json!({"element": 1}))]),
        text_reply("Erledigt."),
    ]);
    let mut f = fixture(&url);
    assert!(f.app.settings.browser.headless && !f.app.settings.browser.auto_navigate);

    f.app.composer.text = "Lies die Seite".into();
    f.app.send_message();

    // 1. Öffnen braucht eine Freigabe.
    pump(&mut f.app, "Öffnen wartet", |a| {
        last_tool(a).is_some_and(|(_, s)| s == ToolState::AwaitingApproval)
    });
    let (open_id, _) = last_tool(&f.app).unwrap();
    f.app.approve_tool(open_id, true);

    // 2. Lesen läuft automatisch, 3. der Klick wartet wieder.
    pump(&mut f.app, "Klick wartet", |a| {
        last_tool(a).is_some_and(|(id, s)| id != open_id && s == ToolState::AwaitingApproval)
    });
    let (click_id, _) = last_tool(&f.app).unwrap();
    let card = f
        .app
        .workspace
        .session()
        .unwrap()
        .messages
        .iter()
        .find(|m| m.id == click_id)
        .unwrap()
        .content
        .clone();
    assert!(card.contains("button „Absenden“"), "{card}");
    f.app.approve_tool(click_id, false);
    pump(&mut f.app, "Agent fertig", |a| a.agent.run.is_none());

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    let first: Value = serde_json::from_str(&requests[0]).unwrap();
    let names: Vec<&str> = first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .collect();
    assert!(names.contains(&"browser_open") && names.contains(&"read_file"));
    assert!(requests[1].contains("Agentenseite"), "{}", requests[1]);
    assert!(requests[2].contains("Geheimer Text 7"), "{}", requests[2]);
    assert!(requests[3].contains("rejected"), "{}", requests[3]);

    assert_eq!(f.app.browser.info.as_ref().unwrap().title, "Agentenseite");
    assert!(f.app.browser.log.iter().all(|e| e.ok), "Log mit Fehlern");
    let handle = f.app.browser.handle.clone();
    assert_eq!(f.app.agent.block_on(handle.close()), Some(true));
}
