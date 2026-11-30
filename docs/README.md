# Ktesio Build site

Source of [build.ktesio.dev](https://build.ktesio.dev): a [Zola](https://www.getzola.org) site. Pages are in [`content/docs/`](content/docs/).

```sh
cd docs
zola serve        # http://127.0.0.1:1111, rebuilds on save
zola build        # writes public/; fails on a broken internal link
sh check.sh       # the site's own rules, on the build in public/
```

- Pages are Markdown with YAML front matter (`title`, `description`, `weight` and `extra.group`: `start`, `concepts`, `guides`, `reference` or `internals`). The sidebar groups pages by `extra.group` and orders them by `weight`, and so does previous/next, so keep a group's weights together. Link between pages with `@/docs/<page>.md`. No shortcodes in docs pages: they must read on GitHub.
- Every number a template shows lives in `data/facts.toml`, with a comment naming its source. Change it there and in its source together. The home template stops the build when a benchmark cost in it is not on a benchmark page.
- Templates are in `templates/`, styles in `static/css/`, scripts in `static/js/` and the fonts, with their licences, in `static/fonts/`. The look is "Ledger": paper and ink, Newsreader and IBM Plex, one green.
- Nothing is loaded from another site, and there are no trackers. Scripts are files, never inline (the policy in `static/_headers` is `script-src 'self'`), and every page reads and navigates with JavaScript off.
- `check.sh` holds those rules and the page-weight ceilings; the `docs` workflow runs it.
- `static/og.png` is rendered from `static/og.html` at 1200x630.
- `static/install.md` is the install guide for coding agents, served raw at `/install.md` and, through `static/_redirects`, at `/install.txt`. It lists the hosts `ktb init` takes and stays under 1,200 tokens; `crates/ktesio-cli/tests/budgets.rs` checks both.
- Cloudflare Pages builds `main` to production and pull requests to previews with `./build.sh` (root directory `docs`, `ZOLA_VERSION` matches `.github/workflows/docs.yml`).
