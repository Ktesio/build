// Enhancements for every page. Each one is optional: the pages read and navigate without this file.

// Theme control: system -> light -> dark -> system. "system" stores nothing.
(() => {
  const btn = document.querySelector(".theme");
  if (!btn) return;
  const root = document.documentElement;
  const order = ["system", "light", "dark"];
  const names = { system: "System", light: "Light", dark: "Dark" };
  const paper = { light: "#f6f2e9", dark: "#14120e" };
  const label = btn.querySelector(".theme-l");
  const show = (t) => {
    if (t === "system") delete root.dataset.theme;
    else root.dataset.theme = t;
    btn.setAttribute("aria-label", "Theme: " + names[t] + ". Change theme");
    if (label) label.textContent = names[t];
    // The two theme-color metas follow the OS; with a fixed theme, both take its colour.
    for (const m of document.querySelectorAll('meta[name="theme-color"]')) {
      const os = m.media.includes("dark") ? "dark" : "light";
      m.content = paper[t === "system" ? os : t];
    }
  };
  let now = root.dataset.theme || "system";
  show(now);
  btn.hidden = false;
  btn.addEventListener("click", () => {
    now = order[(order.indexOf(now) + 1) % order.length];
    try {
      if (now === "system") localStorage.removeItem("theme");
      else localStorage.setItem("theme", now);
    } catch (e) {}
    show(now);
  });
})();

// Copy buttons on code blocks. data-copy on a <pre> overrides what is copied.
(() => {
  if (!navigator.clipboard) return;
  for (const pre of document.querySelectorAll("pre")) {
    const wrap = document.createElement("div");
    const btn = document.createElement("button");
    wrap.className = "pre-wrap";
    btn.className = "copy";
    btn.type = "button";
    btn.textContent = "Copy";
    pre.replaceWith(wrap);
    wrap.append(pre, btn);
    btn.addEventListener("click", () => {
      navigator.clipboard.writeText(pre.dataset.copy || pre.innerText).then(() => {
        btn.textContent = "Copied";
        setTimeout(() => (btn.textContent = "Copy"), 1400);
      });
    });
  }
})();

// The small-screen menu closes on a click outside it or on Escape.
(() => {
  const menu = document.querySelector(".top-menu");
  if (!menu) return;
  document.addEventListener("click", (e) => {
    if (menu.open && !menu.contains(e.target)) menu.open = false;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && menu.open) {
      menu.open = false;
      menu.querySelector("summary").focus();
    }
  });
})();

// Search: Zola's index (a JSON array of {url, title, description, body}) fetched on first open,
// scored here. Every word of the query must appear; a hit in the title counts most.
(() => {
  const dlg = document.getElementById("search");
  const open = document.querySelector(".search-open");
  if (!dlg || !open || !dlg.showModal) return;
  const input = dlg.querySelector("input");
  const list = dlg.querySelector(".search-results");
  const hint = dlg.querySelector(".search-hint");
  const idle = hint.textContent;
  let docs = null;
  let picked = -1;

  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const mark = (text, words) => {
    let out = esc(text);
    for (const w of words) out = out.replace(new RegExp("(" + w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + ")", "gi"), "<mark>$1</mark>");
    return out;
  };
  const load = () => {
    if (docs) return Promise.resolve();
    return fetch(dlg.dataset.index)
      .then((r) => r.json())
      .then((all) => {
        docs = all
          .filter((d) => d.title && d.body)
          .map((d) => ({ path: new URL(d.url).pathname, title: d.title, desc: d.description || "", body: d.body.replace(/\s+/g, " "), low: (d.title + " " + (d.description || "") + " " + d.body).toLowerCase() }));
      });
  };
  const pick = (i) => {
    const links = list.querySelectorAll("a");
    links.forEach((a, n) => a.setAttribute("aria-selected", n === i ? "true" : "false"));
    picked = i;
    if (links[i]) links[i].scrollIntoView({ block: "nearest" });
  };
  const run = () => {
    const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    list.textContent = "";
    picked = -1;
    if (!words.length || !docs) return void (hint.textContent = idle);
    const hits = [];
    for (const d of docs) {
      if (!words.every((w) => d.low.includes(w))) continue;
      const title = d.title.toLowerCase();
      const desc = d.desc.toLowerCase();
      let score = 0;
      for (const w of words) score += (title.includes(w) ? 20 : 0) + (desc.includes(w) ? 6 : 0) + Math.min(d.low.split(w).length - 1, 8);
      hits.push({ d, score });
    }
    hits.sort((a, b) => b.score - a.score);
    for (const { d } of hits.slice(0, 12)) {
      const at = d.body.toLowerCase().indexOf(words[0]);
      const from = Math.max(0, at - 60);
      const snip = at < 0 ? d.desc : (from ? "… " : "") + d.body.slice(from, from + 180);
      const where = d.path.split("/").filter(Boolean).slice(0, -1).join(" / ") || "home";
      const li = document.createElement("li");
      li.innerHTML = '<a href="' + esc(d.path) + '"><small>' + esc(where) + "</small><b>" + mark(d.title, words) + "</b><span>" + mark(snip, words) + "</span></a>";
      list.append(li);
    }
    hint.textContent = hits.length ? "" : "Nothing matches. Try one word, such as a command name.";
    if (hits.length) pick(0);
  };
  const show = () => {
    if (dlg.open) return;
    dlg.showModal();
    input.select();
    load().then(run, () => (hint.textContent = "The search index did not load. The docs overview lists every page."));
  };

  open.hidden = false;
  open.addEventListener("click", show);
  dlg.querySelector(".search-close").addEventListener("click", () => dlg.close());
  dlg.addEventListener("click", (e) => { if (e.target === dlg) dlg.close(); });
  input.addEventListener("input", run);
  input.addEventListener("keydown", (e) => {
    const n = list.querySelectorAll("a").length;
    if (e.key === "ArrowDown" && n) { e.preventDefault(); pick((picked + 1) % n); }
    else if (e.key === "ArrowUp" && n) { e.preventDefault(); pick((picked - 1 + n) % n); }
    else if (e.key === "Enter" && picked >= 0) { e.preventDefault(); list.querySelectorAll("a")[picked].click(); }
  });
  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) || document.activeElement.isContentEditable;
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if ((e.key === "k" && (e.metaKey || e.ctrlKey) && !e.altKey) || (e.key === "/" && plain && !typing)) { e.preventDefault(); show(); }
  });
})();
