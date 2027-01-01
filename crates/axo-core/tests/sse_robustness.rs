//! The stream parser has to survive real provider quirks, not just a friendly
//! mock: chunked transfer encoding, keep-alive comments, CRLF frame separators,
//! and a multi-byte character split across two TCP writes.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use axo_core::{ChatMessage, LlmClient, LlmConfig, StreamDelta};
use futures::StreamExt;

/// Serves one response, then closes the connection.
fn serve_once(frames: Vec<Vec<u8>>) -> String {
    serve_with_gaps(
        frames
            .into_iter()
            .map(|frame| (std::time::Duration::from_millis(10), frame))
            .collect(),
    )
}

/// Serves frames with a pause before each one, so a test can check that deltas
/// arrive while the response is still open instead of at EOF.
fn serve_with_gaps(frames: Vec<(std::time::Duration, Vec<u8>)>) -> String {
    serve_with_gaps_then_hold(frames, std::time::Duration::ZERO)
}

/// The same, but keeps the connection open and silent for `hold` afterwards —
/// a stalled provider, which must fail on the idle budget instead of hanging.
fn serve_with_gaps_then_hold(
    frames: Vec<(std::time::Duration, Vec<u8>)>,
    hold: std::time::Duration,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut socket);
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\n\
                  content-type: text/event-stream\r\n\
                  transfer-encoding: chunked\r\n\
                  connection: close\r\n\r\n",
            )
            .unwrap();
        for (gap, frame) in frames {
            std::thread::sleep(gap);
            // One chunk per write, so the parser sees exactly these breaks.
            socket
                .write_all(format!("{:x}\r\n", frame.len()).as_bytes())
                .unwrap();
            socket.write_all(&frame).unwrap();
            socket.write_all(b"\r\n").unwrap();
            socket.flush().unwrap();
        }
        std::thread::sleep(hold);
        socket.write_all(b"0\r\n\r\n").unwrap();
    });
    format!("http://{addr}")
}

/// Serves one response with a caller-chosen content type and body.
fn serve_plain(content_type: &str, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let content_type = content_type.to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut socket);
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        socket.write_all(head.as_bytes()).unwrap();
        socket.write_all(body.as_bytes()).unwrap();
    });
    format!("http://{addr}")
}

fn read_request(socket: &mut TcpStream) {
    let mut buffer = [0u8; 1024];
    let mut seen = Vec::new();
    loop {
        let read = socket.read(&mut buffer).unwrap_or(0);
        if read == 0 {
            break;
        }
        seen.extend_from_slice(&buffer[..read]);
        if seen.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
}

async fn collect(base_url: &str) -> Vec<StreamDelta> {
    let config = LlmConfig::new(base_url, "test-key", "test-model");
    let client = LlmClient::new(config).unwrap();
    let mut stream = client
        .stream_chat(&[ChatMessage::user("halo")], &[])
        .await
        .unwrap();
    let mut deltas = Vec::new();
    while let Some(item) = stream.next().await {
        deltas.push(item.unwrap());
    }
    deltas
}

fn text_of(deltas: &[StreamDelta]) -> String {
    deltas
        .iter()
        .filter_map(|delta| match delta {
            StreamDelta::Content(chunk) => Some(chunk.as_str()),
            _ => None,
        })
        .collect()
}

fn content_frame(text: &str) -> Vec<u8> {
    format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n").into_bytes()
}

#[tokio::test]
async fn a_character_split_across_chunks_survives() {
    let payload = content_frame("emoji 🎉 dan aksen é selesai");
    let emoji = find(&payload, "🎉".as_bytes()).unwrap() + 2;
    let accent = find(&payload, "é".as_bytes()).unwrap() + 1;
    let base = serve_once(vec![
        payload[..emoji].to_vec(),
        payload[emoji..accent].to_vec(),
        payload[accent..].to_vec(),
    ]);

    let text = text_of(&collect(&base).await);
    assert_eq!(text, "emoji 🎉 dan aksen é selesai");
    assert!(
        !text.contains('\u{FFFD}'),
        "a split character must not become a replacement character"
    );
}

#[tokio::test]
async fn crlf_frames_and_keepalives_are_understood() {
    let base = serve_once(vec![
        b": keep-alive\r\n\r\n".to_vec(),
        br#"data: {"choices":[{"delta":{"content":"sa"}}]}"#.to_vec(),
        b"\r\n\r\n".to_vec(),
        b": ping\r\n\r\nevent: message\r\n\r\n".to_vec(),
        br#"data: {"choices":[{"delta":{"content":"tu"}}]}"#.to_vec(),
        b"\r\n\r\n".to_vec(),
    ]);

    assert_eq!(text_of(&collect(&base).await), "satu");
}

#[tokio::test]
async fn crlf_frames_stream_instead_of_waiting_for_the_end() {
    let pause = std::time::Duration::from_millis(600);
    let base = serve_with_gaps(vec![
        (
            std::time::Duration::ZERO,
            br#"data: {"choices":[{"delta":{"content":"satu"}}]}"#
                .iter()
                .copied()
                .chain(*b"\r\n\r\n")
                .collect(),
        ),
        (pause, b"data: [DONE]\r\n\r\n".to_vec()),
    ]);

    let config = LlmConfig::new(&base, "test-key", "test-model");
    let client = LlmClient::new(config).unwrap();
    let started = std::time::Instant::now();
    let mut stream = client
        .stream_chat(&[ChatMessage::user("halo")], &[])
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    let waited = started.elapsed();
    assert_eq!(first, StreamDelta::Content("satu".into()));
    assert!(
        waited < pause,
        "a CRLF frame must be parsed as it arrives, not held until EOF (waited {waited:?})"
    );
}

#[tokio::test]
async fn a_tool_call_split_over_chunks_is_assembled() {
    let base = serve_once(vec![
        br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_9","function":{"name":"terminal","arguments":""}}]}}]}"#.to_vec(),
        b"\n\n".to_vec(),
        br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"comm"}}]}}]}"#.to_vec(),
        b"\n\n".to_vec(),
        br#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"and\":\"ls\"}"}}]}}]}"#.to_vec(),
        b"\n\n".to_vec(),
        br#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#.to_vec(),
        b"\n\n".to_vec(),
        b"data: [DONE]\n\n".to_vec(),
    ]);

    let mut id = None;
    let mut name = None;
    let mut arguments = String::new();
    let mut finish = None;
    for delta in collect(&base).await {
        match delta {
            StreamDelta::ToolCall {
                id: chunk_id,
                name: chunk_name,
                arguments: chunk_arguments,
                index,
            } => {
                assert_eq!(index, 0);
                if let Some(chunk_id) = chunk_id {
                    id = Some(chunk_id);
                }
                if let Some(chunk_name) = chunk_name {
                    name = Some(chunk_name);
                }
                if let Some(chunk_arguments) = chunk_arguments {
                    arguments.push_str(&chunk_arguments);
                }
            }
            StreamDelta::Finish(reason) => finish = Some(reason),
            _ => {}
        }
    }
    assert_eq!(id.as_deref(), Some("call_9"));
    assert_eq!(name.as_deref(), Some("terminal"));
    assert_eq!(arguments, r#"{"command":"ls"}"#);
    assert_eq!(finish.as_deref(), Some("tool_calls"));
}

