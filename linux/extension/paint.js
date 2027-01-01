import Cairo from 'cairo';
import St from 'gi://St';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import Pango from 'gi://Pango';
import PangoCairo from 'gi://PangoCairo';
import { place, css } from './glass.js';

// FontMap registration belongs to this Shell process and survives a disable/enable.
let registered = false;
export function loadType(path) {
    if (registered) return;
    const map = PangoCairo.FontMap.get_default();
    for (const name of ['selawk', 'selawksb', 'selawkb', 'SmoothSymbols'])
        map.add_font_file(path + '/' + name + '.ttf');
    registered = true;
}

export function fontStyle(family) {
    return 'font-family:"' + family.replace(/["\\;{}]/g, '') + '";';
}

const color = (cr, c) => cr.setSourceRGBA(c.r, c.g, c.b, c.a);
export function rounded(cr, [x, y, w, h], r) {
    r = Math.max(0, Math.min(r, h / 2, w / 2));
    const pi = Math.PI;
    cr.newPath();
    cr.arc(x + w - r, y + r, r, -pi / 2, 0);
    cr.arc(x + w - r, y + h - r, r, 0, pi / 2);
    cr.arc(x + r, y + h - r, r, pi / 2, pi);
    cr.arc(x + r, y + r, r, pi, pi * 1.5);
    cr.closePath();
}
function text(cr, theme, [x, y, w, h], s, size, weight, c, align, wrap) {
    if (w <= 0 || h <= 0) return;
    const font = new Pango.FontDescription();
    font.set_family(theme.family);
    font.set_absolute_size(size * Pango.SCALE);
    font.set_weight(weight);
    const layout = PangoCairo.create_layout(cr);
    layout.get_context().set_round_glyph_positions(false);
    layout.get_context().set_language(Pango.Language.from_string(theme.language));
    layout.set_font_description(font);
    layout.set_text(s, -1);
    layout.set_width(Math.floor(w * Pango.SCALE));
    layout.set_alignment([Pango.Alignment.LEFT, Pango.Alignment.CENTER, Pango.Alignment.RIGHT][align]);
    if (wrap) layout.set_wrap(Pango.WrapMode.WORD_CHAR);
    else {
        layout.set_single_paragraph_mode(true);
        layout.set_ellipsize(Pango.EllipsizeMode.END);
    }
    const [, height] = layout.get_pixel_size();
    cr.save();
    cr.rectangle(x - 1, y - 2, w + 2, h + 4);
    cr.clip();
    cr.moveTo(Math.round(x), Math.round(y + (h - height) / 2));
    color(cr, c);
    // LCD channel masks cause coloured fringes on transparent surfaces.
    // Keep the original colour layers for emoji and use scalar glyph coverage elsewhere.
    if (/\p{Extended_Pictographic}|\p{Regional_Indicator}/u.test(s)) {
        PangoCairo.show_layout(cr, layout);
    } else {
        cr.pushGroupWithContent(Cairo.Content.ALPHA);
        cr.setSourceRGBA(1, 1, 1, 1);
        PangoCairo.show_layout(cr, layout);
        cr.mask(cr.popGroup());
    }
    cr.restore();
}
// The bundled outline font uses a square em with the same code points as
// the display list. Keep icons in the same raster pass and clip as the text.
function symbol(cr, [x, y, w, h], key, size, tint) {
    const em = Math.round(size * 1.08);
    const font = new Pango.FontDescription();
    font.set_family('Smooth Symbols');
    font.set_absolute_size(em * Pango.SCALE);
    const layout = PangoCairo.create_layout(cr);
    layout.set_font_description(font);
    layout.set_text(String.fromCodePoint(key), -1);
    const [width, height] = layout.get_pixel_size();
    cr.moveTo(Math.round(x + (w - width) / 2), Math.round(y + (h - height) / 2));
    color(cr, tint);
    PangoCairo.layout_path(cr, layout);
    cr.fill();
}
function chart(cr, [x, y, w, h], values, width, c, fill) {
    const step = w / (values.length - 1);
    const py = (i) => y + h - h * Math.min(1, Math.max(0, values[i]));
    cr.moveTo(x, py(0));
    for (let i = 1; i < values.length; i++) {
        const mx = x + (i - 0.5) * step;
        cr.curveTo(mx, py(i - 1), mx, py(i), x + i * step, py(i));
    }
    color(cr, c);
    cr.setLineWidth(width);
    cr.strokePreserve();
    if (fill) {
        cr.lineTo(x + w, y + h);
        cr.lineTo(x, y + h);
        cr.closePath();
        const g = new Cairo.LinearGradient(x, y, x, y + h);
        g.addColorStopRGBA(0, c.r, c.g, c.b, c.a * 0.35);
        g.addColorStopRGBA(1, c.r, c.g, c.b, 0);
        cr.setSource(g);
        cr.fill();
    } else cr.newPath();
}
function vectors(cr, theme, ops) {
    cr.setAntialias(Cairo.Antialias.GRAY);
    cr.setLineCap(Cairo.LineCap.ROUND);
    for (const [op, r, a, b, c, d, e, f] of ops) {
        switch (op) {
            case 'fill':
                rounded(cr, r, a);
                color(cr, b);
                cr.fill();
                break;
            case 'stroke':
                rounded(cr, r, a);
                color(cr, b);
                cr.setLineWidth(c);
                cr.stroke();
                break;
            case 'gradient': {
                const [x, y, w, h] = r;
                const g = new Cairo.LinearGradient(x, y, c ? x + w : x, c ? y : y + h);
                for (const [at, v] of b) g.addColorStopRGBA(at, v.r, v.g, v.b, v.a);
                rounded(cr, r, a);
                cr.setSource(g);
                cr.fill();
                break;
            }
            case 'arc':
                cr.newPath();
                cr.arc(r[0], r[1], r[2], Math.PI * (a * 2 - 0.5), Math.PI * (b * 2 - 0.5));
                color(cr, c);
                cr.setLineWidth(r[3]);
                cr.stroke();
                break;
            case 'contours':
                cr.newPath();
                for (const line of r) {
                    if (!line.length) continue;
                    cr.moveTo(...line[0]);
                    for (let i = 1; i < line.length; i++) cr.lineTo(...line[i]);
                    cr.closePath();
                }
                color(cr, a);
                cr.fill();
                break;
            case 'chart':
                chart(cr, r, a, b, c, d);
                break;
            case 'icon':
                symbol(cr, r, a, b, c);
                break;
            case 'text':
                text(cr, theme, r, a, b, c, d, e, f);
                break;
            case 'clip':
                cr.save();
                cr.rectangle(...r);
                cr.clip();
                break;
            case 'pop':
                cr.restore();
                break;
            case 'inner':
                cr.save();
                cr.translate(r[0], r[1]);
                vectors(cr, theme, a);
                cr.restore();
                break;
        }
    }
}
export function drawing(parent, r, paint) {
    const a = new St.DrawingArea();
    place(a, r);
    a.connect('repaint', () => {
        const cr = a.get_context();
        try {
            paint(cr, a);
        } finally {
            cr.$dispose();
        }
    });
    parent.add_child(a);
    return a;
}
export function paint(parent, plane, ops, width, height, offset = 0) {
    drawing(parent, [0, 0, width, height], (cr) => {
        cr.translate(0, -offset);
        vectors(cr, plane.theme, ops);
    });
    for (const [type, r, key, q, alpha] of ops) {
        if (type !== 'image') continue;
        const [x, y, w, h] = r.map(Math.round);
        let a;
        const path = key.replace(/^(?:face|big|preview|wall):/, '');
        const app = Shell.AppSystem.get_default().lookup_app(path);
        if (app) a = app.create_icon_texture(Math.round(Math.min(w, h)));
        else if (key.startsWith('tray:')) a = plane.shell.trayIcon?.(Number(key.slice(5)), w);
        else if (path.startsWith('/') || path.startsWith('file:')) {
            const file = Gio.File.new_for_commandline_arg(path);
            if (q > 0 || key !== path) {
                a = St.TextureCache.get_default().load_file_async(file, Math.ceil(w), Math.ceil(h), 1, 1);
                if (q > 0) plane.roundImage(a, w, h, q);
            } else {
                const [type] = Gio.content_type_guess(file.get_basename(), null);
                const gicon = type.startsWith('image/')
                    ? new Gio.FileIcon({ file })
                    : Gio.content_type_get_icon(type);
                a = new St.Icon({ gicon, icon_size: Math.round(w) });
            }
        }
        a ??= new St.Icon({
            icon_name: 'application-x-executable-symbolic',
            icon_size: Math.round(h),
            style: 'color:' + css(plane.theme.dim ?? plane.theme.text) + ';',
        });
        place(a, [x, y - offset, w, h]);
        a.opacity = Math.round(alpha * 255);
        parent.add_child(a);
    }
}
