import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("./assets/theme.js", import.meta.url), "utf8");

function fixture({ osDark = false, saved = null, lang = "en", blockStorage = false } = {}) {
  const root = { dataset: {}, lang };
  const documentEvents = {};
  const windowEvents = {};
  const buttonEvents = {};
  const mediaEvents = {};
  const media = { matches: osDark, addEventListener(name, callback) { mediaEvents[name] = callback; } };
  const text = { textContent: "" };
  const glyph = { setAttribute() {} };
  const button = {
    hidden: true,
    attributes: {},
    setAttribute(name, value) { this.attributes[name] = value; },
    querySelector(selector) { return selector === "[data-theme-label]" ? text : glyph; },
    addEventListener(name, callback) { buttonEvents[name] = callback; },
  };
  const document = {
    documentElement: root,
    readyState: "loading",
    addEventListener(name, callback) { documentEvents[name] = callback; },
    querySelector: () => null,
    querySelectorAll: () => [button],
  };
  const storage = {
    getItem() { if (blockStorage) throw new Error("blocked"); return saved; },
    setItem(key, value) { if (blockStorage) throw new Error("blocked"); saved = value; },
    removeItem() { if (blockStorage) throw new Error("blocked"); saved = null; },
  };
  const window = {
    localStorage: storage,
    matchMedia: () => media,
    addEventListener(name, callback) { windowEvents[name] = callback; },
  };
  runInNewContext(script, { document, window });
  return {
    root, button, text,
    load: () => documentEvents.DOMContentLoaded(),
    click: () => buttonEvents.click(),
    storage: () => saved,
    broadcast: (key, newValue) => windowEvents.storage({ key, newValue }),
    system(dark) { media.matches = dark; mediaEvents.change(); },
  };
}

test("a saved override is applied before the document finishes loading", () => {
  const app = fixture({ saved: "dark" });
  assert.equal(app.root.dataset.theme, "dark");
  assert.equal(app.button.hidden, true);
  app.load();
  assert.equal(app.button.hidden, false);
  assert.equal(app.text.textContent, "Dark");
  assert.match(app.button.attributes["aria-label"], /Switch to Light/);
});

test("theme control first switches from system to the opposite appearance", () => {
  const app = fixture({ osDark: true, lang: "pt-BR" });
  app.load();
  assert.equal(app.text.textContent, "Sistema");
  app.click();
  assert.equal(app.root.dataset.theme, "light");
  assert.equal(app.storage(), "light");
  assert.equal(app.text.textContent, "Claro");
  app.click();
  assert.equal(app.root.dataset.theme, "dark");
  app.click();
  assert.equal(app.root.dataset.theme, undefined);
  assert.equal(app.storage(), null);
  app.system(false);
  assert.match(app.button.attributes["aria-label"], /Mudar para Escuro/);
});

test("cross-tab updates do not overwrite storage and ignore unrelated keys", () => {
  const app = fixture({ saved: "light" });
  app.load();
  app.broadcast("unrelated", "dark");
  assert.equal(app.root.dataset.theme, "light");
  app.broadcast("mikasa.appearance", "dark");
  assert.equal(app.root.dataset.theme, "dark");
  app.broadcast(null, null);
  assert.equal(app.root.dataset.theme, undefined);
  assert.equal(app.storage(), "light");
});

test("a blocked storage provider still allows changing the current page", () => {
  const app = fixture({ saved: "bad", blockStorage: true });
  app.load();
  assert.equal(app.root.dataset.theme, undefined);
  app.click();
  assert.equal(app.root.dataset.theme, "dark");
});
