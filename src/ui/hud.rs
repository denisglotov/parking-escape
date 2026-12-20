use super::festive_fx::render_fairy_lights_line;
use super::nav::{HudButton, SafeArea};
use super::{ButtonInteraction, TextureStore, UiMetrics, THEME};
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

pub struct HudParams<'a> {
    pub level: &'a LevelData,
    pub moves: u32,
    pub can_undo: bool,
    pub sound_enabled: bool,
    pub locales: &'a LocaleStrings,
    pub textures: &'a TextureStore,
    pub safe: SafeArea,
    pub focused_button: Option<HudButton>,
    pub pointer_hover: bool,
}

pub fn render_hud(params: &HudParams, screen_w: f32) -> HudAction {
    let mut action = HudAction::None;
    let safe = params.safe;
    let metrics = UiMetrics::new(safe.w, safe.h);
    let hud_h = metrics.hud_height;
    let hud_bottom = safe.y + hud_h;

    // Background bar bleeds full-width and to the top edge (safe overscan chrome)
    draw_rectangle(0.0, 0.0, screen_w, hud_bottom, THEME.surface);
    let border_thick = (1.5 * metrics.scale).max(1.0);
    draw_line(
        0.0,
        hud_bottom,
        screen_w,
        hud_bottom,
        border_thick,
        Color::new(
            THEME.accent_gold.r,
            THEME.accent_gold.g,
            THEME.accent_gold.b,
            0.45,
        ),
    );
    let bulb_count = ((safe.w / metrics.s(54.0)).round() as usize).clamp(6, 22);
    render_fairy_lights_line(
        safe.x + metrics.s(12.0),
        hud_bottom,
        safe.right() - metrics.s(12.0),
        hud_bottom,
        bulb_count,
        metrics.s(2.4).max(1.8),
        get_time() as f32,
        1.2,
    );

    let mouse_pos = mouse_position();
    let is_mouse_down = is_mouse_button_pressed(MouseButton::Left);

    let btn_size = metrics.s(52.0);
    let btn_pad_x = metrics.s(14.0);
    let btn_y = safe.y + (hud_h - btn_size) / 2.0;

    let interaction_for = |btn: HudButton| ButtonInteraction {
        mouse_pos,
        is_clicked: is_mouse_down,
        pointer_hover: params.pointer_hover,
        focused: params.focused_button == Some(btn),
    };

    // Left Button: Back to Menu
    let back_x = safe.x + btn_pad_x;
    if params.textures.draw_icon_button(
        "icon_back",
        Rect::new(back_x, btn_y, btn_size, btn_size),
        true,
        interaction_for(HudButton::Back),
    ) {
        action = HudAction::BackToMenu;
    }

    // Right Buttons: Sound, Reset, Undo
    let btn_spacing = metrics.s(8.0);
    let sound_x = safe.right() - btn_pad_x - btn_size;
    let reset_x = sound_x - btn_size - btn_spacing;
    let undo_x = reset_x - btn_size - btn_spacing;

    // Sound Toggle Button
    let sound_tex = if params.sound_enabled {
        "icon_sound_on"
    } else {
        "icon_sound_off"
    };
    if params.textures.draw_icon_button(
        sound_tex,
        Rect::new(sound_x, btn_y, btn_size, btn_size),
        true,
        interaction_for(HudButton::Sound),
    ) {
        action = HudAction::ToggleSound;
    }

    // Reset Button
    if params.textures.draw_icon_button(
        "icon_reset",
        Rect::new(reset_x, btn_y, btn_size, btn_size),
        true,
        interaction_for(HudButton::Reset),
    ) {
        action = HudAction::Reset;
    }

    // Undo Button
    if params.textures.draw_icon_button(
        "icon_undo",
        Rect::new(undo_x, btn_y, btn_size, btn_size),
        params.can_undo,
        interaction_for(HudButton::Undo),
    ) {
        action = HudAction::Undo;
    }

    // Center title & stats constrained to the safe horizontal band between left/right buttons
    let text_pad = metrics.s(10.0);
    let text_bounds = (back_x + btn_size + text_pad, undo_x - text_pad);

    let title_text = params.locales.hud.format_level(params.level.id);
    let title_font_size = metrics.s(30.0);
    let title_y = btn_y + metrics.s(20.0);
    params.textures.draw_text_in_band(
        &title_text,
        safe.center_x(),
        title_y,
        text_bounds,
        title_font_size,
        THEME.text_primary,
    );

    let stats_str = params
        .locales
        .hud
        .format_stats(params.moves, params.level.par_moves);
    let stats_font_size = metrics.s(19.0);
    let stats_y = btn_y + metrics.s(44.0);
    params.textures.draw_text_in_band(
        &stats_str,
        safe.center_x(),
        stats_y,
        text_bounds,
        stats_font_size,
        THEME.text_secondary,
    );

    action
}
