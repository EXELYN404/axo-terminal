//! Web tools: `web_search` and `web_extract`.
//!
//! `web_search` uses a hosted search API when one is configured
//! (`AXO_SEARCH_ENDPOINT` + `AXO_SEARCH_API_KEY`, Tavily-shaped) and otherwise
//! DuckDuckGo's HTML endpoint, so the tool works with no account at all.
//! `web_extract` fetches a page and reduces it to readable text with a head+tail
//! character budget, which is what keeps a fetched page from eating the context.

use regex::Regex;
use serde_json::{json, Value};

use super::{arg_usize, require_str, ToolError, ToolExecutor, ToolOutcome};

pub const DEFAULT_EXTRACT_CHARS: usize = 15_000;
const MAX_EXTRACT_BYTES: u64 = 4 * 1024 * 1024;

impl ToolExecutor {
    pub(super) async fn web_search(&self, args: &Value) -> ToolOutcome {
        let query = require_str(args, "query")?;
        let limit = arg_usize(args, "limit").unwrap_or(6).clamp(1, 20);

        if let (Ok(endpoint), Ok(key)) = (
            std::env::var("AXO_SEARCH_ENDPOINT"),
            std::env::var("AXO_SEARCH_API_KEY"),
        ) {
            return self.search_api(&endpoint, &key, query, limit).await;
        }
        self.search_duckduckgo(query, limit).await
    }

