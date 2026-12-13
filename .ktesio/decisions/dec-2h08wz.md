+++
id = "dec-2h08wz"
kind = "decision"
title = "verify keeps a check's first 1 MiB and last 4 MiB of output"
created = "2026-12-13"
links = ["implements:int-xnc5a1"]
paths = ["crates/ktesio-verify/src/run.rs"]
tags = ["verify"]
+++

`run_cmd` reads a check's stdout and stderr into a `Capped` buffer: the first 1 MiB as it arrives, then a ring of the last 4 MiB, counting the bytes that fall between. At the end the two parts are cut at line ends and joined around one line, `[ktb: N bytes of output left out]`, inside the ring's own allocation, and turned into text without a copy when it is valid UTF-8. A check that prints 500 MB peaked at about 1 GB before and under 8 MB after. The failure lines, the failing-test names and the saved log in `.ktesio/cache/logs` all read the capped text, so a failure line only in the dropped middle is lost; runners print their summary last, which the tail keeps. Once `run_cmd` takes the output, the reader thread holds only its 64 KiB chunk and drains and drops what a leftover background process still prints, until that process closes the pipe.

Islam's decision (2026-12-12): leave a passed check's background processes alone (dec-87gedg). So the reader keeps draining instead of closing the pipe, which would end a leftover that prints with SIGPIPE. Not chosen: streaming the whole output to the log file (disk can fill as memory did), and killing a passed check's group.
