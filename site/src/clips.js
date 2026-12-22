// Plays the clips on the home page while they are on screen, and stops them
// when they leave it. Nothing is downloaded before that. Visitors who ask
// their system for less motion get stills until they press the button.
// prerender.js puts this function into the page as it is, so it has to stand
// alone. Without it the videos keep the browser's own controls.
export function playClips() {
  const videos = document.querySelectorAll("video[data-clip]");
  const button = document.querySelector("[data-clip-toggle]");
  if (!button || !("IntersectionObserver" in window)) return;
  const onScreen = new Set();
  let on = !matchMedia("(prefers-reduced-motion: reduce)").matches;

  function update() {
    button.textContent = on ? "Pause clips" : "Play clips";
    for (const v of videos) {
      if (!on || !onScreen.has(v)) v.pause();
      else if (v.paused) {
        v.play().catch((e) => {
          // The browser wants a tap first, as iPhones do in low power mode.
          if (e.name !== "NotAllowedError") return;
          on = false;
          update();
        });
      }
    }
  }

  const watch = new IntersectionObserver((entries) => {
    for (const e of entries) onScreen[e.isIntersecting ? "add" : "delete"](e.target);
    update();
  });
  for (const v of videos) {
    v.controls = false;
    v.muted = true;
    watch.observe(v);
  }
  button.hidden = false;
  button.addEventListener("click", () => {
    on = !on;
    update();
  });
}
