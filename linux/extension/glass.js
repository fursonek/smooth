import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';
import { Track } from './motion.js';

export const actor = (parent, props = {}) => {
    const a = new St.Widget(props);
    parent.add_child(a);
    return a;
};
export function place(a, [x, y, w, h]) {
    a.set_position(x, y);
    a.set_size(Math.max(0, w), Math.max(0, h));
}
export const css = (c) =>
    'rgba(' + [c.r, c.g, c.b].map((x) => Math.round(x * 255)).join(',') + ',' + c.a + ')';
const rgba = (c) => [c.r, c.g, c.b, c.a];

// The outer offscreen effect clips the already blurred content. The clone
// contains the desktop and window actors, excluding Smooth's own chrome.
// A popover can also clone the plane immediately beneath it.
export const Rounded = GObject.registerClass(
    { GTypeName: 'SmoothRoundGlass' },
    class Rounded extends Shell.GLSLEffect {
        vfunc_build_pipeline() {
            this.add_glsl_snippet(
                Cogl.SnippetHook.FRAGMENT,
                `uniform vec3 geometry;
             uniform vec4 topTint;
             uniform vec4 bottomTint;
             uniform vec4 rim;
             uniform float saturation;
             uniform float padding;`,
                `vec2 uv = cogl_tex_coord0_in.st;
             vec2 size = geometry.xy;
             vec2 p = (uv - vec2(0.5)) * (size + padding);
             float r = min(geometry.z, min(size.x, size.y) * 0.5);
             vec2 q = abs(p) - size * 0.5 + vec2(r);
             float sd = length(max(q,vec2(0.0))) + min(0.0,max(q.x,q.y)) - r;
             float mask = 1.0 - smoothstep(-0.65,0.35,sd);
             vec4 tint = mix(topTint,bottomTint,uv.y);
             vec4 behind = cogl_color_out;
             float luma = dot(behind.rgb,vec3(0.2126,0.7152,0.0722));
             behind.rgb = clamp(mix(vec3(luma),behind.rgb,saturation),0.0,behind.a);
             vec4 glass = vec4(tint.rgb*tint.a,tint.a) + behind * (1.0-tint.a);
             float light = smoothstep(-1.5,-0.4,sd) * rim.a * (1.0-uv.y*0.60);
             cogl_color_out = vec4(mix(glass.rgb,rim.rgb,light),glass.a) * mask;`,
                false,
            );
        }
        uniform(name, values) {
            this.set_uniform_float(this.get_uniform_location(name), values.length, values);
        }
        clearTint() {
            this.uniform('saturation', [1]);
            for (const name of ['topTint', 'bottomTint', 'rim']) this.uniform(name, [0, 0, 0, 0]);
        }
        shape(w, h, r) {
            this.uniform('geometry', [w, h, r]);
            // Clutter adds a two-device-pixel guard on both sides of offscreen textures.
            this.uniform('padding', [4 / (this.get_actor()?.get_resource_scale() || 1)]);
        }
    },
);

// A broad penumbra plus a narrow contact shadow, evaluated against the
// animated outline. The glass stays transparent to its own backdrop.
const Shadow = GObject.registerClass(
    { GTypeName: 'SmoothGlassShadow' },
    class Shadow extends Shell.GLSLEffect {
        vfunc_build_pipeline() {
            this.add_glsl_snippet(
                Cogl.SnippetHook.FRAGMENT,
                `uniform vec4 bounds;
                 uniform float strength;`,
                `vec2 halfSize = bounds.xy * 0.5;
                 vec2 p = (cogl_tex_coord0_in.st - 0.5) * (bounds.xy + 2.0 * bounds.w);
                 vec2 q = abs(p) - halfSize + bounds.z;
                 float d = length(max(q,vec2(0.0))) + min(0.0,max(q.x,q.y)) - bounds.z;
                 float soft = 1.0 - clamp(d / bounds.w + 0.12,0.0,1.0);
                 float contact = 1.0 - clamp(d / (0.22 * bounds.w),0.0,1.0);
                 cogl_color_out *= (0.62 * soft*soft*soft + 0.30 * contact*contact) * strength;`,
                false,
            );
        }
        shape(w, h, r, reach, dark) {
            this.set_uniform_float(this.get_uniform_location('bounds'), 4, [w, h, r, reach]);
            this.set_uniform_float(this.get_uniform_location('strength'), 1, [dark ? 0.92 : 0.53]);
        }
    },
);

