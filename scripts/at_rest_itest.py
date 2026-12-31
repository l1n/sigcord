#!/usr/bin/env python3
"""An account's files moved to encrypted ones on Android, for real, with a
made-up linked account and no network (docs/design/encryption-at-rest.md).

  at_rest_itest.py ACCOUNT NEW.apk [--old OLD.apk] [--big ACCOUNT] [PATH...]

ACCOUNT is a folder guild-presage's `a_made_up_account` made, laid out as the
phones' (SG_MADE_UP_PHONE=1); NEW.apk a build that encrypts, OLD.apk one that
doesn't, of the same package and key. An emulator only (2, or SG_EMU=1), as root, with
everything but adb cut off by its firewall before the app first starts: the
account's keys are made up, and must never be tried on Signal's servers.

PATHs, all by default, each from the account as it was: update, stops, keys,
disk, background, locked, big (needs --big). Pictures: build/out/itest-at-rest-*.png.
"""
import argparse, json, os, random, re, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / 'build/out'
# As ./dev itest: emulator 2, the agents' one, or SG_EMU=1.
SERIAL = 'emulator-5554' if os.environ.get('SG_EMU') == '1' else 'emulator-5556'
ADB = [os.environ.get('SG_ADB', 'adb'), '-s', SERIAL]
PIN = '4711'


def adb(*a, check=True, data=None, timeout=600):
    r = subprocess.run([*ADB, *a], capture_output=True, input=data, timeout=timeout)
    if check and r.returncode:
        raise SystemExit(f'✗ adb {" ".join(a)[:200]}: {(r.stderr or r.stdout).decode(errors="replace")[-400:]}')
    return r.stdout.decode(errors='replace').replace('\r', '')


def sh(cmd, check=True, timeout=600):
    return adb('shell', cmd, check=check, timeout=timeout)


def wait(what, f, secs=60, every=0.5):
    t = time.time()
    while True:
        r = f()
        if r:
            return r
        if time.time() - t > secs:
            shot('failed')
            raise SystemExit(f'✗ never: {what}\n{log()[-3000:]}')
        time.sleep(every)


def shot(name):
    OUT.mkdir(parents=True, exist_ok=True)
    png = subprocess.run([*ADB, 'exec-out', 'screencap', '-p'], capture_output=True).stdout
    (OUT / f'itest-at-rest-{name}.png').write_bytes(png)


def screen():
    return subprocess.run([ROOT / 'scripts/ui.sh', SERIAL, 'dump'], capture_output=True, text=True).stdout


def tap(regex):
    subprocess.run([ROOT / 'scripts/ui.sh', SERIAL, 'tap', regex], check=True, capture_output=True)


class App:
    def __init__(self, pkg):
        self.pkg = pkg
        self.data = f'/data/data/{pkg}'
        self.files = f'{self.data}/files/signal'

    def pid(self):
        return sh(f'pidof {self.pkg}', check=False).strip()

    def start(self, fresh=True):
        offline()
        if fresh:
            self.stop()
            sh(f'rm -rf {self.data}/no_backup/logs')
        self.launch()

    def launch(self):
        # As its icon does.
        sh(f'am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n {self.pkg}/org.signalguilds.signal_guilds.MainActivity', check=False)

    def stop(self):
        sh(f'am force-stop {self.pkg}')

    def kill(self):
        # As the system ends one short of memory: no goodbye.
        p = self.pid()
        if p:
            sh(f'kill -9 {p}', check=False)

    def put(self, account):
        """The account in the app's folder, as the app would have left it."""
        same_emulator()
        self.stop()
        sh(f'rm -rf {self.data}/files/signal {self.data}/no_backup/logs')
        sh('rm -rf /data/local/tmp/sg-acc')
        adb('push', '-q', str(account), '/data/local/tmp/sg-acc', timeout=3000)
        uid = sh(f'stat -c %u {self.data}').strip()
        sh(f'mkdir -p {self.data}/files && mv /data/local/tmp/sg-acc {self.files} && chown -R {uid}:{uid} {self.data}/files && chmod -R u+rwX,go-rwx {self.files} && restorecon -R {self.data}')

    def ls(self, args=''):
        return sh(f'cd {self.files} 2>/dev/null && find . -type f {args} | sort', check=False).split()

    def head(self, f):
        return bytes.fromhex(sh(f"xxd -p -l 32 {self.files}/{f} 2>/dev/null | tr -d '\\n'", check=False).strip() or '')

    def journal(self):
        try:
            return json.loads(sh(f'cat {self.files}/at-rest.json', check=False))
        except ValueError:
            return {}

    def state(self):
        """plain, encrypted or mixed, by the databases' first bytes."""
        db, msgs = self.head('presage.db'), self.head('guild/messages.redb')
        plain = [db.startswith(b'SQLite format 3'), msgs.startswith(b'redb')]
        return 'plain' if all(plain) else 'encrypted' if db and msgs and not any(plain) else f'mixed ({db[:8]!r}, {msgs[:8]!r})'


