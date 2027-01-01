import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { run } from './actions.js';
import { schedule } from './desktop.js';

const minutes = { weather: 20, calendar: 30, github: 60, limits: 5, update: 360 };
export class Sources {
    constructor(shell) {
        this.shell = shell;
        this.monitors = [];
        this.root = shell.session?.home || GLib.getenv('SMOOTH_HOME') || GLib.get_user_data_dir() + '/smooth';
        const config =
            shell.session?.home || GLib.getenv('SMOOTH_HOME') || GLib.get_user_config_dir() + '/smooth';
        this.watch(config + '/config.toml', () => shell.send({ op: 'reload' }));
        const recent = GLib.get_user_data_dir() + '/recently-used.xbel';
        this.watch(recent, () => this.recent(recent));
        this.recent(recent);
        this.wallpapers();
        this.job('games');
    }
    watch(path, fn, directory = false) {
        const file = Gio.File.new_for_path(path);
        const m = directory ? file.monitor_directory(0, null) : file.monitor_file(0, null);
        const key = 'watch' + this.monitors.length;
        m.connect('changed', () => schedule(this, key, 450, fn));
        this.monitors.push([key, m]);
    }
    recent(path) {
        const f = new GLib.BookmarkFile();
        try {
            f.load_from_file(path);
            const recent = f
                .get_uris()
                .filter((uri) => uri.startsWith('file:') && !f.get_is_private(uri))
                .map((uri) => [uri, f.get_modified_date_time(uri).to_unix()])
                .sort((a, b) => b[1] - a[1])
                .slice(0, 48)
                .map(([uri]) => Gio.File.new_for_uri(uri))
                .filter((g) => g.get_path())
                .map((g) => [g.get_basename(), g.get_path()]);
            this.shell.send({ op: 'state', recent });
        } catch {}
    }
    wallpapers() {
        const files = [];
        const pictures = GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_PICTURES);
        for (const path of [
            '/usr/share/backgrounds',
            GLib.get_user_data_dir() + '/backgrounds',
            pictures ? pictures + '/Wallpapers' : null,
        ]) {
            if (!path) continue;
            const dir = Gio.File.new_for_path(path);
            dir.enumerate_children_async('standard::name', 0, 0, null, (d, r) => {
                let en;
                try {
                    en = d.enumerate_children_finish(r);
                } catch {
                    return;
                }
                en.next_files_async(500, 0, null, (e, res) => {
                    if (this.stopped) return;
                    for (const info of e.next_files_finish(res)) {
                        const name = info.get_name();
                        if (/\.(png|jpg|jpeg|webp)$/i.test(name)) files.push(path + '/' + name);
                    }
                    this.shell.send({ op: 'state', wallpapers: files.slice().sort() });
                });
            });
        }
    }
    job(key, query) {
        this.shell.send({ op: 'job', key, query });
    }
    configure(data) {
        const sources = data.sources;
        if (sources.downloads && !this.downloads) {
            const path = GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_DOWNLOAD);
            if (path && path !== GLib.get_home_dir() && GLib.file_test(path, GLib.FileTest.IS_DIR)) {
                this.downloads = Gio.File.new_for_path(path).monitor_directory(
                    Gio.FileMonitorFlags.WATCH_MOVES,
                    null,
                );
                this.downloads.connect('changed', (_, old, newFile, event) => {
                    if (event !== Gio.FileMonitorEvent.RENAMED || !newFile || Main.sessionMode.isLocked)
                        return;
                    this.shell.send({ op: 'download', key: old.get_basename(), path: newFile.get_path() });
                });
            }
        } else if (!sources.downloads && this.downloads) {
            this.downloads.cancel();
            this.downloads = null;
        }
        for (const [key, period] of Object.entries(minutes)) {
            const enabled = sources[key] && !(key === 'update' && this.shell.trial);
            if (enabled && !this[key]) {
                const refresh = () => {
                    this.job(key);
                    schedule(this, key, period * 60000, refresh);
                };
                refresh();
            } else if (!enabled && this[key]) {
                this[key]();
                this[key] = null;
            }
        }
        if (sources.agents && !this.agents) {
            this.agents = true;
            const root = GLib.getenv('T3CODE_HOME') || GLib.get_home_dir() + '/.t3';
            this.watch(
                root + '/userdata',
                () => {
                    if (this.shell.data.sources.agents) this.job('agents');
                },
                true,
            );
            this.job('agents');
        }
        if (sources.limits && !this.watching) {
            this.watching = true;
            const refresh = () => {
                if (this.shell.data.sources.limits) this.job('limits');
            };
            this.watch(this.root + '/claude.json', refresh);
            this.watch(
                (GLib.getenv('T3CODE_HOME') || GLib.get_home_dir() + '/.t3') + '/caches',
                refresh,
                true,
            );
            this.watch(GLib.get_user_config_dir() + '/Claude/plan-usage-history.json', refresh);
        }
    }
    effect(op, id) {
        if (op === 'towns')
            schedule(this, 'find', 280, () => {
                if (id.length > 1) this.job('towns', id);
            });
        else if (op === 'claude')
            run([this.shell.path + '/smoothd', '--claude', id ? 'on' : 'off'], (_, ok, err) => {
                if (!ok) Main.notifyError('Smooth', err);
                else this.job('limits');
            });
        else return false;
        return true;
    }
    destroy() {
        this.stopped = true;
        this.downloads?.cancel();
        for (const [key, m] of this.monitors) {
            m.cancel();
            this[key]?.();
        }
        for (const key of [...Object.keys(minutes), 'find']) this[key]?.();
    }
}
