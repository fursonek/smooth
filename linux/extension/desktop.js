// State driven by Mutter, the keyboard layout and the two background keys.
import St from 'gi://St';
import Meta from 'gi://Meta';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GdkPixbuf from 'gi://GdkPixbuf';
import Cogl from 'gi://Cogl';
import Clutter from 'gi://Clutter';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { now } from './motion.js';

export function later(ms, fn) {
    let id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, Math.max(1, Math.round(ms)), () => {
        id = 0;
        fn();
        return GLib.SOURCE_REMOVE;
    });
    return () => {
        if (id) GLib.Source.remove(id);
        id = 0;
    };
}
export function schedule(owner, key, ms, fn) {
    owner[key]?.();
    owner[key] = later(ms, () => {
        owner[key] = null;
        fn();
    });
}

function blur(data, w, h) {
    // Three separable box filters, calculated once per wallpaper change.
    const tmp = new Uint8Array(data.length);
    function pass(src, dest, n, rows, dx, dy) {
        const radius = 5;
        for (let i = 0; i < rows; i++)
            for (let c = 0; c < 4; c++) {
                const p = i * dy + c;
                let sum = src[p] * (radius + 1);
                for (let j = 1; j <= radius; j++) sum += src[p + Math.min(j, n - 1) * dx];
                for (let j = 0; j < n; j++) {
                    dest[p + j * dx] = Math.round(sum / (2 * radius + 1));
                    sum +=
                        src[p + Math.min(n - 1, j + radius + 1) * dx] - src[p + Math.max(0, j - radius) * dx];
                }
            }
    }
    for (let i = 0; i < 3; i++) {
        pass(data, tmp, w, h, 4, w * 4);
        pass(tmp, data, h, w, w * 4, 4);
    }
    return data;
}

