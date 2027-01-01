import St from 'gi://St';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GdkPixbuf from 'gi://GdkPixbuf';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { PickPixel } from 'resource:///org/gnome/shell/ui/screenshot.js';
import { NotificationDestroyedReason } from 'resource:///org/gnome/shell/ui/messageTray.js';
import { Signals } from './system.js';
import { schedule } from './desktop.js';
import { run } from './actions.js';

const clipboard = St.ClipboardType.CLIPBOARD;
const keyMask = ['SHIFT', 'CONTROL', 'MOD1', 'SUPER', 'META', 'MOD4'].reduce(
    (m, k) => m | Clutter.ModifierType[k + '_MASK'],
    0,
);
const names = [
    'x-special/gnome-copied-files',
    'text/uri-list',
    'image/png',
    'image/jpeg',
    'image/webp',
    'image/bmp',
    'image/tiff',
    'text/plain;charset=utf-8',
    'UTF8_STRING',
    'text/plain',
];
const secret =
    /passwordmanagerhint|secret|x-kde-password|x-keepass|sensitive|excludeclipboardcontentfrommonitorprocessing|concealed/i;
function read(path, fn) {
    Gio.File.new_for_path(path).load_contents_async(null, (f, r) => {
        let bytes;
        try {
            [, bytes] = f.load_contents_finish(r);
        } catch {
            return;
        }
        fn(bytes);
    });
}
export class Inbox extends Signals {
    constructor(shell) {
        super();
        this.shell = shell;
        this.cb = St.Clipboard.get_default();
        this.images = new Gio.Cancellable();
        this.sources = new Signals();
        this.silenced = new Map();
        this.next = 0;
        this.serial = 0;
        this.idsByNote = new WeakMap();
        this.notes = new Map();
        this.watch(global.display.get_selection(), 'owner-changed', (_, which, owner) => {
            if (which !== Meta.SelectionType.SELECTION_CLIPBOARD) return;
            this.serial++;
            if (Main.sessionMode.isLocked || this.writing || !owner || !this.clips) return;
            this.read();
        });
        this.watch(Main.screenshotUI, 'screenshot-taken', (_, file) => {
            if (!this.clips || !file?.get_path()) return;
            read(file.get_path(), (bytes) => {
                if (!this.stopped && this.clips)
                    this.shell.send({ op: 'clip', png: GLib.base64_encode(bytes), shot: true });
            });
        });
        this.watch(Main.messageTray, 'source-added', (_, s) => this.refresh(s));
        this.watch(Main.messageTray, 'source-removed', () => this.refresh());
        this.watch(global.stage, 'captured-event', (_, e) => {
            if (e.type() === Clutter.EventType.KEY_PRESS || e.type() === Clutter.EventType.KEY_RELEASE) {
                const k = e.get_key_symbol();
                if (
                    e.type() === Clutter.EventType.KEY_RELEASE &&
                    !Main.sessionMode.isLocked &&
                    [Clutter.KEY_Caps_Lock, Clutter.KEY_Num_Lock].includes(k)
                ) {
                    const map = global.stage.get_context().get_backend().get_default_seat().get_keymap();
                    const caps = k === Clutter.KEY_Caps_Lock;
                    this.shell.send({
                        op: 'state',
                        lockKey: caps ? 'Caps Lock' : 'Num Lock',
                        on: caps ? map.get_caps_lock_state() : map.get_num_lock_state(),
                    });
                }
                if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter].includes(k))
                    this.enter = e.type() === Clutter.EventType.KEY_PRESS;
            }
            return Clutter.EVENT_PROPAGATE;
        });
    }
    configure(data) {
        const quiet = !this.shell.trial && data.quiet;
        if (this.notifications !== data.notifications || this.quiet !== quiet) {
            this.quiet = quiet;
            this.notifications = data.notifications;
            this.refresh();
        }
        this.clips = data.clipboard;
        if (data.panel && !this.panel) this.focus = global.display.focus_window;
        this.panel = data.panel;
    }
    restoreBanners() {
        for (const [policy, previous] of this.silenced) {
            if (Object.getOwnPropertyDescriptor(policy, 'showBanners')?.get !== this.noBanner) continue;
            if (previous) Object.defineProperty(policy, 'showBanners', previous);
            else delete policy.showBanners;
        }
        this.silenced.clear();
    }
    noBanner() {
        return false;
    }
    refresh(added) {
        this.sources.clear();
        this.restoreBanners();
        // Preserve notification history and Shell's critical banner exception
        // without writing the user's DND preference or marking messages read.
        if (this.quiet) {
            for (const { policy } of Main.messageTray.getSources()) {
                if (!policy || this.silenced.has(policy)) continue;
                const previous = Object.getOwnPropertyDescriptor(policy, 'showBanners');
                if (previous && !previous.configurable) continue;
                if (!previous && !Object.isExtensible(policy)) continue;
                Object.defineProperty(policy, 'showBanners', { configurable: true, get: this.noBanner });
                this.silenced.set(policy, previous);
            }
        }
        if (!this.notifications) {
            this.notes.clear();
            return;
        }
        for (const s of Main.messageTray.getSources()) {
            this.sources.watch(s, 'notification-added', (_, n) => this.feed(n));
            this.sources.watch(s, 'notification-removed', () => this.feed());
        }
        this.feed(added?.notifications.find((n) => !this.idsByNote.has(n)));
    }
    feed(fresh) {
        const notes = [];
        this.notes.clear();
        // Some sources emit notification-added before updating their list.
        for (const s of Main.messageTray.getSources())
            for (const n of fresh?.source === s && !s.notifications.includes(fresh)
                ? [...s.notifications, fresh]
                : s.notifications) {
                if (!this.idsByNote.has(n)) this.idsByNote.set(n, ++this.next);
                const id = this.idsByNote.get(n);
                const icon = n.gicon ?? s.gicon;
                const path = icon instanceof Gio.FileIcon ? icon.get_file().get_path() : null;
                const aumid = s.app?.get_id() ?? s._app?.get_id() ?? s.title ?? '';
                this.notes.set(id, n);
                notes.push({
                    id,
                    aumid,
                    app: s.title ?? '',
                    title: n.title ?? '',
                    body: n.body ?? '',
                    at: n.datetime?.to_unix() ?? 0,
                    face: path ? { path, round: true } : null,
                });
            }
        this.shell.send({
            op: 'state',
            notes: notes.sort((a, b) => b.at - a.at),
            new: this.idsByNote.get(fresh) ?? 0,
            used: global.display.get_current_monitor(),
        });
    }
    read() {
        const types = this.cb.get_mimetypes(clipboard) ?? [];
        if (types.some((s) => secret.test(s))) return;
        const type = names.find((t) => types.includes(t));
        if (!type) return;
        const serial = this.serial;
        this.cb.get_content(clipboard, type, (_, bytes) => {
            if (!bytes || this.stopped || !this.clips || Main.sessionMode.isLocked || serial !== this.serial)
                return;
            const data = bytes.get_data();
            const send = (value) => this.shell.send({ op: 'clip', types, ...value });
            if (type === 'image/png') {
                send({ png: GLib.base64_encode(data), shot: !!Main.screenshotUI.visible });
                return;
            }
            if (type.startsWith('image/')) {
                this.convertImage(bytes, serial, send);
                return;
            }
            const text = new TextDecoder().decode(data).replace(/\0+$/, '');
            if (type === names[0] || type === names[1]) {
                const files = text
                    .split(/\r?\n/)
                    .filter((s) => s && !s.startsWith('#') && s !== 'copy' && s !== 'cut')
                    .map((uri) => Gio.File.new_for_uri(uri).get_path() ?? uri);
                if (files.length) send({ files });
            } else if (text) send({ text });
        });
    }
    convertImage(bytes, serial, send) {
        // Decode and encode off the compositor thread. Clipboard entries
        // share the PNG storage and drag path regardless of their source.
        const stream = Gio.MemoryInputStream.new_from_bytes(bytes);
        const active = () =>
            !this.stopped && this.clips && !Main.sessionMode.isLocked && serial === this.serial;
        GdkPixbuf.Pixbuf.new_from_stream_async(stream, this.images, (_, res) => {
            let pix;
            try {
                pix = GdkPixbuf.Pixbuf.new_from_stream_finish(res);
            } catch {
                return;
            }
            if (!active()) return;
            const out = Gio.MemoryOutputStream.new_resizable();
            pix.save_to_streamv_async(out, 'png', [], [], this.images, (_, r) => {
                try {
                    GdkPixbuf.Pixbuf.save_to_stream_finish(r);
                    out.close(null);
                    if (active()) send({ png: GLib.base64_encode(out.steal_as_bytes().get_data()) });
                } catch {}
            });
        });
    }
    copy(kind, paste) {
        const focus = this.focus;
        const set = (type, data) => {
            if (this.stopped) return;
            this.writing = true;
            try {
                if (type) this.cb.set_content(clipboard, type, new GLib.Bytes(data));
                else this.cb.set_text(clipboard, data);
            } finally {
                this.writing = false;
            }
            if (paste && focus) this.paste(focus);
        };
        if (kind.Image) read(kind.Image, (b) => set('image/png', b));
        else if (kind.Files)
            set(
                'text/uri-list',
                new TextEncoder().encode(
                    kind.Files.map((path) => Gio.File.new_for_commandline_arg(path).get_uri()).join('\r\n') +
                        '\r\n',
                ),
            );
        else set(null, kind.Code?.code ?? kind.Text);
    }
    paste(focus) {
        // Never send the keystroke to a different window, an overview or the
        // lock screen. Wait only for a pending paste and abandon it on timeout.
        const deadline = GLib.get_monotonic_time() + 4000000;
        const serial = this.serial;
        const send = () => {
            if (
                this.stopped ||
                serial !== this.serial ||
                GLib.get_monotonic_time() > deadline ||
                Main.actionMode !== Shell.ActionMode.NORMAL ||
                global.display.focus_window !== focus
            )
                return;
            if (this.enter || global.get_pointer()[2] & keyMask) {
                schedule(this, 'waiting', 18, send);
                return;
            }
            if (global.stage.get_key_focus() && global.stage.get_key_focus() !== global.stage) return;
            this.keyboard ??= global.stage
                .get_context()
                .get_backend()
                .get_default_seat()
                .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
            const key = (k, down) =>
                this.keyboard.notify_keyval(
                    GLib.get_monotonic_time(),
                    k,
                    down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED,
                );
            key(Clutter.KEY_Control_L, true);
            key(Clutter.KEY_v, true);
            key(Clutter.KEY_v, false);
            key(Clutter.KEY_Control_L, false);
        };
        schedule(this, 'waiting', 45, send);
    }
    flight(path, from = global.get_pointer()) {
        const m = global.display.get_current_monitor();
        const p = this.shell.planes.get(m);
        const pill = p?.views.get(m + '/Pill');
        if (!pill || !p.theme.motion.flight) return;
        const file = Gio.File.new_for_path(path);
        const a = St.TextureCache.get_default().load_file_async(file, 164, 108, 1, 1);
        a.set_size(164, 108);
        a.set_pivot_point(0.5, 0.5);
        p.roundImage(a, 164, 108, 14);
        Main.uiGroup.add_child(a);
        this.flightEnd?.();
        const [x, y] = from;
        const cancel = p.clock.during(
            p.theme.motion.flight,
            (t) => {
                const [px, py, w, h] = pill.current;
                const u = 1 - (1 - t) ** 3;
                const left = p.monitor.x + (px + w / 2) * p.scale,
                    top = p.monitor.y + (py + h / 2) * p.scale;
                a.set_position(x + (left - x) * u - 82, y + (top - y) * u - 54 - 92 * Math.sin(Math.PI * t));
                a.set_scale(1 - 0.84 * u, 1 - 0.84 * u);
                a.opacity = Math.round(255 * Math.min(1, (1 - t) * 5));
            },
            () => {
                a.destroy();
                this.flightEnd = null;
            },
        );
        this.flightEnd = () => {
            cancel();
            a.destroy();
        };
    }
    effect(op, id, arg) {
        switch (op) {
            case 'notification':
                this.notes.get(id)?.activate();
                break;
            case 'dismiss':
                this.notes.get(id)?.destroy(NotificationDestroyedReason.DISMISSED);
                break;
            case 'clearNotes':
                for (const n of [...this.notes.values()]) n.destroy(NotificationDestroyedReason.DISMISSED);
                break;
            case 'copy':
                this.copy(id, arg);
                break;
            case 'flight':
                this.flight(arg);
                break;
            case 'edit':
                run([this.shell.path + '/annotate', id], (png, ok) => {
                    if (!ok || !png || this.stopped) return;
                    this.shell.send({ op: 'clip', png, shot: true, replace: arg });
                    this.writing = true;
                    try {
                        this.cb.set_content(clipboard, 'image/png', new GLib.Bytes(GLib.base64_decode(png)));
                    } finally {
                        this.writing = false;
                    }
                });
                break;
            case 'pick':
                new PickPixel(new Shell.Screenshot()).pickAsync().then((c) => {
                    if (c && !this.stopped)
                        this.copy(
                            {
                                Text:
                                    '#' +
                                    [c.red, c.green, c.blue]
                                        .map((x) => x.toString(16).padStart(2, '0'))
                                        .join(''),
                            },
                            false,
                        );
                });
                break;
            case 'autostart':
                run([this.shell.path + '/smooth', '--autostart', id ? 'on' : 'off'], (_, ok) => {
                    if (ok) this.shell.send({ op: 'state', autostart: id });
                });
                break;
            default:
                return false;
        }
        return true;
    }
    destroy() {
        this.stopped = true;
        this.restoreBanners();
        this.images.cancel();
        this.flightEnd?.();
        this.waiting?.();
        this.sources.clear();
        this.clear();
        this.notes.clear();
    }
}
