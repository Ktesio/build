//! Test the pressure scorer without fetching history or models in CI.
#![cfg(unix)]
use std::process::Command;

fn check(test: &str) {
    let result = Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts"))
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .args(["-c", &format!("{BASE}\n{test}")])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
const BASE: &str = r#"
import runpy
b=runpy.run_path("bench-pressure.py")
cases=b["cases"]()
t=cases[0]
need=b["required"](t)
text="\n".join(need.values())
files=list(t["signatures"])
def result(body=text,tokens=12000):
    return b["score"](t,dict(pack=body,files=files,tokens=tokens))
"#;

/// int-wrzz1y#ac1 int-wrzz1y#ac2 Each case spans files. IDs alone are insufficient.
#[test]
fn removing_an_instruction_or_a_signature_fails() {
    check(
        r#"
assert len(cases)>=6 and all(len(c["signatures"])>=2 for c in cases)
assert not result()["missing"]
for key,value in need.items():
    assert key in result(text.replace(value,""))["missing"],key
for key in ("decision","control"):
    partial=text.replace(t[key],"")
    assert need[key + "_id"] in partial
    assert key in result(partial)["missing"]
assert result(text+"\n"+b["OLD"])["stale"]
"#,
    );
}

/// int-wrzz1y#ac3 Distinguish unchanged inputs, missing evidence and a pinned loss.
#[test]
fn savings_require_pairing_and_evidence() {
    check(
        r#"
def compare(after,pin=True):
    return b["compare"]([dict(id=t["id"],tier=k,current=result(),candidate=after) for k in ("fast","balanced","deep")],pin)
try:
    b["compare"]([dict(id=t["id"],tier="balanced",current=result(),candidate=result())]*3, True)
except ValueError:
    pass
else:
    raise AssertionError("duplicated or missing arms")
same=compare(result())
assert same["tiers"]["balanced"]["shrunk"]==0 and not same["eligible"]
small=result(tokens=8500)
assert compare(small)["eligible"]
assert not compare(small,False)["eligible"]
assert not compare(result(text.replace(t["control"],""),6000))["eligible"]
assert not compare(result(text+b["OLD"],6000))["eligible"]
assert not compare(result(tokens=11000))["eligible"]
"#,
    );
}
