//! Federated web search and reading, with no API key anywhere.
//!
//! A search fans out to independent backends at once and keeps whatever comes
//! back inside a four second budget, so one slow or rate-limited source costs
//! nothing. Reading prefers Jina's reader (a page rendered to markdown for us)
//! and falls back to the local cleaner, which streams at most 256 KB into a
//! small LRU cache.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Every backend answers or is abandoned within this window.
const BACKEND_TIMEOUT: Duration = Duration::from_secs(4);
/// Bytes of HTML kept while cleaning a page locally.
const READ_CAP: usize = 256 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const CACHE_ENTRIES: usize = 24;

const UA: &str = "Mozilla/5.0 (Linux; Android 13; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0 Mobile Safari/537.36";

/// Public SearXNG instances that answer `format=json`. Rotated: a dead entry is
/// skipped and cooled down, never retried on the same call.
const SEARX_POOL: &[&str] = &[
    "https://searx.be",
    "https://baresearch.org",
    "https://search.hbubli.cc",
    "https://search.inetol.net",
    "https://searx.tiekoetter.com",
    "https://priv.au",
    "https://opnxng.com",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub source: &'static str,
}

/// One backend's answer, plus how many it managed to produce.
type Answer = Vec<Hit>;

/// Which SearXNG instances answered recently; a failure sleeps for ten
/// minutes so a phone on a slow network does not pay the timeout twice.
static SEARX_COOLDOWN: Mutex<Vec<(usize, Instant)>> = Mutex::new(Vec::new());
static CACHE: Mutex<VecDeque<(String, Instant, String)>> = Mutex::new(VecDeque::new());

fn cooled(index: usize) -> bool {
    let Ok(state) = SEARX_COOLDOWN.lock() else { return false };
    state
        .iter()
        .any(|(slot, until)| *slot == index && until.elapsed() < Duration::from_secs(600))
}

fn cool_down(index: usize) {
    if let Ok(mut state) = SEARX_COOLDOWN.lock() {
        state.retain(|(slot, _)| *slot != index);
        state.push((index, Instant::now()));
    }
}

// ---------------------------------------------------------------- search

/// Fan out to every backend at once and merge what survives the budget.
pub async fn search(http: &reqwest::Client, query: &str, limit: usize) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let technical = looks_technical(query);
    let (searx, ddg, instant, wiki, github, stack) = tokio::join!(
        searx_search(http, query),
        duckduckgo(http, query),
        duckduckgo_instant(http, query),
        wikipedia(http, query),
        github(http, query, technical),
        stackexchange(http, query, technical),
    );

    // Round-robin across sources: a single chatty backend cannot fill the page
    // and hide the others.
    let mut lanes: Vec<Answer> = [searx, ddg, instant, wiki, github, stack]
        .into_iter()
        .filter(|lane| !lane.is_empty())
        .collect();
    let mut merged: Vec<Hit> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut round = 0;
    while merged.len() < limit && !lanes.is_empty() {
        let mut progressed = false;
        for lane in lanes.iter_mut() {
            if lane.is_empty() {
                continue;
            }
            let hit = lane.remove(0);
            progressed = true;
            let key = normalize_url(&hit.url);
            if seen.iter().any(|item| item == &key) {
                continue;
            }
            seen.push(key);
            merged.push(hit);
            if merged.len() >= limit {
                break;
            }
        }
        if !progressed {
            break;
        }
        round += 1;
        if round > 200 {
            break;
        }
    }
    merged
}

fn looks_technical(query: &str) -> bool {
    const WORDS: &[&str] = &[
        "api", "async", "bug", "cargo", "class", "compile", "crate", "css", "dart", "docker", "error", "exception",
        "function", "git", "golang", "html", "java", "javascript", "json", "kotlin", "library", "linux", "npm",
        "numpy", "pandas", "php", "python", "react", "regex", "rust", "sql", "stack", "swift", "syntax", "typescript",
        "ubuntu", "vim", "vscode", "webpack", "yaml",
    ];
    let lower = query.to_lowercase();
    WORDS.iter().any(|word| lower.contains(word)) || lower.contains("how to") || query.contains("::")
}

