"use strict";

(() => {
  const key = "mikasa.appearance";
  const root = document.documentElement;
  const system = window.matchMedia("(prefers-color-scheme: dark)");
  const isPt = /^pt\b/i.test(root.lang);
  const labels = isPt
    ? { system: "Sistema", light: "Claro", dark: "Escuro" }
    : { system: "System", light: "Light", dark: "Dark" };
  const icons = {
    system: "M3 4h18v13H3zM8 21h8m-4-4v4",
    light: "M12 2v3m0 14v3M2 12h3m14 0h3M4.9 4.9 7 7m10 10 2.1 2.1m0-14.2L17 7M7 17l-2.1 2.1M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
    dark: "M20.4 15.1A8.5 8.5 0 0 1 8.9 3.6a8.5 8.5 0 1 0 11.5 11.5Z",
  };
  const explicit = (value) => value === "light" || value === "dark";
  let selected;
  try { selected = window.localStorage.getItem(key); } catch { /* storage can be unavailable */ }
  if (!explicit(selected)) selected = "system";

  // This file loads before the stylesheet so a saved override is present
  // at first paint. With no override, CSS follows the OS without JavaScript.
  function applyTheme() {
    if (explicit(selected)) root.dataset.theme = selected;
    else delete root.dataset.theme;
  }
  applyTheme();

  function nextTheme() {
    const choices = system.matches ? ["system", "light", "dark"] : ["system", "dark", "light"];
    return choices[(choices.indexOf(selected) + 1) % choices.length];
  }

  function init() {
    const buttons = [...document.querySelectorAll("[data-theme-toggle]")];
    const meta = document.querySelector('meta[name="theme-color"]');
    function present() {
      const state = labels[selected];
      const next = labels[nextTheme()];
      const description = isPt
        ? `Tema: ${state}. Mudar para ${next}.`
        : `Theme: ${state}. Switch to ${next}.`;
      for (const button of buttons) {
        button.setAttribute("aria-label", description);
        button.title = description;
        button.querySelector("[data-theme-label]").textContent = state;
        button.querySelector("[data-theme-glyph]").setAttribute("d", icons[selected]);
      }
      if (meta) {
        const page = window.getComputedStyle(root).getPropertyValue("--paper").trim();
        if (page) meta.content = page;
      }
    }
    for (const button of buttons) {
      button.addEventListener("click", () => {
        selected = nextTheme();
        try {
          if (selected === "system") window.localStorage.removeItem(key);
          else window.localStorage.setItem(key, selected);
        } catch { /* keep this page's choice without storage */ }
        applyTheme();
        present();
      });
      button.hidden = false;
    }
    system.addEventListener("change", present);
    window.addEventListener("storage", (event) => {
      if (event.key !== key && event.key !== null) return;
      selected = explicit(event.newValue) ? event.newValue : "system";
      applyTheme();
      present();
    });
    present();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init, { once: true });
  else init();
})();
