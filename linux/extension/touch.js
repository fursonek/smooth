import Atk from 'gi://Atk';
import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { actor, css, place } from './glass.js';
import { Track, now } from './motion.js';
import { drawing, rounded } from './paint.js';
import { schedule } from './desktop.js';

const clamp = (x, a, b) => Math.min(Math.max(x, a), Math.max(a, b));
const inside = ([x, y], a) => {
    const [ok, dx, dy] = a.transform_stage_point(x, y);
    return ok && dx >= 0 && dy >= 0 && dx < a.width && dy < a.height;
};
function hit(view, spot, button = 1, pointer = global.get_pointer(), value = spot.value) {
    const { monitor: m, scale } = view.plane;
    return {
        op: 'hit',
        key: view.layer.key,
        id: spot.id,
        monitor: m.index,
        button,
        jumps:
            button === 3 && spot.app && view.shell.data.bar.jumps
                ? (() => {
                      const info = view.shell.appSystem.lookup_app(spot.app)?.get_app_info();
                      return (info?.list_actions() ?? []).map((key) => [key, info.get_action_name(key)]);
                  })()
                : [],
        x: (pointer[0] - m.x) / scale,
        y: (pointer[1] - m.y) / scale,
        value,
    };
}

function ripple(view, button, radius, x, y) {
    const { clock, theme } = view.plane;
    const duration = theme.motion.bloom;
    if (!duration) return;
    const w = button.width,
        h = button.height;
    const r = Math.hypot(Math.max(x, w - x), Math.max(y, h - y));
    let progress = 0;
    const a = drawing(button, [0, 0, w, h], (cr) => {
        rounded(cr, [0, 0, w, h], radius);
        cr.clip();
        const g = new Cairo.RadialGradient(x, y, 0, x, y, Math.max(0.01, r * (1 - (1 - progress) ** 3)));
        for (const [stop, k] of [
            [0, 1],
            [0.35, 0.62],
            [0.7, 0.18],
            [1, 0],
        ])
            g.addColorStopRGBA(stop, 1, 1, 1, k * (1 - progress) * 0.32);
        cr.setSource(g);
        cr.paint();
    });
    const cancel = clock.during(
        duration,
        (u) => {
            progress = u;
            a.queue_repaint();
        },
        () => a.destroy(),
    );
    a.connect('destroy', cancel);
}

function cubic(t, x1, y1, x2, y2) {
    const at = (p, a, b) => 3 * p * (1 - p) * ((1 - p) * a + p * b) + p ** 3;
    let lo = 0,
        hi = 1;
    for (let i = 0; i < 11; i++) {
        const p = (lo + hi) / 2;
        if (at(p, x1, x2) < t) lo = p;
        else hi = p;
    }
    return at((lo + hi) / 2, y1, y2);
}
function curve(t, initial, keys) {
    let last = 0;
    for (const [end, to, rise] of keys) {
        if (t <= end) {
            const u = (t - last) / (end - last);
            return (
                initial +
                (to - initial) * (rise ? cubic(u, 0.2, 0.75, 0.45, 1) : cubic(u, 0.55, 0, 0.8, 0.25))
            );
        }
        last = end;
        initial = to;
    }
    return initial;
}
export function hop(view, id) {
    if (view?.shell.data.bar.hop === false) return;
    const node = view.sprites.get(id),
        duration = view.plane.theme.motion.hop;
    if (!node || !duration) return;
    node.cancelHop?.();
    const start = now(),
        count = [...view.shell.windows.values()].filter(
            (w) => view.shell.tracker.get_window_app(w)?.get_id() === id,
        ).length;
    const finish = () => {
        node.inner.set_translation(0, 0, 0);
        node.inner.set_scale(1, 1);
    };
    const cancel = view.plane.clock.run((at) => {
        const elapsed = at - start;
        const t = (elapsed % (duration + 170)) / duration;
        if (
            elapsed > 10000 ||
            [...view.shell.windows.values()].filter(
                (w) => view.shell.tracker.get_window_app(w)?.get_id() === id,
            ).length > count
        ) {
            finish();
            return false;
        }
        const y = curve(t, 0, [
            [0.08, 0],
            [0.36, -15, true],
            [0.64, 0],
            [0.8, -2.4, true],
            [1, 0],
        ]);
        const offset = view.plane.top ? -y : y;
        node.inner.set_translation(view.plane.vertical ? offset : 0, view.plane.vertical ? 0 : offset, 0);
        node.inner.set_scale(
            curve(t, 1, [
                [0.08, 1.08],
                [0.24, 0.95, true],
                [0.6, 0.98],
                [0.7, 1.1, true],
                [1, 1, true],
            ]),
            curve(t, 1, [
                [0.08, 0.88],
                [0.24, 1.07, true],
                [0.6, 1.02],
                [0.7, 0.88, true],
                [1, 1, true],
            ]),
        );
        return true;
    });
    node.cancelHop = () => {
        cancel();
        finish();
    };
}

