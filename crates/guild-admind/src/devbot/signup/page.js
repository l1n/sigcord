// A sign-up's own page (web.rs) while it can still change: keeps itself
// current without a reload, and offers one notification for when it's done
// (docs/design/ios-signup.md, Told when it's ready). Every word is in the
// page, hidden until it applies; nothing here is needed to get the app.
'use strict';
(() => {
  const now = document.getElementById('now');
  const { page } = now.dataset;
  const tell = document.getElementById('tell');

  // --- keeping current: this same page, fetched again ---------------------

  const refresh = async () => {
    try {
      const r = await fetch(page, { cache: 'no-store' });
      if (r.status === 404) return location.reload();
      if (!r.ok) return;
      const next = new DOMParser().parseFromString(await r.text(), 'text/html');
      const what = next.getElementById('now');
      if (!what) return;
      if (what.innerHTML !== now.innerHTML) {
        now.replaceChildren(...what.childNodes);
        document.title = next.title;
      }
      if (!what.dataset.page) {
        // Done: nothing more to wait for, or to ask.
        if (tell) tell.remove();
        clearInterval(timer);
        document.removeEventListener('visibilitychange', seen);
      }
    } catch {
      // Offline, or the server's restarting: the page stays, and tries again.
    }
  };
  const seen = () => { if (document.visibilityState === 'visible') refresh(); };
  const timer = setInterval(refresh, 60000);
  document.addEventListener('visibilitychange', seen);

  // --- one notification -----------------------------------------------------

  if (!tell) return;
  const { worker, key } = tell.dataset;
  const button = tell.querySelector('button');

  // The parts of the block that apply; none hides it.
  const say = (which) => {
    for (const e of tell.querySelectorAll('[data-say]')) e.hidden = !e.dataset.say.split(' ').includes(which);
    tell.hidden = !which;
  };

  // Android's Chrome may offer to install a page with a manifest: that's
  // only for iPhones, where it's the way to notifications.
  addEventListener('beforeinstallprompt', (e) => e.preventDefault());

  // Safari on an iPhone or iPad, 16.4 or later, not another app's browser:
  // those add to the end of its name. iPads call themselves Macs.
  const ua = navigator.userAgent;
  const v = /Version\/(\d+)\.(\d+)[\d.]*(?: Mobile\/\w+)? Safari\/[\d.]+$/.exec(ua);
  const phone = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);

  if (!('serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window)) {
    if (phone && v && !navigator.standalone && (+v[1] > 16 || (+v[1] === 16 && +v[2] >= 4))) say('home');
    return;
  }

  const text = (bytes) => btoa(String.fromCharCode(...new Uint8Array(bytes))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  const bytes = (b64) => Uint8Array.from(atob(b64.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));
  // A subscription is tied to the server's key: one made with another is no use.
  const ours = (sub) => !!sub && !!sub.options && !!sub.options.applicationServerKey && text(sub.options.applicationServerKey) === key;

  const keep = async (sub) => {
    const r = await fetch(page + '/tell', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ endpoint: sub.endpoint }),
    });
    if (!r.ok) throw new Error('not kept');
    // Done meanwhile: the page says so itself.
    if (!(await r.json()).kept) return refresh();
    say('on');
  };

  const ask = async () => {
    button.disabled = true;
    try {
      // First thing in the tap: Safari lets a page ask only then.
      const may = await Notification.requestPermission();
      if (may !== 'granted') return say(may === 'denied' ? 'blocked' : 'ask');
      await navigator.serviceWorker.register(worker, { scope: page, updateViaCache: 'none' });
      const { pushManager } = await navigator.serviceWorker.ready;
      let sub = await pushManager.getSubscription();
      if (sub && !ours(sub)) {
        await sub.unsubscribe();
        sub = null;
      }
      await keep(sub || (await pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes(key) })));
    } catch {
      say('failed');
    } finally {
      button.disabled = false;
    }
  };

  // Asked before on this device: make sure the server still has it.
  const again = async () => {
    const reg = await navigator.serviceWorker.getRegistration(page);
    const sub = reg && (await reg.pushManager.getSubscription());
    if (!ours(sub)) return false;
    await keep(sub);
    return true;
  };

  // The worker, when it has told: the page may show it at once.
  navigator.serviceWorker.addEventListener('message', refresh);
  navigator.serviceWorker.startMessages();
  button.addEventListener('click', ask);
  if (Notification.permission === 'denied') return;
  if (Notification.permission !== 'granted') return say('ask');
  again().then((on) => on || say('ask'), () => say('ask'));
})();
