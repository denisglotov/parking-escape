#[cfg(target_os = "android")]
mod android;
mod audio;
mod game;
mod ui;

use audio::{SoundManager, SoundTrigger};
use game::level::{
    load_records, save_records, DifficultyTier, FieldSize, LevelRecord, LevelRepository, PackKey,
};
use game::Board;
use macroquad::prelude::*;
use std::collections::HashMap;
use ui::hud::{render_hud, HudAction};
use ui::level_select::{
    render_level_select, LevelSelectAction, LevelSelectParams, LevelSelectState,
};
use ui::menu::{render_main_menu, MenuAction};
use ui::renderer::render_board;
use ui::win_modal::{render_win_modal, WinModalAction};
use ui::{BoardLayout, TextureStore, WaterRippleManager, THEME};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScene {
    MainMenu,
    LevelSelect,
    Playing,
    LevelComplete,
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Parking Escape".to_string(),
        window_width: 540,
        window_height: 800,
        high_dpi: true,
        sample_count: 0,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    // 1. Initialize Audio, Locales and Load Assets
    let mut sound = SoundManager::new().await;
    let detected_tag = game::i18n::detect_locale_tag();
    let locales = game::i18n::resolve_locale(&detected_tag);
    let textures = TextureStore::load_all().await;
    let repo = LevelRepository::load_embedded().expect("Failed to load embedded level packs");
    let mut water_ripples = WaterRippleManager::new();

    let mut records: HashMap<(PackKey, usize), LevelRecord> = load_records();
    let mut current_pack = PackKey::new(FieldSize::Small6x6, DifficultyTier::Relaxed);
    let mut browse_pack = current_pack;
    let mut current_level_idx = 0;
    let mut level_select_state = LevelSelectState::default();
    let mut current_board: Board = repo
        .get_level(current_pack, current_level_idx)
        .expect("Initial level missing")
        .to_board();

    let mut scene = AppScene::MainMenu;
    let mut win_recorded = false;

    loop {
        clear_background(THEME.bg_dark);
        let screen_w = screen_width();
        let screen_h = screen_height();
        let dt = get_frame_time();
        let back_pressed = is_key_pressed(KeyCode::Back) || is_key_pressed(KeyCode::Escape);

        match scene {
            AppScene::MainMenu => {
                match render_main_menu(sound.enabled, locales, &textures, screen_w, screen_h) {
                    MenuAction::Play => {
                        if let Some(level) = repo.get_level(current_pack, current_level_idx) {
                            sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                            current_board = level.to_board();
                            water_ripples.clear();
                            win_recorded = false;
                            scene = AppScene::Playing;
                        }
                    }
                    MenuAction::SelectLevels => {
                        sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                        browse_pack = current_pack;
                        level_select_state.reset();
                        scene = AppScene::LevelSelect;
                    }
                    MenuAction::ToggleSound => {
                        sound.toggle_sound();
                    }
                    MenuAction::None =>
                    {
                        #[cfg(target_os = "android")]
                        if back_pressed {
                            android::finish_activity();
                        }
                    }
                }
            }

            AppScene::LevelSelect => {
                let mut params = LevelSelectParams {
                    repo: &repo,
                    records: &records,
                    active_pack: &mut browse_pack,
                    state: &mut level_select_state,
                    locales,
                    textures: &textures,
                };
                match render_level_select(&mut params, screen_w, screen_h) {
                    LevelSelectAction::SelectLevel(pack, idx) => {
                        if let Some(level) = repo.get_level(pack, idx) {
                            sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                            current_pack = pack;
                            browse_pack = pack;
                            current_level_idx = idx;
                            current_board = level.to_board();
                            water_ripples.clear();
                            win_recorded = false;
                            scene = AppScene::Playing;
                        }
                    }
                    LevelSelectAction::BackToMenu => {
                        sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                        scene = AppScene::MainMenu;
                    }
                    LevelSelectAction::None => {
                        if back_pressed {
                            sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                            scene = AppScene::MainMenu;
                        }
                    }
                }
            }

            AppScene::Playing | AppScene::LevelComplete => {
                let current_level = repo
                    .get_level(current_pack, current_level_idx)
                    .expect("Active level not found");

                let layout = BoardLayout::calculate(
                    screen_w,
                    screen_h,
                    current_board.width,
                    current_board.height,
                );

                // Touch & Drag interaction
                let mouse_pos = mouse_position();
                let mouse_y_in_board = mouse_pos.1 > layout.hud_height;

                if scene == AppScene::Playing {
                    if is_mouse_button_pressed(MouseButton::Left) && mouse_y_in_board {
                        if current_board.theme == game::Theme::Marine {
                            water_ripples.spawn_touch_ripple(
                                mouse_pos.0,
                                mouse_pos.1,
                                layout.cell_size,
                            );
                        }
                        current_board.handle_touch_down(
                            mouse_pos.0,
                            mouse_pos.1,
                            layout.origin_x,
                            layout.origin_y,
                            layout.cell_size,
                        );
                    } else if is_mouse_button_down(MouseButton::Left) {
                        if let Some(trigger) = current_board.handle_touch_move(
                            mouse_pos.0,
                            mouse_pos.1,
                            layout.cell_size,
                        ) {
                            if current_board.theme == game::Theme::Marine {
                                water_ripples.spawn_impact_ripple(
                                    mouse_pos.0,
                                    mouse_pos.1,
                                    layout.cell_size,
                                    1.0,
                                );
                            }
                            sound.play_game_trigger(trigger, current_board.theme);
                        }
                    } else if is_mouse_button_released(MouseButton::Left) {
                        if let Some(trigger) = current_board.handle_touch_up() {
                            sound.play_game_trigger(trigger, current_board.theme);
                        }
                    }

                    // Update board physics, vehicle inertia coasting, and animations
                    if let Some(trigger) = current_board.update(dt) {
                        sound.play_game_trigger(trigger, current_board.theme);
                    }

                    // Update water ripples
                    water_ripples.update(dt);

                    // Persist completion immediately on win so leaving during the exit animation never loses progress
                    if current_board.is_won && !win_recorded {
                        records
                            .entry((current_pack, current_level_idx))
                            .or_default()
                            .record_win(
                                current_board.move_count,
                                current_level.calculate_stars(current_board.move_count),
                            );
                        save_records(&records);
                        win_recorded = true;
                    }

                    // Check win transition to victory modal
                    if current_board.is_won && current_board.exit_animation_progress >= 0.85 {
                        scene = AppScene::LevelComplete;
                    }
                }

                // Render Parking Lot and Vehicles
                render_board(&current_board, &layout, &textures, &water_ripples);

                // Render Top HUD
                let hud_action = render_hud(
                    current_level,
                    current_board.move_count,
                    !current_board.history.is_empty() && scene == AppScene::Playing,
                    sound.enabled,
                    locales,
                    &textures,
                    screen_w,
                    screen_h,
                );

                if scene == AppScene::Playing {
                    match hud_action {
                        HudAction::BackToMenu => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            browse_pack = current_pack;
                            level_select_state.reset();
                            scene = AppScene::LevelSelect;
                        }
                        HudAction::Undo => {
                            if current_board.undo() {
                                sound.play(SoundTrigger::Slide, current_board.theme);
                            }
                        }
                        HudAction::Reset => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            current_board.reset();
                            water_ripples.clear();
                            win_recorded = false;
                        }
                        HudAction::ToggleSound => {
                            sound.toggle_sound();
                        }
                        HudAction::None => {
                            if back_pressed {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                browse_pack = current_pack;
                                level_select_state.reset();
                                scene = AppScene::LevelSelect;
                            }
                        }
                    }
                }

                // Render Win Modal if game is completed
                if scene == AppScene::LevelComplete {
                    let total_levels = repo.get_pack(current_pack).len();
                    let has_next = current_level_idx + 1 < total_levels;

                    match render_win_modal(
                        current_level,
                        current_board.move_count,
                        has_next,
                        locales,
                        &textures,
                        screen_w,
                        screen_h,
                    ) {
                        WinModalAction::NextLevel => {
                            if let Some(next_level) =
                                repo.get_level(current_pack, current_level_idx + 1)
                            {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                current_level_idx += 1;
                                current_board = next_level.to_board();
                                water_ripples.clear();
                                win_recorded = false;
                                scene = AppScene::Playing;
                            }
                        }
                        WinModalAction::Replay => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            current_board.reset();
                            water_ripples.clear();
                            win_recorded = false;
                            scene = AppScene::Playing;
                        }
                        WinModalAction::LevelSelect => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            browse_pack = current_pack;
                            level_select_state.reset();
                            scene = AppScene::LevelSelect;
                        }
                        WinModalAction::None => {
                            if back_pressed {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                browse_pack = current_pack;
                                level_select_state.reset();
                                scene = AppScene::LevelSelect;
                            }
                        }
                    }
                }
            }
        }

        next_frame().await;
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm_plugin_exports {
    #[no_mangle]
    pub extern "C" fn parking_audio_crate_version() -> u32 {
        1
    }

    #[no_mangle]
    pub extern "C" fn macroquad_audio_crate_version() -> u32 {
        1
    }

    #[no_mangle]
    pub extern "C" fn sapp_jsutils_crate_version() -> u32 {
        1
    }

    #[no_mangle]
    pub extern "C" fn quad_net_crate_version() -> u32 {
        1
    }

    #[no_mangle]
    pub extern "C" fn parking_locale_crate_version() -> u32 {
        1
    }
}
