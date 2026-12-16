use std::fs;
use std::path::Path;

/// A tiny WordPiece model folder (the format `ktesio_embed::convert_dir` reads).
pub fn tiny_model(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let words = [
        "[PAD]", "[UNK]", "parse", "config", "file", "##s", "export", "csv", "money", "pay",
        "##ment", "user", "login", "src", "rs", "fn", "pub",
    ];
    let dim = 8;
    let mut data = Vec::new();
    for i in 0..words.len() {
        for d in 0..dim {
            let v: f32 = if d == i % dim { 1.0 } else { 0.05 * d as f32 };
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    let header = serde_json::json!({
        "embeddings": {"dtype": "F32", "shape": [words.len(), dim], "data_offsets": [0, data.len()]}
    })
    .to_string();
    let mut st = Vec::new();
    st.extend_from_slice(&(header.len() as u64).to_le_bytes());
    st.extend_from_slice(header.as_bytes());
    st.extend_from_slice(&data);
    fs::write(dir.join("model.safetensors"), st).unwrap();
    let vocab: serde_json::Map<String, serde_json::Value> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (w.to_string(), serde_json::json!(i)))
        .collect();
    let tok = serde_json::json!({
        "normalizer": {"type": "BertNormalizer", "lowercase": true},
        "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##", "vocab": vocab}
    });
    fs::write(dir.join("tokenizer.json"), tok.to_string()).unwrap();
    fs::write(dir.join("config.json"), r#"{"normalize": true}"#).unwrap();
}