def log():
    if not APP:
        return ''
    return sh(f'cat {APP.data}/no_backup/logs/* 2>/dev/null', check=False)


def said(text):
    return [l for l in log().splitlines() if text in l]


BOOT = None


def same_emulator():
    """Still the one this run began on: another could have been started on
    its port meanwhile, with someone else's app and a network."""
    global BOOT
    now = sh('cat /proc/sys/kernel/random/boot_id').strip()
    BOOT = BOOT or now
    if now != BOOT:
        raise SystemExit('✗ this is another emulator than the run began on: nothing more is done to it')


def offline():
    """No way out but adb's own: checked, not assumed."""
    same_emulator()
    sh('cmd connectivity airplane-mode enable', check=False)
    for t in ('iptables', 'ip6tables'):
        sh(f'{t} -C OUTPUT ! -o lo -j DROP 2>/dev/null || {t} -I OUTPUT ! -o lo -j DROP')
    if sh('ping -c 1 -W 1 8.8.8.8 >/dev/null 2>&1 && echo out', check=False).strip():
        raise SystemExit('✗ the emulator still reaches the network: not starting an account on it')


def opened(secs=90):
    """How the account's files were opened, in core's words, once they are."""
    lines = wait("the account's files open", lambda: said("the account's files: "), secs)
    return lines[-1].split("the account's files: ")[1].strip()


def reads(text='Still here after the move', secs=90):
    """The made-up account's Note to Self, on the screen."""
    def there():
        on = screen()
        if text in on:
            return True
        if 'Note to Self' in on:
            tap('Note to Self')
        elif 'New Message' in on:  # its list hasn't met that chat yet
            tap('New Message')
        return False
    wait(f'"{text}"', there, secs, 2)


def ran_a_minute():
    time.sleep(66)


def moved():
    """Make the key in one run, move in the next."""
    APP.start()
    assert opened() == 'Waiting', log()[-2000:]
    ran_a_minute()
    j = APP.journal()
    assert j.get('key') and j['proven'], j
    assert APP.state() == 'plain'


