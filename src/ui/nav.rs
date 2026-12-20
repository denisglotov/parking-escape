use macroquad::prelude::*;

/// Usable screen bounds after applying TV overscan safe margins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafeArea {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SafeArea {
    /// Computes the overscan-safe UI rectangle.
    /// On Android TV, applies the official 5% horizontal and vertical overscan margins
    /// (48dp H / 27dp V at 1080p xhdpi) while allowing full-bleed backgrounds.
    pub fn for_screen(screen_w: f32, screen_h: f32, is_tv: bool) -> Self {
        if is_tv {
            let mx = (screen_w * 0.05).round();
            let my = (screen_h * 0.05).round();
            Self {
                x: mx,
                y: my,
                w: (screen_w - mx * 2.0).max(1.0),
                h: (screen_h - my * 2.0).max(1.0),
            }
        } else {
            Self {
                x: 0.0,
                y: 0.0,
                w: screen_w.max(1.0),
                h: screen_h.max(1.0),
            }
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn center_y(self) -> f32 {
        self.y + self.h * 0.5
    }
}

/// Per-frame directional and action inputs from TV remote D-pad, gamepad, or keyboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NavInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub confirm: bool,
    pub back: bool,
    pub undo: bool,
    pub reset: bool,
    pub toggle_sound: bool,
    pub prev_group: bool,
    pub next_group: bool,
    pub toggle_hud: bool,
}

impl NavInput {
    /// Returns true if any D-pad, navigation, or shortcut key fired this frame.
    pub fn any_focus_input(self) -> bool {
        self.up
            || self.down
            || self.left
            || self.right
            || self.confirm
            || self.undo
            || self.reset
            || self.toggle_sound
            || self.prev_group
            || self.next_group
            || self.toggle_hud
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct KeyRepeatAxis {
    held_time: f32,
    next_trigger: f32,
}

impl KeyRepeatAxis {
    const INITIAL_DELAY: f32 = 0.28;
    const REPEAT_INTERVAL: f32 = 0.11;

    fn update(&mut self, pressed: bool, held: bool, dt: f32) -> bool {
        if pressed {
            self.held_time = 0.0;
            self.next_trigger = Self::INITIAL_DELAY;
            return true;
        }
        if held {
            self.held_time += dt;
            if self.held_time >= self.next_trigger {
                self.next_trigger += Self::REPEAT_INTERVAL;
                return true;
            }
        } else {
            self.held_time = 0.0;
            self.next_trigger = Self::INITIAL_DELAY;
        }
        false
    }
}

/// Tracks D-pad / keyboard navigation input, smooth hold-repeat, and pointer-vs-focus mode.
#[derive(Debug, Clone)]
pub struct NavController {
    is_tv: bool,
    focus_visible: bool,
    pointer_active: bool,
    last_mouse_pos: (f32, f32),
    up_repeat: KeyRepeatAxis,
    down_repeat: KeyRepeatAxis,
    left_repeat: KeyRepeatAxis,
    right_repeat: KeyRepeatAxis,
}

impl NavController {
    pub fn new(is_tv: bool) -> Self {
        Self {
            is_tv,
            focus_visible: is_tv,
            pointer_active: !is_tv,
            last_mouse_pos: (0.0, 0.0),
            up_repeat: KeyRepeatAxis::default(),
            down_repeat: KeyRepeatAxis::default(),
            left_repeat: KeyRepeatAxis::default(),
            right_repeat: KeyRepeatAxis::default(),
        }
    }

    pub fn is_tv(&self) -> bool {
        self.is_tv
    }

    pub fn show_focus(&self) -> bool {
        self.focus_visible
    }

    pub fn pointer_hover_enabled(&self) -> bool {
        self.pointer_active
    }

    pub fn poll(&mut self, dt: f32) -> NavInput {
        let mouse_pos = mouse_position();
        let mouse_moved = (mouse_pos.0 - self.last_mouse_pos.0).abs() > 2.0
            || (mouse_pos.1 - self.last_mouse_pos.1).abs() > 2.0;
        self.last_mouse_pos = mouse_pos;

        let mouse_pressed = is_mouse_button_pressed(MouseButton::Left);
        let (_, wheel_y) = mouse_wheel();
        if mouse_moved || mouse_pressed || wheel_y.abs() > 0.001 {
            self.pointer_active = true;
            if mouse_pressed && !self.is_tv {
                self.focus_visible = false;
            }
        }

        let nav = NavInput {
            up: self.up_repeat.update(
                is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::W),
                is_key_down(KeyCode::Up) || is_key_down(KeyCode::W),
                dt,
            ),
            down: self.down_repeat.update(
                is_key_pressed(KeyCode::Down) || is_key_pressed(KeyCode::S),
                is_key_down(KeyCode::Down) || is_key_down(KeyCode::S),
                dt,
            ),
            left: self.left_repeat.update(
                is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::A),
                is_key_down(KeyCode::Left) || is_key_down(KeyCode::A),
                dt,
            ),
            right: self.right_repeat.update(
                is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::D),
                is_key_down(KeyCode::Right) || is_key_down(KeyCode::D),
                dt,
            ),
            confirm: is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::KpEnter)
                || is_key_pressed(KeyCode::Space),
            back: is_key_pressed(KeyCode::Back) || is_key_pressed(KeyCode::Escape),
            undo: is_key_pressed(KeyCode::Z)
                || is_key_pressed(KeyCode::U)
                || is_key_pressed(KeyCode::Backspace),
            reset: is_key_pressed(KeyCode::R),
            toggle_sound: is_key_pressed(KeyCode::M),
            prev_group: is_key_pressed(KeyCode::PageUp) || is_key_pressed(KeyCode::Q),
            next_group: is_key_pressed(KeyCode::PageDown) || is_key_pressed(KeyCode::E),
            toggle_hud: is_key_pressed(KeyCode::Menu) || is_key_pressed(KeyCode::Tab),
        };

        if nav.any_focus_input() {
            self.focus_visible = true;
            self.pointer_active = false;
        }

        nav
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuFocus {
    #[default]
    Play,
    LevelSelect,
    Sound,
}

