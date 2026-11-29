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
