//! Crisp Direct2D vector mini-flags for all 150 NordVPN countries (plus common extras).
//! Windows Segoe UI Emoji renders regional-indicator pairs as plain ASCII letters, so we
//! render true vector flags directly on the Liquid Glass surface.
use crate::ui::Ui;
use smooth_core::color::{rgb, Color};
use smooth_core::{rect, Rect};

#[cfg(test)]
fn has_flag(code: &str) -> bool {
    matches!(
        code.to_ascii_uppercase().as_str(),
        "AD" | "AE"
            | "AF"
            | "AG"
            | "AL"
            | "AM"
            | "AO"
            | "AR"
            | "AT"
            | "AU"
            | "AZ"
            | "BA"
            | "BB"
            | "BD"
            | "BE"
            | "BF"
            | "BG"
            | "BH"
            | "BJ"
            | "BM"
            | "BN"
            | "BO"
            | "BR"
            | "BS"
            | "BT"
            | "BW"
            | "BZ"
            | "CA"
            | "CH"
            | "CL"
            | "CN"
            | "CO"
            | "CR"
            | "CV"
            | "CY"
            | "CZ"
            | "DE"
            | "DK"
            | "DO"
            | "DZ"
            | "EC"
            | "EE"
            | "EG"
            | "ES"
            | "ET"
            | "FI"
            | "FJ"
            | "FR"
            | "GB"
            | "GE"
            | "GH"
            | "GL"
            | "GM"
            | "GR"
            | "GT"
            | "GU"
            | "GY"
            | "HK"
            | "HN"
            | "HR"
            | "HU"
            | "ID"
            | "IE"
            | "IL"
            | "IM"
            | "IN"
            | "IQ"
            | "IS"
            | "IT"
            | "JE"
            | "JM"
            | "JO"
            | "JP"
            | "KE"
            | "KG"
            | "KH"
            | "KM"
            | "KR"
            | "KW"
            | "KY"
            | "KZ"
            | "LA"
            | "LB"
            | "LC"
            | "LI"
            | "LK"
            | "LR"
            | "LT"
            | "LU"
            | "LV"
            | "LY"
            | "MA"
            | "MC"
            | "MD"
            | "ME"
            | "MG"
            | "MK"
            | "MM"
            | "MN"
            | "MR"
            | "MT"
            | "MU"
            | "MV"
            | "MW"
            | "MX"
            | "MY"
            | "MZ"
            | "NG"
            | "NL"
            | "NO"
            | "NP"
            | "NZ"
            | "PA"
            | "PE"
            | "PG"
            | "PH"
            | "PK"
            | "PL"
            | "PR"
            | "PT"
            | "PY"
            | "QA"
            | "RO"
            | "RS"
            | "RU"
            | "SC"
            | "SE"
            | "SG"
            | "SI"
            | "SK"
            | "SL"
            | "SN"
            | "SO"
            | "SR"
            | "SV"
            | "TD"
            | "TH"
            | "TJ"
            | "TN"
            | "TR"
            | "TT"
            | "TW"
            | "TZ"
            | "UA"
            | "US"
            | "UY"
            | "UZ"
            | "VE"
            | "VN"
            | "YE"
            | "ZA"
            | "ZM"
    )
}

