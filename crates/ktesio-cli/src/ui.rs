//! `ktb ui`: zero-dependency interactive terminal dashboard and `--html`
//! self-contained single-file dashboard (int-jqm6yp#ac1).
//!
//! Shows:
//! 1. `[[status]]` Kanban columns with active intents and AC progress
//! 2. Decision lineage (`supersedes` / `superseded_by` + shared provenance)
//! 3. Open assumptions (confidence, leash, and `asm_uses` count)
//! 4. Drift findings (`ktb check`)
//! 5. Cost trends (`ktb report`)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;

use ktesio_model::{Config, Error, Kind, Record, Repo, Result, Statuses, acs_of, printable};
use ktesio_store::Store;
use ktesio_verify::{CheckArgs, CheckOut};
use serde::Serialize;

use crate::args::Args;
use crate::report::{self, ReportOut};

#[derive(Clone, Debug, Serialize)]
pub struct KanbanCard {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub acs: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tracker: String,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct KanbanColumn {
    pub name: String,
    pub label: String,
    pub done: bool,
    pub cards: Vec<KanbanCard>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DecisionNode {
    pub id: String,
    pub title: String,
    pub created: String,
    pub superseded: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub supersedes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub superseded_by: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provenance: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssumptionNode {
    pub id: String,
    pub title: String,
    pub confidence: f64,
    pub leash: i64,
    pub used: i64,
}

#[derive(Debug, Serialize)]
pub struct UiSnapshot {
    pub repo: String,
    pub version: &'static str,
    pub columns: Vec<KanbanColumn>,
    pub decisions: Vec<DecisionNode>,
    pub assumptions: Vec<AssumptionNode>,
    pub drift: CheckOut,
    pub report: ReportOut,
}

fn intent_column(r: &Record, statuses: &Statuses, done_ids: &HashSet<String>) -> String {
    for tag in &r.meta.tags {
        if let Some(rest) = tag.strip_prefix("status-")
            && let Some(s) = statuses.resolve(rest)
        {
            return s.name.clone();
        }
    }
    if done_ids.contains(&r.meta.id) {
        return statuses
            .list
            .iter()
            .find(|s| s.done)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "done".into());
    }
    statuses
        .list
        .first()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "open".into())
}

pub fn build_snapshot(
    repo: &Repo,
    cfg: &Config,
    store: &mut Store,
    scope: &str,
) -> Result<UiSnapshot> {
    let (records, _) = repo.load(&Kind::ALL)?;
    let shared = ktesio_model::load_shared(&repo.root, cfg);
    let statuses = Statuses::of(cfg);
    let (done_ids, _) = ktesio_model::done_and_built(&repo.root, &records);

    let superseded: HashSet<&str> = records
        .iter()
        .flat_map(|r| r.meta.supersedes.iter().map(String::as_str))
        .collect();
    let mut superseded_by: HashMap<&str, Vec<String>> = HashMap::new();
    for r in &records {
        for old in &r.meta.supersedes {
            superseded_by
                .entry(old.as_str())
                .or_default()
                .push(r.meta.id.clone());
        }
    }

    // 1. Kanban columns from `[[status]]` (or built-in 4 statuses).
    let mut col_cards: BTreeMap<String, Vec<KanbanCard>> = BTreeMap::new();
    for s in &statuses.list {
        col_cards.entry(s.name.clone()).or_default();
    }
    let acs_by_id: HashMap<String, String> = ktesio_model::status(
        repo,
        cfg,
        None,
        ktesio_model::StatusArgs {
            left: true,
            ..Default::default()
        },
    )
    .ok()
    .and_then(|s| s.left)
    .map(|l| {
        l.intents
            .into_iter()
            .filter(|i| !i.acs.is_empty())
            .map(|i| (i.id, i.acs))
            .collect()
    })
    .unwrap_or_default();
    for r in records
        .iter()
        .filter(|r| r.meta.kind == Kind::Intent && !superseded.contains(r.meta.id.as_str()))
    {
        let col = intent_column(r, &statuses, &done_ids);
        let is_done =
            statuses.resolve(&col).is_some_and(|s| s.done) || done_ids.contains(&r.meta.id);
        let acs_list = acs_of(&r.body);
        let acs = if let Some(a) = acs_by_id.get(&r.meta.id) {
            a.clone()
        } else if acs_list.is_empty() {
            String::new()
        } else if is_done {
            format!("{}/{}", acs_list.len(), acs_list.len())
        } else {
            format!("0/{}", acs_list.len())
        };
        col_cards.entry(col).or_default().push(KanbanCard {
            id: r.meta.id.clone(),
            title: r.meta.title.clone(),
            acs,
            tracker: r.meta.tracker.clone(),
            done: is_done,
        });
    }
    let columns: Vec<KanbanColumn> = statuses
        .list
        .iter()
        .map(|s| KanbanColumn {
            name: s.name.clone(),
            label: if s.label.is_empty() {
                s.name.clone()
            } else {
                s.label.clone()
            },
            done: s.done,
            cards: col_cards.remove(&s.name).unwrap_or_default(),
        })
        .collect();

    // 2. Decision lineage (local active + superseded, plus read-only shared decisions).
    let mut decisions: Vec<DecisionNode> = records
        .iter()
        .filter(|r| r.meta.kind == Kind::Decision)
        .map(|r| {
            let mut by = superseded_by
                .get(r.meta.id.as_str())
                .cloned()
                .unwrap_or_default();
            by.sort();
            DecisionNode {
                id: r.meta.id.clone(),
                title: r.meta.title.clone(),
                created: r.meta.created.clone(),
                superseded: superseded.contains(r.meta.id.as_str()),
                supersedes: r.meta.supersedes.clone(),
                superseded_by: by,
                provenance: String::new(),
            }
        })
        .collect();
    for sr in &shared.records {
        if sr.record.meta.kind == Kind::Decision {
            decisions.push(DecisionNode {
                id: sr.record.meta.id.clone(),
                title: sr.record.meta.title.clone(),
                created: sr.record.meta.created.clone(),
                superseded: false,
                supersedes: sr.record.meta.supersedes.clone(),
                superseded_by: Vec::new(),
                provenance: sr.provenance.clone(),
            });
        }
    }
    decisions.sort_by(|a, b| {
        a.superseded
            .cmp(&b.superseded)
            .then_with(|| b.created.cmp(&a.created))
            .then_with(|| a.id.cmp(&b.id))
    });

    // 3. Open assumptions with leash usage from `asm_uses`.
    let mut asm_counts: HashMap<String, i64> = HashMap::new();
    if let Ok(mut q) = store
        .conn
        .prepare("SELECT asm, count(*) FROM asm_uses GROUP BY asm")
        && let Ok(rows) = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
    {
        for (a, n) in rows.flatten() {
            asm_counts.insert(a, n);
        }
    }
    let mut assumptions: Vec<AssumptionNode> = records
        .iter()
        .filter(|r| r.meta.kind == Kind::Assumption && !superseded.contains(r.meta.id.as_str()))
        .map(|r| AssumptionNode {
            id: r.meta.id.clone(),
            title: r.meta.title.clone(),
            confidence: r.meta.confidence.unwrap_or(0.0),
            leash: r.meta.leash.unwrap_or(0) as i64,
            used: asm_counts.get(&r.meta.id).copied().unwrap_or(0),
        })
        .collect();
    assumptions.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.id.cmp(&b.id)));

    // 4. Drift findings & 5. Cost trends.
    let drift = ktesio_verify::check(
        repo,
        cfg,
        store,
        CheckArgs {
            scope: scope.to_string(),
        },
    )?;
    let report = report::report(&repo.root, store)?;

    let repo_name = repo
        .root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repo")
        .to_string();

    Ok(UiSnapshot {
        repo: repo_name,
        version: ktesio_model::VERSION,
        columns,
        decisions,
        assumptions,
        drift,
        report,
    })
}

