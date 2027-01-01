//! The NordVPN island panel: borderless macOS Liquid Glass sheet, full-canvas Miller-projected
//! Natural Earth 50m vector map (uncropped Arctic, zero overlapping borders), smooth 120 Hz camera
//! pan/zoom, animated geodesic arc + beacon ripple, and crisp Direct2D vector country flags.
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::{language_code, tr};
use smooth_core::world_map::{self, Bounds, Region, BORDERS, POLYS, VERT_SCALE};
use smooth_core::{rect, Rect};
use smooth_platform::nordvpn::{self, Country, State as NordConn, POPULAR_CODES};
use std::time::Instant;

pub const SIDE_W: f32 = 236.0;
const SEARCH_H: f32 = 34.0;
const QUICK_H: f32 = 36.0;
const TITLE_H: f32 = 24.0;
const ROW_H: f32 = 34.0;

/// Projection viewport inside the right map area of the NordVPN panel (works in local or desktop coords).
pub fn proj_rect(panel: Rect) -> Rect {
    let rx = panel.x + SIDE_W;
    let rw = (panel.w - SIDE_W).max(80.0);
    rect(rx + 12.0, panel.y + 68.0, (rw - 26.0).max(40.0), (panel.h - 162.0).max(80.0))
}

/// Active connected or in-flight target coordinates `(lat, lon)` for animations and map markers.
pub fn current_coords(st: &State) -> Option<(f32, f32)> {
    let (state, country, _) = effective(st);
    if state == NordConn::Disconnected {
        return None;
    }
    let (lat, lon) = if state == NordConn::Connected && st.nord.nord.country.eq_ignore_ascii_case(&country) && (st.nord.nord.lat.abs() > 0.01 || st.nord.nord.lon.abs() > 0.01) {
        (st.nord.nord.lat, st.nord.nord.lon)
    } else {
        nordvpn::find_country(&country).map_or((0.0, 0.0), |c| (c.lat, c.lon))
    };
    (lat.abs() > 0.01 || lon.abs() > 0.01).then_some((lat, lon))
}

