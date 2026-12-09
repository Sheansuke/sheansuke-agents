// Runs before the first paint (classic script in <head>) so the saved theme never flashes. Mirrors modules/settings/ui/theme.ts.
(function () {
  try {
    var pref = localStorage.getItem("department-theme");
    var dark = pref === "dark" || (pref !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  } catch (e) { /* storage or matchMedia unavailable: the stylesheet's light default applies */ }
})();
