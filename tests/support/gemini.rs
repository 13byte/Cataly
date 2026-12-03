//! A fake Gemini Live server on loopback (`DESIGN.md` 10.4):
//!
//! - WebSocket `GET /ws/…GenerativeService.BidiGenerateContent` with the key in `x-goog-api-key`:
//!   `setup` first, answered by `setupComplete`; base64 PCM in `realtimeInput.audio`; output audio
//!   in `serverContent.modelTurn` parts, transcripts, tool calls, grounding and `usageMetadata`;
//!   `goAway` and session resumption by handle on a new connection.
//! - `POST /v1beta/models/<model>:generateContent`: the summary model.
//!
//! Like the real API, the fake ends a connection with close code 1007 when a client message is
//! not one of the documented shapes, so a test fails on any field Gemini would refuse.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::missing_panics_doc,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::struct_excessive_bools,
    // As in the realtime fake: the handshake callback's error is tungstenite's response, and the
    // input frames read best as pairs of bytes.
    clippy::result_large_err,
    clippy::chunks_exact_to_as_chunks
)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::realtime::{b64, lock, read_request, respond, unb64};

/// The resumption handle the fake hands out before `goAway`, and the checkpoint after it, where a
/// session moves.
pub const HANDLE: &str = "handle-1";
pub const FRESH_HANDLE: &str = "handle-2";
/// Usage the `goAway` message carries: 100,000 audio input tokens.
pub const GO_AWAY_AUDIO_TOKENS: u64 = 100_000;

/// What the fake does.
#[derive(Debug, Clone, Default)]
pub struct Script {
    /// Output audio per owner turn, in ms (0: say nothing).
    pub reply_ms: u32,
    /// Output audio for a text turn (the greeting, a reply piece), in ms.
    pub turn_ms: u32,
    /// Speak a transcript covering a text turn's content after its last ": " (else "Okay.").
    pub cover_turns: bool,
    /// Function calls (name, args) made on the first owner turn of a new session.
    pub tools: Vec<(String, Value)>,
    /// Cancel the call at this index right after making them.
    pub cancel: Option<usize>,
    /// Google Search queries the first owner turn grounds on; reported twice, as Gemini may.
    pub search: Vec<String>,
    /// Hand out a resumption handle and announce the connection's end this long after setup.
    pub go_away_after_ms: Option<u32>,
    /// Refuse the setup by closing with this code and reason.
    pub refuse_setup: Option<(u16, String)>,
}

/// What the fake saw.
#[derive(Debug, Default)]
pub struct Log {
    /// `setup` per connection.
    pub setups: Vec<Value>,
    /// Request paths and their `x-goog-api-key`, WebSocket upgrades and POSTs alike.
    pub requests: Vec<(String, String)>,
    /// Client messages other than audio, with the connection index.
    pub messages: Vec<(usize, Value)>,
    /// Input audio bytes per connection.
    pub input_bytes: Vec<Vec<u8>>,
    /// Input audio MIME types seen.
    pub mime: Vec<String>,
    /// Summary requests: path and body.
    pub summaries: Vec<(String, Value)>,
    /// Why a client message was refused.
    pub rejected: Vec<String>,
    /// Function responses that named no open call.
    pub stray_responses: Vec<String>,
}

impl Log {
    /// Client messages carrying `kind` (`clientContent`, `toolResponse`, `realtimeInput`).
    pub fn messages_of(&self, kind: &str) -> Vec<Value> {
        self.messages
            .iter()
            .filter(|(_, v)| v.get(kind).is_some())
            .map(|(_, v)| v[kind].clone())
            .collect()
    }
}

/// A running fake.
pub struct Server {
    pub base: String,
    pub log: Arc<Mutex<Log>>,
}

/// Starts the fake on loopback.
pub async fn start(script: Script) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Log::default()));
    let (script, shared) = (Arc::new(script), Arc::clone(&log));
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (script, log) = (Arc::clone(&script), Arc::clone(&shared));
            tokio::spawn(async move { serve(stream, script, log).await });
        }
    });
    Server {
        base: format!("http://{addr}"),
        log,
    }
}