/// Render a self-contained single-file HTML dashboard with zero external URLs
/// or CDN assets (inline CSS, inline SVG cost chart, vanilla JS tab UI).
pub fn render_html(snap: &UiSnapshot) -> String {
    // Escape `</` so no user title or finding can break out of `<script>`.
    let raw_json = serde_json::to_string(snap).expect("json");
    let safe_json = raw_json.replace("</", "<\\/");
    let title = html_escape(&snap.repo);
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Ktesio Build — {title}</title>
<style>
:root {{
  --bg: #0f1117; --surface: #181c26; --card: #202634; --border: #2c3447;
  --text: #e6ebf5; --muted: #8f9bb3; --accent: #6aa6ff; --ok: #4cd98b;
  --warn: #f5b942; --err: #ff6b6b;
}}
* {{ box-sizing: border-box; }}
body {{ margin: 0; font-family: ui-sans-serif, system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); line-height: 1.45; }}
header {{ display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 16px 24px; border-bottom: 1px solid var(--border); background: var(--surface); }}
header h1 {{ margin: 0; font-size: 18px; font-weight: 600; }}
header .meta {{ color: var(--muted); font-size: 13px; }}
nav {{ display: flex; gap: 8px; padding: 12px 24px; border-bottom: 1px solid var(--border); background: var(--surface); flex-wrap: wrap; }}
nav button {{ background: transparent; color: var(--muted); border: 1px solid var(--border); border-radius: 6px; padding: 6px 12px; cursor: pointer; font-size: 13px; }}
nav button.active {{ background: var(--accent); color: #09101c; border-color: var(--accent); font-weight: 600; }}
main {{ padding: 20px 24px; max-width: 1400px; margin: 0 auto; }}
.panel {{ display: none; }}
.panel.active {{ display: block; }}
.kanban {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 16px; align-items: start; }}
.col {{ background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 12px; }}
.col h2 {{ margin: 0 0 10px; font-size: 14px; display: flex; justify-content: space-between; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }}
.card {{ background: var(--card); border: 1px solid var(--border); border-radius: 6px; padding: 10px; margin-bottom: 8px; }}
.card .id {{ font-family: ui-monospace, monospace; font-size: 12px; color: var(--accent); }}
.card .title {{ font-size: 14px; margin: 4px 0; }}
.card .tags {{ font-size: 12px; color: var(--muted); display: flex; gap: 8px; flex-wrap: wrap; }}
table {{ width: 100%; border-collapse: collapse; background: var(--surface); border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }}
th, td {{ text-align: left; padding: 10px 12px; border-bottom: 1px solid var(--border); font-size: 13px; }}
th {{ color: var(--muted); font-weight: 600; background: var(--card); }}
code {{ font-family: ui-monospace, monospace; font-size: 12px; color: var(--accent); }}
.badge {{ display: inline-block; padding: 2px 7px; border-radius: 999px; font-size: 11px; font-weight: 600; }}
.badge.ok {{ background: rgba(76,217,139,0.15); color: var(--ok); }}
.badge.warn {{ background: rgba(245,185,66,0.15); color: var(--warn); }}
.badge.error {{ background: rgba(255,107,107,0.15); color: var(--err); }}
.badge.muted {{ background: rgba(143,155,179,0.15); color: var(--muted); }}
.chart {{ background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 16px; margin-bottom: 16px; }}
.empty {{ color: var(--muted); padding: 16px 0; font-size: 14px; }}
</style>
</head>
<body>
<header>
  <h1>Ktesio Build · {title}</h1>
  <div class="meta" id="summary"></div>
</header>
<nav id="tabs">
  <button data-tab="kanban" class="active">Kanban</button>
  <button data-tab="decisions">Decision Lineage</button>
  <button data-tab="assumptions">Open Assumptions</button>
  <button data-tab="drift">Drift Findings</button>
  <button data-tab="cost">Cost Trends</button>
</nav>
<main>
  <section id="panel-kanban" class="panel active"></section>
  <section id="panel-decisions" class="panel"></section>
  <section id="panel-assumptions" class="panel"></section>
  <section id="panel-drift" class="panel"></section>
  <section id="panel-cost" class="panel"></section>
</main>
<script id="ktb-data" type="application/json">{safe_json}</script>
<script>
(function() {{
  const data = JSON.parse(document.getElementById('ktb-data').textContent);
  const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({{'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}}[c]));

  const totalCards = data.columns.reduce((a, c) => a + c.cards.length, 0);
  const errs = data.drift.findings.filter(f => f.severity === 'error').length;
  const warns = data.drift.findings.length - errs;
  document.getElementById('summary').textContent =
    'ktb ' + data.version + ' · ' + totalCards + ' intents · ' + data.decisions.length +
    ' decisions · ' + data.assumptions.length + ' open assumptions · ' + errs + ' errors, ' + warns + ' warnings';

  // 1. Kanban
  document.getElementById('panel-kanban').innerHTML = '<div class="kanban">' + data.columns.map(col =>
    '<div class="col"><h2><span>' + esc(col.label) + '</span><span>' + col.cards.length + '</span></h2>' +
    (col.cards.length ? col.cards.map(c =>
      '<div class="card"><div class="id">' + esc(c.id) + (c.tracker ? ' · ' + esc(c.tracker) : '') + '</div>' +
      '<div class="title">' + esc(c.title) + '</div>' +
      '<div class="tags">' + (c.acs ? '<span>ACs ' + esc(c.acs) + '</span>' : '') +
      (c.done ? '<span class="badge ok">done</span>' : '') + '</div></div>'
    ).join('') : '<div class="empty">Empty</div>') + '</div>'
  ).join('') + '</div>';

  // 2. Decision Lineage
  document.getElementById('panel-decisions').innerHTML = data.decisions.length
    ? '<table><thead><tr><th>ID</th><th>Title</th><th>State</th><th>Supersedes</th><th>Superseded By</th><th>Source</th></tr></thead><tbody>' +
      data.decisions.map(d =>
        '<tr><td><code>' + esc(d.id) + '</code></td><td>' + esc(d.title) + '</td><td>' +
        (d.superseded ? '<span class="badge muted">superseded</span>' : '<span class="badge ok">active</span>') + '</td><td>' +
        (d.supersedes || []).map(x => '<code>' + esc(x) + '</code>').join(' ') + '</td><td>' +
        (d.superseded_by || []).map(x => '<code>' + esc(x) + '</code>').join(' ') + '</td><td>' +
        (d.provenance ? '<span class="badge warn">' + esc(d.provenance) + '</span>' : 'local') + '</td></tr>'
      ).join('') + '</tbody></table>'
    : '<div class="empty">No decisions recorded yet.</div>';

  // 3. Open Assumptions
  document.getElementById('panel-assumptions').innerHTML = data.assumptions.length
    ? '<table><thead><tr><th>ID</th><th>Title</th><th>Confidence</th><th>Uses / Leash</th></tr></thead><tbody>' +
      data.assumptions.map(a =>
        '<tr><td><code>' + esc(a.id) + '</code></td><td>' + esc(a.title) + '</td><td>' +
        Math.round(a.confidence * 100) + '%</td><td>' + a.used + ' / ' + a.leash + '</td></tr>'
      ).join('') + '</tbody></table>'
    : '<div class="empty">No open assumptions.</div>';

  // 4. Drift Findings
  document.getElementById('panel-drift').innerHTML = data.drift.findings.length
    ? '<table><thead><tr><th>Severity</th><th>Kind</th><th>ID</th><th>Message</th></tr></thead><tbody>' +
      data.drift.findings.map(f =>
        '<tr><td><span class="badge ' + (f.severity === 'error' ? 'error' : 'warn') + '">' + esc(f.severity) +
        '</span></td><td><code>' + esc(f.kind) + '</code></td><td><code>' + esc(f.id) + '</code></td><td>' + esc(f.msg) + '</td></tr>'
      ).join('') + '</tbody></table>'
    : '<div class="empty">No drift findings.</div>';

  // 5. Cost Trends (inline SVG bar chart + table)
  const rels = data.report.releases || [];
  let svg = '';
  if (rels.length) {{
    const maxVal = Math.max(1, ...rels.map(r => r.usd_per_change > 0 ? r.usd_per_change : r.tokens_per_change));
    const useUsd = rels.some(r => r.usd_per_change > 0);
    const w = 640, h = 160, pad = 28;
    const bw = Math.max(20, Math.min(72, (w - pad * 2) / rels.length - 12));
    const bars = rels.map((r, i) => {{
      const v = useUsd ? r.usd_per_change : r.tokens_per_change;
      const bh = Math.max(4, Math.round((v / maxVal) * (h - pad * 2)));
      const x = pad + i * (bw + 12);
      const y = h - pad - bh;
      const lbl = useUsd ? ('$' + v.toFixed(2)) : (v + ' tok');
      return '<rect x="' + x + '" y="' + y + '" width="' + bw + '" height="' + bh + '" rx="4" fill="#6aa6ff"/>' +
        '<text x="' + (x + bw / 2) + '" y="' + (y - 6) + '" text-anchor="middle" fill="#e6ebf5" font-size="11">' + esc(lbl) + '</text>' +
        '<text x="' + (x + bw / 2) + '" y="' + (h - 8) + '" text-anchor="middle" fill="#8f9bb3" font-size="11">' + esc(r.release) + '</text>';
    }}).join('');
    svg = '<div class="chart"><svg viewBox="0 0 ' + w + ' ' + h + '" width="100%" height="180" role="img" aria-label="Cost per change trend">' + bars + '</svg>' +
      (data.report.trend ? '<div class="meta">Trend: ' + esc(data.report.trend) + '</div>' : '') + '</div>';
  }}
  document.getElementById('panel-cost').innerHTML = svg + (rels.length
    ? '<table><thead><tr><th>Release</th><th>Changes</th><th>Attempts</th><th>USD / Change</th><th>Tokens / Change</th></tr></thead><tbody>' +
      rels.map(r =>
        '<tr><td><code>' + esc(r.release) + '</code></td><td>' + r.changes + '</td><td>' + r.attempts +
        '</td><td>$' + r.usd_per_change.toFixed(3) + '</td><td>' + r.tokens_per_change + '</td></tr>'
      ).join('') + '</tbody></table>'
    : '<div class="empty">No merged task cost data yet.</div>');

  document.getElementById('tabs').addEventListener('click', ev => {{
    const btn = ev.target.closest('button[data-tab]');
    if (!btn) return;
    document.querySelectorAll('#tabs button').forEach(b => b.classList.remove('active'));
    document.querySelectorAll('.panel').forEach(p => p.classList.remove('active'));
    btn.classList.add('active');
    document.getElementById('panel-' + btn.dataset.tab).classList.add('active');
  }});
}})();
</script>
</body>
</html>
"##
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const TABS: [&str; 5] = [
    "1:Kanban",
    "2:Decisions",
    "3:Assumptions",
    "4:Drift",
    "5:Cost",
];

pub fn render_tab(snap: &UiSnapshot, tab: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Ktesio Build {} · {}\n",
        snap.version,
        printable(&snap.repo)
    ));
    let bar: Vec<String> = TABS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            if i == tab {
                format!("[{label}]")
            } else {
                format!(" {label} ")
            }
        })
        .collect();
    s.push_str(&format!("{}  (1-5 switch, q quit)\n\n", bar.join(" ")));
    match tab {
        0 => {
            for col in &snap.columns {
                s.push_str(&format!(
                    "== {} ({}) ==\n",
                    printable(&col.label),
                    col.cards.len()
                ));
                if col.cards.is_empty() {
                    s.push_str("  (empty)\n");
                } else {
                    for c in &col.cards {
                        let acs = if c.acs.is_empty() {
                            String::new()
                        } else {
                            format!(" [AC {}]", c.acs)
                        };
                        let trk = if c.tracker.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", printable(&c.tracker))
                        };
                        s.push_str(&format!(
                            "  {}  {}{}{}\n",
                            c.id,
                            printable(&c.title),
                            acs,
                            trk
                        ));
                    }
                }
            }
        }
        1 => {
            if snap.decisions.is_empty() {
                s.push_str("No decisions recorded yet.\n");
            } else {
                for d in &snap.decisions {
                    let st = if d.superseded {
                        "superseded"
                    } else {
                        "active    "
                    };
                    let prov = if d.provenance.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", printable(&d.provenance))
                    };
                    let chain = if d.supersedes.is_empty() {
                        String::new()
                    } else {
                        format!(" <- {}", d.supersedes.join(","))
                    };
                    s.push_str(&format!(
                        "  {}  {st}  {}{}{}\n",
                        d.id,
                        printable(&d.title),
                        prov,
                        chain
                    ));
                }
            }
        }
        2 => {
            if snap.assumptions.is_empty() {
                s.push_str("No open assumptions.\n");
            } else {
                for a in &snap.assumptions {
                    s.push_str(&format!(
                        "  {}  {:.0}%  uses {}/{}  {}\n",
                        a.id,
                        a.confidence * 100.0,
                        a.used,
                        a.leash,
                        printable(&a.title)
                    ));
                }
            }
        }
        3 => {
            if snap.drift.findings.is_empty() {
                s.push_str("No drift findings.\n");
            } else {
                for f in &snap.drift.findings {
                    s.push_str(&format!(
                        "  {:<5} {:<16} {}  {}\n",
                        f.severity,
                        f.kind,
                        f.id,
                        printable(&f.msg)
                    ));
                }
            }
        }
        _ => {
            s.push_str(&report::human(&snap.report));
        }
    }
    s
}

