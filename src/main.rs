#[cfg(target_os = "android")]
mod android;
mod audio;
mod game;
mod ui;

use audio::{SoundManager, SoundTrigger};
use game::level::{
    load_records, save_records, DifficultyTier, FieldSize, LevelRecord, LevelRepository, PackKey,
};
use game::vehicle::Orientation;
use game::Board;
use macroquad::prelude::*;
use std::collections::HashMap;
use ui::hud::{render_hud, HudAction, HudParams};
use ui::level_select::{
    render_level_select, LevelSelectAction, LevelSelectParams, LevelSelectState,
};
use ui::menu::{render_main_menu, MenuAction, MenuParams};
use ui::nav::{HudButton, MenuFocus, NavController, NavInput, PlayFocus, SafeArea, WinModalFocus};
use ui::renderer::render_board;
use ui::win_modal::{render_win_modal, WinModalAction, WinModalParams};
use ui::{BoardLayout, TextureStore, WaterRippleManager, THEME};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppScene {
    MainMenu,
    LevelSelect,
    Playing,
    LevelComplete,
}

fn player_vehicle_idx(board: &Board) -> usize {
    board.vehicles.iter().position(|v| v.is_player).unwrap_or(0)
}

fn detect_tv_device() -> bool {
    #[cfg(target_os = "android")]
    {
        android::is_tv()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

fn spawn_vehicle_ripple(
    board: &Board,
    vehicle_idx: usize,
    layout: &BoardLayout,
    water_ripples: &mut WaterRippleManager,
    is_impact: bool,
) {
    if board.theme != game::Theme::Marine || vehicle_idx >= board.vehicles.len() {
        return;
    }
    let (px, py, pw, ph) = board.vehicles[vehicle_idx].pixel_bounds(
        layout.origin_x,
        layout.origin_y,
        layout.cell_size,
    );
    let cx = px + pw * 0.5;
    let cy = py + ph * 0.5;
    if is_impact {
        water_ripples.spawn_impact_ripple(cx, cy, layout.cell_size, 1.0);
    } else {
        water_ripples.spawn_touch_ripple(cx, cy, layout.cell_size);
    }
}

/// Processes D-pad / gamepad / keyboard controls during active gameplay.
/// Returns `(hud_action, back_consumed)`.
#[allow(clippy::too_many_arguments)]
fn handle_playing_nav(
    board: &mut Board,
    play_focus: &mut PlayFocus,
    nav: NavInput,
    layout: &BoardLayout,
    sound: &SoundManager,
    water_ripples: &mut WaterRippleManager,
) -> (HudAction, bool) {
    if board.is_won || board.vehicles.is_empty() {
        return (HudAction::None, false);
    }

    let can_undo = !board.history.is_empty();
    let vehicle_count = board.vehicles.len();

    // Direct controller/keyboard shortcuts available regardless of focus zone
    if nav.toggle_sound {
        return (HudAction::ToggleSound, false);
    }
    if nav.undo {
        board.end_step_session();
        if let PlayFocus::Board { grabbed, .. } = play_focus {
            *grabbed = false;
        }
        return (HudAction::Undo, false);
    }
    if nav.reset {
        board.end_step_session();
        return (HudAction::Reset, false);
    }
    if nav.toggle_hud {
        board.end_step_session();
        *play_focus = match *play_focus {
            PlayFocus::Board { vehicle_idx, .. } => PlayFocus::Hud {
                button: if can_undo {
                    HudButton::Undo
                } else {
                    HudButton::Reset
                },
                return_vehicle_idx: vehicle_idx.min(vehicle_count - 1),
            },
            PlayFocus::Hud {
                return_vehicle_idx, ..
            } => PlayFocus::Board {
                vehicle_idx: return_vehicle_idx.min(vehicle_count - 1),
                grabbed: false,
            },
        };
        return (HudAction::None, false);
    }

    match *play_focus {
        PlayFocus::Board {
            mut vehicle_idx,
            grabbed,
        } => {
            vehicle_idx = vehicle_idx.min(vehicle_count - 1);
            if grabbed {
                if nav.confirm || nav.back {
                    board.end_step_session();
                    *play_focus = PlayFocus::Board {
                        vehicle_idx,
                        grabbed: false,
                    };
                    sound.play(SoundTrigger::ButtonClick, board.theme);
                    return (HudAction::None, nav.back);
                }

                let step_dir = match board.vehicles[vehicle_idx].orientation {
                    Orientation::Horizontal => (nav.right as i32) - (nav.left as i32),
                    Orientation::Vertical => (nav.down as i32) - (nav.up as i32),
                };
                if step_dir != 0 {
                    if let Some(trigger) = board.step_vehicle(vehicle_idx, step_dir) {
                        let is_impact = matches!(
                            trigger,
                            SoundTrigger::Bump | SoundTrigger::Alarm | SoundTrigger::Siren
                        );
                        spawn_vehicle_ripple(board, vehicle_idx, layout, water_ripples, is_impact);
                        sound.play_game_trigger(trigger, board.theme);
                        if board.is_won {
                            *play_focus = PlayFocus::Board {
                                vehicle_idx,
                                grabbed: false,
                            };
                        }
                    }
                }
            } else if nav.confirm {
                board.begin_step_session(vehicle_idx);
                *play_focus = PlayFocus::Board {
                    vehicle_idx,
                    grabbed: true,
                };
                sound.play(SoundTrigger::ButtonClick, board.theme);
            } else if nav.prev_group {
                let prev = (vehicle_idx + vehicle_count - 1) % vehicle_count;
                *play_focus = PlayFocus::Board {
                    vehicle_idx: prev,
                    grabbed: false,
                };
            } else if nav.next_group {
                let next = (vehicle_idx + 1) % vehicle_count;
                *play_focus = PlayFocus::Board {
                    vehicle_idx: next,
                    grabbed: false,
                };
            } else {
                let dx = (nav.right as i32) - (nav.left as i32);
                let dy = (nav.down as i32) - (nav.up as i32);
                if dy < 0 {
                    if let Some(next) = board.find_neighbor_vehicle(vehicle_idx, 0, -1) {
                        *play_focus = PlayFocus::Board {
                            vehicle_idx: next,
                            grabbed: false,
                        };
                    } else {
                        // Pressing Up from the top row of vehicles smoothly enters the Top HUD
                        let v = &board.vehicles[vehicle_idx];
                        let v_cx = v.x as f32
                            + match v.orientation {
                                Orientation::Horizontal => v.length as f32 * 0.5,
                                Orientation::Vertical => 0.5,
                            };
                        let norm_x = (v_cx / board.width.max(1) as f32).clamp(0.0, 1.0);
                        *play_focus = PlayFocus::Hud {
                            button: HudButton::nearest_for_ratio(norm_x, can_undo),
                            return_vehicle_idx: vehicle_idx,
                        };
                    }
                } else if dy > 0 {
                    if let Some(next) = board.find_neighbor_vehicle(vehicle_idx, 0, 1) {
                        *play_focus = PlayFocus::Board {
                            vehicle_idx: next,
                            grabbed: false,
                        };
                    }
                } else if dx != 0 {
                    if let Some(next) = board.find_neighbor_vehicle(vehicle_idx, dx, 0) {
                        *play_focus = PlayFocus::Board {
                            vehicle_idx: next,
                            grabbed: false,
                        };
                    }
                }
            }
            (HudAction::None, false)
        }
        PlayFocus::Hud {
            mut button,
            return_vehicle_idx,
        } => {
            if button == HudButton::Undo && !can_undo {
                button = HudButton::Reset;
            }
            if nav.left {
                *play_focus = PlayFocus::Hud {
                    button: button.move_horizontal(-1, can_undo),
                    return_vehicle_idx,
                };
            } else if nav.right {
                *play_focus = PlayFocus::Hud {
                    button: button.move_horizontal(1, can_undo),
                    return_vehicle_idx,
                };
            } else if nav.down || nav.back {
                *play_focus = PlayFocus::Board {
                    vehicle_idx: return_vehicle_idx.min(vehicle_count - 1),
                    grabbed: false,
                };
                return (HudAction::None, nav.back);
            } else if nav.confirm {
                let action = match button {
                    HudButton::Back => HudAction::BackToMenu,
                    HudButton::Undo => HudAction::Undo,
                    HudButton::Reset => HudAction::Reset,
                    HudButton::Sound => HudAction::ToggleSound,
                };
                return (action, false);
            }
            (HudAction::None, false)
        }
    }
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
    // 1. Initialize Audio, Locales, TV Navigation and Load Assets
    let mut sound = SoundManager::new().await;
    let detected_tag = game::i18n::detect_locale_tag();
    let locales = game::i18n::resolve_locale(&detected_tag);
    let textures = TextureStore::load_all().await;
    let repo = LevelRepository::load_embedded().expect("Failed to load embedded level packs");
    let mut water_ripples = WaterRippleManager::new();
    let mut nav_ctrl = NavController::new(detect_tv_device());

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
    let mut menu_focus = MenuFocus::Play;
    let mut play_focus = PlayFocus::for_board(player_vehicle_idx(&current_board));
    let mut win_modal_focus = WinModalFocus::NextLevel;

    loop {
        clear_background(THEME.bg_dark);
        let screen_w = screen_width();
        let screen_h = screen_height();
        let dt = get_frame_time();
        let safe = SafeArea::for_screen(screen_w, screen_h, nav_ctrl.is_tv());
        let nav = nav_ctrl.poll(dt);
        let show_focus = nav_ctrl.show_focus();
        let pointer_hover = nav_ctrl.pointer_hover_enabled();

        match scene {
            AppScene::MainMenu => {
                let mut params = MenuParams {
                    sound_enabled: sound.enabled,
                    locales,
                    textures: &textures,
                    safe,
                    nav,
                    focus: &mut menu_focus,
                    show_focus,
                    pointer_hover,
                };
                match render_main_menu(&mut params, screen_w, screen_h) {
                    MenuAction::Play => {
                        if let Some(level) = repo.get_level(current_pack, current_level_idx) {
                            sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                            current_board = level.to_board();
                            play_focus = PlayFocus::for_board(player_vehicle_idx(&current_board));
                            water_ripples.clear();
                            win_recorded = false;
                            scene = AppScene::Playing;
                        }
                    }
                    MenuAction::SelectLevels => {
                        sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                        browse_pack = current_pack;
                        level_select_state.reset_for_level(current_level_idx);
                        scene = AppScene::LevelSelect;
                    }
                    MenuAction::ToggleSound => {
                        sound.toggle_sound();
                    }
                    MenuAction::None =>
                    {
                        #[cfg(target_os = "android")]
                        if nav.back {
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
                    safe,
                    nav,
                    show_focus,
                    pointer_hover,
                };
                match render_level_select(&mut params, screen_w, screen_h) {
                    LevelSelectAction::SelectLevel(pack, idx) => {
                        if let Some(level) = repo.get_level(pack, idx) {
                            sound.play(SoundTrigger::ButtonClick, game::Theme::City);
                            current_pack = pack;
                            browse_pack = pack;
                            current_level_idx = idx;
                            current_board = level.to_board();
                            play_focus = PlayFocus::for_board(player_vehicle_idx(&current_board));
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
                        if nav.back {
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
                    safe,
                    current_board.width,
                    current_board.height,
                );

                // Touch & Drag + D-pad / Gamepad interaction
                let mouse_pos = mouse_position();
                let mouse_y_in_board = mouse_pos.1 > layout.hud_height;
                let mut nav_hud_action = HudAction::None;
                let mut back_consumed = false;

                if scene == AppScene::Playing {
                    if is_mouse_button_pressed(MouseButton::Left) && mouse_y_in_board {
                        if current_board.theme == game::Theme::Marine {
                            water_ripples.spawn_touch_ripple(
                                mouse_pos.0,
                                mouse_pos.1,
                                layout.cell_size,
                            );
                        }
                        if current_board.handle_touch_down(
                            mouse_pos.0,
                            mouse_pos.1,
                            layout.origin_x,
                            layout.origin_y,
                            layout.cell_size,
                        ) {
                            if let Some(drag) = &current_board.active_drag {
                                play_focus = PlayFocus::for_board(drag.vehicle_index);
                            }
                        }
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

                    let (key_hud_action, consumed_back) = handle_playing_nav(
                        &mut current_board,
                        &mut play_focus,
                        nav,
                        &layout,
                        &sound,
                        &mut water_ripples,
                    );
                    nav_hud_action = key_hud_action;
                    back_consumed = consumed_back;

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
                        let total_levels = repo.get_pack(current_pack).len();
                        win_modal_focus =
                            WinModalFocus::initial(current_level_idx + 1 < total_levels);
                        scene = AppScene::LevelComplete;
                    }
                }

                // Render Parking Lot and Vehicles
                let board_focus = (scene == AppScene::Playing && show_focus)
                    .then(|| play_focus.board_focus())
                    .flatten();
                render_board(
                    &current_board,
                    &layout,
                    &textures,
                    &water_ripples,
                    board_focus,
                );

                // Render Top HUD
                let can_undo = !current_board.history.is_empty() && scene == AppScene::Playing;
                let hud_focus = (scene == AppScene::Playing && show_focus)
                    .then(|| play_focus.hud_button())
                    .flatten();
                let hud_params = HudParams {
                    level: current_level,
                    moves: current_board.move_count,
                    can_undo,
                    sound_enabled: sound.enabled,
                    locales,
                    textures: &textures,
                    safe,
                    focused_button: hud_focus,
                    pointer_hover,
                };
                let pointer_hud_action = render_hud(&hud_params, screen_w);
                let hud_action = if pointer_hud_action != HudAction::None {
                    pointer_hud_action
                } else {
                    nav_hud_action
                };

                if scene == AppScene::Playing {
                    match hud_action {
                        HudAction::BackToMenu => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            browse_pack = current_pack;
                            level_select_state.reset_for_level(current_level_idx);
                            scene = AppScene::LevelSelect;
                        }
                        HudAction::Undo => {
                            if current_board.undo() {
                                sound.play(SoundTrigger::Slide, current_board.theme);
                                if current_board.history.is_empty() {
                                    if let PlayFocus::Hud {
                                        button: HudButton::Undo,
                                        return_vehicle_idx,
                                    } = play_focus
                                    {
                                        play_focus = PlayFocus::Hud {
                                            button: HudButton::Reset,
                                            return_vehicle_idx,
                                        };
                                    }
                                }
                            }
                        }
                        HudAction::Reset => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            current_board.reset();
                            play_focus = PlayFocus::for_board(player_vehicle_idx(&current_board));
                            water_ripples.clear();
                            win_recorded = false;
                        }
                        HudAction::ToggleSound => {
                            sound.toggle_sound();
                        }
                        HudAction::None => {
                            if nav.back && !back_consumed {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                browse_pack = current_pack;
                                level_select_state.reset_for_level(current_level_idx);
                                scene = AppScene::LevelSelect;
                            }
                        }
                    }
                }

                // Render Win Modal if game is completed
                if scene == AppScene::LevelComplete {
                    let total_levels = repo.get_pack(current_pack).len();
                    let has_next = current_level_idx + 1 < total_levels;
                    let mut win_params = WinModalParams {
                        level: current_level,
                        moves_taken: current_board.move_count,
                        has_next_level: has_next,
                        locales,
                        textures: &textures,
                        safe,
                        nav,
                        focus: &mut win_modal_focus,
                        show_focus,
                        pointer_hover,
                    };

                    match render_win_modal(&mut win_params, screen_w, screen_h) {
                        WinModalAction::NextLevel => {
                            if let Some(next_level) =
                                repo.get_level(current_pack, current_level_idx + 1)
                            {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                current_level_idx += 1;
                                current_board = next_level.to_board();
                                play_focus =
                                    PlayFocus::for_board(player_vehicle_idx(&current_board));
                                water_ripples.clear();
                                win_recorded = false;
                                scene = AppScene::Playing;
                            }
                        }
                        WinModalAction::Replay => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            current_board.reset();
                            play_focus = PlayFocus::for_board(player_vehicle_idx(&current_board));
                            water_ripples.clear();
                            win_recorded = false;
                            scene = AppScene::Playing;
                        }
                        WinModalAction::LevelSelect => {
                            sound.play(SoundTrigger::ButtonClick, current_board.theme);
                            browse_pack = current_pack;
                            level_select_state.reset_for_level(current_level_idx);
                            scene = AppScene::LevelSelect;
                        }
                        WinModalAction::None => {
                            if nav.back {
                                sound.play(SoundTrigger::ButtonClick, current_board.theme);
                                browse_pack = current_pack;
                                level_select_state.reset_for_level(current_level_idx);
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
