"use strict";

// The text and every route work without JavaScript. Enable copy only when the
// browser offers the clipboard API, without adding a permission prompt on load.
if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
  const status = document.getElementById("copy-status");
  for (const button of document.querySelectorAll("[data-copy]")) {
    const source = document.getElementById(button.dataset.copy.slice(1));
    if (!source) continue;

    const label = button.textContent;
    let timer;
    button.hidden = false;
    button.addEventListener("click", async () => {
      let copied = false;
      try {
        await navigator.clipboard.writeText(source.textContent);
        copied = true;
      } catch {
        const selection = window.getSelection();
        if (selection) {
          const range = document.createRange();
          range.selectNodeContents(source);
          selection.removeAllRanges();
          selection.addRange(range);
        }
      }
      button.textContent = copied ? "Copied" : "Selected";
      if (status) {
        status.textContent = copied ? "Copied to clipboard." : "Text selected. Copy it using your keyboard.";
      }
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        button.textContent = label;
      }, 1800);
    });
  }
}

// The accent travels once through the already-visible contract steps.
// Skip this optional enhancement when observers are unavailable or motion is reduced.
if (typeof IntersectionObserver === "function" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: no-preference)").matches) {
  const flows = document.querySelectorAll("[data-contract-flow]");
  if (flows.length) {
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        if (!isIntersecting) continue;
        target.parentElement.setAttribute("data-animated", "");
        observer.unobserve(target);
      }
    }, { threshold: 0.3 });

    for (const flow of flows) {
      if (flow.firstElementChild) observer.observe(flow.firstElementChild);
    }
  }
}