#[derive(Clone, Debug)]
enum Entry {
    Heading(&'static str),
    Country(Country),
}

fn is_fr() -> bool {
    language_code() == "fr"
}

fn loc<'a>(en: &'a str, fr: &'a str) -> &'a str {
    if is_fr() {
        fr
    } else {
        en
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Effective live state, accounting for an in-flight connect/disconnect click before the adapter flips.
pub fn effective(st: &State) -> (NordConn, String, String) {
    let n = &st.nord.nord;
    if let Some((connecting, target, until)) = &st.nord.pending {
        if Instant::now() < *until {
            if *connecting {
                let code = if target.is_empty() { n.code.clone() } else { nordvpn::country_code(target) };
                return (NordConn::Connecting, target.clone(), code);
            }
            return (NordConn::Connecting, String::new(), String::new());
        }
    }
    (n.state, n.country.clone(), n.code.clone())
}

pub fn detail(st: &State) -> String {
    let (state, country, _) = effective(st);
    match state {
        NordConn::Connected if !country.is_empty() => country,
        NordConn::Connected => tr("Connected").into(),
        NordConn::Connecting if !country.is_empty() => format!("{country}…"),
        NordConn::Connecting => loc("Connecting…", "Connexion…").into(),
        NordConn::Disconnected => tr("Not connected").into(),
    }
}

/// Draws a crisp Direct2D vector mini-flag for any NordVPN country.
fn draw_flag(ui: &mut Ui, box_r: Rect, code: &str) {
    super::flags::draw(ui, box_r, code);
}

/// Minimalist vector VPN emblem (NordVPN mountain-in-ring for NordVPN; clean lock-in-ring for other VPNs).
pub fn draw_vpn_mark(ui: &mut Ui, box_r: Rect, col: Color) {
    let (cx, cy) = (box_r.cx(), box_r.cy());
    ui.p.ring(cx, cy, 7.2, 1.35, 1.0, col, Color::BLACK.alpha(0.0));
    if ui.st.nord.nord.provider == nordvpn::Provider::NordVpn {
        ui.p.fill_poly(&[(cx - 4.8, cy + 3.4), (cx - 1.9, cy - 1.4), (cx - 0.3, cy + 0.9), (cx + 1.5, cy - 2.6), (cx + 4.8, cy + 3.4), (cx, cy + 4.5)], col);
    } else {
        ui.p.ring(cx, cy - 1.6, 2.2, 1.25, 1.0, col, Color::BLACK.alpha(0.0));
        ui.p.fill(rect(cx - 3.3, cy - 0.8, 6.6, 5.2), 1.5, col);
    }
}

/// Borderless frosted glass surface matching native macOS Control Center / Smooth Liquid Glass.
fn glass_capsule(ui: &Ui, r: Rect, radius: f32, tint: Option<Color>) {
    let c = ui.c;
    let bg = if c.dark { rgb(0x14161D).alpha(0.62) } else { Color::WHITE.alpha(0.68) };
    ui.p.fill(r, radius, bg);
    if let Some(t) = tint {
        ui.p.fill(r, radius, t.alpha(if c.dark { 0.12 } else { 0.09 }));
    }
}

fn entries(st: &State) -> Vec<Entry> {
    let all = nordvpn::countries_for(&st.nord.nord);
    let q = st.draft(Field::Vpn).trim().to_ascii_lowercase();
    if !q.is_empty() {
        let mut hits: Vec<(i32, &Country)> = all
            .iter()
            .filter_map(|c| {
                let name_l = c.name.to_ascii_lowercase();
                let code_l = c.code.to_ascii_lowercase();
                let score = if code_l == q || name_l == q {
                    1000
                } else if name_l.starts_with(&q) || code_l.starts_with(&q) {
                    600
                } else if name_l.contains(&q) {
                    300
                } else {
                    smooth_core::search::score(&q, &c.name)?
                };
                Some((score, c))
            })
            .collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        return hits.into_iter().map(|(_, c)| Entry::Country(c.clone())).collect();
    }

    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let recent: Vec<Country> = st.nord.nord.recent.iter().filter(|c| !c.name.is_empty()).cloned().collect();
    if !recent.is_empty() {
        out.push(Entry::Heading(tr("Recent")));
        for c in recent {
            seen.push(c.name.clone());
            out.push(Entry::Country(c));
        }
    }
    let popular: Vec<Country> =
        POPULAR_CODES.iter().filter_map(|code| all.iter().find(|c| c.code.eq_ignore_ascii_case(code))).filter(|c| !seen.iter().any(|s| s.eq_ignore_ascii_case(&c.name))).cloned().collect();
    if !popular.is_empty() {
        out.push(Entry::Heading(loc("Popular", "Populaires")));
        for c in popular {
            out.push(Entry::Country(c));
        }
    }
    out.push(Entry::Heading(loc("All countries", "Tous les pays")));
    for c in all {
        out.push(Entry::Country(c.clone()));
    }
    out
}

pub fn first_match(st: &State) -> Option<String> {
    entries(st).into_iter().find_map(|e| match e {
        Entry::Country(c) => Some(c.name),
        Entry::Heading(_) => None,
    })
}

fn list_height(items: &[Entry]) -> f32 {
    items
        .iter()
        .map(|e| match e {
            Entry::Heading(_) => TITLE_H,
            Entry::Country(_) => ROW_H,
        })
        .sum()
}

pub fn size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (776.0f32.min(ctx.w - 28.0), 488.0f32.min(ctx.h - 90.0))
}

/// Draws the borderless animated vector world map cleanly in the right viewport
/// with zero vertical divider line and zero overlap over the floating country sidebar.
#[allow(clippy::too_many_arguments)]
fn draw_map_layer(ui: &mut Ui, right: Rect, state: NordConn, active_country: &str, active_code: &str, bounds: Bounds, pulse: f32) {
    let (st, c) = (ui.st, ui.c);
    let ease = ease_out_cubic(pulse);

    let map_clip = right;
    let proj_rect = rect(right.x + 12.0, right.y + 68.0, (right.w - 26.0).max(40.0), (right.h - 162.0).max(80.0));
    ui.p.clip(map_clip);
    let fade_layers = ui.p.push_edge_fade(map_clip, 38.0, 28.0, 26.0, 32.0);

    let land_fill = if c.dark { Color::WHITE.alpha(0.085) } else { Color::BLACK.alpha(0.075) };
    let coast_stroke = if c.dark { Color::WHITE.alpha(0.24) } else { Color::BLACK.alpha(0.20) };
    let border_stroke = if c.dark { Color::WHITE.alpha(0.095) } else { Color::BLACK.alpha(0.095) };
    let active_tint = match state {
        NordConn::Connected => c.good,
        NordConn::Connecting => c.accent,
        NordConn::Disconnected => c.dim,
    };

    // Pass 1: Smooth filled land silhouettes (topology-exact, full uncropped Arctic).
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(128);
    let mut active_polys: Vec<Vec<(f32, f32)>> = Vec::new();
    for poly in POLYS {
        let raw = poly.points();
        if raw.len() < 3 {
            continue;
        }
        pts.clear();
        let mut inside = false;
        for &(lon20, lat20) in raw {
            let p = world_map::project_bounds(lat20 as f32 * VERT_SCALE, lon20 as f32 * VERT_SCALE, bounds, proj_rect);
            if p.0 >= map_clip.x - 40.0 && p.0 <= map_clip.right() + 40.0 && p.1 >= map_clip.y - 40.0 && p.1 <= map_clip.bottom() + 40.0 {
                inside = true;
            }
            pts.push(p);
        }
        if !inside {
            continue;
        }
        let is_active = state != NordConn::Disconnected && !active_code.is_empty() && poly.code.eq_ignore_ascii_case(active_code);
        if is_active {
            let fill_a = (if c.dark { 0.25 } else { 0.20 }) * (0.35 + 0.65 * ease);
            ui.p.fill_poly(&pts, active_tint.alpha(fill_a));
            active_polys.push(pts.clone());
        } else {
            ui.p.fill_poly(&pts, land_fill);
        }
    }

    // Pass 2: Deduplicated coastlines & shared borders drawn ONCE (zero crossing or double-alpha seams).
    for arc in BORDERS {
        let raw = arc.points();
        if raw.len() < 2 {
            continue;
        }
        pts.clear();
        let mut inside = false;
        for &(lon20, lat20) in raw {
            let p = world_map::project_bounds(lat20 as f32 * VERT_SCALE, lon20 as f32 * VERT_SCALE, bounds, proj_rect);
            if p.0 >= map_clip.x - 24.0 && p.0 <= map_clip.right() + 24.0 && p.1 >= map_clip.y - 24.0 && p.1 <= map_clip.bottom() + 24.0 {
                inside = true;
            }
            pts.push(p);
        }
        if !inside {
            continue;
        }
        if arc.shared {
            ui.p.polyline(&pts, 0.65, border_stroke, false);
        } else {
            ui.p.polyline(&pts, 0.9, coast_stroke, false);
        }
    }

    // Pass 3: Luminous emerald contour around the active connected country.
    for poly in &active_polys {
        ui.p.polyline(poly, 1.3, active_tint.alpha(0.35 + 0.55 * ease), true);
    }

    // Active endpoint position on the current map view (uses target country while connecting).
    let active_pos = current_coords(st).map(|(lat, lon)| world_map::project_bounds(lat, lon, bounds, proj_rect));

    // Animated geodesic arc from previous server (or home) to target server.
    let safe_box = rect(right.x + 8.0, right.y + 66.0, right.w - 16.0, (right.h - 156.0).max(40.0));
    if let Some((tx, ty)) = active_pos {
        let origin = st.nord.arc_origin.or_else(|| (!active_code.eq_ignore_ascii_case("FR")).then_some((48.86, 2.35)));
        if let Some((olat, olon)) = origin {
            let (hx, hy) = world_map::project_bounds(olat, olon, bounds, proj_rect);
            let dist = (hx - tx).hypot(hy - ty);
            if dist > 22.0 && (safe_box.contains(tx, ty) || safe_box.contains(hx, hy)) {
                let (dx, dy) = (tx - hx, ty - hy);
                let (mut nx, mut ny) = (dy / dist, -dx / dist);
                if ny > 0.15 || (ny.abs() <= 0.15 && nx < 0.0) {
                    nx = -nx;
                    ny = -ny;
                }
                let lift = (dist * 0.20).clamp(14.0, 56.0);
                let mx = (hx + tx) * 0.5 + nx * lift;
                let my = (hy + ty) * 0.5 + ny * lift;
                let total_steps = 28usize;
                let drawn_steps = ((total_steps as f32 * ease).ceil() as usize).clamp(2, total_steps);
                let mut arc = Vec::with_capacity(drawn_steps + 1);
                for i in 0..=drawn_steps {
                    let t = (i as f32 / total_steps as f32).min(ease.max(0.05));
                    let u = 1.0 - t;
                    arc.push((u * u * hx + 2.0 * u * t * mx + t * t * tx, u * u * hy + 2.0 * u * t * my + t * t * ty));
                }
                ui.p.polyline(&arc, 3.2, active_tint.alpha(0.18), false);
                ui.p.polyline(&arc, 1.35, active_tint.alpha(0.86), false);
                if pulse < 0.99 {
                    if let Some(&(tip_x, tip_y)) = arc.last() {
                        ui.p.circle(tip_x, tip_y, 6.0, active_tint.alpha(0.30));
                        ui.p.circle(tip_x, tip_y, 2.6, Color::WHITE);
                    }
                }
                if safe_box.contains(hx, hy) {
                    ui.p.circle(hx, hy, 4.0, c.text.alpha(0.16));
                    ui.p.circle(hx, hy, 2.0, c.text.alpha(0.72));
                }
            }
        }
    }

    // Minimalist clickable country dots (only in the open right map zone so they never collide with the sidebar).
    let pin_zone = rect(right.x + 14.0, right.y + 72.0, right.w - 28.0, (right.h - 166.0).max(40.0));
    let mut placed: Vec<(f32, f32)> = Vec::new();
    let all = nordvpn::countries_for(&st.nord.nord);
    let pin_col = if c.dark { Color::WHITE.alpha(0.58) } else { Color::BLACK.alpha(0.48) };
    let pin_halo = if c.dark { Color::WHITE.alpha(0.11) } else { Color::BLACK.alpha(0.08) };

    let mut ordered: Vec<&Country> = all.iter().collect();
    ordered.sort_by_key(|country| {
        let recent = st.nord.nord.recent.iter().any(|r| r.code.eq_ignore_ascii_case(&country.code));
        let pop = POPULAR_CODES.iter().any(|p| p.eq_ignore_ascii_case(&country.code));
        if recent {
            0u8
        } else if pop {
            1u8
        } else {
            2u8
        }
    });

    for country in ordered {
        if country.lat.abs() < 0.01 && country.lon.abs() < 0.01 {
            continue;
        }
        let is_active = state != NordConn::Disconnected && active_country.eq_ignore_ascii_case(&country.name);
        if is_active {
            continue;
        }
        let (px, py) = world_map::project_bounds(country.lat, country.lon, bounds, proj_rect);
        if !pin_zone.contains(px, py) {
            continue;
        }
        if let Some((tx, ty)) = active_pos {
            if (tx - px).hypot(ty - py) < 22.0 {
                continue;
            }
        }
        if placed.iter().any(|&(ox, oy)| (ox - px).hypot(oy - py) < 24.0) {
            continue;
        }
        placed.push((px, py));
        let hit = rect(px - 9.0, py - 9.0, 18.0, 18.0);
        let s = ui.spot(hit, &country.name, 9.0, Act::NordPin(country.name.clone()));
        s.tip = Some(country.name.clone());
        ui.p.circle(px, py, 4.4, pin_halo);
        ui.p.circle(px, py, 2.2, pin_col);
    }

    // Active connected/connecting beacon + expanding sonar ripple + gliding glass city pill.
    if let Some((tx, ty)) = active_pos {
        if safe_box.contains(tx, ty) {
            if pulse < 0.99 {
                let rip_r = 6.0 + 24.0 * ease;
                let rip_a = 0.55 * (1.0 - pulse);
                ui.p.ring(tx, ty, rip_r, 1.4, 1.0, active_tint.alpha(rip_a), Color::BLACK.alpha(0.0));
            }
            ui.p.circle(tx, ty, 13.0, active_tint.alpha(0.18 * (0.4 + 0.6 * ease)));
            ui.p.circle(tx, ty, 7.2, active_tint.alpha(0.38));
            ui.p.circle(tx, ty, 3.8, active_tint);
            ui.p.circle(tx, ty, 1.7, Color::WHITE);

            let label_txt = if !st.nord.nord.city.is_empty() && state == NordConn::Connected { st.nord.nord.city.clone() } else { active_country.to_string() };
            if !label_txt.is_empty() {
                let lw = (ui.p.measure(&label_txt, 11.5, 600).ceil() + 20.0).clamp(54.0, 148.0);
                let lx = (tx + 12.0).min(right.right() - lw - 14.0).max(right.x + 10.0);
                let lift = (1.0 - ease) * 6.0;
                let ly = (ty - 12.0 + lift).clamp(right.y + 72.0, right.bottom() - 96.0);
                let pill = rect(lx, ly, lw, 24.0);
                glass_capsule(ui, pill, 12.0, Some(active_tint));
                ui.center(&label_txt, pill, 11.5, 600, c.text.alpha(0.35 + 0.65 * ease));
            }
        }
    }

    ui.p.pop_layers(fade_layers);
    ui.p.unclip();
}

fn draw_map_chrome(ui: &mut Ui, right: Rect, state: NordConn, active_country: &str, active_code: &str) {
    let (st, c) = (ui.st, ui.c);
    let fr = is_fr();
    let active_tint = match state {
        NordConn::Connected => c.good,
        NordConn::Connecting => c.accent,
        NordConn::Disconnected => c.dim,
    };

    // Floating macOS Frosted Glass Hero Capsule at top-right.
    let hero = rect(right.x + 10.0, right.y + 14.0, right.w - 24.0, 48.0);
    glass_capsule(ui, hero, 14.0, (state != NordConn::Disconnected).then_some(active_tint));
    let mut hq = hero.inset(12.0, 7.0);

    let prov_name = st.nord.nord.provider_name();
    let (btn_label, btn_kind, btn_act) = if st.nord.nord.provider == nordvpn::Provider::None {
        (loc("Proxy", "Proxy"), Kind::Normal, Act::NordProxyPanel(!st.nord.proxy_open))
    } else if !st.nord.nord.can_toggle {
        (tr("Open"), Kind::Normal, Act::NordOpen)
    } else {
        match state {
            NordConn::Connected | NordConn::Connecting => (tr("Disconnect"), Kind::Normal, Act::NordDisconnect),
            NordConn::Disconnected => (tr("Connect"), Kind::Primary, Act::NordQuick),
        }
    };
    let bw = (ui.p.measure(btn_label, 12.5, 600).ceil() + 26.0).clamp(88.0, 142.0);
    let btn = hq.cut_right(bw).center(bw, 30.0);
    hq.cut_right(8.0);
    ui.button(btn, None, btn_label, btn_kind, btn_act);

    // Quick in-panel provider switcher when multiple VPN clients are installed (e.g. NordVPN + Proton VPN).
    if st.nord.nord.providers.len() > 1 {
        let cur_idx = st.nord.nord.providers.iter().position(|&p| p == st.nord.nord.provider).unwrap_or(0);
        let next_prov = st.nord.nord.providers[(cur_idx + 1) % st.nord.nord.providers.len()];
        let pill_txt = format!("{prov_name} ⇄");
        let pw = (ui.p.measure(&pill_txt, 11.0, 600).ceil() + 18.0).clamp(72.0, 116.0);
        let pr = hq.cut_right(pw).center(pw, 24.0);
        hq.cut_right(8.0);
        ui.p.fill(pr, 12.0, c.well);
        let tip = format!("{} {}", loc("Switch to", "Passer à"), next_prov.label());
        ui.spot(pr, &tip, 12.0, Act::NordProvider(next_prov));
        ui.center(&pill_txt, pr, 11.0, 600, c.dim);
    }

    let badge = hq.cut_left(30.0).center(28.0, 28.0);
    ui.p.fill(badge, 14.0, active_tint.alpha(if state == NordConn::Disconnected { 0.14 } else { 0.22 }));
    if !active_code.is_empty() && state != NordConn::Disconnected {
        draw_flag(ui, badge, active_code);
    } else {
        draw_vpn_mark(ui, badge, active_tint);
    }
    hq.cut_left(10.0);

    let disconnecting = st.nord.pending.as_ref().is_some_and(|(conn, _, until)| !*conn && Instant::now() < *until);
    let title_str = match state {
        NordConn::Connected if !active_country.is_empty() => active_country.to_string(),
        NordConn::Connected => tr("Connected").into(),
        NordConn::Connecting if disconnecting => loc("Disconnecting…", "Déconnexion…").into(),
        NordConn::Connecting if !active_country.is_empty() => format!("{active_country}…"),
        NordConn::Connecting => loc("Connecting…", "Connexion…").into(),
        NordConn::Disconnected if st.nord.nord.can_toggle => loc("Fastest server", "Serveur le plus rapide").into(),
        NordConn::Disconnected => prov_name.to_string(),
    };
    let sub_str = match state {
        NordConn::Connected if !st.nord.nord.city.is_empty() => format!("{} · {prov_name}", st.nord.nord.city),
        NordConn::Connected => format!("{} · {prov_name}", loc("Protected", "Protégé")),
        NordConn::Connecting if disconnecting => prov_name.to_string(),
        NordConn::Connecting => loc("Securing tunnel…", "Sécurisation du tunnel…").into(),
        NordConn::Disconnected => prov_name.to_string(),
    };
    ui.text(&title_str, rect(hq.x, hq.y + 1.0, hq.w, 18.0), 13.0, 600, c.text);
    ui.text(&sub_str, rect(hq.x, hq.y + 19.0, hq.w, 14.5), 11.0, 400, if state == NordConn::Connected { c.good } else { c.dim });

    // Floating borderless Region Zoom switcher (hidden while Proxy settings sheet is open).
    if !st.nord.proxy_open {
        let seg_w = 388.0f32.min(right.w - 24.0);
        let seg_r = rect(right.right() - seg_w - 14.0, right.bottom() - 88.0, seg_w, 28.0);
        let seg_bg = if c.dark { rgb(0x14161D).alpha(0.50) } else { Color::WHITE.alpha(0.60) };
        ui.p.fill(seg_r, 14.0, seg_bg);
        let segs: Vec<(String, bool, Act)> = Region::ALL.iter().map(|&r| (r.label(fr).to_string(), st.nord.region == Some(r), Act::NordRegion(r))).collect();
        ui.segments(seg_r, &segs);
    } else {
        draw_proxy_sheet(ui, right);
    }

    // Floating bottom Liquid Glass Status Pill (Status · IP · Protocol · Proxy · Open VPN app).
    let foot = rect(right.x + 10.0, right.bottom() - 50.0, right.w - 24.0, 36.0);
    glass_capsule(ui, foot, 12.0, None);
    let mut fq = foot.inset(12.0, 0.0);
    if st.nord.nord.provider != nordvpn::Provider::None {
        let open_tip = format!("{} {prov_name}", loc("Open", "Ouvrir"));
        ui.icon_button(fq.cut_right(28.0).center(26.0, 26.0), g::WINDOW, &open_tip, Act::NordOpen);
        fq.cut_right(6.0);
    }

    let proxy_on = st.nord.nord.proxy.enabled;
    let proxy_btn = fq.cut_right(62.0).center(62.0, 24.0);
    let proxy_bg = if proxy_on || st.nord.proxy_open { c.accent.alpha(if c.dark { 0.24 } else { 0.18 }) } else { c.well };
    ui.p.fill(proxy_btn, 12.0, proxy_bg);
    ui.spot(proxy_btn, "Proxy", 12.0, Act::NordProxyPanel(!st.nord.proxy_open));
    ui.center("Proxy", proxy_btn, 11.5, 600, if proxy_on || st.nord.proxy_open { c.accent } else { c.dim });
    fq.cut_right(8.0);

    let dot_col = match state {
        NordConn::Connected => c.good,
        NordConn::Connecting => c.accent,
        NordConn::Disconnected if proxy_on => c.accent,
        NordConn::Disconnected => c.bad.alpha(0.85),
    };
    let dot_box = fq.cut_left(14.0);
    ui.p.circle(dot_box.cx(), dot_box.cy(), 3.6, dot_col);
    fq.cut_left(4.0);

    let status_txt = match state {
        NordConn::Connected => loc("Protected", "Protégé"),
        NordConn::Connecting if disconnecting => loc("Disconnecting…", "Déconnexion…"),
        NordConn::Connecting => loc("Connecting…", "Connexion…"),
        NordConn::Disconnected if proxy_on => "Proxy",
        NordConn::Disconnected => loc("Unprotected", "Sans protection"),
    };
    let sw = ui.p.measure(status_txt, 11.5, 600).ceil() + 6.0;
    ui.text(
        status_txt,
        fq.cut_left(sw),
        11.5,
        600,
        if state == NordConn::Connected {
            c.good
        } else if proxy_on {
            c.accent
        } else {
            c.text
        },
    );
    fq.cut_left(8.0);

    let meta = match state {
        NordConn::Connected => {
            let n = &st.nord.nord;
            let mut parts = Vec::new();
            if !n.ip.is_empty() {
                parts.push(n.ip.clone());
            } else if !n.server.is_empty() {
                parts.push(n.server.clone());
            }
            if !n.protocol.is_empty() {
                parts.push(n.protocol.clone());
            }
            if proxy_on {
                parts.push("Proxy".into());
            }
            if parts.is_empty() {
                loc("Encrypted tunnel", "Tunnel chiffré").into()
            } else {
                parts.join(" · ")
            }
        }
        NordConn::Connecting if disconnecting => loc("Closing tunnel", "Fermeture du tunnel").into(),
        NordConn::Connecting => loc("Handshake in progress", "Connexion en cours").into(),
        NordConn::Disconnected if proxy_on => st.nord.nord.proxy.server.clone(),
        NordConn::Disconnected if st.nord.nord.can_pick_country => loc("Click a pin or choose a country", "Clique un point ou choisis un pays").into(),
        NordConn::Disconnected if st.nord.nord.provider != nordvpn::Provider::None => format!("{} {prov_name}", loc("Connect via", "Connecter via")),
        NordConn::Disconnected => loc("Configure system proxy", "Configurer le proxy système").into(),
    };
    ui.text(&meta, fq, 11.5, 400, c.dim);
}

fn draw_proxy_sheet(ui: &mut Ui, right: Rect) {
    let (st, c) = (ui.st, ui.c);
    let sheet = rect(right.x + 10.0, right.y + 72.0, right.w - 24.0, (right.h - 132.0).max(200.0));
    let bg = if c.dark { rgb(0x14161D).alpha(0.84) } else { Color::WHITE.alpha(0.86) };
    ui.p.fill(sheet, 16.0, bg);
    let mut a = sheet.inset(16.0, 14.0);

    let mut head = a.cut_top(28.0);
    let back_lbl = loc("← Map", "← Carte");
    let bw = (ui.p.measure(back_lbl, 12.0, 600).ceil() + 20.0).max(74.0);
    ui.button(head.cut_right(bw).center(bw, 26.0), None, back_lbl, Kind::Normal, Act::NordProxyPanel(false));
    ui.text(loc("System Proxy", "Proxy système"), head, 14.5, 600, c.text);
    a.cut_top(10.0);

    let tog_r = a.cut_top(42.0);
    ui.p.fill(tog_r, 12.0, c.well);
    let tq = tog_r.inset(12.0, 0.0);
    let on = st.nord.nord.proxy.enabled;
    ui.toggle(tog_r, 12.0, 12.0, on, loc("Enable system proxy", "Activer le proxy système"), Act::NordProxyToggle);
    ui.text(loc("Enable system proxy", "Activer le proxy système"), rect(tq.x, tq.y + 4.0, tq.w - 52.0, 18.0), 12.5, 600, c.text);
    let sub = if on {
        loc("Active for Windows apps & browsers", "Actif pour les apps et navigateurs Windows")
    } else {
        loc("HTTP, HTTPS or SOCKS5 (Clash, v2ray, corporate…)", "HTTP, HTTPS ou SOCKS5 (Clash, v2ray, entreprise…)")
    };
    ui.text(sub, rect(tq.x, tq.y + 22.0, tq.w - 52.0, 14.0), 11.0, 400, if on { c.good } else { c.dim });
    a.cut_top(12.0);

    ui.text(loc("Proxy address", "Adresse du proxy"), a.cut_top(18.0), 11.5, 600, c.dim);
    a.cut_top(4.0);
    let srv_r = a.cut_top(34.0);
    ui.field(srv_r, Field::ProxyServer, "127.0.0.1:7890  ·  socks5://127.0.0.1:1080", Some(g::GLOBE), 12.5);
    a.cut_top(10.0);

    ui.text(loc("Bypass addresses", "Adresses ignorées"), a.cut_top(18.0), 11.5, 600, c.dim);
    a.cut_top(4.0);
    let byp_r = a.cut_top(34.0);
    ui.field(byp_r, Field::ProxyBypass, "localhost;127.*;<local>", None, 12.5);
    a.cut_top(14.0);

    let mut foot = a.cut_top(32.0);
    let apply_lbl = loc("Apply", "Appliquer");
    let aw = (ui.p.measure(apply_lbl, 12.5, 600).ceil() + 28.0).max(96.0);
    ui.button(foot.cut_left(aw), None, apply_lbl, Kind::Primary, Act::NordProxyApply);
    foot.cut_left(8.0);
    let win_lbl = loc("Windows settings", "Paramètres Windows");
    let ww = (ui.p.measure(win_lbl, 12.0, 500).ceil() + 24.0).max(128.0);
    ui.button(foot.cut_left(ww), None, win_lbl, Kind::Normal, Act::Url("ms-settings:network-proxy".into()));
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let full = ui.p.area();

    let (state, active_country, active_code) = effective(st);
    let now = Instant::now();
    let bounds = st.nord.current_bounds(now);
    let pulse = st.nord.pulse_progress(now);

    let mut right = full;
    let side_col = right.cut_left(SIDE_W);

    // 1. Seamless borderless vector map in the open right area (ZERO vertical divider bar).
    draw_map_layer(ui, right, state, &active_country, &active_code, bounds, pulse);

    // 2. Borderless floating country sidebar on the left.
    let mut side = side_col.inset(14.0, 14.0);
    let search_r = side.cut_top(SEARCH_H);
    side.cut_top(8.0);
    ui.field(search_r, Field::Vpn, tr("Search"), Some(g::SEARCH), 13.0);

    if st.draft(Field::Vpn).trim().is_empty() && state == NordConn::Disconnected && st.nord.nord.can_toggle {
        let qr = side.cut_top(QUICK_H).inset(0.0, 2.0);
        side.cut_top(4.0);
        let fast_lbl = loc("Fastest server", "Serveur le plus rapide");
        ui.spot(qr, fast_lbl, 10.0, Act::NordQuick);
        let mut qq = qr.inset(8.0, 0.0);
        let icon_r = qq.cut_left(22.0).center(20.0, 20.0);
        ui.p.fill(icon_r, 6.0, c.good.alpha(0.20));
        ui.p.icon(g::SHIELD, icon_r, 11.5, c.good);
        qq.cut_left(8.0);
        ui.text(fast_lbl, qq, 12.5, 600, c.text);
    }

    let items = entries(st);
    if items.is_empty() {
        ui.empty(side, g::GLOBE, tr("Nothing found"), st.draft(Field::Vpn));
    } else {
        ui.out.body = Some((side, list_height(&items)));
    }

    // 3. Floating macOS frosted glass chrome (hero pill, region switcher, status strip).
    draw_map_chrome(ui, right, state, &active_country, &active_code);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let (state, active_country, _) = effective(st);
    let items = entries(st);
    let mut a = ui.p.area();

    for entry in items {
        match entry {
            Entry::Heading(h) => {
                ui.text(h, a.cut_top(TITLE_H).inset(8.0, 0.0), 11.0, 600, c.faint);
            }
            Entry::Country(country) => {
                let r = a.cut_top(ROW_H).inset(0.0, 1.5);
                let is_active = state != NordConn::Disconnected && active_country.eq_ignore_ascii_case(&country.name);
                if is_active {
                    let tint = if state == NordConn::Connected { c.good } else { c.accent };
                    ui.p.fill(r, 9.0, tint.alpha(0.18));
                }
                let act = if is_active && state == NordConn::Connected { Act::NordDisconnect } else { Act::NordCountry(country.name.clone()) };
                let s = ui.spot(r, &country.name, 9.0, act);
                if is_active {
                    s.detail = if state == NordConn::Connected { tr("Connected").into() } else { loc("Connecting…", "Connexion…").into() };
                }
                let mut q = r.inset(8.0, 0.0);
                let flag_r = q.cut_left(24.0);
                draw_flag(ui, flag_r, &country.code);
                q.cut_left(8.0);
                if is_active {
                    let right_col = if state == NordConn::Connected { c.good } else { c.accent };
                    ui.p.icon(if state == NordConn::Connected { g::CHECK } else { g::SHIELD }, q.cut_right(18.0), 12.0, right_col);
                    q.cut_right(2.0);
                }
                ui.text(&country.name, q, 12.5, if is_active { 600 } else { 400 }, c.text);
            }
        }
    }
}