export class Desktop {
    constructor(shell) {
        this.shell = shell;
        this.bg = new Gio.Settings({ schema_id: 'org.gnome.desktop.background' });
        this.a11y = new Gio.Settings({ schema_id: 'org.gnome.desktop.a11y.interface' });
        this.input = new Gio.Settings({ schema_id: 'org.gnome.desktop.input-sources' });
        this.watched = new Map();
        this.snapshots = new Map();
        this.refresh = () => this.update();
        for (const obj of [this.bg, shell.settings, this.a11y, this.input])
            obj.connectObject('changed', this.refresh, this);
        global.display.connectObject(
            'restacked',
            () => this.restack(),
            'in-fullscreen-changed',
            () => this.visibility(),
            this,
        );
        global.window_manager.connectObject(
            'minimize',
            (_, a) => {
                const w = a.get_meta_window();
                if (w && shell.windows.has(w.get_stable_sequence())) {
                    try {
                        const content = a.paint_to_content(null);
                        if (content) this.snapshots.set(w.get_stable_sequence(), content);
                        schedule(this, 'changed', 32, () => this.shell.windowList());
                    } catch {}
                }
            },
            this,
        );
        global.workspace_manager.connectObject(
            'active-workspace-changed',
            () => {
                this.restack();
                this.visibility();
            },
            this,
        );
        this.update();
    }
    update() {
        const settings = this.shell.settings;
        const dark = settings.get_string('color-scheme') === 'prefer-dark';
        const accents = {
            blue: 0x3584e4,
            teal: 0x2190a4,
            green: 0x3a944a,
            yellow: 0xc88800,
            orange: 0xed5b00,
            red: 0xe62d42,
            pink: 0xd56199,
            purple: 0x9141ac,
            slate: 0x6f8396,
        };
        const accent = accents[settings.get_string('accent-color')];
        const keys = this.a11y.settings_schema.list_keys();
        const solid = ['high-contrast', 'reduce-transparency'].some(
            (k) => keys.includes(k) && this.a11y.get_boolean(k),
        );
        const typed = this.input
            .get_value('sources')
            .deepUnpack()
            .map(([, id]) => id.split('+')[0])
            .map(
                (id) =>
                    ({
                        us: 'en',
                        gb: 'en',
                        cz: 'cs',
                        br: 'pt',
                        jp: 'ja',
                        kr: 'ko',
                        cn: 'zh-cn',
                        tw: 'zh-tw',
                    })[id] ?? id,
            );
        this.shell.send({
            op: 'state',
            dark,
            accent,
            animations: settings.get_boolean('enable-animations'),
            h24: settings.get_string('clock-format') === '24h',
            transparency: !solid,
            typed,
        });
        const uri =
            this.bg.get_string(dark ? 'picture-uri-dark' : 'picture-uri') ||
            this.bg.get_string('picture-uri');
        if (uri === this.uri) return;
        this.uri = uri;
        this.monitor?.cancel();
        if (!uri.startsWith('file:')) return;
        const file = Gio.File.new_for_uri(uri);
        this.monitor = file.monitor_file(Gio.FileMonitorFlags.NONE, null);
        this.monitor.connect('changed', () => schedule(this, 'wallWait', 200, () => this.load(file)));
        this.load(file);
    }
    load(file) {
        this.read?.cancel();
        const cancel = (this.read = new Gio.Cancellable());
        file.read_async(GLib.PRIORITY_LOW, cancel, (f, res) => {
            if (cancel.is_cancelled()) return;
            let stream;
            try {
                stream = f.read_finish(res);
            } catch {
                return;
            }
            GdkPixbuf.Pixbuf.new_from_stream_at_scale_async(stream, 320, 180, true, cancel, (_, result) => {
                if (cancel.is_cancelled()) return;
                let buf;
                try {
                    buf = GdkPixbuf.Pixbuf.new_from_stream_finish(result);
                } catch {
                    return;
                } finally {
                    stream.close(null);
                }
                const rgba = buf.has_alpha ? buf : buf.add_alpha(false, 0, 0, 0);
                const pixels = new Uint8Array(rgba.get_pixels());
                const { width: w, height: h } = rgba;
                this.shell.send({ op: 'state', wallpaper: GLib.base64_encode(pixels) });
                const content = new St.ImageContent({ preferred_width: w, preferred_height: h });
                content.set_bytes(
                    global.stage.get_context().get_backend().get_cogl_context(),
                    new GLib.Bytes(blur(pixels, w, h)),
                    Cogl.PixelFormat.RGBA_8888,
                    w,
                    h,
                    w * 4,
                );
                this.wall = { content, w, h };
                this.restack();
            });
        });
    }
    watch() {
        const open = new Set(this.shell.windows.values());
        for (const [win, id] of this.watched) {
            // A restored window supplies live buffers again. Do not keep a
            // second, full-resolution image for the rest of its lifetime.
            if (!win.minimized) this.snapshots.delete(id);
            if (!open.has(win)) {
                win.disconnectObject(this);
                this.watched.delete(win);
                this.snapshots.delete(id);
            }
        }
        for (const win of open)
            if (!this.watched.has(win)) {
                this.watched.set(win, win.get_stable_sequence());
                const moved = () => {
                    this.visibility();
                    this.restack();
                };
                const update = () => {
                    schedule(this, 'changed', 32, () => this.shell.windowList());
                    moved();
                };
                win.connectObject(
                    'position-changed',
                    moved,
                    'size-changed',
                    moved,
                    'notify::minimized',
                    update,
                    'notify::title',
                    update,
                    'notify::urgent',
                    update,
                    'notify::demands-attention',
                    update,
                    'notify::main-monitor',
                    update,
                    this,
                );
            }
        this.restack();
    }
    restack() {
        if (this.redraw) return;
        this.redraw = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this.redraw = 0;
            for (const p of this.shell.planes.values()) for (const v of p.views.values()) v.refreshSources();
            return GLib.SOURCE_REMOVE;
        });
    }
    visibility() {
        for (const p of this.shell.planes.values()) p.edge?.evaluate();
        this.shell.counters();
    }
    destroy() {
        this.wallWait?.();
        this.read?.cancel();
        this.monitor?.cancel();
        this.changed?.();
        if (this.redraw) global.compositor.get_laters().remove(this.redraw);
        for (const o of [
            this.bg,
            this.shell.settings,
            this.a11y,
            this.input,
            global.display,
            global.window_manager,
            global.workspace_manager,
            ...this.watched.keys(),
        ])
            o.disconnectObject(this);
        this.snapshots.clear();
        this.watched.clear();
    }
}

