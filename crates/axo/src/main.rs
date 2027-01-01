//! `axo` — one binary, three faces: the terminal UI, the web server, and a
//! one-shot run. `axo banner` exists so a build can prove its mascot without a
//! terminal attached.

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};

use axo_core::llm::{LlmClient, LlmConfig};
use axo_core::tools::{LlmSubAgent, ToolExecutor};

const BIN_NAME: &str = "axo";

#[derive(Parser, Debug)]
#[command(
    name = BIN_NAME,
    version,
    about = "AXO AGENT — terminal agent with local tools, memory and skills",
    long_about = None,
)]
struct Cli {
    /// Model override (default: $AXO_MODEL or gpt-4.1-mini).
    #[arg(long, global = true, env = "AXO_MODEL")]
    model: Option<String>,

    /// API base URL (default: $AXO_BASE_URL or https://api.openai.com/v1).
    #[arg(long, global = true, env = "AXO_BASE_URL")]
    base_url: Option<String>,

    /// Directory holding MEMORY.md, USER.md and sessions.db (default: ~/.axo).
    #[arg(long, global = true, env = "AXO_HOME")]
    home: Option<PathBuf>,

    /// Workspace the tools operate in (default: the current directory).
    #[arg(long, global = true, env = "AXO_WORKSPACE")]
    workspace: Option<PathBuf>,

    /// Model context window in tokens, used by the input budget.
    #[arg(long, global = true, env = "AXO_CONTEXT_WINDOW", default_value_t = axo_core::DEFAULT_CONTEXT_WINDOW)]
    context_window: usize,

    /// Comma-separated tool allowlist (default: every tool in the contract).
    /// The 60 schemas cost ~30k prompt tokens, so a small model on a slow CPU
    /// cannot prefill them; naming a few tools keeps the prompt affordable.
    #[arg(long, global = true, env = "AXO_TOOLS")]
    tools: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Open the terminal UI (default).
    Tui,
    /// Serve the web UI.
    Serve {
        /// Address to bind, e.g. 0.0.0.0:12001.
        #[arg(long, default_value = "127.0.0.1:8787", env = "AXO_BIND")]
        bind: String,
        /// Shared secret for `/api/*`. Required when binding a public address.
        #[arg(long, env = "AXO_WEB_TOKEN")]
        token: Option<String>,
    },
    /// Run a single prompt and print the answer.
    Run {
        /// The prompt to send.
        prompt: String,
    },
    /// Print the Axo banner and exit.
    Banner,
    /// Report configuration and the embedded tool contract.
    Doctor,
    /// List the models the picker offers.
    Models,
}

struct Resolved {
    base_url: String,
    api_key: Option<String>,
    model: String,
    home: PathBuf,
    workspace: PathBuf,
    context_window: usize,
    enabled_tools: Vec<String>,
}

fn parse_tools(raw: Option<&str>) -> Vec<String> {
    raw.map(|value| {
        value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default()
}

fn resolve(cli: &Cli) -> Resolved {
    let home = cli
        .home
        .clone()
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".axo")))
        .unwrap_or_else(|| PathBuf::from(".axo"));
    let workspace = cli
        .workspace
        .clone()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    Resolved {
        base_url: cli
            .base_url
            .clone()
            .or_else(|| std::env::var("OPENAI_BASE_URL").ok())
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
        api_key: std::env::var("AXO_API_KEY")
            .ok()
            .or_else(|| std::env::var("OPENAI_API_KEY").ok()),
        model: cli
            .model
            .clone()
            .unwrap_or_else(|| "gpt-4.1-mini".to_string()),
        home,
        workspace,
        context_window: cli.context_window.max(1_000),
        enabled_tools: parse_tools(cli.tools.as_deref()),
    }
}

