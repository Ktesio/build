// Enhancements for every page. Each one is optional: the pages read and navigate without this file.

// Theme control: system, then the scheme the OS isn't showing, then the one it is, then system again,
// so the first press always changes the page. "system" stores nothing.
(() => {
  const btn = document.querySelector(".theme");
  if (!btn) return;
  const root = document.documentElement;
  const osDark = matchMedia("(prefers-color-scheme: dark)").matches;
  const order = osDark ? ["system", "light", "dark"] : ["system", "dark", "light"];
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
    btn.setAttribute("aria-live", "polite");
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
  // Zola writes the index text with HTML entities left in. Decode them once, so "<host>" matches and shows as typed.
  const plain = (s) => s.replace(/&(lt|gt|quot|#39|#x27|amp);/g, (m, e) => ({ lt: "<", gt: ">", quot: '"', "#39": "'", "#x27": "'", amp: "&" })[e]);
  // One pass over the raw text: split on every word at once, escape each piece, wrap the matches.
  // Marking word by word would let a later word match inside the tags an earlier one added.
  const mark = (text, words) => {
    const re = new RegExp("(" + words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|") + ")", "gi");
    return text.split(re).map((part, i) => (i % 2 ? "<mark>" + esc(part) + "</mark>" : esc(part))).join("");
  };
  const load = () => {
    if (docs) return Promise.resolve();
    return fetch(dlg.dataset.index)
      .then((r) => r.json())
      .then((all) => {
        docs = all
          .filter((d) => d.title && d.body)
          .map((d) => {
            const title = plain(d.title);
            const desc = plain(d.description || "");
            const body = plain(d.body).replace(/\s+/g, " ");
            return { path: new URL(d.url).pathname, title, desc, body, low: (title + " " + desc + " " + body).toLowerCase() };
          });
      });
  };
  const pick = (i) => {
    const links = list.querySelectorAll("a");
    links.forEach((a, n) => (n === i ? a.setAttribute("aria-current", "true") : a.removeAttribute("aria-current")));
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
      const parts = d.path.split("/").filter(Boolean);
      const where = parts.slice(0, -1).join(" / ") || (parts.length ? "site" : "home");
      const li = document.createElement("li");
      // A hit in the body opens the page at the first match, where the browser supports text fragments.
      const frag = at >= 0 && words[0].length > 2 ? "#:~:text=" + encodeURIComponent(words[0]) : "";
      li.innerHTML = '<a href="' + esc(d.path + frag) + '"><small>' + esc(where) + "</small><b>" + mark(d.title, words) + "</b><span>" + mark(snip, words) + "</span></a>";
      list.append(li);
    }
    hint.textContent = hits.length ? (hits.length === 1 ? "1 page" : hits.length + " pages") + (hits.length > 12 ? ", the best 12 shown" : "") : "Nothing matches. Try one word, such as a command name.";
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
    const bare = !e.metaKey && !e.ctrlKey && !e.altKey;
    if ((e.key.toLowerCase() === "k" && (e.metaKey || e.ctrlKey) && !e.altKey) || (e.key === "/" && bare && !typing)) { e.preventDefault(); show(); }
  });
})();