export class Edge {
    constructor(plane) {
        this.p = plane;
        this.strip = new St.Widget({ reactive: true });
        this.strip.connect('enter-event', () => {
            schedule(this, 'wait', 30, () => this.reveal());
            return Clutter.EVENT_PROPAGATE;
        });
        this.strip.connect('leave-event', () => {
            this.wait?.();
            return Clutter.EVENT_PROPAGATE;
        });
        this.p.root.add_child(this.strip);
        this.evaluate();
    }
    reveal() {
        if (this.fullscreen) return;
        this.revealed = true;
        this.evaluate();
        if (!this.move) {
            // Client surfaces may consume captured-event before the Shell.
            // Listen only during a reveal, including over a maximized window.
            this.tracker = global.backend.get_cursor_tracker();
            this.move = this.tracker.connect('position-invalidated', () => {
                const [x, y] = global.get_pointer();
                const { monitor: m, top, scale: k } = this.p;
                const depth = this.p.vertical
                    ? top
                        ? x - m.x
                        : m.x + m.width - x
                    : top
                      ? y - m.y
                      : m.y + m.height - y;
                if (
                    x < m.x ||
                    x >= m.x + m.width ||
                    y < m.y ||
                    y >= m.y + m.height ||
                    depth < 0 ||
                    depth > 80 * k
                ) {
                    this.cancelReveal();
                    this.evaluate();
                }
            });
        }
    }
    cancelReveal() {
        this.wait?.();
        this.revealed = false;
        this.stopMotion();
    }
    stopMotion() {
        if (this.move) this.tracker.disconnect(this.move);
        this.move = 0;
    }
    evaluate() {
        const p = this.p,
            { monitor: m, scale: k, top, shell } = p;
        const data = shell.data;
        const full = global.display.get_monitor_in_fullscreen(m.index);
        this.fullscreen = full;
        if (full && this.revealed) this.cancelReveal();
        const strip = Math.round(data.strip * k);
        const mode = data.hides?.[m.index] ?? data.bar.hide;
        const rect = (size) =>
            p.vertical
                ? { x: m.x + (top ? 0 : m.width - size), y: m.y, width: size, height: m.height }
                : { x: m.x, y: m.y + (top ? 0 : m.height - size), width: m.width, height: size };
        const area = rect(strip);
        const key = [
            strip,
            data.bar.edge,
            mode,
            data.bar.reserve_space,
            shell.trial,
            data.general.replace_taskbar,
            p.views.size > 0,
        ].join();
        const showPill = mode !== 'always' && data.transient;
        if (key !== this.key) {
            this.key = key;
            this.strut?.destroy();
            this.strut = null;
            if (
                !shell.trial &&
                data.general.replace_taskbar &&
                p.views.size &&
                data.bar.reserve_space &&
                mode === 'never'
            ) {
                this.strut = new St.Widget({
                    ...area,
                });
                Main.layoutManager.addChrome(this.strut, { affectsStruts: true, trackFullscreen: true });
            }
        }
        const used = [...p.views.values()].some((v) => !v.layer.island && v.slot !== 'Note');
        const covered =
            mode === 'covered' &&
            [...shell.windows.values()].some((w) => {
                if (w.minimized || !w.showing_on_its_workspace()) return false;
                const r = w.get_frame_rect();
                return (
                    r.x < area.x + area.width &&
                    r.x + r.width > area.x &&
                    r.y < area.y + area.height &&
                    r.y + r.height > area.y
                );
            });
        const hidden = full || (!used && !this.revealed && (mode === 'always' || covered));
        const joined =
            data.bar.backing === 'always' ||
            (data.bar.backing === 'filled' &&
                [...shell.windows.values()].some(
                    (w) =>
                        w.get_monitor() === m.index &&
                        !w.minimized &&
                        w.showing_on_its_workspace() &&
                        w.is_maximized(),
                ));
        p.backing(joined && !hidden && p.views.size > 0, [
            (area.x - m.x) / k,
            (area.y - m.y) / k,
            area.width / k,
            area.height / k,
            0,
        ]);
        const lip = rect(3);
        this.strip.set_position(lip.x - m.x, lip.y - m.y);
        this.strip.set_size(lip.width, lip.height);
        this.strip.style = data.bar.line ? 'background-color: rgba(180,180,180,0.55);' : null;
        this.strip.visible = hidden && !full && p.views.size > 0;
        if (
            this.hidden !== hidden ||
            this.pillOnly !== showPill ||
            [...p.views.values()].some((v) => !v.carrierInitialized)
        ) {
            this.pillOnly = showPill;
            this.hidden = hidden;
            const x = p.vertical ? (global.get_pointer()[1] - m.y) / k : (global.get_pointer()[0] - m.x) / k;
            const distances = [...p.views.values()].map((v) => {
                const left = v.current[+p.vertical],
                    width = v.current[2 + +p.vertical];
                return Math.max(left - x, x - left - width, 0);
            });
            for (const v of p.views.values()) {
                v.carrierInitialized = true;
                v.reveal(
                    !hidden || (!full && (v.slot === 'Note' || (showPill && v.slot === 'Pill'))),
                    x,
                    Math.min(...distances),
                    Math.max(...distances),
                );
            }
            shell.counters();
            shell.media?.visibility();
        }
    }
    destroy() {
        this.wait?.();
        this.stopMotion();
        this.strip.destroy();
        this.strut?.destroy();
    }
}
