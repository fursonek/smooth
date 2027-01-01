// One timeline per monitor. No source, even a timer, while nothing moves.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GIRepository from 'gi://GIRepository';

export const now = () => GLib.get_monotonic_time() / 1000;
let native;
export function loadMotion(path) {
    const repo = GIRepository.Repository.dup_default();
    repo.prepend_search_path(path);
    repo.prepend_library_path(path);
    native = imports.gi.Smooth;
}

export class Clock {
    constructor(actor) {
        this.jobs = new Set();
        this.timeline = new Clutter.Timeline({ actor, duration: 1000, repeat_count: -1 });
        this.timeline.connect('new-frame', () => {
            const at = now();
            for (const f of [...this.jobs]) if (this.jobs.has(f) && !f(at)) this.jobs.delete(f);
            if (!this.jobs.size) this.timeline.stop();
        });
    }

    run(f) {
        this.jobs.add(f);
        if (!this.timeline.is_playing()) this.timeline.start();
        return () => this.jobs.delete(f);
    }

    during(ms, paint, done = () => {}) {
        const start = now();
        if (!ms) {
            paint(1);
            done();
            return () => {};
        }
        return this.run((at) => {
            const t = Math.min(1, (at - start) / ms);
            paint(t);
            if (t >= 1) done();
            return t < 1;
        });
    }

    destroy() {
        this.jobs.clear();
        this.timeline.stop();
    }
}

export class Spring {
    constructor(x) {
        this.set(x);
    }
    set(x) {
        this.target = this.from = x;
        this.velocity = 0;
        this.start = this.end = 0;
    }
    sample(at) {
        if (at < this.start) return [this.from, this.velocity];
        if (at >= this.end) return [this.target, 0];
        return native.sample(...this.params, this.from, this.velocity, this.target, (at - this.start) / 1000);
    }
    to(at, target, params, delay = 0) {
        if (!params) {
            this.set(target);
            return;
        }
        if (target === this.target) return;
        const [x, v] = this.sample(at);
        this.start = at + (at < this.end ? 0 : delay);
        this.from = x;
        this.velocity = v;
        this.target = target;
        this.params = params;
        this.end = this.start - (Math.log(0.0005) * 1000) / (params[0] * params[1]);
    }
}

// An entire shape, carrier or sprite advances at a single instant.
export class Track {
    constructor(clock, initial, paint) {
        this.clock = clock;
        this.paint = paint;
        this.s = initial.map((x) => new Spring(x));
        this.frame = (at) => {
            this.paint(...this.s.map((v) => v.sample(at)[0]));
            if (this.s.some((v) => v.end > at)) return true;
            this.settled?.();
            return false;
        };
    }
    set(values) {
        this.stop();
        this.s.forEach((v, i) => v.set(values[i]));
        this.paint(...values);
    }
    go(values, params, delay = 0) {
        const at = now();
        this.s.forEach((v, i) => v.to(at, values[i], params, delay));
        if (this.frame(at)) this.clock.run(this.frame);
    }
    stop() {
        this.clock.jobs.delete(this.frame);
    }
}
