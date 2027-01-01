import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import { actor, css } from './glass.js';
import { now, Track } from './motion.js';
import { schedule } from './desktop.js';

// A Wayland selection cannot start a drag. The actual button-down must be
// delivered to the wl_surface which asks to start it. During hover, put a
// transparent owned GTK surface *under* just the draggable part of a row.
// The visible card, all its other controls and the animation stay in Shell.
export class Export {
    constructor(shell) {
        this.shell = shell;
        global.display.connectObject(
            'window-created',
            (_, w) => {
                const b = this.bridge;
                if (!b || !b.client.owns_window(w)) return;
                // Classify the helper before Mutter maps it. A normal window
                // would steal focus from Home on hover and trigger dismissal.
                w.set_type(Meta.WindowType.DND);
                w.hide_from_window_list();
                b.win = w;

                schedule(this, 'position', 50, () => this.place(b));
            },
            this,
        );
    }
    prepare(view, s, a) {
        if (this.bridge?.a === a || this.bridge?.dragging || !s.take) return;
        this.stop();
        const id = (this.id = (this.id ?? 0) + 1);
        this.pending = { view, s, a, id };
        schedule(this, 'request', 45, () => this.shell.send({ op: 'dragData', id: s.take, request: id }));
        a.connect('destroy', () => {
            if (this.pending?.a === a) this.pending = null;
            if (this.bridge?.a === a && !this.bridge.dragging) this.stop();
        });
    }
    inside(b) {
        const [x, y] = global.get_pointer();
        const [, px, py] = b.a.transform_stage_point(x, y);
        return px >= 0 && py >= 0 && px < b.a.width && py < b.a.height;
    }
    effect(op, id, kind) {
        if (op !== 'dragData') return false;
        const b = this.pending;
        if (b?.id !== id || !this.inside(b) || this.bridge) return true;
        const [w, h] = b.a.get_transformed_size();
        if (w < 5 || h < 5) return true;
        this.pending = null;
        this.bridge = b;
        b.kind = kind;
        const launcher = new Gio.SubprocessLauncher({
            flags: Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE,
        });
        launcher.setenv('GDK_BACKEND', 'wayland', true);
        launcher.setenv('GSK_RENDERER', 'cairo', true);
        b.client = Meta.WaylandClient.new_subprocess(global.context, launcher, [
            this.shell.path + '/drag-source',
            String(Math.round(w)),
            String(Math.round(h)),
        ]);
        b.proc = b.client.get_subprocess();
        const input = b.proc.get_stdin_pipe();
        const data = new GLib.Bytes(new TextEncoder().encode(JSON.stringify(kind)));
        const write = (bytes) =>
            input.write_bytes_async(bytes, 0, null, (out, res) => {
                if (this.bridge !== b) return;
                try {
                    const n = out.write_bytes_finish(res);
                    if (n < bytes.get_size())
                        write(GLib.Bytes.new_from_bytes(bytes, n, bytes.get_size() - n));
                    else out.close(null);
                } catch {
                    this.stop();
                }
            });
        write(data);
        const stream = new Gio.DataInputStream({ base_stream: b.proc.get_stdout_pipe() });
        const next = () =>
            stream.read_line_async(0, null, (_, res) => {
                if (this.bridge !== b) return;
                let line;
                try {
                    [line] = stream.read_line_finish_utf8(res);
                } catch {}
                if (!line) {
                    this.stop();
                    return;
                }
                this.message(b, line);
                if (this.bridge === b) next();
            });
        next();
        schedule(this, 'timeout', 2200, () => {
            if (!b.placed) this.stop();
        });
        return true;
    }
    place(b) {
        if (this.bridge !== b) return;
        if (!this.inside(b) || !b.win) {
            this.stop();
            return;
        }
        const [x, y] = b.a.get_transformed_position();
        if (!b.win.get_frame_rect().width) {
            schedule(this, 'position', 30, () => this.place(b));
            return;
        }
        b.win.make_above();
        b.win.move_frame(true, Math.round(x), Math.round(y));
        b.placed = true;
        b.view.content.reactive = false;
        b.a.reactive = false;
        b.motion = global.stage.connect('captured-event', (_, e) => {
            if (
                e.type() === Clutter.EventType.MOTION &&
                !b.dragging &&
                !this.inside(b) &&
                !(e.get_state() & Clutter.ModifierType.BUTTON1_MASK)
            )
                this.stop();
            return Clutter.EVENT_PROPAGATE;
        });
    }
    owns(source) {
        const b = this.bridge;
        return !!b?.placed && (b.dragging || this.inside(b));
    }
    message(b, line) {
        if (line === 'begin') {
            b.dragging = true;
            this.shell.hover?.();
            this.shell.hidePreview?.();
            const { clock, theme } = b.view.plane;
            const [x, y] = global.get_pointer();
            const card = (b.card = actor(Main.uiGroup, {
                style:
                    'background-color:' +
                    css(theme.solid) +
                    ';border-radius:16px;box-shadow:0px 6px 16px rgba(0,0,0,0.25);',
            }));
            const [w, h] = b.a.get_transformed_size();
            card.set_size(Math.min(280, w), Math.min(h, 160));
            card.set_pivot_point(0.5, 0.5);
            const preview = new Clutter.Clone({ source: b.view.surface });
            const [, sx, sy] = b.view.surface.transform_stage_point(...b.a.get_transformed_position());
            const z = Math.min(card.width / b.a.width, card.height / b.a.height);
            preview.set_scale(z, z);
            preview.set_position(-sx * z, -sy * z);
            card.clip_to_allocation = true;
            card.add_child(preview);
            let last = x,
                previous = now();
            const rotation = (b.rotation = new Track(clock, [0], (r) => (card.rotation_angle_z = r)));
            b.draw = clock.run((at) => {
                const [px, py] = global.get_pointer();
                card.set_position(px - card.width / 2, py - card.height / 2);
                rotation.go(
                    [Math.max(-14, Math.min(14, (-5 * (px - last)) / Math.max(1, at - previous)))],
                    theme.motion.follow,
                );
                last = px;
                previous = at;
                return true;
            });
            card.set_position(x - card.width / 2, y - card.height / 2);
        } else if (line === 'done' || line === 'cancel') {
            if (line === 'cancel' && b.kind.Image) this.shell.inbox.flight(b.kind.Image);
            this.stop();
        } else if (line.startsWith('click ')) {
            const { view, s } = b;
            const [x, y] = global.get_pointer(),
                m = view.plane.monitor;
            this.stop();
            this.shell.send({
                op: 'hit',
                key: view.layer.key,
                id: s.id,
                monitor: m.index,
                button: Number(line.slice(6)),
                x: (x - m.x) / view.plane.scale,
                y: (y - m.y) / view.plane.scale,
            });
        }
    }
    stop() {
        this.request?.();
        this.position?.();
        this.timeout?.();
        this.pending = null;
        const b = this.bridge;
        this.bridge = null;
        if (!b) return;
        if (b.motion) global.stage.disconnect(b.motion);
        b.draw?.();
        b.rotation?.stop();
        b.card?.destroy();
        if (b.placed && !b.view.closing) {
            b.view.content.reactive = true;
            b.a.reactive = true;
        }
        b.proc?.force_exit();
    }
    destroy() {
        this.stop();
        global.display.disconnectObject(this);
    }
}
