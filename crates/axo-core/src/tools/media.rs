//! Media tools that talk to the model provider directly.
//!
//! `image_generate` and `text_to_speech` hit the provider's OpenAI-compatible
//! endpoints and write a file; `vision_analyze` sends an image to the multimodal
//! chat endpoint. All three need the same key the agent already uses, so a
//! configured agent gains them for free. The video pair has no provider in this
//! build and says so.

use base64::Engine;
use serde_json::{json, Value};

use super::{arg_str, require_str, ToolError, ToolExecutor, ToolOutcome};

const IMAGE_DIR: &str = "axo-images";
const TTS_DIR: &str = "axo-tts";

impl ToolExecutor {
    fn provider(&self) -> Result<&crate::llm::LlmClient, ToolError> {
        self.media.as_deref().ok_or_else(|| {
            ToolError::Unavailable(
                "this tool calls the model provider; start axo with AXO_API_KEY (or OPENAI_API_KEY) set".into(),
            )
        })
    }

    fn endpoint(&self, provider: &crate::llm::LlmClient, path: &str) -> String {
        let config = provider.config();
        let base = config.base_url.trim_end_matches('/');
        let base = base.trim_end_matches("/chat/completions");
        format!("{base}{path}")
    }

    pub(super) async fn image_generate(&self, args: &Value) -> ToolOutcome {
        let provider = self.provider()?;
        let prompt = require_str(args, "prompt")?;
        let size = match arg_str(args, "aspect_ratio").unwrap_or("1:1") {
            "16:9" | "3:2" => "1536x1024",
            "9:16" | "2:3" => "1024x1536",
            _ => "1024x1024",
        };
        let model = std::env::var("AXO_IMAGE_MODEL").unwrap_or_else(|_| "gpt-image-1".to_string());
        let response = self
            .http
            .post(self.endpoint(provider, "/images/generations"))
            .bearer_auth(provider.config().api_key)
            .json(&json!({ "model": model, "prompt": prompt, "size": size, "n": 1 }))
            .send()
            .await
            .map_err(|err| ToolError::Failed(format!("image request failed: {err}")))?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|err| {
            ToolError::Failed(format!("image endpoint returned invalid json: {err}"))
        })?;
        if !status.is_success() {
            return Err(ToolError::Failed(format!(
                "image endpoint returned {status}: {}",
                body.get("error").map(|e| e.to_string()).unwrap_or_default()
            )));
        }
        let encoded = body
            .get("data")
            .and_then(|d| d.get(0))
            .and_then(|first| first.get("b64_json"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                ToolError::Failed("image endpoint returned no b64_json payload".into())
            })?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .map_err(|err| ToolError::Failed(format!("invalid image payload: {err}")))?;
        let dir = self.workdir.join(IMAGE_DIR);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.png", timestamp()));
        std::fs::write(&path, &bytes)?;
        Ok(format!(
            "saved {} ({} bytes) for prompt: {prompt}",
            path.display(),
            bytes.len()
        ))
    }

    pub(super) async fn text_to_speech(&self, args: &Value) -> ToolOutcome {
        let provider = self.provider()?;
        let text = require_str(args, "text")?;
        let output = arg_str(args, "output_path")
            .map(|path| self.resolve(path))
            .unwrap_or_else(|| {
                self.workdir
                    .join(TTS_DIR)
                    .join(format!("{}.mp3", timestamp()))
            });
        let mut body = json!({
            "model": std::env::var("AXO_TTS_MODEL").unwrap_or_else(|_| "gpt-4o-mini-tts".into()),
            "voice": "alloy",
            "input": text,
        });
        if let Some(speed) = args.get("speed").and_then(Value::as_f64) {
            body["speed"] = json!(speed.clamp(0.25, 4.0));
        }
        if let Some(instructions) = arg_str(args, "instructions") {
            body["instructions"] = json!(instructions);
        }
        let response = self
            .http
            .post(self.endpoint(provider, "/audio/speech"))
            .bearer_auth(provider.config().api_key)
            .json(&body)
            .send()
            .await
            .map_err(|err| ToolError::Failed(format!("speech request failed: {err}")))?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|err| ToolError::Failed(format!("speech response failed: {err}")))?;
        if !status.is_success() {
            return Err(ToolError::Failed(format!(
                "speech endpoint returned {status}: {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(300)
                    .collect::<String>()
            )));
        }
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&output, &bytes)?;
        Ok(format!(
            "wrote {} ({} bytes)",
            output.display(),
            bytes.len()
        ))
    }

    pub(super) async fn vision_analyze(&self, args: &Value) -> ToolOutcome {
        let provider = self.provider()?;
        let image = require_str(args, "image_url")?;
        let question = arg_str(args, "question").unwrap_or("Describe this image in detail.");
        let data_url =
            if image.starts_with("data:") {
                image.to_string()
            } else {
                let response =
                    self.http.get(image).send().await.map_err(|err| {
                        ToolError::Failed(format!("image download failed: {err}"))
                    })?;
                if !response.status().is_success() {
                    return Err(ToolError::Failed(format!(
                        "image download returned {}",
                        response.status()
                    )));
                }
                let mime = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("image/png")
                    .to_string();
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|err| ToolError::Failed(format!("image download failed: {err}")))?;
                format!(
                    "data:{mime};base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&bytes)
                )
            };

        let body = json!({
            "model": provider.config().model,
            "max_tokens": 1024,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": question },
                    { "type": "image_url", "image_url": { "url": data_url } }
                ]
            }]
        });
        let response = self
            .http
            .post(self.endpoint(provider, "/chat/completions"))
            .bearer_auth(provider.config().api_key)
            .json(&body)
            .send()
            .await
            .map_err(|err| ToolError::Failed(format!("vision request failed: {err}")))?;
        let status = response.status();
        let payload: Value = response.json().await.map_err(|err| {
            ToolError::Failed(format!("vision endpoint returned invalid json: {err}"))
        })?;
        if !status.is_success() {
            return Err(ToolError::Failed(format!(
                "vision endpoint returned {status}"
            )));
        }
        let answer = payload
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("(the model returned no description)");
        Ok(answer.to_string())
    }

    pub(super) async fn video_analyze(&self, _args: &Value) -> ToolOutcome {
        Err(ToolError::Unavailable(
            "video_analyze needs a video-capable provider; use vision_analyze on extracted frames with `terminal` + ffmpeg"
                .into(),
        ))
    }

    pub(super) async fn video_generate(&self, _args: &Value) -> ToolOutcome {
        Err(ToolError::Unavailable(
            "video_generate needs a video provider (no OpenAI-compatible video endpoint is configured)".into(),
        ))
    }
}

