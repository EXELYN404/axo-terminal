//! `axo` — the AXO AGENT binary.

use std::sync::Arc;

use anyhow::{Context, Result};
use axo_core::agent::{Agent, AgentEvent, Phase};
use axo_core::prompt::Platform;
use axo_core::Config;

const HELP: &str = "\
AXO AGENT — an agent that runs in your terminal and your browser.

USAGE
    axo serve [--bind ADDR] [--token TOKEN]   start the web chat
    axo chat [--session ID]                   talk to the agent in the terminal
    axo --version                             print the version

ENVIRONMENT
    AXO_HOME            state directory (default ~/.axo): sessions.db, MEMORY.md, USER.md, skills/
    AXO_MODEL           pin one model instead of the AxoLLM rotation
    AXO_API_KEY         BYOK key; used before the free AxoLLM catalogue
    AXO_BASE_URL        BYOK endpoint (default https://api.openai.com/v1)
    AXO_TOOLS           comma-separated tool names to advertise
    AXO_CONTEXT_WINDOW  token budget used to decide when to compact (default 128000)
";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|arg| arg.as_str()) {
        None | Some("help") | Some("-h") | Some("--help") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--version") | Some("-V") | Some("version") => {
            println!("axo {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("serve") => serve(&args[1..]).await,
        Some("chat") => chat(&args[1..]).await,
        Some(other) => {
            eprintln!("unknown command '{other}'\n\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == name {
            return iter.next().cloned();
        }
        if let Some(value) = arg.strip_prefix(&format!("{name}=")) {
            return Some(value.to_string());
        }
    }
    None
}

async fn serve(args: &[String]) -> Result<()> {
    let mut config = Config::default();
    if let Some(bind) = flag(args, "--bind") {
        config.bind = bind;
    }
    if let Some(token) = flag(args, "--token") {
        config.token = token;
    }
    if let Some(model) = flag(args, "--model") {
        config.model = Some(model);
    }
    if let Some(home) = flag(args, "--home") {
        config.home = std::path::PathBuf::from(home);
    }
    if let Some(workspace) = flag(args, "--workspace") {
        config.workspace = std::path::PathBuf::from(workspace);
    }
    if let Some(tools) = flag(args, "--tools") {
        config.tools = Some(tools.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
    }
    config.prepare().context("prepare AXO home")?;
    let bind = config.bind.clone();
    axo_web::serve(config, bind).await
}


/// The opening banner: Axo as a block-art plush. Pink hood (256-colour 218),
/// cream face (230), dark ink (236). Plain ASCII when colour is off.
const BANNER: [&str; 9] = [
    "    ▄▄▄   ▄▄▄    ",
    "  ▄███████████▄  ",
    " ███████████████ ",
    " ███▄▄▄▄▄▄▄▄▄███ ",
    " ████ ●   ● ████ ",
    " ████   ‿   ████ ",
    " ███▀▀▀▀▀▀▀▀▀███ ",
    "  ▀███████████▀  ",
    "    ▀▀   ▀▀      ",
];

fn banner(use_colour: bool) -> String {
    let mut out = String::new();
    for (row, line) in BANNER.iter().enumerate() {
        for (col, glyph) in line.chars().enumerate() {
            let face = (3..7).contains(&row) && (4..13).contains(&col);
            let ink = glyph == '●' || glyph == '‿';
            let colour = if ink {
                "\u{1b}[38;5;236m"
            } else if face {
                "\u{1b}[38;5;230m"
            } else {
                "\u{1b}[38;5;218m"
            };
            if use_colour {
                out.push_str(colour);
                out.push(glyph);
                out.push_str("\u{1b}[0m");
            } else {
                out.push(glyph);
            }
        }
        out.push('\n');
    }
    out
}

fn colour_allowed() -> bool {
    std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").map(|term| term != "dumb").unwrap_or(true)
}

async fn chat(args: &[String]) -> Result<()> {
    let mut config = Config::default();
    if let Some(model) = flag(args, "--model") {
        config.model = Some(model);
    }
    if let Some(tools) = flag(args, "--tools") {
        config.tools = Some(tools.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
    }
    let session = flag(args, "--session").unwrap_or_else(|| "cli".to_string());
    let mut agent = Agent::new(Arc::new(config), session, Platform::Cli)?;
    print!("{}", banner(colour_allowed()));
    println!("AXO AGENT {} — model {}. Ctrl-D to exit.", env!("CARGO_PKG_VERSION"), agent.model);
    let mut line = String::new();
    loop {
        use std::io::{BufRead, Write};
        print!("\n› ");
        std::io::stdout().flush().ok();
        line.clear();
        if std::io::stdin().lock().read_line(&mut line)? == 0 {
            println!();
            return Ok(());
        }
        let input = line.trim().to_string();
        if input.is_empty() {
            continue;
        }
        if input == "/exit" || input == "/quit" {
            return Ok(());
        }
        let mut streaming = false;
        let mut printer = |event: AgentEvent| match event.phase {
            Phase::Thinking => {
                if !streaming {
                    print!("\r… thinking");
                    std::io::stdout().flush().ok();
                }
            }
            Phase::Streaming => {
                if !streaming {
                    print!("\r          \r");
                    streaming = true;
                }
                if let Some(text) = event.text {
                    print!("{text}");
                    std::io::stdout().flush().ok();
                }
            }
            Phase::Tool => {
                if let Some(tool) = event.tool {
                    println!("\n  ⚙ {tool} {}", event.detail.unwrap_or_default());
                }
            }
            Phase::Error => {
                println!("\n  ✖ {}", event.detail.unwrap_or_default());
            }
            Phase::Done => {}
        };
        if let Err(error) = agent.run_turn(&input, &mut printer).await {
            println!("\n  ✖ {error:#}");
        }
        println!();
    }
}
