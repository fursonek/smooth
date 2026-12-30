// Runs among the scripts of the page, because only there can one see players that are not part of the document, and
// call what the page wants done for "next" and "previous". Knows nothing about Smooth; link.js passes things on.
(() => {
  if (window[Symbol.for("smooth.media")]) return;
  Object.defineProperty(window, Symbol.for("smooth.media"), { value: true });

  const session = navigator.mediaSession;
  const handlers = new Map();
  const heard = new WeakSet();
  const events = ["play", "playing", "pause", "ended", "emptied", "loadedmetadata", "durationchange", "seeked", "ratechange", "volumechange", "timeupdate"];
  const address = location.href;
  let current = null;
  let told = null; // the position as Smooth reckons it: { at, position, rate, playing }
  let place = null; // what the page says about the position
  let timer = 0;
  let gone = 0;

  // Previews and advertisements in the corner are silent or short.
  const audible = (m) => !m.muted && m.volume > 0 && (m.duration > 5 || m.duration === Infinity);

  function largest(list) {
    const size = (a) => Math.max(0, ...String(a.sizes || "").split(/\s+/).map((s) => parseInt(s) || 0));
    // Some give the same size, or none, for all of them. The last is the largest by custom.
    return [...list].reduce((best, a) => (!best || size(a) >= size(best) ? a : best), null)?.src || "";
  }
  function picture(meta) {
    const own = meta?.artwork?.length ? largest(meta.artwork) : "";
    if (own) return own;
    if (current.poster) return current.poster;
    // Pages that change without loading anew leave the picture of the first one here.
    const og = location.href === address && document.querySelector('meta[property="og:image"]')?.content;
    try {
      return og ? new URL(og, location.href).href : "";
    } catch {
      return "";
    }
  }
  function where() {
    let [position, duration] = [current.currentTime, current.duration];
    // A few players feed the element piece by piece, and only the page knows the whole.
    if (place && place.duration > 0 && Math.abs(place.duration - duration) > 2) {
      const passed = current.paused ? 0 : ((performance.now() - place.at) / 1000) * place.rate;
      [position, duration] = [Math.min(place.position + passed, place.duration), place.duration];
    }
    return { position, duration: Number.isFinite(duration) ? duration : 0 };
  }
  function tell() {
    clearTimeout(timer);
    timer = 0;
    let state = null;
    if (current) {
      const meta = session?.metadata;
      const playing = !current.paused && !current.ended;
      const rate = current.playbackRate || 1;
      const { position, duration } = where();
      told = { at: performance.now(), position, rate, playing };
      state = {
        title: String(meta?.title || "").slice(0, 300),
        artist: String(meta?.artist || "").slice(0, 300),
        picture: picture(meta),
        playing,
        position,
        duration,
        rate,
        next: handlers.has("nexttrack"),
        prev: handlers.has("previoustrack"),
        seek: duration > 0,
      };
    }
    document.dispatchEvent(new CustomEvent("smooth:media", { detail: JSON.stringify(state) }));
  }
  // Players announce everything several times over.
  const soon = () => (timer ||= setTimeout(tell, 120));

  function on(e) {
    const m = e.target;
    if (!(m instanceof HTMLMediaElement)) return;
    if (m !== current) {
      if (m.paused || !audible(m)) return;
      if (current && !current.paused && e.type === "timeupdate") return;
      current = m;
    } else if (e.type === "timeupdate") {
      // Only when it is not where it should be, after a pause to load for example.
      const now = told ? told.position + (told.playing ? ((performance.now() - told.at) / 1000) * told.rate : 0) : 0;
      if (told && Math.abs(where().position - now) < 1.5) return;
    }
    clearTimeout(gone);
    if (e.type === "emptied" || (e.type === "pause" && !m.isConnected)) {
      // Closed, or only between two songs?
      gone = setTimeout(() => {
        if (current === m && m.paused && (m.readyState === 0 || !m.isConnected)) {
          // An element that never was in the document is paused like any other.
          if (m.readyState === 0 || !loose.has(m)) current = null;
          tell();
        }
      }, 2000);
    }
    soon();
  }
  for (const e of events) document.addEventListener(e, on, true);

  const loose = new WeakSet();
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function (...args) {
    // Events of an element outside the document, or within a shadow, never pass by the document.
    if (!heard.has(this) && this.getRootNode() !== document) {
      heard.add(this);
      if (!this.isConnected) loose.add(this);
      for (const e of events) this.addEventListener(e, on);
    }
    return play.apply(this, args);
  };

  const proto = window.MediaSession?.prototype;
  if (proto) {
    const { setActionHandler, setPositionState } = proto;
    proto.setActionHandler = function (action, handler) {
      const r = setActionHandler.call(this, action, handler);
      if (handler) handlers.set(action, handler);
      else handlers.delete(action);
      if (current) soon();
      return r;
    };
    if (setPositionState) {
      proto.setPositionState = function (s) {
        const r = setPositionState.apply(this, arguments);
        place = s?.duration ? { at: performance.now(), duration: s.duration, position: s.position || 0, rate: s.playbackRate || 1 } : null;
        return r;
      };
    }
    const meta = Object.getOwnPropertyDescriptor(proto, "metadata");
    if (meta?.set) {
      Object.defineProperty(proto, "metadata", {
        ...meta,
        set(v) {
          meta.set.call(this, v);
          if (current) soon();
        },
      });
    }
  }

  function act(action, value) {
    if (action === "look") {
      if (!current) {
        const all = [...document.querySelectorAll("video, audio")];
        current = all.find((m) => !m.paused && audible(m)) || null;
      }
      return tell();
    }
    if (!current) return;
    // The page may have more to do than its element, so it is asked first.
    const ask = (name, more) => {
      const h = handlers.get(name);
      if (h) h({ action: name, ...more });
      return !!h;
    };
    switch (action) {
      case "play":
        if (!ask("play")) current.play()?.catch?.(() => {});
        break;
      case "pause":
        if (!ask("pause")) current.pause();
        break;
      case "next":
        ask("nexttrack");
        break;
      case "prev":
        ask("previoustrack");
        break;
      case "seek":
        if (Number.isFinite(value) && !ask("seekto", { seekTime: value, fastSeek: false })) current.currentTime = value;
        break;
    }
    soon();
  }
  document.addEventListener("smooth:do", (e) => {
    try {
      const { action, value } = JSON.parse(e.detail);
      act(action, value);
    } catch {
      // A handler of the page went wrong; that is between the two of them.
    }
  });
})();
