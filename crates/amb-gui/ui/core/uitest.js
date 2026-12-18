// SPDX-License-Identifier: GPL-3.0-or-later
// Scripted UI tests (`ambrotype --ui-test SCRIPT.js [PHOTO]`, src/uitest.rs).
// The script is the body of an async function given `t`, the helpers below;
// it acts like a person would (clicks, keys, sliders) and checks what the
// page shows. Any uncaught error or console.error fails the run, and so does
// an error toast at any time (in a step, its cleanup, or between steps). Step
// options: `cleanup` (always runs after the step) and `expectError: /text/`
// (the step shows an error on purpose: each one must match, and one must show).
"use strict";

function uiTestHelpers(log) {
  const t = {
    sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
    // Wait until `cond()` is truthy (and return it), or fail after `ms`.
    async until(what, cond, ms = 20000) {
      const end = Date.now() + ms;
      let last = null;
      for (;;) {
        let v;
        try { v = await cond(); last = null; } catch (e) { v = null; last = e; }
        if (v) return v;
        if (Date.now() > end) throw new Error(`timed out waiting for ${what}${last ? ` (last error: ${last?.message ?? last})` : ""}`);
        await t.sleep(50);
      }
    },
    expect(ok, what) {
      if (!ok) throw new Error(`expected ${what}`);
    },
    el(sel) {
      const e = typeof sel === "string" ? document.querySelector(sel) : sel;
      if (!e) throw new Error(`no element ${sel}`);
      return e;
    },
    visible(sel) {
      const e = typeof sel === "string" ? document.querySelector(sel) : sel;
      return !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
    },
    click(sel) {
      const e = t.el(sel);
      e.scrollIntoView({ block: "center" });
      e.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
      e.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
      e.click();
    },
    // A shortcut as keys.js writes it: "Ctrl+Z", "Shift+Tab", "e".
    key(combo) {
      const parts = combo.split("+");
      const k = parts.pop();
      const mods = new Set(parts.map((p) => p.toLowerCase()));
      const key = k.length === 1 ? (mods.has("shift") ? k.toUpperCase() : k.toLowerCase()) : k;
      const code = k.length === 1 && /[a-z]/i.test(k) ? `Key${k.toUpperCase()}` : k;
      const ev = { key, code, bubbles: true, cancelable: true, ctrlKey: mods.has("ctrl"), metaKey: mods.has("cmd"), shiftKey: mods.has("shift"), altKey: mods.has("alt") };
      (document.activeElement || document.body).dispatchEvent(new KeyboardEvent("keydown", ev));
      (document.activeElement || document.body).dispatchEvent(new KeyboardEvent("keyup", ev));
    },
    // A develop setting's row in the right panel (its section opened).
    row(name) {
      const r = document.querySelector(`.row[data-name="${name}"]`);
      if (!r) throw new Error(`no control for ${name}`);
      return r;
    },
    // Drag a slider to `value` as a person would: input events, then change.
    setSlider(name, value) {
      const input = t.row(name).querySelector('input[type="range"]');
      if (!input) throw new Error(`${name} is not a slider`);
      input.value = String(value);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.dispatchEvent(new Event("change", { bubbles: true }));
    },
    setting: (name) => ui.settings?.[name],
    historyLength: () => ui.state?.history?.length ?? 0,
    status: () => $("status").textContent,
    invoke,
    log,
  };
  return t;
}