    async fn search_api(
        &self,
        endpoint: &str,
        key: &str,
        query: &str,
        limit: usize,
    ) -> ToolOutcome {
        let response = self
            .http
            .post(endpoint)
            .bearer_auth(key)
            .json(&json!({ "query": query, "max_results": limit }))
            .send()
            .await
            .map_err(|err| ToolError::Failed(format!("search request failed: {err}")))?;
        if !response.status().is_success() {
            return Err(ToolError::Failed(format!(
                "search API returned {}",
                response.status()
            )));
        }
        let body: Value = response
            .json()
            .await
            .map_err(|err| ToolError::Failed(format!("search API returned invalid json: {err}")))?;
        let results = body
            .get("results")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if results.is_empty() {
            return Ok(format!("no results for '{query}'"));
        }
        let mut out = String::new();
        for (index, item) in results.iter().take(limit).enumerate() {
            out.push_str(&format!(
                "{}. {}\n   {}\n   {}\n",
                index + 1,
                item.get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("(no title)"),
                item.get("url").and_then(Value::as_str).unwrap_or(""),
                item.get("content")
                    .or_else(|| item.get("snippet"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .replace('\n', " ")
            ));
        }
        Ok(out)
    }

    async fn search_duckduckgo(&self, query: &str, limit: usize) -> ToolOutcome {
        let url = format!("https://html.duckduckgo.com/html/?q={}", urlencode(query));
        let response = self
            .http
            .get(&url)
            .header("Accept", "text/html")
            .send()
            .await
            .map_err(|err| ToolError::Failed(format!("search failed: {err}")))?;
        if !response.status().is_success() {
            return Err(ToolError::Failed(format!(
                "DuckDuckGo returned {}; set AXO_SEARCH_ENDPOINT/AXO_SEARCH_API_KEY for a hosted search API",
                response.status()
            )));
        }
        let html = response.text().await.unwrap_or_default();
        let link = Regex::new(r#"(?s)class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
            .expect("regex");
        let snippet = Regex::new(r#"(?s)class="result__snippet"[^>]*>(.*?)</a>"#).expect("regex");
        let snippets: Vec<String> = snippet
            .captures_iter(&html)
            .map(|caps| clean_text(&caps[1]))
            .collect();

        let mut out = String::new();
        for (index, caps) in link.captures_iter(&html).take(limit).enumerate() {
            let href = unwrap_redirect(&caps[1]);
            let title = clean_text(&caps[2]);
            let body = snippets.get(index).cloned().unwrap_or_default();
            out.push_str(&format!("{}. {title}\n   {href}\n   {body}\n", index + 1));
        }
        if out.is_empty() {
            return Ok(format!(
                "no results for '{query}' (DuckDuckGo HTML layout may have changed)"
            ));
        }
        Ok(out)
    }

    pub(super) async fn web_extract(&self, args: &Value) -> ToolOutcome {
        let urls = args
            .get("urls")
            .and_then(Value::as_array)
            .ok_or_else(|| ToolError::BadArguments("urls must be a list".into()))?;
        if urls.is_empty() {
            return Err(ToolError::BadArguments("urls is empty".into()));
        }
        let limit = arg_usize(args, "char_limit")
            .unwrap_or(DEFAULT_EXTRACT_CHARS)
            .clamp(500, 200_000);

        let mut out = String::new();
        for url in urls.iter().filter_map(Value::as_str).take(8) {
            match self.fetch_page(url).await {
                Ok((title, text)) => {
                    out.push_str(&format!(
                        "## {url}\n{title}\n{}\n\n",
                        head_tail(&text, limit)
                    ));
                }
                Err(err) => out.push_str(&format!("## {url}\nERROR: {err}\n\n")),
            }
        }
        Ok(out.trim_end().to_string())
    }

    async fn fetch_page(&self, url: &str) -> Result<(String, String), String> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err("url must start with http:// or https://".into());
        }
        let response = self
            .http
            .get(url)
            .header("Accept", "text/html,application/xhtml+xml,text/plain")
            .timeout(std::time::Duration::from_secs(45))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        if response.content_length().unwrap_or(0) > MAX_EXTRACT_BYTES {
            return Err(format!("page larger than {} bytes", MAX_EXTRACT_BYTES));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let body = response.text().await.map_err(|err| err.to_string())?;
        if content_type.contains("json") || content_type.contains("text/plain") {
            return Ok((String::new(), body));
        }
        let title = Regex::new(r"(?is)<title[^>]*>(.*?)</title>")
            .expect("regex")
            .captures(&body)
            .map(|caps| clean_text(&caps[1]))
            .unwrap_or_default();
        Ok((title, html_to_text(&body)))
    }
}

pub fn html_to_text(html: &str) -> String {
    let mut text = html.to_string();
    for (pattern, replacement) in [
        (r"(?is)<script[^>]*>.*?</script>", " "),
        (r"(?is)<style[^>]*>.*?</style>", " "),
        (r"(?is)<noscript[^>]*>.*?</noscript>", " "),
        (r"(?is)<!--.*?-->", " "),
        (r"(?i)<br\s*/?>", "\n"),
        (r"(?i)</(p|div|section|article|li|h[1-6]|tr)>", "\n"),
        (r"(?s)<[^>]+>", " "),
    ] {
        let re = Regex::new(pattern).expect("regex");
        text = re.replace_all(&text, replacement).to_string();
    }
    let decoded = decode_entities(&text);
    decoded
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn clean_text(fragment: &str) -> String {
    let stripped = Regex::new(r"(?s)<[^>]+>")
        .expect("regex")
        .replace_all(fragment, " ");
    decode_entities(&stripped)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&hellip;", "…")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
}

fn unwrap_redirect(href: &str) -> String {
    let href = href.trim_start_matches("//");
    if let Some(index) = href.find("uddg=") {
        let rest = &href[index + 5..];
        let encoded = rest.split('&').next().unwrap_or(rest);
        return urldecode(encoded);
    }
    if href.starts_with("http") {
        href.to_string()
    } else {
        format!("https://{href}")
    }
}

fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn urldecode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("00");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b' '));
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Keeps the head and the tail of a long page: the beginning says what the page
/// is, the end usually holds the conclusion.
pub fn head_tail(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let head: String = text.chars().take(limit * 3 / 4).collect();
    let tail: String = {
        let chars: Vec<char> = text.chars().collect();
        chars[chars.len() - limit / 4..].iter().collect()
    };
    format!(
        "{head}\n…[{} chars trimmed]…\n{tail}",
        text.chars().count() - limit
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_readable_text() {
        let html = r#"<html><head><title>T</title><style>x{}</style></head>
            <body><script>bad()</script><h1>Judul</h1><p>Satu &amp; dua</p></body></html>"#;
        let text = html_to_text(html);
        assert!(text.contains("Judul"));
        assert!(text.contains("Satu & dua"));
        assert!(!text.contains("bad()"));
        assert!(!text.contains('<'));
    }

    #[test]
    fn head_tail_keeps_both_ends() {
        let text: String = (0..2_000)
            .map(|i| char::from(b'a' + (i % 26) as u8))
            .collect();
        let clipped = head_tail(&text, 100);
        assert!(clipped.contains("chars trimmed"));
        assert!(clipped.chars().count() < 200);
        assert_eq!(head_tail("short", 100), "short");
    }

    #[test]
    fn redirects_and_entities_are_normalised() {
        assert_eq!(
            unwrap_redirect("//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa&rut=1"),
            "https://example.com/a"
        );
        assert_eq!(clean_text("<b>a</b>&amp;b"), "a &b");
        assert_eq!(urldecode("a+b%20c"), "a b c");
    }

    #[tokio::test]
    async fn web_extract_rejects_a_missing_url_list() {
        let dir = std::env::temp_dir().join(format!("axo-web-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let executor = ToolExecutor::with_home(&dir, dir.join(".axo"));
        let result = executor.execute("web_extract", "{}").await;
        assert!(!result.ok);
        assert!(result.content.contains("urls"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
