// For isolated content scripts and local popups only. No browser process,
// page history, or network access is provided through these functions.
((snapshot) => {
  const chrome = globalThis.chrome ??= {};
  if (chrome.runtime?.getManifest) return;
  const browser = globalThis.browser ??= {};
  const data = JSON.parse(snapshot);
  const runtime = chrome.runtime ??= {};
  runtime.id = data.id;
  runtime.getManifest = () => JSON.parse(snapshot).manifest;
  const messages = new Map(Object.entries(data.messages)
    .map(([name, value]) => [name.toLowerCase(), value]));
  const language = navigator.language || 'en';
  const builtins = new Map([
    ['@@extension_id', data.id],
    ['@@ui_locale', language.replaceAll('-', '_')],
  ]);
  const i18n = {
    getUILanguage: () => language,
    getAcceptLanguages(callback) {
      const result = Array.from(navigator.languages);
      if (typeof callback === 'function') queueMicrotask(() => callback(result));
      else return Promise.resolve(result);
    },
    getMessage(name, substitutions = []) {
      if (typeof name !== "string" || (Array.isArray(substitutions) && substitutions.length > 9)) return undefined;
      const key = name.toLowerCase();
      if (builtins.has(key)) return builtins.get(key);
      const entry = messages.get(key);
      if (typeof entry?.message !== 'string') return '';
      const args = Array.isArray(substitutions) ? substitutions : [substitutions];
      const fields = new Map(Object.entries(entry.placeholders ?? {})
        .map(([field, value]) => [field.toLowerCase(), value?.content]));
      const sub = (text) => String(text).replace(/\$(\$|[1-9])/g,
        (_, index) => index === '$' ? '$' : String(args[+index - 1] ?? ''));
      return entry.message.replace(/\$(\$|[1-9]|[a-z0-9_]+\$)/gi, (whole, token) => {
        if (token === '$' || token.length === 1) return sub(whole);
        return sub(fields.get(token.slice(0, -1).toLowerCase()) ?? '');
      });
    }
  };
  browser.runtime = runtime;
  chrome.i18n = browser.i18n = i18n;
})(__BOMBY_METADATA__);
