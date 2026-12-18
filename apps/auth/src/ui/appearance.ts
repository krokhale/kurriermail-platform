import { applyMode } from "@kurrier/ui/appearance";

const root = document.documentElement;
const mode = root.dataset.mode;
if (mode === "system") {
  const media = window.matchMedia("(prefers-color-scheme: dark)");
  applyMode(media.matches);
  media.addEventListener("change", (event) => applyMode(event.matches));
} else applyMode(mode === "dark");
