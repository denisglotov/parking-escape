use super::festive_fx::render_fairy_lights_line;
use super::{TextureStore, UiMetrics, THEME};
use crate::game::i18n::LocaleStrings;
use crate::game::level::LevelData;
use macroquad::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudAction {
    None,
    BackToMenu,
    Undo,
    Reset,
    ToggleSound,
}

#[allow(clippy::too_many_arguments)]
pub fn render_hud(
    level: &LevelData,
    moves: u32,
    can_undo: bool,
    sound_enabled: bool,
    locales: &LocaleStrings,
    textures: &TextureStore,
    screen_w: f32,
    screen_h: f32,
) -> HudAction {
    let mut action = HudAction::None;
    let metrics = UiMetrics::new(screen_w, screen_h);
    let hud_h = metrics.hud_height;

    // Background bar
    draw_rectangle(0.0, 0.0, screen_w, hud_h, THEME.surface);
    let border_thick = (1.5 * metrics.scale).max(1.0);
    draw_line(
        0.0,
        hud_h,
        screen_w,
        hud_h,
        border_thick,
        Color::new(
            THEME.accent_gold.r,
            THEME.accent_gold.g,
            THEME.accent_gold.b,
            0.45,
        ),
    );
    let bulb_count = ((screen_w / metrics.s(54.0)).round() as usize).clamp(6, 22);
    render_fairy_lights_line(
        metrics.s(12.0),
        hud_h,
        screen_w - metrics.s(12.0),
        hud_h,
        bulb_count,
        metrics.s(2.4).max(1.8),
        get_time() as f32,
        1.2,
    );

    let mouse_pos = mouse_position();
    let is_mouse_down = is_mouse_button_pressed(MouseButton::Left);

    let btn_size = metrics.s(52.0);
    let btn_pad_x = metrics.s(14.0);
    let btn_y = (hud_h - btn_size) / 2.0;

    // Left Button: Back to Menu
    if textures.draw_icon_button(
        "icon_back",
        Rect::new(btn_pad_x, btn_y, btn_size, btn_size),
        true,
        is_mouse_down,
        mouse_pos,
    ) {
        action = HudAction::BackToMenu;
    }

    // Right Buttons: Sound, Reset, Undo
    let btn_spacing = metrics.s(8.0);
    let sound_x = screen_w - btn_pad_x - btn_size;
    let reset_x = sound_x - btn_size - btn_spacing;
    let undo_x = reset_x - btn_size - btn_spacing;

    // Sound Toggle Button
    let sound_tex = if sound_enabled {
        "icon_sound_on"
    } else {
        "icon_sound_off"
    };
    if textures.draw_icon_button(
        sound_tex,
        Rect::new(sound_x, btn_y, btn_size, btn_size),
        true,
        is_mouse_down,
        mouse_pos,
    ) {
        action = HudAction::ToggleSound;
    }

    // Reset Button
    if textures.draw_icon_button(
        "icon_reset",
        Rect::new(reset_x, btn_y, btn_size, btn_size),
        true,
        is_mouse_down,
        mouse_pos,
    ) {
        action = HudAction::Reset;
    }

    // Undo Button
    if textures.draw_icon_button(
        "icon_undo",
        Rect::new(undo_x, btn_y, btn_size, btn_size),
        can_undo,
        is_mouse_down,
        mouse_pos,
    ) {
        action = HudAction::Undo;
    }

    // Center title & stats constrained to the safe horizontal band between left/right buttons
    let text_pad = metrics.s(10.0);
    let text_bounds = (btn_pad_x + btn_size + text_pad, undo_x - text_pad);

    let title_text = locales.hud.format_level(level.id);
    let title_font_size = metrics.s(30.0);
    let title_y = btn_y + metrics.s(20.0);
    textures.draw_text_in_band(
        &title_text,
        screen_w / 2.0,
        title_y,
        text_bounds,
        title_font_size,
        THEME.text_primary,
    );

    let stats_str = locales.hud.format_stats(moves, level.par_moves);
    let stats_font_size = metrics.s(19.0);
    let stats_y = btn_y + metrics.s(44.0);
    textures.draw_text_in_band(
        &stats_str,
        screen_w / 2.0,
        stats_y,
        text_bounds,
        stats_font_size,
        THEME.text_secondary,
    );

    action
}
