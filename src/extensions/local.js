// Installed only for an enabled extension in its isolated script world or
// in a dedicated local extension page with no page navigation. Each
// activation gets a different channel. The native side selects the owner.
((channel) => {
  if (globalThis.chrome?.storage?.local) return;
  const bridge = globalThis.webkit.messageHandlers[channel];
  const chrome = globalThis.chrome ??= {};
  const runtime = chrome.runtime ??= {};

  function request(method, argument, callback) {
    if (typeof argument === "function") {
      callback = argument;
      argument = null;
    }
    const result = bridge.postMessage(JSON.stringify({method, argument})).then(message => {
      const {ok, value} = JSON.parse(message);
      if (!ok) throw new Error("Extension storage operation failed. Check permissions and quota.");
      return value;
    });
    if (typeof callback !== "function") return result;
    result.then(value => callback(value), error => {
      runtime.lastError = {message: String(error.message)};
      try { callback(); } finally { delete runtime.lastError; }
    });
  }

  const allListeners = new Set();
  const localListeners = new Set();
  let token = null;
  let hidden = false;
  function stop() {
    const previous = token;
    token = null;
    if (previous) request("unwatch", previous).catch(() => {});
  }
  function emit(listeners, ...args) {
    for (const listener of [...listeners]) {
      try { listener(...args); } catch (error) { console.error(error); }
    }
  }
  async function listen(id) {
    try {
      while (token === id) {
        const changes = await request("watch", id);
        if (token !== id || !changes) continue;
        emit(allListeners, changes, "local");
        emit(localListeners, changes);
      }
    } catch {
      // Disabling or replacing an extension revokes pending requests.
      if (token === id) token = null;
    }
  }
  function update() {
    if (hidden || !(allListeners.size || localListeners.size)) {
      stop();
    } else if (!token) {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      token = Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
      listen(token);
    }
  }
  function event(listeners) {
    return {
      addListener(listener) {
        if (typeof listener !== "function") throw new TypeError("Expected a listener function");
        listeners.add(listener);
        update();
      },
      removeListener(listener) {
        listeners.delete(listener);
        update();
      },
      hasListener: listener => listeners.has(listener),
      hasListeners: () => listeners.size > 0,
    };
  }
  addEventListener("pagehide", () => { hidden = true; update(); });
  addEventListener("pageshow", () => { hidden = false; update(); });

  const local = {
    onChanged: event(localListeners),
    QUOTA_BYTES: 10 * 1024 * 1024,
    get: (keys, cb) => request("get", keys, cb),
    getKeys: cb => request("getKeys", null, cb),
    getBytesInUse: (keys, cb) => request("getBytesInUse", keys, cb),
    set: (items, cb) => request("set", items, cb),
    remove: (keys, cb) => request("remove", keys, cb),
    clear: cb => request("clear", null, cb),
  };
  chrome.storage = (globalThis.browser ??= {}).storage = {local, onChanged: event(allListeners)};
})("__BOMBY_CHANNEL__");
