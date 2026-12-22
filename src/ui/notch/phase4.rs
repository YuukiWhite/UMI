use crate::quota::{QuotaSnapshot, QuotaStatus};
use crate::ui::notch::renderer::RectF;
use gtk4::cairo::{self, Context, LinearGradient};
use std::f64::consts::PI;

pub struct Phase4Data<'a> {
    pub quotas: &'a [QuotaSnapshot],
}

pub struct AiLimitsHitZones {
    pub refresh_pill: RectF,
}

pub fn ai_limits_hit_zones(x: f64, top_y: f64, unit: f64) -> AiLimitsHitZones {
    AiLimitsHitZones {
        refresh_pill: RectF {
            x: x + 458.0 * unit,
            y: top_y + 10.0 * unit,
            w: 64.0 * unit,
            h: 18.0 * unit,
        },
    }
}

fn rrect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

/// State 17 · AI Limits — Subscription Quota — adaptive 1/2/3 card layout matching FigCraft Card 17.
pub fn draw_state_17_ai_limits(
    cr: &Context,
    x: f64,
    top_y: f64,
    unit: f64,
    p4: &Phase4Data<'_>,
    alpha: f64,
) {
    let count = p4.quotas.len().min(3);
    if count == 0 {
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(11.5 * unit);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.48 * alpha);
        let msg = "Enable providers in Settings → AI Limits & Shortcuts";
        if let Ok(ext) = cr.text_extents(msg) {
            cr.move_to(x + 273.0 * unit - ext.width() * 0.5, top_y + 100.0 * unit);
            let _ = cr.show_text(msg);
        }
        return;
    }

    let (xs, cw_raw): (&[f64], f64) = match count {
        1 => (&[123.0], 300.0),
        2 => (&[54.0, 280.0], 212.0),
        _ => (&[54.0, 204.0, 354.0], 140.0),
    };
    let max_plan_chars = match count {
        1 => 34,
        2 => 26,
        _ => 18,
    };
    let max_reset_chars = match count {
        1 => 34,
        2 => 26,
        _ => 20,
    };

    for (idx, cx_r) in xs.iter().enumerate() {
        let Some(snap) = p4.quotas.get(idx) else {
            continue;
        };
        let cx = x + cx_r * unit;
        let cy = top_y + 42.0 * unit;
        let cw = cw_raw * unit;
        let ch = 110.0 * unit;

        let is_low = matches!(snap.status, QuotaStatus::Low | QuotaStatus::Exhausted);
        let is_unavail = snap.status == QuotaStatus::Unavailable;
        let (c1, c2) = provider_gradient(&snap.provider_id, is_low);

        rrect(cr, cx, cy, cw, ch, 12.0 * unit);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.045 * alpha);
        let _ = cr.fill();
        rrect(cr, cx, cy, cw, ch, 12.0 * unit);
        cr.set_source_rgba(c1.0, c1.1, c1.2, (if is_low { 0.34 } else { 0.16 }) * alpha);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        // Status dot
        cr.new_sub_path();
        cr.arc(cx + 14.5 * unit, cy + 16.0 * unit, 3.5 * unit, 0.0, 2.0 * PI);
        cr.set_source_rgba(c1.0, c1.1, c1.2, (if is_unavail { 0.4 } else { 1.0 }) * alpha);
        let _ = cr.fill();

        // Provider Name
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(12.5 * unit);
        cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
        cr.move_to(cx + 23.0 * unit, cy + 20.0 * unit);
        let _ = cr.show_text(&trunc(&snap.display_name, if count == 3 { 13 } else { 20 }));

        // Plan label
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(9.5 * unit);
        cr.set_source_rgba(0.549, 0.580, 0.659, alpha);
        cr.move_to(cx + 11.0 * unit, cy + 35.0 * unit);
        let _ = cr.show_text(&trunc(&snap.plan_label, max_plan_chars));

        // Big percentage + suffix ("left" / "low" / "n/a")
        let pct_str = if is_unavail {
            "--".to_string()
        } else {
            format!("{}%", snap.remaining_pct)
        };
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(23.0 * unit);
        if is_low {
            cr.set_source_rgba(0.980, 0.745, 0.141, alpha); // #FABE24
        } else if is_unavail {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.35 * alpha);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
        }
        cr.move_to(cx + 11.0 * unit, cy + 63.0 * unit);
        let _ = cr.show_text(&pct_str);
        let pw = cr.text_extents(&pct_str).map(|e| e.x_advance()).unwrap_or(44.0 * unit);

        let suffix = if is_unavail {
            "n/a"
        } else if is_low {
            "low"
        } else {
            "left"
        };
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(10.5 * unit);
        cr.set_source_rgba(c1.0, c1.1, c1.2, (if is_unavail { 0.4 } else { 0.95 }) * alpha);
        cr.move_to(cx + 14.0 * unit + pw, cy + 63.0 * unit);
        let _ = cr.show_text(suffix);

        // Progress bar scaled to card width
        let bx = cx + 11.0 * unit;
        let by = cy + 74.0 * unit;
        let bw = (cw_raw - 24.0) * unit;
        rrect(cr, bx, by, bw, 5.0 * unit, 2.5 * unit);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.10 * alpha);
        let _ = cr.fill();
        if !is_unavail && snap.remaining_pct > 0 {
            let fw = (bw * (snap.remaining_pct as f64 / 100.0)).max(5.0 * unit);
            let bg = LinearGradient::new(bx, by, bx + fw, by);
            bg.add_color_stop_rgba(0.0, c1.0, c1.1, c1.2, alpha);
            bg.add_color_stop_rgba(1.0, c2.0, c2.1, c2.2, alpha);
            rrect(cr, bx, by, fw, 5.0 * unit, 2.5 * unit);
            let _ = cr.set_source(&bg);
            let _ = cr.fill();
        }

        // Reset countdown
        cr.set_font_size(9.5 * unit);
        if is_low {
            cr.set_source_rgba(0.980, 0.745, 0.141, 0.82 * alpha);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.45 * alpha);
        }
        cr.move_to(cx + 11.0 * unit, cy + 96.0 * unit);
        let _ = cr.show_text(&trunc(&snap.reset_label(), max_reset_chars));
    }
}

fn provider_gradient(id: &str, is_low: bool) -> ((f64, f64, f64), (f64, f64, f64)) {
    if is_low {
        return ((0.957, 0.620, 0.043), (0.933, 0.267, 0.267)); // #F49E0B -> #EE4444
    }
    if id.starts_with("antigravity") {
        ((0.216, 0.741, 0.969), (0.388, 0.400, 0.945)) // #37BDF7 -> #6366F1
    } else if id.starts_with("codex") {
        ((0.063, 0.725, 0.506), (0.176, 0.831, 0.745)) // #10B981 -> #2DD4BE
    } else if id.starts_with("claude") {
        ((0.957, 0.620, 0.043), (0.933, 0.267, 0.267))
    } else {
        ((0.659, 0.333, 0.965), (0.216, 0.741, 0.969))
    }
}

fn trunc(s: &str, max_chars: usize) -> String {
    let mut ch = s.chars();
    let head: String = ch.by_ref().take(max_chars).collect();
    if ch.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}