def update():
    if ARGS.old:
        install(ARGS.old)
        APP.put(ARGS.account)
        APP.start()
        reads()
        shot('old-build')
        assert not APP.ls("-name 'at-rest*'") or not APP.journal(), 'the old build knows nothing of it'
        APP.stop()
        install(ARGS.new)
    else:
        APP.put(ARGS.account)
    # Its first minute, cut short.
    APP.start()
    how = opened()
    APP.kill()
    say('update', 'the new build, killed in its first minute', f'{how}; files {APP.state()}, no key ({APP.journal().get("key")})')
    assert APP.state() == 'plain' and not APP.journal().get('key')
    if ARGS.old:
        install(ARGS.old)
        APP.start()
        reads()
        say('update', 'the old build back (adb only; Android has no way back)', 'opens, the chat reads')
        APP.stop()
        install(ARGS.new)
    moved()
    APP.start()
    how = opened()
    assert how == 'Encrypted' and APP.state() == 'encrypted', (how, APP.state())
    reads()
    shot('moved')
    kept = APP.ls("-path './before-encryption/*'")
    say('update', 'the second start', f'moves it: {how}; the chat reads; {len(kept)} plain copies kept')
    ran_a_minute()
    assert APP.ls("-path './before-encryption/*'"), 'one good run keeps them'
    install(ARGS.new)  # the next update
    APP.start()
    assert opened() == 'Encrypted'
    reads()
    ran_a_minute()
    left = APP.ls("-path './before-encryption/*'")
    plain = sh(f"cd {APP.files} && grep -rl 'Still here after the move' . ; true").split()
    assert not left and not plain, (left, plain)
    say('update', 'the next update, a minute in', 'opens; the plain copies are gone, and no file holds the words')


def stops():
    """Killed at some moment of the move, again and again."""
    acc = ARGS.big or ARGS.account
    APP.put(acc)
    moved()
    APP.start()
    tries = []
    for i in range(6):
        wait('the move', lambda: APP.ls("-name '*.sigcord-*'") or APP.state() != 'plain' or said("the account's files: "), 60, 0.1)
        time.sleep(random.random() * (12 if ARGS.big else 0.4))
        APP.kill()
        j, st = APP.journal(), APP.state()
        tries.append(f'{st}, try {j.get("tries")}')
        if st == 'encrypted':
            break
        APP.start()
    how = opened(600)
    reads()
    say('stops', f'killed {len(tries)} times while moving', f'{"; ".join(tries)}. Then: {how}, the chat reads')
    if how != 'Encrypted':
        # Rested: a day later it's tried again.
        j = APP.journal()
        APP.stop()
        j['tried_at'] = 0
        put_journal(j)
        APP.start()
        how = opened(900)
        say('stops', 'a day later', f'{how}, {APP.state()}')
        reads()
    assert APP.state() == 'encrypted'


def put_journal(j):
    tmp = ROOT / 'build/at-rest-journal.json'
    tmp.write_text(json.dumps(j))
    adb('push', '-q', str(tmp), '/data/local/tmp/sg-j')
    sh(f'cat /data/local/tmp/sg-j > {APP.files}/at-rest.json')


def encrypted():
    """An account already moved, and closed."""
    APP.put(ARGS.account)
    moved()
    APP.start()
    assert opened() == 'Encrypted'
    reads()
    APP.stop()


def keys():
    encrypted()
    wrapped = sh(f'ls {APP.files}/keys').split()
    assert len(wrapped) == 1, wrapped
    k = f'{APP.files}/keys/{wrapped[0]}'
    # Forgets: gone, then back.
    sh(f'mv {k} /data/local/tmp/sg-k')
    APP.start()
    wait('the screen that says so', lambda: 'Link Again' in screen(), 60, 2)
    shot('key-gone')
    sh(f'cp -p /data/local/tmp/sg-k {k} && chown $(stat -c %u:%g {APP.files}) {k} && restorecon {k}')
    tap('Try Again')
    assert opened() == 'Encrypted'
    reads()
    say('keys', 'the key gone, then brought back', 'says so, offers Link Again; Try Again opens it')
    # Says no: something Keystore can't unwrap.
    APP.stop()
    sh(f"dd if=/dev/zero of={k} bs=1 seek=20 count=8 conv=notrunc 2>/dev/null")
    for i in range(3):
        APP.start()
        wait('the screen that says so', lambda: "Can't open your messages" in screen(), 60, 2)
    shot('key-damaged')
    s = screen()
    say('keys', 'one that Keystore refuses, three starts', 'Link Again ' + ('offered' if 'Link Again' in s else 'NOT offered'))
    # Given up on: what's locked is set aside, and it starts empty.
    tap('Link Again$')
    time.sleep(2)
    shot('link-again-asked')
    tap('Link Again$')
    wait('set aside', lambda: APP.ls("-path './locked-*'"), 60, 1)
    time.sleep(3)
    shot('linked-again')
    aside = APP.ls("-path './locked-*'")
    say('keys', 'Link Again', f'{len(aside)} files set aside, {"presage.db there" if any(a.endswith("presage.db") for a in aside) else "NO presage.db"}; the link screen')