/// The tool executor every surface shares: files, shell, web, memory, skills,
/// todos, sessions, cron, kanban, media and delegation.
fn executor(resolved: &Resolved, client: &Arc<LlmClient>) -> ToolExecutor {
    ToolExecutor::with_home(&resolved.workspace, &resolved.home)
        .with_media(Arc::clone(client))
        .with_runner(Arc::new(LlmSubAgent::new(
            Arc::clone(client),
            resolved.workspace.clone(),
            resolved.home.clone(),
        )))
}

/// The bundled catalogue plus the operator's `~/.axo/models.json`.
fn models_catalog(resolved: &Resolved) -> axo_core::Catalog {
    use axo_core::models::Catalog;
    let mut catalog = Catalog::bundled();
    let path = resolved.home.join("models.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        match Catalog::parse(&text) {
            Ok(user) => catalog.absorb(user),
            Err(err) => eprintln!("ignoring {}: {err}", path.display()),
        }
    }
    if catalog.find(&resolved.model).is_none() {
        catalog.insert(
            "aktif",
            "Dari AXO_MODEL",
            axo_core::ModelEntry {
                id: resolved.model.clone(),
                label: resolved.model.clone(),
                base_url: resolved.base_url.clone(),
                context_window: resolved.context_window,
                note: "model yang dipakai saat axo dijalankan".into(),
                hf_repo: None,
                quant: None,
                api_key_env: None,
                compact_prompt: false,
                tools: axo_core::models::ToolScope::All(true),
            },
        );
    }
    catalog
}

fn client(resolved: &Resolved) -> anyhow::Result<Arc<LlmClient>> {
    let api_key = resolved
        .api_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("set AXO_API_KEY (or OPENAI_API_KEY) to talk to a model"))?;
    let mut config = LlmConfig::new(resolved.base_url.clone(), api_key, resolved.model.clone());
    config.max_tokens = Some(8192);
    // A local model can spend minutes on prompt processing before the first
    // byte, so the idle budget has to be tunable.
    if let Some(secs) = std::env::var("AXO_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|secs| *secs > 0)
    {
        config.timeout_secs = secs;
    }
    Ok(Arc::new(LlmClient::new(config)?))
}

fn print_banner(resolved: &Resolved) {
    use axo_tui::banner::{Facts, FactsInput};

    let facts = Facts::collect(FactsInput {
        model: &resolved.model,
        base_url: &resolved.base_url,
        context_window: resolved.context_window,
        enabled_tools: resolved.enabled_tools.len(),
        session_id: "cli",
        history_len: 0,
        workspace: &resolved.workspace,
    });
    println!("{}", axo_tui::banner::plain(&facts));
    println!();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "axo_web=info,axo_core=info".into()),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let resolved = resolve(&cli);

    match cli.command.unwrap_or(Command::Tui) {
        Command::Banner => {
            print_banner(&resolved);
            Ok(())
        }
        Command::Doctor => {
            let contract = axo_core::contract();
            println!("{BIN_NAME} {}", env!("CARGO_PKG_VERSION"));
            println!("model      : {}", resolved.model);
            println!("base url   : {}", resolved.base_url);
            println!("home       : {}", resolved.home.display());
            println!("workspace  : {}", resolved.workspace.display());
            println!(
                "api key    : {}",
                if resolved.api_key.is_some() {
                    "set"
                } else {
                    "missing"
                }
            );
            println!(
                "tools      : {} across {} toolsets (upstream {})",
                contract.tool_count,
                contract.toolsets.len(),
                contract.upstream.commit.as_deref().unwrap_or("unknown"),
            );
            let (functional, gated) = axo_core::coverage();
            println!(
                "functional : {functional}/{} tools ({} need a desktop session)",
                contract.tool_count,
                gated.len()
            );
            println!("context    : {} tokens", resolved.context_window);
            println!("prompts    : {}", contract.prompts.len());
            Ok(())
        }
        Command::Models => {
            let catalog = models_catalog(&resolved);
            for group in &catalog.groups {
                println!("{}", group.label);
                for entry in &group.models {
                    let marker = if entry.id == resolved.model { "*" } else { " " };
                    println!(
                        " {marker} {:<28} {:<40} {}",
                        entry.id, entry.label, entry.note
                    );
                }
            }
            println!();
            println!("* model aktif · pilih dengan --model <id> atau dari GUI");
            Ok(())
        }
        Command::Run { prompt } => {
            let client = client(&resolved)?;
            let options = axo_tui::TuiOptions {
                model: resolved.model.clone(),
                base_url: resolved.base_url.clone(),
                workspace: resolved.workspace.clone(),
                home: resolved.home.clone(),
                session_id: "cli".to_string(),
                enabled_tools: resolved.enabled_tools.clone(),
                context_window: resolved.context_window,
            };
            run_once(client, options, prompt).await
        }
        Command::Serve { bind, token } => {
            let options = axo_web::ServeOptions {
                bind,
                token: token
                    .or_else(|| std::env::var("AXO_WEB_TOKEN").ok())
                    .filter(|token| !token.trim().is_empty()),
                model: resolved.model.clone(),
                session_id: "web".to_string(),
                home: resolved.home.clone(),
                workspace: resolved.workspace.clone(),
                enabled_tools: resolved.enabled_tools.clone(),
                context_window: resolved.context_window,
            };
            axo_web::serve(options, (*client(&resolved)?).clone()).await
        }
        Command::Tui => {
            let client = client(&resolved)?;
            let options = axo_tui::TuiOptions {
                model: resolved.model.clone(),
                base_url: resolved.base_url.clone(),
                workspace: resolved.workspace.clone(),
                home: resolved.home.clone(),
                session_id: "tui".to_string(),
                enabled_tools: resolved.enabled_tools.clone(),
                context_window: resolved.context_window,
            };
            let executor = executor(&resolved, &client);
            axo_tui::run((*client).clone(), executor, options, resolved.model).await
        }
    }
}

