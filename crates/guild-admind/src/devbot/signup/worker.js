// A sign-up page's service worker (web.rs): shows the one notification its
// server sends when that sign-up is done, and opens the page from it. Its
// scope is that one page, so each sign-up has its own. The push carries
// nothing: the words are here, and the server says which apply.
'use strict';
const page = self.registration.scope;
const WORDS = {
  ready: ['sigcord is ready to install', "Open your sign-up's page to install it."],
  refused: ["sigcord can't be installed on your iPhone", "Apple refused to register it. Your sign-up's page says more."],
};
// If the server can't be asked: a push must always show something.
const NEWS = ["There's news of your sigcord sign-up", 'Open its page to see it.'];
const ASK_MS = 5000;

const state = async () => {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), ASK_MS);
  try {
    const r = await fetch(page + '/state', { cache: 'no-store', signal: stop.signal });
    return r.ok ? (await r.json()).state : '';
  } catch {
    return '';
  } finally {
    clearTimeout(timer);
  }
};
const windows = async () => (await self.clients.matchAll({ type: 'window', includeUncontrolled: true })).filter((c) => c.url.split(/[?#]/)[0] === page);

self.addEventListener('install', () => self.skipWaiting());

self.addEventListener('push', (event) => {
  event.waitUntil((async () => {
    const [title, body] = WORDS[await state()] || NEWS;
    // The tag: a second push of the same news replaces the first.
    await self.registration.showNotification(title, { body, tag: page, icon: new URL('icon.png', self.location).href });
    for (const w of await windows()) w.postMessage('news');
  })());
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  event.waitUntil((async () => {
    const [open] = await windows();
    await (open ? open.focus() : self.clients.openWindow(page));
    // Told: the browser needn't keep the subscription either.
    const sub = await self.registration.pushManager.getSubscription();
    if (sub) await sub.unsubscribe();
  })());
});
