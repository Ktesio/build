# Ktesio Build site

Source of [build.ktesio.dev](https://build.ktesio.dev): a [Zola](https://www.getzola.org) site. Pages are in [`content/docs/`](content/docs/).

```sh
cd docs
zola serve        # http://127.0.0.1:1111, rebuilds on save
zola build        # writes public/; fails on a broken internal link
```

- Pages are Markdown with YAML front matter (`title`, `description`, `weight`). Link between them with `@/docs/<page>.md`.
- Templates are in `templates/`, the one stylesheet is `static/site.css`. No web fonts, no external requests, no JavaScript beyond the copy buttons: keep it that way.
- `static/og.png` is rendered from `static/og.html` at 1200x630.
- `static/install.md` is the install guide for coding agents, served raw at `/install.md` and, through `static/_redirects`, at `/install.txt`. It lists the hosts `ktb init` takes and stays under 1,200 tokens; `crates/ktesio-cli/tests/budgets.rs` checks both.
- Cloudflare Pages builds `main` to production and pull requests to previews with `./build.sh` (root directory `docs`, `ZOLA_VERSION` matches `.github/workflows/docs.yml`).
