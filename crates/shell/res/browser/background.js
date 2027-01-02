// Asks Smooth on this computer whether it takes a download. What the browser knows of a website goes only there, and only for the
// address of that download. Whenever Smooth says no or nothing at all, the browser goes on as always.
const HOST = "app.smooth.downloads";
const PATIENCE = 20000;

function ask(what) {
  const answer = new Promise((done) => {
    try {
      chrome.runtime.sendNativeMessage(HOST, what, (a) => {
        void chrome.runtime.lastError;
        done(a || {});
      });
    } catch {
      done({});
    }
  });
  const late = new Promise((done) => setTimeout(() => done({}), PATIENCE));
  return Promise.race([answer, late]);
}

const web = (url) => /^https?:\/\//i.test(url || "");

async function offer(url, more) {
  if (/^magnet:\?/i.test(url)) {
    return (await ask({ kind: "torrent", url })).ok === true;
  }
  if (!web(url)) {
    return false;
  }
  let cookies = "";
  try {
    cookies = (await chrome.cookies.getAll({ url })).map((c) => `${c.name}=${c.value}`).join("; ");
  } catch {
    // Then without.
  }
  return (await ask({ kind: "download", url, cookies, agent: navigator.userAgent, ...more })).ok === true;
}

chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  const url = item.finalUrl || item.url;
  if (item.incognito || item.byExtensionId || !web(url)) {
    return false;
  }
  const size = item.fileSize > 0 ? item.fileSize : item.totalBytes;
  const more = { name: item.filename, mime: item.mime, page: item.referrer, size: size > 0 ? size : 0 };
  offer(url, more)
    .catch(() => false)
    .then((taken) => {
      suggest();
      if (taken) {
        chrome.downloads.cancel(item.id, () => {
          void chrome.runtime.lastError;
          chrome.downloads.erase({ id: item.id });
        });
      }
    });
  return true;
});

chrome.contextMenus.onClicked.addListener(async (info) => {
  const url = info.linkUrl || info.srcUrl;
  if (!(await offer(url, { page: info.pageUrl }).catch(() => false)) && web(url)) {
    chrome.downloads.download({ url });
  }
});

function hello() {
  ask({ kind: "hello" });
}
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "smooth", title: "Download with Uni Launcher", contexts: ["link", "image", "video", "audio"] });
  });
  hello();
});
chrome.runtime.onStartup.addListener(hello);
