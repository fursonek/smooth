// Private compositor fixture. This module is never included in a package.
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import GdkPixbuf from 'gi://GdkPixbuf';
import Shell from 'gi://Shell';
import St from 'gi://St';
import Meta from 'gi://Meta';
import Clutter from 'gi://Clutter';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { getSystemSource, Notification } from 'resource:///org/gnome/shell/ui/messageTray.js';
import { hop, magnify } from './touch.js';
const sleep = (ms) =>
    new Promise((resolve) =>
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            resolve();
            return GLib.SOURCE_REMOVE;
        }),
    );
const directory = GLib.getenv('SMOOTH_RENDER');
const home = GLib.getenv('SMOOTH_HOME');
const get = (f) => new TextDecoder().decode(GLib.file_get_contents(f)[1]);
const config = home + '/config.toml';
const assert = (ok, msg) => {
    if (!ok) throw new Error('Smooth test: ' + msg);
};
const rect = (x, y, w, h) => [x, y, w, h].map(Math.round);
function clips(shell) {
    const cb = St.Clipboard.get_default();
    cb.set_text(St.ClipboardType.CLIPBOARD, 'Meet at the library on Thursday');
    shell.send([
        { op: 'clip', text: '#DD5296' },
        { op: 'clip', text: 'https://example.org/' },
        { op: 'clip', files: Array.from({ length: 557 }, (_, i) => '/tmp/Report ' + i + '.odt') },
    ]);
}
function media(shell) {
    const app = 'org.gnome.Calculator.desktop';
    shell.send({
        op: 'state',
        cover: 'file:///usr/share/backgrounds/iryge-Anomaly.png',
        players: [{ app, key: 1, playing: true, can_play_pause: true, can_next: true, can_prev: true }],
        track: {
            app,
            playing: true,
            title: 'An evening across the city, along the river and past the old bridge',
            artist: 'Local player test',
            position: 56,
            duration: 226,
            can_prev: true,
            can_next: true,
            can_seek: true,
            sources: 1,
        },
    });
}
async function save(name, area = null) {
    const stream = Gio.File.new_for_path(directory + '/' + name + '.png').replace(
        null,
        false,
        Gio.FileCreateFlags.REPLACE_DESTINATION,
        null,
    );
    const screenshot = new Shell.Screenshot();
    if (area) await screenshot.screenshot_area(...area, stream);
    else await screenshot.screenshot(false, stream);
    stream.close(null);
}
// Check the rasterized ink against its circle, independently of font advances.
function checkQuickIcons(view, marginX, marginY) {
    const image = GdkPixbuf.Pixbuf.new_from_file(directory + '/detail-quick-icons.png');
    const pixels = image.get_pixels();
    const green = (x, y) => pixels[y * image.rowstride + x * image.n_channels + 1];
    const badges = view.layer.content.ops.filter(
        ([op, r, radius]) => op === 'fill' && r[2] === r[3] && radius === r[2] / 2,
    );
    assert(badges.length === 4, 'expected four Quick Settings badges');
    for (const [, [x, y], radius] of badges) {
        const cx = marginX + x + radius,
            cy = marginY + y + radius;
        const bg = green(Math.floor(cx), Math.floor(cy - radius * 0.8));
        const xs = [],
            ys = [];
        for (let j = Math.floor(cy - radius); j < cy + radius; j++)
            for (let i = Math.floor(cx - radius); i < cx + radius; i++) {
                if (Math.hypot(i + 0.5 - cx, j + 0.5 - cy) > radius * 0.85) continue;
                if (Math.abs(green(i, j) - bg) < 48) continue;
                xs.push(i + 0.5);
                ys.push(j + 0.5);
            }
        const dx = (Math.min(...xs) + Math.max(...xs)) / 2 - cx;
        const dy = (Math.min(...ys) + Math.max(...ys)) / 2 - cy;
        console.log('Badge offset', dx, dy);
        assert(Math.abs(dx) <= 1 && Math.abs(dy) <= 1, 'off-center Quick Settings icon');
    }
}
async function mixedDpi() {
    const name = 'org.gnome.Mutter.DisplayConfig';
    const call = (method, args = null) =>
        new Promise((resolve, reject) => {
            Gio.DBus.session.call(
                name,
                '/org/gnome/Mutter/DisplayConfig',
                name,
                method,
                args,
                null,
                0,
                6000,
                null,
                (bus, res) => {
                    try {
                        resolve(bus.call_finish(res).recursiveUnpack());
                    } catch (e) {
                        reject(e);
                    }
                },
            );
        });
    const [serial, physical] = await call('GetCurrentState');
    let right = 0;
    const logical = physical.map(([[connector], modes], i) => {
        const mode = modes.find((m) => m.at(-1)['is-current']) ?? modes[0];
        const scale = mode[5].includes(2) && mode[1] >= 2560 ? 2 : 1;
        const x = right;
        right += mode[1] / scale;
        return [x, 0, scale, 0, i === 0, [[connector, mode[0], {}]]];
    });
    await call(
        'ApplyMonitorsConfig',
        new GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})', [serial, 1, logical, {}]),
    );
    await sleep(1200);
    console.log(
        'Monitor test',
        JSON.stringify(
            Main.layoutManager.monitors.map((m) => [
                m.width,
                m.height,
                global.display.get_monitor_scale(m.index),
            ]),
        ),
    );
}
async function exercise(shell) {
    await sleep(1250);
    Main.overview.hide();
    await sleep(860);
    if (GLib.getenv('SMOOTH_EXTRA_MONITOR')) await mixedDpi();
    if (GLib.getenv('SMOOTH_WINDOWS')) {
        const launcher = new Gio.SubprocessLauncher({ flags: Gio.SubprocessFlags.NONE });
        launcher.setenv('WAYLAND_DISPLAY', 'smooth-test', true);
        launcher.setenv('GDK_BACKEND', 'wayland', true);
        launcher.spawnv(['gnome-calculator']);
        launcher.spawnv(['gnome-clocks']);
        await sleep(2100);
        shell.windowList();
        assert(shell.windows.size >= 2, 'windows did not map');
        const first = [...shell.windows.values()][0];
        first.move_frame(true, 825, 690);
        await sleep(550);
    }
    const original = get(config);
    const density = GLib.getenv('SMOOTH_SIZE');
    const showcase = GLib.getenv('SMOOTH_SHOWCASE');
    function configure(options) {
        let text = original.replace(/updates = true/, 'updates = false');
        if (showcase)
            options = {
                accent: '#e43d6a',
                order: ['disk', 'memory', 'cpu', 'apps', 'pill', 'status', 'ai'],
                theme: 'dark',
                ...options,
            };
        if (density) options = { size: density, ...options };
        for (const [key, v] of Object.entries(options))
            text = text.replace(
                new RegExp('^' + key + ' = (?:\\[[^\\]]*\\]|[^\\n]+)', 'm'),
                key + ' = ' + JSON.stringify(v),
            );
        GLib.file_set_contents(config, text);
        shell.send({ op: 'reload' });
    }
    if (density || showcase) {
        configure({});
        await sleep(850);
    }
    const first = () => [...shell.windows.values()][0];
    const app = () => shell.tracker.get_window_app(first()).get_id();
    const send = (...args) => shell.send(args);
    const open = (key) => ({ op: 'open', key });
    const close = { op: 'close' };
    const views = () => [...shell.planes.get(Main.layoutManager.primaryIndex).views.values()];
    const island = (name) => views().find((v) => v.slot === name);
    const homePanel = () => send(close, open('home'));
    const details = [];
    const preload = async () => {
        clips(shell);
        await sleep(120);
        const stream = Gio.MemoryOutputStream.new_resizable();
        await new Shell.Screenshot().screenshot_area(500, 210, 690, 380, stream);
        stream.close(null);
        const bytes = stream.steal_as_bytes();
        St.Clipboard.get_default().set_content(St.ClipboardType.CLIPBOARD, 'image/png', bytes);
        await sleep(400);
        return GLib.base64_encode(bytes.get_data());
    };
    let picture;
    for (const view of GLib.getenv('SMOOTH_CASES').split(' ')) {
        assert(/^[a-z0-9-]+$/.test(view), 'case name');
        console.log('Rendering', view);
        let delay = 790;
        const monitor = Main.layoutManager.primaryIndex;
        switch (view) {
            case 'home-hover':
            case 'settings-input':
            case 'dock': {
                // Exercise the same focus and key grabs as a managed replacement.
                shell.trial = false;
                shell.keys.configure(shell.data);
                const w = first();
                if (w) {
                    w.move_frame(true, 12, 70);
                    Main.activateWindow(w);
                    await sleep(280);
                }
                const seat = global.stage.get_context().get_backend().get_default_seat();
                const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
                const move = async (x, y) => {
                    pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
                    await sleep(120);
                };
                const click = async (x, y, btn = 1) => {
                    await move(x, y);
                    pointer.notify_button(GLib.get_monotonic_time(), btn, Clutter.ButtonState.PRESSED);
                    await sleep(50);
                    pointer.notify_button(GLib.get_monotonic_time(), btn, Clutter.ButtonState.RELEASED);
                    await sleep(350);
                };
                const p = shell.planes.get(monitor);
                await move(40, 140);
                const order = ['disk', 'memory', 'cpu', 'apps', 'pill', 'status', 'ai'];
                configure({ order, hide: 'always' });
                await sleep(1200);
                if (view === 'home-hover') {
                    send({ op: 'clip', text: 'Test Home row' });
                    await sleep(240);
                    const [x, y, width, height] = island('Pill').current;
                    await move(x + width / 2, 1079);
                    await sleep(690);
                    await click(x + width / 2, y + height / 2);
                    await sleep(460);
                    const home = island('Pill');
                    assert(shell.data.panel === 'Home', 'greeting did not open Home');
                    const find = (a) =>
                        a.smooth?.s.label?.includes('Test Home row')
                            ? a
                            : a.get_children().map(find).find(Boolean);
                    const row = find(home.surface);
                    assert(row, 'missing Home stash row');
                    const [rx, ry] = row.get_transformed_position();
                    const [cx, cy] = [rx + row.width / 2, ry + row.height / 2];
                    const focus = global.stage.get_key_focus();
                    for (let py = y; py > cy; py -= 85) await move(cx, py);
                    await move(cx, cy);
                    await sleep(800);
                    assert(shell.data.panel === 'Home', 'moving over Stash dismissed Home');
                    const placed = !!shell.exporter.bridge?.placed;
                    console.log(
                        'Home hover',
                        shell.data.panel,
                        'drag ready',
                        placed,
                        'focus',
                        shell.keys.ownsFocus(),
                    );
                    assert(placed === shell.metadata.version >= 11, 'unexpected Home drag readiness');
                    assert(focus && focus === global.stage.get_key_focus(), 'hover stole keyboard focus');
                    await move(cx, home.current[1] + 27);
                    await sleep(470);
                    assert(shell.data.panel === 'Home', 'moving to header dismissed Home');
                    await move(cx, 1);
                    await sleep(480);
                    assert(shell.data.panel === 'Home', 'pointer exit dismissed Home');
                    await click(w ? 80 : 1840, 166);
                    assert(!shell.data.panel && p.edge.hidden, 'outside click after Home hover');
                    break;
                }
                if (view === 'settings-input') {
                    const find = (a, label) => {
                        const spot = a.smooth?.s;
                        if (spot && [spot.tip, spot.label].includes(label)) return a;
                        for (const child of a.get_children()) {
                            const match = find(child, label);
                            if (match) return match;
                        }
                        return null;
                    };
                    const press = async (slot, label) => {
                        const v = island(slot),
                            b = v && find(v.surface, label);
                        assert(b, 'missing ' + slot + ' ' + label);
                        const [x, y] = b.get_transformed_position();
                        await click(x + b.width / 2, y + b.height / 2);
                    };
                    for (const slot of ['Menu', 'Pill', 'Status']) {
                        await move(1130, 1079);
                        await sleep(690);
                        if (slot === 'Status') await press('Status', 'Quick settings');
                        else {
                            const [x, y, width, height] = island('Pill').current;
                            await click(x + width / 2, y + height / 2, slot === 'Menu' ? 3 : 1);
                        }
                        await sleep(490);
                        console.log('Settings from', slot, shell.data.panel, shell.data.menu);
                        await press(slot, 'Settings');
                        for (const [label, page] of [
                            ['General', 'General'],
                            ['Bar', 'Bar'],
                            ['Appearance', 'Look'],
                        ]) {
                            if (label !== 'General') await press('Panel', label);
                            // Wait for the outgoing button to be destroyed, then check its replacement.
                            await sleep(420);
                            const focus = global.stage.get_key_focus();
                            console.log('Settings page', slot, shell.data.panel, shell.keys.ownsFocus());
                            assert(
                                shell.data.panel === 'Preferences(' + page + ')',
                                slot + ' closed ' + label,
                            );
                            assert(
                                focus && island('Panel').surface.contains(focus),
                                'lost focus on ' + label,
                            );
                        }
                        if (slot === 'Menu') await press('Panel', 'Close');
                        else if (slot === 'Status' && w) await click(80, 166);
                        else await click(1840, 140);
                        await sleep(420);
                        assert(!shell.data.panel && p.edge.hidden, 'Settings did not dismiss from ' + slot);
                    }
                    break;
                }
                const rates = p.root.peek_stage_views().map((v) => v.get_refresh_rate());
                console.log('Dock refresh', JSON.stringify(rates));
                assert(rates.includes(Number(GLib.getenv('SMOOTH_HZ'))), 'unexpected monitor refresh rate');
                assert(
                    island('Apps').current[0] < island('Pill').current[0] &&
                        island('Pill').current[0] < island('Status').current[0],
                    'wrong order',
                );
                assert(p.edge.hidden && p.edge.strip.visible, 'bar is not hidden');
                await move(550, 1060);
                assert(p.edge.hidden, 'revealed before edge');
                const frames = [];
                const id = p.clock.timeline.connect('new-frame', () =>
                    frames.push(GLib.get_monotonic_time()),
                );
                await move(550, 1079);
                await sleep(950);
                p.clock.timeline.disconnect(id);
                console.log(
                    'Reveal',
                    !p.edge.hidden,
                    'frames',
                    frames.length,
                    'average ms',
                    (frames.at(-1) - frames[0]) / 1000 / (frames.length - 1),
                );
                assert(!p.edge.hidden, 'edge trigger');
                assert(frames.length > 2, 'no reveal animation');
                const meanInterval = (frames.at(-1) - frames[0]) / 1000 / (frames.length - 1);
                assert(meanInterval < (1.35 * 1000) / rates[0], 'reveal missed the monitor frame budget');
                await save('dock-revealed');
                await move(w ? 80 : 460, w ? 166 : 650);
                await sleep(680);
                assert(p.edge.hidden && !island('Apps').root.visible, 'bar did not leave');
                const [x, y, width, height] = island('Pill').current;
                await move(x + width / 2, 1079);
                await sleep(650);
                await click(x + width / 2, y + height / 2);
                await sleep(400);
                assert(shell.data.panel === 'Home', 'clicking the revealed pill did not open Home');
                if (w) await click(80, 166);
                else await click(1840, 140);
                assert(!shell.data.panel && p.edge.hidden, 'outside click after pointer reveal');
                const errors = [];
                for (const key of [
                    'home',
                    'quick',
                    'settings-look',
                    'start',
                    'clips',
                    'widget-cpu',
                    'menu',
                    'settings-bar',
                ]) {
                    send(close);
                    await sleep(120);
                    send(key === 'menu' ? { op: 'menu', x: 1150, y: 820 } : open(key));
                    await sleep(730);
                    assert(shell.data.panel || shell.data.menu, 'did not open ' + key);
                    if (key === 'home') {
                        const r = island('Pill').current;
                        await click(r[0] + 105, r[1] + 21);
                        assert(shell.data.panel === 'Home', 'click inside dismissed Home');
                    }
                    const onWindow = w && ['quick', 'start', 'widget-cpu', 'settings-bar'].includes(key);
                    console.log('Testing outside', key, onWindow ? 'app' : 'wallpaper');
                    if (onWindow) await click(80, 166);
                    else await click(1840, 140);
                    console.log('Dismiss', key, shell.data.panel, shell.data.menu, p.edge.hidden);
                    if (shell.data.panel || shell.data.menu || shell.data.preview || !p.edge.hidden)
                        errors.push(key);
                }
                assert(!errors.length, 'outside click ' + errors.join(','));
                await sleep(650);
                send({ op: 'state', osd: true, level: 0.6 });
                await sleep(520);
                assert(p.edge.hidden && island('Pill').carrier.s[1].target > 0, 'volume woke hidden pill');
                break;
            }
            case 'delivery': {
                send(close);
                await sleep(450);
                const source = getSystemSource();
                const note = new Notification({
                    source,
                    title: 'Incoming message',
                    body: 'Specific conversation',
                });
                let activated = false;
                note.connect('activated', () => {
                    activated = true;
                });
                source.addNotification(note);
                await sleep(300);
                const pill = island('Pill');
                const row = pill.layer.content.spots.find((s) => s.label.includes('Specific conversation'));
                assert(row, 'the first notification did not arrive in the pill');
                send({ op: 'hit', key: pill.layer.key, id: row.id, button: 1 });
                await sleep(280);
                assert(activated, 'the native notification was not activated');
                break;
            }
            case 'quiet': {
                const trial = shell.trial;
                shell.trial = false;
                const source = getSystemSource();
                const before = source.policy.showBanners;
                configure({ do_not_disturb: true });
                await sleep(460);
                assert(shell.data.quiet && !source.policy.showBanners, 'quiet mode still permits banners');
                const note = new Notification({ source, title: 'Test reminder', body: 'Quiet mode' });
                source.addNotification(note);
                await sleep(180);
                assert([...shell.inbox.notes.values()].includes(note), 'quiet mode lost the notification');
                assert(Main.messageTray._notification !== note, 'unexpected banner');
                send(close, open('notes'));
                await sleep(850);
                await save('quiet-history');
                configure({ do_not_disturb: false });
                await sleep(520);
                assert(source.policy.showBanners === before, 'banner policy not restored');
                note.destroy();
                shell.trial = trial;
                send(close);
                break;
            }
            case 'jpeg': {
                const pix = GdkPixbuf.Pixbuf.new_from_file_at_scale(
                    '/usr/share/backgrounds/osselo-Ask_a_friend.jpg',
                    350,
                    230,
                    true,
                );
                const [, jpeg] = pix.save_to_bufferv('jpeg', [], []);
                St.Clipboard.get_default().set_content(
                    St.ClipboardType.CLIPBOARD,
                    'image/jpeg',
                    new GLib.Bytes(jpeg),
                );
                await sleep(550);
                const [, sealed] = GLib.file_get_contents(home + '/stash.json');
                assert(new TextDecoder().decode(sealed.slice(0, 9)) === 'SmoothXC1', 'unencrypted clipboard');
                const folder = Gio.File.new_for_path(home + '/stash').enumerate_children(
                    'standard::name',
                    0,
                    null,
                );
                let item,
                    valid = false;
                while ((item = folder.next_file(null))) {
                    const image = GdkPixbuf.Pixbuf.new_from_file(home + '/stash/' + item.get_name());
                    if (image.width === pix.width && image.height === pix.height) valid = true;
                }
                folder.close(null);
                assert(valid, 'JPEG conversion');
                send(close, open('clips-pictures'));
                break;
            }
            case 'move-window': {
                send(close);
                await sleep(480);
                const w = first(),
                    initial = w.get_frame_rect();
                send({ op: 'preview', key: app(), x: 1210, y: 1052 });
                await sleep(820);
                const v = island('Preview');
                const find = (a) =>
                    a.smooth?.s.window === w.get_stable_sequence()
                        ? a
                        : a.get_children().map(find).find(Boolean);
                const b = find(v.surface);
                assert(b, 'preview window button');
                const [x, y] = b.get_transformed_position();
                const begin = () => {
                    shell.drag.begin(v, b.smooth.s, b, x + 30, y + 30);
                    shell.drag.motion(355, 350);
                    assert(shell.drag.outline?.visible, 'missing drop outline');
                };
                begin();
                await sleep(125);
                await save('window-card');
                shell.drag.finish(false);
                assert(
                    w.get_frame_rect().x === initial.x && w.get_frame_rect().y === initial.y,
                    'cancel changed window position',
                );
                begin();
                await sleep(125);
                shell.drag.finish(true);
                await sleep(490);
                assert(w.get_frame_rect().x !== initial.x, 'move did not commit');
                w.move_frame(true, initial.x, initial.y);
                send(close);
                break;
            }
            case 'fullscreen': {
                send(close);
                const w = first();
                Main.activateWindow(w);
                w.make_fullscreen();
                await sleep(750);
                const edge = shell.planes.get(monitor).edge;
                edge.reveal();
                assert(edge.fullscreen && edge.hidden && !edge.strip.visible, 'fullscreen reveal');
                await save('fullscreen-client');
                w.unmake_fullscreen();
                break;
            }
            case 'hidden-media': {
                media(shell);
                send(close);
                configure({ hide: 'always' });
                await sleep(1800);
                assert(!shell.media.proc && !shell.media.fallback, 'hidden meter');
                assert(!shell.planes.get(monitor).clock.jobs.size, 'hidden animation');
                configure({ hide: 'never' });
                break;
            }
            case 'keys': {
                shell.trial = false;
                shell.keys.configure(shell.data);
                const keyb = global.stage
                    .get_context()
                    .get_backend()
                    .get_default_seat()
                    .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
                const stroke = (key, down) => {
                    const time = GLib.get_monotonic_time();
                    const state = down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED;
                    // Use the physical left Meta key (evdev KEY_LEFTMETA) for Mutter's overlay binding.
                    if (key === Clutter.KEY_Super_L) keyb.notify_key(time, 125, state);
                    else keyb.notify_keyval(time, key, state);
                };
                const tap = async (key, mod) => {
                    if (mod) {
                        stroke(mod, true);
                        await sleep(60);
                    }
                    stroke(key, true);
                    await sleep(80);
                    stroke(key, false);
                    if (mod) stroke(mod, false);
                    await sleep(450);
                };
                await sleep(560);
                const checks = [];
                for (const [key, mod, view] of [
                    [Clutter.KEY_Super_L, 0, 'Start'],
                    [Clutter.KEY_a, Clutter.KEY_Super_L, 'Quick(Main)'],
                    [Clutter.KEY_v, Clutter.KEY_Super_L, 'Clips'],
                    [Clutter.KEY_n, Clutter.KEY_Super_L, 'Home'],
                    [Clutter.KEY_b, Clutter.KEY_Super_L, 'Quick(Tray)'],
                    [Clutter.KEY_Escape, Clutter.KEY_Control_L, 'Start'],
                ]) {
                    await tap(key, mod);
                    console.log('Shortcut', view, shell.data.panel, Main.actionMode, Main.overview.visible);
                    checks.push(shell.data.panel === view);
                    Main.overview.hide();
                    send(close);
                    await sleep(380);
                }
                if (shell.windows.size > 1) {
                    stroke(Clutter.KEY_Alt_L, true);
                    await sleep(70);
                    await tap(Clutter.KEY_Tab);
                    console.log('Shortcut switcher', shell.data.panel);
                    checks.push(shell.data.panel === 'Switcher');
                    stroke(Clutter.KEY_Alt_L, false);
                    await sleep(330);
                    checks.push(!shell.data.panel);
                }
                assert(checks.every(Boolean), 'shortcuts ' + JSON.stringify(checks));
                break;
            }
            case 'home-drag':
            case 'drag': {
                const launcher = new Gio.SubprocessLauncher({ flags: Gio.SubprocessFlags.NONE });
                launcher.setenv('WAYLAND_DISPLAY', 'smooth-test', true);
                launcher.setenv('GDK_BACKEND', 'wayland', true);
                const file = view === 'home-drag';
                const path = home + '/test-drag.txt';
                if (file) {
                    GLib.file_set_contents(path, 'Test drag file');
                    launcher.setenv('SMOOTH_DROP_FILE', '1', true);
                }
                launcher.spawnv([directory + '/../tests/drop-receiver']);
                await sleep(1000);
                shell.windowList();
                const receiver = [...shell.windows.values()].find((w) => w.title === 'Smooth drop receiver');
                assert(receiver, 'test receiver');
                const pointer = global.stage
                    .get_context()
                    .get_backend()
                    .get_default_seat()
                    .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
                const move = (x, y) =>
                    global.stage
                        .get_context()
                        .get_backend()
                        .get_default_seat()
                        .warp_pointer(Math.round(x), Math.round(y));
                const press = (on) =>
                    pointer.notify_button(
                        GLib.get_monotonic_time(),
                        1,
                        on ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED,
                    );
                // The first warp can trigger the overview hot corner from (0, 0).
                // Park the pointer before opening the panel under test.
                move(450, 380);
                await sleep(300);
                move(615, 605);
                await sleep(200);
                Main.overview.hide();
                await sleep(560);
                Main.activateWindow(receiver);
                await sleep(400);
                // Wait for initial placement before moving the drop target clear of Smooth.
                receiver.move_frame(true, 40, 100);
                await sleep(350);
                assert(receiver.get_frame_rect().x < 150, 'drop target behind panel');
                if (file) send(close, { op: 'clip', files: [path] }, open('home'));
                else send(close, { op: 'clip', text: 'Drop from Smooth' }, open('clips'));
                await sleep(900);
                const find = (a) => (a.smooth?.s.take ? a : a.get_children().map(find).find(Boolean));
                const source = find(island('Pill').surface);
                assert(source, 'no drag source in ' + shell.data.panel);
                const [x, y] = source.get_transformed_position();
                const sx = x + 60,
                    sy = y + source.height / 2;
                move(sx, sy);
                await sleep(1350);
                const b = shell.exporter.bridge;
                assert(
                    b?.placed && (file ? b.kind.Files[0] === path : b.kind.Text === 'Drop from Smooth'),
                    'native drag surface in ' + shell.data.panel,
                );
                move(sx + 2, sy + 1);
                await sleep(130);
                press(true);
                await sleep(120);
                const target = receiver.get_frame_rect();
                for (let i = 0; i < 28; i++) {
                    pointer.notify_absolute_motion(
                        GLib.get_monotonic_time(),
                        sx + ((target.x + 130 - sx) * i) / 27,
                        sy + ((target.y + 90 - sy) * i) / 27,
                    );
                    await sleep(25);
                }
                await sleep(180);
                console.log('Drag active', !!shell.exporter.bridge?.dragging);
                await save('moving');
                press(false);
                await sleep(800);
                assert(
                    GLib.file_test(home + '/dropped', GLib.FileTest.EXISTS) &&
                        get(home + '/dropped') === (file ? path : 'Drop from Smooth'),
                    'native copy drop',
                );
                receiver.delete(global.display.get_current_time_roundtrip());
                break;
            }
            case 'bar':
                send(close);
                break;
            case 'light':
                configure({ theme: 'light' });
                homePanel();
                break;
            case 'dark':
                configure({ theme: 'dark' });
                homePanel();
                break;
            case 'solid':
            case 'wallpaper':
            case 'live':
                configure({ glass: view });
                homePanel();
                break;
            case 'de':
            case 'ru':
                configure({ language: view });
                send(close, open('settings-bar'));
                break;
            case 'floating':
            case 'expanding':
                configure({ floating_panels: view === 'floating' });
                homePanel();
                break;
            case 'reduced':
                shell.settings.set_boolean('enable-animations', false);
                homePanel();
                break;
            case 'calm':
                configure({ style: 'calm', speed: 'relaxed' });
                homePanel();
                break;
            case 'quick-icons':
                configure({ accent: '#9380d6', theme: 'dark', glass: 'solid' });
                send(
                    close,
                    {
                        op: 'state',
                        brightness: [{ monitor, level: 1 }],
                        net: { online: true, name: 'Ethernet', wifi: true, bluetooth: true },
                        sound: {
                            devices: [{ id: 'speaker', name: 'Speakers', headphones: false }],
                            device: 'speaker',
                            volume: 0.46,
                            muted: false,
                            sessions: [],
                        },
                    },
                    open('quick'),
                );
                break;
            case 'find-settings':
                send(close, open('settings'), { op: 'edit', key: 'Find', text: 'battery' });
                break;
            case 'band':
                configure({
                    backing: 'always',
                    hide: 'never',
                    order: ['pill'],
                    left: ['apps'],
                    right: ['status'],
                });
                send(close);
                break;
            case 'left':
            case 'right':
                configure({ edge: view, hide: 'never' });
                send(close, open('quick'));
                break;
            case 'top':
                configure({ edge: 'top' });
                send(close, open('quick'));
                break;
            case 'all':
                configure({
                    order: [
                        'memory',
                        'cpu',
                        'disk',
                        'network',
                        'ai',
                        'github',
                        'screen-time',
                        'wallpaper',
                        'status',
                        'pill',
                        'apps',
                        'tray',
                        'show-desktop',
                    ],
                });
                send(close);
                break;
            case 'hidden':
            case 'covered':
                configure({ hide: view === 'hidden' ? 'always' : 'covered' });
                send(close);
                break;
            case 'reveal':
                shell.planes.get(monitor).edge.reveal();
                delay = 145;
                break;
            case 'morph':
            case 'reverse':
                configure({ speed: 'relaxed' });
                send(close);
                await sleep(900);
                homePanel();
                delay = 105;
                if (view === 'reverse') {
                    await sleep(150);
                    send(close);
                    delay = 110;
                }
                break;
            case 'snapshot-release': {
                const w = first();
                assert(w, 'snapshot test requires SMOOTH_WINDOWS=1');
                const id = w.get_stable_sequence();
                w.minimize();
                await sleep(500);
                assert(shell.desktop.snapshots.has(id), 'missing minimized window preview');
                w.unminimize();
                await sleep(500);
                assert(!shell.desktop.snapshots.has(id), 'preview still retained for restored window');
                break;
            }
            case 'preview':
            case 'minimized':
                assert(first(), 'preview requires SMOOTH_WINDOWS=1');
                send(close);
                await sleep(200);
                if (view === 'minimized') {
                    const w = first();
                    const key = app();
                    w.minimize();
                    await sleep(480);
                    send({ op: 'preview', key, x: 1210, y: 1052 });
                } else send({ op: 'preview', key: app(), x: 1210, y: 1052 });
                break;
            case 'search':
                send(close, open('start'), { op: 'edit', key: 'Search', text: 'calc' });
                break;
            case 'calc':
                send(close, open('start'), { op: 'edit', key: 'Search', text: '15% of 5,000' });
                break;
            case 'clips':
            case 'clips-pictures':
            case 'flight':
            case 'shot':
                if (!picture) picture = await preload();
                if (view === 'shot' || view === 'flight') {
                    send(close, { op: 'clip', png: picture, shot: true });
                    if (view === 'flight') delay = 135;
                    else send(open('shot'));
                } else send(close, open(view));
                break;
            case 'menu':
                homePanel();
                await sleep(920);
                send({ op: 'menu', x: 1100, y: 710 });
                break;
            case 'media':
            case 'player':
                send(close);
                media(shell);
                if (view === 'player') homePanel();
                break;
            case 'timer':
                send(
                    close,
                    open('home'),
                    { op: 'edit', key: 'Timer', text: '1.5h' },
                    { op: 'submit', key: 'Timer' },
                );
                break;
            case 'notes':
            case 'otp':
            case 'toast': {
                const note = {
                    id: 71,
                    title: 'Team meeting',
                    body: view === 'otp' ? 'Your verification code is 258361' : 'Starting in ten minutes',
                    app: 'Calendar',
                    aumid: 'org.gnome.Calendar.desktop',
                    at: Math.floor(Date.now() / 1000),
                };
                send(close, { op: 'state', notes: [note], new: view === 'notes' ? 0 : 71 });
                if (view === 'notes') send(open(view));
                break;
            }
            case 'privacy':
                send(close, { op: 'state', privacy: { microphone: ['Calls'] } });
                break;
            case 'osd':
                send(close, { op: 'state', osd: true, level: 0.75 });
                break;
            case 'hop':
            case 'magnify': {
                send(close);
                await sleep(900);
                const v = island('Apps');
                const sprite = [...v.sprites.values()].find((s) => s.sprite.grow);
                assert(sprite, 'app sprite');
                if (view === 'hop') hop(v, sprite.sprite.key);
                else magnify(v, sprite.sprite.r[0] + 16);
                delay = 220;
                break;
            }
            case 'idle':
            case 'idle-default':
                send(close);
                if (view === 'idle') configure({ order: ['status', 'pill', 'apps'] });
                await sleep(1800);
                assert(![...shell.planes.values()].some((p) => p.clock.jobs.size), 'idle frame-clock jobs');
                GLib.file_set_contents(directory + '/idle.pid', String(shell.connection.pid));
                delay = 1000 * Number(GLib.getenv('SMOOTH_IDLE_SECONDS') || '20') + 2500;
                break;
            default:
                send(close, open(view));
        }
        await sleep(delay);
        const p = shell.planes.get(monitor);
        assert(p && p.views.size, 'no output');
        const layers = views().map((v) => [v.slot, v.view, ...v.current.map(Math.round)]);
        details.push({ view, panel: shell.data.panel, layers });
        await save(view);
        if (view === 'bar') await save('bar-strip', [0, 940, 1920, 140]);
        const target =
            island('Menu') ?? island('Preview') ?? views().find((v) => !v.layer.island) ?? island('Pill');
        if (target) {
            const [left, top, width, height] = target.current.map((x) => x * p.scale);
            const x = Math.max(0, left - 16),
                y = Math.max(0, top - 16);
            await save(
                'detail-' + view,
                rect(
                    x + p.monitor.x,
                    y + p.monitor.y,
                    Math.min(p.monitor.width - x, width + 32),
                    Math.min(p.monitor.height - y, height + 32),
                ),
            );
            if (view === 'quick-icons')
                checkQuickIcons(target, Math.round(left) - Math.round(x), Math.round(top) - Math.round(y));
        }
    }
    GLib.file_set_contents(directory + '/manifest.json', JSON.stringify(details, null, 2));
    send(close);
    if (GLib.getenv('SMOOTH_WINDOWS'))
        for (const w of shell.windows.values()) w.delete(global.display.get_current_time_roundtrip());
    await sleep(650);
    Main.extensionManager.disableExtension(shell.uuid);
    await sleep(1200);
}
export async function drive(shell) {
    try {
        await exercise(shell);
        GLib.file_set_contents(directory + '/done', 'ok');
    } catch (e) {
        console.error(e);
        Main.extensionManager.disableExtension(shell.uuid);
        await sleep(700);
        GLib.file_set_contents(directory + '/done', 'failed');
    }
}
