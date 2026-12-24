// page.js and worker.js against stand-in browsers (told.rs runs this in jsc).
const PAGE = 'https://example.org/su/s/' + 'a'.repeat(64);
const same = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(`${what}: got ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
const settle = () => { for (let i = 0; i < 20; i++) drainMicrotasks(); };

// --- the worker --------------------------------------------------------------

function worker(answer, open = []) {
  const on = {}, shown = [], did = [];
  const self = {
    registration: { scope: PAGE, showNotification: async (title, o) => { shown.push([title, o.tag]); }, pushManager: { getSubscription: async () => ({ unsubscribe: async () => { did.push('unsubscribed'); } }) } },
    location: 'https://example.org/su/worker.js',
    clients: { matchAll: async () => open, openWindow: async (u) => { did.push(u); } },
    addEventListener: (k, f) => { on[k] = f; }, skipWaiting() {},
  };
  class AbortController { signal = 0; abort() {} }
  class URL { constructor(a) { this.href = a; } }
  new Function('self', 'fetch', 'setTimeout', 'clearTimeout', 'AbortController', 'URL', WORKER_JS)(self, answer, () => 0, () => {}, AbortController, URL);
  const fire = (k) => { let p; on[k]({ waitUntil: (x) => { p = x; }, notification: { close() { did.push('closed'); } } }); p.catch((e) => { did.push('threw ' + e); }); settle(); };
  return { fire, shown, did };
}
const says = (state) => async (u) => { same(u, PAGE + '/state', 'asks its own page'); return { ok: true, json: async () => ({ state }) }; };
for (const [answer, title] of [
  [says('ready'), 'sigcord is ready to install'],
  [says('refused'), "sigcord can't be installed on your iPhone"],
  [says('building'), "There's news of your sigcord sign-up"],
  [async () => ({ ok: false }), "There's news of your sigcord sign-up"],
  [async () => { throw new Error('offline'); }, "There's news of your sigcord sign-up"],
]) {
  const w = worker(answer);
  w.fire('push');
  same(w.shown, [[title, PAGE]], 'always one notification');
}
{
  const w = worker(says('ready'));
  w.fire('notificationclick');
  same(w.did, ['closed', PAGE, 'unsubscribed'], 'a click opens the page');
  const did = [];
  const tab = (url) => ({ url, focus: async () => did.push('focus ' + url), postMessage: (m) => did.push(m + ' ' + url) });
  const w2 = worker(says('ready'), [tab('https://example.org/su/s/other'), tab(PAGE)]);
  w2.fire('push');
  w2.fire('notificationclick');
  same(did, ['news ' + PAGE, 'focus ' + PAGE], 'only its own page');
}

// --- the page ----------------------------------------------------------------

const KEY = btoa('\u0004key').replace(/=+$/, '');
function browser({ ua = 'Firefox', touch = 0, standalone, push = true, permission = 'default', answer = 'granted', sub = null, kept = true, fresh = null, broken = false }) {
  const did = [], on = {};
  const el = (which) => ({ dataset: { say: which }, hidden: true });
  const parts = ['ask', 'on', 'blocked', 'failed', 'home', 'ask failed'].map(el);
  const button = { addEventListener: (k, f) => { on.tap = f; } };
  const now = { dataset: { page: PAGE }, innerHTML: 'old', replaceChildren: (x) => { now.innerHTML = x; } };
  const tell = { dataset: { worker: 'W', key: KEY }, hidden: true, querySelector: () => button, querySelectorAll: () => parts, remove: () => did.push('offer gone') };
  const document = { title: 'old', visibilityState: 'visible', getElementById: (i) => (i === 'now' ? now : tell), addEventListener: (k, f) => { on[k] = f; }, removeEventListener: () => {} };
  const mine = () => ({ endpoint: 'E', options: { applicationServerKey: Uint8Array.from(atob(KEY), (c) => c.charCodeAt(0)).buffer }, unsubscribe: async () => did.push('unsubscribed') });
  let has = sub === 'ours' ? mine() : sub && { ...mine(), options: { applicationServerKey: new Uint8Array([1]).buffer } };
  const pushManager = { getSubscription: async () => has, subscribe: async (o) => { same([o.userVisibleOnly, o.applicationServerKey.length], [true, 4], 'subscribes with our key'); did.push('subscribed'); return mine(); } };
  const navigator = { userAgent: ua, maxTouchPoints: touch, standalone };
  const window = {};
  const Notification = { permission, requestPermission: async () => { did.push('asked'); return answer; } };
  if (push) {
    window.PushManager = window.Notification = 1;
    navigator.serviceWorker = { register: async (w, o) => { if (broken) throw new Error('no'); same([w, o.scope], ['W', PAGE], 'its own scope'); }, ready: Promise.resolve({ pushManager }), getRegistration: async () => (has ? { pushManager } : undefined), addEventListener: (k, f) => { on.message = f; }, startMessages() {} };
  }
  const fetch = async (u, o) => {
    if (o.method) { same([u, o.body], [PAGE + '/tell', '{"endpoint":"E"}'], 'sends the endpoint only'); did.push('sent'); return { ok: true, json: async () => ({ kept }) }; }
    if (!fresh) throw new Error('offline');
    return fresh;
  };
  class DOMParser { parseFromString() { return { title: 'new', getElementById: () => ({ innerHTML: 'new', childNodes: ['new'], dataset: fresh.done ? {} : { page: PAGE } }) }; } }
  new Function('document', 'navigator', 'window', 'Notification', 'fetch', 'DOMParser', 'setInterval', 'clearInterval', 'addEventListener', 'location', PAGE_JS)(
    document, navigator, window, Notification, fetch, DOMParser, () => 1, () => did.push('stopped'), () => {}, { reload: () => did.push('reload') });
  settle();
  const shows = () => (tell.hidden ? null : parts.filter((p) => !p.hidden).map((p) => p.dataset.say).join().replace('ask,ask failed', 'ask'));
  return { did, on, now, document, shows, tap: () => { on.tap(); settle(); } };
}
const IPHONE = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) ';
for (const [what, o, want] of [
  ['a browser with push', {}, 'ask'],
  ['blocked before', { permission: 'denied' }, null],
  ['nothing at all', { push: false }, null],
  ['Safari on an iPhone', { push: false, ua: IPHONE + 'Version/26.0 Mobile/15E148 Safari/604.1' }, 'home'],
  ['iOS 16.4', { push: false, ua: IPHONE + 'Version/16.4 Mobile/15E148 Safari/604.1' }, 'home'],
  ['iOS 16.3', { push: false, ua: IPHONE + 'Version/16.3.1 Mobile/15E148 Safari/604.1' }, null],
  ['an iPad as a Mac', { push: false, touch: 5, ua: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15' }, 'home'],
  ['an app\'s own browser', { push: false, ua: IPHONE + 'Mobile/15E148' }, null],
  ['another app\'s, named last', { push: false, ua: IPHONE + 'Version/17.0 Mobile/15E148 Safari/604.1 SomeApp/1' }, null],
  ['Chrome on an iPhone', { push: false, ua: IPHONE + 'CriOS/140.0 Mobile/15E148 Safari/604.1' }, null],
  ['the Home Screen without push', { push: false, standalone: true, ua: IPHONE + 'Version/26.0 Mobile/15E148 Safari/604.1' }, null],
  ['asked before', { permission: 'granted', sub: 'ours' }, 'on'],
  ['allowed, not asked', { permission: 'granted' }, 'ask'],
  ['asked with another key', { permission: 'granted', sub: 'other' }, 'ask'],
]) same(browser(o).shows(), want, what);
for (const [what, o, did, shows] of [
  ['allowed', {}, ['asked', 'subscribed', 'sent'], 'on'],
  ['no push service', { broken: true }, ['asked'], 'failed,ask failed'],
  ['said no', { answer: 'denied' }, ['asked'], 'blocked'],
  ['waved away', { answer: 'default' }, ['asked'], 'ask'],
  ['another key', { sub: 'other' }, ['asked', 'unsubscribed', 'subscribed', 'sent'], 'on'],
  ['done meanwhile', { kept: false, fresh: { ok: true, status: 200, done: true, text: async () => '' } }, ['asked', 'subscribed', 'sent', 'offer gone', 'stopped'], 'ask'],
]) {
  const b = browser(o);
  same(b.did, [], 'nothing asked before the tap');
  b.tap();
  same([b.did, b.shows()], [did, shows], what);
}
for (const [what, fresh, html, did] of [
  ['still going', { ok: true, status: 200, text: async () => '' }, 'new', []],
  ['done', { ok: true, status: 200, done: true, text: async () => '' }, 'new', ['offer gone', 'stopped']],
  ['the server restarting', { ok: false, status: 502 }, 'old', []],
  ['offline', null, 'old', []],
  ['gone', { ok: false, status: 404 }, 'old', ['reload']],
]) {
  const b = browser({ fresh });
  b.on.visibilitychange();
  settle();
  same([b.now.innerHTML, b.document.title, b.did], [html, html, did], what);
}
print('all passed');