fn timestamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-media-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn media_tools_explain_the_missing_provider() {
        let (executor, dir) = executor("nokey");
        for tool in ["image_generate", "text_to_speech", "vision_analyze"] {
            let result = executor
                .execute(
                    tool,
                    r#"{"prompt":"x","text":"x","image_url":"https://example.com/a.png"}"#,
                )
                .await;
            assert!(!result.ok, "{tool} should need a provider");
            assert!(result.content.contains("AXO_API_KEY"), "{}", result.content);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn video_tools_state_what_is_missing() {
        let (executor, dir) = executor("video");
        let analyze = executor
            .execute(
                "video_analyze",
                r#"{"video_url":"https://x/y.mp4","question":"?"}"#,
            )
            .await;
        assert!(!analyze.ok);
        assert!(analyze.content.contains("ffmpeg") || analyze.content.contains("video"));
        let generate = executor
            .execute("video_generate", r#"{"prompt":"a cat"}"#)
            .await;
        assert!(!generate.ok);
        assert!(generate.content.contains("video provider"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn endpoints_are_derived_from_the_chat_url() {
        let client = crate::llm::LlmClient::new(crate::llm::LlmConfig::new(
            "https://api.example.com/v1",
            "key",
            "model",
        ))
        .unwrap();
        let executor = ToolExecutor::with_home("/tmp", "/tmp/.axo");
        assert_eq!(
            executor.endpoint(&client, "/images/generations"),
            "https://api.example.com/v1/images/generations"
        );
    }
}
