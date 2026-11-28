---
title: "Ktesio Build"
description: "Memory, context, model routing and verification for AI coding agents. One Rust binary."
template: "index.html"
extra:
  # Benchmark numbers shown on the home page. Source: content/docs/benchmarks/.
  # Keep the flow order the same in both lists; the charts sort by cost themselves.
  bench_real:
    - { flow: "Ktesio Build", us: true, passed: "2/2", cost: 5.53 }
    - { flow: "plain Claude Code", us: false, passed: "2/2", cost: 5.93 }
    - { flow: "SpecKit", us: false, passed: "2/2", cost: 13.81 }
    - { flow: "BMAD", us: false, passed: "2/2", cost: 17.94 }
  bench_small:
    - { flow: "Ktesio Build", us: true, passed: "3/3", cost: 2.42, secs: 408 }
    - { flow: "plain Claude Code", us: false, passed: "3/3", cost: 1.02, secs: 167 }
    - { flow: "SpecKit", us: false, passed: "3/3", cost: 4.79, secs: 970 }
    - { flow: "BMAD", us: false, passed: "3/3", cost: 5.27, secs: 960 }
---
