// Plays the example run on the home page: stage by stage, row by row, with the matching step lit.
// The sheet is complete in the HTML; this only dims what hasn't happened yet and brings it in.
(() => {
  const sheet = document.getElementById("sheet");
  if (!sheet) return;
  const btn = sheet.querySelector(".play");
  const stages = [...sheet.querySelectorAll(".stage")];
  const steps = [...document.querySelectorAll(".steps li")];
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let timers = [];

  const light = (name) => steps.forEach((li) => li.classList.toggle("on", li.dataset.step === name));
  const reset = () => {
    timers.forEach(clearTimeout);
    timers = [];
    sheet.classList.remove("playing");
    for (const el of sheet.querySelectorAll(".on")) el.classList.remove("on");
    light("");
    btn.textContent = "Play the run";
  };
  const play = () => {
    reset();
    sheet.classList.add("playing");
    btn.textContent = "Stop";
    let at = 0;
    for (const stage of stages) {
      timers.push(setTimeout(() => { stage.classList.add("on"); light(stage.dataset.step); }, at));
      at += 500;
      for (const row of stage.querySelectorAll(".s-row, .s-total")) {
        timers.push(setTimeout(() => row.classList.add("on"), at));
        at += 420;
      }
      at += 500;
    }
    timers.push(setTimeout(reset, at + 1600));
  };

  // With reduced motion the sheet stays as it is: complete and still.
  if (still) return;
  btn.hidden = false;
  btn.addEventListener("click", () => (sheet.classList.contains("playing") ? reset() : play()));
})();
