//! `axo` — one binary, three faces: the terminal UI, the web server, and a
//! one-shot run. `axo banner` exists so a build can prove its mascot without a
//! terminal attached.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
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

    /// GGUF quantisation for a local model, e.g. Q4_K_M (default) or Q8_0.
    #[arg(long, global = true, env = "AXO_QUANT")]
    quant: Option<String>,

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
    /// Run a GGUF model inside this process: download it, then open the UI.
    Local {
        /// Catalogue id (or the default local model).
        #[arg(long)]
        model: Option<String>,
        /// Loopback port for the embedded chat endpoint. 0 picks a free one.
        #[arg(long, default_value_t = 8977)]
        port: u16,
        /// Only download the weights, then exit.
        #[arg(long)]
        pull: bool,
        /// Keep serving on the loopback port instead of opening the UI.
        #[arg(long)]
        serve: bool,
        /// Answer one prompt and exit instead of opening the UI.
        #[arg(long)]
        prompt: Option<String>,
    },
    /// Print the Axo banner and exit.
    Banner,
    /// Report configuration and the embedded tool contract.
    Doctor,
    /// List the models the picker offers.
    Models,
}

/// The model `axo local` reaches for when nothing names one.
const DEFAULT_LOCAL_MODEL: &str = "dolphin3.0-qwen2.5-0.5b";

