import { fontStyle } from './paint.js';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import GdkPixbuf from 'gi://GdkPixbuf';
import { actor, css } from './glass.js';
import { now, Track } from './motion.js';
import { schedule } from './desktop.js';

const root = 'org.mpris.MediaPlayer2';
const path = '/org/mpris/MediaPlayer2';
const player = root + '.Player';
const props = 'org.freedesktop.DBus.Properties';
const bus = 'org.freedesktop.DBus';
const dbus = Gio.DBus.session;

export class Media {
    constructor(shell) {
        this.shell = shell;
        this.players = new Map();
        this.waves = new Map();
        this.titles = new Map();
        this.serial = 0;
        this.cancel = new Gio.Cancellable();
        this.ids = [];
    }
    call(dest, iface, method, args = null, done = null) {
        dbus.call(
            dest,
            dest === bus ? '/org/freedesktop/DBus' : path,
            iface,
            method,
            args,
            null,
            Gio.DBusCallFlags.NO_AUTO_START,
            4000,
            this.cancel,
            (b, r) => {
                if (this.cancel.is_cancelled()) return;
                let result;
                try {
                    result = b.call_finish(r).recursiveUnpack();
                } catch {
                    return;
                }
                done?.(...result);
            },
        );
    }
    watch() {
        const sub = (dest, iface, name, p, fn) =>
            this.ids.push(
                dbus.signal_subscribe(dest, iface, name, p, null, 0, (_, sender, _p, _i, _s, args) =>
                    fn(sender, ...args.recursiveUnpack()),
                ),
            );
        sub(bus, bus, 'NameOwnerChanged', null, (_, name, previous, next) => {
            if (!name.startsWith(root + '.')) return;
            this.players.delete(name);
            if (next) this.add(name, next);
            this.publish();
        });
        sub(null, props, 'PropertiesChanged', path, (sender, iface, changes) => {
            if (
                iface !== player ||
                !['Metadata', 'PlaybackStatus', 'CanPlay', 'CanGoNext', 'CanGoPrevious'].some(
                    (k) => k in changes,
                )
            )
                return;
            for (const p of this.players.values()) if (p.owner === sender) this.refresh(p);
        });
        sub(null, player, 'Seeked', path, (sender, pos) => {
            for (const p of this.players.values())
                if (p.owner === sender) {
                    p.meta.Position = pos;
                    p.time = now();
                    this.publish();
                }
        });
        this.call(bus, bus, 'ListNames', null, (names) => {
            for (const name of names.filter((n) => n.startsWith(root + '.')))
                this.call(bus, bus, 'GetNameOwner', new GLib.Variant('(s)', [name]), (owner) =>
                    this.add(name, owner),
                );
        });
    }
    add(name, owner) {
        if (!this.enabled || this.players.has(name)) return;
        const p = {
            name,
            owner,
            key: ++this.serial,
            meta: {},
            app: name.slice(root.length + 1).split('.')[0],
        };
        this.players.set(name, p);
        this.call(name, props, 'GetAll', new GLib.Variant('(s)', [root]), (base) => {
            p.app = base.DesktopEntry || p.app;
            if (this.shell.appSystem.lookup_app(p.app + '.desktop')) p.app += '.desktop';
            this.publish();
        });
        this.refresh(p);
    }
    refresh(p) {
        this.call(p.name, props, 'GetAll', new GLib.Variant('(s)', [player]), (m) => {
            if (this.players.get(p.name) !== p) return;
            const justPlayed = p.meta.PlaybackStatus !== 'Playing' && m.PlaybackStatus === 'Playing';
            p.meta = m;
            p.time = now();
            if (justPlayed) this.current = p;
            this.publish();
        });
    }
    publish() {
        const items = [...this.players.values()].filter(
            (p) => p.meta.Metadata && p.meta.PlaybackStatus !== 'Stopped',
        );
        const active = items.find((p) => p.meta.PlaybackStatus === 'Playing');
        if (!items.includes(this.current)) this.current = active ?? items[0];
        const p = this.current;
        const players = items.map(({ key, app, meta: m }) => ({
            key,
            app,
            playing: m.PlaybackStatus === 'Playing',
            can_play_pause: !!(m.CanPause || m.CanPlay),
            can_prev: !!m.CanGoPrevious,
            can_next: !!m.CanGoNext,
        }));
        let track = null,
            cover = null;
        if (p) {
            const m = p.meta,
                d = m.Metadata;
            const playing = m.PlaybackStatus === 'Playing';
            const position = Number(m.Position ?? 0) / 1e6 + (playing ? (now() - p.time) / 1000 : 0);
            track = {
                app: p.app,
                title: d['xesam:title'] ?? '',
                artist: d['xesam:artist']?.join?.(', ') ?? '',
                playing,
                position,
                duration: Number(d['mpris:length'] ?? 0) / 1e6,
                can_next: !!m.CanGoNext,
                can_prev: !!m.CanGoPrevious,
                can_seek: !!m.CanSeek,
                sources: items.length,
            };
            if (d['mpris:artUrl']?.startsWith('file:')) cover = d['mpris:artUrl'];
        }
        this.shell.send({ op: 'state', players, track, cover });
        if (cover && cover !== this.cover) this.sample(cover);
        this.cover = cover;
    }
    sample(uri) {
        Gio.File.new_for_uri(uri).read_async(0, this.cancel, (f, res) => {
            let stream;
            try {
                stream = f.read_finish(res);
            } catch {
                return;
            }
            GdkPixbuf.Pixbuf.new_from_stream_at_scale_async(stream, 48, 48, false, this.cancel, (_, r) => {
                if (this.cancel.is_cancelled() || uri !== this.cover) return;
                let pix;
                try {
                    pix = GdkPixbuf.Pixbuf.new_from_stream_finish(r);
                } catch {
                    return;
                } finally {
                    stream.close(null);
                }
                if (!pix.get_has_alpha()) pix = pix.add_alpha(false, 0, 0, 0);
                this.shell.send({ op: 'state', album: GLib.base64_encode(pix.get_pixels()) });
            });
        });
    }
    effect(op, id) {
        if (op !== 'seek' && op !== 'media') return false;
        let p = this.current;
        if (!p) return true;
        if (id === 'Other' || id?.Source !== undefined) {
            const items = [...this.players.values()].filter(
                (v) => v.meta.Metadata && v.meta.PlaybackStatus !== 'Stopped',
            );
            this.current = items[id?.Source ?? (items.indexOf(p) + 1) % items.length];
            this.publish();
            return true;
        }
        if (id?.Preview) {
            const [key, cmd] = id.Preview;
            p = [...this.players.values()].find((v) => v.key === key);
            id = cmd;
            if (!p) return true;
        }
        if (op === 'seek' || id?.Seek !== undefined) {
            const target = p.meta.Metadata['mpris:trackid'];
            if (target)
                this.call(
                    p.name,
                    player,
                    'SetPosition',
                    new GLib.Variant('(ox)', [target, Math.round((id.Seek ?? id) * 1e6)]),
                );
        } else this.call(p.name, player, { Toggle: 'PlayPause', Prev: 'Previous' }[id] ?? id);
        return true;
    }
    wave(parent, plane, [[x, y, w, h], color], offset) {
        const step = w / 5,
            width = Math.max(2, Math.round(step * 0.62));
        const bars = Array.from({ length: 5 }, (_, i) =>
            actor(parent, {
                x: x + Math.round(i * step + (step - width) / 2),
                width,
                height: width,
                y: y - offset + (h - width) / 2,
                style: 'background-color:' + css(color) + ';border-radius:' + width / 2 + 'px;',
            }),
        );
        const track = new Track(plane.clock, Array(5).fill(0), (...levels) => {
            levels.forEach((level, i) => {
                const height = width + (h - width) * Math.max(0, Math.min(1, level));
                bars[i].height = height;
                bars[i].y = y - offset + (h - height) / 2;
            });
        });
        this.waves.set(track, plane);
        parent.connect('destroy', () => {
            track.stop();
            this.waves.delete(track);
        });
    }
    levels(values) {
        for (const [track, p] of this.waves) if (!p.edge?.hidden) track.go(values, p.theme.motion.follow);
    }
    monitor(sink) {
        this.proc?.force_exit();
        this.proc = null;
        this.sink = sink;
        this.fallback?.();
        this.fallback = null;
        if (!sink) {
            this.levels(Array(5).fill(0));
            return;
        }
        let last = 0;
        // A player routed to a different sink, muted or between tracks still
        // gets a subdued playing cue, never an invented loud spectrum.
        const quiet = () => {
            if (now() - last > 300)
                this.levels(
                    Array.from({ length: 5 }, (_, i) => 0.13 + 0.085 * Math.sin(now() * 0.005 + i * 1.4)),
                );
            schedule(this, 'fallback', 140, quiet);
        };
        quiet();
        if (sink === true) return;
        const p = Gio.Subprocess.new(
            [this.shell.path + '/smoothd', '--wave', sink + '.monitor'],
            Gio.SubprocessFlags.STDOUT_PIPE,
        );
        this.proc = p;
        const input = new Gio.DataInputStream({ base_stream: p.get_stdout_pipe() });
        const next = () =>
            input.read_line_async(0, this.cancel, (stream, r) => {
                if (this.proc !== p) return;
                let line;
                try {
                    [line] = stream.read_line_finish_utf8(r);
                } catch {
                    return;
                }
                if (!line) {
                    this.proc = null;
                    return;
                }
                const levels = JSON.parse(line);
                if (levels.some((v) => v > 0)) last = now();
                this.levels(levels);
                next();
            });
        next();
    }
    configure(data) {
        if (this.enabled !== data.media) {
            this.enabled = data.media;
            if (this.enabled) this.watch();
            else {
                this.unsubscribe();
                this.publish();
            }
        }
        this.visibility();
    }
    visibility() {
        const data = this.shell.data;
        if (!data || this.cancel.is_cancelled()) return;
        const visible = (p) => p.root.visible && !p.edge?.hidden;
        for (const [p, update] of this.titles.values()) update(visible(p));
        const sink =
            data.playing && data.theme.motion.follow && [...this.waves.values()].some(visible)
                ? this.shell.services.sinkName || true
                : null;
        if (sink !== this.sink) this.monitor(sink);
        const progress =
            data.playing && data.panel === 'Home' && [...this.shell.planes.values()].some(visible);
        if (progress && !this.progress)
            schedule(this, 'progress', 1000, () => this.shell.send({ op: 'tick' }));
        if (!progress) {
            this.progress?.();
            this.progress = null;
        }
    }
    unsubscribe() {
        for (const id of this.ids.splice(0)) dbus.signal_unsubscribe(id);
        this.players.clear();
    }
    destroy() {
        this.cancel.cancel();
        this.progress?.();
        this.unsubscribe();
        this.monitor(null);
    }
}

export function marquee(parent, plane, [[x, y, w, h], title, size, weight, color], offset) {
    const frame = actor(parent, { x, y: y - offset, width: w, height: h, clip_to_allocation: true });
    const label = new St.Label({
        text: title,
        style:
            fontStyle(plane.theme.family) +
            'font-size:' +
            size +
            'px;font-weight:' +
            weight +
            ';color:' +
            css(color) +
            ';',
    });
    frame.add_child(label);
    const length = label.get_preferred_width(-1)[1] + 36;
    label.y = (h - label.get_preferred_height(-1)[1]) / 2;
    const again = new Clutter.Clone({ source: label, x: length, y: label.y });
    frame.add_child(again);
    const start = now();
    const tick = (at) => {
        const shift = Math.max(0, (((at - start) / 1000) % (3 + length / 32)) - 3) * 32;
        label.x = -shift;
        again.x = length - shift;
        return true;
    };
    const titles = plane.shell.media.titles;
    let stop = null;
    const update = (visible) => {
        if (visible && !stop) stop = plane.clock.run(tick);
        if (!visible && stop) {
            stop();
            stop = null;
        }
    };
    titles.set(parent, [plane, update]);
    parent.connect('destroy', () => {
        update(false);
        titles.delete(parent);
    });
}
