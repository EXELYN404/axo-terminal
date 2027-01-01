//! `discord` and `discord_admin`: talking to a Discord bot over the REST API.
//!
//! No gateway connection is opened — this is a terminal agent, not a bot host.
//! `DISCORD_BOT_TOKEN` enables the read/write actions a coding agent actually
//! needs: post a message, read a channel, delete or edit a message, list
//! channels and guilds. Everything else says exactly which action is missing.

use serde_json::{json, Value};

use super::{arg_str, arg_usize, require_str, ToolError, ToolExecutor, ToolOutcome};

const API: &str = "https://discord.com/api/v10";
const ACTIONS: &str = "send_message, messages, delete_message, edit_message, list_channels, list_guilds, add_reaction";

impl ToolExecutor {
    fn discord_token(&self) -> Result<String, ToolError> {
        std::env::var("DISCORD_BOT_TOKEN")
            .ok()
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| {
                ToolError::Unavailable("set DISCORD_BOT_TOKEN to let AXO talk to Discord".into())
            })
    }

    pub(super) async fn discord(&self, name: &str, args: &Value) -> ToolOutcome {
        let token = self.discord_token()?;
        let action = require_str(args, "action")?;
        let request = match action {
            "send_message" => {
                let channel = require_str(args, "channel_id")?;
                let content = require_str(args, "content")
                    .or_else(|_| require_str(args, "message"))
                    .or_else(|_| require_str(args, "body"))?;
                self.http
                    .post(format!("{API}/channels/{channel}/messages"))
                    .bearer_auth(&token)
                    .json(&json!({ "content": content }))
                    .send()
                    .await
            }
            "messages" => {
                let channel = require_str(args, "channel_id")?;
                let limit = arg_usize(args, "limit").unwrap_or(20).clamp(1, 100);
                self.http
                    .get(format!("{API}/channels/{channel}/messages?limit={limit}"))
                    .bearer_auth(&token)
                    .send()
                    .await
            }
            "delete_message" => {
                let channel = require_str(args, "channel_id")?;
                let message = require_str(args, "message_id")?;
                self.http
                    .delete(format!("{API}/channels/{channel}/messages/{message}"))
                    .bearer_auth(&token)
                    .send()
                    .await
            }
            "edit_message" => {
                let channel = require_str(args, "channel_id")?;
                let message = require_str(args, "message_id")?;
                let content = require_str(args, "content")?;
                self.http
                    .patch(format!("{API}/channels/{channel}/messages/{message}"))
                    .bearer_auth(&token)
                    .json(&json!({ "content": content }))
                    .send()
                    .await
            }
            "list_channels" => {
                let guild = require_str(args, "guild_id")?;
                self.http
                    .get(format!("{API}/guilds/{guild}/channels"))
                    .bearer_auth(&token)
                    .send()
                    .await
            }
            "list_guilds" => {
                self.http
                    .get(format!("{API}/users/@me/guilds"))
                    .bearer_auth(&token)
                    .send()
                    .await
            }
            "add_reaction" => {
                let channel = require_str(args, "channel_id")?;
                let message = require_str(args, "message_id")?;
                let emoji = arg_str(args, "emoji").unwrap_or("👀");
                let emoji = if emoji.contains(':') {
                    emoji
                        .rsplit(':')
                        .next()
                        .unwrap_or(emoji)
                        .trim_end_matches('>')
                } else {
                    emoji
                };
                self.http
                    .put(format!(
                        "{API}/channels/{channel}/messages/{message}/reactions/{}/@me",
                        urlencode(emoji)
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
            }
            other => {
                return Err(ToolError::BadArguments(format!(
                    "{name}: action '{other}' is not supported here; use one of {ACTIONS}"
                )))
            }
        };

        let response =
            request.map_err(|err| ToolError::Failed(format!("discord request failed: {err}")))?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ToolError::Failed(format!(
                "discord returned {status}: {}",
                body.chars().take(300).collect::<String>()
            )));
        }
        Ok(match action {
            "messages" => summarize_messages(&body),
            "list_channels" | "list_guilds" => summarize_list(&body),
            "delete_message" => "message deleted".to_string(),
            _ => {
                if body.trim().is_empty() {
                    format!("{action} ok")
                } else {
                    format!(
                        "{action} ok: {}",
                        body.chars().take(400).collect::<String>()
                    )
                }
            }
        })
    }
}

fn summarize_messages(body: &str) -> String {
    let Ok(messages) = serde_json::from_str::<Value>(body) else {
        return body.chars().take(400).collect();
    };
    let Some(items) = messages.as_array() else {
        return body.chars().take(400).collect();
    };
    let mut out = String::new();
    for message in items {
        out.push_str(&format!(
            "- {} {}: {}\n",
            message.get("id").and_then(Value::as_str).unwrap_or("?"),
            message
                .get("author")
                .and_then(|a| a.get("username"))
                .and_then(Value::as_str)
                .unwrap_or("unknown"),
            message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace('\n', " ")
        ));
    }
    if out.is_empty() {
        "no messages".into()
    } else {
        out.trim_end().to_string()
    }
}

fn summarize_list(body: &str) -> String {
    let Ok(items) = serde_json::from_str::<Value>(body) else {
        return body.chars().take(400).collect();
    };
    let Some(items) = items.as_array() else {
        return body.chars().take(400).collect();
    };
    let mut out = String::new();
    for item in items {
        out.push_str(&format!(
            "- {} {}\n",
            item.get("id").and_then(Value::as_str).unwrap_or("?"),
            item.get("name").and_then(Value::as_str).unwrap_or("")
        ));
    }
    if out.is_empty() {
        "(none)".into()
    } else {
        out.trim_end().to_string()
    }
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_missing_token_is_explained() {
        std::env::remove_var("DISCORD_BOT_TOKEN");
        let dir = std::env::temp_dir().join(format!("axo-discord-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let executor = ToolExecutor::with_home(&dir, dir.join(".axo"));
        let result = executor
            .execute(
                "discord",
                r#"{"action":"send_message","channel_id":"1","content":"hi"}"#,
            )
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("DISCORD_BOT_TOKEN"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn payload_summaries_are_readable() {
        let messages = r#"[{"id":"10","author":{"username":"axo"},"content":"hello\nworld"}]"#;
        let summary = summarize_messages(messages);
        assert!(summary.contains("10 axo: hello world"));
        assert_eq!(summarize_messages("[]"), "no messages");
        let channels = r#"[{"id":"1","name":"general"}]"#;
        assert!(summarize_list(channels).contains("general"));
        assert_eq!(urlencode("👀"), "%F0%9F%91%80");
    }
}