struct Resolved {
    base_url: String,
    api_key: Option<String>,
    model: String,
    home: PathBuf,
    workspace: PathBuf,
    context_window: usize,
    enabled_tools: Vec<String>,
    compact_prompt: bool,
    quant: Option<String>,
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
        compact_prompt: false,
        quant: cli.quant.clone(),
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
                hf_file: None,
                local: false,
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

/// Port the embedded engine listens on unless `--port` says otherwise.
const DEFAULT_LOCAL_PORT: u16 = 8977;

/// The catalogue entry for the selected model, when it is one `axo` runs
/// itself rather than one it reaches over HTTP.
fn local_entry(resolved: &Resolved) -> Option<axo_core::ModelEntry> {
    let mut entry = models_catalog(resolved)
        .find(&resolved.model)
        .filter(|entry| entry.local)
        .cloned()?;
    if let Some(quant) = resolved.quant.clone() {
        with_quant(&mut entry, quant);
    }
    Some(entry)
}

/// A different quantisation is a different file name, so the pinned `hf_file`
/// from the catalogue has to go with it.
fn with_quant(entry: &mut axo_core::ModelEntry, quant: String) {
    entry.quant = Some(quant);
    entry.hf_file = None;
}

fn local_file(entry: &axo_core::ModelEntry) -> anyhow::Result<(String, String)> {
    let repo = entry
        .hf_repo
        .clone()
        .ok_or_else(|| anyhow::anyhow!("{}: hf_repo kosong di katalog", entry.id))?;
    let quant = entry.quant.clone().unwrap_or_else(|| "Q4_K_M".to_string());
    let file = entry
        .hf_file
        .clone()
        .unwrap_or_else(|| axo_local::download::file_for_quant(&repo, &quant));
    Ok((repo, file))
}

/// Downloads the weights when they are missing, then serves the model from this
/// process. The returned `Resolved` points every later step at the loopback
/// endpoint, so the agent loop, tools and UI need no local-model branch.
async fn start_local(
    base: &Resolved,
    entry: &axo_core::ModelEntry,
    port: u16,
) -> anyhow::Result<(Resolved, axo_local::LocalServer)> {
    let (repo, file) = local_file(entry)?;
    let path = axo_local::engine::ensure_weights(&base.home, &entry.id, &repo, &file).await?;

    // Fail before spending two seconds loading weights the loopback port cannot
    // serve anyway.
    std::net::TcpListener::bind(("127.0.0.1", port))
        .with_context(|| format!("port {port} sedang dipakai; pakai --port untuk port lain"))?;

    eprintln!("memuat {} dari {}", entry.label, path.display());
    let id = entry.id.clone();
    let model = tokio::task::spawn_blocking(move || axo_local::Model::load(&path, id)).await??;
    let context = entry.context_window.min(model.context_length());
    let server = axo_local::start(model, entry.id.clone(), port)
        .await
        .with_context(|| {
            format!("tidak bisa melayani 127.0.0.1:{port}; pakai --port untuk port lain")
        })?;
    eprintln!(
        "{} siap · {} · context {} token · tanpa llama.cpp",
        entry.label, server.base_url, context
    );

    let enabled_tools = match &entry.tools {
        axo_core::models::ToolScope::Only(names) => names.clone(),
        axo_core::models::ToolScope::All(_) => base.enabled_tools.clone(),
    };

    Ok((
        Resolved {
            base_url: server.base_url.clone(),
            api_key: Some("local".to_string()),
            model: entry.id.clone(),
            home: base.home.clone(),
            workspace: base.workspace.clone(),
            context_window: context,
            enabled_tools,
            compact_prompt: entry.compact_prompt,
            quant: base.quant.clone(),
        },
        server,
    ))
}

fn tui_options(resolved: &Resolved, session: &str) -> axo_tui::TuiOptions {
    axo_tui::TuiOptions {
        model: resolved.model.clone(),
        base_url: resolved.base_url.clone(),
        workspace: resolved.workspace.clone(),
        home: resolved.home.clone(),
        session_id: session.to_string(),
        enabled_tools: resolved.enabled_tools.clone(),
        context_window: resolved.context_window,
        compact_prompt: resolved.compact_prompt,
    }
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
    let mut resolved = resolve(&cli);
    let command = cli.command.unwrap_or(Command::Tui);

    // A local catalogue entry brings its own backend: the weights are fetched
    // here, in the terminal, and inference runs inside this process.
    let mut local_server: Option<axo_local::LocalServer> = None;
    if !matches!(
        command,
        Command::Local { .. } | Command::Banner | Command::Doctor | Command::Models
    ) {
        if let Some(entry) = local_entry(&resolved) {
            let (local, server) = start_local(&resolved, &entry, DEFAULT_LOCAL_PORT).await?;
            resolved = local;
            local_server = Some(server);
        }
    }

    let outcome = match command {
        Command::Local {
            model,
            port,
            pull,
            serve,
            prompt,
        } => {
            let catalog = models_catalog(&resolved);
            let wanted = model.unwrap_or_else(|| DEFAULT_LOCAL_MODEL.to_string());
            let mut entry = catalog.find(&wanted).cloned().ok_or_else(|| {
                anyhow::anyhow!("{wanted} tidak ada di katalog; jalankan `axo models`")
            })?;
            if let Some(quant) = cli.quant.clone() {
                with_quant(&mut entry, quant);
            }

            if pull {
                let (repo, file) = local_file(&entry)?;
                let path =
                    axo_local::engine::ensure_weights(&resolved.home, &entry.id, &repo, &file)
                        .await?;
                println!("{} tersimpan: {}", entry.label, path.display());
                return Ok(());
            }

            let (local, server) = start_local(&resolved, &entry, port).await?;
            if serve {
                println!("{}", local.base_url);
                tokio::signal::ctrl_c().await?;
                server.stop();
                return Ok(());
            }
            let outcome = match prompt {
                Some(prompt) => {
                    let client = client(&local)?;
                    run_once(client, tui_options(&local, "cli"), prompt).await
                }
                None => {
                    let client = client(&local)?;
                    let executor = executor(&local, &client);
                    axo_tui::run(
                        (*client).clone(),
                        executor,
                        tui_options(&local, "tui"),
                        local.model.clone(),
                    )
                    .await
                }
            };
            server.stop();
            outcome
        }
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
            run_once(client, tui_options(&resolved, "cli"), prompt).await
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
            let options = tui_options(&resolved, "tui");
            let executor = executor(&resolved, &client);
            axo_tui::run((*client).clone(), executor, options, resolved.model).await
        }
    };

    if let Some(server) = local_server {
        server.stop();
    }
    outcome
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
    agent.set_compact_prompt(options.compact_prompt);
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
