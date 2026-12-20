use macroquad::prelude::*;

/// Palette of warm New Year fairy-light bulb colors.
const BULB_PALETTE: [Color; 5] = [
    Color::new(1.00, 0.84, 0.30, 1.0), // Champagne gold
    Color::new(1.00, 0.96, 0.84, 1.0), // Warm starlight white
    Color::new(0.95, 0.28, 0.34, 1.0), // Festive ruby red
    Color::new(0.24, 0.86, 0.56, 1.0), // Pine emerald
    Color::new(0.45, 0.82, 1.00, 1.0), // Frosty ice blue
];

/// Deterministic pseudo-random value in `[0.0, 1.0)` from an integer seed.
pub fn hash01(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// Computes the `(x, y, radius, alpha)` for a single deterministic snowflake at `time`.
pub fn compute_snowflake(
    index: u32,
    bounds: Rect,
    time: f32,
    alpha_scale: f32,
) -> (f32, f32, f32, f32) {
    let base_x = hash01(index * 7 + 1);
    let base_y = hash01(index * 7 + 2);
    let depth = hash01(index * 7 + 3); // 0.0 (far/small) .. 1.0 (near/larger)
    let sway_phase = hash01(index * 7 + 4) * std::f32::consts::TAU;
    let sway_speed = 0.65 + hash01(index * 7 + 5) * 0.95;

    let fall_speed = 0.025 + depth * 0.055; // screen heights per second
    let y_norm = (base_y + time * fall_speed).rem_euclid(1.0);

    let sway_px = (6.0 + depth * 14.0) * (time * sway_speed + sway_phase).sin();
    let x = bounds.x + (base_x * bounds.w + sway_px).rem_euclid(bounds.w.max(1.0));
    let y = bounds.y + y_norm * bounds.h;

    let radius = 1.2 + depth * 2.4;
    let alpha = (0.28 + depth * 0.52) * alpha_scale;
    (x, y, radius, alpha)
}

/// Renders soft, gently drifting winter snowfall inside `bounds`.
pub fn render_snowfall(bounds: Rect, time: f32, count: usize, alpha_scale: f32) {
    if bounds.w <= 1.0 || bounds.h <= 1.0 || count == 0 || alpha_scale <= 0.0 {
        return;
    }

    for i in 0..count as u32 {
        let (x, y, r, alpha) = compute_snowflake(i, bounds, time, alpha_scale);
        let halo = Color::new(0.84, 0.93, 1.0, alpha * 0.30);
        let core = Color::new(0.96, 0.99, 1.0, alpha);
        draw_circle(x, y, r * 1.9, halo);
        draw_circle(x, y, r, core);

        // Subtle crystalline cross glint on larger foreground flakes
        if r > 2.8 {
            let arm = r * 1.65;
            let glint = Color::new(1.0, 1.0, 1.0, alpha * 0.45);
            draw_line(x - arm, y, x + arm, y, 1.0, glint);
            draw_line(x, y - arm, x, y + arm, 1.0, glint);
        }
    }
}

/// Renders a festive line of twinkling New Year fairy lights between `(x1, y1)` and `(x2, y2)`.
#[allow(clippy::too_many_arguments)]
pub fn render_fairy_lights_line(
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    count: usize,
    bulb_radius: f32,
    time: f32,
    phase_offset: f32,
) {
    if count == 0 {
        return;
    }

    // Subtle dark evergreen cord behind bulbs
    draw_line(x1, y1, x2, y2, 1.2, Color::new(0.10, 0.24, 0.20, 0.55));

    let denom = count as f32;
    for i in 0..count {
        let t = (i as f32 + 0.5) / denom;
        let bx = x1 + (x2 - x1) * t;
        let by = y1 + (y2 - y1) * t;

        let base = BULB_PALETTE[i % BULB_PALETTE.len()];
        let twinkle = 0.62 + 0.38 * (time * 2.6 + i as f32 * 1.37 + phase_offset).sin();

        let halo = Color::new(base.r, base.g, base.b, 0.28 * twinkle);
        let core = Color::new(base.r, base.g, base.b, 0.92 * twinkle);
        let spec = Color::new(1.0, 0.99, 0.95, 0.85 * twinkle);

        draw_circle(bx, by, bulb_radius * 2.4, halo);
        draw_circle(bx, by, bulb_radius, core);
        draw_circle(bx, by, bulb_radius * 0.42, spec);
    }
}

/// Renders a gentle New Year golden glow and twinkling star glints behind the main menu badge.
pub fn render_badge_starburst(cx: f32, cy: f32, radius: f32, time: f32) {
    let pulse = 0.85 + 0.15 * (time * 2.1).sin();

    // Layered warm midnight-gold radial aura
    draw_circle(
        cx,
        cy,
        radius * 1.15,
        Color::new(0.96, 0.78, 0.26, 0.06 * pulse),
    );
    draw_circle(
        cx,
        cy,
        radius * 0.82,
        Color::new(0.98, 0.84, 0.36, 0.11 * pulse),
    );

    // Delicate 4-point star sparkles orbiting the badge
    let star_count = 6;
    for i in 0..star_count {
        let angle = i as f32 * (std::f32::consts::TAU / star_count as f32) + time * 0.14;
        let dist = radius * (0.76 + 0.14 * (i as f32 * 1.9).sin());
        let sx = cx + angle.cos() * dist;
        let sy = cy + angle.sin() * dist;
        let twinkle = 0.35 + 0.65 * (time * 3.1 + i as f32 * 1.7).sin().abs();
        let arm = radius * 0.095 * twinkle;

        let col = if i % 2 == 0 {
            Color::new(1.0, 0.88, 0.42, 0.85 * twinkle)
        } else {
            Color::new(0.76, 0.92, 1.0, 0.75 * twinkle)
        };
        draw_line(sx - arm, sy, sx + arm, sy, 1.5, col);
        draw_line(sx, sy - arm, sx, sy + arm, 1.5, col);
        draw_circle(sx, sy, (arm * 0.26).max(1.2), WHITE);
    }
}

/// Renders celebratory New Year fireworks bursting around the screen edges on the win modal.
pub fn render_fireworks_overlay(screen_w: f32, screen_h: f32, time: f32) {
    const BURSTS: [(f32, f32, f32, f32, usize); 5] = [
        (0.16, 0.16, 2.4, 0.0, 0),
        (0.84, 0.18, 2.6, 0.7, 4),
        (0.14, 0.78, 2.8, 1.4, 2),
        (0.86, 0.76, 2.5, 1.9, 3),
        (0.50, 0.11, 2.7, 1.1, 1),
    ];

    let max_r = screen_w.min(screen_h) * 0.15;

    for &(fx, fy, cycle, offset, color_idx) in &BURSTS {
        let local = (time + offset).rem_euclid(cycle) / cycle;
        // Fade cleanly in & out over the burst lifecycle
        let progress = local.clamp(0.0, 1.0);
        let ease_out = 1.0 - (1.0 - progress).powi(3);
        let alpha = (1.0 - progress).powf(1.35) * 0.90;
        if alpha <= 0.02 {
            continue;
        }

        let cx = screen_w * fx;
        let cy = screen_h * fy;
        let base = BULB_PALETTE[color_idx % BULB_PALETTE.len()];

        // Central flash early in burst
        if progress < 0.25 {
            let flash_a = (1.0 - progress / 0.25) * 0.45;
            draw_circle(
                cx,
                cy,
                max_r * 0.35 * (progress / 0.25 + 0.2),
                Color::new(base.r, base.g, base.b, flash_a),
            );
        }

        let rays = 14;
        for r_idx in 0..rays {
            let angle =
                r_idx as f32 * (std::f32::consts::TAU / rays as f32) + (color_idx as f32 * 0.35);
            let ray_scale = 0.78 + 0.22 * hash01(color_idx as u32 * 31 + r_idx as u32);
            let dist = max_r * ease_out * ray_scale;
            let droop = progress * progress * max_r * 0.24;

            let sx = cx + angle.cos() * dist;
            let sy = cy + angle.sin() * dist + droop;
            let tail_dist = (dist - max_r * 0.18).max(0.0);
            let tx = cx + angle.cos() * tail_dist;
            let ty = cy + angle.sin() * tail_dist + droop * 0.65;

            let spark_col = Color::new(base.r, base.g, base.b, alpha);
            draw_line(
                tx,
                ty,
                sx,
                sy,
                2.0,
                Color::new(base.r, base.g, base.b, alpha * 0.55),
            );
            draw_circle(sx, sy, 2.4, spark_col);
            draw_circle(sx, sy, 1.1, Color::new(1.0, 1.0, 1.0, alpha * 0.9));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash01_bounds_and_determinism() {
        for seed in 0..100 {
            let v1 = hash01(seed);
            let v2 = hash01(seed);
            assert_eq!(v1, v2);
            assert!((0.0..1.0).contains(&v1));
        }
    }

    #[test]
    fn test_compute_snowflake_within_bounds() {
        let bounds = Rect::new(10.0, 20.0, 540.0, 800.0);
        for i in 0..40 {
            let (x, y, r, a) = compute_snowflake(i, bounds, 12.34, 0.8);
            assert!(x >= bounds.x && x <= bounds.x + bounds.w);
            assert!(y >= bounds.y && y <= bounds.y + bounds.h);
            assert!(r > 0.0);
            assert!(a > 0.0 && a <= 1.0);
        }
    }
}