async fn serve(stream: TcpStream, script: Arc<Script>, log: Arc<Mutex<Log>>) {
    let mut head = [0u8; 4];
    if stream.peek(&mut head).await.is_err() {
        return;
    }
    if &head == b"GET " {
        websocket(stream, script, log).await;
    } else {
        summary(stream, log).await;
    }
}

async fn summary(mut stream: TcpStream, log: Arc<Mutex<Log>>) {
    let Some((head, body)) = read_request(&mut stream).await else {
        return;
    };
    let path = head
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let key = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("x-goog-api-key")
                .then(|| v.trim().to_string())
        })
        .unwrap_or_default();
    lock(&log).requests.push((path.clone(), key));
    if !(path.starts_with("/v1beta/models/") && path.ends_with(":generateContent")) {
        respond(&mut stream, 404, "{}").await;
        return;
    }
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    lock(&log).summaries.push((path, body));
    let answer = json!({
        "candidates": [{"content": {"role": "model", "parts": [
            {"text": "thinking it over", "thought": true},
            {"text": "Owner asked for the build status.\nThe lead got it."}]}}],
        "usageMetadata": {"promptTokenCount": 100, "candidatesTokenCount": 20},
    });
    respond(&mut stream, 200, &answer.to_string()).await;
}

/// Why a client message is not one Gemini accepts, if it is not.
pub fn invalid(v: &Value, first: bool) -> Option<String> {
    let Some(o) = v.as_object() else {
        return Some("not a JSON object".into());
    };
    if o.len() != 1 {
        return Some(format!(
            "exactly one message type expected, got {:?}",
            o.keys()
        ));
    }
    let only = |inner: &Value, allowed: &[&str]| -> Option<String> {
        let fields = inner.as_object()?;
        fields
            .keys()
            .find(|k| !allowed.contains(&k.as_str()))
            .map(|k| format!("Unknown name \"{k}\""))
    };
    let (kind, inner) = o.iter().next()?;
    match (kind.as_str(), first) {
        ("setup", true) => {
            if !inner["model"]
                .as_str()
                .is_some_and(|m| m.starts_with("models/"))
            {
                return Some("setup.model must be models/{model}".into());
            }
            only(
                inner,
                &[
                    "model",
                    "generationConfig",
                    "systemInstruction",
                    "tools",
                    "realtimeInputConfig",
                    "sessionResumption",
                    "contextWindowCompression",
                    "inputAudioTranscription",
                    "outputAudioTranscription",
                    "proactivity",
                    "historyConfig",
                ],
            )
        }
        (_, true) => Some("the first message must be setup".into()),
        ("realtimeInput", false) => {
            let fields = inner.as_object()?;
            if fields.len() != 1 {
                return Some("one realtime input per message".into());
            }
            if let Some(audio) = inner.get("audio") {
                return only(audio, &["data", "mimeType"]).or_else(|| {
                    (audio["data"].as_str().is_none() || audio["mimeType"].as_str().is_none())
                        .then(|| "audio needs data and mimeType".into())
                });
            }
            only(
                inner,
                &[
                    "audio",
                    "video",
                    "text",
                    "activityStart",
                    "activityEnd",
                    "audioStreamEnd",
                ],
            )
        }
        ("clientContent", false) => only(inner, &["turns", "turnComplete"]),
        ("toolResponse", false) => {
            let responses = inner["functionResponses"].as_array()?;
            responses.iter().find_map(|r| {
                only(r, &["id", "name", "response", "scheduling"]).or_else(|| {
                    (r["id"].as_str().is_none()
                        || r["name"].as_str().is_none()
                        || !r["response"].is_object())
                    .then(|| "a function response needs id, name and an object response".into())
                })
            })
        }
        (other, false) => Some(format!("unknown message type {other}")),
    }
}

