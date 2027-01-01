// Ubuntu's status-notifier host already speaks dbusmenu and renders SNI
// pixmaps, including custom themes. Reuse its actors, menus and activation
// tokens. Do not compete for ownership of org.kde.StatusNotifierWatcher.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Clutter from 'gi://Clutter';
import St from 'gi://St';
import { Signals } from './system.js';
import { schedule } from './desktop.js';
import { run } from './actions.js';

const dbus = 'org.freedesktop.DBus';
export class Tray extends Signals {
    constructor(shell) {
        super();
        this.shell = shell;
        this.items = [];
        this.watchers = new Signals();
        this.cancel = new Gio.Cancellable();
        shell.trayIcon = (id, size) => this.icon(id, size);
        for (const box of [Main.panel._leftBox, Main.panel._centerBox, Main.panel._rightBox])
            this.watch(box, 'child-added child-removed', () => this.queue());
        this.scan();
    }
    queue() {
        schedule(this, 'wait', 75, () => this.scan());
    }
    pid(name, fn) {
        if (!name) return;
        Gio.DBus.session.call(
            dbus,
            '/org/freedesktop/DBus',
            dbus,
            'GetConnectionUnixProcessID',
            new GLib.Variant('(s)', [name]),
            null,
            0,
            3000,
            this.cancel,
            (c, r) => {
                let pid;
                try {
                    [pid] = c.call_finish(r).deepUnpack();
                } catch {
                    return;
                }
                if (!this.cancel.is_cancelled() && pid > 1) fn(pid);
            },
        );
    }
    scan() {
        this.watchers.clear();
        this.items = [];
        for (const a of Object.values(Main.panel.statusArea)) {
            const indicator = a?._indicator;
            if (!indicator?.busName || !indicator?.uniqueId || !a.icon) continue;
            this.watchers.watch(a, 'notify::visible notify::accessible-name destroy', () => this.queue());
            const item = {
                a,
                indicator,
                pin_key: indicator.id || indicator.uniqueId,
                tip: indicator.accessibleName || indicator.title || indicator.id || '',
                hidden: !a.visible,
                uid: 0,
            };
            this.items.push(item);
            this.pid(indicator.busName, (pid) => {
                if (this.items.includes(item)) {
                    item.uid = pid;
                    this.publish();
                }
            });
        }
        this.publish();
    }
    publish() {
        this.shell.send({
            op: 'state',
            tray: this.items.map(({ pin_key, tip, hidden, uid }) => ({ pin_key, tip, hidden, uid })),
        });
    }
    icon(i, size) {
        const source = this.items[i]?.a.icon;
        if (!source) return null;
        if (source.gicon) return new St.Icon({ gicon: source.gicon, icon_size: Math.round(size) });
        const a = new Clutter.Clone({ source });
        a.set_scale(size / Math.max(source.width, 1), size / Math.max(source.height, 1));
        return a;
    }
    effect(op, id) {
        if (op === 'killTray') {
            const item = this.items.find((v) => v.uid === id);
            // Resolve the owner again immediately before acting on a menu item.
            if (item)
                this.pid(item.indicator.busName, (pid) => {
                    if (
                        pid === id &&
                        this.items.includes(item) &&
                        pid !== new Gio.Credentials().get_unix_pid()
                    )
                        run(['/usr/bin/kill', '-TERM', '--', String(pid)]);
                });
            return true;
        }
        if (op !== 'tray' && op !== 'trayMenu') return false;
        const item = this.items[id];
        if (!item) return true;
        if (op === 'trayMenu' || item.indicator.supportsActivation === false) item.a.menu?.toggle();
        else {
            const [x, y] = global.get_pointer();
            item.indicator.open(x, y, global.get_current_time()).catch(() => item.a.menu?.toggle());
        }
        return true;
    }
    destroy() {
        this.cancel.cancel();
        this.wait?.();
        this.watchers.clear();
        this.clear();
        this.items = [];
    }
}