export function magnify(view, x) {
    for (const s of view.sprites.values()) {
        if (!s.sprite.grow) continue;
        const r = s.sprite.r;
        const axis = +view.plane.vertical;
        const near =
            x === null || !view.shell.data.bar.magnify
                ? 0
                : Math.max(0, 1 - Math.abs(r[axis] + r[axis + 2] / 2 - x) / 92);
        const zoom =
            1 +
            (Math.min(view.shell.data.bar.growth ?? 1.4, 47 / view.shell.data.bar.icon_size) - 1) *
                near *
                near *
                (3 - 2 * near);
        if (s.track.s[4].target !== zoom) s.track.go([...r, zoom], view.plane.theme.motion.follow);
    }
}

export function button(parent, view, s, offset) {
    const { shell, plane } = view;
    const roles = {
        button: Atk.Role.PUSH_BUTTON,
        radio: Atk.Role.RADIO_BUTTON,
        toggle: Atk.Role.TOGGLE_BUTTON,
        slider: Atk.Role.SLIDER,
    };
    const name = s.label || s.tip || view.layer.title;
    const a = new St.Button({
        track_hover: true,
        can_focus: true,
        button_mask: 7,
        accessible_name: name,
        accessible_role: roles[s.role],
    });
    const [x, y, w, h] = s.r;
    a.smooth = { s, view };
    place(a, [x, y - offset, w, h]);
    a.set_pivot_point(0.5, 0.5);
    a.checked = s.on;
    if (s.role === 'slider') {
        const value = St.GenericAccessible.new_for_actor(a);
        a.set_accessible(value);
        value.connect('get-current-value', () => s.value);
        value.connect('get-minimum-value', () => 0);
        value.connect('get-maximum-value', () => 1);
        value.connect('get-minimum-increment', () => 0.05);
        value.connect('set-current-value', (_, v) =>
            shell.send(hit(view, s, 1, global.get_pointer(), clamp(v, 0, 1))),
        );
    }
    const acc = a.get_accessible();
    acc?.set_description(s.role === 'slider' ? Math.round(s.value * 100) + '%' : s.detail);
    const style = () => {
        const focus =
            a.has_key_focus() &&
            (shell.keys.keyboard || (s.role === 'radio' && view.view?.startsWith('Settings(')));
        const t = plane.theme;
        a.style =
            'border-radius:' +
            (s.glow ?? 0) +
            'px;background-color:' +
            (a.hover && s.glow ? css(t.glow) : 'transparent') +
            ';' +
            (focus ? 'border:2px solid ' + css(t.accent) + ';' : '');
    };
    a.connect('notify::hover', () => {
        style();
        if (s.window && view.slot === 'Preview' && shell.data.bar.peek) {
            shell.peek?.destroy();
            shell.peek = null;
            const w = shell.windows.get(s.window);
            const actor = w?.get_compositor_private();
            if (a.hover && actor && !w.minimized) {
                const clone = new Clutter.Clone({ source: actor, reactive: false, x: actor.x, y: actor.y });
                Main.uiGroup.add_child(clone);
                Main.uiGroup.set_child_below_sibling(clone, plane.root);
                shell.peek = clone;
                a.connect('destroy', () => {
                    if (shell.peek === clone) {
                        clone.destroy();
                        shell.peek = null;
                    }
                });
            }
        }
        if (a.hover && s.take) shell.exporter.prepare(view, s, a);
        if (view.layer.island && (s.app || (view.slot === 'Pill' && s.take))) {
            shell.hidePreview?.();
            if (a.hover) {
                const previews = shell.data.bar.previews;
                if (
                    s.app &&
                    (previews === 'never' ||
                        (previews === 'several' && shell.forApp(s.app, plane.monitor.index).length < 2))
                )
                    return;
                const [px, py] = global.get_pointer();
                schedule(shell, 'hover', 270, () =>
                    shell.send({
                        op: 'preview',
                        key: s.app ?? 'shot:',
                        monitor: plane.monitor.index,
                        x: (px - plane.monitor.x) / plane.scale,
                        y: (py - plane.monitor.y) / plane.scale,
                    }),
                );
            } else {
                shell.hover?.();
                shell.deferPreview();
            }
        }
    });
    a.smooth.restyle = style;
    a.connect('key-focus-in', style);
    a.connect('key-focus-out', style);
    const press = new Track(plane.clock, [1, 1], (sx, sy) => {
        const sprite = view.sprites.get(s.pic);
        (sprite?.inner ?? a).set_scale(sx, sy);
    });
    a.connect('notify::pressed', () => press.go(a.pressed ? [0.94, 0.87] : [1, 1], plane.theme.motion.press));
    a.connect('destroy', () => {
        press.stop();
        if (s.pic && !view.closing) view.sprites.get(s.pic)?.inner.set_scale(1, 1);
    });
    a.connect('button-press-event', (_, e) => {
        const [px, py] = e.get_coords();
        const [, bx, by] = a.transform_stage_point(px, py);
        ripple(view, a, s.glow ?? 8, bx, by);
        if (e.get_button() === 1) {
            shell.drag.begin(view, s, a, px, py);
            if (s.role === 'slider') return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    });
    a.connect('clicked', (_, which) => {
        if (shell.drag.suppress === a || s.role === 'slider') return;
        if (which === 3 && s.tray !== null && global.get_pointer()[2] & Clutter.ModifierType.SHIFT_MASK) {
            const msg = hit(view, s, which);
            shell.send({ ...msg, op: 'trayOptions', id: s.tray });
        } else if (s.app && which === 1 && global.get_pointer()[2] & Clutter.ModifierType.SHIFT_MASK) {
            shell.send({ op: 'app', key: s.app, new: true });
        } else shell.send(hit(view, s, which));
    });
    a.connect('scroll-event', (_, e) => {
        if (!s.app || shell.data.bar.wheel === 'nothing') return Clutter.EVENT_PROPAGATE;
        if (shell.data.bar.wheel === 'volume') {
            const service = shell.services;
            const stream = service.inputs?.get(s.app)?.[0];
            if (stream) {
                const sign = e.get_scroll_direction() === Clutter.ScrollDirection.UP ? 1 : -1;
                service.effect(
                    'mixer',
                    s.app,
                    Math.min(1, Math.max(0, stream.volume / service.mixer.get_vol_max_norm() + sign * 0.05)),
                );
            }
            return Clutter.EVENT_STOP;
        }
        const wins = shell.forApp(s.app, plane.monitor.index);
        if (wins.length) {
            const i = wins.indexOf(global.display.focus_window);
            const up = e.get_scroll_direction() === Clutter.ScrollDirection.UP;
            Main.activateWindow(wins[(i + 1 + (up ? wins.length - 2 : 0)) % wins.length]);
        }
        return Clutter.EVENT_STOP;
    });
    a.connect('key-press-event', (_, e) => {
        const k = e.get_key_symbol();
        if (
            k === Clutter.KEY_Menu ||
            (k === Clutter.KEY_F10 && e.get_state() & Clutter.ModifierType.SHIFT_MASK)
        ) {
            shell.send(hit(view, s, 3, a.get_transformed_position()));
            return Clutter.EVENT_STOP;
        }
        if (s.role === 'slider' && [Clutter.KEY_Left, Clutter.KEY_Right].includes(k)) {
            shell.send(
                hit(
                    view,
                    s,
                    1,
                    global.get_pointer(),
                    clamp(s.value + (k === Clutter.KEY_Left ? -0.05 : 0.05), 0, 1),
                ),
            );
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    });
    parent.add_child(a);
    style();
    return a;
}

export class Drag {
    constructor(shell) {
        this.shell = shell;
    }
    begin(view, s, a, x, y) {
        this.finish(false);
        this.suppress = null;
        if (this.shell.data.bar.locked && view.layer.island && !s.take && s.role !== 'slider') return;
        if (!s.tile && !s.app && !s.window && !s.take && !view.layer.island && s.role !== 'slider') return;
        this.press = { view, s, a, x, y };
        const [left] = a.get_transformed_position();
        const [width, height] = a.get_transformed_size();
        this.slide = (px) =>
            this.shell.send(
                hit(view, s, 1, [x, y], clamp((px - left - height / 2) / Math.max(1, width - height), 0, 1)),
            );
        if (s.role === 'slider') this.slide(x);
    }
    motion(x, y) {
        if (!this.press) return;
        const { view, s, a } = this.press;
        if (s.role === 'slider') {
            this.slide(x);
            return;
        }
        if (!this.card) {
            if (Math.hypot(x - this.press.x, y - this.press.y) < 7) return;
            this.suppress = a;
            this.shell.hover?.();
            this.shell.hidePreview?.();
            if (s.take) {
                this.shell.take?.(s.take, x, y);
                return;
            }
            this.grab = global.stage.grab(view.plane.root);
            this.card = new St.Widget({
                style: 'border-radius:16px;background-color:rgba(25,25,30,0.78);box-shadow:0 6px 16px rgba(0,0,0,0.35);',
            });
            Main.uiGroup.add_child(this.card);
            if (s.tile) {
                this.card.set_size(a.width, a.height);
                this.card.add_child(new St.Label({ text: s.label, x: 8, y: 8 }));
            } else if (s.window) {
                this.win = this.shell.windows.get(s.window);
                const source = this.win?.get_compositor_private();
                if (!source) {
                    this.finish(false);
                    return;
                }
                this.frame = this.win.get_frame_rect();
                const buffer = this.win.get_buffer_rect();
                const z = Math.min(300 / this.frame.width, 186 / this.frame.height);
                this.card.set_size(this.frame.width * z, this.frame.height * z);
                this.card.clip_to_allocation = true;
                const clone = new Clutter.Clone({ source });
                clone.set_position((buffer.x - this.frame.x) * z, (buffer.y - this.frame.y) * z);
                clone.set_scale(z, z);
                this.card.add_child(clone);
                this.outline = actor(Main.uiGroup, {
                    style:
                        'background:rgba(128,155,255,0.10);border:2px solid ' +
                        css(view.plane.theme.accent) +
                        ';border-radius:14px;',
                });
                Main.uiGroup.set_child_below_sibling(this.outline, this.card);
            } else {
                const source = s.app ? view.sprites.get(s.app)?.outer : view.root;
                if (!source) {
                    this.finish(false);
                    return;
                }
                this.card.set_size(source.width, source.height);
                this.card.add_child(new Clutter.Clone({ source }));
            }
        }
        this.card.set_position(x - this.card.width / 2, y - this.card.height / 2);
        const m = Main.layoutManager.monitors.find(
            (r) => x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height,
        );
        this.drop = null;
        if (!m) return;
        if (s.tile) {
            const find = (actor) =>
                actor.smooth?.s.tile && inside([x, y], actor)
                    ? actor
                    : actor.get_children().map(find).find(Boolean);
            const target = find(view.surface);
            if (!target || target === a) return;
            const [, u, v] = target.transform_stage_point(x, y);
            const group = Math.abs(u / target.width - 0.5) < 0.28 && Math.abs(v / target.height - 0.5) < 0.32;
            this.drop = () =>
                this.shell.send({
                    op: 'startDrop',
                    key: view.layer.key,
                    id: s.id,
                    target: target.smooth.s.id,
                    group,
                });
            return;
        }
        if (this.win) {
            this.outline.hide();
            if (
                inside([x, y], view.root) ||
                [...this.shell.planes.values()].some((p) =>
                    [...p.views.values()].some((v) => inside([x, y], v.root)),
                )
            )
                return;

            const area = Main.layoutManager.getWorkAreaForMonitor(m.index);
            // Mutter frame and work area are both logical, including fractional
            // scaling. Do not multiply a logical frame by the output scale twice.
            const width = Math.min(area.width, this.frame.width),
                height = Math.min(area.height, this.frame.height);
            const px = Math.round(clamp(x - width / 2, area.x, area.x + area.width - width));
            const py = Math.round(clamp(y - height / 2, area.y, area.y + area.height - height));
            place(this.outline, [px, py, width, height]);
            this.outline.show();
            const win = this.win;
            this.drop = () => {
                if (!this.shell.windows.has(s.window)) return;
                if (win.is_maximized()) win.unmaximize();
                if (win.get_monitor() !== m.index) win.move_to_monitor(m.index);
                const restored = win.get_frame_rect();
                const left = clamp(
                    x - restored.width / 2,
                    area.x,
                    Math.max(area.x, area.x + area.width - restored.width),
                );
                const top = clamp(
                    y - restored.height / 2,
                    area.y,
                    Math.max(area.y, area.y + area.height - restored.height),
                );
                win.move_frame(true, Math.round(left), Math.round(top));
                Main.activateWindow(win);
            };
        } else {
            const target = [...view.plane.views.values()].find(
                (v) => v.layer.island && inside([x, y], v.root),
            );
            if (!target) {
                if (!s.app && view.layer.island) {
                    const position = view.plane.vertical ? (y - m.y) / m.height : (x - m.x) / m.width;
                    const zone = position < 0.22 ? 'left' : position > 0.78 ? 'right' : 'middle';
                    this.drop = () => this.shell.send({ op: 'zone', key: view.slot, to: zone });
                }
                return;
            }
            let to = target.slot;
            if (s.app) {
                if (to !== 'Apps') return;
                to = [...target.sprites.values()].find((n) => n.sprite.grow && inside([x, y], n.outer))
                    ?.sprite.key;
                if (!to) return;
            }
            this.drop = () => this.shell.send({ op: 'reorder', apps: !!s.app, key: s.app ?? view.slot, to });
        }
    }
    finish(apply) {
        if (
            apply &&
            this.press?.s.role === 'slider' &&
            this.shell.data.quick.chime &&
            /Volume/i.test(this.press.s.label)
        )
            global.display.get_sound_player().play_from_theme('audio-volume-change', 'Smooth', null);
        if (apply) this.drop?.();
        this.grab?.dismiss();
        this.card?.destroy();
        this.outline?.destroy();
        this.grab = this.card = this.outline = this.drop = this.win = this.press = null;
    }
}
