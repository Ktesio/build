//! `ktb doctor`'s capability table agrees with how `plan` routes tasks.

use ktesio_hosts::{Host, State, caps};

/// A host that `plan` runs inline (no subagent, no `exec` line) does not
/// claim per-task subagents.
#[test]
fn hosts_run_inline_do_not_claim_subagents() {
    for h in Host::ALL {
        let (run, _) = ktesio_guard::run_for(Some(h.key()), "fast", true);
        let sub = caps(h)
            .into_iter()
            .find(|c| c.name == "subagents")
            .expect("every host has a subagents row");
        if run == "inline" {
            assert_ne!(sub.state, State::Yes, "{}: {}", h.key(), sub.how);
            assert!(
                !sub.fallback.is_empty(),
                "{}: say what happens instead",
                h.key()
            );
        }
    }
}
