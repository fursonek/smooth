// Collects what plays in all tabs and tells Smooth, which is started by the browser as a "native messaging host".
const HOST = "dev.smooth.media";
const RETRY = "retry";

/** Players by "tab:frame". Outlives this script in the session storage, for the browser stops it when it is idle. */
let frames = {};
/** Pictures by address: { key, data }. `data` is null if there is none to be had. */
const pictures = new Map();
let port = null;
let sent = new Set();
let last = "";
let count = 0;
let tried = 0;

const ready = chrome.storage.session.get("frames").then((s) => (frames = s.frames || {}));

function browser() {
  const brands = navigator.userAgentData?.brands?.map((b) => b.brand).join() || "";
  if (navigator.brave || brands.includes("Brave")) return "brave";
  if (brands.includes("Edge")) return "msedge";
  if (brands.includes("Opera")) return "opera";
  if (brands.includes("Vivaldi")) return "vivaldi";
  return brands.includes("Google Chrome") ? "chrome" : "chromium";
}

function connect() {
  if (port) return true;
  // Without Smooth every attempt ends at once.
  if (Date.now() - tried < 5000) {
    chrome.alarms.create(RETRY, { delayInMinutes: 0.5 });
    return false;
  }
  tried = Date.now();
  const p = chrome.runtime.connectNative(HOST);
  port = p;
  [sent, last] = [new Set(), ""];
  p.onMessage.addListener(command);
  p.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (port !== p) return;
    port = null;
    if (Object.keys(frames).length) chrome.alarms.create(RETRY, { delayInMinutes: 1 });
  });
  p.postMessage({ type: "hello", browser: browser() });
  return true;
}

async function encode(blob, max, type) {
  const image = await createImageBitmap(blob);
  const k = Math.min(1, max / Math.max(image.width, image.height));
  const [w, h] = [image.width, image.height].map((x) => Math.max(1, Math.round(x * k)));
  const canvas = new OffscreenCanvas(w, h);
  canvas.getContext("2d").drawImage(image, 0, 0, w, h);
  const bytes = new Uint8Array(await (await canvas.convertToBlob({ type, quality: 0.9 })).arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** The key of a picture that Smooth has, or null while it is on its way. */
function picture(urls, max, type) {
  // Only what a page could show itself, and nothing from the network at home in plain text.
  const good = urls.filter((u) => /^(https:|data:image\/|chrome-extension:)/.test(u || ""));
  if (!good.length) return null;
  const id = `${max} ${good[0]}`;
  const known = pictures.get(id);
  if (!known) {
    const p = { key: `p${++count}-${Date.now()}`, data: undefined };
    pictures.set(id, p);
    if (pictures.size > 60) pictures.delete(pictures.keys().next().value);
    (async () => {
      for (const u of good) {
        try {
          const r = await fetch(u, { credentials: "omit", signal: AbortSignal.timeout(10000) });
          if (!r.ok) continue;
          p.data = await encode(await r.blob(), max, type);
          return push();
        } catch {
          // The next one, if there is one.
        }
      }
      p.data = null;
    })();
    return null;
  }
  if (!known.data) return null;
  if (!sent.has(known.key)) {
    port.postMessage({ type: "picture", key: known.key, data: known.data });
    sent.add(known.key);
  }
  return known.key;
}

function host(url) {
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
}

async function push() {
  await ready;
  const tabs = new Map();
  for (const [id, f] of Object.entries(frames)) {
    const tab = Number(id.split(":")[0]);
    const other = tabs.get(tab);
    // One player for each tab: what plays, or else what played last.
    if (!other || (f.playing && !other.playing) || (f.playing === other.playing && f.at > other.at)) tabs.set(tab, f);
  }
  if (!tabs.size && !port) return;
  const info = new Map();
  for (const tab of tabs.keys()) {
    const t = await chrome.tabs.get(tab).catch(() => null);
    if (t) info.set(tab, t);
    else forget(tab);
  }
  if (!info.size) {
    if (port) {
      port.postMessage({ type: "players", players: [] });
      // The browser ends its half of Smooth, and lets this script sleep.
      const p = port;
      port = null;
      setTimeout(() => p.disconnect(), 200);
    }
    return;
  }
  if (!connect()) return;
  const now = Date.now();
  const players = [];
  let same = "";
  for (const [tab, t] of info) {
    const f = tabs.get(tab);
    const icon = [t.favIconUrl, chrome.runtime.getURL(`/_favicon/?pageUrl=${encodeURIComponent(t.url || "")}&size=64`)];
    const p = {
      tab,
      title: f.title || t.title || "",
      artist: f.artist,
      host: host(t.url),
      playing: f.playing,
      duration: f.duration,
      rate: f.rate,
      next: f.next,
      prev: f.prev,
      seek: f.seek,
      cover: picture([f.picture], 400, "image/jpeg"),
      icon: picture(icon, 64, "image/png"),
    };
    same += JSON.stringify([p, f.position, f.at]);
    p.position = f.position + (f.playing ? ((now - f.at) / 1000) * f.rate : 0);
    players.push(p);
  }
  if (!port || same === last) return;
  last = same;
  port.postMessage({ type: "players", players });
}

function keep() {
  chrome.storage.session.set({ frames }).catch(() => {});
}
function forget(tab) {
  for (const id of Object.keys(frames)) if (id.startsWith(`${tab}:`)) delete frames[id];
  keep();
}

async function command({ tab, action, value }) {
  await ready;
  if (action === "show") {
    const t = await chrome.tabs.update(tab, { active: true }).catch(() => null);
    if (t) await chrome.windows.update(t.windowId, { focused: true }).catch(() => {});
    return;
  }
  const own = Object.entries(frames).filter(([id]) => id.startsWith(`${tab}:`));
  own.sort(([, a], [, b]) => b.playing - a.playing || b.at - a.at);
  if (own.length) chrome.tabs.sendMessage(tab, { action, value }, { frameId: Number(own[0][0].split(":")[1]) }).catch(() => {});
}

chrome.runtime.onMessage.addListener((m, from) => {
  if (!from.tab) return;
  ready.then(() => {
    const id = `${from.tab.id}:${from.frameId}`;
    if (m.state) frames[id] = m.state;
    else delete frames[id];
    keep();
    push();
  });
});
chrome.tabs.onRemoved.addListener((tab) => ready.then(() => (forget(tab), push())));
chrome.tabs.onUpdated.addListener((tab, change) => {
  // A page that has crashed says no farewell.
  if (change.discarded || change.status === "unloaded") ready.then(() => (forget(tab), push()));
  else if (change.title || change.favIconUrl) ready.then(() => Object.keys(frames).some((id) => id.startsWith(`${tab}:`)) && push());
});
chrome.alarms.onAlarm.addListener((a) => a.name === RETRY && push());

// Tabs that were open before have none of our scripts.
chrome.runtime.onInstalled.addListener(async () => {
  for (const t of await chrome.tabs.query({ url: ["http://*/*", "https://*/*"] })) {
    if (t.discarded) continue;
    const target = { tabId: t.id, allFrames: true };
    await chrome.scripting.executeScript({ target, files: ["page.js"], world: "MAIN" }).catch(() => {});
    await chrome.scripting.executeScript({ target, files: ["link.js"] }).catch(() => {});
  }
});
