//! Runtime configuration, resolved once at start.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Config {
    /// Where AXO keeps its state: sessions.db, MEMORY.md, USER.md, skills/.
    pub home: PathBuf,
    /// Working directory tools operate in.
    pub workspace: PathBuf,
    pub bind: String,
    /// Bearer token required by the web server; empty disables the check on loopback.
    pub token: String,
    /// Explicit model override (`--model`), else the AxoLLM catalogue decides.
    pub model: Option<String>,
    pub context_window: usize,
    pub max_iterations: usize,
    pub temperature: f32,
    /// BYOK: any OpenAI-compatible endpoint with a key.
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    /// Trim the tool catalogue to these names (comma separated, or AXO_TOOLS).
    pub tools: Option<Vec<String>>,
    /// Wall-clock budget for a single tool call, seconds.
    pub tool_timeout_secs: u64,
    /// Character budget for MEMORY.md and USER.md.
    pub memory_limit: usize,
    /// Where `terminal` runs: the device shell (standard) or Alpine under
    /// proot (isolated).
    pub runtime_mode: crate::runtime::Mode,
    /// Bundled proot, if the platform ships one.
    pub proot: Option<PathBuf>,
    /// Rootfs archive fetched when isolated mode is installed.
    pub rootfs_url: String,
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("AXO_HOME").map(PathBuf::from).unwrap_or_else(|_| {
            let base = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
            base.join(".axo")
        });
        let workspace = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            home,
            workspace,
            bind: "127.0.0.1:8080".to_string(),
            token: std::env::var("AXO_TOKEN").unwrap_or_default(),
            model: std::env::var("AXO_MODEL").ok().filter(|m| !m.is_empty()),
            context_window: std::env::var("AXO_CONTEXT_WINDOW")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(128_000),
            max_iterations: std::env::var("AXO_MAX_ITERATIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(40),
            temperature: std::env::var("AXO_TEMPERATURE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.4),
            api_key: std::env::var("AXO_API_KEY").ok().filter(|k| !k.is_empty()),
            base_url: std::env::var("AXO_BASE_URL").ok().filter(|u| !u.is_empty()),
            tools: std::env::var("AXO_TOOLS")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
            tool_timeout_secs: std::env::var("AXO_TOOL_TIMEOUT_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(600),
            memory_limit: std::env::var("AXO_MEMORY_LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(4000),
            runtime_mode: std::env::var("AXO_RUNTIME_MODE")
                .ok()
                .and_then(|v| crate::runtime::Mode::parse(&v))
                .unwrap_or(crate::runtime::Mode::Standard),
            proot: std::env::var("AXO_PROOT").ok().filter(|v| !v.is_empty()).map(PathBuf::from),
            rootfs_url: std::env::var("AXO_ROOTFS_URL")
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| crate::runtime::DEFAULT_ROOTFS_URL.to_string()),
        }
    }
}

impl Config {
    pub fn database_path(&self) -> PathBuf {
        self.home.join("sessions.db")
    }

    pub fn memory_path(&self) -> PathBuf {
        self.home.join("MEMORY.md")
    }

    pub fn user_path(&self) -> PathBuf {
        self.home.join("USER.md")
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.home.join("skills")
    }

    /// Provider choice saved by the settings surface, so a gateway or cron turn
    /// uses the same endpoint the operator picked in the UI.
    pub fn apply_saved_provider(&mut self) {
        let Ok(raw) = std::fs::read_to_string(self.home.join("config.json")) else { return };
        let Ok(saved) = serde_json::from_str::<serde_json::Value>(&raw) else { return };
        if let Some(value) = saved.get("base_url").and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty()) {
            self.base_url = Some(value.to_string());
        }
        if let Some(value) = saved.get("api_key").and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty()) {
            self.api_key = Some(value.to_string());
        }
        if let Some(value) = saved.get("model").and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty()) {
            self.model = Some(value.to_string());
        }
    }

    /// Create the state directories; safe to call on every start.
    pub fn prepare(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.home)?;
        std::fs::create_dir_all(self.skills_dir())?;
        Ok(())
    }

    pub fn workspace_display(&self) -> String {
        self.workspace.display().to_string()
    }

    pub fn home_display(&self) -> String {
        display_home(&self.home)
    }
}

fn display_home(home: &Path) -> String {
    let raw = home.display().to_string();
    if let Ok(user_home) = std::env::var("HOME") {
        if let Some(rest) = raw.strip_prefix(&user_home) {
            return format!("~{rest}");
        }
    }
    raw
}
