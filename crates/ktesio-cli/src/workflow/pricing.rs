//! Public list-price estimates for measured text usage. Never settle an
//! operator charge, release a reservation or change a host-reported bill.
use ktesio_hosts::{ExecOut, Runner, Usage};
use ktesio_model::{
    Error, Repo, Result,
    outcome::{self, Outcome, now},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::process::{Command, Stdio};

const OPENAI: &str = "https://developers.openai.com/api/docs/pricing.md";
const ANTHROPIC: &str = "https://platform.claude.com/docs/en/about-claude/pricing.md";
const CATALOG: &str = "https://models.dev/api.json";
const TTL: u64 = 3600;
const CATEGORIES: [&str; 5] = [
    "input",
    "output",
    "cache_read",
    "cache_write",
    "cache_write_long",
];

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Sample {
    id: String,
    provider: String,
    model: String,
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    #[serde(default)]
    cache_write_long: u64,
    #[serde(default)]
    aggregate: bool,
}
impl Sample {
    fn counts(&self) -> [u64; 5] {
        [
            self.input,
            self.output,
            self.cache_read,
            self.cache_write,
            self.cache_write_long,
        ]
    }
    fn context(&self) -> Option<u64> {
        self.input
            .checked_add(self.cache_read)?
            .checked_add(self.cache_write)?
            .checked_add(self.cache_write_long)
    }
    fn usable(&self) -> bool {
        !self.provider.trim().is_empty()
            && !matches!(self.model.trim(), "" | "default" | "unknown")
            && self
                .context()
                .and_then(|n| n.checked_add(self.output))
                .is_some_and(|n| n > 0 && n <= 1 << 53)
    }
}

type Rates = [Option<f64>; 5];

#[derive(Serialize, Deserialize, Clone)]
struct Price {
    source: String,
    fetched_at: u64,
    standard: Rates,
    long: Option<(u64, Rates)>,
}

fn finite(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.).then_some(v)
}

fn dollars(cell: &str) -> Option<f64> {
    let n = cell.split_whitespace().next()?.strip_prefix('$')?;
    finite(n.parse().ok()?)
}

// Headers and units are part of the schema. Do not silently interpret a
// different service tier, a renamed column or a rate per thousand tokens.
fn official(text: &str, s: &Sample) -> Option<Price> {
    let ai = s.provider == "openai";
    let header = if ai {
        "### Standard pricing data"
    } else {
        "## Model pricing"
    };
    let table = text.split_once(header)?.1.split("\n##").next()?;
    let mut columns = "";
    let mut standard = None;
    let mut long = None;
    for line in table.lines().filter(|l| l.starts_with('|')) {
        if line.starts_with("| Model |") {
            columns = line.trim();
            continue;
        }
        let c: Vec<_> = line.split('|').skip(1).map(str::trim).collect();
        let name = c[0].split(" (").next()?;
        if ai {
            if name != s.model {
                continue;
            }
            if columns == "| Model | Input | Output | Cached input |" && c.len() == 5 {
                standard = Some([dollars(c[1]), dollars(c[2]), dollars(c[3]), None, None]);
            } else if columns
                == "| Model | Short context input | Short context output | Short context cached input | Short context 30m write | Short context 12h write | Long context input | Long context output | Long context cached input | Long context 30m write | Long context 12h write |"
                && c.len() == 12
                && text.contains("up to 272,000 input tokens")
            {
                standard = Some(std::array::from_fn(|i| dollars(c[i + 1])));
                long = Some((272_000, std::array::from_fn(|i| dollars(c[i + 6]))));
            }
        } else if name.to_ascii_lowercase().replace([' ', '.'], "-") == s.model
            && columns
                == "| Model | Base input tokens | 5m cache writes | 1h cache writes | Cache hits and refreshes | Output tokens |"
            && c.len() == 7
            && c[1..6].iter().all(|v| v.contains("/ MTok"))
        {
            let rates = [
                dollars(c[1]),
                dollars(c[5]),
                dollars(c[4]),
                dollars(c[2]),
                dollars(c[3]),
            ];
            if c[0].ends_with("(for prompts over 100,000 tokens)") {
                long = Some((100_000, rates));
            } else if c[0] == name || c[0].ends_with("(for prompts up to 100,000 tokens)") {
                standard = Some(rates);
            }
        }
    }
    Some(Price {
        source: if ai { OPENAI } else { ANTHROPIC }.into(),
        fetched_at: now(),
        standard: standard?,
        long,
    })
}