async fn get_text(http: &reqwest::Client, url: &str, timeout: Duration) -> Option<String> {
    let response = http.get(url).header("user-agent", UA).timeout(timeout).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    if body.is_empty() {
        None
    } else {
        Some(body)
    }
}

async fn searx_search(http: &reqwest::Client, query: &str) -> Answer {
    let mut out: Answer = Vec::new();
    // Three instances in parallel: enough redundancy without holding the turn
    // open on the whole pool.
    let mut picks: Vec<(usize, &str)> = SEARX_POOL
        .iter()
        .enumerate()
        .filter(|(index, _)| !cooled(*index))
        .map(|(index, host)| (index, *host))
        .take(3)
        .collect();
    if picks.is_empty() {
        picks = SEARX_POOL.iter().enumerate().map(|(index, host)| (index, *host)).take(3).collect();
    }
    let futures = picks.iter().map(|(index, host)| {
        let url = format!("{host}/search?q={}&format=json&language=all&safesearch=0", urlencode(query));
        let http = http.clone();
        async move { (*index, get_text(&http, &url, BACKEND_TIMEOUT).await) }
    });
    let answers = futures_util::future::join_all(futures).await;
    for (index, body) in answers {
        let Some(body) = body else {
            cool_down(index);
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&body) else {
            // A captcha page or a disabled JSON API: not this instance's day.
            cool_down(index);
            continue;
        };
        let Some(results) = value.get("results").and_then(Value::as_array) else {
            cool_down(index);
            continue;
        };
        for item in results {
            let url = item.get("url").and_then(Value::as_str).unwrap_or_default();
            let title = item.get("title").and_then(Value::as_str).unwrap_or_default();
            if url.is_empty() || title.is_empty() {
                continue;
            }
            let snippet = item
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_default();
            out.push(Hit {
                title: clean(title),
                url: url.to_string(),
                snippet: clamp(&clean(&snippet), 240),
                source: "searxng",
            });
            if out.len() >= 24 {
                break;
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

async fn duckduckgo(http: &reqwest::Client, query: &str) -> Answer {
    let url = format!("https://lite.duckduckgo.com/lite/?q={}", urlencode(query));
    let Some(body) = get_text(http, &url, BACKEND_TIMEOUT).await else { return Vec::new() };
    // A 202 challenge page carries no results; the parser simply finds none.
    let link = regex::Regex::new(r#"(?is)<a[^>]+class="result-link"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap();
    let snippet = regex::Regex::new(r#"(?is)<td[^>]*class="result-snippet"[^>]*>(.*?)</td>"#).unwrap();
    let snippets: Vec<String> = snippet.captures_iter(&body).map(|cap| strip_html(&cap[1])).collect();
    let mut out = Vec::new();
    for (index, cap) in link.captures_iter(&body).enumerate() {
        if out.len() >= 12 {
            break;
        }
        let href = unescape(&cap[1]);
        if href.starts_with("//duckduckgo.com") || href.contains("duckduckgo.com/y.js") {
            continue;
        }
        out.push(Hit {
            title: strip_html(&cap[2]),
            url: href,
            snippet: snippets.get(index).cloned().unwrap_or_default(),
            source: "duckduckgo",
        });
    }
    out
}

/// DuckDuckGo's instant-answer API: no key, no challenge, one clean abstract
/// plus related topics. It carries entity questions when every HTML backend
/// is rate limited.
async fn duckduckgo_instant(http: &reqwest::Client, query: &str) -> Answer {
    let url = format!(
        "https://api.duckduckgo.com/?format=json&no_html=1&skip_disambig=1&q={}",
        urlencode(query)
    );
    let Some(body) = get_text(http, &url, BACKEND_TIMEOUT).await else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<Value>(&body) else { return Vec::new() };
    let mut out = Vec::new();
    let abstract_url = value.get("AbstractURL").and_then(Value::as_str).unwrap_or_default();
    let abstract_text = value.get("AbstractText").and_then(Value::as_str).unwrap_or_default();
    if !abstract_url.is_empty() && !abstract_text.is_empty() {
        let heading = value.get("Heading").and_then(Value::as_str).unwrap_or(abstract_url);
        out.push(Hit {
            title: clean(heading),
            url: abstract_url.to_string(),
            snippet: clamp(&clean(abstract_text), 240),
            source: "duckduckgo",
        });
    }
    if let Some(topics) = value.get("RelatedTopics").and_then(Value::as_array) {
        for topic in topics.iter().take(6) {
            let (text, link) = match topic.get("FirstURL").and_then(Value::as_str) {
                Some(link) => (topic.get("Text").and_then(Value::as_str).unwrap_or_default(), link),
                // A group of topics nests its entries under "Topics".
                None => {
                    let Some(nested) = topic.get("Topics").and_then(Value::as_array) else { continue };
                    let Some(first) = nested.first() else { continue };
                    (
                        first.get("Text").and_then(Value::as_str).unwrap_or_default(),
                        first.get("FirstURL").and_then(Value::as_str).unwrap_or_default(),
                    )
                }
            };
            if link.is_empty() || text.is_empty() {
                continue;
            }
            let text = clean(text);
            let title = text.split(" - ").next().unwrap_or(&text).to_string();
            out.push(Hit { title, url: link.to_string(), snippet: clamp(&text, 200), source: "duckduckgo" });
        }
    }
    out
}

async fn wikipedia(http: &reqwest::Client, query: &str) -> Answer {
    let mut out = Vec::new();
    for lang in ["id", "en"] {
        // The REST search endpoint has its own rate limiter, so it keeps
        // answering while the action API is busy with 429s.
        if let Some(mut hits) = wikipedia_rest(http, lang, query).await {
            out.append(&mut hits);
            continue;
        }
        if let Some(mut hits) = wikipedia_action(http, lang, query).await {
            out.append(&mut hits);
        }
    }
    out
}

async fn wikipedia_rest(http: &reqwest::Client, lang: &str, query: &str) -> Option<Answer> {
    let url = format!(
        "https://{lang}.wikipedia.org/w/rest.php/v1/search/page?limit=3&q={}",
        urlencode(query)
    );
    let body = get_text(http, &url, BACKEND_TIMEOUT).await?;
    let value = serde_json::from_str::<Value>(&body).ok()?;
    let pages = value.get("pages").and_then(Value::as_array)?;
    let mut out = Vec::new();
    for page in pages {
        let key = page.get("key").and_then(Value::as_str).unwrap_or_default();
        let title = page.get("title").and_then(Value::as_str).unwrap_or_default();
        if key.is_empty() || title.is_empty() {
            continue;
        }
        let excerpt = page.get("excerpt").and_then(Value::as_str).map(strip_html).unwrap_or_default();
        out.push(Hit {
            title: title.to_string(),
            url: format!("https://{lang}.wikipedia.org/wiki/{key}"),
            snippet: clamp(&excerpt, 240),
            source: "wikipedia",
        });
    }
    Some(out)
}

async fn wikipedia_action(http: &reqwest::Client, lang: &str, query: &str) -> Option<Answer> {
    let url = format!(
        "https://{lang}.wikipedia.org/w/api.php?action=query&format=json&list=search&srlimit=3&srsearch={}",
        urlencode(query)
    );
    let body = get_text(http, &url, BACKEND_TIMEOUT).await?;
    let value = serde_json::from_str::<Value>(&body).ok()?;
    let items = value.pointer("/query/search").and_then(Value::as_array)?;
    let mut out = Vec::new();
    for item in items {
        let title = item.get("title").and_then(Value::as_str).unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let snippet = item.get("snippet").and_then(Value::as_str).map(strip_html).unwrap_or_default();
        out.push(Hit {
            title: title.to_string(),
            url: format!("https://{lang}.wikipedia.org/wiki/{}", urlencode(&title.replace(' ', "_"))),
            snippet: clamp(&snippet, 240),
            source: "wikipedia",
        });
    }
    Some(out)
}

async fn github(http: &reqwest::Client, query: &str, technical: bool) -> Answer {
    if !technical {
        return Vec::new();
    }
    let url = format!("https://api.github.com/search/repositories?per_page=4&sort=stars&q={}", urlencode(query));
    let Some(body) = get_text(http, &url, BACKEND_TIMEOUT).await else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<Value>(&body) else { return Vec::new() };
    let Some(items) = value.get("items").and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("full_name").and_then(Value::as_str)?;
            let link = item.get("html_url").and_then(Value::as_str)?;
            let stars = item.get("stargazers_count").and_then(Value::as_u64).unwrap_or(0);
            let description = item.get("description").and_then(Value::as_str).unwrap_or_default();
            Some(Hit {
                title: format!("{name} · ★{stars}"),
                url: link.to_string(),
                snippet: clamp(&clean(description), 240),
                source: "github",
            })
        })
        .collect()
}

async fn stackexchange(http: &reqwest::Client, query: &str, technical: bool) -> Answer {
    if !technical {
        return Vec::new();
    }
    let url = format!(
        "https://api.stackexchange.com/2.3/search/advanced?order=desc&sort=relevance&pagesize=4&site=stackoverflow&q={}",
        urlencode(query)
    );
    let Some(body) = get_text(http, &url, BACKEND_TIMEOUT).await else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<Value>(&body) else { return Vec::new() };
    let Some(items) = value.get("items").and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let link = item.get("link").and_then(Value::as_str)?;
            let answered = item.get("is_answered").and_then(Value::as_bool).unwrap_or(false);
            let score = item.get("score").and_then(Value::as_i64).unwrap_or(0);
            Some(Hit {
                title: format!("{} · {}score {}", strip_html(title), if answered { "answered, " } else { "" }, score),
                url: link.to_string(),
                snippet: String::new(),
                source: "stackoverflow",
            })
        })
        .collect()
}

// ---------------------------------------------------------------- reading

/// Read one URL as markdown: Jina first, the local cleaner as the fallback.
pub async fn read(http: &reqwest::Client, url: &str, char_limit: usize) -> Result<String, String> {
    if let Some(hit) = cache_get(url) {
        return Ok(clamp(&hit, char_limit));
    }
    if let Some(markdown) = jina(http, url).await {
        cache_put(url, &markdown);
        return Ok(clamp(&markdown, char_limit));
    }
    let html = fetch_capped(http, url).await?;
    let markdown = html_to_markdown(&html);
    if markdown.trim().is_empty() {
        return Err("page had no readable text".to_string());
    }
    cache_put(url, &markdown);
    Ok(clamp(&markdown, char_limit))
}

async fn jina(http: &reqwest::Client, url: &str) -> Option<String> {
    let reader = format!("https://r.jina.ai/{url}");
    let body = get_text(http, &reader, Duration::from_secs(25)).await?;
    if body.len() < 40 {
        return None;
    }
    // Jina prefixes the payload with its own metadata block; keep the markdown.
    let mut text = body;
    if let Some(index) = text.find("Markdown Content:") {
        text = text[index + "Markdown Content:".len()..].to_string();
    }
    let text = text.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Read at most `READ_CAP` bytes, chunk by chunk, so a huge page cannot grow
/// the process.
async fn fetch_capped(http: &reqwest::Client, url: &str) -> Result<String, String> {
    let mut response = http
        .get(url)
        .header("user-agent", UA)
        .header("accept", "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.5")
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|error| format!("fetch {url}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let mut body: Vec<u8> = Vec::with_capacity(32 * 1024);
    while let Some(chunk) = response.chunk().await.map_err(|error| format!("read {url}: {error}"))? {
        let room = READ_CAP.saturating_sub(body.len());
        if room == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
    Ok(String::from_utf8_lossy(&body).to_string())
}

fn cache_get(url: &str) -> Option<String> {
    let mut cache = CACHE.lock().ok()?;
    let position = cache.iter().position(|(key, at, _)| key == url && at.elapsed() < CACHE_TTL)?;
    let entry = cache.remove(position)?;
    let value = entry.2.clone();
    cache.push_front(entry);
    Some(value)
}

fn cache_put(url: &str, markdown: &str) {
    let Ok(mut cache) = CACHE.lock() else { return };
    cache.retain(|(key, _, _)| key != url);
    cache.push_front((url.to_string(), Instant::now(), markdown.to_string()));
    while cache.len() > CACHE_ENTRIES {
        cache.pop_back();
    }
}

// ---------------------------------------------------------------- html → markdown

/// Turn an HTML page into readable markdown: structure kept, scripts dropped,
/// links and images preserved as links.
pub fn html_to_markdown(html: &str) -> String {
    let scripts = regex::Regex::new(r"(?is)<(script|style|noscript|svg|head)[^>]*>.*?</(script|style|noscript|svg|head)>").unwrap();
    let comments = regex::Regex::new(r"(?s)<!--.*?-->").unwrap();
    let body = scripts.replace_all(html, " ");
    let body = comments.replace_all(&body, " ");

    let mut text = body.to_string();
    text = replace_tag(&text, r"(?is)<pre[^>]*>(.*?)</pre>", |inner| format!("\n\n```\n{}\n```\n\n", strip_tags(inner)));
    text = replace_tag(&text, r"(?is)<code[^>]*>(.*?)</code>", |inner| format!("`{}`", strip_tags(inner)));
    text = replace_tag(&text, r"(?is)<h1[^>]*>(.*?)</h1>", |inner| format!("\n\n# {}\n\n", inline(inner)));
    text = replace_tag(&text, r"(?is)<h2[^>]*>(.*?)</h2>", |inner| format!("\n\n## {}\n\n", inline(inner)));
    text = replace_tag(&text, r"(?is)<h3[^>]*>(.*?)</h3>", |inner| format!("\n\n### {}\n\n", inline(inner)));
    text = replace_tag(&text, r"(?is)<h4[^>]*>(.*?)</h4>", |inner| format!("\n\n#### {}\n\n", inline(inner)));
    text = replace_tag(&text, r"(?is)<h5[^>]*>(.*?)</h5>", |inner| format!("\n\n##### {}\n\n", inline(inner)));
    text = replace_tag(&text, r"(?is)<h6[^>]*>(.*?)</h6>", |inner| format!("\n\n###### {}\n\n", inline(inner)));
    text = replace_tag(&text, r#"(?is)<img[^>]+alt="([^"]*)"[^>]*>"#, |alt| format!("[IMAGE: {}]", alt));
    text = replace_tag(&text, r"(?is)<img[^>]*>", |_| String::new());
    text = rewrite_links(&text);
    text = replace_tag(&text, r"(?is)<li[^>]*>(.*?)</li>", |inner| format!("\n- {}", inline(inner)));
    text = replace_tag(&text, r"(?is)<blockquote[^>]*>(.*?)</blockquote>", |inner| {
        let inner = inline(inner);
        let quoted: String = inner
            .lines()
            .map(|line| format!("> {line}\n"))
            .collect();
        format!("\n\n{quoted}\n")
    });
    text = replace_tag(&text, r"(?is)<br\s*/?>", |_| "\n".to_string());
    text = replace_tag(&text, r"(?is)<hr\s*/?>", |_| "\n\n---\n\n".to_string());
    text = replace_tag(&text, r"(?is)</(p|div|section|article|header|footer|tr|table|ul|ol|main|aside)>", |_| "\n\n".to_string());
    text = replace_tag(&text, r"(?is)<(td|th)[^>]*>", |_| " | ".to_string());
    text = strip_tags(&text);
    let text = unescape(&text);
    let spaces = regex::Regex::new(r"[ \t\f\v]+").unwrap();
    let lines = regex::Regex::new(r"\n{3,}").unwrap();
    let text = spaces.replace_all(&text, " ");
    let text = lines.replace_all(&text, "\n\n");
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Replace every match of `pattern` with `map(inner)`, keeping the rest intact.
fn replace_tag<F>(html: &str, pattern: &str, map: F) -> String
where
    F: Fn(&str) -> String,
{
    let Ok(regex) = regex::Regex::new(pattern) else { return html.to_string() };
    regex.replace_all(html, |caps: &regex::Captures| map(caps.get(1).map(|m| m.as_str()).unwrap_or(""))).to_string()
}

/// `<a href="x">y</a>` → `[y](x)`.
fn rewrite_links(html: &str) -> String {
    let Ok(regex) = regex::Regex::new(r#"(?is)<a[^>]+href="([^"]+)"[^>]*>(.*?)</a>"#) else { return html.to_string() };
    regex
        .replace_all(html, |caps: &regex::Captures| {
            let href = unescape(&caps[1]);
            let label = inline(&caps[2]);
            if label.trim().is_empty() || href.starts_with("javascript:") {
                return String::new();
            }
            if href.starts_with('#') {
                return label;
            }
            format!("[{label}]({href})")
        })
        .to_string()
}

/// Text of a fragment with its own inline tags flattened.
fn inline(fragment: &str) -> String {
    let stripped = strip_tags(fragment);
    let spaces = regex::Regex::new(r"[ \t\f\v]+").unwrap();
    spaces.replace_all(&unescape(&stripped), " ").trim().to_string()
}

fn strip_tags(fragment: &str) -> String {
    let Ok(tags) = regex::Regex::new(r"(?is)<[^>]+>") else { return fragment.to_string() };
    tags.replace_all(fragment, " ").to_string()
}

/// Collapse whitespace and decode the entities that survive a strip.
pub fn strip_html(html: &str) -> String {
    let text = inline(html);
    let blank = regex::Regex::new(r"\n{3,}").unwrap();
    blank.replace_all(&text, "\n\n").trim().to_string()
}

pub fn clean(text: &str) -> String {
    let spaces = regex::Regex::new(r"\s+").unwrap();
    unescape(&spaces.replace_all(text, " ")).trim().to_string()
}

pub fn unescape(text: &str) -> String {
    let mut out = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&hellip;", "…")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”");
    if out.contains("&#") || out.contains("&#x") {
        let numeric = regex::Regex::new(r"&#x?([0-9a-fA-F]+);").unwrap();
        out = numeric
            .replace_all(&out, |caps: &regex::Captures| {
                let raw = &caps[1];
                let code = if let Some(hex) = raw.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    raw.parse::<u32>().ok()
                };
                code.and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()
            })
            .to_string();
    }
    out
}

pub fn urlencode(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn clamp(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect::<String>() + "\n…[truncated]"
}

fn normalize_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let without_scheme = trimmed.strip_prefix("https://").or_else(|| trimmed.strip_prefix("http://")).unwrap_or(trimmed);
    let without_www = without_scheme.strip_prefix("www.").unwrap_or(without_scheme);
    without_www.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_markdown_with_structure() {
        let html = r#"
            <html><head><title>t</title><style>.x{}</style></head>
            <body>
              <h1>Judul</h1>
              <p>Halo <strong>dunia</strong> &amp; semuanya.</p>
              <ul><li>satu</li><li>dua</li></ul>
              <pre><code>let x = 1;</code></pre>
              <a href="https://example.com">tautan</a>
              <img alt="foto kucing">
              <script>alert(1)</script>
            </body></html>"#;
        let markdown = html_to_markdown(html);
        assert!(markdown.contains("# Judul"), "{markdown}");
        assert!(markdown.contains("- satu"), "{markdown}");
        assert!(markdown.contains("[tautan](https://example.com)"), "{markdown}");
        assert!(markdown.contains("[IMAGE: foto kucing]"), "{markdown}");
        assert!(markdown.contains("Halo dunia & semuanya."), "{markdown}");
        assert!(!markdown.contains("alert(1)"), "{markdown}");
        assert!(!markdown.contains(".x{}"), "{markdown}");
    }

    #[test]
    fn entities_and_whitespace_are_cleaned() {
        assert_eq!(clean("a\n\n   b &amp; c"), "a b & c");
        assert_eq!(unescape("&#8217;x&#x27;"), "’x'");
    }

    #[test]
    fn urls_deduplicate_across_schemes_and_www() {
        assert_eq!(normalize_url("https://www.Example.com/a/"), normalize_url("http://example.com/a"));
    }

    #[test]
    fn cache_keeps_the_newest_and_drops_the_oldest() {
        for index in 0..CACHE_ENTRIES + 4 {
            cache_put(&format!("https://example.com/{index}"), &format!("body {index}"));
        }
        assert!(cache_get("https://example.com/0").is_none());
        assert_eq!(cache_get(&format!("https://example.com/{}", CACHE_ENTRIES + 3)).as_deref(), Some(format!("body {}", CACHE_ENTRIES + 3)).as_deref());
    }

    #[test]
    fn clamp_never_splits_a_character() {
        let text = "日本語テキスト";
        assert_eq!(clamp(text, 3), "日本語\n…[truncated]");
    }

    #[test]
    fn technical_queries_reach_the_code_backends() {
        assert!(looks_technical("rust async borrow error"));
        assert!(!looks_technical("resep nasi goreng"));
    }
}
