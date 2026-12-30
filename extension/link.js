// Between the page and the extension.
(() => {
  const send = (state) => {
    try {
      chrome.runtime.sendMessage({ state }).catch(() => {});
    } catch {
      // The extension was renewed; its new copy has a script of its own here.
    }
  };
  const ask = (action, value) => document.dispatchEvent(new CustomEvent("smooth:do", { detail: JSON.stringify({ action, value }) }));
  let had = false;

  // Pictures the page has made itself exist only within it.
  async function carry(url) {
    const b = await (await fetch(url)).blob();
    if (b.size > 2e6) return "";
    return new Promise((done) => {
      const r = new FileReader();
      r.onload = () => done(r.result);
      r.onerror = () => done("");
      r.readAsDataURL(b);
    });
  }
  let turn = 0;
  document.addEventListener("smooth:media", async (e) => {
    let state;
    try {
      state = JSON.parse(e.detail);
    } catch {
      return;
    }
    if (!state && !had) return;
    had = !!state;
    const mine = ++turn;
    if (state) {
      state.at = Date.now();
      if (String(state.picture).startsWith("blob:")) state.picture = await carry(state.picture).catch(() => "");
    }
    if (mine === turn) send(state);
  });
  chrome.runtime.onMessage.addListener((m) => ask(m.action, m.value));
  addEventListener("pagehide", () => {
    turn++;
    if (had) send(null);
    had = false;
  });
  addEventListener("pageshow", (e) => e.persisted && ask("look"));
  // Something may play already, if the extension has just been added.
  ask("look");
})();
