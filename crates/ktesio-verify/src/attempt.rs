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
    value: Value,
    _lock: FileLock,
}

impl<'a> Receipt<'a> {
    pub fn start(
        repo: &'a Repo,
        task: &str,
        commit: bool,
        head: Option<&str>,
        files: &[String],
    ) -> Result<Self> {
        let lock = take(repo, task)?;
        if let Some(v) = read(repo, task)?
            && v["state"] == "running"
        {
            return Err(Error::usage(format!(
                "unknown verification outcome for {task}: inspect ktb verify --status, then --acknowledge {} after checking Git and any running checks",
                v["id"]
            )));
        }

        let value = json!({"files":files,"id":ktesio_model::new_id("try"),"task":task,"commit":commit,"head":head,"state":"running","safe_to_retry":false,"next":"poll ktb verify --status"});
        save(repo, task, &value)?;
        Ok(Self {
            repo,
            task: task.to_string(),
            value,
            _lock: lock,
        })
    }
    pub fn finish(mut self, result: &Result<super::VerifyOut>) -> Result<()> {
        match result {
            Ok(out) => {
                self.value["state"] = json!("finished");
                self.value["pass"] = json!(out.pass);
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
        save(self.repo, &self.task, &self.value)
    }
}
