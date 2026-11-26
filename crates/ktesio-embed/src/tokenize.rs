//! BERT-style pre-tokenization plus greedy longest-match pieces. Exact for
//! WordPiece vocabularies; a close approximation for unigram ones, which is
//! plenty for mean-pooled static embeddings.

use crate::{Model, Scheme, split_ident};

const MAX_WORD: usize = 100;
const MAX_TOKENS: usize = 512;

fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_whitespace())
}

pub(crate) fn encode(text: &str, m: &Model, out: &mut Vec<u32>) {
    let text = split_ident(text);
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut Vec<u32>| {
        if !w.is_empty() {
            piece(w, m, out);
            w.clear();
        }
    };
    for c in text.chars() {
        if out.len() >= MAX_TOKENS {
            break;
        }
        if c.is_whitespace() {
            flush(&mut word, out);
        } else if is_punct(c) {
            flush(&mut word, out);
            let mut p = String::new();
            p.push(c);
            piece(&p, m, out);
        } else if m.lowercase {
            word.extend(c.to_lowercase());
        } else {
            word.push(c);
        }
    }
    flush(&mut word, out);
    out.truncate(MAX_TOKENS);
}

fn piece(word: &str, m: &Model, out: &mut Vec<u32>) {
    if word.chars().count() > MAX_WORD {
        return;
    }
    let mut start = 0;
    let mut buf = String::new();
    let before = out.len();
    while start < word.len() {
        let mut end = word.len();
        let mut found = None;
        while end > start {
            if !word.is_char_boundary(end) {
                end -= 1;
                continue;
            }
            buf.clear();
            match (m.scheme, start) {
                (Scheme::WordPiece, 0) => {}
                (Scheme::WordPiece, _) => buf.push_str("##"),
                (Scheme::Unigram, 0) => buf.push('▁'),
                (Scheme::Unigram, _) => {}
            }
            buf.push_str(&word[start..end]);
            if let Some(&id) = m.vocab.get(buf.as_str()) {
                found = Some(id);
                break;
            }
            end -= 1;
        }
        match found {
            Some(id) => {
                if Some(id) != m.unk {
                    out.push(id);
                }
                start = end;
            }
            None => {
                // WordPiece marks the whole word unknown; drop what it added.
                if m.scheme == Scheme::WordPiece {
                    out.truncate(before);
                    return;
                }
                // Unigram: skip one char and go on.
                start += word[start..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
}
