//! The tokenizer is rebuilt from GGUF metadata instead of being downloaded.
//! That is only safe if it produces the same ids as the original
//! `tokenizer.json`, so this test compares both on strings that matter:
//! Indonesian prose, English, code, and multi-byte characters.
//!
//!   AXO_TEST_GGUF=.../model-Q4_K_M.gguf \
//!   AXO_TEST_TOKENIZER_JSON=.../tokenizer.json \
//!     cargo test --release -p axo-local --test tokenizer_parity -- --nocapture

use axo_local::Model;

const SAMPLES: [&str; 6] = [
    "Sebutkan tiga warna primer dalam satu baris.",
    "Halo, apa kabar? Saya sedang menguji model lokal tanpa llama.cpp.",
    "fn main() { println!(\"halo\"); }",
    "The quick brown fox jumps over the lazy dog.",
    "Emoji: 🐉🔥 — tanda hubung dan aksen éàü",
    "  spasi    berlebih\t\tdan tab  ",
];

#[test]
fn the_rebuilt_tokenizer_matches_hugging_face() {
    let (Ok(gguf), Ok(reference)) = (
        std::env::var("AXO_TEST_GGUF"),
        std::env::var("AXO_TEST_TOKENIZER_JSON"),
    ) else {
        eprintln!("AXO_TEST_GGUF / AXO_TEST_TOKENIZER_JSON tidak diset: uji dilewati");
        return;
    };

    let model = Model::load(std::path::Path::new(&gguf), "uji").expect("memuat model");
    let hf = tokenizers::Tokenizer::from_file(&reference).expect("membaca tokenizer.json");

    for sample in SAMPLES {
        let ours = model.encode_text(sample).expect("tokenisasi model");
        let theirs = hf
            .encode(sample, false)
            .expect("tokenisasi referensi")
            .get_ids()
            .to_vec();
        assert_eq!(ours, theirs, "id berbeda untuk {sample:?}");
        eprintln!("{sample:.40} → {} token", ours.len());
    }
}
