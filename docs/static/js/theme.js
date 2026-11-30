// Runs before the first paint: applies the stored theme so the page never flashes the other one.
// No stored choice means the page follows the OS setting.
try {
  var t = localStorage.getItem("theme");
  if (t === "light" || t === "dark") document.documentElement.dataset.theme = t;
} catch (e) {}