#[tokio::test]
async fn a_provider_error_frame_becomes_a_clean_failure() {
    let base = serve_once(vec![
        br#"data: {"error":{"message":"context length exceeded"}}"#.to_vec(),
        b"\n\n".to_vec(),
    ]);
    let config = LlmConfig::new(&base, "test-key", "test-model");
    let client = LlmClient::new(config).unwrap();
    let mut stream = client
        .stream_chat(&[ChatMessage::user("halo")], &[])
        .await
        .unwrap();
    let first = stream.next().await.unwrap();
    let failure = first.expect_err("an error is expected");
    let message = format!("{failure}");
    assert!(
        message.contains("context length exceeded"),
        "the provider message must reach the user: {message}"
    );
}

#[tokio::test]
async fn a_plain_200_is_an_error_not_an_empty_answer() {
    // Seen in the wild: a wrong URL or a proxy answers 200 with a short text
    // body. Treating that as a finished stream produced a blank reply and no
    // error at all, which is the hardest failure to debug on a phone.
    let base = serve_plain("text/plain", "OK");
    let config = LlmConfig::new(&base, "test-key", "test-model");
    let client = LlmClient::new(config).unwrap();
    let failure = match client.stream_chat(&[ChatMessage::user("halo")], &[]).await {
        Ok(_) => panic!("a non-SSE 200 must not pass as a successful turn"),
        Err(failure) => failure,
    };
    let message = format!("{failure}");
    assert!(
        message.contains("event stream") && message.contains("OK"),
        "the error must name the content type and show the body: {message}"
    );
}

#[tokio::test]
async fn a_slow_but_steady_stream_is_not_cut_off() {
    // The idle budget is one second here, while the response keeps trickling
    // for two. A total-request timeout would kill this legitimate turn.
    let frame = |text: &str| {
        format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\n")
    };
    let frames: Vec<(std::time::Duration, Vec<u8>)> = (0..5)
        .map(|i| {
            (
                std::time::Duration::from_millis(400),
                frame(&format!("k{i}")).into_bytes(),
            )
        })
        .collect();
    let base = serve_with_gaps(frames);

    let mut config = LlmConfig::new(&base, "test-key", "test-model");
    config.timeout_secs = 1;
    let client = LlmClient::new(config).unwrap();
    let mut stream = client
        .stream_chat(&[ChatMessage::user("halo")], &[])
        .await
        .unwrap();

    let mut seen = String::new();
    while let Some(item) = stream.next().await {
        if let StreamDelta::Content(text) = item.unwrap() {
            seen.push_str(&text);
        }
    }
    assert_eq!(seen, "k0k1k2k3k4");
}

#[tokio::test]
async fn a_stalled_stream_fails_on_the_idle_budget() {
    let frames = vec![(
        std::time::Duration::ZERO,
        b"data: {\"choices\":[{\"delta\":{\"content\":\"awal\"}}]}\n\n".to_vec(),
    )];
    let base = serve_with_gaps_then_hold(frames, std::time::Duration::from_secs(3));

    let mut config = LlmConfig::new(&base, "test-key", "test-model");
    config.timeout_secs = 1;
    let client = LlmClient::new(config).unwrap();
    let mut stream = client
        .stream_chat(&[ChatMessage::user("halo")], &[])
        .await
        .unwrap();

    assert_eq!(
        stream.next().await.unwrap().unwrap(),
        StreamDelta::Content("awal".into())
    );
    let failure = match stream.next().await {
        Some(Err(failure)) => failure,
        other => panic!("a silent provider must fail, got {other:?}"),
    };
    assert!(
        format!("{failure}").contains("timeout"),
        "the error must name a timeout: {failure}"
    );
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