async fn run_once(
    client: Arc<LlmClient>,
    options: axo_tui::TuiOptions,
    prompt: String,
) -> anyhow::Result<()> {
    use axo_core::agent::{Agent, AgentConfig, TurnObserver};
    use axo_core::memory::{MemoryFiles, Store};
    use axo_core::tools::ToolExecutor;

    struct Printer;
    impl TurnObserver for Printer {
        fn text(&mut self, chunk: &str) {
            use std::io::Write;
            let mut out = std::io::stdout();
            let _ = out.write_all(chunk.as_bytes());
            let _ = out.flush();
        }
    }

    std::fs::create_dir_all(&options.home)?;
    let store = Store::open(options.home.join("sessions.db"))?;
    let executor = ToolExecutor::with_home(&options.workspace, &options.home)
        .with_media(Arc::clone(&client))
        .with_runner(Arc::new(LlmSubAgent::new(
            Arc::clone(&client),
            options.workspace.clone(),
            options.home.clone(),
        )));
    let mut agent = Agent::new(
        (*client).clone(),
        executor,
        store,
        MemoryFiles::new(&options.home),
        options.session_id.clone(),
        AgentConfig {
            enabled_tools: options.enabled_tools.clone(),
            context_window: options.context_window,
            ..AgentConfig::default()
        },
    );
    agent.hydrate()?;
    match agent.run_turn(&prompt, &mut Printer).await {
        Ok(outcome) => {
            if !outcome.text.ends_with('\n') {
                println!();
            }
            Ok(())
        }
        Err(err) => anyhow::bail!(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_allowlist_ignores_blank_entries() {
        assert!(parse_tools(None).is_empty());
        assert!(parse_tools(Some("  ")).is_empty());
        assert_eq!(
            parse_tools(Some(" terminal, read_file ,,web_search ")),
            vec![
                "terminal".to_string(),
                "read_file".to_string(),
                "web_search".to_string()
            ]
        );
    }

    #[test]
    fn tool_allowlist_filters_the_contract() {
        let enabled = ["terminal".to_string()];
        let names: Vec<&str> = enabled.iter().map(String::as_str).collect();
        let payload = axo_core::contract::tools_payload(&names);
        assert_eq!(payload.len(), 1);
    }
}