export const ScrollFade = GObject.registerClass(
    { GTypeName: 'SmoothScrollFade' },
    class ScrollFade extends Shell.GLSLEffect {
        vfunc_build_pipeline() {
            this.add_glsl_snippet(
                Cogl.SnippetHook.FRAGMENT,
                'uniform vec2 fade;',
                `float y = cogl_tex_coord0_in.t;
                 cogl_color_out *= smoothstep(0.0, fade.x, y) * smoothstep(0.0, fade.y, 1.0-y);`,
                false,
            );
        }
        edges(height, offset, total, depth) {
            const ramp = (remaining) => Math.max(0.00001, Math.min(remaining, depth) / height);
            this.set_uniform_float(this.get_uniform_location('fade'), 2, [
                ramp(offset),
                ramp(total - offset - height),
            ]);
        }
    },
);

export class Glass {
    constructor(plane, slot, initial) {
        this.plane = plane;
        this.slot = slot;
        const popup = ['Menu', 'Preview'].includes(slot);
        this.popup = popup;
        // Keep the composited tile when only the carrier transform changes.
        // Clutter still invalidates its contents on real window damage.
        this.root = actor(popup ? plane.frost : plane.base, {
            offscreen_redirect: Clutter.OffscreenRedirect.ALWAYS,
        });
        this.root.set_pivot_point(0.5, 0.5);
        this.shadow = actor(this.root, { style: 'background-color:black;' });
        this.shade = new Shadow();
        this.shadow.add_effect(this.shade);
        this.clip = actor(this.root, { clip_to_allocation: true });
        this.rounded = new Rounded();
        this.clip.add_effect(this.rounded);
        this.back = actor(this.clip, { clip_to_allocation: true });
        this.content = actor(this.root, { reactive: true, clip_to_allocation: true });
        this.mask = new Rounded();
        this.content.add_effect(this.mask);
        this.mask.clearTint();
        const clock = plane.clock;
        this.shape = new Track(clock, initial, (...v) => this.position(...v));
        this.carrier = new Track(clock, [0, 0, 1], (x, y, z) => {
            this.root.set_translation(x, y, 0);
            this.root.set_scale(z, z);
        });
        this.carrier.settled = () => {
            if (this.carrier.s[this.plane.vertical ? 0 : 1].target !== 0) this.root.hide();
        };
        this.current = initial;
        this.destination = initial;
        this.shape.settled = () => this.refreshSources();
        this.restyle();
        this.shape.set(initial);
    }
    restyle() {
        const { theme: t } = this.plane;
        this.shadow.opacity = Math.round(255 * Math.min(1, t.shadows ?? 1));
        const solid = t.glass === 'solid';
        const colors = solid ? [t.solid, t.solid] : t.tint;
        this.rounded.uniform('topTint', rgba(colors[0]));
        this.rounded.uniform('bottomTint', rgba(colors[1]));
        this.rounded.uniform('rim', rgba(t.rim));
        this.rounded.uniform('saturation', [t.dark ? 1.55 : 1.35]);
        this.refreshSources(true);
        this.position(...this.current);
    }
    refreshSources(force = false) {
        const { theme: t, scale, monitor } = this.plane;
        const wall = t.glass === 'wallpaper' && this.plane.shell.desktop?.wall;
        // Keep only windows intersecting the path of this tile. An unrelated
        // browser or video should not dirty every blur pass on the monitor.
        const [x, y, w, h] = this.current;
        const [dx, dy, dw, dh] = this.destination;
        const pad = 40 * scale;
        const left = monitor.x + Math.min(x, dx) * scale - pad;
        const top = monitor.y + Math.min(y, dy) * scale - pad;
        const right = monitor.x + Math.max(x + w, dx + dw) * scale + pad;
        const bottom = monitor.y + Math.max(y + h, dy + dh) * scale + pad;
        const sources =
            t.glass === 'solid' || wall
                ? []
                : global.window_group
                      .get_children()
                      .filter(
                          (a) =>
                              a.visible &&
                              a.width > 0 &&
                              a.height > 0 &&
                              a.x < right &&
                              a.y < bottom &&
                              a.x + a.width > left &&
                              a.y + a.height > top,
                      );
        if (this.popup && t.glass !== 'solid') sources.push(this.plane.base);
        if (
            !force &&
            this.texture === wall &&
            this.sources.length === sources.length &&
            sources.every((s, i) => s === this.sources[i].source)
        ) {
            this.alignSources(x, y);
            return;
        }
        this.back.destroy_all_children();
        this.back.clear_effects();
        this.sources = [];
        this.wall = null;
        this.texture = wall;
        if (wall) {
            this.wall = new Clutter.Actor({ content: wall.content });
            this.back.add_child(this.wall);
        }
        for (const source of sources) this.clone(source);
        if (sources.length)
            this.back.add_effect(
                new Shell.BlurEffect({
                    mode: Shell.BlurMode.ACTOR,
                    radius: Math.round(42 * scale * t.density),
                    brightness: 1,
                }),
            );
        this.alignSources(x, y);
        if (this.wall) this.position(...this.current);
    }
    clone(source) {
        const a = new Clutter.Clone({ source });
        a.set_size(source.width, source.height);
        this.back.add_child(a);
        this.sources.push(a);
    }
    alignSources(x, y) {
        const { monitor: m, scale: k } = this.plane;
        for (const a of this.sources) {
            if (!a.source) continue;
            a.set_size(a.source.width, a.source.height);
            if (a.source !== this.plane.base) {
                a.set_scale(1 / k, 1 / k);
                a.set_position((a.source.x - m.x) / k - x, (a.source.y - m.y) / k - y);
            } else a.set_position(-x, -y);
        }
    }
    position(x, y, w, h, r) {
        const { monitor: m, scale: k, theme } = this.plane;
        w = Math.max(1, w);
        h = Math.max(1, h);
        r = Math.min(w / 2, h / 2, Math.max(0, r));
        this.current = [x, y, w, h, r];
        place(this.root, [x, y, w, h]);
        for (const a of [this.clip, this.content, this.back]) a.set_size(w, h);
        this.clip.set_clip(0, 0, w, h);
        this.content.set_clip(0, 0, w, h);
        this.rounded.shape(w, h, r);
        this.mask.shape(w, h, r);
        this.alignSources(x, y);
        if (this.wall) {
            const { w: pw, h: ph } = this.texture;
            const z = Math.max(m.width / pw, m.height / ph) / k;
            place(this.wall, [
                (m.width / k - pw * z) / 2 - x,
                (m.height / k - ph * z) / 2 - y,
                pw * z,
                ph * z,
            ]);
        }
        const reach = Math.round(29 * theme.density);
        place(this.shadow, [-reach, -reach + Math.round(reach * 0.18), w + 2 * reach, h + 2 * reach]);
        this.shade.shape(w, h, r, reach, theme.dark);
        this.align?.(w, h);
    }
    target(r) {
        // A graph or clock update generally leaves the shape unchanged.
        // Avoid invalidating both GLSL effects and the backdrop in that case.
        if (this.plane.theme.motion.panel && r.every((x, i) => this.shape.s[i].target === x)) return;
        this.destination = r;
        this.refreshSources();
        const growing = r[2] * r[3] > this.current[2] * this.current[3];
        this.shape.go(r, this.plane.theme.motion[growing ? 'panel' : 'retreat']);
    }
    reveal(show, pointer, first, last) {
        const {
            theme: { motion: m },
            top,
        } = this.plane;
        const axis = +this.plane.vertical;
        const x = this.current[axis],
            w = this.current[axis + 2];
        const d = pointer - x - w / 2;
        const far = Math.max(0, Math.abs(d) - w / 2);
        const near = Math.max(0, 1 - far / (600 * this.plane.theme.density));
        const delay = Math.min(1, (show ? far - first : (last - far) * 0.4) / 960) * m.wave;
        const away = [
            Math.max(-150, Math.min(150, d * 0.24)) * (show ? 1 : 0.6),
            (top ? -1 : 1) * 76 * this.plane.theme.density,
            show ? 0.66 - 0.36 * near : 0.72,
        ];
        if (axis) [away[0], away[1]] = [away[1], away[0]];
        const initial = this.showing === undefined;
        this.showing = show;
        if (!show && initial) {
            this.carrier.set(away);
            this.root.hide();
            return;
        }
        if (!show) {
            this.carrier.go(away, m.sink, delay);
            return;
        }
        this.root.show();
        const spring = m.near?.map((x, i) => x * near + m.far[i] * (1 - near));
        if (
            this.carrier.s[this.plane.vertical ? 0 : 1].end <= imports.gi.GLib.get_monotonic_time() / 1000 &&
            this.carrier.s[this.plane.vertical ? 0 : 1].target !== 0
        )
            this.carrier.set(away);
        this.carrier.go([0, 0, 1], spring, delay);
    }
    destroy() {
        this.shape.stop();
        this.carrier.stop();
        this.root.destroy();
    }
}