def fill(mb):
    """All but this many MB, as the app sees it: root has some to itself."""
    uid = sh(f'stat -c %u {APP.data}').strip()
    free = lambda: int(sh(f"su {uid} df -k /data | tail -1 | awk '{{print $4}}'"))
    for n in range(20):
        more = free() - mb * 1024
        if more < 4096:
            break
        sh(f'fallocate -l {more}K /data/local/tmp/sg-fill{n}', check=False)
    print(f'  ({free() // 1024} MB left for the app)', flush=True)


def disk():
    APP.put(ARGS.big or ARGS.account)
    moved()
    APP.stop()
    # Too little for both copies. Not none at all: then SQLite can't open
    # even a plain database (its -shm has no room), as it never could.
    fill(150)
    try:
        APP.start()
        how = opened(120)
        assert how.startswith('NoRoom') and APP.state() == 'plain', (how, APP.state())
        reads()
        say('disk', 'no room for both copies', f'{how}: opens as it is')
    finally:
        sh('rm -f /data/local/tmp/sg-fill*')
    if ARGS.big:
        APP.start()
        wait('the move', lambda: APP.ls("-name '*.sigcord-sealing'"), 60, 0.2)
        fill(20)
        try:
            how = opened(600)
            left = APP.ls("-name '*.sigcord-*'")
            say('disk', 'filled up during the move', f'{how[:120]}: files {APP.state()}, left over {left}')
            assert APP.state() == 'plain'
        finally:
            sh('rm -f /data/local/tmp/sg-fill*')
        reads()
    APP.start()
    how = opened(900)
    assert how == 'Encrypted', how
    reads()
    say('disk', 'with room again', how)


def background():
    """No window: Android starts the service that stays connected, which
    opens the account."""
    encrypted()
    APP.start()
    reads()
    svc = f'{APP.pkg}/org.signalguilds.signal_guilds.StayConnectedService'
    up = lambda: 'isForeground=true' in sh(f'dumpsys activity services {svc}', check=False)
    wait('Stay connected', up, 60, 1)
    for what, how_it_ends in (('killed for memory, started again by Android', APP.kill), ('updated with no window open', lambda: install(ARGS.new))):
        sh('input keyevent HOME')
        time.sleep(2)
        sh(f'rm -rf {APP.data}/no_backup/logs')
        was = APP.pid()
        offline()
        how_it_ends()
        how = opened(120)
        wait('Stay connected', up, 60, 1)
        top = sh('dumpsys activity activities | grep -m1 ResumedActivity', check=False)
        assert APP.pid() and APP.pid() != was, 'another process'
        assert how == 'Encrypted' and APP.pkg not in top, (how, top)
        say('background', what, f'{how}, with nothing of ours in front')


def root():
    """adbd as root: it starts anew for that, in its own time."""
    adb('root', check=False)
    wait(f'root on {SERIAL}', lambda: sh('id -u', check=False).strip() == '0', 60, 1)


def booted():
    adb('wait-for-device', timeout=300)
    wait('Android up', lambda: sh('getprop sys.boot_completed', check=False).strip() == '1', 300, 2)
    root()


