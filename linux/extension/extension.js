import { loadType } from './paint.js';
import { Export } from './export.js';
import { Tray } from './tray.js';
import { Media } from './media.js';
import { Sources } from './sources.js';
import { Inbox } from './inbox.js';
import { Keys } from './keys.js';
import { System } from './system.js';
import { Drag } from './touch.js';
import { effect, run } from './actions.js';
import Clutter from 'gi://Clutter';
import { Desktop, schedule } from './desktop.js';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import PangoCairo from 'gi://PangoCairo';
import Shell from 'gi://Shell';
import Meta from 'gi://Meta';
import { Connection } from './connection.js';
import { loadMotion } from './motion.js';
import { Plane } from './plane.js';

export default class Smooth extends Extension {
    enable() {
        loadMotion(this.path);
        loadType(this.path);
        this.planes = new Map();
        this.windows = new Map();
        this.session = null;
        const runtime = GLib.get_user_runtime_dir();
        try {
            const [, bytes] = GLib.file_get_contents(runtime + '/smooth-session.json');
            this.session = JSON.parse(new TextDecoder().decode(bytes));
        } catch {}
        this.trial = this.session?.trial ?? true;
        this.ready = false;
        this.restarting = false;
        this.connection = new Connection(
            this.path,
            (d) => this.receive(d),
            () => this.disable(),
            this.session?.home,
        );
        this.appSystem = Shell.AppSystem.get_default();
        this.tracker = Shell.WindowTracker.get_default();
        this.launcher = Gio.DBus.session.signal_subscribe(
            null,
            'com.canonical.Unity.LauncherEntry',
            'Update',
            null,
            null,
            0,
            (_c, _s, _p, _i, _m, payload) => {
                const [uri, info] = payload.recursiveUnpack();
                if (typeof uri !== 'string' || !uri.startsWith('application://')) return;
                const app = uri.slice(14);
                if (!this.appSystem.lookup_app(app)) return;
                this.send({
                    op: 'badge',
                    key: app,
                    count: info['count-visible'] === false ? 0 : info.count,
                    progress: info['progress-visible'] === false ? -1 : info.progress,
                });
            },
        );
        this.settings = new Gio.Settings({ schema_id: 'org.gnome.desktop.interface' });

        this.desktop = new Desktop(this);
        this.drag = new Drag(this);
        this.exporter = new Export(this);
        this.services = new System(this);
        this.keys = new Keys(this);
        this.inbox = new Inbox(this);
        this.media = new Media(this);
        this.tray = new Tray(this);
        global.stage.connectObject('destroy', () => this.connection?.destroy(), this);
        global.stage.connectObject('captured-event', (_, e) => this.captured(e), this);
        // Mutter delivers client clicks straight to the Wayland surface.
        // They still move keyboard focus out of the Shell. Defer one turn so
        // rebuilding a view or moving focus between its controls is harmless.
        global.stage.connectObject(
            'notify::key-focus',
            () => {
                if (this.painting || !this.keys.panel || this.keys.ownsFocus()) return;
                schedule(this, 'outsideFocus', 1, () => {
                    if (
                        this.keys.panel &&
                        !this.keys.ownsFocus() &&
                        !this.drag.press &&
                        !this.exporter.owns(null)
                    )
                        this.dismiss();
                });
            },
            this,
        );
        this.screens();
        Main.sessionMode.connectObject(
            'updated',
            () => {
                const awake = !Main.sessionMode.isLocked;
                this.send([{ op: 'close' }, { op: 'state', awake }]);
                for (const p of this.planes.values()) p.root.visible = awake;
                this.counters();
                this.media.visibility();
            },
            this,
        );
        this.apps();
        this.sources = new Sources(this);

        this.windowList();
        const wm = global.workspace_manager;
        const preferences = new Gio.Settings({ schema_id: 'org.gnome.desktop.wm.preferences' });
        const workspaces = () =>
            this.send({
                op: 'state',
                desks: {
                    all: Array.from({ length: wm.n_workspaces }, (_, i) => ({
                        id: String(i),
                        name: preferences.get_strv('workspace-names')[i] ?? '',
                    })),
                    shown: wm.get_active_workspace_index(),
                },
            });
        wm.connectObject('active-workspace-changed', workspaces, 'notify::n-workspaces', workspaces, this);
        workspaces();
        this.send({
            op: 'state',
            fonts: PangoCairo.FontMap.get_default()
                .list_families()
                .map((f) => f.get_name())
                .sort(),
            panelFocusTransfer: true,
            dragFocusTransfer: true,
            autostart: GLib.file_test(
                GLib.get_user_config_dir() + '/autostart/smooth.desktop',
                GLib.FileTest.EXISTS,
            ),
            name: GLib.get_real_name(),
            language: GLib.get_language_names()[0].split('.')[0],
            dark: this.settings.get_string('color-scheme') === 'prefer-dark',
            animations: this.settings.get_boolean('enable-animations'),
            h24: this.settings.get_string('clock-format') === '24h',
        });
        this.appSystem.connectObject('installed-changed', () => this.apps(), this);
        // Mutter is replacing stage views during this signal. Let it finish
        // allocating the new scene before moving the glass and its clones.
        Main.layoutManager.connectObject(
            'monitors-changed',
            () => {
                if (this.layoutSignal) return;
                this.layoutSignal = global.stage.connect('after-paint', () => {
                    global.stage.disconnect(this.layoutSignal);
                    this.layoutSignal = 0;
                    this.screens();
                });
                global.stage.queue_redraw();
            },
            this,
        );
        global.display.connectObject(
            'notify::focus-window',
            () => this.windowList(),
            'window-demands-attention',
            () => this.windowList(),
            this,
        );
        this.tracker.connectObject('tracked-windows-changed', () => this.windowList(), this);
        if (GLib.getenv('SMOOTH_RENDER') && GLib.file_test(this.path + '/driver.js', GLib.FileTest.IS_REGULAR))
            import('./driver.js').then((t) => t.drive(this)).catch(console.error);
    }
    screens() {
        this.exporter?.stop();
        for (const p of this.planes.values()) p.destroy();
        this.planes.clear();
        const lm = Main.layoutManager;
        this.send([
            { op: 'reset' },
            {
                op: 'state',
                main: lm.primaryIndex,
                connectors: lm.monitors.map((m) => m.connector ?? null),
                screens: lm.monitors.map((m) => [m.index, m.width, m.height]),
            },
        ]);
    }
    apps() {
        const apps = this.appSystem
            .get_installed()
            .filter((a) => a.should_show())
            .map((a) => ({
                name: a.get_display_name(),
                id: a.get_id(),
                folder: a.get_categories()?.split(';')[0] ?? '',
                target: a.get_filename() ?? '',
                place: GLib.path_get_dirname(a.get_filename() ?? ''),
            }));
        this.send({
            op: 'state',
            apps,
            pins: global.settings.get_strv('favorite-apps').filter((id) => this.appSystem.lookup_app(id)),
        });
    }
    windowList() {
        const windows = global.display
            .get_tab_list(Meta.TabList.NORMAL_ALL, null)
            .filter((w) => !this.exporter?.bridge?.client?.owns_window(w));
        this.windows = new Map(windows.map((w) => [w.get_stable_sequence(), w]));
        const wins = windows.map((w) => ({
            hwnd: w.get_stable_sequence(),
            title: w.get_title() ?? '',
            monitor: w.get_monitor(),
            minimized: w.minimized,
            pid: Math.max(0, w.get_pid()),
            aumid: this.tracker.get_window_app(w)?.get_id() ?? w.get_wm_class() ?? 'window',
        }));
        this.desktop.watch();
        const attention = windows
            .filter((w) => w.demands_attention || w.urgent)
            .map((w) => w.get_stable_sequence());
        this.send({
            op: 'state',
            wins,
            attention,
            snapshots: [...this.desktop.snapshots.keys()],
            active: global.display.focus_window?.get_stable_sequence() ?? 0,
        });
    }
    send(event) {
        for (const msg of Array.isArray(event) ? event : [event]) this.connection?.send(msg);
    }
    forApp(id, monitor) {
        const all = [...this.windows.values()].filter((w) => this.tracker.get_window_app(w)?.get_id() === id);
        const own = all.filter((w) => w.get_monitor() === monitor);
        return own.length ? own : all;
    }
    deferPreview() {
        schedule(this, 'hidePreview', 360, () => {
            if (this.data?.preview) this.send({ op: 'preview', key: '' });
        });
    }
    dismiss() {
        this.hover?.();
        this.hidePreview?.();
        for (const p of this.planes.values()) p.edge?.cancelReveal();
        this.send({ op: 'close' });
    }
    captured(e) {
        if (Main.sessionMode.isLocked) return Clutter.EVENT_PROPAGATE;
        const type = e.type(),
            E = Clutter.EventType;
        if (type === E.KEY_PRESS || type === E.BUTTON_PRESS || type === E.TOUCH_BEGIN) {
            const keyboard = type === E.KEY_PRESS;
            if (this.keys.keyboard !== keyboard) {
                this.keys.keyboard = keyboard;
                global.stage.get_key_focus()?.smooth?.restyle?.();
            }
        }
        if ((type === E.KEY_PRESS || type === E.KEY_RELEASE) && this.keys.event(e)) return Clutter.EVENT_STOP;
        if (type === E.BUTTON_PRESS || type === E.TOUCH_BEGIN) {
            const source = global.stage.get_event_actor(e);
            if (
                (this.data?.panel || this.data?.menu || this.data?.preview) &&
                !this.exporter.owns(source) &&
                ![...this.planes.values()].some((p) =>
                    [...p.views.values()].some((v) => source && v.content.contains(source)),
                )
            )
                this.dismiss();
        } else if (type === E.MOTION && this.drag.press) {
            this.drag.motion(...e.get_coords());
        } else if (type === E.BUTTON_RELEASE && this.drag.press) {
            this.drag.finish(true);
        } else if (type === E.KEY_PRESS && e.get_key_symbol() === Clutter.KEY_Escape) {
            if (this.drag.press) this.drag.finish(false);
            else if (this.data?.panel || this.data?.menu || this.data?.preview) this.send({ op: 'escape' });
            else return Clutter.EVENT_PROPAGATE;
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    }
    counters() {
        const visible = new Set();
        for (const p of this.planes.values())
            if (p.root.visible && !p.edge?.hidden)
                for (const v of p.views.values())
                    if (['Memory', 'Cpu', 'Disk', 'Network', 'Gpu'].includes(v.slot)) visible.add(v.slot);
        const detailed = this.data?.panel?.startsWith('Widget(');
        const id = visible.size ? [...visible].sort().join() + '/' + detailed : '';
        if (this.statKey === id) return;
        let warmup = !this.statKey && visible.has('Cpu') ? 2 : 0;
        this.statKey = id;
        this.statWait?.();
        if (!id) return;
        const sample = () => {
            this.send({ op: 'stats', visible: [...visible] });
            if (visible.has('Gpu') && !this.gpuBusy && GLib.find_program_in_path('nvidia-smi')) {
                this.gpuBusy = true;
                run(
                    [
                        'nvidia-smi',
                        '--query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu',
                        '--format=csv,noheader,nounits',
                    ],
                    (out, ok) => {
                        this.gpuBusy = false;
                        if (!ok || !out || !this.connection) return;
                        const gpus = out.split('\n').map((line) => {
                            const [index, name, load, used, total, temp] = line.split(', ');
                            return {
                                id: Number(index) + 1,
                                name,
                                load: (Number(load) || 0) / 100,
                                used: (Number(used) || 0) * 1048576,
                                total: (Number(total) || 0) * 1048576,
                                celsius: Number(temp) || null,
                            };
                        });
                        this.send({ op: 'state', gpus });
                    },
                );
            }
            const interval = warmup > 0 ? 250 : detailed ? 1000 : 2000;
            if (warmup) warmup--;
            schedule(this, 'statWait', interval, sample);
        };
        sample();
    }
    receive(data) {
        this.painting = true;
        try {
            this.render(data);
        } finally {
            this.painting = false;
        }
    }
    render(data) {
        this.data = data;
        for (const m of Main.layoutManager.monitors) {
            const p = this.planes.get(m.index);
            if (p) p.configure(data);
            else this.planes.set(m.index, new Plane(this, m, data));
        }
        for (const p of this.planes.values()) p.edge.evaluate();
        this.inbox.configure(data);
        this.media.configure(data);
        this.sources.configure(data);
        this.keys.configure(data);

        for (const command of data.effects) effect(this, command);
        if (this.session && !this.ready && !this.readySignal && data.keys.length) {
            this.readySignal = global.stage.connect('after-paint', () => {
                global.stage.disconnect(this.readySignal);
                this.readySignal = 0;
                const { token } = this.session;
                if (typeof token === 'string' && /^[0-9a-f]{32}$/.test(token)) {
                    GLib.file_set_contents(
                        GLib.get_user_runtime_dir() + '/smooth-' + token + '.ready',
                        JSON.stringify({ token, pid: this.connection.pid, frontend: this.metadata.version }),
                    );
                }
                this.ready = true;
            });
            global.stage.queue_redraw();
        }
        if (
            !this.trial &&
            this.session &&
            this.ready &&
            !this.restarting &&
            this.session.replace !== data.general.replace_taskbar
        ) {
            this.restarting = true;
            run([this.path + '/smooth']);
        }
        this.counters();
        if (!this.minute) {
            const next = () =>
                schedule(this, 'minute', 60010 - (Date.now() % 60000), () => {
                    this.send({ op: 'tick', minute: true });
                    next();
                });
            next();
        }
        if (data.timer && !this.second) schedule(this, 'second', 1000, () => this.send({ op: 'tick' }));
        if (!data.timer) {
            this.second?.();
            this.second = null;
        }
        this.expire?.();
        if (data.expire) schedule(this, 'expire', data.expire, () => this.send({ op: 'tick' }));
    }
    disable() {
        if (!this.connection) return;
        this.outsideFocus?.();
        for (const key of ['minute', 'second', 'expire', 'statWait', 'hidePreview', 'hover', 'searchWait']) {
            this[key]?.();
            this[key] = null;
        }
        if (this.readySignal) {
            global.stage.disconnect(this.readySignal);
            this.readySignal = 0;
        }
        this.statKey = null;
        if (this.layoutSignal) {
            global.stage.disconnect(this.layoutSignal);
            this.layoutSignal = 0;
        }
        this.drag.finish(false);
        Gio.DBus.session.signal_unsubscribe(this.launcher);
        global.workspace_manager.disconnectObject(this);
        global.stage.disconnectObject(this);
        this.exporter?.destroy();
        this.desktop.destroy();
        this.services?.destroy();
        this.keys?.destroy();
        this.inbox?.destroy();
        this.media?.destroy();
        this.tray?.destroy();
        this.sources?.destroy();
        this.connection.destroy();
        this.connection = null;
        for (const o of [this.appSystem, this.tracker, global.display, Main.layoutManager, Main.sessionMode])
            o.disconnectObject(this);
        for (const p of this.planes.values()) p.destroy();
        this.planes.clear();
    }
}
