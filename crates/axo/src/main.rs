//! `axo` — one binary, three faces: the terminal UI, the web server, and a
//! one-shot run. `axo banner` exists so a build can prove its mascot without a
//! terminal attached.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use axo_core::llm::{LlmClient, LlmConfig};

const BIN_NAME: &str = "axo";

#[derive(Parser, Debug)]
#[command(
    name = BIN_NAME,
    version,
    about = "AXO AGENT — terminal agent with Hermes intelligence",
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
}

struct Resolved {
    base_url: String,
    api_key: Option<String>,
    model: String,
    home: PathBuf,
    workspace: PathBuf,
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
        model: cli.model.clone().unwrap_or_else(|| "gpt-4.1-mini".to_string()),
        home,
        workspace,
    }
}

fn client(resolved: &Resolved) -> anyhow::Result<LlmClient> {
    let api_key = resolved
        .api_key
        .clone()
        .ok_or_else(|| anyhow::anyhow!("set AXO_API_KEY (or OPENAI_API_KEY) to talk to a model"))?;
    let mut config = LlmConfig::new(resolved.base_url.clone(), api_key, resolved.model.clone());
    config.max_tokens = Some(8192);
    Ok(LlmClient::new(config)?)
}

fn print_banner() {
    for line in axo_tui::banner::art() {
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        println!("{text}");
    }
    println!();
    println!("  AXO AGENT · terminal agent · Hermes intelligence");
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
            print_banner();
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
                if resolved.api_key.is_some() { "set" } else { "missing" }
            );
            println!(
                "tools      : {} across {} toolsets (upstream {})",
                contract.tool_count,
                contract.toolsets.len(),
                contract.upstream.commit.as_deref().unwrap_or("unknown"),
            );
            println!("prompts    : {}", contract.prompts.len());
            Ok(())
        }
        Command::Run { prompt } => {
            let options = axo_tui::TuiOptions {
                model: resolved.model.clone(),
                workspace: resolved.workspace.clone(),
                home: resolved.home.clone(),
                session_id: "cli".to_string(),
                enabled_tools: Vec::new(),
            };
            run_once(client(&resolved)?, options, prompt).await
        }
        Command::Serve { bind } => {
            let options = axo_web::ServeOptions {
                bind,
                model: resolved.model.clone(),
                session_id: "web".to_string(),
                home: resolved.home.clone(),
                workspace: resolved.workspace.clone(),
                enabled_tools: Vec::new(),
            };
            axo_web::serve(options, client(&resolved)?).await
        }
        Command::Tui => {
            let options = axo_tui::TuiOptions {
                model: resolved.model.clone(),
                workspace: resolved.workspace.clone(),
                home: resolved.home.clone(),
                session_id: "tui".to_string(),
                enabled_tools: Vec::new(),
            };
            axo_tui::run(client(&resolved)?, options, resolved.model).await
        }
    }
}

async fn run_once(
    backend: LlmClient,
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
    let mut agent = Agent::new(
        backend,
        ToolExecutor::new(&options.workspace),
        store,
        MemoryFiles::new(&options.home),
        options.session_id.clone(),
        AgentConfig { enabled_tools: options.enabled_tools.clone(), ..AgentConfig::default() },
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