async fn websocket(stream: TcpStream, script: Arc<Script>, log: Arc<Mutex<Log>>) {
    let seen = Arc::clone(&log);
    let callback = move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, resp| {
        let key = req
            .headers()
            .get("x-goog-api-key")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        lock(&seen)
            .requests
            .push((req.uri().path().to_string(), key));
        Ok(resp)
    };
    let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    let Some(Ok(Message::Text(first))) = ws.next().await else {
        return;
    };
    let first: Value = serde_json::from_str(first.as_str()).unwrap_or(Value::Null);
    if let Some(why) = invalid(&first, true) {
        refuse(&mut ws, &log, why).await;
        return;
    }
    let setup = first["setup"].clone();
    let index = {
        let mut l = lock(&log);
        l.setups.push(setup.clone());
        l.input_bytes.push(Vec::new());
        l.setups.len() - 1
    };
    if let Some((code, reason)) = &script.refuse_setup {
        let frame = CloseFrame {
            code: CloseCode::from(*code),
            reason: reason.clone().into(),
        };
        let _ = ws.close(Some(frame)).await;
        return;
    }
    let resumed = setup.pointer("/sessionResumption/handle").is_some();
    let mut fake = Fake::new(Arc::clone(&script), Arc::clone(&log), index, resumed);
    fake.emit(json!({"setupComplete": {}}));
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    loop {
        for v in fake.take() {
            // Like the real server, JSON goes out in binary frames.
            if ws
                .send(Message::binary(v.to_string().into_bytes()))
                .await
                .is_err()
            {
                return;
            }
        }
        tokio::select! {
            m = ws.next() => {
                let Some(Ok(m)) = m else { return };
                let Message::Text(t) = m else { continue };
                let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
                if let Some(why) = invalid(&v, false) {
                    refuse(&mut ws, &log, why).await;
                    return;
                }
                fake.message(&v);
            }
            _ = tick.tick() => fake.tick(Instant::now()),
        }
    }
}

async fn refuse<S>(ws: &mut tokio_tungstenite::WebSocketStream<S>, log: &Mutex<Log>, why: String)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    lock(log).rejected.push(why.clone());
    let frame = CloseFrame {
        code: CloseCode::from(1007),
        reason: format!("Invalid JSON payload: {why}").into(),
    };
    let _ = ws.close(Some(frame)).await;
}

fn tone(ms: u32) -> Vec<i16> {
    (0..ms * 24)
        .map(|i| ((f64::from(i) * 0.13).sin() * 6000.0) as i16)
        .collect()
}

/// One connection's scripted session.
struct Fake {
    script: Arc<Script>,
    log: Arc<Mutex<Log>>,
    index: usize,
    resumed: bool,
    out: Vec<Value>,
    loud_ms: u32,
    quiet_ms: u32,
    turns: u32,
    awaiting: Vec<String>,
    opened: Instant,
    went_away: Option<Instant>,
    fresh_sent: bool,
}

impl Fake {
    fn new(script: Arc<Script>, log: Arc<Mutex<Log>>, index: usize, resumed: bool) -> Self {
        Self {
            script,
            log,
            index,
            resumed,
            out: Vec::new(),
            loud_ms: 0,
            quiet_ms: 0,
            turns: 0,
            awaiting: Vec::new(),
            opened: Instant::now(),
            went_away: None,
            fresh_sent: false,
        }
    }

