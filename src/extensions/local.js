// Installed only for an enabled extension in its isolated script world or
// in a dedicated local popup with no page navigation. Each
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

  const local = {
    QUOTA_BYTES: 10 * 1024 * 1024,
    get: (keys, cb) => request("get", keys, cb),
    getKeys: cb => request("getKeys", null, cb),
    getBytesInUse: (keys, cb) => request("getBytesInUse", keys, cb),
    set: (items, cb) => request("set", items, cb),
    remove: (keys, cb) => request("remove", keys, cb),
    clear: cb => request("clear", null, cb),
  };
  chrome.storage = {local};
  (globalThis.browser ??= {}).storage = {local};
})("__BOMBY_CHANNEL__");
