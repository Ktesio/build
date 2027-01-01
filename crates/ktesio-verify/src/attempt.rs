//! A lost transport reply must not send a second worker through the commit path.
use ktesio_model::{
    Error, FileLock, Repo, Result, lock_file, lock_held, stays_in_repo, write_in_repo,
};
use serde_json::{Value, json};
use std::time::Duration;
use xxhash_rust::xxh3::xxh3_64;

fn base(task: &str) -> String {
    format!(".ktesio/cache/attempts/{:016x}", xxh3_64(task.as_bytes()))
}

fn read(repo: &Repo, task: &str) -> Result<Option<Value>> {
    let file = format!("{}.json", base(task));
    stays_in_repo(&repo.root, &file)?;
    let bytes = match std::fs::read(repo.root.join(file)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|e| Error::env(format!("invalid verification receipt: {e}")))?;
    if v["task"] != task || !v["id"].is_string() || !v["state"].is_string() {
        return Err(Error::env("invalid verification receipt"));
    }
    Ok(Some(v))
}

pub fn verification_status(repo: &Repo, task: &str) -> Result<Value> {
    let Some(mut v) = read(repo, task)? else {
        return Ok(json!({"task":task,"state":"missing","safe_to_retry":false}));
    };
    if v["state"] == "running" && !lock_held(&repo.root.join(format!("{}.lock", base(task)))) {
        v["state"] = json!("unknown");
        v["next"] = json!(
            "Inspect git log, status and checks before acknowledging the interrupted attempt."
        );
    }
    Ok(v)
}

fn archive(task: &str, id: &Value) -> Result<String> {
    let id = id
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .ok_or_else(|| Error::env("invalid attempt ID"))?;
    Ok(format!("{}-{id}.json", base(task)))
}

/// The current receipt remains authoritative. Never replay a past action.
pub fn verification_history(repo: &Repo, task: &str) -> Result<Value> {
    let mut current = verification_status(repo, task)?;
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(id) = current["id"].as_str() {
        if !seen.insert(id.to_owned()) {
            return Err(Error::env("cycle in verification history"));
        }
        let previous = current["previous"].clone();
        rows.push(current);
        if previous.is_null() {
            break;
        }
        if rows.len() == 20 {
            return Ok(json!({"receipts":rows,"more":true}));
        }
        let rel = archive(task, &previous)?;
        stays_in_repo(&repo.root, &rel)?;
        current = serde_json::from_slice(&std::fs::read(repo.root.join(rel))?)
            .map_err(|_| Error::env("invalid prior verification receipt"))?;
        if current["id"] != previous || current["task"] != task {
            return Err(Error::env("wrong prior verification receipt"));
        }
    }
    Ok(json!({"receipts":rows,"more":false}))
}

fn take(repo: &Repo, task: &str) -> Result<FileLock> {
    let path = format!("{}.lock", base(task));
    stays_in_repo(&repo.root, &path)?;
    lock_file(&repo.root.join(path), Duration::ZERO)?.ok_or_else(|| {
        Error::usage(format!(
            "verification already running for {task}; inspect ktb verify --status"
        ))
    })
}

pub fn acknowledge(repo: &Repo, task: &str, id: &str) -> Result<Value> {
    let _lock = take(repo, task)?;
    let mut v = read(repo, task)?.ok_or_else(|| Error::usage("no attempt to acknowledge"))?;
    if v["id"] != id || v["state"] != "running" {
        return Err(Error::usage("expected the interrupted attempt ID"));
    }
    v["state"] = json!("acknowledged");
    save(repo, task, &v)?;
    Ok(v)
}

fn save(repo: &Repo, task: &str, v: &Value) -> Result<()> {
    write_in_repo(
        &repo.root,
        &format!("{}.json", base(task)),
        v.to_string().as_bytes(),
    )?;
    Ok(())
}

pub(super) struct Receipt<'a> {
    repo: &'a Repo,
    task: String,
    parent: Option<String>,
    value: Value,
    _lock: FileLock,
}

pub(super) struct Launch<'a> {
    pub planned: Option<&'a ktesio_guard::Task>,
    pub dispatched: Option<crate::Dispatch<'a>>,
    pub controlled: bool,
}