def locked():
    """A phone restarted, and not unlocked yet."""
    encrypted()
    sh(f'locksettings set-pin {PIN}')
    try:
        same_emulator()
        adb('reboot')
        time.sleep(15)
        booted()
        global BOOT
        BOOT = None  # our own restart
        offline()
        time.sleep(10)
        assert not APP.pid(), 'nothing of ours runs before the first unlock'
        inside = sh(f'ls {APP.data}/files/signal 2>&1', check=False)
        APP.launch()
        time.sleep(3)
        ran = APP.pid()
        say('locked', 'restarted, still locked', f'nothing runs, even asked to{" (it RAN)" if ran else ""}; its folder: {inside.strip()[:60] or "empty"}')
        for k in ('KEYCODE_WAKEUP', 'KEYCODE_MENU'):
            sh(f'input keyevent {k}')
        time.sleep(2)
        sh('input swipe 540 1800 540 300 300')
        time.sleep(1)
        sh(f'input text {PIN}')
        sh('input keyevent ENTER')
        wait('unlocked', lambda: 'RUNNING_UNLOCKED' in sh('dumpsys user', check=False), 60, 1)
        APP.start(fresh=False)
        how = opened(120)
        reads()
        say('locked', 'unlocked', f'{how}, the chat reads')
        assert how == 'Encrypted'
    finally:
        sh(f'locksettings clear --old {PIN}', check=False)


def big():
    if not ARGS.big:
        return
    APP.put(ARGS.big)
    size = sh(f'du -sm {APP.files}').split()[0]
    moved()
    mem = []
    t = time.time()
    APP.start()
    time.sleep(3)
    shot('moving')
    while not said("the account's files: "):
        m = re.search(r'TOTAL PSS: +(\d+)', sh(f'dumpsys meminfo {APP.pkg}', check=False))
        if m:
            mem.append(int(m[1]) // 1024)
        if len(mem) == 5:
            shot('moving-later')
        time.sleep(2)
        assert time.time() - t < 1800, 'half an hour'
    took = time.time() - t
    how = opened()
    reads()
    say('big', f'{size} MB', f'{how} after {took:.0f} s; memory at most {max(mem or [0])} MB')
    assert how == 'Encrypted'


APP = None
RESULTS = []


def say(path, what, how):
    RESULTS.append((path, what, how))
    print(f'✓ {path}: {what}: {how}', flush=True)


def install(apk):
    same_emulator()
    out = adb('install', '-r', '-d', '-g', str(apk), check=False)
    if 'Success' not in out:
        raise SystemExit(f'✗ {apk} does not install: {out}')


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('account'), p.add_argument('new'), p.add_argument('--old'), p.add_argument('--big')
    p.add_argument('paths', nargs='*')
    ARGS = p.parse_intermixed_args()
    root()
    same_emulator()
    before = {k: sh(f'settings get global {k}').strip() for k in ('heads_up_notifications_enabled', 'airplane_mode_on')}
    sh('settings put global heads_up_notifications_enabled 0')
    badge = subprocess.run([sorted(Path(os.environ['ANDROID_HOME'], 'build-tools').iterdir())[-1] / 'aapt', 'dump', 'badging', ARGS.new], capture_output=True, text=True).stdout
    APP = App(re.search(r"package: name='([^']+)'", badge)[1])
    try:
        offline()
        install(ARGS.new)
        every = {'update': update, 'keys': keys, 'background': background, 'locked': locked, 'stops': stops, 'disk': disk, 'big': big}
        for name in ARGS.paths or every:
            print(f'… {name}', flush=True)
            every[name]()
    finally:
        # The emulator as it was, and the account off it before the network's back.
        same_emulator()
        adb('uninstall', APP.pkg, check=False)
        if APP.pkg in sh('pm list packages').replace('package:', '').split():
            raise SystemExit('✗ the account is still on the emulator: its network stays cut')
        sh('rm -rf /data/local/tmp/sg-*')
        for t in ('iptables', 'ip6tables'):
            sh(f'{t} -D OUTPUT ! -o lo -j DROP', check=False)
        sh(f"cmd connectivity airplane-mode {'enable' if before['airplane_mode_on'] == '1' else 'disable'}", check=False)
        was = before['heads_up_notifications_enabled']
        sh('settings delete global heads_up_notifications_enabled' if was == 'null' else f'settings put global heads_up_notifications_enabled {was}')