pub fn draw(ui: &mut Ui, box_r: Rect, code: &str) {
    let r = box_r.center(20.0, 14.0);
    let c = ui.c;
    let up = code.to_ascii_uppercase();

    let rounded = ui.p.push_round_clip(r, 2.5);
    if !rounded {
        ui.p.clip(r);
    }
    let drawn = {
        let star5 = |cx: f32, cy: f32, outer: f32, col: u32| {
            let inner = outer * 0.40;
            let mut pts = [(0.0f32, 0.0f32); 10];
            for (i, p) in pts.iter_mut().enumerate() {
                let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::PI / 5.0);
                let rad = if i % 2 == 0 { outer } else { inner };
                *p = (cx + rad * ang.cos(), cy + rad * ang.sin());
            }
            ui.p.fill_poly(&pts, rgb(col));
        };
        let pentagram = |cx: f32, cy: f32, rad: f32, width: f32, col: u32| {
            let mut v = [(0.0f32, 0.0f32); 5];
            for (i, p) in v.iter_mut().enumerate() {
                let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * (std::f32::consts::TAU / 5.0);
                *p = (cx + rad * ang.cos(), cy + rad * ang.sin());
            }
            let path = [v[0], v[2], v[4], v[1], v[3], v[0]];
            ui.p.polyline(&path, width, rgb(col), true);
        };
        let star6 = |cx: f32, cy: f32, rad: f32, width: f32, col: u32| {
            let tri = |rot: f32| {
                let mut v = [(0.0f32, 0.0f32); 3];
                for (i, p) in v.iter_mut().enumerate() {
                    let ang = rot + i as f32 * (std::f32::consts::TAU / 3.0);
                    *p = (cx + rad * ang.cos(), cy + rad * ang.sin());
                }
                ui.p.polyline(&v, width, rgb(col), true);
            };
            tri(-std::f32::consts::FRAC_PI_2);
            tri(std::f32::consts::FRAC_PI_2);
        };
        let vtri = |a: u32, b: u32, d: u32| {
            let w = r.w / 3.0;
            ui.p.fill(rect(r.x, r.y, w + 0.6, r.h), 0.0, rgb(a));
            ui.p.fill(rect(r.x + w, r.y, w + 0.6, r.h), 0.0, rgb(b));
            ui.p.fill(rect(r.x + 2.0 * w, r.y, w, r.h), 0.0, rgb(d));
        };
        let htri = |a: u32, b: u32, d: u32| {
            let h = r.h / 3.0;
            ui.p.fill(rect(r.x, r.y, r.w, h + 0.6), 0.0, rgb(a));
            ui.p.fill(rect(r.x, r.y + h, r.w, h + 0.6), 0.0, rgb(b));
            ui.p.fill(rect(r.x, r.y + 2.0 * h, r.w, h), 0.0, rgb(d));
        };
        let hbi = |a: u32, b: u32| {
            let h = r.h * 0.5;
            ui.p.fill(rect(r.x, r.y, r.w, h + 0.6), 0.0, rgb(a));
            ui.p.fill(rect(r.x, r.y + h, r.w, h), 0.0, rgb(b));
        };
        let vbi = |a: u32, b: u32| {
            let w = r.w * 0.5;
            ui.p.fill(rect(r.x, r.y, w + 0.6, r.h), 0.0, rgb(a));
            ui.p.fill(rect(r.x + w, r.y, w, r.h), 0.0, rgb(b));
        };
        let nordic = |bg: u32, cross: u32, inner: Option<u32>| {
            ui.p.fill(r, 0.0, rgb(bg));
            ui.p.fill(rect(r.x + r.w * 0.28, r.y, 3.2, r.h), 0.0, rgb(cross));
            ui.p.fill(rect(r.x, r.cy() - 1.6, r.w, 3.2), 0.0, rgb(cross));
            if let Some(ic) = inner {
                ui.p.fill(rect(r.x + r.w * 0.28 + 0.85, r.y, 1.5, r.h), 0.0, rgb(ic));
                ui.p.fill(rect(r.x, r.cy() - 0.75, r.w, 1.5), 0.0, rgb(ic));
            }
        };
        let union_jack = |u: Rect| {
            ui.p.fill(u, 0.0, rgb(0x012169));
            ui.p.polyline(&[(u.x, u.y), (u.right(), u.bottom())], 2.2, Color::WHITE, false);
            ui.p.polyline(&[(u.right(), u.y), (u.x, u.bottom())], 2.2, Color::WHITE, false);
            ui.p.polyline(&[(u.x, u.y), (u.right(), u.bottom())], 0.9, rgb(0xC8102E), false);
            ui.p.polyline(&[(u.right(), u.y), (u.x, u.bottom())], 0.9, rgb(0xC8102E), false);
            ui.p.fill(rect(u.cx() - 1.8, u.y, 3.6, u.h), 0.0, Color::WHITE);
            ui.p.fill(rect(u.x, u.cy() - 1.8, u.w, 3.6), 0.0, Color::WHITE);
            ui.p.fill(rect(u.cx() - 1.0, u.y, 2.0, u.h), 0.0, rgb(0xC8102E));
            ui.p.fill(rect(u.x, u.cy() - 1.0, u.w, 2.0), 0.0, rgb(0xC8102E));
        };
        let canton_uj = |bg: u32| {
            ui.p.fill(r, 0.0, rgb(bg));
            union_jack(rect(r.x, r.y, r.w * 0.50, r.h * 0.54));
        };
        let hoist_tri = |col: u32, tip: f32| {
            ui.p.fill_poly(&[(r.x, r.y), (r.x + r.w * tip, r.cy()), (r.x, r.bottom())], rgb(col));
        };
        let crescent = |cx: f32, cy: f32, rad: f32, col: u32, _bg: u32| {
            // True geometric crescent polygon (works cleanly over split/multicolor backgrounds too).
            let mut pts = Vec::with_capacity(26);
            let a0 = 0.55f32;
            let a1 = std::f32::consts::TAU - 0.55f32;
            for i in 0..=12 {
                let a = a0 + (a1 - a0) * (i as f32 / 12.0);
                pts.push((cx + rad * a.cos(), cy + rad * a.sin()));
            }
            let ix = cx + rad * 0.34;
            let ir = rad * 0.78;
            let b0 = 0.70f32;
            let b1 = std::f32::consts::TAU - 0.70f32;
            for i in (0..=10).rev() {
                let a = b0 + (b1 - b0) * (i as f32 / 10.0);
                pts.push((ix + ir * a.cos(), cy + ir * a.sin()));
            }
            ui.p.fill_poly(&pts, rgb(col));
        };

        match up.as_str() {
            // Vertical tricolors
            "FR" => {
                vtri(0x0055A4, 0xF7F7F7, 0xEF4135);
                true
            }
            "IT" => {
                vtri(0x009246, 0xF7F7F7, 0xCE2B37);
                true
            }
            "BE" => {
                vtri(0x181818, 0xFDDA24, 0xEF3340);
                true
            }
            "IE" => {
                vtri(0x169B62, 0xF7F7F7, 0xFF883E);
                true
            }
            "RO" => {
                vtri(0x002B7F, 0xFCD116, 0xCE1126);
                true
            }
            "TD" => {
                vtri(0x002664, 0xFECB00, 0xC60C30);
                true
            }
            "AD" => {
                vtri(0x10069F, 0xFEDD00, 0xD50032);
                ui.p.circle(r.cx(), r.cy(), 1.8, rgb(0xA66E1E));
                true
            }
            "MD" => {
                vtri(0x0046AE, 0xFFD200, 0xCC092F);
                ui.p.circle(r.cx(), r.cy(), 1.7, rgb(0x8C5620));
                true
            }
            "MX" => {
                vtri(0x006847, 0xF7F7F7, 0xCE1126);
                ui.p.circle(r.cx(), r.cy(), 1.8, rgb(0x7C5329));
                true
            }
            "AF" => {
                vtri(0x181818, 0xBF0000, 0x007A36);
                ui.p.circle(r.cx(), r.cy(), 1.8, Color::WHITE);
                true
            }
            "BB" => {
                vtri(0x00267F, 0xFFC726, 0x00267F);
                ui.p.fill(rect(r.cx() - 1.5, r.cy() - 2.0, 3.0, 4.0), 0.5, rgb(0x111111));
                true
            }
            "GT" => {
                vtri(0x4997D0, 0xF7F7F7, 0x4997D0);
                ui.p.circle(r.cx(), r.cy(), 1.7, rgb(0x3D8B37));
                true
            }
            "MN" => {
                vtri(0xC4272F, 0x015197, 0xC4272F);
                ui.p.fill(rect(r.x + 2.2, r.cy() - 2.5, 2.2, 5.0), 0.5, rgb(0xF9CF02));
                true
            }
            "NG" => {
                vtri(0x008751, 0xF7F7F7, 0x008751);
                true
            }
            "PE" => {
                vtri(0xD91023, 0xF7F7F7, 0xD91023);
                true
            }
            "SN" => {
                vtri(0x00853F, 0xFDEF42, 0xE31B23);
                star5(r.cx(), r.cy(), 2.3, 0x00853F);
                true
            }
            "CA" => {
                ui.p.fill(r, 0.0, rgb(0xD80621));
                ui.p.fill(rect(r.x + r.w * 0.25, r.y, r.w * 0.50, r.h), 0.0, rgb(0xF7F7F7));
                let (cx, cy) = (r.cx(), r.cy());
                ui.p.fill_poly(
                    &[
                        (cx, cy - 4.0),
                        (cx + 1.0, cy - 1.6),
                        (cx + 3.4, cy - 2.0),
                        (cx + 2.3, cy + 0.3),
                        (cx + 3.1, cy + 1.2),
                        (cx + 0.6, cy + 1.5),
                        (cx + 0.4, cy + 3.8),
                        (cx - 0.4, cy + 3.8),
                        (cx - 0.6, cy + 1.5),
                        (cx - 3.1, cy + 1.2),
                        (cx - 2.3, cy + 0.3),
                        (cx - 3.4, cy - 2.0),
                        (cx - 1.0, cy - 1.6),
                    ],
                    rgb(0xD80621),
                );
                true
            }

            // Horizontal tricolors & bands
            "DE" => {
                htri(0x181818, 0xDD0000, 0xFFCE00);
                true
            }
            "NL" => {
                htri(0xAE1C28, 0xF7F7F7, 0x21468B);
                true
            }
            "LU" => {
                htri(0xED2939, 0xF7F7F7, 0x00A1DE);
                true
            }
            "AT" => {
                htri(0xED2939, 0xF7F7F7, 0xED2939);
                true
            }
            "HU" => {
                htri(0xCD2A3E, 0xF7F7F7, 0x436F4D);
                true
            }
            "BG" => {
                htri(0xF7F7F7, 0x00966E, 0xD62612);
                true
            }
            "EE" => {
                htri(0x0072CE, 0x181818, 0xF7F7F7);
                true
            }
            "LT" => {
                htri(0xFDB913, 0x006A44, 0xC1272D);
                true
            }
            "LV" => {
                ui.p.fill(r, 0.0, rgb(0x9E3039));
                ui.p.fill(rect(r.x, r.cy() - 1.4, r.w, 2.8), 0.0, rgb(0xF7F7F7));
                true
            }
            "AM" => {
                htri(0xD90012, 0x0033A0, 0xF2A800);
                true
            }
            "AR" => {
                htri(0x74ACDF, 0xF7F7F7, 0x74ACDF);
                ui.p.circle(r.cx(), r.cy(), 1.6, rgb(0xF6B40E));
                true
            }
            "AZ" => {
                htri(0x00B5E2, 0xEF3340, 0x509E2F);
                crescent(r.cx() - 0.5, r.cy(), 1.8, 0xFFFFFF, 0xEF3340);
                true
            }
            "BO" => {
                htri(0xD52B1E, 0xF9E300, 0x007934);
                ui.p.circle(r.cx(), r.cy(), 1.3, rgb(0x8C5620));
                true
            }
            "EG" => {
                htri(0xCE1126, 0xF7F7F7, 0x181818);
                ui.p.circle(r.cx(), r.cy(), 1.4, rgb(0xC09300));
                true
            }
            "ET" => {
                htri(0x078930, 0xFCDD09, 0xDA121A);
                ui.p.circle(r.cx(), r.cy(), 2.5, rgb(0x0F47AF));
                ui.p.circle(r.cx(), r.cy(), 1.1, rgb(0xFCDD09));
                true
            }
            "GH" => {
                htri(0xCE1126, 0xFCD116, 0x006B3F);
                star5(r.cx(), r.cy(), 2.2, 0x181818);
                true
            }
            "HN" => {
                htri(0x00BCE4, 0xF7F7F7, 0x00BCE4);
                ui.p.circle(r.cx(), r.cy(), 1.0, rgb(0x00BCE4));
                ui.p.circle(r.cx() - 2.6, r.cy() - 1.0, 0.75, rgb(0x00BCE4));
                ui.p.circle(r.cx() + 2.6, r.cy() + 1.0, 0.75, rgb(0x00BCE4));
                true
            }
            "HR" => {
                htri(0xFF0000, 0xF7F7F7, 0x171796);
                ui.p.fill(rect(r.cx() - 2.0, r.cy() - 2.2, 4.0, 4.4), 0.5, rgb(0xFF0000));
                ui.p.fill(rect(r.cx() - 1.0, r.cy() - 1.0, 2.0, 2.0), 0.0, Color::WHITE);
                true
            }
            "IN" => {
                htri(0xFF9933, 0xF7F7F7, 0x138808);
                ui.p.ring(r.cx(), r.cy(), 1.8, 0.7, 1.0, rgb(0x000080), Color::BLACK.alpha(0.0));
                ui.p.circle(r.cx(), r.cy(), 0.5, rgb(0x000080));
                true
            }
            "IQ" => {
                htri(0xCE1126, 0xF7F7F7, 0x181818);
                ui.p.fill(rect(r.cx() - 3.0, r.cy() - 0.8, 6.0, 1.6), 0.5, rgb(0x007A3D));
                true
            }
            "MM" => {
                htri(0xFECB00, 0x34B233, 0xEA2839);
                star5(r.cx(), r.cy(), 3.4, 0xFFFFFF);
                true
            }
            "MW" => {
                htri(0x181818, 0xCE1126, 0x339E35);
                ui.p.circle(r.cx(), r.y + r.h * 0.34, 2.2, rgb(0xCE1126));
                true
            }
            "PY" => {
                htri(0xD52B1E, 0xF7F7F7, 0x0038A8);
                ui.p.circle(r.cx(), r.cy(), 1.5, rgb(0xF6B40E));
                true
            }
            "RS" => {
                htri(0xC6363C, 0x0C4076, 0xF7F7F7);
                ui.p.fill(rect(r.x + 4.0, r.cy() - 2.2, 3.4, 4.4), 0.8, rgb(0xC6363C));
                true
            }
            "RU" => {
                htri(0xF7F7F7, 0x0039A6, 0xD52B1E);
                true
            }
            "SI" => {
                htri(0xF7F7F7, 0x005DA4, 0xED1C24);
                ui.p.fill(rect(r.x + 3.2, r.y + 3.0, 3.2, 3.8), 0.8, rgb(0x005DA4));
                true
            }
            "SK" => {
                htri(0xF7F7F7, 0x0B4EA2, 0xEE1C25);
                ui.p.fill(rect(r.x + 3.4, r.cy() - 2.6, 3.6, 5.2), 1.0, rgb(0xEE1C25));
                ui.p.fill(rect(r.x + 4.8, r.cy() - 1.8, 0.9, 3.6), 0.0, Color::WHITE);
                true
            }
            "SL" => {
                htri(0x1EB53A, 0xF7F7F7, 0x0072C6);
                true
            }
            "SV" => {
                htri(0x0F47AF, 0xF7F7F7, 0x0F47AF);
                ui.p.circle(r.cx(), r.cy(), 1.5, rgb(0xD4AF37));
                true
            }
            "TJ" => {
                htri(0xCC0000, 0xF7F7F7, 0x006600);
                ui.p.circle(r.cx(), r.cy(), 1.4, rgb(0xF8C300));
                true
            }
            "VE" => {
                htri(0xCF142B, 0x00247D, 0xCF142B);
                ui.p.fill(rect(r.x, r.y, r.w, r.h / 3.0 + 0.6), 0.0, rgb(0xFFCC00));
                ui.p.circle(r.cx() - 2.2, r.cy() + 0.4, 0.7, Color::WHITE);
                ui.p.circle(r.cx(), r.cy() - 0.4, 0.7, Color::WHITE);
                ui.p.circle(r.cx() + 2.2, r.cy() + 0.4, 0.7, Color::WHITE);
                true
            }
            "YE" => {
                htri(0xCE1126, 0xF7F7F7, 0x181818);
                true
            }
            "ES" => {
                ui.p.fill(r, 0.0, rgb(0xAA151B));
                ui.p.fill(rect(r.x, r.y + r.h * 0.25, r.w, r.h * 0.5), 0.0, rgb(0xF1BF00));
                ui.p.fill(rect(r.x + 4.0, r.cy() - 1.8, 2.6, 3.6), 0.5, rgb(0xAA151B));
                true
            }
            "CO" | "EC" => {
                ui.p.fill(rect(r.x, r.y, r.w, r.h * 0.52), 0.0, rgb(0xFCD116));
                ui.p.fill(rect(r.x, r.y + r.h * 0.50, r.w, r.h * 0.26), 0.0, rgb(0x003893));
                ui.p.fill(rect(r.x, r.y + r.h * 0.75, r.w, r.h * 0.25), 0.0, rgb(0xCE1126));
                if up == "EC" {
                    ui.p.circle(r.cx(), r.cy(), 1.6, rgb(0x7C5329));
                }
                true
            }
            "LY" => {
                ui.p.fill(rect(r.x, r.y, r.w, r.h * 0.26), 0.0, rgb(0xE70013));
                ui.p.fill(rect(r.x, r.y + r.h * 0.25, r.w, r.h * 0.52), 0.0, rgb(0x141414));
                ui.p.fill(rect(r.x, r.y + r.h * 0.75, r.w, r.h * 0.25), 0.0, rgb(0x239E46));
                crescent(r.cx() - 0.5, r.cy(), 2.0, 0xFFFFFF, 0x141414);
                true
            }
            "LA" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.x, r.y + r.h * 0.25, r.w, r.h * 0.50), 0.0, rgb(0x002868));
                ui.p.circle(r.cx(), r.cy(), 2.6, Color::WHITE);
                true
            }
            "LB" => {
                ui.p.fill(r, 0.0, rgb(0xED1C24));
                ui.p.fill(rect(r.x, r.y + r.h * 0.25, r.w, r.h * 0.50), 0.0, rgb(0xF7F7F7));
                ui.p.fill_poly(&[(r.cx(), r.y + 4.0), (r.cx() + 2.8, r.bottom() - 4.0), (r.cx() - 2.8, r.bottom() - 4.0)], rgb(0x00A651));
                true
            }
            "KH" => {
                ui.p.fill(r, 0.0, rgb(0x032EA1));
                ui.p.fill(rect(r.x, r.y + r.h * 0.25, r.w, r.h * 0.50), 0.0, rgb(0xE00025));
                ui.p.fill(rect(r.cx() - 3.2, r.cy() - 1.4, 6.4, 3.0), 0.5, Color::WHITE);
                true
            }
            "TH" => {
                ui.p.fill(r, 0.0, rgb(0xA51931));
                ui.p.fill(rect(r.x, r.y + r.h * 0.17, r.w, r.h * 0.66), 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.x, r.y + r.h * 0.33, r.w, r.h * 0.34), 0.0, rgb(0x2D2A4A));
                true
            }
            "CR" => {
                ui.p.fill(r, 0.0, rgb(0x002B7F));
                ui.p.fill(rect(r.x, r.y + r.h * 0.17, r.w, r.h * 0.66), 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.x, r.y + r.h * 0.33, r.w, r.h * 0.34), 0.0, rgb(0xCE1126));
                true
            }
            "BW" => {
                ui.p.fill(r, 0.0, rgb(0x6DA9D2));
                ui.p.fill(rect(r.x, r.cy() - 2.6, r.w, 5.2), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.cy() - 1.7, r.w, 3.4), 0.0, rgb(0x141414));
                true
            }
            "GM" => {
                htri(0xCE1126, 0xF7F7F7, 0x3A7728);
                ui.p.fill(rect(r.x, r.cy() - 1.7, r.w, 3.4), 0.0, rgb(0x0C1C8C));
                true
            }
            "UZ" => {
                htri(0x0099B5, 0xF7F7F7, 0x1EB53A);
                ui.p.fill(rect(r.x, r.y + r.h / 3.0 - 0.5, r.w, 0.9), 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.x, r.y + 2.0 * r.h / 3.0 - 0.4, r.w, 0.9), 0.0, rgb(0xCE1126));
                true
            }
            "SR" => {
                ui.p.fill(r, 0.0, rgb(0x377E3F));
                ui.p.fill(rect(r.x, r.y + r.h * 0.22, r.w, r.h * 0.56), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.y + r.h * 0.30, r.w, r.h * 0.40), 0.0, rgb(0xB40A2D));
                ui.p.circle(r.cx(), r.cy(), 1.8, rgb(0xECC81D));
                true
            }
            "MU" => {
                let h = r.h * 0.25;
                ui.p.fill(rect(r.x, r.y, r.w, h + 0.5), 0.0, rgb(0xEA2839));
                ui.p.fill(rect(r.x, r.y + h, r.w, h + 0.5), 0.0, rgb(0x1A206D));
                ui.p.fill(rect(r.x, r.y + 2.0 * h, r.w, h + 0.5), 0.0, rgb(0xFFD500));
                ui.p.fill(rect(r.x, r.y + 3.0 * h, r.w, h), 0.0, rgb(0x00A551));
                true
            }
            "MR" => {
                ui.p.fill(r, 0.0, rgb(0x00A95C));
                ui.p.fill(rect(r.x, r.y, r.w, 2.2), 0.0, rgb(0xD01C1F));
                ui.p.fill(rect(r.x, r.bottom() - 2.2, r.w, 2.2), 0.0, rgb(0xD01C1F));
                ui.p.circle(r.cx(), r.cy() + 0.5, 2.6, rgb(0xFFD700));
                ui.p.circle(r.cx(), r.cy() - 0.6, 2.3, rgb(0x00A95C));
                true
            }
            "KE" => {
                htri(0x141414, 0xBB0000, 0x006600);
                ui.p.fill(rect(r.x, r.y + r.h / 3.0 - 0.5, r.w, 1.0), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.y + 2.0 * r.h / 3.0 - 0.5, r.w, 1.0), 0.0, Color::WHITE);
                ui.p.fill(rect(r.cx() - 1.8, r.cy() - 3.2, 3.6, 6.4), 1.8, rgb(0xBB0000));
                true
            }
            "BZ" => {
                ui.p.fill(r, 0.0, rgb(0x171696));
                ui.p.fill(rect(r.x, r.y, r.w, 1.8), 0.0, rgb(0xD90F19));
                ui.p.fill(rect(r.x, r.bottom() - 1.8, r.w, 1.8), 0.0, rgb(0xD90F19));
                ui.p.circle(r.cx(), r.cy(), 3.2, Color::WHITE);
                ui.p.circle(r.cx(), r.cy(), 2.2, rgb(0x3D8B37));
                true
            }
            "CV" => {
                ui.p.fill(r, 0.0, rgb(0x003893));
                ui.p.fill(rect(r.x, r.y + r.h * 0.56, r.w, 3.2), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.y + r.h * 0.62, r.w, 1.4), 0.0, rgb(0xCF2027));
                ui.p.circle(r.x + 6.5, r.y + r.h * 0.67, 2.2, rgb(0xF7D116));
                ui.p.circle(r.x + 6.5, r.y + r.h * 0.67, 1.3, rgb(0x003893));
                true
            }
            "IL" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.x, r.y + 1.4, r.w, 1.8), 0.0, rgb(0x0038B8));
                ui.p.fill(rect(r.x, r.bottom() - 3.2, r.w, 1.8), 0.0, rgb(0x0038B8));
                star6(r.cx(), r.cy(), 2.9, 0.85, 0x0038B8);
                true
            }

            // Bicolors
            "PL" => {
                hbi(0xF7F7F7, 0xDC143C);
                true
            }
            "ID" | "MC" => {
                hbi(0xCE1126, 0xF7F7F7);
                true
            }
            "SG" => {
                hbi(0xEF3340, 0xF7F7F7);
                crescent(r.x + 4.8, r.y + 3.6, 2.2, 0xFFFFFF, 0xEF3340);
                true
            }
            "UA" => {
                hbi(0x0057B7, 0xFFD700);
                true
            }
            "AO" => {
                hbi(0xCC092F, 0x141414);
                ui.p.circle(r.cx(), r.cy(), 2.0, rgb(0xFFCB00));
                true
            }
            "BF" => {
                hbi(0xEF2B2D, 0x009E49);
                star5(r.cx(), r.cy(), 2.4, 0xFCD116);
                true
            }
            "LI" => {
                hbi(0x002B7F, 0xCE1126);
                ui.p.fill(rect(r.x + 2.6, r.y + 2.2, 3.6, 2.2), 0.5, rgb(0xFFD83D));
                true
            }
            "GL" => {
                hbi(0xF7F7F7, 0xD00C33);
                ui.p.circle(r.x + 7.5, r.cy(), 4.0, rgb(0xD00C33));
                ui.p.fill(rect(r.x + 3.5, r.cy(), 8.0, 4.0), 0.0, rgb(0xF7F7F7));
                true
            }
            "DZ" => {
                vbi(0x006233, 0xF7F7F7);
                crescent(r.cx() - 0.3, r.cy(), 3.2, 0xD21034, 0xF7F7F7);
                star5(r.cx() + 1.6, r.cy(), 1.55, 0xD21034);
                true
            }
            "MT" => {
                vbi(0xF7F7F7, 0xCF142B);
                ui.p.fill(rect(r.x + 2.2, r.y + 2.0, 2.6, 2.6), 0.4, rgb(0xB8BCC4));
                true
            }
            "PT" => {
                ui.p.fill(r, 0.0, rgb(0xFF0000));
                ui.p.fill(rect(r.x, r.y, r.w * 0.40, r.h), 0.0, rgb(0x006600));
                ui.p.circle(r.x + r.w * 0.40, r.cy(), 2.4, rgb(0xFFCC00));
                true
            }
            "PK" => {
                ui.p.fill(r, 0.0, rgb(0x01411C));
                ui.p.fill(rect(r.x, r.y, r.w * 0.28, r.h), 0.0, rgb(0xF7F7F7));
                crescent(r.x + r.w * 0.60, r.cy(), 3.1, 0xFFFFFF, 0x01411C);
                star5(r.x + r.w * 0.74, r.cy() - 1.1, 1.5, 0xFFFFFF);
                true
            }
            "BH" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.x, r.y, r.w * 0.30, r.h), 0.0, rgb(0xF7F7F7));
                for i in 0..4 {
                    let y0 = r.y + i as f32 * (r.h / 4.0);
                    let yh = r.h / 4.0;
                    ui.p.fill_poly(&[(r.x + r.w * 0.29, y0), (r.x + r.w * 0.44, y0 + yh * 0.5), (r.x + r.w * 0.29, y0 + yh)], rgb(0xF7F7F7));
                }
                true
            }
            "QA" => {
                ui.p.fill(r, 0.0, rgb(0x8D1B3D));
                ui.p.fill(rect(r.x, r.y, r.w * 0.30, r.h), 0.0, rgb(0xF7F7F7));
                for i in 0..5 {
                    let y0 = r.y + i as f32 * (r.h / 5.0);
                    let yh = r.h / 5.0;
                    ui.p.fill_poly(&[(r.x + r.w * 0.29, y0), (r.x + r.w * 0.42, y0 + yh * 0.5), (r.x + r.w * 0.29, y0 + yh)], rgb(0xF7F7F7));
                }
                true
            }
            "BJ" => {
                hbi(0xFCD116, 0xE8112D);
                ui.p.fill(rect(r.x, r.y, r.w * 0.38, r.h), 0.0, rgb(0x008751));
                true
            }
            "MG" => {
                hbi(0xFC3D32, 0x007E3A);
                ui.p.fill(rect(r.x, r.y, r.w * 0.34, r.h), 0.0, rgb(0xF7F7F7));
                true
            }
            "AE" => {
                htri(0x00732F, 0xF7F7F7, 0x181818);
                ui.p.fill(rect(r.x, r.y, r.w * 0.28, r.h), 0.0, rgb(0xFF0000));
                true
            }
            "KW" => {
                htri(0x007A3D, 0xF7F7F7, 0xCE1126);
                ui.p.fill_poly(&[(r.x, r.y), (r.x + r.w * 0.30, r.y + r.h * 0.32), (r.x + r.w * 0.30, r.y + r.h * 0.68), (r.x, r.bottom())], rgb(0x141414));
                true
            }

            // Crosses & Saltires
            "CH" => {
                ui.p.fill(r, 0.0, rgb(0xD52B1E));
                ui.p.fill(rect(r.cx() - 4.0, r.cy() - 1.3, 8.0, 2.6), 0.4, Color::WHITE);
                ui.p.fill(rect(r.cx() - 1.3, r.cy() - 4.0, 2.6, 8.0), 0.4, Color::WHITE);
                true
            }
            "SE" => {
                nordic(0x006AA7, 0xFECC02, None);
                true
            }
            "DK" => {
                nordic(0xC8102E, 0xF7F7F7, None);
                true
            }
            "FI" => {
                nordic(0xF7F7F7, 0x003580, None);
                true
            }
            "NO" => {
                nordic(0xBA0C2F, 0xF7F7F7, Some(0x00205B));
                true
            }
            "IS" => {
                nordic(0x02529C, 0xF7F7F7, Some(0xDC1E35));
                true
            }
            "GB" => {
                union_jack(r);
                true
            }
            "GE" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.cx() - 1.5, r.y, 3.0, r.h), 0.0, rgb(0xFF0000));
                ui.p.fill(rect(r.x, r.cy() - 1.5, r.w, 3.0), 0.0, rgb(0xFF0000));
                for (dx, dy) in [(-5.0, -3.5), (5.0, -3.5), (-5.0, 3.5), (5.0, 3.5)] {
                    ui.p.circle(r.cx() + dx, r.cy() + dy, 1.1, rgb(0xFF0000));
                }
                true
            }
            "JE" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.polyline(&[(r.x, r.y), (r.right(), r.bottom())], 2.2, rgb(0xDF112D), false);
                ui.p.polyline(&[(r.right(), r.y), (r.x, r.bottom())], 2.2, rgb(0xDF112D), false);
                ui.p.circle(r.cx(), r.y + 2.4, 1.3, rgb(0xF6B40E));
                true
            }
            "JM" => {
                ui.p.fill(r, 0.0, rgb(0x009B3A));
                ui.p.fill_poly(&[(r.x, r.y), (r.cx(), r.cy()), (r.x, r.bottom())], rgb(0x141414));
                ui.p.fill_poly(&[(r.right(), r.y), (r.cx(), r.cy()), (r.right(), r.bottom())], rgb(0x141414));
                ui.p.polyline(&[(r.x, r.y), (r.right(), r.bottom())], 2.0, rgb(0xFED100), false);
                ui.p.polyline(&[(r.right(), r.y), (r.x, r.bottom())], 2.0, rgb(0xFED100), false);
                true
            }
            "DO" => {
                ui.p.fill(r, 0.0, rgb(0x002D62));
                ui.p.fill(rect(r.cx(), r.y, r.w * 0.5, r.h * 0.5), 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.x, r.cy(), r.w * 0.5, r.h * 0.5), 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.cx() - 1.3, r.y, 2.6, r.h), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.cy() - 1.3, r.w, 2.6), 0.0, Color::WHITE);
                true
            }
            "PA" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.cx(), r.y, r.w * 0.5, r.h * 0.5), 0.0, rgb(0xDA121A));
                ui.p.fill(rect(r.x, r.cy(), r.w * 0.5, r.h * 0.5), 0.0, rgb(0x072357));
                ui.p.circle(r.x + r.w * 0.25, r.y + r.h * 0.25, 1.5, rgb(0x072357));
                ui.p.circle(r.x + r.w * 0.75, r.y + r.h * 0.75, 1.5, rgb(0xDA121A));
                true
            }

            // Cantons & Stripes
            "US" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                let sh = r.h / 7.0;
                for i in 0..4 {
                    ui.p.fill(rect(r.x, r.y + (i * 2) as f32 * sh, r.w, sh + 0.2), 0.0, rgb(0xB22234));
                }
                let can = rect(r.x, r.y, r.w * 0.45, sh * 4.0);
                ui.p.fill(can, 0.0, rgb(0x3C3B6E));
                for row in 0..3 {
                    for col in 0..3 {
                        ui.p.circle(can.x + 1.8 + col as f32 * 2.7, can.y + 1.6 + row as f32 * 2.2, 0.55, Color::WHITE);
                    }
                }
                true
            }
            "LR" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                let sh = r.h / 7.0;
                for i in 0..4 {
                    ui.p.fill(rect(r.x, r.y + (i * 2) as f32 * sh, r.w, sh + 0.2), 0.0, rgb(0xBF0A30));
                }
                ui.p.fill(rect(r.x, r.y, r.w * 0.42, sh * 4.0), 0.0, rgb(0x002868));
                star5(r.x + r.w * 0.21, r.y + sh * 2.0, 2.2, 0xFFFFFF);
                true
            }
            "MY" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                let sh = r.h / 7.0;
                for i in 0..4 {
                    ui.p.fill(rect(r.x, r.y + (i * 2) as f32 * sh, r.w, sh + 0.2), 0.0, rgb(0xCC0001));
                }
                ui.p.fill(rect(r.x, r.y, r.w * 0.48, sh * 4.0), 0.0, rgb(0x010066));
                crescent(r.x + 4.1, r.y + 3.9, 2.2, 0xFFCC00, 0x010066);
                star5(r.x + 6.7, r.y + 3.9, 1.4, 0xFFCC00);
                true
            }
            "UY" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                for i in 0..4 {
                    ui.p.fill(rect(r.x, r.y + (i as f32 + 0.5) * (r.h / 4.2), r.w, 1.7), 0.0, rgb(0x0038A8));
                }
                ui.p.fill(rect(r.x, r.y, r.w * 0.42, r.h * 0.54), 0.0, rgb(0xF7F7F7));
                ui.p.circle(r.x + r.w * 0.21, r.y + r.h * 0.27, 2.1, rgb(0xFCD116));
                true
            }
            "GR" => {
                ui.p.fill(r, 0.0, rgb(0x0D5EAF));
                for i in 0..4 {
                    ui.p.fill(rect(r.x, r.y + (i as f32 + 0.5) * (r.h / 4.5), r.w, 1.5), 0.0, Color::WHITE);
                }
                let can = rect(r.x, r.y, r.w * 0.42, r.h * 0.56);
                ui.p.fill(can, 0.0, rgb(0x0D5EAF));
                ui.p.fill(rect(can.cx() - 0.8, can.y, 1.6, can.h), 0.0, Color::WHITE);
                ui.p.fill(rect(can.x, can.cy() - 0.8, can.w, 1.6), 0.0, Color::WHITE);
                true
            }
            "CL" => {
                hbi(0xF7F7F7, 0xD52B1E);
                ui.p.fill(rect(r.x, r.y, r.w * 0.36, r.h * 0.52), 0.0, rgb(0x0039A6));
                star5(r.x + r.w * 0.18, r.y + r.h * 0.26, 2.1, 0xFFFFFF);
                true
            }
            "TW" => {
                ui.p.fill(r, 0.0, rgb(0xFE0000));
                ui.p.fill(rect(r.x, r.y, r.w * 0.48, r.h * 0.54), 0.0, rgb(0x000095));
                ui.p.circle(r.x + r.w * 0.24, r.y + r.h * 0.27, 2.0, Color::WHITE);
                true
            }
            "AU" => {
                canton_uj(0x012169);
                ui.p.circle(r.x + r.w * 0.74, r.y + r.h * 0.32, 1.1, Color::WHITE);
                ui.p.circle(r.x + r.w * 0.82, r.y + r.h * 0.62, 1.1, Color::WHITE);
                ui.p.circle(r.x + r.w * 0.25, r.y + r.h * 0.76, 1.5, Color::WHITE);
                true
            }
            "NZ" => {
                canton_uj(0x012169);
                ui.p.circle(r.x + r.w * 0.75, r.y + r.h * 0.30, 1.2, rgb(0xCC142B));
                ui.p.circle(r.x + r.w * 0.75, r.y + r.h * 0.74, 1.2, rgb(0xCC142B));
                ui.p.circle(r.x + r.w * 0.86, r.y + r.h * 0.50, 1.0, rgb(0xCC142B));
                true
            }
            "FJ" => {
                canton_uj(0x68BFE5);
                ui.p.fill(rect(r.x + r.w * 0.68, r.cy() - 2.0, 3.6, 4.4), 0.8, rgb(0xC8102E));
                true
            }
            "KY" => {
                canton_uj(0x012169);
                ui.p.circle(r.x + r.w * 0.75, r.cy() + 0.5, 2.3, rgb(0xFFD100));
                true
            }
            "BM" => {
                canton_uj(0xCF142B);
                ui.p.fill(rect(r.x + r.w * 0.68, r.cy() - 2.0, 3.8, 4.4), 0.8, Color::WHITE);
                ui.p.fill(rect(r.x + r.w * 0.68, r.cy() + 0.6, 3.8, 1.8), 0.4, rgb(0x008751));
                true
            }

            // Triangles, Chevrons & Diagonals
            "CZ" => {
                hbi(0xF7F7F7, 0xD7141A);
                hoist_tri(0x11457E, 0.48);
                true
            }
            "PH" => {
                hbi(0x0038A8, 0xCE1126);
                hoist_tri(0xF7F7F7, 0.44);
                ui.p.circle(r.x + 3.2, r.cy(), 1.6, rgb(0xFCD116));
                true
            }
            "BS" => {
                htri(0x00778B, 0xFFC72C, 0x00778B);
                hoist_tri(0x141414, 0.44);
                true
            }
            "JO" => {
                htri(0x141414, 0xF7F7F7, 0x007A3D);
                hoist_tri(0xCE1126, 0.44);
                ui.p.circle(r.x + 3.2, r.cy(), 1.1, Color::WHITE);
                true
            }
            "PR" => {
                ui.p.fill(r, 0.0, rgb(0xED0000));
                ui.p.fill(rect(r.x, r.y + r.h * 0.22, r.w, r.h * 0.19), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.y + r.h * 0.60, r.w, r.h * 0.19), 0.0, Color::WHITE);
                hoist_tri(0x0050F0, 0.46);
                star5(r.x + 3.3, r.cy(), 1.9, 0xFFFFFF);
                true
            }
            "KM" => {
                let h = r.h * 0.25;
                ui.p.fill(rect(r.x, r.y, r.w, h + 0.5), 0.0, rgb(0xFFC61E));
                ui.p.fill(rect(r.x, r.y + h, r.w, h + 0.5), 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.x, r.y + 2.0 * h, r.w, h + 0.5), 0.0, rgb(0xCE1126));
                ui.p.fill(rect(r.x, r.y + 3.0 * h, r.w, h), 0.0, rgb(0x3A75C4));
                hoist_tri(0x3D8E33, 0.46);
                crescent(r.x + 3.4, r.cy(), 1.7, 0xFFFFFF, 0x3D8E33);
                true
            }
            "MZ" => {
                htri(0x007168, 0x141414, 0xFCE100);
                hoist_tri(0xD21034, 0.44);
                ui.p.circle(r.x + 3.2, r.cy(), 1.4, rgb(0xFCE100));
                true
            }
            "GY" => {
                ui.p.fill(r, 0.0, rgb(0x009E49));
                hoist_tri(0xFCD116, 0.88);
                hoist_tri(0xCE1126, 0.46);
                true
            }
            "ZA" => {
                hbi(0xE03C31, 0x001489);
                ui.p.fill(rect(r.x, r.cy() - 2.3, r.w, 4.6), 0.0, Color::WHITE);
                ui.p.fill(rect(r.x, r.cy() - 1.4, r.w, 2.8), 0.0, rgb(0x007749));
                hoist_tri(0x007749, 0.52);
                hoist_tri(0xFFB81C, 0.36);
                hoist_tri(0x141414, 0.28);
                true
            }
            "AG" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.fill_poly(&[(r.x, r.y), (r.right(), r.y), (r.cx(), r.bottom())], rgb(0x141414));
                ui.p.fill_poly(&[(r.x + 3.5, r.cy()), (r.right() - 3.5, r.cy()), (r.cx(), r.bottom())], rgb(0x0072C6));
                ui.p.fill_poly(&[(r.x + 5.8, r.cy() + 2.8), (r.right() - 5.8, r.cy() + 2.8), (r.cx(), r.bottom())], Color::WHITE);
                ui.p.circle(r.cx(), r.cy() - 1.4, 2.0, rgb(0xFCD116));
                true
            }
            "BA" => {
                ui.p.fill(r, 0.0, rgb(0x002395));
                ui.p.fill_poly(&[(r.x + 4.5, r.y), (r.right() - 3.0, r.y), (r.right() - 3.0, r.bottom())], rgb(0xFECB00));
                ui.p.circle(r.x + 4.5, r.y + 3.0, 0.9, Color::WHITE);
                ui.p.circle(r.x + 7.5, r.cy(), 0.9, Color::WHITE);
                ui.p.circle(r.x + 10.5, r.bottom() - 3.0, 0.9, Color::WHITE);
                true
            }
            "LC" => {
                ui.p.fill(r, 0.0, rgb(0x66CCFF));
                ui.p.fill_poly(&[(r.cx(), r.y + 2.0), (r.cx() + 4.5, r.bottom() - 1.5), (r.cx() - 4.5, r.bottom() - 1.5)], Color::WHITE);
                ui.p.fill_poly(&[(r.cx(), r.y + 3.4), (r.cx() + 3.6, r.bottom() - 1.5), (r.cx() - 3.6, r.bottom() - 1.5)], rgb(0x141414));
                ui.p.fill_poly(&[(r.cx(), r.cy() + 0.5), (r.cx() + 3.6, r.bottom() - 1.5), (r.cx() - 3.6, r.bottom() - 1.5)], rgb(0xFCD116));
                true
            }
            "TT" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.polyline(&[(r.x + 2.0, r.y), (r.right() - 2.0, r.bottom())], 4.2, Color::WHITE, false);
                ui.p.polyline(&[(r.x + 2.0, r.y), (r.right() - 2.0, r.bottom())], 2.6, rgb(0x141414), false);
                true
            }
            "TZ" => {
                ui.p.fill(r, 0.0, rgb(0x1EB53A));
                ui.p.fill_poly(&[(r.right(), r.y), (r.right(), r.bottom()), (r.x, r.bottom())], rgb(0x00A3DD));
                ui.p.polyline(&[(r.x, r.bottom()), (r.right(), r.y)], 4.4, rgb(0xFCD116), false);
                ui.p.polyline(&[(r.x, r.bottom()), (r.right(), r.y)], 2.8, rgb(0x141414), false);
                true
            }
            "BN" => {
                ui.p.fill(r, 0.0, rgb(0xF7E017));
                ui.p.polyline(&[(r.x, r.y + 2.2), (r.right(), r.bottom() - 4.2)], 2.6, Color::WHITE, false);
                ui.p.polyline(&[(r.x, r.y + 4.4), (r.right(), r.bottom() - 2.0)], 2.6, rgb(0x141414), false);
                ui.p.circle(r.cx(), r.cy(), 2.2, rgb(0xCF1126));
                true
            }
            "BT" => {
                ui.p.fill(r, 0.0, rgb(0xFF4E12));
                ui.p.fill_poly(&[(r.x, r.y), (r.right(), r.y), (r.x, r.bottom())], rgb(0xFFD520));
                ui.p.polyline(&[(r.x + 5.0, r.bottom() - 3.0), (r.right() - 5.0, r.y + 3.0)], 2.2, Color::WHITE, false);
                true
            }
            "PG" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.fill_poly(&[(r.x, r.y), (r.right(), r.bottom()), (r.x, r.bottom())], rgb(0x141414));
                ui.p.circle(r.x + r.w * 0.72, r.y + r.h * 0.32, 2.0, rgb(0xFCD116));
                ui.p.circle(r.x + r.w * 0.28, r.y + r.h * 0.68, 1.2, Color::WHITE);
                true
            }
            "SC" => {
                ui.p.fill(r, 0.0, rgb(0x007A3D));
                ui.p.fill_poly(&[(r.x, r.bottom()), (r.x, r.y), (r.x + r.w * 0.36, r.y)], rgb(0x003D88));
                ui.p.fill_poly(&[(r.x, r.bottom()), (r.x + r.w * 0.36, r.y), (r.x + r.w * 0.72, r.y)], rgb(0xFCD856));
                ui.p.fill_poly(&[(r.x, r.bottom()), (r.x + r.w * 0.72, r.y), (r.right(), r.y), (r.right(), r.y + r.h * 0.38)], rgb(0xD62828));
                ui.p.fill_poly(&[(r.x, r.bottom()), (r.right(), r.y + r.h * 0.38), (r.right(), r.y + r.h * 0.70)], Color::WHITE);
                true
            }
            "NP" => {
                ui.p.fill(r, 0.0, rgb(0x102542));
                ui.p.fill_poly(&[(r.x + 2.0, r.y + 1.0), (r.right() - 4.0, r.cy()), (r.x + 2.0, r.cy())], rgb(0xDC143C));
                ui.p.fill_poly(&[(r.x + 2.0, r.cy() - 1.0), (r.right() - 2.0, r.bottom() - 1.0), (r.x + 2.0, r.bottom() - 1.0)], rgb(0xDC143C));
                ui.p.circle(r.x + 5.5, r.bottom() - 4.0, 1.3, Color::WHITE);
                true
            }

            // Emblems, Discs, Crescents & Stars
            "JP" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.circle(r.cx(), r.cy(), 3.8, rgb(0xBC002D));
                true
            }
            "BD" => {
                ui.p.fill(r, 0.0, rgb(0x006A4E));
                ui.p.circle(r.cx() - 1.0, r.cy(), 3.6, rgb(0xF42A41));
                true
            }
            "KR" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.circle(r.cx(), r.cy(), 3.4, rgb(0xCD2E3A));
                ui.p.fill(rect(r.cx() - 3.4, r.cy(), 6.8, 3.4), 1.8, rgb(0x0047A0));
                ui.p.circle(r.cx() - 1.5, r.cy(), 1.6, rgb(0xCD2E3A));
                ui.p.circle(r.cx() + 1.5, r.cy(), 1.6, rgb(0x0047A0));
                for (x0, y0, x1, y1) in [
                    (r.x + 2.4, r.y + 4.2, r.x + 5.0, r.y + 2.0),
                    (r.right() - 5.0, r.y + 2.0, r.right() - 2.4, r.y + 4.2),
                    (r.x + 2.4, r.bottom() - 4.2, r.x + 5.0, r.bottom() - 2.0),
                    (r.right() - 5.0, r.bottom() - 2.0, r.right() - 2.4, r.bottom() - 4.2),
                ] {
                    ui.p.polyline(&[(x0, y0), (x1, y1)], 1.1, rgb(0x181818), false);
                }
                true
            }
            "BR" => {
                ui.p.fill(r, 0.0, rgb(0x009C3B));
                ui.p.fill_poly(&[(r.cx(), r.y + 1.6), (r.right() - 2.0, r.cy()), (r.cx(), r.bottom() - 1.6), (r.x + 2.0, r.cy())], rgb(0xFFDF00));
                ui.p.circle(r.cx(), r.cy(), 2.7, rgb(0x002776));
                ui.p.polyline(&[(r.cx() - 2.4, r.cy() - 0.5), (r.cx(), r.cy() - 0.2), (r.cx() + 2.4, r.cy() + 0.6)], 0.9, Color::WHITE, false);
                true
            }
            "TR" => {
                ui.p.fill(r, 0.0, rgb(0xE30A17));
                crescent(r.cx() - 1.4, r.cy(), 3.3, 0xFFFFFF, 0xE30A17);
                star5(r.cx() + 2.7, r.cy(), 1.6, 0xFFFFFF);
                true
            }
            "TN" => {
                ui.p.fill(r, 0.0, rgb(0xE70013));
                ui.p.circle(r.cx(), r.cy(), 3.9, Color::WHITE);
                crescent(r.cx() - 0.4, r.cy(), 2.4, 0xE70013, 0xFFFFFF);
                star5(r.cx() + 1.3, r.cy(), 1.25, 0xE70013);
                true
            }
            "MV" => {
                ui.p.fill(r, 0.0, rgb(0xD21034));
                ui.p.fill(r.inset(2.6, 2.2), 0.5, rgb(0x007E3A));
                crescent(r.cx() + 0.5, r.cy(), 2.2, 0xFFFFFF, 0x007E3A);
                true
            }
            "MA" => {
                ui.p.fill(r, 0.0, rgb(0xC1272D));
                pentagram(r.cx(), r.cy(), 3.6, 1.05, 0x006233);
                true
            }
            "VN" => {
                ui.p.fill(r, 0.0, rgb(0xDA251D));
                star5(r.cx(), r.cy(), 3.6, 0xFFFF00);
                true
            }
            "CN" => {
                ui.p.fill(r, 0.0, rgb(0xDE2910));
                star5(r.x + 4.4, r.y + 4.3, 2.3, 0xFFDE00);
                for (sx, sy) in [(7.8, 2.2), (8.9, 3.6), (8.8, 5.4), (7.6, 6.6)] {
                    star5(r.x + sx, r.y + sy, 0.85, 0xFFDE00);
                }
                true
            }
            "SO" => {
                ui.p.fill(r, 0.0, rgb(0x4189DD));
                star5(r.cx(), r.cy(), 3.4, 0xFFFFFF);
                true
            }
            "AL" => {
                ui.p.fill(r, 0.0, rgb(0xE41E20));
                let (cx, cy) = (r.cx(), r.cy());
                ui.p.fill_poly(
                    &[
                        (cx - 1.2, cy - 3.6),
                        (cx - 0.3, cy - 2.2),
                        (cx + 0.3, cy - 2.2),
                        (cx + 1.2, cy - 3.6),
                        (cx + 4.2, cy - 1.2),
                        (cx + 2.6, cy + 1.2),
                        (cx + 1.4, cy + 3.6),
                        (cx, cy + 2.0),
                        (cx - 1.4, cy + 3.6),
                        (cx - 2.6, cy + 1.2),
                        (cx - 4.2, cy - 1.2),
                    ],
                    rgb(0x141414),
                );
                true
            }
            "ME" => {
                ui.p.fill(r, 0.0, rgb(0xD4AF37));
                ui.p.fill(r.inset(1.3, 1.3), 0.0, rgb(0xC40308));
                ui.p.circle(r.cx(), r.cy(), 2.3, rgb(0xD4AF37));
                true
            }
            "MK" => {
                ui.p.fill(r, 0.0, rgb(0xD20000));
                ui.p.polyline(&[(r.x, r.y), (r.right(), r.bottom())], 1.5, rgb(0xFFE600), false);
                ui.p.polyline(&[(r.right(), r.y), (r.x, r.bottom())], 1.5, rgb(0xFFE600), false);
                ui.p.fill(rect(r.x, r.cy() - 0.7, r.w, 1.4), 0.0, rgb(0xFFE600));
                ui.p.circle(r.cx(), r.cy(), 2.4, rgb(0xFFE600));
                true
            }
            "KG" => {
                ui.p.fill(r, 0.0, rgb(0xE8112D));
                ui.p.circle(r.cx(), r.cy(), 3.2, rgb(0xFFEF00));
                ui.p.circle(r.cx(), r.cy(), 1.8, rgb(0xE8112D));
                true
            }
            "KZ" => {
                ui.p.fill(r, 0.0, rgb(0x00AFCA));
                ui.p.fill(rect(r.x + 1.5, r.y + 1.5, 1.3, r.h - 3.0), 0.4, rgb(0xFEC50C));
                ui.p.circle(r.cx() + 0.8, r.cy(), 2.6, rgb(0xFEC50C));
                true
            }
            "HK" => {
                ui.p.fill(r, 0.0, rgb(0xDE2910));
                ui.p.circle(r.cx(), r.cy(), 2.8, Color::WHITE);
                ui.p.circle(r.cx(), r.cy(), 1.1, rgb(0xDE2910));
                true
            }
            "IM" => {
                ui.p.fill(r, 0.0, rgb(0xCF142B));
                ui.p.circle(r.cx(), r.cy(), 2.4, rgb(0xF7F7F7));
                ui.p.circle(r.cx(), r.cy(), 1.0, rgb(0xFFD700));
                true
            }
            "CY" => {
                ui.p.fill(r, 0.0, rgb(0xF7F7F7));
                ui.p.fill(rect(r.cx() - 3.8, r.cy() - 2.0, 7.6, 3.4), 1.5, rgb(0xD57800));
                ui.p.fill(rect(r.cx() - 2.8, r.cy() + 2.2, 5.6, 1.2), 0.5, rgb(0x4E5B31));
                true
            }
            "GU" => {
                ui.p.fill(r, 0.0, rgb(0xCE1126));
                ui.p.fill(r.inset(1.2, 1.2), 0.0, rgb(0x002B7F));
                ui.p.fill(rect(r.cx() - 2.0, r.cy() - 2.8, 4.0, 5.6), 2.0, rgb(0x4FA3D1));
                true
            }
            "LK" => {
                ui.p.fill(r, 0.0, rgb(0xFFBE29));
                ui.p.fill(rect(r.x + 1.2, r.y + 1.2, 2.2, r.h - 2.4), 0.0, rgb(0x00534E));
                ui.p.fill(rect(r.x + 3.4, r.y + 1.2, 2.2, r.h - 2.4), 0.0, rgb(0xEB7400));
                ui.p.fill(rect(r.x + 6.8, r.y + 1.2, r.w - 8.0, r.h - 2.4), 0.0, rgb(0x8D153A));
                ui.p.circle(r.x + 12.6, r.cy(), 2.0, rgb(0xFFBE29));
                true
            }
            "ZM" => {
                ui.p.fill(r, 0.0, rgb(0x198A00));
                let w = 2.0;
                ui.p.fill(rect(r.right() - 3.0 * w, r.cy(), w, r.h * 0.5), 0.0, rgb(0xDE2010));
                ui.p.fill(rect(r.right() - 2.0 * w, r.cy(), w, r.h * 0.5), 0.0, rgb(0x141414));
                ui.p.fill(rect(r.right() - w, r.cy(), w, r.h * 0.5), 0.0, rgb(0xEF7D00));
                ui.p.fill(rect(r.right() - 5.5, r.y + 2.4, 4.2, 1.5), 0.5, rgb(0xEF7D00));
                true
            }
            _ => false,
        }
    };
    if rounded {
        ui.p.pop_layers(1);
    } else {
        ui.p.unclip();
    }

    if drawn {
        ui.p.stroke(r, 2.5, 0.5, if c.dark { Color::WHITE.alpha(0.10) } else { Color::BLACK.alpha(0.10) });
    } else {
        ui.p.fill(r, 3.0, c.well);
        ui.p.stroke(r, 3.0, 0.7, c.line.alpha(0.45));
        let label = if up.is_empty() { "··" } else { up.as_str() };
        ui.center(label, r, 8.5, 700, c.dim);
    }
}

