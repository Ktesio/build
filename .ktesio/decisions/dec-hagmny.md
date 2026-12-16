+++
id = "dec-hagmny"
kind = "decision"
title = "ktb update goes back from a yanked version, and cleans up after a killed update"
created = "2026-12-16"
links = ["implements:int-6215cs", "depends_on:dec-cdpdyh", "depends_on:dec-b06zsd", "depends_on:dec-63s3da"]
paths = ["crates/ktesio-cli/src/update.rs"]
tags = ["release", "update"]
+++

When the crates.io index says the running version was yanked, `ktb update` installs the newest version that was not, also when it is older. Before, such a ktb answered that it was the latest, so a yank only protected people who had not updated yet. Islam's decision (2026-12-16): automatic for a release binary and a cargo install, printed steps for Homebrew and mise (and for a build from source), and no copy of the previous binary kept.

- Homebrew: `brew upgrade` leaves an install newer than the formula alone, so the way back is uninstall and install, once the tap names the older version. mise: move the pin. From source: check out the older tag, since `git pull` may build the withdrawn version again. All exit 3.
- The older ktb's `init` refuses skills and agents whose stamp names the withdrawn version, and its advice is `ktb update`, which has nothing newer. So `ktb update` names the way out (delete `.ktesio/installed`, run `ktb init`), and `ktb update --init` takes it when the index says the stamped version was yanked: it sets the stamp aside, and puts it back if that `init` fails. Files of a newer version that was not yanked stay.
- The reply has `withdrawn`, and after going back a `note` that the older ktb may refuse the index and that `ktb sync --full` rebuilds it (dec-63s3da), with the step for the skills. It is always said, as ktb cannot know the older one's index schema or the other repos on the machine.
- The daily line, the dry run and mise's error say a version was withdrawn whenever it was, also when the way on is a newer one, for a mise pin too: dec-b06zsd keeps it quiet about newer versions, and this one is about the pinned version being bad. The update cache gets a line `yanked <version>` for it.

The new binary, and the one brew or cargo left, get 10 s to say their version. An update also removes a `.ktb-update-<pid>` folder beside the binary once it is an hour old: by age and not by pid, since a pid is reused, and a live update changes its folder at least every 20 minutes. On Windows the replaced binary is moved to `.ktb-old-<pid>-<seconds>.exe`: with one fixed name, a session that still ran the last one blocked the next update. Those that nothing runs any more go at the next update.

The rest of dec-cdpdyh stands.