async function runUiTest(test) {
  // Lines wait here until a step ends, then go to Rust one by one, so a run
  // that hangs (src/uitest.rs's limit) has still shown the steps before it.
  const pending = [];
  const flush = async () => { while (pending.length) await invoke("ui_test_log", { line: pending.shift() }); };
  let failed = null;
  const fail = (what) => { failed ??= what; };
  const consoleError = console.error;
  console.error = (...a) => { fail(`console.error: ${a.join(" ")}`); consoleError(...a); };
  window.addEventListener("error", (e) => fail(`uncaught: ${e.message}`));
  window.addEventListener("unhandledrejection", (e) => fail(`unhandled: ${e.reason}`));
  // Steps: `t.step("name", async () => …, { cleanup })` reports each one.
  const t = uiTestHelpers((line) => pending.push(`  ${line}`));
  let now = "(script)";
  let phase = "outside"; // "step", "cleanup" or "outside" (between steps)
  let expectError = null;
  let matched = 0;
  let cleanupError = null;
  let outside = null;
  // An error the editor shows (showError goes through toast) fails the run.
  const realToast = window.toast;
  const seeError = (text) => {
    if (phase === "cleanup") { cleanupError ??= text; fail(`error shown in a cleanup: ${text}`); }
    else if (phase === "outside") { outside ??= text; fail(`error shown: ${text}`); }
    else if (!expectError) fail(`error shown: ${text}`);
    else if (expectError.test(text)) matched++;
    else fail(`unexpected error shown: ${text}`);
  };
  window.toast = (text, error = false) => {
    if (error) seeError(text);
    return realToast(text, error);
  };
  // Text in an element with the class lineError gives (`line-error`) counts the same,
  // whatever wrote it. Judged after the page's own observers have run, which clear the
  // class when normal text replaces the error.
  new MutationObserver((records) => {
    const lines = new Set();
    for (const r of records) {
      const node = r.target.nodeType === Node.ELEMENT_NODE ? r.target : r.target.parentElement;
      const line = node?.closest(".line-error");
      if (line) lines.add(line);
      // A line built before it was put in the page arrives as an added node.
      for (const n of r.addedNodes) {
        if (n.nodeType !== Node.ELEMENT_NODE) continue;
        if (n.matches(".line-error")) lines.add(n);
        for (const inner of n.querySelectorAll(".line-error")) lines.add(inner);
      }
    }
    queueMicrotask(() => {
      for (const line of lines) {
        const text = line.textContent.trim();
        if (line.classList.contains("line-error") && text) seeError(text);
      }
    });
  }).observe(document, { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ["class"] });
  let ran = 0;
  let stepFailed = false;
  // Nobody answers a system question here, and the page would wait for it for
  // ever: say what asked, and end the run.
  window.__TAURI__.dialog.ask = async (message) => {
    pending.push(`FAIL ${now}: a question nobody answers: ${message}`);
    await invoke("ui_test_done", { passed: false, report: pending });
    return false;
  };
  t.step = async (name, fn, opts = {}) => {
    if (failed) { pending.push(`SKIP ${name}`); return flush(); }
    now = name;
    ran++;
    const start = performance.now();
    let line;
    if (opts.expectError !== undefined && !(opts.expectError instanceof RegExp)) {
      throw new Error(`step ${name}: expectError takes the expected text as a RegExp`);
    }
    phase = "step";
    expectError = opts.expectError ?? null;
    matched = 0;
    cleanupError = null;
    await invoke("ui_test_log", { line: `running ${name}` }); // names the step a hang is in
    try {
      await fn();
      if (failed) throw new Error(failed);
      if (expectError && !matched) throw new Error(`expected an error matching ${expectError}, none shown`);
      line = `ok   ${name} (${Math.round(performance.now() - start)} ms)`;
    } catch (e) {
      fail(String(e?.message ?? e));
      stepFailed = true;
      line = `FAIL ${name}: ${failed}`;
    }
    // Restores run whether the step passed or not; their own error is shown too.
    phase = "cleanup";
    if (opts.cleanup) {
      try { await opts.cleanup(); } catch (e) {
        stepFailed = true;
        fail(`cleanup of ${name}: ${e?.message ?? e}`);
        line += `\nFAIL ${name} cleanup: ${e?.message ?? e}`;
      }
    }
    if (cleanupError) {
      stepFailed = true;
      line += `\nFAIL ${name} cleanup: error shown: ${cleanupError}`;
    }
    phase = "outside";
    pending.push(line);
    await flush();
  };
  try {
    // Put in by src/uitest.rs (the page may not eval).
    const body = await t.until("the test script", () => window.__ambUiTest, 10000);
    await body(t);
    if (!ran) fail("no step ran");
  } catch (e) {
    fail(String(e?.message ?? e));
  }
  // A failure no step line shows (the script itself, a late error).
  if (failed && !stepFailed) pending.push(`FAIL (${outside && failed === `error shown: ${outside}` ? "outside a step" : "script"}): ${failed}`);
  await invoke("ui_test_done", { passed: !failed, report: pending });
}