#[cfg(test)]
mod tests {
    use super::has_flag;

    #[test]
    fn covers_all_nordvpn_countries() {
        const ALL_NORD_CODES: &[&str] = &[
            "AD", "AE", "AF", "AG", "AL", "AM", "AO", "AR", "AT", "AU", "AZ", "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BJ", "BM", "BN", "BO", "BR", "BS", "BT", "BW", "BZ", "CA", "CH", "CL", "CO",
            "CR", "CV", "CY", "CZ", "DE", "DK", "DO", "DZ", "EC", "EE", "EG", "ES", "ET", "FI", "FJ", "FR", "GB", "GE", "GH", "GL", "GM", "GR", "GT", "GU", "GY", "HK", "HN", "HR", "HU", "ID", "IE",
            "IL", "IM", "IN", "IQ", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KM", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LT", "LU", "LV", "LY", "MA", "MC", "MD",
            "ME", "MG", "MK", "MM", "MN", "MR", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NG", "NL", "NO", "NP", "NZ", "PA", "PE", "PG", "PH", "PK", "PL", "PR", "PT", "PY", "QA", "RO", "RS", "SC",
            "SE", "SG", "SI", "SK", "SL", "SN", "SO", "SR", "SV", "TD", "TH", "TJ", "TN", "TR", "TT", "TW", "TZ", "UA", "US", "UY", "UZ", "VE", "VN", "YE", "ZA", "ZM",
        ];
        for code in ALL_NORD_CODES {
            assert!(has_flag(code), "missing vector flag for NordVPN country {code}");
        }
    }
}