impl<'a> Receipt<'a> {
    pub fn start(
        repo: &'a Repo,
        task: &str,
        commit: bool,
        head: Option<&str>,
        files: &[String],
        launch: Launch<'_>,
    ) -> Result<Self> {
        let lock = take(repo, task)?;
        let prior = read(repo, task)?;
        if let Some(v) = &prior
            && v["state"] == "running"
        {
            return Err(Error::usage(format!(
                "unknown verification outcome for {task}: inspect ktb verify --status, then --acknowledge {} after checking Git and any running checks",
                v["id"]
            )));
        }

        // A worker and its dispatched verification are one reviewed attempt.
        // Operator verification is separately gated in controlled_verify.
        let Launch {
            planned,
            dispatched,
            controlled,
        } = launch;
        if controlled != ktesio_model::managed(repo)? {
            return Err(Error::usage(
                "verification mode changed. Inspect the current execution policy",
            ));
        }
        let parent = if dispatched.is_some() || controlled {
            let current = ktesio_model::outcome::active(repo)?.map(|o| o.parent);
            if dispatched.is_some_and(|d| d.parent != current.as_deref()) {
                return Err(Error::usage(
                    "the parent outcome changed while the worker was running. Inspect the worktree and reconcile before verification",
                ));
            }
            current
        } else {
            ktesio_model::outcome::before(repo, task, "verify", crate::task_scope(planned)?)?
        };
        let mut value = json!({"files":files,"id":ktesio_model::new_id("try"),"task":task,"commit":commit,"head":head,"state":"running","safe_to_retry":false,"next":"poll ktb verify --status"});
        if let Some(id) = &parent {
            value["parent"] = json!(id);
        }
        if let Some(old) = prior {
            let path = archive(task, &old["id"])?;
            stays_in_repo(&repo.root, &path)?;
            match std::fs::read(repo.root.join(&path)) {
                Ok(data) if serde_json::from_slice::<Value>(&data).ok() == Some(old.clone()) => {}
                Ok(_) => return Err(Error::env("verification history collision")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    write_in_repo(&repo.root, &path, old.to_string().as_bytes())?
                }
                Err(e) => return Err(e.into()),
            }
            value["previous"] = old["id"].clone();
        }
        save(repo, task, &value)?;
        Ok(Self {
            repo,
            task: task.to_string(),
            parent,
            value,
            _lock: lock,
        })
    }
    pub fn finish(mut self, result: &Result<super::VerifyOut>) -> Result<()> {
        match result {
            Ok(out) => {
                self.value["state"] = json!("finished");
                self.value["pass"] = json!(out.pass);
                self.value["duration_ms"] = json!(out.ms);
                self.value["reused"] = json!(out.ran.iter().filter(|r| r.cached).count());
                if !out.pass {
                    self.value["failure_kind"] =
                        json!(match out.failed_command.map(|i| &out.ran[i]) {
                            Some(r) if r.timeout => "timeout",
                            Some(r) if r.infra => "infrastructure",
                            Some(_) => "check",
                            None if out.next == "pause" => "pause",
                            None => "verification",
                        });
                }
                if out.next == "stop" {
                    self.value["recovery"] = json!(
                        "Keep the checkout and receipt. Have the operator confirm the task and active intent before requesting a bounded repair and fresh verification approval. If there is no active plan, reconcile the scope first."
                    );
                    // Use a position and source, never persist a command or log.
                    if let Some(i) = out.failed_command {
                        let ran = &out.ran[i];
                        let source = if ran.why.starts_with("[[verify.rules]]") {
                            "verify rule"
                        } else if ran.why.starts_with("control ") {
                            "control"
                        } else {
                            ran.why.as_str()
                        };
                        self.value["failed_check"] = json!({"position":i+1,"source":source});
                    }
                }
                self.value["next"] = json!(out.next);
                self.value["sha"] = json!(out.sha);
                self.value["outcome"] = json!(out.outcome);
                self.value["safe_to_retry"] =
                    json!(out.sha.is_empty() && matches!(out.next.as_str(), "retry" | "escalate"));
            }
            Err(_) => {
                self.value["state"] = json!("error");
                self.value["next"] = json!("Inspect Git and the error before retrying.");
            }
        }
        save(self.repo, &self.task, &self.value)?;
        let Some(parent) = self.parent else {
            return Ok(());
        };
        use ktesio_model::outcome::{Event, Kind, observe};
        let id = self.value["id"].as_str().unwrap();
        // Keep free-form tasks and diagnostics out of shared metadata.
        let task = if self.task.starts_with("tsk-") && ktesio_model::well_formed(&self.task) {
            &self.task
        } else {
            id
        };
        let kind = match result {
            Ok(out) if out.next == "pause" => return Ok(()),
            Ok(out) if out.pass && !out.sha.is_empty() => Kind::Verified,
            Ok(out) if out.pass => Kind::Check,
            _ => Kind::Attempt,
        };
        let mut event = Event::new(task, kind, id);
        if let Ok(out) = result {
            event.ms = out.ms;
            event.sha.clone_from(&out.sha);
        }
        observe(self.repo, &parent, event)
    }
}

#[cfg(test)]
#[test]
fn a_late_tracker_choice_does_not_count_as_an_operator_grant() {
    use std::fs;
    let path =
        std::env::temp_dir().join(format!("ktb-verify-mode-{}", ktesio_model::new_id("try")));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    fs::create_dir_all(path.join(".ktesio/cache/attempts")).unwrap();
    let repo = Repo::new(&path);
    let task = "tsk-abcdef";
    let controlled = ktesio_model::controlled_verify(&repo, task).unwrap();
    assert!(!controlled);
    fs::write(
        path.join(ktesio_model::TRACKER_CHOICE),
        r#"{"provider":"none"}"#,
    )
    .unwrap();
    let result = Receipt::start(
        &repo,
        task,
        false,
        None,
        &[],
        Launch {
            controlled,
            planned: None,
            dispatched: None,
        },
    );
    assert!(result.err().unwrap().to_string().contains("mode changed"));
    assert!(read(&repo, task).unwrap().is_none());
}