fn catalog(data: &Value, s: &Sample) -> Option<Price> {
    let c = &data
        .get(&s.provider)?
        .get("models")?
        .get(&s.model)?
        .get("cost")?;
    let row = |v: &Value| CATEGORIES.map(|k| v[k].as_f64().and_then(finite));
    let long = if let Some(tiers) = c.get("tiers") {
        let [one] = tiers.as_array()?.as_slice() else {
            return None;
        };
        if one["tier"]["type"] != "context" {
            return None;
        }
        Some((one["tier"]["size"].as_u64()?, row(one)))
    } else {
        c.get("context_over_200k").map(|v| (200_000, row(v)))
    };
    Some(Price {
        source: CATALOG.into(),
        fetched_at: now(),
        standard: row(c),
        long,
    })
}

fn fetch(url: &str) -> Option<String> {
    // Fixed public URLs only. No shell, redirects, project identifiers,
    // prompts, API keys, or configuration from .curlrc.
    if std::env::var_os("KTESIO_NO_PRICE_FETCH").is_some() {
        return None;
    }
    let response = Command::new("curl")
        .args([
            "--disable",
            "--compressed",
            "-fsS",
            "--proto",
            "=https",
            "--max-filesize",
            "33554432",
            "--connect-timeout",
            "3",
            "--max-time",
            "6",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    response
        .status
        .success()
        .then(|| String::from_utf8(response.stdout).ok())?
}

#[derive(Default)]
struct Sources {
    pages: BTreeMap<&'static str, Option<String>>,
    catalog: Option<Value>,
}
impl Sources {
    fn lookup(&mut self, s: &Sample) -> Option<Price> {
        if !s.usable() {
            return None;
        }
        if let Some(url) = match s.provider.as_str() {
            "openai" => Some(OPENAI),
            "anthropic" => Some(ANTHROPIC),
            _ => None,
        } && let Some(text) = self.pages.entry(url).or_insert_with(|| fetch(url))
            && let Some(p) = official(text, s)
        {
            return Some(p);
        }
        let data = self.catalog.get_or_insert_with(|| {
            fetch(CATALOG)
                .and_then(|body| serde_json::from_str(&body).ok())
                .unwrap_or_default()
        });
        catalog(data, s)
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    task: String,
    sample: Sample,
    price: Option<Price>,
}

// Rates are USD per million tokens, so the dot product is in microdollars.
// Round only after summing categories. Keep unknowns distinct from zero.
fn estimate(s: &Sample, p: &Price) -> Option<u64> {
    let context = s.context()?;
    let rates = match &p.long {
        Some((limit, _)) if context > *limit && s.aggregate => return None,
        Some((limit, long)) if context > *limit => long,
        _ => &p.standard,
    };
    let mut total = 0.;
    for (n, rate) in s.counts().into_iter().zip(rates) {
        if n > 0 {
            total += n as f64 * finite((*rate)?)?;
        }
    }
    (s.usable() && total.is_finite() && total <= ((1u64 << 53) as f64)).then(|| total.ceil() as u64)
}

fn parse(v: &Value) -> Result<Entry> {
    serde_json::from_value(v.clone()).map_err(|_| Error::usage("invalid outcome usage record"))
}

pub(super) fn summary(rows: &[Value]) -> Value {
    let mut sum = Some(0_u64);
    let mut unknown = 0;
    let mut models = BTreeMap::new();
    for row in rows {
        let Ok(e) = parse(row) else {
            unknown += 1;
            continue;
        };
        let s = &e.sample;
        let price = e.price.as_ref();
        let value = price.and_then(|p| estimate(s, p));
        if let Some(cost) = value {
            sum = sum.and_then(|v| v.checked_add(cost));
        } else {
            unknown += 1;
        }
        models.insert(
            (s.provider.clone(), s.model.clone()),
            json!({"provider":s.provider,"model":s.model,"price":price}),
        );
    }
    let complete = !rows.is_empty() && unknown == 0;
    json!({"samples":rows.len(),"unpriced":unknown,
        "estimated_usd_micro":if complete{sum}else{None},
        "priced_subtotal_usd_micro":if rows.len()>unknown{sum}else{None},
        "models":models.into_values().collect::<Vec<_>>(),
        "rate_order":CATEGORIES,"basis":"standard text API estimate in USD per million tokens, separate from actual charges"})
}

fn capture(o: &Outcome, task: &str, sample: Sample, sources: &mut Sources) -> Result<Value> {
    let mut price = None;
    for v in o.usage.iter().rev() {
        let old = &v["sample"];
        if old["id"] != sample.id
            && (price.is_some()
                || old["provider"] != sample.provider
                || old["model"] != sample.model)
        {
            continue;
        }
        let old = parse(v)?;
        if old.sample.id == sample.id {
            if old.sample != sample || old.task != task {
                return Err(Error::usage(
                    "usage reference already recorded with different data",
                ));
            }
            return Ok(v.clone());
        }
        if price.is_none()
            && sample.provider == old.sample.provider
            && sample.model == old.sample.model
        {
            price = old
                .price
                .filter(|p| now().checked_sub(p.fetched_at).is_some_and(|age| age < TTL));
        }
    }
    let price = price.or_else(|| sources.lookup(&sample));
    Ok(json!(Entry {
        task: task.into(),
        sample,
        price
    }))
}

// Fetch before taking the cross-worktree lock. Compare again inside it so
// simultaneous reports cannot bill the same observation twice.
fn append(repo: &Repo, o: &Outcome, entries: Vec<Value>) -> Result<Value> {
    outcome::update(repo, &o.parent, |current| {
        let mut known: BTreeMap<_, _> = current
            .usage
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r["sample"]["id"].as_str().map(|id| (id.to_owned(), i)))
            .collect();
        let start = current.usage.len();
        for v in entries {
            let id = v["sample"]["id"]
                .as_str()
                .ok_or_else(|| Error::usage("missing usage reference"))?;
            if let Some(&i) = known.get(id) {
                let prior = &current.usage[i];
                if prior["sample"] != v["sample"] || prior["task"] != v["task"] {
                    return Err(Error::usage("conflicting model usage reference"));
                }
            } else {
                known.insert(id.to_string(), current.usage.len());
                current.usage.push(v);
            }
        }
        let mut report = summary(&current.usage);
        report["added"] = json!(current.usage.len() - start);
        Ok(report)
    })
}

pub(super) fn command(repo: &Repo, task: &str, refresh: bool) -> Result<Value> {
    let o = outcome::active(repo)?
        .ok_or_else(|| Error::usage("select the original intent with ktb workflow focus INTENT"))?;
    let mut sources = Sources::default();
    if refresh {
        let mut entries = Vec::new();
        for row in &o.usage {
            let mut e = parse(row)?;
            e.price = sources.lookup(&e.sample);
            entries.push(json!(e));
        }
        outcome::update(repo, &o.parent, |current| {
            if current.usage != o.usage {
                return Err(Error::usage("model usage changed. Refresh prices again"));
            }
            current.usage = entries;
            Ok(summary(&current.usage))
        })
    } else {
        let mut buf = Vec::new();
        std::io::stdin().take(16385).read_to_end(&mut buf)?;
        let sample: Sample = serde_json::from_slice(&buf)
            .map_err(|e| Error::usage(format!("expected model usage JSON: {e}")))?;
        if buf.len() > 16384
            || !sample.usable()
            || sample.id.trim().is_empty()
            || sample.id != sample.id.trim()
            || [&sample.id, &sample.provider, &sample.model]
                .iter()
                .any(|s| s.len() > 256 || s.chars().any(char::is_control))
        {
            return Err(Error::usage(
                "expected a unique usage ID, exact provider and model, and measured token categories",
            ));
        }
        let v = capture(&o, task, sample, &mut sources)?;
        append(repo, &o, vec![v])
    }
}

// Import per-request changes from this thread only. A cumulative token count
// identifies re-emitted telemetry. Never price a conversation total as a
// single long-context request, or add reasoning already included in output.
fn codex_rows(reader: impl std::io::BufRead, thread: &str, start: u64) -> Result<Vec<Sample>> {
    use xxhash_rust::xxh3::xxh3_64;
    let since = format!(
        "{}T{:02}:{:02}:{:02}",
        ktesio_model::date(start),
        start / 3600 % 24,
        start / 60 % 60,
        start % 60
    );
    let mut model = String::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut result = Vec::new();
    for line in reader.lines() {
        let line = line?;
        if !line.contains("\"turn_context\"") && !line.contains("\"token_count\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let p = &v["payload"];
        if v["type"] == "turn_context" {
            model = p["model"].as_str().unwrap_or_default().into();
            continue;
        }
        if v["type"] != "event_msg" || p["type"] != "token_count" {
            continue;
        }
        let info = &p["info"];
        let Some(total) = info["total_token_usage"]["total_tokens"].as_u64() else {
            continue;
        };
        let Some(at) = v["timestamp"].as_str() else {
            continue;
        };
        if !seen.insert(total)
            || !at.ends_with('Z')
            || at.get(..19).is_none_or(|t| t < since.as_str())
        {
            continue;
        }
        let u = &info["last_token_usage"];
        let read = u["cached_input_tokens"].as_u64().unwrap_or(0);
        let write = u["cache_write_input_tokens"].as_u64().unwrap_or(0);
        let input = u["input_tokens"]
            .as_u64()
            .and_then(|n| n.checked_sub(read)?.checked_sub(write));
        let reasoning = if info["last_usage_includes_reasoning"] == false {
            u["reasoning_output_tokens"].as_u64().unwrap_or(0)
        } else {
            0
        };
        let output = u["output_tokens"]
            .as_u64()
            .and_then(|n| n.checked_add(reasoning));
        result.push(Sample {
            id: format!("codex-{:016x}-{total}", xxh3_64(thread.as_bytes())),
            provider: "openai".into(),
            model: if input.is_some() && output.is_some() {
                model.clone()
            } else {
                String::new()
            },
            input: input.unwrap_or(0),
            cache_read: read,
            cache_write: write,
            cache_write_long: 0,
            output: output.unwrap_or(0),
            aggregate: false,
        });
    }
    Ok(result)
}

pub(super) fn codex(repo: &Repo, task: &str) -> Result<Value> {
    use ktesio_hosts::{Env, Host, codex_usage_file};
    let o = outcome::active(repo)?
        .ok_or_else(|| Error::usage("select the original intent with ktb workflow focus INTENT"))?;
    let thread = std::env::var("CODEX_THREAD_ID").unwrap_or_default();
    let file = Env::from_process()
        .host_home(Host::Codex)
        .and_then(|h| codex_usage_file(&h, &thread))
        .ok_or_else(|| {
            Error::usage("current Codex session unavailable. Supply measured usage on stdin")
        })?;
    let reader = std::io::BufReader::new(std::fs::File::open(file)?);
    let mut sources = Sources::default();
    let mut entries = Vec::new();
    let seen: std::collections::BTreeSet<_> = o
        .usage
        .iter()
        .filter_map(|v| v["sample"]["id"].as_str())
        .collect();
    for sample in codex_rows(reader, &thread, o.focused_at.max(o.started_at))? {
        if !seen.contains(sample.id.as_str()) {
            entries.push(capture(&o, task, sample, &mut sources)?);
        }
    }
    append(repo, &o, entries)
}

fn sample(runner: &Runner, u: &Usage) -> Sample {
    let (provider, model) = match runner {
        Runner::Claude => ("anthropic", u.model.as_str()),
        Runner::Codex { .. } => ("openai", u.model.as_str()),
        Runner::Gemini => ("google", u.model.as_str()),
        _ => u.model.split_once('/').unwrap_or(("", u.model.as_str())),
    };
    Sample {
        id: ktesio_model::new_id("usage"),
        provider: provider.into(),
        model: model.into(),
        input: u.input,
        output: u.output,
        cache_read: u.cache_read,
        cache_write: u.cache_write,
        cache_write_long: 0,
        aggregate: true,
    }
}

/// Post-call observation is independent of budget settlement and of the
/// verification still needed for a worker's edits.
pub(crate) fn worker(repo: &Repo, parent: Option<&str>, task: &str, runner: &Runner, ex: &ExecOut) {
    let Some(parent) = parent else { return };
    let result = (|| -> Result<()> {
        let o = outcome::active(repo)?
            .filter(|o| o.parent == parent)
            .ok_or_else(|| Error::usage("active outcome changed"))?;
        let mut sources = Sources::default();
        let mut entries = Vec::new();
        let rows = if ex.model_usage.is_empty() {
            std::slice::from_ref(&ex.usage)
        } else {
            &ex.model_usage
        };
        for u in rows {
            entries.push(capture(&o, task, sample(runner, u), &mut sources)?);
        }
        append(repo, &o, entries)?;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("ktb: reconcile model usage for {task}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn measured() -> Sample {
        Sample {
            id: "meter-1".into(),
            provider: "openai".into(),
            model: "example".into(),
            input: 10,
            output: 4,
            cache_read: 2,
            cache_write: 0,
            cache_write_long: 0,
            aggregate: false,
        }
    }
    #[test]
    fn exact_model_and_used_categories_only() {
        // int-bzv1vs#ac3
        let mut s = measured();
        let data = json!({"openai":{"models":{"example":{"cost":{"input":2,"output":10,"cache_read":0.5}}}}});
        let p = catalog(&data, &s).unwrap();
        assert_eq!(estimate(&s, &p), Some(61));
        s.cache_write = 2;
        assert_eq!(estimate(&s, &p), None);
        s.provider = "elsewhere".into();
        assert!(catalog(&data, &s).is_none());
        s.input = u64::MAX;
        assert!(!s.usable());
        assert_eq!(estimate(&s, &p), None);
        let mut sources = Sources::default();
        assert!(sources.lookup(&s).is_none());
        assert!(sources.pages.is_empty());
    }
    #[test]
    fn official_tiers_require_request_sizes_and_headers() {
        let mut s = measured();
        let text = "up to 272,000 input tokens\n### Standard pricing data\n| Model | Short context input | Short context output | Short context cached input | Short context 30m write | Short context 12h write | Long context input | Long context output | Long context cached input | Long context 30m write | Long context 12h write |\n| example | $1 | $2 | $0.5 | $2 | $4 | $2 | $3 | $1 | $3 | $5 |\n### Fast pricing data\n| example | $200 | $300 | $11 | $30 | $50 | $200 | $300 | $11 | $30 | $50 |";
        let p = official(text, &s).unwrap();
        assert_eq!(estimate(&s, &p), Some(19));
        s.cache_read = 271990;
        assert_eq!(estimate(&s, &p), Some(136013));
        s.cache_read += 1;
        assert_eq!(estimate(&s, &p), Some(272023));
        s.aggregate = true;
        assert_eq!(estimate(&s, &p), None);
        assert!(official(&text.replace("Short context input", "Output"), &s).is_none());
        let claude = "## Model pricing\n| Model | Base input tokens | 5m cache writes | 1h cache writes | Cache hits and refreshes | Output tokens |\n| Claude Demo 5.2 | $3 / MTok | $4 / MTok | $6 / MTok | $0.3 / MTok<sup>2</sup> | $15 / MTok |";
        let mut s = measured();
        s.provider = "anthropic".into();
        s.model = "claude-demo-5-2".into();
        s.cache_write = 2;
        s.cache_write_long = 1;
        assert_eq!(estimate(&s, &official(claude, &s).unwrap()), Some(105));
        s.model = "claude-demo".into();
        assert!(official(claude, &s).is_none());
    }
    #[test]
    fn codex_uses_deltas_and_keeps_model_changes_distinct() {
        let usage = |n, at, included| json!({"type":"event_msg","timestamp":at,"payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":n},"last_usage_includes_reasoning":included,"last_token_usage":{"input_tokens":10,"cached_input_tokens":7,"output_tokens":5,"reasoning_output_tokens":2}}}});
        let model = |m| json!({"type":"turn_context","payload":{"model":m}});
        let at = "1970-01-01T00:00:11.231Z";
        let text = [
            model("model-a"),
            usage(15, "1970-01-01T00:00:09Z", true),
            usage(30, at, true),
            usage(30, at, true),
            model("model-b"),
            usage(47, at, false),
        ]
        .map(|v| v.to_string())
        .join("\n");
        let batches = codex_rows(text.as_bytes(), "demo", 10).unwrap();
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].model, "model-a");
        assert_eq!(batches[0].counts(), [3, 5, 7, 0, 0]);
        assert_eq!(batches[1].model, "model-b");
        assert_eq!(batches[1].output, 7);
    }

    #[test]
    fn worker_uses_the_reported_model_and_keeps_unknowns() {
        let u = Usage {
            input: 3,
            output: 4,
            model: "example".into(),
            ..Default::default()
        };
        let v = sample(&Runner::Codex { home: None }, &u);
        assert!(v.aggregate);
        assert_eq!(v.provider, "openai");
        assert_eq!(v.model, "example");
        assert!(!sample(&Runner::Cmd("demo".into()), &u).usable());
        let named = Usage {
            model: "openrouter/lab/model".into(),
            ..u
        };
        let row = sample(&Runner::Opencode, &named);
        assert_eq!(row.provider, "openrouter");
        assert_eq!(row.model, "lab/model");
    }

    #[test]
    fn api_estimates_are_unknown_when_incomplete() {
        let mut s = measured();
        let page = "### Standard pricing data\n| Model | Input | Output | Cached input |\n| example | $2 | $10 | $0.5 |";
        let mut sources = Sources::default();
        sources.pages.insert(OPENAI, Some(page.into()));
        let price = sources.lookup(&s);
        let good = json!(Entry {
            task: "a".into(),
            sample: measured(),
            price
        });
        assert_eq!(
            summary(std::slice::from_ref(&good))["estimated_usd_micro"],
            61
        );
        s.id = "second".into();
        let missing = json!(Entry {
            task: "b".into(),
            sample: s,
            price: None
        });
        let report = summary(&[good, missing]);
        assert!(report["estimated_usd_micro"].is_null());
        assert_eq!(report["unpriced"], 1);
        assert_eq!(report["priced_subtotal_usd_micro"], 61);
        assert!(summary(&[])["estimated_usd_micro"].is_null());
    }
}
