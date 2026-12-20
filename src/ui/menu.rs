use super::festive_fx::{render_badge_starburst, render_fairy_lights_line, render_snowfall};
use super::nav::{MenuFocus, NavInput, SafeArea};
use super::{
    draw_ui_button, ButtonInteraction, ButtonStyle, ShadowTextStyle, TextureStore, UiMetrics, THEME,
};
use crate::game::i18n::LocaleStrings;
use macroquad::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    None,
    Play,
    SelectLevels,
    ToggleSound,
}

pub struct MenuParams<'a> {
    pub sound_enabled: bool,
    pub locales: &'a LocaleStrings,
    pub textures: &'a TextureStore,
    pub safe: SafeArea,
    pub nav: NavInput,
    pub focus: &'a mut MenuFocus,
    pub show_focus: bool,
    pub pointer_hover: bool,
}

pub fn render_main_menu(params: &mut MenuParams, screen_w: f32, screen_h: f32) -> MenuAction {
    let mut action = MenuAction::None;
    let mouse_pos = mouse_position();
    let is_mouse_down = is_mouse_button_pressed(MouseButton::Left);
    let safe = params.safe;
    let metrics = UiMetrics::new(safe.w, safe.h);

    if params.nav.up {
        *params.focus = params.focus.move_vertical(-1);
    } else if params.nav.down {
        *params.focus = params.focus.move_vertical(1);
    }

    if params.nav.confirm {
        action = match *params.focus {
            MenuFocus::Play => MenuAction::Play,
            MenuFocus::LevelSelect => MenuAction::SelectLevels,
            MenuFocus::Sound => MenuAction::ToggleSound,
        };
    } else if params.nav.toggle_sound {
        action = MenuAction::ToggleSound;
    }

    draw_rectangle(0.0, 0.0, screen_w, screen_h, THEME.bg_dark);

    let time = get_time() as f32;
    // Ambient New Year snowfall across the full screen backdrop
    render_snowfall(Rect::new(0.0, 0.0, screen_w, screen_h), time, 46, 0.78);

    // Subtle festive fairy-light garland along the top safe edge
    let bulb_count = ((safe.w / metrics.s(42.0)).round() as usize).clamp(7, 24);
    let garland_y = safe.y + metrics.s(10.0);
    render_fairy_lights_line(
        safe.x + metrics.s(12.0),
        garland_y,
        safe.right() - metrics.s(12.0),
        garland_y,
        bulb_count,
        metrics.s(3.2).max(2.2),
        time,
        0.0,
    );

    let center_x = safe.center_x();

    // 1. Parking Badge Logo with festive golden starburst glow
    let badge_sz = metrics.s(104.0);
    let badge_y = (safe.y + safe.h * 0.12).max(safe.y + metrics.s(32.0));
    render_badge_starburst(center_x, badge_y + badge_sz / 2.0, badge_sz * 0.72, time);
    if let Some(badge_tex) = params.textures.get("badge_parking") {
        draw_texture_ex(
            &badge_tex,
            center_x - badge_sz / 2.0,
            badge_y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(badge_sz, badge_sz)),
                ..Default::default()
            },
        );
    }

    // 2. Title Typography (Large, Punchy with Shadow)
    let text_max_w = (safe.w - metrics.s(32.0)).max(1.0);
    let title = &params.locales.menu.title;
    let title_font_size = metrics.s(48.0);
    let title_y = badge_y + badge_sz + metrics.s(44.0);
    params.textures.draw_text_with_shadow_fitted(
        title,
        center_x,
        title_y,
        text_max_w,
        ShadowTextStyle::new(
            title_font_size,
            THEME.text_primary,
            Color::new(0.0, 0.0, 0.0, 0.6),
            metrics.s(3.0),
        ),
    );

    let subtitle = &params.locales.menu.subtitle;
    let sub_font_size = metrics.s(22.0);
    let sub_y = title_y + metrics.s(34.0);
    params.textures.draw_text_centered_fitted(
        subtitle,
        center_x,
        sub_y,
        text_max_w,
        sub_font_size,
        THEME.accent_gold,
    );

    // 3. Menu Buttons (Generous Touch & 10-Foot TV Focus Targets)
    let btn_w = (safe.w * 0.82).min(metrics.s(380.0));
    let btn_h = metrics.s(64.0);
    let btn_x = center_x - btn_w / 2.0;
    let btn_font_size = metrics.s(24.0);
    let btn_border = metrics.s(2.0).max(1.5);
    let spacing = metrics.s(18.0);
    let buttons_total_h = btn_h * 3.0 + spacing * 2.0;
    let max_btn_y =
        (safe.bottom() - buttons_total_h - metrics.s(20.0)).max(sub_y + metrics.s(20.0));
    let mut btn_y = (sub_y + metrics.s(64.0))
        .max(safe.y + safe.h * 0.48)
        .min(max_btn_y);

    let btn_style = |bg_color| ButtonStyle {
        bg_color,
        font_size: btn_font_size,
        border_width: btn_border,
        ..Default::default()
    };

    let current_focus = *params.focus;
    let interaction_for = |target: MenuFocus| ButtonInteraction {
        mouse_pos,
        is_clicked: is_mouse_down,
        pointer_hover: params.pointer_hover,
        focused: params.show_focus && current_focus == target,
    };

    if draw_ui_button(
        params.textures,
        Rect::new(btn_x, btn_y, btn_w, btn_h),
        &params.locales.menu.play_game,
        btn_style(THEME.accent_green),
        interaction_for(MenuFocus::Play),
    ) {
        *params.focus = MenuFocus::Play;
        action = MenuAction::Play;
    }
    btn_y += btn_h + spacing;

    if draw_ui_button(
        params.textures,
        Rect::new(btn_x, btn_y, btn_w, btn_h),
        &params.locales.menu.level_select,
        btn_style(THEME.card_bg),
        interaction_for(MenuFocus::LevelSelect),
    ) {
        *params.focus = MenuFocus::LevelSelect;
        action = MenuAction::SelectLevels;
    }
    btn_y += btn_h + spacing;

    let sound_label = if params.sound_enabled {
        &params.locales.menu.sound_on
    } else {
        &params.locales.menu.sound_off
    };
    if draw_ui_button(
        params.textures,
        Rect::new(btn_x, btn_y, btn_w, btn_h),
        sound_label,
        btn_style(THEME.surface),
        interaction_for(MenuFocus::Sound),
    ) {
        *params.focus = MenuFocus::Sound;
        action = MenuAction::ToggleSound;
    }

    // Sound Icon inside button
    let sound_tex_key = if params.sound_enabled {
        "icon_sound_on"
    } else {
        "icon_sound_off"
    };
    if let Some(snd_tex) = params.textures.get(sound_tex_key) {
        let icon_sz = metrics.s(32.0);
        draw_texture_ex(
            &snd_tex,
            btn_x + metrics.s(20.0),
            btn_y + (btn_h - icon_sz) / 2.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(icon_sz, icon_sz)),
                ..Default::default()
            },
        );
    }

    action
}
