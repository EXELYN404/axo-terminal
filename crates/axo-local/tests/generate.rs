//! Real-model smoke test. It needs weights on disk, so it stays quiet unless
//! `AXO_TEST_GGUF` points at a GGUF file:
//!
//!   AXO_TEST_GGUF=~/.axo/models/dolphin3.0-qwen2.5-0.5b/*.gguf \
//!     cargo test --release -p axo-local --test generate -- --nocapture

use axo_local::{ChatMessage, GenerateOptions, Model};

#[test]
fn a_local_model_answers_and_reports_speed() {
    let Ok(path) = std::env::var("AXO_TEST_GGUF") else {
        eprintln!("AXO_TEST_GGUF tidak diset: uji model nyata dilewati");
        return;
    };

    let mut model = Model::load(std::path::Path::new(&path), "uji").expect("memuat model");
    let mut text = String::new();
    let started = std::time::Instant::now();
    let stats = model
        .generate(
            &[ChatMessage {
                role: "user".into(),
                content: "Siapa kamu? Jawab satu kalimat.".into(),
            }],
            &GenerateOptions {
                max_tokens: 48,
                temperature: None,
                ..GenerateOptions::default()
            },
            |delta| text.push_str(delta),
            &|| false,
        )
        .expect("menghasilkan jawaban");

    let elapsed = started.elapsed();
    eprintln!("jawaban: {}", text.trim());
    eprintln!(
        "{} token dalam {:?} ({:.1} tok/s), prompt {} token",
        stats.completion_tokens,
        elapsed,
        stats.completion_tokens as f64 / elapsed.as_secs_f64(),
        stats.prompt_tokens
    );
    assert!(!text.trim().is_empty(), "model tidak menghasilkan teks");
}