#[cfg(unix)]
struct RawTerm {
    saved: Option<String>,
}

#[cfg(unix)]
impl RawTerm {
    fn enter() -> Self {
        let saved = std::process::Command::new("stty")
            .arg("-g")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if saved.is_some() {
            let _ = std::process::Command::new("stty")
                .args(["-icanon", "-echo", "min", "1", "time", "0"])
                .status();
        }
        RawTerm { saved }
    }
}

#[cfg(unix)]
impl Drop for RawTerm {
    fn drop(&mut self) {
        if let Some(s) = &self.saved {
            let _ = std::process::Command::new("stty").arg(s).status();
        }
    }
}

fn run_tui(snap: &UiSnapshot) -> Result<()> {
    let mut stdout = io::stdout();
    let mut tab = 0usize;
    #[cfg(unix)]
    let _raw = RawTerm::enter();
    let mut stdin = io::stdin();
    let mut buf = [0u8; 4];
    loop {
        write!(stdout, "\x1b[2J\x1b[H{}", render_tab(snap, tab))?;
        stdout.flush()?;
        let n = stdin.read(&mut buf)?;
        if n == 0 {
            break;
        }
        match buf[0] {
            b'q' | b'Q' | 3 | 4 => break,
            b'1'..=b'5' => tab = (buf[0] - b'1') as usize,
            b'\t' | b'l' | b'n' => tab = (tab + 1) % TABS.len(),
            b'h' | b'p' => tab = (tab + TABS.len() - 1) % TABS.len(),
            0x1b if n >= 3 && buf[1] == b'[' => match buf[2] {
                b'C' => tab = (tab + 1) % TABS.len(),
                b'D' => tab = (tab + TABS.len() - 1) % TABS.len(),
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}

pub fn run(cwd: &Path, a: &mut Args, explicit_json: bool) -> Result<u8> {
    let html = a.flag("html");
    let all = a.flag("all");
    let scope = a
        .value("scope")?
        .unwrap_or_else(|| if all { "all".into() } else { "touched".into() });
    let out_file = a.value("file")?;
    a.done()?;

    if html && explicit_json {
        return Err(Error::usage("--html cannot be combined with --json"));
    }
    if out_file.is_some() && !html {
        return Err(Error::usage("--file requires --html"));
    }

    let (repo, cfg, mut store) = crate::open_to_read(cwd)?;
    let snap = build_snapshot(&repo, &cfg, &mut store, &scope)?;

    if html {
        let doc = render_html(&snap);
        if let Some(p) = out_file {
            let path = Path::new(&p);
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            ktesio_model::write_atomic(path, doc.as_bytes())?;
        } else {
            print!("{doc}");
        }
        return Ok(0);
    }

    if explicit_json || !io::stdout().is_terminal() {
        println!("{}", serde_json::to_string(&snap).expect("json"));
        return Ok(0);
    }

    run_tui(&snap)?;
    Ok(0)
}
