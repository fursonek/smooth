import { marquee } from './media.js';
import { button, magnify } from './touch.js';
import { Edge } from './desktop.js';
import Clutter from 'gi://Clutter';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { Clock, Track } from './motion.js';
import { Glass, actor, place, css, Rounded, ScrollFade } from './glass.js';
import { paint, fontStyle } from './paint.js';

class View extends Glass {
    constructor(plane, layer) {
        super(plane, layer.slot, [...layer.r, layer.radius]);
        this.shell = plane.shell;
        this.sprites = new Map();
        this.editors = new Map();
        this.content.accessible_name = layer.title;
        this.content.connect('scroll-event', (_, e) => {
            const direction = e.get_scroll_direction();
            const delta =
                direction === Clutter.ScrollDirection.SMOOTH
                    ? e.get_scroll_delta()[1]
                    : direction === Clutter.ScrollDirection.UP
                      ? -1
                      : 1;
            if (
                this.layer.island &&
                (this.slot === 'Desktops' || this.shell.data.bar.scrolling === 'desktops')
            ) {
                const wm = global.workspace_manager;
                const i = Math.max(
                    0,
                    Math.min(wm.n_workspaces - 1, wm.get_active_workspace_index() + Math.sign(delta)),
                );
                wm.get_workspace_by_index(i)?.activate(global.get_current_time());
            } else if (this.layer.island) {
                const service = this.shell.services;
                const sink = service.mixer.get_default_sink();
                if (sink)
                    service.effect(
                        'volume',
                        Math.max(
                            0,
                            Math.min(1, sink.volume / service.mixer.get_vol_max_norm() + delta * 0.05),
                        ),
                    );
            } else if (
                this.layer.view === 'Calendar' ||
                (this.layer.view === 'Home' && !this.layer.body && this.shell.data.home.calendar)
            )
                this.shell.send({ op: 'leaf', delta });
            else if (this.layer.body)
                this.shell.send({ op: 'scroll', key: this.layer.key, delta: delta * 52 });
            return Clutter.EVENT_STOP;
        });
        this.content.connect('enter-event', () => {
            if (this.slot === 'Preview') this.shell.hidePreview?.();
            return Clutter.EVENT_PROPAGATE;
        });
        this.content.connect('leave-event', () => {
            if (this.slot === 'Preview') this.shell.deferPreview();
            if (this.slot === 'Apps') magnify(this, null);
            return Clutter.EVENT_PROPAGATE;
        });
        this.content.connect('motion-event', (_, e) => {
            const [, x, y] = this.content.transform_stage_point(...e.get_coords());
            if (this.slot === 'Apps') magnify(this, this.plane.vertical ? y : x);
            return Clutter.EVENT_PROPAGATE;
        });
        this.content.connect('button-press-event', (_, e) => {
            if (e.get_button() === 3 && this.layer.island) {
                const [x, y] = this.plane.root.transform_stage_point(...e.get_coords()).slice(1);
                this.shell.send({
                    op: 'menu',
                    monitor: plane.monitor.index,
                    x: x / plane.scale,
                    y: y / plane.scale,
                });
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        this.update(layer);
    }
    align(w, h) {
        if (!this.layer || !this.page) return;
        const [, , width, height] = this.layer.r;
        if (this.plane.vertical)
            this.page.set_position((w - width) * (this.plane.top ? 0 : 1), (h - height) / 2);
        else this.page.set_position((w - width) / 2, (h - height) * (this.plane.top ? 0 : 1));
    }
    update(layer) {
        const previous = this.layer;
        this.layer = layer;
        const [, , w, h] = layer.r;
        const { clock, theme: t } = this.plane;
        this.target([...layer.r, layer.radius]);
        // Position-only layout changes must keep the existing entries, drag
        // surfaces, focus and press handlers (including a held mouse button).
        if (
            this.paintedTheme === t &&
            previous?.view === layer.view &&
            previous.r[2] === w &&
            previous.r[3] === h &&
            JSON.stringify(previous.content) === JSON.stringify(layer.content) &&
            JSON.stringify(previous.body) === JSON.stringify(layer.body)
        )
            return;
        this.paintedTheme = t;
        if (!this.page) this.page = actor(this.content);
        this.page.set_size(w, h);
        this.align(this.current[2], this.current[3]);
        const active = global.stage.get_key_focus()?.smooth;
        this.restoreFocus = active?.view === this && this.view === layer.view ? active.s.id : null;
        const old = this.surface;
        this.surface = actor(this.page, { width: w, height: h });
        if (old) {
            if (this.view !== layer.view && t.motion.enter) {
                old.reactive = false;
                this.retire?.();
                const initial = old.opacity;
                const remove = () => {
                    this.retire = null;
                    old.destroy();
                };
                const cancel = clock.during(
                    t.motion.leave,
                    (u) => (old.opacity = Math.round(initial * (1 - u))),
                    remove,
                );
                if (t.motion.leave)
                    this.retire = () => {
                        cancel();
                        remove();
                    };
                const surface = this.surface;
                this.enter?.();
                this.enter = clock.during(t.motion.enter, (u) => (surface.opacity = Math.round(255 * u)));
            } else {
                this.enter?.();
                old.destroy();
            }
        }
        this.view = layer.view;
        const keep = new Set();
        this.section(this.surface, layer.content, w, h, 0, 0, 0, keep);
        if (layer.body) {
            const {
                frame: [x, y, bw, bh],
                at,
                content,
            } = layer.body;
            const viewport = actor(this.surface, { x, y, width: bw, height: bh, clip_to_allocation: true });
            if (layer.body.total > bh) {
                const fade = new ScrollFade();
                viewport.add_effect(fade);
                fade.edges(bh, at, layer.body.total, 23 * t.density);
            }
            this.section(viewport, content, bw, bh, at, x, y, keep);
        }
        for (const [k, e] of this.editors)
            if (!keep.has(k)) {
                e.destroy();
                this.editors.delete(k);
            }
        const sprites = layer.content.sprites;
        for (const [key, s] of this.sprites)
            if (!sprites.some((v) => v.key === key)) {
                s.cancelHop?.();
                s.track.stop();
                s.outer.destroy();
                this.sprites.delete(key);
            }
        for (const s of sprites) {
            let node = this.sprites.get(s.key);
            const [x, y, sw, sh] = s.r.map(Math.round);
            if (!node) {
                const outer = actor(this.page);
                const inner = actor(outer);
                outer.set_pivot_point(0.5, 0.5);
                inner.set_pivot_point(0.5, 0.5);
                const track = new Track(clock, [x, y, sw, sh, 1], (px, py, width, height, z) => {
                    place(outer, [px, py, width, height]);
                    outer.set_scale(z, z);
                });
                node = { track, outer, inner };
                this.sprites.set(s.key, node);
            }
            node.sprite = s;
            this.page.set_child_above_sibling(node.outer, null);
            node.inner.set_size(sw, sh);
            node.inner.destroy_all_children();
            paint(node.inner, this.plane, s.ops, sw, sh);
            node.track.go([x, y, sw, sh, 1], t.motion.follow);
        }
    }
    section(parent, d, w, h, offset, dx, dy, keep) {
        const t = this.plane.theme;
        if (d.ring) {
            const [[x, y, rw, rh], r] = d.ring;
            const ring = actor(parent, {
                style: 'background-color:' + css(t.glow) + ';border-radius:' + r + 'px;',
            });
            place(ring, [x, y - offset, rw, rh]);
        }
        paint(parent, this.plane, d.ops, w, h, offset);
        if (d.wave) this.shell.media.wave(parent, this.plane, d.wave, offset);
        if (d.marquee) marquee(parent, this.plane, d.marquee, offset);
        for (const [id, r] of d.thumbs) {
            const source = this.shell.windows.get(id)?.get_compositor_private();
            if (!source) continue;
            const [x, y, tw, th] = r;
            const z = Math.min(tw / source.width, th / source.height);
            const snapshot = this.shell.desktop.snapshots.get(id);
            const clone =
                snapshot && this.shell.windows.get(id)?.minimized
                    ? new Clutter.Actor({ content: snapshot, width: source.width, height: source.height })
                    : new Clutter.Clone({ source });
            clone.set_position(x + (tw - source.width * z) / 2, y + (th - source.height * z) / 2 - offset);
            clone.set_scale(z, z);
            parent.add_child(clone);
        }
        for (const s of d.spots) {
            if (s.field) continue;
            const b = button(parent, this, s, offset);
            if (this.restoreFocus === s.id) b.grab_key_focus();
        }
        for (const e of d.edits) {
            const [x, y, bw, bh] = e.r;
            if (y + bh <= offset || y >= offset + h) continue;
            let input = this.editors.get(e.name);
            if (!input) {
                input = new St.Entry({
                    can_focus: true,
                    accessible_name: e.hint,
                    hint_text: e.hint,
                    text: e.text,
                });
                this.editors.set(e.name, input);
                this.page.add_child(input);
                const ct = input.clutter_text;
                if (e.name === 'WifiPassword') ct.set_password_char('•'.codePointAt(0));
                ct.connect('text-changed', () => {
                    if (!input.syncing) this.shell.send({ op: 'edit', key: e.name, text: ct.get_text() });
                });
                ct.connect('key-focus-in', () => this.shell.send({ op: 'focus', key: e.name }));
                ct.connect('activate', () => this.shell.send({ op: 'submit', key: e.name }));
            }
            keep.add(e.name);
            if (input.hint_actor) input.hint_actor.style = 'color:' + css({ ...t.text, a: 0.7 }) + ';';
            input.style =
                fontStyle(t.family) +
                'background-color:transparent;box-shadow:none;border:none;padding:0;font-size:' +
                e.size +
                'px;color:' +
                css(t.text) +
                ';';
            place(input, [x + dx, y + dy - offset, bw, bh].map(Math.round));
            this.page.set_child_above_sibling(input, null);
            if (!e.focus && e.name !== 'WifiPassword' && input.text !== e.text) {
                input.syncing = true;
                input.text = e.text;
                input.syncing = false;
            }
            if (e.focus && !input.clutter_text.has_key_focus() && this.restoreFocus === null)
                input.grab_key_focus();
        }
    }
    destroy() {
        this.closing = true;
        this.enter?.();
        this.retire?.();
        for (const n of this.sprites.values()) {
            n.cancelHop?.();
            n.track.stop();
        }
        super.destroy();
    }
}

export class Plane {
    constructor(shell, monitor, data) {
        this.shell = shell;
        this.monitor = monitor;
        this.root = new St.Widget({
            visible: !Main.sessionMode.isLocked,
            x: monitor.x,
            y: monitor.y,
            width: monitor.width,
            height: monitor.height,
            clip_to_allocation: true,
        });
        Main.layoutManager.addChrome(this.root, { trackFullscreen: true });
        this.clock = new Clock(this.root);
        this.base = actor(this.root);
        this.frost = actor(this.root);
        this.views = new Map();
        this.configure(data);
        this.edge = new Edge(this);
        if (!shell.trial) {
            const name = Main.layoutManager.monitors.length > 1 ? 'Smooth ' + (monitor.index + 1) : 'Smooth';
            Main.ctrlAltTabManager.addGroup(this.root, name, 'view-app-grid-symbolic', {
                focusCallback: () => {
                    if (this.edge.fullscreen || Main.sessionMode.isLocked) return;
                    if (this.edge.hidden) this.edge.reveal();
                    global.stage.set_key_focus(null);
                    this.root.navigate_focus(null, St.DirectionType.TAB_FORWARD, false);
                },
            });
        }
    }
    roundImage(a, w, h, q) {
        const apply = () => {
            const effect = new Rounded();
            a.add_effect(effect);
            effect.clearTint();
            effect.shape(w, h, q);
        };
        if (a.content) apply();
        else {
            const id = a.connect('notify::content', () => {
                if (a.content) {
                    a.disconnect(id);
                    apply();
                }
            });
        }
    }
    configure(data) {
        const { scale: k, theme: t } = data;
        const resized = this.scale !== k;
        this.scale = k;
        this.vertical = ['left', 'right'].includes(data.bar.edge);
        this.top = ['top', 'left'].includes(data.bar.edge);
        const changed = JSON.stringify(t) !== JSON.stringify(this.theme);
        this.theme = changed ? t : this.theme;
        if (resized)
            for (const group of [this.base, this.frost]) {
                group.set_size(this.monitor.width / k, this.monitor.height / k);
                group.set_scale(k, k);
            }
        if (changed) for (const view of this.views.values()) view.restyle();
        for (const [key, view] of this.views)
            if (!data.keys.includes(key)) {
                view.destroy();
                this.views.delete(key);
            }
        for (const layer of data.layers.filter((l) => l.monitor === this.monitor.index)) {
            const view = this.views.get(layer.key);
            if (view) view.update(layer);
            else this.views.set(layer.key, new View(this, layer));
        }
    }
    backing(active, rect) {
        if (active) {
            if (!this.band) {
                this.band = new Glass(this, 'Band', rect);
                this.band.content.reactive = false;
                this.base.set_child_below_sibling(this.band.root, null);
            } else if (this.bandTheme !== this.theme) this.band.restyle();
            this.bandTheme = this.theme;
            this.band.target(rect);
            this.band.root.show();
        } else if (this.band) {
            this.band.destroy();
            this.band = null;
        }
        for (const view of this.views.values()) {
            const flat = active && view.layer.island;
            if (view.flat === flat) continue;
            view.flat = flat;
            view.clip.visible = !flat;
            view.shadow.visible = !flat;
        }
    }
    destroy() {
        this.band?.destroy();
        this.edge.destroy();
        this.closing = true;
        this.clock.destroy();
        for (const view of this.views.values()) view.destroy();
        this.views.clear();
        Main.layoutManager.removeChrome(this.root);
        this.root.destroy();
    }
}
