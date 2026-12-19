# Review screenshots

Attach new screenshots to the pull request. Add a short entry here with the
review date, a link to the pull request and a direct link to each attachment.
Label each view so readers can compare it with the same view before the change.
Use permanent links. Signed download URLs and CI artifacts can expire.

Keep the attachments available after merge or closure. If you move an image,
set up a permanent redirect from its old URL and update the entry. If you
cannot redirect it, keep the original available. Leave historical files in
this directory at their original paths so existing links still work.

## 2026-12-19 · [v0.0.36 documentation review](https://github.com/Ktesio/build/pull/364)

Updating Ktesio Build · [Before](https://github.com/Ktesio/build/blob/49bf4b7ed9e521c7b7882c59247231861341a2f4/docs/evidence/docs-0.0.36-currency/before-updating.webp) · [After](https://github.com/Ktesio/build/blob/49bf4b7ed9e521c7b7882c59247231861341a2f4/docs/evidence/docs-0.0.36-currency/after-updating.webp)

### Check the historical links

Run from the repository root with the review commit available locally.

```sh
# int-gb0qch#ac1
set -e
rev=49bf4b7ed9e521c7b7882c59247231861341a2f4
for view in before after; do
  asset="docs/evidence/docs-0.0.36-currency/$view-updating.webp"
  grep -Fq "](https://github.com/Ktesio/build/blob/$rev/$asset)" docs/evidence/README.md
  git show "$rev:$asset" | cmp - "$asset"
done
```