    fn take(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.out)
    }

    fn emit(&mut self, v: Value) {
        self.out.push(v);
    }

    /// Says `text` with `ms` of audio, then ends the turn with its usage.
    fn speak(&mut self, text: &str, ms: u32) {
        for word in text.split_inclusive(' ') {
            self.emit(json!({"serverContent": {"outputTranscription": {"text": word}}}));
        }
        for chunk in tone(ms).chunks(2400) {
            let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
            self.emit(
                json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {
                "mimeType": "audio/pcm;rate=24000", "data": b64(&bytes)}}]}}}),
            );
        }
        self.emit(json!({
            "serverContent": {"generationComplete": true, "turnComplete": true},
            "usageMetadata": {
                "promptTokenCount": 1000,
                "promptTokensDetails": [{"modality": "AUDIO", "tokenCount": 800},
                    {"modality": "TEXT", "tokenCount": 200}],
                "responseTokenCount": 500,
                "responseTokensDetails": [{"modality": "AUDIO", "tokenCount": 500}],
                "totalTokenCount": 1500,
            },
        }));
    }

    fn message(&mut self, v: &Value) {
        if let Some(audio) = v.pointer("/realtimeInput/audio") {
            let bytes = unb64(audio["data"].as_str().unwrap_or(""));
            {
                let mut l = lock(&self.log);
                l.mime
                    .push(audio["mimeType"].as_str().unwrap_or("").to_string());
                l.input_bytes[self.index].extend_from_slice(&bytes);
            }
            self.audio(&bytes);
            return;
        }
        lock(&self.log).messages.push((self.index, v.clone()));
        if let Some(turns) = v.pointer("/clientContent/turns") {
            let text = turns[0]["parts"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string();
            let said = if self.script.cover_turns {
                text.rsplit(": ").next().unwrap_or("").to_string()
            } else {
                "Okay.".to_string()
            };
            let ms = self.script.turn_ms;
            self.speak(&format!("{said} "), ms);
        }
        if let Some(responses) = v
            .pointer("/toolResponse/functionResponses")
            .and_then(Value::as_array)
        {
            for r in responses {
                let id = r["id"].as_str().unwrap_or("").to_string();
                if self.awaiting.contains(&id) {
                    self.awaiting.retain(|a| *a != id);
                } else {
                    lock(&self.log).stray_responses.push(id);
                }
            }
            if self.awaiting.is_empty() {
                let ms = self.script.reply_ms;
                self.speak("Done. ", ms);
            }
        }
    }

    fn audio(&mut self, bytes: &[u8]) {
        let samples: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        for frame in samples.chunks(480) {
            let rms = (frame.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>()
                / frame.len().max(1) as f64)
                .sqrt();
            if rms > 600.0 {
                self.loud_ms += 20;
                self.quiet_ms = 0;
            } else {
                self.quiet_ms += 20;
                if self.loud_ms >= 200 && self.quiet_ms >= 300 {
                    self.loud_ms = 0;
                    self.turn();
                }
            }
        }
    }

    fn turn(&mut self) {
        self.turns += 1;
        self.emit(json!({"serverContent": {"inputTranscription": {"text": "check the build "}}}));
        // Searches and calls come on the owner's first turn of the first connection only.
        let first = self.turns == 1 && !self.resumed && self.index == 0;
        if first && !self.script.search.is_empty() {
            let grounding = json!({"serverContent": {"groundingMetadata": {
                "webSearchQueries": self.script.search}}});
            self.emit(grounding.clone());
            self.emit(grounding);
        }
        if first && !self.script.tools.is_empty() {
            let calls: Vec<Value> = self
                .script
                .tools
                .iter()
                .enumerate()
                .map(|(i, (name, args))| json!({"id": format!("fc_{i}"), "name": name, "args": args}))
                .collect();
            self.awaiting = (0..calls.len()).map(|i| format!("fc_{i}")).collect();
            self.emit(json!({"toolCall": {"functionCalls": calls}}));
            if let Some(i) = self.script.cancel {
                let id = format!("fc_{i}");
                self.awaiting.retain(|a| *a != id);
                self.emit(json!({"toolCallCancellation": {"ids": [id]}}));
                // The model goes on talking, as Gemini does when the owner speaks over a call.
                let ms = self.script.turn_ms;
                self.speak("One moment. ", ms);
            }
            return;
        }
        let ms = self.script.reply_ms;
        if ms > 0 {
            self.speak("Sure, here you go. ", ms);
        }
    }

    fn tick(&mut self, now: Instant) {
        if let Some(after) = self.script.go_away_after_ms
            && !self.resumed
            && self.went_away.is_none()
            && now.duration_since(self.opened) >= Duration::from_millis(u64::from(after))
        {
            self.went_away = Some(now);
            self.emit(json!({"sessionResumptionUpdate": {"newHandle": HANDLE, "resumable": true}}));
            self.emit(json!({"goAway": {"timeLeft": "60s"}, "usageMetadata": {
                "promptTokenCount": GO_AWAY_AUDIO_TOKENS,
                "promptTokensDetails": [{"modality": "AUDIO", "tokenCount": GO_AWAY_AUDIO_TOKENS}]}}));
        }
        if let Some(at) = self.went_away
            && !self.fresh_sent
            && now.duration_since(at) >= Duration::from_millis(300)
        {
            self.fresh_sent = true;
            self.emit(
                json!({"sessionResumptionUpdate": {"newHandle": FRESH_HANDLE, "resumable": true}}),
            );
        }
    }
}
