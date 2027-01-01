//! Hugging Face downloads with terminal progress.
//!
//! The GGUF is fetched straight from `huggingface.co/<repo>/resolve/main/<file>`
//! and streamed to `<dest>.part` before the rename, so an interrupted download
//! never leaves a truncated file that looks complete.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use futures::StreamExt;

/// Builds the file name a GGUF repo uses for a quant:
/// `owner/Dolphin3.0-Qwen2.5-0.5B-GGUF` + `Q4_K_M` → `Dolphin3.0-Qwen2.5-0.5B-Q4_K_M.gguf`.
pub fn file_for_quant(repo: &str, quant: &str) -> String {
    let base = repo.rsplit('/').next().unwrap_or(repo);
    let base = base.strip_suffix("-GGUF").unwrap_or(base);
    format!("{base}-{quant}.gguf")
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Streams one file to `dest`, reporting progress on stderr.
pub async fn pull(repo: &str, file: &str, dest: &Path) -> Result<PathBuf> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("membuat direktori {}", parent.display()))?;
    }

    let url = format!("https://huggingface.co/{repo}/resolve/main/{file}");
    let client = reqwest::Client::builder()
        .user_agent(concat!("axo/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let response = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("mengunduh {url}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(anyhow!(
            "{repo}/{file} tidak bisa diunduh ({status}); cek nama repo dan kuantisasi"
        ));
    }

    let total = response.content_length().unwrap_or(0);
    let part = dest.with_extension("part");
    let mut file_out =
        std::fs::File::create(&part).with_context(|| format!("menulis {}", part.display()))?;

    eprintln!(
        "mengunduh {file} ({}) dari {repo}",
        if total > 0 {
            human(total)
        } else {
            "ukuran tidak dilaporkan".into()
        }
    );

    let mut received = 0u64;
    let mut last = Instant::now();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("koneksi terputus saat mengunduh")?;
        file_out.write_all(&chunk)?;
        received += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(200) {
            let template = if total > 0 {
                format!(
                    "  {} / {} ({:.0}%)",
                    human(received),
                    human(total),
                    received as f64 * 100.0 / total as f64
                )
            } else {
                format!("  {}", human(received))
            };
            eprint!("\r{template:<48}");
            last = Instant::now();
        }
    }
    file_out.flush()?;
    drop(file_out);
    eprintln!(
        "\r  selesai: {} ({} byte){:<20}",
        human(received),
        received,
        ""
    );

    if total > 0 && received != total {
        let _ = std::fs::remove_file(&part);
        return Err(anyhow!(
            "unduhan tidak lengkap: {received} dari {total} byte"
        ));
    }

    std::fs::rename(&part, dest)
        .with_context(|| format!("memindahkan {} ke {}", part.display(), dest.display()))?;
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_follow_the_quant() {
        assert_eq!(
            file_for_quant("bartowski/Dolphin3.0-Qwen2.5-0.5B-GGUF", "Q4_K_M"),
            "Dolphin3.0-Qwen2.5-0.5B-Q4_K_M.gguf"
        );
        assert_eq!(
            file_for_quant("mradermacher/LFM2.5-350M-Uncensored-i1-GGUF", "Q4_K_M"),
            "LFM2.5-350M-Uncensored-i1-Q4_K_M.gguf"
        );
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(397_811_008), "379.4 MB");
    }
}
