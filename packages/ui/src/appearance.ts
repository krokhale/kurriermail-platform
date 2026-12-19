export function applyMode(isDark: boolean) {
  const el = document.documentElement;
  el.classList.toggle("dark", isDark);
  el.style.setProperty("color-scheme", isDark ? "dark" : "light");
  el.setAttribute("data-mantine-color-scheme", isDark ? "dark" : "light");
}