impl MenuFocus {
    pub fn move_vertical(self, dir: i32) -> Self {
        match (self, dir.signum()) {
            (Self::Play, 1) => Self::LevelSelect,
            (Self::LevelSelect, -1) => Self::Play,
            (Self::LevelSelect, 1) => Self::Sound,
            (Self::Sound, -1) => Self::LevelSelect,
            _ => self,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelSelectFocus {
    BackButton,
    SizeTab(usize),
    DifficultyTab(usize),
    LevelCard(usize),
}

impl Default for LevelSelectFocus {
    fn default() -> Self {
        Self::LevelCard(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudButton {
    Back,
    Undo,
    Reset,
    Sound,
}

impl HudButton {
    /// Moves horizontally across the HUD buttons, skipping `Undo` when unavailable.
    pub fn move_horizontal(self, dir: i32, can_undo: bool) -> Self {
        let order: &[HudButton] = if can_undo {
            &[Self::Back, Self::Undo, Self::Reset, Self::Sound]
        } else {
            &[Self::Back, Self::Reset, Self::Sound]
        };
        let pos = order.iter().position(|&b| b == self).unwrap_or(0);
        let next = (pos as isize + dir.signum() as isize).clamp(0, order.len() as isize - 1);
        order[next as usize]
    }

    /// Selects the HUD button closest to a normalized horizontal board position `[0.0, 1.0]`.
    pub fn nearest_for_ratio(norm_x: f32, can_undo: bool) -> Self {
        if norm_x < 0.35 {
            Self::Back
        } else if norm_x < 0.68 {
            if can_undo {
                Self::Undo
            } else {
                Self::Reset
            }
        } else if norm_x < 0.85 {
            Self::Reset
        } else {
            Self::Sound
        }
    }
}

/// Active D-pad / TV focus during gameplay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayFocus {
    Board {
        vehicle_idx: usize,
        grabbed: bool,
    },
    Hud {
        button: HudButton,
        return_vehicle_idx: usize,
    },
}

impl PlayFocus {
    pub fn for_board(player_idx: usize) -> Self {
        Self::Board {
            vehicle_idx: player_idx,
            grabbed: false,
        }
    }

    pub fn board_focus(self) -> Option<BoardFocus> {
        match self {
            Self::Board {
                vehicle_idx,
                grabbed,
            } => Some(BoardFocus {
                vehicle_idx,
                grabbed,
            }),
            Self::Hud { .. } => None,
        }
    }

    pub fn hud_button(self) -> Option<HudButton> {
        match self {
            Self::Hud { button, .. } => Some(button),
            Self::Board { .. } => None,
        }
    }
}

/// Focused vehicle state passed into the board renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardFocus {
    pub vehicle_idx: usize,
    pub grabbed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinModalFocus {
    NextLevel,
    Replay,
    LevelSelect,
}

impl WinModalFocus {
    pub fn initial(has_next_level: bool) -> Self {
        if has_next_level {
            Self::NextLevel
        } else {
            Self::Replay
        }
    }

    pub fn move_dir(self, dx: i32, dy: i32, has_next_level: bool) -> Self {
        match self {
            Self::NextLevel => {
                if dy > 0 {
                    Self::Replay
                } else {
                    Self::NextLevel
                }
            }
            Self::Replay => {
                if dy < 0 && has_next_level {
                    Self::NextLevel
                } else if dx > 0 {
                    Self::LevelSelect
                } else {
                    Self::Replay
                }
            }
            Self::LevelSelect => {
                if dy < 0 && has_next_level {
                    Self::NextLevel
                } else if dx < 0 {
                    Self::Replay
                } else {
                    Self::LevelSelect
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_area_tv_overscan_margins() {
        let tv = SafeArea::for_screen(1920.0, 1080.0, true);
        assert_eq!(tv.x, 96.0);
        assert_eq!(tv.y, 54.0);
        assert_eq!(tv.w, 1728.0);
        assert_eq!(tv.h, 972.0);
        assert_eq!(tv.right(), 1824.0);
        assert_eq!(tv.bottom(), 1026.0);

        let mobile = SafeArea::for_screen(1080.0, 2400.0, false);
        assert_eq!(mobile.x, 0.0);
        assert_eq!(mobile.y, 0.0);
        assert_eq!(mobile.w, 1080.0);
        assert_eq!(mobile.h, 2400.0);
    }

    #[test]
    fn test_key_repeat_axis_timing() {
        let mut axis = KeyRepeatAxis::default();
        // Initial press fires immediately
        assert!(axis.update(true, true, 0.016));
        // Held below initial delay does not fire
        assert!(!axis.update(false, true, 0.20));
        // Crossing initial delay fires repeat
        assert!(axis.update(false, true, 0.10));
        // Holding across repeat interval fires again
        assert!(!axis.update(false, true, 0.05));
        assert!(axis.update(false, true, 0.07));
        // Releasing resets timer
        assert!(!axis.update(false, false, 0.016));
        assert!(!axis.update(false, true, 0.15));
    }

    #[test]
    fn test_menu_hud_and_win_modal_focus_transitions() {
        assert_eq!(MenuFocus::Play.move_vertical(-1), MenuFocus::Play);
        assert_eq!(MenuFocus::Play.move_vertical(1), MenuFocus::LevelSelect);
        assert_eq!(MenuFocus::LevelSelect.move_vertical(1), MenuFocus::Sound);
        assert_eq!(MenuFocus::Sound.move_vertical(1), MenuFocus::Sound);
        assert_eq!(MenuFocus::Sound.move_vertical(-1), MenuFocus::LevelSelect);

        // HUD skips disabled Undo button
        assert_eq!(HudButton::Back.move_horizontal(1, false), HudButton::Reset);
        assert_eq!(HudButton::Reset.move_horizontal(-1, false), HudButton::Back);
        assert_eq!(HudButton::Back.move_horizontal(1, true), HudButton::Undo);
        assert_eq!(HudButton::Undo.move_horizontal(1, true), HudButton::Reset);

        // WinModal 2D transitions
        assert_eq!(WinModalFocus::initial(true), WinModalFocus::NextLevel);
        assert_eq!(WinModalFocus::initial(false), WinModalFocus::Replay);
        assert_eq!(
            WinModalFocus::NextLevel.move_dir(0, 1, true),
            WinModalFocus::Replay
        );
        assert_eq!(
            WinModalFocus::Replay.move_dir(1, 0, true),
            WinModalFocus::LevelSelect
        );
        assert_eq!(
            WinModalFocus::LevelSelect.move_dir(0, -1, true),
            WinModalFocus::NextLevel
        );
        assert_eq!(
            WinModalFocus::LevelSelect.move_dir(0, -1, false),
            WinModalFocus::LevelSelect
        );
    }
}
