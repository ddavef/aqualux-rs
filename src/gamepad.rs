// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use crate::audio::{DecodedPcm, decode_sound_pcm, format_pcm_for_dualsense};
use crate::game::{GameColor, Trophy};
use crate::ui::Screen;
use sdl3_sys::audio::{
    SDL_AUDIO_F32, SDL_AudioDeviceID, SDL_AudioSpec, SDL_AudioStream, SDL_BindAudioStream,
    SDL_CloseAudioDevice, SDL_CreateAudioStream, SDL_DestroyAudioStream, SDL_FlushAudioStream,
    SDL_GetAudioDeviceFormat, SDL_GetAudioDeviceName, SDL_GetAudioPlaybackDevices,
    SDL_GetAudioStreamQueued, SDL_OpenAudioDevice, SDL_PutAudioStreamData, SDL_ResumeAudioDevice,
};
use sdl3_sys::events::{
    SDL_EVENT_AUDIO_DEVICE_ADDED, SDL_EVENT_AUDIO_DEVICE_REMOVED, SDL_EVENT_GAMEPAD_ADDED,
    SDL_EVENT_GAMEPAD_REMOVED, SDL_Event, SDL_PollEvent,
};
use sdl3_sys::gamepad::{
    SDL_CloseGamepad, SDL_GAMEPAD_AXIS_LEFT_TRIGGER, SDL_GAMEPAD_AXIS_LEFTX,
    SDL_GAMEPAD_AXIS_LEFTY, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, SDL_GAMEPAD_BUTTON_DPAD_DOWN,
    SDL_GAMEPAD_BUTTON_DPAD_LEFT, SDL_GAMEPAD_BUTTON_DPAD_RIGHT, SDL_GAMEPAD_BUTTON_DPAD_UP,
    SDL_GAMEPAD_BUTTON_EAST, SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, SDL_GAMEPAD_BUTTON_NORTH,
    SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, SDL_GAMEPAD_BUTTON_SOUTH, SDL_GAMEPAD_BUTTON_START,
    SDL_GAMEPAD_BUTTON_WEST, SDL_GAMEPAD_TYPE_PS5, SDL_Gamepad, SDL_GamepadHasAxis,
    SDL_GetGamepadAxis, SDL_GetGamepadButton, SDL_GetGamepadProperties, SDL_GetGamepads,
    SDL_GetRealGamepadType, SDL_OpenGamepad, SDL_PROP_GAMEPAD_CAP_TRIGGER_RUMBLE_BOOLEAN,
    SDL_RumbleGamepad, SDL_RumbleGamepadTriggers, SDL_SendGamepadEffect, SDL_SetGamepadLED,
};
use sdl3_sys::hints::{
    SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, SDL_HINT_JOYSTICK_ENHANCED_REPORTS,
    SDL_HINT_JOYSTICK_HIDAPI_PS5_PLAYER_LED, SDL_SetHint,
};
use sdl3_sys::init::{SDL_INIT_AUDIO, SDL_INIT_GAMEPAD, SDL_InitSubSystem, SDL_QuitSubSystem};
use sdl3_sys::joystick::SDL_JoystickID;
use sdl3_sys::properties::SDL_GetBooleanProperty;
use sdl3_sys::stdinc::SDL_free;
use std::collections::HashMap;
use std::ffi::CStr;

const DEFAULT_LED_RGB: (f32, f32, f32) = (20.0, 136.0, 255.0);
const LED_UPDATE_INTERVAL_SECS: f32 = 0.033;
const RUMBLE_REFRESH_INTERVAL_SECS: f32 = 0.040;
const RUMBLE_SAFETY_TIMEOUT_MS: u32 = 180;
const RUMBLE_CHANGE_THRESHOLD: u16 = 2000;
const DS5_PLAYER_LED_INTERVAL_SECS: f32 = 0.050;
const DS5_PLAYER_LED_REFRESH_SECS: f32 = 2.0;
const PLAYER_LED_OFF: u8 = 0x00;
const PLAYER_LED_CENTER: u8 = 0x04;
const PLAYER_LED_TWO: u8 = 0x0A;
const PLAYER_LED_THREE: u8 = 0x15;
const PLAYER_LED_BEACON: u8 = 0x0E;
const PLAYER_LED_WINGS: u8 = 0x1B;
const PLAYER_LED_ALL: u8 = 0x1F;
const PLAYER_LED_INSTANT_BIT: u8 = 0x20;
const DS5_SPEAKER_VOLUME_DEFAULT: u8 = 0x64;
const DS5_AUDIO_ROUTE_SPEAKER: u8 = 0x30;
const DS5_AUDIO_ROUTE_HEADPHONES: u8 = 0x00;
const MAX_DUALSENSE_SPEAKER_STREAMS: usize = 8;
const STICK_ENGAGE: f32 = 0.45;
const STICK_RELEASE: f32 = 0.28;
const TRIGGER_PRESS: f32 = 0.50;
const TRIGGER_RELEASE: f32 = 0.30;
const DIR_REPEAT_INITIAL: f32 = 0.24;
const DIR_REPEAT_INTERVAL: f32 = 0.085;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadDir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    Start,
    LeftTrigger,
    RightTrigger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadEvent {
    Dir(GamepadDir),
    ButtonDown(GamepadButton),
    ButtonUp(GamepadButton),
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GamepadRawSnapshot {
    pub dpad_up: bool,
    pub dpad_down: bool,
    pub dpad_left: bool,
    pub dpad_right: bool,
    pub left_x: f32,
    pub left_y: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub south: bool,
    pub east: bool,
    pub west: bool,
    pub north: bool,
    pub left_shoulder: bool,
    pub right_shoulder: bool,
    pub start: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GamepadInputTracker {
    stick_dir: Option<GamepadDir>,
    held_dir: Option<GamepadDir>,
    repeat_timer: f32,
    prev_south: bool,
    prev_east: bool,
    prev_west: bool,
    prev_north: bool,
    prev_lshoulder: bool,
    prev_rshoulder: bool,
    prev_start: bool,
    prev_ltrigger: bool,
    prev_rtrigger: bool,
}

impl GamepadInputTracker {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, dt: f32, snap: GamepadRawSnapshot) -> Vec<GamepadEvent> {
        let dt = dt.clamp(0.0, 0.05);
        let mut out = Vec::new();

        let dy = (snap.dpad_down as i8) - (snap.dpad_up as i8);
        let dx = (snap.dpad_right as i8) - (snap.dpad_left as i8);
        let dpad_dir = if dx != 0 && dy == 0 {
            Some(if dx > 0 {
                GamepadDir::Right
            } else {
                GamepadDir::Left
            })
        } else if dy != 0 && dx == 0 {
            Some(if dy > 0 {
                GamepadDir::Down
            } else {
                GamepadDir::Up
            })
        } else if dx != 0 && dy != 0 {
            if matches!(self.held_dir, Some(GamepadDir::Up | GamepadDir::Down)) {
                Some(if dy > 0 {
                    GamepadDir::Down
                } else {
                    GamepadDir::Up
                })
            } else {
                Some(if dx > 0 {
                    GamepadDir::Right
                } else {
                    GamepadDir::Left
                })
            }
        } else {
            None
        };

        let mag = snap.left_x.hypot(snap.left_y);
        if self.stick_dir.is_some() && mag < STICK_RELEASE {
            self.stick_dir = None;
        } else if mag >= STICK_ENGAGE || (self.stick_dir.is_some() && mag >= STICK_RELEASE) {
            self.stick_dir = Some(if snap.left_x.abs() >= snap.left_y.abs() {
                if snap.left_x >= 0.0 {
                    GamepadDir::Right
                } else {
                    GamepadDir::Left
                }
            } else if snap.left_y >= 0.0 {
                GamepadDir::Down
            } else {
                GamepadDir::Up
            });
        }

        let cur_dir = dpad_dir.or(self.stick_dir);
        if cur_dir != self.held_dir {
            self.held_dir = cur_dir;
            if let Some(d) = cur_dir {
                out.push(GamepadEvent::Dir(d));
                self.repeat_timer = DIR_REPEAT_INITIAL;
            }
        } else if let Some(d) = cur_dir {
            self.repeat_timer -= dt;
            while self.repeat_timer <= 0.0 {
                out.push(GamepadEvent::Dir(d));
                self.repeat_timer += DIR_REPEAT_INTERVAL;
            }
        }

        Self::emit_btn(
            &mut self.prev_south,
            snap.south,
            GamepadButton::South,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_east,
            snap.east,
            GamepadButton::East,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_west,
            snap.west,
            GamepadButton::West,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_north,
            snap.north,
            GamepadButton::North,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_lshoulder,
            snap.left_shoulder,
            GamepadButton::LeftShoulder,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_rshoulder,
            snap.right_shoulder,
            GamepadButton::RightShoulder,
            &mut out,
        );
        Self::emit_btn(
            &mut self.prev_start,
            snap.start,
            GamepadButton::Start,
            &mut out,
        );

        let cur_lt = if self.prev_ltrigger {
            snap.left_trigger >= TRIGGER_RELEASE
        } else {
            snap.left_trigger >= TRIGGER_PRESS
        };
        Self::emit_btn(
            &mut self.prev_ltrigger,
            cur_lt,
            GamepadButton::LeftTrigger,
            &mut out,
        );

        let cur_rt = if self.prev_rtrigger {
            snap.right_trigger >= TRIGGER_RELEASE
        } else {
            snap.right_trigger >= TRIGGER_PRESS
        };
        Self::emit_btn(
            &mut self.prev_rtrigger,
            cur_rt,
            GamepadButton::RightTrigger,
            &mut out,
        );

        out
    }

    fn emit_btn(prev: &mut bool, cur: bool, btn: GamepadButton, out: &mut Vec<GamepadEvent>) {
        if cur && !*prev {
            out.push(GamepadEvent::ButtonDown(btn));
        } else if !cur && *prev {
            out.push(GamepadEvent::ButtonUp(btn));
        }
        *prev = cur;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerEffect {
    /// Fully disengaged, actuator retracted (`0x05`).
    #[default]
    Off,
    /// Continuous hydraulic resistance (`0x01`, start 0..=255, force 0..=255).
    #[allow(dead_code)]
    Continuous { start_pos: u8, force: u8 },
    /// Official DualSense Weapon / mechanical snap detent (`0x25`, start 2..=7, end start+1..=8, strength 1..=8).
    Weapon {
        start_zone: u8,
        end_zone: u8,
        strength: u8,
    },
    /// Active vibration (`0x06`, frequency_hz, amplitude 0..=63, start_pos 0..=255).
    Vibration {
        frequency_hz: u8,
        amplitude: u8,
        start_pos: u8,
    },
}

impl TriggerEffect {
    /// Encodes this trigger effect into DualSense's 11-byte HID trigger effect block.
    pub fn to_ds5_bytes(self) -> [u8; 11] {
        match self {
            Self::Off => [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            Self::Continuous { start_pos, force } => {
                [0x01, start_pos, force, 0, 0, 0, 0, 0, 0, 0, 0]
            }
            Self::Weapon {
                start_zone,
                end_zone,
                strength,
            } => {
                let start = start_zone.clamp(2, 7);
                let end = end_zone.clamp(start + 1, 8);
                let s = (strength.clamp(1, 8) - 1) & 0x07;
                let zones: u16 = (1u16 << start) | (1u16 << end);
                [
                    0x25,
                    (zones & 0xFF) as u8,
                    ((zones >> 8) & 0xFF) as u8,
                    s,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ]
            }
            Self::Vibration {
                frequency_hz,
                amplitude,
                start_pos,
            } => [
                0x06,
                frequency_hz,
                amplitude.min(63),
                start_pos,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
        }
    }
}

/// 47-byte payload matching SDL3's `DS5EffectsState_t` layout for `SDL_SendGamepadEffect`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ds5EffectsState {
    pub enable_bits1: u8,
    pub enable_bits2: u8,
    pub rumble_right: u8,
    pub rumble_left: u8,
    pub headphone_volume: u8,
    pub speaker_volume: u8,
    pub microphone_volume: u8,
    pub audio_enable_bits: u8,
    pub mic_light_mode: u8,
    pub audio_mute_bits: u8,
    pub right_trigger_effect: [u8; 11],
    pub left_trigger_effect: [u8; 11],
    pub unknown1: [u8; 6],
    pub enable_bits3: u8,
    pub unknown2: [u8; 2],
    pub led_anim: u8,
    pub led_brightness: u8,
    pub pad_lights: u8,
    pub led_red: u8,
    pub led_green: u8,
    pub led_blue: u8,
}

const _: () = assert!(std::mem::size_of::<Ds5EffectsState>() == 47);

/// Matches and ranks playback device names that expose the DualSense built-in USB speaker.
pub fn dualsense_audio_device_score(name: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("microphone") || lower.contains("mic") || lower.contains("input") {
        return None;
    }
    if lower.contains("saxense") {
        return Some(85);
    }
    if lower.contains("dualsense") {
        if lower.contains("speaker") {
            Some(100)
        } else if lower.contains("stereo") {
            Some(90)
        } else if lower.contains("surround") || lower.contains("pro") {
            Some(80)
        } else {
            Some(75)
        }
    } else if lower.contains("wireless controller") {
        if lower.contains("speaker") {
            Some(65)
        } else if lower.contains("stereo") {
            Some(60)
        } else {
            Some(50)
        }
    } else {
        None
    }
}

impl Ds5EffectsState {
    /// Builds a DualSense effects delta without touching rumble or RGB lightbar flags.
    pub fn from_delta(
        left: Option<TriggerEffect>,
        right: Option<TriggerEffect>,
        player_leds: Option<u8>,
        speaker_route: Option<bool>,
    ) -> Option<Self> {
        let mut s = Self {
            enable_bits1: 0,
            enable_bits2: 0,
            rumble_right: 0,
            rumble_left: 0,
            headphone_volume: 0,
            speaker_volume: 0,
            microphone_volume: 0,
            audio_enable_bits: 0,
            mic_light_mode: 0,
            audio_mute_bits: 0,
            right_trigger_effect: [0; 11],
            left_trigger_effect: [0; 11],
            unknown1: [0; 6],
            enable_bits3: 0,
            unknown2: [0; 2],
            led_anim: 0,
            led_brightness: 0,
            pad_lights: 0,
            led_red: 0,
            led_green: 0,
            led_blue: 0,
        };
        if let Some(rt) = right {
            s.enable_bits1 |= 0x04;
            s.right_trigger_effect = rt.to_ds5_bytes();
        }
        if let Some(lt) = left {
            s.enable_bits1 |= 0x08;
            s.left_trigger_effect = lt.to_ds5_bytes();
        }
        match speaker_route {
            Some(true) => {
                s.enable_bits1 |= 0x20 | 0x80;
                s.speaker_volume = DS5_SPEAKER_VOLUME_DEFAULT;
                s.audio_enable_bits = DS5_AUDIO_ROUTE_SPEAKER;
            }
            Some(false) => {
                s.enable_bits1 |= 0x80;
                s.audio_enable_bits = DS5_AUDIO_ROUTE_HEADPHONES;
            }
            None => {}
        }
        if let Some(mask) = player_leds {
            s.enable_bits2 |= 0x10;
            s.pad_lights = (mask & PLAYER_LED_ALL) | PLAYER_LED_INSTANT_BIT;
        }
        (s.enable_bits1 != 0 || s.enable_bits2 != 0).then_some(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackOutput {
    pub led_rgb: (u8, u8, u8),
    pub rumble_low: u16,
    pub rumble_high: u16,
    pub trigger_rumble_left: u16,
    pub trigger_rumble_right: u16,
    pub left_trigger: TriggerEffect,
    pub right_trigger: TriggerEffect,
    pub player_leds: u8,
}

impl Default for FeedbackOutput {
    fn default() -> Self {
        Self {
            led_rgb: (
                DEFAULT_LED_RGB.0 as u8,
                DEFAULT_LED_RGB.1 as u8,
                DEFAULT_LED_RGB.2 as u8,
            ),
            rumble_low: 0,
            rumble_high: 0,
            trigger_rumble_left: 0,
            trigger_rumble_right: 0,
            left_trigger: TriggerEffect::Off,
            right_trigger: TriggerEffect::Off,
            player_leds: PLAYER_LED_CENTER,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedbackContext {
    pub screen: Screen,
    pub window_focused: bool,
    pub rumble_enabled: bool,
    pub modal_open: bool,
    pub liquid_color: Option<GameColor>,
    pub countdown_warning_red: bool,
    pub countdown_urgent: bool,
    pub countdown_remaining_secs: Option<f32>,
    pub path_complete: bool,
    pub fast_forward_available: bool,
    pub fast_forward_active: bool,
    pub fast_forward_triggered: bool,
    pub right_trigger_depth: f32,
    pub editor_canvas_active: bool,
    pub has_active_leaks: bool,
    pub summary_trophy: Option<Trophy>,
    pub champion_ultralux: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RumblePulse {
    low: f32,
    high: f32,
    remaining: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TriggerRumblePulse {
    left: f32,
    right: f32,
    remaining: f32,
}

#[derive(Debug, Clone)]
pub struct GamepadFeedback {
    led_rgb: (f32, f32, f32),
    time: f32,
    leak_active: bool,
    leak_elapsed: f32,
    gate_flash: f32,
    portal_flash: f32,
    alarm_flash: f32,
    focus_dimmed: bool,
    pulse: Option<RumblePulse>,
    trigger_pulse: Option<TriggerRumblePulse>,
    last_output: FeedbackOutput,
}

impl Default for GamepadFeedback {
    fn default() -> Self {
        Self::new()
    }
}

impl GamepadFeedback {
    pub fn new() -> Self {
        Self {
            led_rgb: DEFAULT_LED_RGB,
            time: 0.0,
            leak_active: false,
            leak_elapsed: 0.0,
            gate_flash: 0.0,
            portal_flash: 0.0,
            alarm_flash: 0.0,
            focus_dimmed: false,
            pulse: None,
            trigger_pulse: None,
            last_output: FeedbackOutput::default(),
        }
    }

    pub fn current_output(&self) -> FeedbackOutput {
        self.last_output
    }

    pub fn on_pipe_rotated(&mut self) {
        self.trigger_pulse(0.16, 0.30, 0.040);
    }

    pub fn on_pipes_swapped(&mut self) {
        self.trigger_pulse(0.22, 0.34, 0.050);
    }

    pub fn on_gate_triggered(&mut self) {
        self.trigger_pulse(0.45, 0.55, 0.110);
        self.gate_flash = 0.40;
    }

    pub fn on_portal_entered(&mut self) {
        self.trigger_pulse(0.35, 0.62, 0.095);
        self.portal_flash = 0.30;
    }

    pub fn on_alarm_pulse(&mut self) {
        self.trigger_pulse(0.14, 0.24, 0.045);
        self.trigger_impulse(0.0, 0.24, 0.045);
        self.alarm_flash = 0.25;
    }

    /// Triggers a tactile impulse-trigger kick when the water valve is opened or re-engaged.
    pub fn on_valve_release(&mut self, initial: bool) {
        if initial {
            self.trigger_impulse(0.0, 0.62, 0.075);
        } else {
            self.trigger_impulse(0.0, 0.42, 0.050);
        }
    }

    /// Triggers a crisp left or right impulse-trigger tap when rotating the editor brush.
    pub fn on_editor_trigger_rotate(&mut self, right: bool) {
        if right {
            self.trigger_impulse(0.0, 0.36, 0.045);
        } else {
            self.trigger_impulse(0.36, 0.0, 0.045);
        }
    }

    pub fn on_leak_erupt(&mut self) {
        self.leak_active = true;
        self.leak_elapsed = 0.0;
    }

    pub fn on_level_won(&mut self) {
        self.trigger_pulse(0.38, 0.48, 0.160);
    }

    pub fn on_rumble_test(&mut self) {
        self.trigger_pulse(0.35, 0.45, 0.120);
    }

    pub fn stop_rumble(&mut self) {
        self.pulse = None;
        self.trigger_pulse = None;
        self.leak_active = false;
        self.leak_elapsed = 0.0;
        self.last_output.rumble_low = 0;
        self.last_output.rumble_high = 0;
        self.last_output.trigger_rumble_left = 0;
        self.last_output.trigger_rumble_right = 0;
    }

    pub fn on_focus_lost(&mut self) {
        self.pulse = None;
        self.trigger_pulse = None;
        self.last_output.rumble_low = 0;
        self.last_output.rumble_high = 0;
        self.last_output.trigger_rumble_left = 0;
        self.last_output.trigger_rumble_right = 0;
        self.last_output.left_trigger = TriggerEffect::Off;
        self.last_output.right_trigger = TriggerEffect::Off;
        self.last_output.player_leds = PLAYER_LED_OFF;
        if !self.focus_dimmed {
            self.focus_dimmed = true;
            self.led_rgb = scale_rgb(self.led_rgb, 0.20);
            self.last_output.led_rgb = to_u8_rgb(self.led_rgb);
        }
    }

    pub fn update(&mut self, dt: f32, ctx: FeedbackContext) -> FeedbackOutput {
        let dt = dt.clamp(0.0, 0.05);
        self.time += dt;
        self.gate_flash = (self.gate_flash - dt).max(0.0);
        self.portal_flash = (self.portal_flash - dt).max(0.0);
        self.alarm_flash = (self.alarm_flash - dt).max(0.0);
        if ctx.window_focused {
            self.focus_dimmed = false;
        }

        if let Some(mut p) = self.pulse {
            p.remaining -= dt;
            self.pulse = (p.remaining > 0.0).then_some(p);
        }
        if let Some(mut tp) = self.trigger_pulse {
            tp.remaining -= dt;
            self.trigger_pulse = (tp.remaining > 0.0).then_some(tp);
        }

        if !ctx.has_active_leaks || ctx.screen != Screen::Playing {
            self.leak_active = false;
            self.leak_elapsed = 0.0;
        }

        let target = self.compute_target_led(&ctx);
        if dt > 0.0 {
            let fast = (self.leak_active && ctx.has_active_leaks)
                || self.gate_flash > 0.0
                || self.portal_flash > 0.0
                || self.alarm_flash > 0.0;
            let rate = if fast { 22.0 } else { 7.5 };
            let alpha = 1.0 - (-rate * dt).exp();
            self.led_rgb = lerp_rgb(self.led_rgb, target, alpha);
        }

        let (rumble_low, rumble_high) = self.compute_rumble(dt, &ctx);
        let (trigger_rumble_left, trigger_rumble_right) = self.compute_trigger_rumble(&ctx);
        let (left_trigger, right_trigger) = self.compute_triggers(&ctx);
        let player_leds = self.compute_player_leds(&ctx);
        let out = FeedbackOutput {
            led_rgb: to_u8_rgb(self.led_rgb),
            rumble_low,
            rumble_high,
            trigger_rumble_left,
            trigger_rumble_right,
            left_trigger,
            right_trigger,
            player_leds,
        };
        self.last_output = out;
        out
    }

    fn compute_triggers(&self, ctx: &FeedbackContext) -> (TriggerEffect, TriggerEffect) {
        if !ctx.rumble_enabled || !ctx.window_focused || ctx.modal_open {
            return (TriggerEffect::Off, TriggerEffect::Off);
        }
        match ctx.screen {
            Screen::Playing => {
                if ctx.fast_forward_active {
                    let vib = if ctx.has_active_leaks {
                        TriggerEffect::Vibration {
                            frequency_hz: 16,
                            amplitude: 42,
                            start_pos: 10,
                        }
                    } else {
                        TriggerEffect::Vibration {
                            frequency_hz: 24,
                            amplitude: 22,
                            start_pos: 20,
                        }
                    };
                    (TriggerEffect::Off, vib)
                } else if ctx.fast_forward_available {
                    let guard = if ctx.fast_forward_triggered {
                        TriggerEffect::Weapon {
                            start_zone: 2,
                            end_zone: 4,
                            strength: 2,
                        }
                    } else if ctx.path_complete {
                        TriggerEffect::Weapon {
                            start_zone: 2,
                            end_zone: 5,
                            strength: 4,
                        }
                    } else {
                        TriggerEffect::Weapon {
                            start_zone: 2,
                            end_zone: 6,
                            strength: 6,
                        }
                    };
                    (TriggerEffect::Off, guard)
                } else {
                    (TriggerEffect::Off, TriggerEffect::Off)
                }
            }
            Screen::Editor if ctx.editor_canvas_active => {
                let detent = TriggerEffect::Weapon {
                    start_zone: 2,
                    end_zone: 5,
                    strength: 4,
                };
                (detent, detent)
            }
            _ => (TriggerEffect::Off, TriggerEffect::Off),
        }
    }

    fn compute_player_leds(&self, ctx: &FeedbackContext) -> u8 {
        if !ctx.window_focused {
            return PLAYER_LED_OFF;
        }
        match ctx.screen {
            Screen::Playing if !ctx.modal_open => {
                if ctx.has_active_leaks {
                    if ((self.time * 6.0) as u32).is_multiple_of(2) {
                        PLAYER_LED_WINGS
                    } else {
                        PLAYER_LED_CENTER
                    }
                } else if let Some(rem) = ctx.countdown_remaining_secs
                    && rem > 0.0
                    && rem <= 3.0
                {
                    if rem > 2.0 {
                        PLAYER_LED_THREE
                    } else if rem > 1.0 {
                        PLAYER_LED_TWO
                    } else {
                        PLAYER_LED_CENTER
                    }
                } else if ctx.fast_forward_active {
                    const FLOW_CHASE: [u8; 6] = [0x01, 0x03, 0x06, 0x0C, 0x18, 0x10];
                    FLOW_CHASE[((self.time * 10.0) as usize) % FLOW_CHASE.len()]
                } else if ctx.path_complete {
                    if ((self.time * 1.6) as u32).is_multiple_of(2) {
                        PLAYER_LED_BEACON
                    } else {
                        PLAYER_LED_CENTER
                    }
                } else {
                    PLAYER_LED_CENTER
                }
            }
            Screen::Summary => match ctx.summary_trophy {
                Some(Trophy::Platinum) => PLAYER_LED_ALL,
                Some(Trophy::Gold) => PLAYER_LED_THREE,
                Some(Trophy::Silver) => PLAYER_LED_TWO,
                Some(Trophy::Bronze) => PLAYER_LED_CENTER,
                Some(Trophy::None) | None => PLAYER_LED_OFF,
            },
            Screen::Champion => {
                const CHAMP_WAVE: [u8; 6] = [0x04, 0x0E, 0x1F, 0x1B, 0x11, 0x0A];
                CHAMP_WAVE[((self.time * 4.0) as usize) % CHAMP_WAVE.len()]
            }
            _ => PLAYER_LED_CENTER,
        }
    }

    fn trigger_pulse(&mut self, low: f32, high: f32, dur: f32) {
        let strength = low.max(high);
        let replace = match self.pulse {
            None => true,
            Some(cur) => cur.remaining < 0.02 || strength >= cur.low.max(cur.high),
        };
        if replace {
            self.pulse = Some(RumblePulse {
                low,
                high,
                remaining: dur,
            });
        }
    }

    fn trigger_impulse(&mut self, left: f32, right: f32, dur: f32) {
        let next = match self.trigger_pulse {
            None => TriggerRumblePulse {
                left,
                right,
                remaining: dur,
            },
            Some(cur) => TriggerRumblePulse {
                left: cur.left.max(left),
                right: cur.right.max(right),
                remaining: cur.remaining.max(dur),
            },
        };
        self.trigger_pulse = Some(next);
    }

    fn compute_trigger_rumble(&mut self, ctx: &FeedbackContext) -> (u16, u16) {
        if !ctx.rumble_enabled
            || !ctx.window_focused
            || ctx.modal_open
            || ctx.screen == Screen::Paused
        {
            self.trigger_pulse = None;
            return (0, 0);
        }

        let mut cont_l = 0.0_f32;
        let mut cont_r = 0.0_f32;
        if ctx.screen == Screen::Playing {
            if ctx.fast_forward_active {
                if ctx.has_active_leaks {
                    let wave = (self.time * 18.0).sin() * 0.5 + 0.5;
                    cont_l = 0.18 + 0.12 * (1.0 - wave);
                    cont_r = 0.44 + 0.24 * wave;
                } else {
                    cont_r = (0.26 + 0.04 * (self.time * 20.0).sin()).clamp(0.0, 1.0);
                }
            } else {
                if ctx.fast_forward_available && ctx.right_trigger_depth >= 0.08 {
                    let pull =
                        ((ctx.right_trigger_depth - 0.08) / (TRIGGER_PRESS - 0.08)).clamp(0.0, 1.0);
                    cont_r = if ctx.fast_forward_triggered {
                        0.12 + 0.12 * pull
                    } else if ctx.path_complete {
                        0.14 + 0.18 * pull
                    } else {
                        let pulse_mod = 0.75 + 0.25 * (self.time * 28.0).sin();
                        (0.16 + 0.32 * pull) * pulse_mod
                    };
                }
                if self.leak_active && ctx.has_active_leaks && self.leak_elapsed <= 2.5 {
                    let decay = (1.0 - self.leak_elapsed / 2.5).clamp(0.0, 1.0);
                    cont_l = cont_l.max(0.20 * decay);
                    cont_r = cont_r.max(0.34 * decay);
                }
            }
        }

        let (pulse_l, pulse_r) = self
            .trigger_pulse
            .map(|tp| (tp.left, tp.right))
            .unwrap_or((0.0, 0.0));
        let left = cont_l.max(pulse_l).clamp(0.0, 1.0);
        let right = cont_r.max(pulse_r).clamp(0.0, 1.0);
        (
            (left * u16::MAX as f32).round() as u16,
            (right * u16::MAX as f32).round() as u16,
        )
    }

    fn compute_target_led(&self, ctx: &FeedbackContext) -> (f32, f32, f32) {
        let mut target = match ctx.screen {
            Screen::Splash | Screen::Title | Screen::CustomHub | Screen::Editor => DEFAULT_LED_RGB,
            Screen::Playing | Screen::MatchPlaying | Screen::Paused => match ctx.liquid_color {
                Some(GameColor::Blue) => (26.0, 140.0, 255.0),
                Some(GameColor::Green) => (24.0, 232.0, 32.0),
                Some(GameColor::Violet) => (158.0, 40.0, 232.0),
                Some(other) => {
                    let (r, g, b) = other.rgb();
                    (r as f32, g as f32, b as f32)
                }
                None => DEFAULT_LED_RGB,
            },
            Screen::Summary => match ctx.summary_trophy {
                Some(Trophy::Platinum) => (96.0, 224.0, 255.0),
                Some(Trophy::Gold) => (255.0, 184.0, 0.0),
                Some(Trophy::Silver) => (168.0, 192.0, 216.0),
                Some(Trophy::Bronze) => (204.0, 102.0, 24.0),
                Some(Trophy::None) | None => (40.0, 96.0, 160.0),
            },
            Screen::Champion => {
                let w = 0.5 + 0.5 * (self.time * 2.2).sin();
                if ctx.champion_ultralux {
                    lerp_rgb((96.0, 232.0, 255.0), (255.0, 244.0, 180.0), w)
                } else {
                    lerp_rgb((64.0, 216.0, 255.0), (255.0, 200.0, 32.0), w)
                }
            }
        };

        if ctx.screen == Screen::Playing {
            if self.leak_active && ctx.has_active_leaks {
                let pulse = 0.5 + 0.5 * (self.leak_elapsed * 22.0).sin();
                target = lerp_rgb((144.0, 5.0, 5.0), (255.0, 16.0, 8.0), pulse);
            } else {
                if ctx.countdown_urgent {
                    let base = if ctx.countdown_warning_red {
                        0.80
                    } else {
                        0.20
                    };
                    let warn = (self.alarm_flash / 0.25).clamp(0.0, 1.0).max(base);
                    target = lerp_rgb(target, (255.0, 40.0, 8.0), warn);
                }
                if self.portal_flash > 0.0 {
                    let t = (self.portal_flash / 0.30).clamp(0.0, 1.0);
                    target = lerp_rgb(target, (255.0, 216.0, 16.0), t);
                }
                if self.gate_flash > 0.0 {
                    let t = (self.gate_flash / 0.40).clamp(0.0, 1.0);
                    let gate_col = if ctx.liquid_color == Some(GameColor::Violet) {
                        (32.0, 255.0, 128.0)
                    } else {
                        (200.0, 32.0, 255.0)
                    };
                    target = lerp_rgb(target, gate_col, t);
                }
            }
        }

        if !ctx.window_focused {
            target = scale_rgb(target, 0.20);
        } else if ctx.screen == Screen::Paused {
            target = scale_rgb(target, 0.35);
        }
        target
    }

    fn compute_rumble(&mut self, dt: f32, ctx: &FeedbackContext) -> (u16, u16) {
        if !ctx.rumble_enabled {
            self.pulse = None;
            return (0, 0);
        }
        if !ctx.window_focused || ctx.screen == Screen::Paused {
            return (0, 0);
        }

        let (leak_lo, leak_hi) = if self.leak_active && ctx.has_active_leaks {
            self.leak_elapsed += dt;
            if self.leak_elapsed <= 0.25 {
                (0.92, 0.78)
            } else if self.leak_elapsed <= 4.50 {
                let t = ((self.leak_elapsed - 0.25) / 4.25).clamp(0.0, 1.0);
                let flutter = (self.leak_elapsed * 24.0).sin() * 0.05;
                let lo = (0.42 * (1.0 - t) + 0.08 * t + flutter * 0.5).clamp(0.0, 1.0);
                let hi = (0.58 * (1.0 - t) + 0.16 * t + flutter).clamp(0.0, 1.0);
                (lo, hi)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        let (pulse_lo, pulse_hi) = self.pulse.map(|p| (p.low, p.high)).unwrap_or((0.0, 0.0));
        let lo = leak_lo.max(pulse_lo).clamp(0.0, 1.0);
        let hi = leak_hi.max(pulse_hi).clamp(0.0, 1.0);
        (
            (lo * u16::MAX as f32).round() as u16,
            (hi * u16::MAX as f32).round() as u16,
        )
    }
}

fn lerp_rgb(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn scale_rgb(c: (f32, f32, f32), factor: f32) -> (f32, f32, f32) {
    (c.0 * factor, c.1 * factor, c.2 * factor)
}

fn to_u8_rgb(c: (f32, f32, f32)) -> (u8, u8, u8) {
    (
        c.0.round().clamp(0.0, 255.0) as u8,
        c.1.round().clamp(0.0, 255.0) as u8,
        c.2.round().clamp(0.0, 255.0) as u8,
    )
}

#[derive(Debug, Clone, Default)]
struct PadOutputTracker {
    last_led: Option<(u8, u8, u8)>,
    led_elapsed: f32,
    last_rumble: (u16, u16),
    rumble_elapsed: f32,
    last_trigger_rumble: (u16, u16),
    trigger_rumble_elapsed: f32,
    last_left_trigger: Option<TriggerEffect>,
    last_right_trigger: Option<TriggerEffect>,
    last_player_leds: Option<u8>,
    player_led_elapsed: f32,
    last_speaker_routed: Option<bool>,
}

fn next_motor_rumble_update(
    last: &mut (u16, u16),
    elapsed: &mut f32,
    dt: f32,
    low: u16,
    high: u16,
) -> Option<(u16, u16, u32)> {
    if low == 0 && high == 0 {
        if *last != (0, 0) {
            *last = (0, 0);
            *elapsed = 0.0;
            return Some((0, 0, 0));
        }
        return None;
    }
    *elapsed += dt.max(0.0);
    if *last == (0, 0)
        || low.abs_diff(last.0) >= RUMBLE_CHANGE_THRESHOLD
        || high.abs_diff(last.1) >= RUMBLE_CHANGE_THRESHOLD
        || *elapsed >= RUMBLE_REFRESH_INTERVAL_SECS
    {
        *last = (low, high);
        *elapsed = 0.0;
        return Some((low, high, RUMBLE_SAFETY_TIMEOUT_MS));
    }
    None
}

impl PadOutputTracker {
    fn next_led_update(&mut self, dt: f32, target: (u8, u8, u8)) -> Option<(u8, u8, u8)> {
        if self.last_led.is_none() {
            self.last_led = Some(target);
            self.led_elapsed = 0.0;
            return Some(target);
        }
        self.led_elapsed += dt.max(0.0);
        if self.led_elapsed >= LED_UPDATE_INTERVAL_SECS && self.last_led != Some(target) {
            self.last_led = Some(target);
            self.led_elapsed = 0.0;
            return Some(target);
        }
        None
    }

    fn next_rumble_update(&mut self, dt: f32, low: u16, high: u16) -> Option<(u16, u16, u32)> {
        next_motor_rumble_update(
            &mut self.last_rumble,
            &mut self.rumble_elapsed,
            dt,
            low,
            high,
        )
    }

    fn next_trigger_rumble_update(
        &mut self,
        dt: f32,
        left: u16,
        right: u16,
    ) -> Option<(u16, u16, u32)> {
        next_motor_rumble_update(
            &mut self.last_trigger_rumble,
            &mut self.trigger_rumble_elapsed,
            dt,
            left,
            right,
        )
    }

    fn next_ds5_effect_update(
        &mut self,
        dt: f32,
        left: TriggerEffect,
        right: TriggerEffect,
        player_leds: u8,
        want_speaker_route: bool,
    ) -> Option<Ds5EffectsState> {
        let player_leds = player_leds & PLAYER_LED_ALL;
        self.player_led_elapsed += dt.max(0.0);

        let send_left = (self.last_left_trigger != Some(left)).then_some(left);
        let send_right = (self.last_right_trigger != Some(right)).then_some(right);
        let send_speaker = if want_speaker_route && self.last_speaker_routed != Some(true) {
            Some(true)
        } else if !want_speaker_route && self.last_speaker_routed == Some(true) {
            Some(false)
        } else {
            None
        };
        let immediate = send_left.is_some() || send_right.is_some() || send_speaker.is_some();
        let led_changed = self.last_player_leds != Some(player_leds);

        let send_leds = if self.last_player_leds.is_none()
            || (led_changed
                && (immediate || self.player_led_elapsed >= DS5_PLAYER_LED_INTERVAL_SECS))
            || self.player_led_elapsed >= DS5_PLAYER_LED_REFRESH_SECS
        {
            Some(player_leds)
        } else {
            None
        };

        if let Some(lt) = send_left {
            self.last_left_trigger = Some(lt);
        }
        if let Some(rt) = send_right {
            self.last_right_trigger = Some(rt);
        }
        if let Some(sr) = send_speaker {
            self.last_speaker_routed = Some(sr);
        }
        if let Some(mask) = send_leds {
            self.last_player_leds = Some(mask);
            self.player_led_elapsed = 0.0;
        }
        Ds5EffectsState::from_delta(send_left, send_right, send_leds, send_speaker)
    }

    fn was_speaker_routed(&self) -> bool {
        self.last_speaker_routed == Some(true)
    }

    fn reset_rumble(&mut self) {
        self.last_rumble = (0, 0);
        self.rumble_elapsed = 0.0;
        self.last_trigger_rumble = (0, 0);
        self.trigger_rumble_elapsed = 0.0;
    }
}

struct DualSenseAudioOut {
    physical_id: SDL_AudioDeviceID,
    logical_id: SDL_AudioDeviceID,
    out_channels: u16,
    out_freq: u32,
    streams: Vec<*mut SDL_AudioStream>,
}

impl DualSenseAudioOut {
    fn open(physical_id: SDL_AudioDeviceID) -> Option<Self> {
        let mut dev_spec = SDL_AudioSpec::default();
        // SAFETY: `physical_id` comes from `SDL_GetAudioPlaybackDevices` and `dev_spec` is valid out-param storage.
        let ok =
            unsafe { SDL_GetAudioDeviceFormat(physical_id, &mut dev_spec, std::ptr::null_mut()) };
        let (out_channels, out_freq) = if ok {
            (
                (dev_spec.channels.max(1) as u16).clamp(1, 8),
                dev_spec.freq.max(22050) as u32,
            )
        } else {
            (2, 48000)
        };
        let want_spec = SDL_AudioSpec {
            format: SDL_AUDIO_F32,
            channels: out_channels as core::ffi::c_int,
            freq: out_freq as core::ffi::c_int,
        };
        // SAFETY: Opening a valid physical playback device with explicit f32 spec returns 0 on failure.
        let logical_id = unsafe { SDL_OpenAudioDevice(physical_id, &want_spec) };
        if logical_id.0 == 0 {
            return None;
        }
        // SAFETY: `logical_id` is a valid opened logical audio device handle.
        unsafe {
            SDL_ResumeAudioDevice(logical_id);
        }
        Some(Self {
            physical_id,
            logical_id,
            out_channels,
            out_freq,
            streams: Vec::new(),
        })
    }

    fn reap_finished_streams(&mut self) {
        self.streams.retain(|&stream| {
            // SAFETY: Every pointer in `self.streams` was created via `SDL_CreateAudioStream`.
            let queued = unsafe { SDL_GetAudioStreamQueued(stream) };
            if queued <= 0 {
                unsafe {
                    SDL_DestroyAudioStream(stream);
                }
                false
            } else {
                true
            }
        });
    }

    fn play_pcm(&mut self, pcm: &DecodedPcm, vol: f32) {
        self.reap_finished_streams();
        while self.streams.len() >= MAX_DUALSENSE_SPEAKER_STREAMS {
            let old = self.streams.remove(0);
            // SAFETY: `old` is a live `SDL_AudioStream` owned by `self.streams`.
            unsafe {
                SDL_DestroyAudioStream(old);
            }
        }
        let formatted = format_pcm_for_dualsense(pcm, self.out_channels, vol);
        if formatted.is_empty() {
            return;
        }
        let src_spec = SDL_AudioSpec {
            format: SDL_AUDIO_F32,
            channels: self.out_channels as core::ffi::c_int,
            freq: pcm.sample_rate.max(8000) as core::ffi::c_int,
        };
        let dst_spec = SDL_AudioSpec {
            format: SDL_AUDIO_F32,
            channels: self.out_channels as core::ffi::c_int,
            freq: self.out_freq as core::ffi::c_int,
        };
        // SAFETY: Both specs are valid initialized structs; failure returns null cleanly.
        let stream = unsafe { SDL_CreateAudioStream(&src_spec, &dst_spec) };
        if stream.is_null() {
            return;
        }
        let byte_len = std::mem::size_of_val(formatted.as_slice()) as core::ffi::c_int;
        // SAFETY: `stream` and `formatted` live for the call; `SDL_BindAudioStream` attaches to our open logical device.
        let ok = unsafe {
            SDL_PutAudioStreamData(stream, formatted.as_ptr().cast(), byte_len)
                && SDL_FlushAudioStream(stream)
                && SDL_BindAudioStream(self.logical_id, stream)
        };
        if ok {
            self.streams.push(stream);
        } else {
            unsafe {
                SDL_DestroyAudioStream(stream);
            }
        }
    }
}

impl Drop for DualSenseAudioOut {
    fn drop(&mut self) {
        for stream in self.streams.drain(..) {
            // SAFETY: Destroying a stream unbinds it automatically from `self.logical_id`.
            unsafe {
                SDL_DestroyAudioStream(stream);
            }
        }
        // SAFETY: `self.logical_id` was opened via `SDL_OpenAudioDevice` and is closed once.
        unsafe {
            SDL_CloseAudioDevice(self.logical_id);
        }
    }
}

struct ConnectedPad {
    id: SDL_JoystickID,
    raw: *mut SDL_Gamepad,
    is_dualsense: bool,
    has_triggers: bool,
    has_trigger_rumble: bool,
    tracker: PadOutputTracker,
}

pub struct SdlGamepadHost {
    pads: Vec<ConnectedPad>,
    input: GamepadInputTracker,
    last_trigger_depths: (f32, f32),
    audio_inited: bool,
    speaker_enabled: bool,
    speaker: Option<DualSenseAudioOut>,
    pcm_cache: HashMap<String, DecodedPcm>,
}

impl SdlGamepadHost {
    pub fn try_init() -> Option<Self> {
        // SAFETY: Setting hints and initializing SDL gamepad + audio subsystems (never video)
        // does not touch winit's display connection and degrades cleanly if SDL init fails.
        let audio_inited = unsafe {
            SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            SDL_SetHint(SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"1".as_ptr());
            SDL_SetHint(SDL_HINT_JOYSTICK_HIDAPI_PS5_PLAYER_LED, c"0".as_ptr());
            if !SDL_InitSubSystem(SDL_INIT_GAMEPAD) {
                return None;
            }
            SDL_InitSubSystem(SDL_INIT_AUDIO)
        };
        let mut host = Self {
            pads: Vec::new(),
            input: GamepadInputTracker::default(),
            last_trigger_depths: (0.0, 0.0),
            audio_inited,
            speaker_enabled: true,
            speaker: None,
            pcm_cache: HashMap::new(),
        };
        host.open_existing_gamepads();
        host.refresh_dualsense_speaker();
        Some(host)
    }

    pub fn reset_input(&mut self) {
        self.input.reset();
        self.last_trigger_depths = (0.0, 0.0);
    }

    pub fn trigger_depths(&self) -> (f32, f32) {
        self.last_trigger_depths
    }

    pub fn poll_input(&mut self, dt: f32, focused: bool) -> Vec<GamepadEvent> {
        self.poll_events();
        if !focused || self.pads.is_empty() {
            self.input.reset();
            self.last_trigger_depths = (0.0, 0.0);
            return Vec::new();
        }
        let mut snap = GamepadRawSnapshot::default();
        let mut best_stick_mag = 0.0_f32;
        for pad in &self.pads {
            // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle owned by `self.pads`.
            unsafe {
                snap.dpad_up |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_DPAD_UP);
                snap.dpad_down |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_DPAD_DOWN);
                snap.dpad_left |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_DPAD_LEFT);
                snap.dpad_right |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_DPAD_RIGHT);
                snap.south |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_SOUTH);
                snap.east |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_EAST);
                snap.west |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_WEST);
                snap.north |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_NORTH);
                snap.left_shoulder |=
                    SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_LEFT_SHOULDER);
                snap.right_shoulder |=
                    SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER);
                snap.start |= SDL_GetGamepadButton(pad.raw, SDL_GAMEPAD_BUTTON_START);

                let lx = (SDL_GetGamepadAxis(pad.raw, SDL_GAMEPAD_AXIS_LEFTX) as f32 / 32767.0)
                    .clamp(-1.0, 1.0);
                let ly = (SDL_GetGamepadAxis(pad.raw, SDL_GAMEPAD_AXIS_LEFTY) as f32 / 32767.0)
                    .clamp(-1.0, 1.0);
                let mag = lx.hypot(ly);
                if mag > best_stick_mag {
                    best_stick_mag = mag;
                    snap.left_x = lx;
                    snap.left_y = ly;
                }
                let lt = (SDL_GetGamepadAxis(pad.raw, SDL_GAMEPAD_AXIS_LEFT_TRIGGER).max(0) as f32
                    / 32767.0)
                    .clamp(0.0, 1.0);
                snap.left_trigger = snap.left_trigger.max(lt);
                let rt = (SDL_GetGamepadAxis(pad.raw, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER).max(0)
                    as f32
                    / 32767.0)
                    .clamp(0.0, 1.0);
                snap.right_trigger = snap.right_trigger.max(rt);
            }
        }
        self.last_trigger_depths = (snap.left_trigger, snap.right_trigger);
        self.input.update(dt, snap)
    }

    fn poll_events(&mut self) {
        let mut refresh_audio = false;
        let mut ev = std::mem::MaybeUninit::<SDL_Event>::zeroed();
        // SAFETY: `SDL_PollEvent` writes an initialized `SDL_Event` when returning `true`.
        while unsafe { SDL_PollEvent(ev.as_mut_ptr()) } {
            let ev = unsafe { ev.assume_init() };
            let ev_type = unsafe { ev.r#type };
            if ev_type == SDL_EVENT_GAMEPAD_ADDED.0 {
                let id = unsafe { ev.gdevice.which };
                self.open_pad(id);
                refresh_audio = true;
            } else if ev_type == SDL_EVENT_GAMEPAD_REMOVED.0 {
                let id = unsafe { ev.gdevice.which };
                self.close_pad(id);
                refresh_audio = true;
            } else if ev_type == SDL_EVENT_AUDIO_DEVICE_ADDED.0
                || ev_type == SDL_EVENT_AUDIO_DEVICE_REMOVED.0
            {
                refresh_audio = true;
            }
        }
        if refresh_audio {
            self.refresh_dualsense_speaker();
        }
    }

    fn has_dualsense_pad(&self) -> bool {
        self.pads.iter().any(|p| p.is_dualsense)
    }

    pub fn has_connected_pad(&self) -> bool {
        !self.pads.is_empty()
    }

    pub fn has_triggers(&self) -> bool {
        self.pads.iter().any(|p| p.has_triggers)
    }

    pub fn set_speaker_enabled(&mut self, enabled: bool) {
        if self.speaker_enabled != enabled {
            self.speaker_enabled = enabled;
            self.refresh_dualsense_speaker();
        }
    }

    pub fn has_dualsense_speaker(&self) -> bool {
        self.speaker_enabled && self.speaker.is_some() && self.has_dualsense_pad()
    }

    fn refresh_dualsense_speaker(&mut self) {
        if !self.audio_inited || !self.speaker_enabled || !self.has_dualsense_pad() {
            self.speaker = None;
            return;
        }
        let mut count: core::ffi::c_int = 0;
        // SAFETY: `SDL_GetAudioPlaybackDevices` returns an SDL-allocated array freed below via `SDL_free`.
        let devs_ptr = unsafe { SDL_GetAudioPlaybackDevices(&mut count) };
        if devs_ptr.is_null() {
            self.speaker = None;
            return;
        }
        let mut best: Option<(u8, SDL_AudioDeviceID)> = None;
        if count > 0 {
            // SAFETY: `devs_ptr` holds `count` valid playback device IDs.
            let devs = unsafe { std::slice::from_raw_parts(devs_ptr, count as usize) };
            for &dev_id in devs {
                // SAFETY: `SDL_GetAudioDeviceName` returns a borrowed NUL-terminated UTF-8 string or null.
                let name_ptr = unsafe { SDL_GetAudioDeviceName(dev_id) };
                if name_ptr.is_null() {
                    continue;
                }
                let name = unsafe { CStr::from_ptr(name_ptr) }.to_string_lossy();
                if let Some(score) = dualsense_audio_device_score(&name)
                    && best.is_none_or(|(b, _)| score > b)
                {
                    best = Some((score, dev_id));
                }
            }
        }
        // SAFETY: `devs_ptr` was allocated by `SDL_GetAudioPlaybackDevices`.
        unsafe {
            SDL_free(devs_ptr.cast());
        }

        let Some((_, best_id)) = best else {
            self.speaker = None;
            return;
        };
        if self
            .speaker
            .as_ref()
            .is_some_and(|cur| cur.physical_id == best_id)
        {
            return;
        }
        self.speaker = DualSenseAudioOut::open(best_id);
    }

    pub fn play_controller_sfx(
        &mut self,
        sounds: &HashMap<String, Vec<u8>>,
        events: &[(String, f32)],
    ) {
        if events.is_empty() || !self.has_dualsense_speaker() {
            return;
        }
        let Some(speaker) = &mut self.speaker else {
            return;
        };
        for (name, vol) in events {
            if !self.pcm_cache.contains_key(name)
                && let Some(bytes) = sounds.get(name)
                && let Some(pcm) = decode_sound_pcm(bytes)
            {
                self.pcm_cache.insert(name.clone(), pcm);
            }
            if let Some(pcm) = self.pcm_cache.get(name) {
                speaker.play_pcm(pcm, *vol);
            }
        }
    }

    fn send_ds5_effect(raw: *mut SDL_Gamepad, state: &Ds5EffectsState) {
        // SAFETY: `raw` is a valid opened `SDL_Gamepad` handle and `state` is a valid 47-byte `DS5EffectsState_t`.
        unsafe {
            SDL_SendGamepadEffect(
                raw,
                (state as *const Ds5EffectsState).cast(),
                std::mem::size_of::<Ds5EffectsState>() as core::ffi::c_int,
            );
        }
    }

    pub fn apply_feedback(&mut self, dt: f32, out: FeedbackOutput) {
        if let Some(speaker) = &mut self.speaker {
            speaker.reap_finished_streams();
        }
        let want_speaker_route = self.has_dualsense_speaker();
        for pad in &mut self.pads {
            if let Some((r, g, b)) = pad.tracker.next_led_update(dt, out.led_rgb) {
                // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle owned by `self.pads`.
                unsafe {
                    SDL_SetGamepadLED(pad.raw, r, g, b);
                }
            }
            if let Some((lo, hi, ms)) =
                pad.tracker
                    .next_rumble_update(dt, out.rumble_low, out.rumble_high)
            {
                // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle owned by `self.pads`.
                unsafe {
                    SDL_RumbleGamepad(pad.raw, lo, hi, ms);
                }
            }
            if pad.has_trigger_rumble
                && !pad.is_dualsense
                && let Some((lt, rt, ms)) = pad.tracker.next_trigger_rumble_update(
                    dt,
                    out.trigger_rumble_left,
                    out.trigger_rumble_right,
                )
            {
                // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle with trigger rumble support.
                unsafe {
                    SDL_RumbleGamepadTriggers(pad.raw, lt, rt, ms);
                }
            }
            if pad.is_dualsense
                && let Some(state) = pad.tracker.next_ds5_effect_update(
                    dt,
                    out.left_trigger,
                    out.right_trigger,
                    out.player_leds,
                    want_speaker_route,
                )
            {
                Self::send_ds5_effect(pad.raw, &state);
            }
        }
    }

    pub fn stop_all_rumble(&mut self) {
        for pad in &mut self.pads {
            // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle owned by `self.pads`.
            unsafe {
                SDL_RumbleGamepad(pad.raw, 0, 0, 0);
                if pad.has_trigger_rumble && !pad.is_dualsense {
                    SDL_RumbleGamepadTriggers(pad.raw, 0, 0, 0);
                }
            }
            pad.tracker.reset_rumble();
        }
    }

    fn open_existing_gamepads(&mut self) {
        let mut count: core::ffi::c_int = 0;
        // SAFETY: `SDL_GetGamepads` returns a freshly SDL-allocated array (or null) of length `count`.
        let ids_ptr = unsafe { SDL_GetGamepads(&mut count) };
        if ids_ptr.is_null() {
            return;
        }
        if count > 0 {
            // SAFETY: `ids_ptr` points to `count` valid `SDL_JoystickID` items allocated by SDL.
            let ids = unsafe { std::slice::from_raw_parts(ids_ptr, count as usize) };
            for &id in ids {
                self.open_pad(id);
            }
        }
        // SAFETY: `ids_ptr` was allocated by `SDL_GetGamepads` and must be freed via `SDL_free`.
        unsafe {
            SDL_free(ids_ptr.cast());
        }
    }

    fn open_pad(&mut self, id: SDL_JoystickID) {
        if self.pads.iter().any(|p| p.id == id) {
            return;
        }
        // SAFETY: `SDL_OpenGamepad` returns null if `id` cannot be opened as a gamepad.
        let raw = unsafe { SDL_OpenGamepad(id) };
        if raw.is_null() {
            return;
        }
        // SAFETY: `raw` is a valid non-null `SDL_Gamepad` handle opened above.
        let is_dualsense = unsafe { SDL_GetRealGamepadType(raw) == SDL_GAMEPAD_TYPE_PS5 };
        // SAFETY: `raw` is a valid non-null `SDL_Gamepad` handle opened above.
        let has_triggers = unsafe { SDL_GamepadHasAxis(raw, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) };
        // SAFETY: `raw` is a valid opened `SDL_Gamepad` handle; property query safely returns 0/false on absence.
        let props = unsafe { SDL_GetGamepadProperties(raw) };
        let has_trigger_rumble = props.0 != 0
            && unsafe {
                SDL_GetBooleanProperty(props, SDL_PROP_GAMEPAD_CAP_TRIGGER_RUMBLE_BOOLEAN, false)
            };
        self.pads.push(ConnectedPad {
            id,
            raw,
            is_dualsense,
            has_triggers,
            has_trigger_rumble,
            tracker: PadOutputTracker::default(),
        });
    }

    fn close_pad(&mut self, id: SDL_JoystickID) {
        if let Some(idx) = self.pads.iter().position(|p| p.id == id) {
            let pad = self.pads.swap_remove(idx);
            // SAFETY: `pad.raw` was opened via `SDL_OpenGamepad` and is closed once here.
            unsafe {
                SDL_CloseGamepad(pad.raw);
            }
        }
    }
}

impl Drop for SdlGamepadHost {
    fn drop(&mut self) {
        self.speaker = None;
        self.stop_all_rumble();
        for pad in self.pads.drain(..) {
            if pad.is_dualsense
                && let Some(reset) = Ds5EffectsState::from_delta(
                    Some(TriggerEffect::Off),
                    Some(TriggerEffect::Off),
                    Some(PLAYER_LED_CENTER),
                    pad.tracker.was_speaker_routed().then_some(false),
                )
            {
                Self::send_ds5_effect(pad.raw, &reset);
            }
            // SAFETY: Every handle in `self.pads` was opened via `SDL_OpenGamepad`.
            unsafe {
                SDL_CloseGamepad(pad.raw);
            }
        }
        // SAFETY: Matches the `SDL_InitSubSystem` calls in `try_init`.
        unsafe {
            if self.audio_inited {
                SDL_QuitSubSystem(SDL_INIT_AUDIO);
            }
            SDL_QuitSubSystem(SDL_INIT_GAMEPAD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetBundle;
    use crate::game::scoring::calculate_score;
    use crate::game::types::{PieceShape, PieceType, TileDef, TutorialMsg};
    use crate::game::{Difficulty, LevelDef, LevelSim, MatchSim, Side};
    use crate::render::canvas::DrawCmd;
    use crate::render::{BoardLayout, Canvas};
    use crate::save::AppConfig;
    use crate::tests::{asset_file_if_present, test_gpu};
    use crate::ui::modals::{
        OPTIONS_SLIDER_X, build_modal_buttons, options_layout, options_layout_for,
    };
    use crate::ui::widgets::UiAction;
    use crate::ui::{GameApp, InputMode, Screen};

    fn base_ctx(screen: Screen) -> FeedbackContext {
        FeedbackContext {
            screen,
            window_focused: true,
            rumble_enabled: true,
            modal_open: false,
            liquid_color: None,
            countdown_warning_red: false,
            countdown_urgent: false,
            countdown_remaining_secs: None,
            path_complete: false,
            fast_forward_available: false,
            fast_forward_active: false,
            fast_forward_triggered: false,
            right_trigger_depth: 0.0,
            editor_canvas_active: false,
            has_active_leaks: false,
            summary_trophy: None,
            champion_ultralux: false,
        }
    }

    fn step_feedback(
        fb: &mut GamepadFeedback,
        ctx: FeedbackContext,
        steps: usize,
        dt: f32,
    ) -> FeedbackOutput {
        let mut out = fb.current_output();
        for _ in 0..steps {
            out = fb.update(dt, ctx);
        }
        out
    }

    #[test]
    fn lightbar_tracks_screens_liquids_trophies_and_flashes() {
        let mut fb = GamepadFeedback::new();

        // Title / Menu -> calm Aqualux cyan-blue.
        let title_out = step_feedback(&mut fb, base_ctx(Screen::Title), 30, 0.05);
        assert_eq!(title_out.led_rgb, (20, 136, 255));
        assert_eq!(title_out.rumble_low, 0);
        assert_eq!(title_out.rumble_high, 0);

        // Playing Green liquid -> green-dominant LED.
        let mut play_ctx = base_ctx(Screen::Playing);
        play_ctx.liquid_color = Some(GameColor::Green);
        let green_out = step_feedback(&mut fb, play_ctx, 30, 0.05);
        assert!(green_out.led_rgb.1 > 200 && green_out.led_rgb.0 < 40 && green_out.led_rgb.2 < 50);

        // Playing Violet liquid + Gate activation flash -> distinct emerald flash, then settles back to violet.
        play_ctx.liquid_color = Some(GameColor::Violet);
        let violet_out = step_feedback(&mut fb, play_ctx, 30, 0.05);
        assert!(
            violet_out.led_rgb.0 > 130 && violet_out.led_rgb.2 > 200 && violet_out.led_rgb.1 < 60
        );
        fb.on_gate_triggered();
        let gate_flash_out = step_feedback(&mut fb, play_ctx, 2, 0.03);
        assert!(
            gate_flash_out.led_rgb.1 > 140,
            "gate flash on violet should shine emerald: {:?}",
            gate_flash_out.led_rgb
        );
        let settled_violet = step_feedback(&mut fb, play_ctx, 30, 0.05);
        assert!(settled_violet.led_rgb.2 > settled_violet.led_rgb.1 + 120);

        // Playing Blue liquid + Gate flash (violet) & Portal flash (gold) & Urgent alarm (red-orange).
        play_ctx.liquid_color = Some(GameColor::Blue);
        let _ = step_feedback(&mut fb, play_ctx, 30, 0.05);
        fb.on_portal_entered();
        let portal_out = step_feedback(&mut fb, play_ctx, 2, 0.03);
        assert!(portal_out.led_rgb.0 > 140 && portal_out.led_rgb.1 > 140);

        play_ctx.countdown_urgent = true;
        play_ctx.countdown_warning_red = true;
        fb.on_alarm_pulse();
        let warn_out = step_feedback(&mut fb, play_ctx, 4, 0.04);
        assert!(warn_out.led_rgb.0 > warn_out.led_rgb.2);

        // Leak active -> vivid red pulse; clears when leaks stop.
        play_ctx.countdown_urgent = false;
        play_ctx.has_active_leaks = true;
        fb.on_leak_erupt();
        let leak_out = step_feedback(&mut fb, play_ctx, 5, 0.03);
        assert!(leak_out.led_rgb.0 > 130 && leak_out.led_rgb.1 < 40 && leak_out.led_rgb.2 < 40);

        // Summary trophy colors.
        let mut sum_ctx = base_ctx(Screen::Summary);
        sum_ctx.summary_trophy = Some(Trophy::Platinum);
        let plat = step_feedback(&mut fb, sum_ctx, 30, 0.05);
        assert!(plat.led_rgb.2 > 220 && plat.led_rgb.1 > 190);

        sum_ctx.summary_trophy = Some(Trophy::Gold);
        let gold = step_feedback(&mut fb, sum_ctx, 30, 0.05);
        assert!(gold.led_rgb.0 > 220 && gold.led_rgb.1 > 150 && gold.led_rgb.2 < 30);

        sum_ctx.summary_trophy = Some(Trophy::Silver);
        let silver = step_feedback(&mut fb, sum_ctx, 30, 0.05);
        assert!(silver.led_rgb.2 > silver.led_rgb.0 && silver.led_rgb.0 > 140);

        sum_ctx.summary_trophy = Some(Trophy::Bronze);
        let bronze = step_feedback(&mut fb, sum_ctx, 30, 0.05);
        assert!(bronze.led_rgb.0 > bronze.led_rgb.1 && bronze.led_rgb.1 > bronze.led_rgb.2);

        // Champion & Paused/Unfocused dimming.
        let champ = step_feedback(&mut fb, base_ctx(Screen::Champion), 10, 0.05);
        assert!(champ.led_rgb.0 > 40 || champ.led_rgb.1 > 100 || champ.led_rgb.2 > 100);

        let mut paused_ctx = base_ctx(Screen::Paused);
        paused_ctx.liquid_color = Some(GameColor::Blue);
        let paused = step_feedback(&mut fb, paused_ctx, 30, 0.05);
        assert!(paused.led_rgb.2 < 110);

        let mut unfocused_ctx = base_ctx(Screen::Playing);
        unfocused_ctx.liquid_color = Some(GameColor::Blue);
        unfocused_ctx.window_focused = false;
        let unfocused = step_feedback(&mut fb, unfocused_ctx, 30, 0.05);
        assert!(unfocused.led_rgb.2 < 70);
    }

    #[test]
    fn rumble_envelopes_and_safety_cutoffs() {
        let mut fb = GamepadFeedback::new();
        let mut ctx = base_ctx(Screen::Playing);
        ctx.has_active_leaks = true;

        // Leak initial burst (0..0.25s) -> strong impact rumble.
        fb.on_leak_erupt();
        let burst = fb.update(0.05, ctx);
        assert!(burst.rumble_low > 50000 && burst.rumble_high > 45000);

        // Decaying pour (around 1.5s) -> softer than initial burst, still active.
        let mid_pour = step_feedback(&mut fb, ctx, 30, 0.05);
        assert!(mid_pour.rumble_high > 0 && mid_pour.rumble_low < burst.rumble_low);

        // Auto-stops cleanly after 4.5s even if leak particles linger.
        let expired = step_feedback(&mut fb, ctx, 70, 0.05);
        assert_eq!((expired.rumble_low, expired.rumble_high), (0, 0));

        // Tactile one-shots fire and return to zero after their short duration.
        ctx.has_active_leaks = false;
        for trigger in [
            GamepadFeedback::on_pipe_rotated,
            GamepadFeedback::on_pipes_swapped,
            GamepadFeedback::on_gate_triggered,
            GamepadFeedback::on_portal_entered,
            GamepadFeedback::on_alarm_pulse,
            GamepadFeedback::on_level_won,
            GamepadFeedback::on_rumble_test,
        ] {
            trigger(&mut fb);
            let active = fb.update(0.01, ctx);
            assert!(active.rumble_low > 0 || active.rumble_high > 0);
            let after = step_feedback(&mut fb, ctx, 6, 0.04);
            assert_eq!((after.rumble_low, after.rumble_high), (0, 0));
        }

        // Disabled rumble, Pause, and Focus loss force (0, 0) immediately.
        ctx.has_active_leaks = true;
        fb.on_leak_erupt();
        let _ = fb.update(0.02, ctx);

        ctx.screen = Screen::Paused;
        let paused = fb.update(0.02, ctx);
        assert_eq!((paused.rumble_low, paused.rumble_high), (0, 0));

        ctx.screen = Screen::Playing;
        ctx.window_focused = false;
        let unfocused = fb.update(0.02, ctx);
        assert_eq!((unfocused.rumble_low, unfocused.rumble_high), (0, 0));

        ctx.window_focused = true;
        ctx.rumble_enabled = false;
        let disabled = fb.update(0.02, ctx);
        assert_eq!((disabled.rumble_low, disabled.rumble_high), (0, 0));
    }

    #[test]
    fn pad_output_tracker_throttles_led_and_rumble_updates() {
        let mut tracker = PadOutputTracker::default();

        // First LED update goes out immediately; rapid change right after throttles until 33ms;
        // unchanged LED is skipped while elapsed time still credits the next color change.
        assert_eq!(
            tracker.next_led_update(0.0, (20, 136, 255)),
            Some((20, 136, 255))
        );
        assert_eq!(tracker.next_led_update(0.016, (255, 0, 0)), None);
        assert_eq!(
            tracker.next_led_update(0.020, (255, 0, 0)),
            Some((255, 0, 0))
        );
        assert_eq!(tracker.next_led_update(0.05, (255, 0, 0)), None);
        assert_eq!(
            tracker.next_led_update(0.005, (0, 255, 0)),
            Some((0, 255, 0))
        );

        // Rumble start is immediate; tiny delta throttles until 40ms refresh; zero stop sends once.
        assert_eq!(
            tracker.next_rumble_update(0.0, 20000, 30000),
            Some((20000, 30000, 180))
        );
        assert_eq!(tracker.next_rumble_update(0.016, 20100, 30100), None);
        assert_eq!(
            tracker.next_rumble_update(0.030, 20100, 30100),
            Some((20100, 30100, 180))
        );
        assert_eq!(
            tracker.next_rumble_update(0.016, 40000, 30100),
            Some((40000, 30100, 180))
        );
        assert_eq!(tracker.next_rumble_update(0.0, 0, 0), Some((0, 0, 0)));
        assert_eq!(tracker.next_rumble_update(0.016, 0, 0), None);
    }

    #[test]
    fn app_config_rumble_options_and_game_app_feedback_integration() {
        // Legacy AppConfig JSON without `"rumble"` defaults to true.
        let legacy: AppConfig = serde_json::from_str(r#"{"sfx_volume":0.8}"#).unwrap();
        assert!(legacy.rumble);

        // Options modal centering holds for all flag combinations.
        for allow_diff in [false, true] {
            for show_cal in [false, true] {
                let lay = options_layout_for(allow_diff, show_cal);
                assert!(((lay.base_y + lay.bh * 0.5) - 300.0).abs() < 0.5);
            }
        }
        assert!(options_layout(true).rumble_y < options_layout(true).win_y);

        // Boot GameApp with real assets (if present) on shared headless test GPU.
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let mut app = GameApp::new(bundle, Some(120), test_gpu()).expect("init app");
        app.screen = Screen::Title;
        app.update(0.05);
        assert_eq!(app.feedback_output().led_rgb, (20, 136, 255));

        // Open Options and verify opt_rumble button + ToggleRumble silence & pulse behavior.
        app.trigger_action(UiAction::OpenOptions);
        let btns = build_modal_buttons(
            app.modals.last().unwrap(),
            &app.assets,
            &app.renderer.bank,
            &app.renderer.fonts,
            &app.save,
            app.hdr_available,
            app.hdr_manual_calibration,
        );
        assert!(btns.iter().any(|b| b.id == "opt_rumble" && b.enabled));
        let click_rect = btns.iter().find(|b| b.id == "opt_rumble").unwrap().rect;
        assert!(click_rect.contains(
            options_layout(false).bx + 30.0,
            options_layout(false).rumble_y + 8.0
        ));

        let _ = app.audio.take_sfx_log();
        assert!(app.save.config.rumble);
        app.trigger_action(UiAction::ToggleRumble);
        assert!(!app.save.config.rumble);
        assert!(
            app.audio.take_sfx_log().is_empty(),
            "ToggleRumble must be silent"
        );
        app.update(0.02);
        assert_eq!(
            (
                app.feedback_output().rumble_low,
                app.feedback_output().rumble_high
            ),
            (0, 0)
        );
        app.trigger_action(UiAction::ToggleRumble);
        assert!(app.save.config.rumble);
        app.update(0.02);
        assert!(app.feedback_output().rumble_low > 0 || app.feedback_output().rumble_high > 0);
        app.trigger_action(UiAction::OptionsDone);

        let _ = OPTIONS_SLIDER_X;

        // Playing LeakErupt drives strong rumble + red LED; losing focus cuts rumble immediately.
        let mut tiles = Vec::with_capacity(12);
        for y in 0..3 {
            for x in 0..4 {
                let mut t = TileDef::dummy_blocker();
                t.x = x;
                t.y = y;
                tiles.push(t);
            }
        }
        let level = LevelDef {
            index: 1,
            title: "test".to_string(),
            description: String::new(),
            background_id: "NightHills".to_string(),
            liquid_color: GameColor::Green,
            start_delay: 0.0,
            liquid_speed: 10.0,
            rotater_color: GameColor::Blue,
            mover_color: GameColor::Green,
            stationary_color: GameColor::Orange,
            gate_color: GameColor::Violet,
            freeze_color: GameColor::White,
            magic_color: GameColor::Yellow,
            par_moves: 1,
            par_pipes: 2,
            par_time_ms: 5000,
            cols: 4,
            rows: 3,
            tiles,
            tutorials: Vec::new(),
        };
        app.campaign_sim = Some(crate::game::LevelSim::new(level, Difficulty::Medium));
        app.screen = Screen::Playing;
        let layout = BoardLayout::compute(4, 3, crate::ui::hud::campaign_board_area());
        app.handle_sim_events(
            vec![crate::game::SimEvent::LeakErupt(
                0,
                0,
                Side::Right,
                GameColor::Green,
            )],
            layout,
        );
        for _ in 0..8 {
            app.update(0.03);
        }
        let fb_leak = app.feedback_output();
        assert!(fb_leak.rumble_low > 40000);
        assert!(fb_leak.led_rgb.0 > 120 && fb_leak.led_rgb.1 < 70);

        app.set_window_focused(false);
        assert_eq!(
            (
                app.feedback_output().rumble_low,
                app.feedback_output().rumble_high
            ),
            (0, 0)
        );
        assert!(app.feedback_output().led_rgb.0 < fb_leak.led_rgb.0);

        // Win -> Summary with Platinum trophy.
        app.set_window_focused(true);
        app.leaks.clear();
        let res = calculate_score(1, 2, 1000, 1, 2, 5000, true);
        app.handle_sim_events(vec![crate::game::SimEvent::LevelWon(res)], layout);
        for _ in 0..25 {
            app.update(0.05);
        }
        let fb_sum = app.feedback_output();
        assert!(fb_sum.led_rgb.2 > 200);
    }

    #[test]
    fn input_tracker_deadzone_hysteresis_repeat_and_button_edges() {
        let mut tracker = GamepadInputTracker::default();

        // Radial deadzone ignores 0.40, engages at 0.50, holds down to 0.32, releases below 0.28.
        let within_deadzone = GamepadRawSnapshot {
            left_x: 0.40,
            ..Default::default()
        };
        assert!(tracker.update(0.05, within_deadzone).is_empty());

        let engage_right = GamepadRawSnapshot {
            left_x: 0.50,
            ..Default::default()
        };
        assert_eq!(
            tracker.update(0.016, engage_right),
            vec![GamepadEvent::Dir(GamepadDir::Right)]
        );

        let hold_hysteresis = GamepadRawSnapshot {
            left_x: 0.32,
            ..Default::default()
        };
        // Below 0.24s initial repeat delay -> no repeat yet, still holding Right.
        for _ in 0..4 {
            assert!(tracker.update(0.05, hold_hysteresis).is_empty());
        }
        // Cross 0.24s (4*0.05 + 0.05 = 0.25s) -> first repeat fires.
        assert_eq!(
            tracker.update(0.05, hold_hysteresis),
            vec![GamepadEvent::Dir(GamepadDir::Right)]
        );
        // Subsequent repeat interval 0.085s (0.04 + 0.045 + residual 0.01s).
        assert!(tracker.update(0.04, hold_hysteresis).is_empty());
        assert_eq!(
            tracker.update(0.04, hold_hysteresis),
            vec![GamepadEvent::Dir(GamepadDir::Right)]
        );

        let release_stick = GamepadRawSnapshot {
            left_x: 0.25,
            ..Default::default()
        };
        assert!(tracker.update(0.016, release_stick).is_empty());
        assert!(tracker.update(0.05, engage_right) == vec![GamepadEvent::Dir(GamepadDir::Right)]);

        // Direction switch fires immediately and D-Pad overrides opposite/stick; opposite D-Pad cancels.
        let dpad_override = GamepadRawSnapshot {
            left_x: 0.90,
            dpad_up: true,
            ..Default::default()
        };
        assert_eq!(
            tracker.update(0.016, dpad_override),
            vec![GamepadEvent::Dir(GamepadDir::Up)]
        );
        let dpad_cancel = GamepadRawSnapshot {
            dpad_up: true,
            dpad_down: true,
            ..Default::default()
        };
        assert!(tracker.update(0.016, dpad_cancel).is_empty());

        // Button edges + RightTrigger hysteresis (press >= 0.50, stay >= 0.30, release < 0.30).
        let press_btns = GamepadRawSnapshot {
            south: true,
            east: true,
            west: true,
            north: true,
            start: true,
            right_trigger: 0.55,
            ..Default::default()
        };
        let evs = tracker.update(0.016, press_btns);
        assert_eq!(
            evs,
            vec![
                GamepadEvent::ButtonDown(GamepadButton::South),
                GamepadEvent::ButtonDown(GamepadButton::East),
                GamepadEvent::ButtonDown(GamepadButton::West),
                GamepadEvent::ButtonDown(GamepadButton::North),
                GamepadEvent::ButtonDown(GamepadButton::Start),
                GamepadEvent::ButtonDown(GamepadButton::RightTrigger),
            ]
        );

        let hold_rt = GamepadRawSnapshot {
            south: true,
            right_trigger: 0.35,
            ..Default::default()
        };
        let evs_rel = tracker.update(0.016, hold_rt);
        assert_eq!(
            evs_rel,
            vec![
                GamepadEvent::ButtonUp(GamepadButton::East),
                GamepadEvent::ButtonUp(GamepadButton::West),
                GamepadEvent::ButtonUp(GamepadButton::North),
                GamepadEvent::ButtonUp(GamepadButton::Start),
            ]
        );

        let release_all = GamepadRawSnapshot {
            right_trigger: 0.25,
            ..Default::default()
        };
        let evs_rt_up = tracker.update(0.016, release_all);
        assert_eq!(
            evs_rt_up,
            vec![
                GamepadEvent::ButtonUp(GamepadButton::South),
                GamepadEvent::ButtonUp(GamepadButton::RightTrigger),
            ]
        );

        // Reset clears held state cleanly without emitting release edges.
        let _ = tracker.update(0.016, press_btns);
        tracker.reset();
        assert!(
            tracker
                .update(0.016, GamepadRawSnapshot::default())
                .is_empty()
        );
    }

    #[test]
    fn gameplay_controller_controls_hold_drag_match_and_handoff() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let mut app = GameApp::new(bundle, Some(120), test_gpu()).expect("init app");

        // Build a 4x3 level with a rotatable pipe at (1,1), adjacent movable pipes at (2,1) and (3,1),
        // and a blocker at (0,0) plus an opening click-to-continue tutorial.
        let mut tiles = Vec::with_capacity(12);
        for y in 0..3 {
            for x in 0..4 {
                let t = match (x, y) {
                    (1, 1) => TileDef {
                        x,
                        y,
                        shape: PieceShape::Elbow,
                        piece_type: PieceType::Pipe,
                        direction: 0,
                        is_moveable: false,
                        can_rotate: true,
                        is_gate: false,
                        is_freeze: false,
                        is_magic: false,
                        secondary_color: None,
                    },
                    (2, 1) => TileDef {
                        x,
                        y,
                        shape: PieceShape::Straight,
                        piece_type: PieceType::Pipe,
                        direction: 0,
                        is_moveable: true,
                        can_rotate: false,
                        is_gate: false,
                        is_freeze: false,
                        is_magic: false,
                        secondary_color: None,
                    },
                    (3, 1) => TileDef {
                        x,
                        y,
                        shape: PieceShape::Elbow,
                        piece_type: PieceType::Pipe,
                        direction: 1,
                        is_moveable: true,
                        can_rotate: false,
                        is_gate: false,
                        is_freeze: false,
                        is_magic: false,
                        secondary_color: None,
                    },
                    _ => {
                        let mut b = TileDef::dummy_blocker();
                        b.x = x;
                        b.y = y;
                        b
                    }
                };
                tiles.push(t);
            }
        }
        let level = LevelDef {
            index: 1,
            title: "gp_test".to_string(),
            description: String::new(),
            background_id: "NightHills".to_string(),
            liquid_color: GameColor::Blue,
            start_delay: 10.0,
            liquid_speed: 10.0,
            rotater_color: GameColor::Blue,
            mover_color: GameColor::Green,
            stationary_color: GameColor::Orange,
            gate_color: GameColor::Violet,
            freeze_color: GameColor::White,
            magic_color: GameColor::Yellow,
            par_moves: 3,
            par_pipes: 3,
            par_time_ms: 10000,
            cols: 4,
            rows: 3,
            tiles,
            tutorials: vec![TutorialMsg {
                tiles: Vec::new(),
                wait_for_select: None,
                wait_for_swap: Vec::new(),
                wait_for_drag: Vec::new(),
                hold_hilight: false,
                text: "Tap A".to_string(),
            }],
        };

        let mut sim = LevelSim::new(level, Difficulty::Medium);
        let _ = sim.start_level();
        assert!(sim.active_tutorial().is_some());
        app.campaign_sim = Some(sim);
        app.screen = Screen::Playing;

        // 1. Click-to-continue tutorial advances on South button.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        assert_eq!(app.input_mode, InputMode::Gamepad);
        assert!(
            app.campaign_sim
                .as_ref()
                .is_some_and(|s| s.is_started && s.active_tutorial().is_none())
        );

        // 2. Dir enters board cursor, moves and clamps cleanly at borders.
        app.board_cursor = Some((0, 0));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        assert_eq!(app.board_cursor, Some((0, 0)));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert_eq!(app.board_cursor, Some((1, 1)));

        // 3. South rotates rotatable pipe at (1, 1) and triggers tactile rumble pulse.
        let dir_before = app.campaign_sim.as_ref().unwrap().tiles[1][1].direction;
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        app.update(0.01);
        assert!(app.feedback_output().rumble_high > 0);
        for _ in 0..10 {
            app.update(0.05);
        }
        assert_eq!(
            app.campaign_sim.as_ref().unwrap().tiles[1][1].direction,
            (dir_before + 1) % 4
        );

        // 4. Tap-select + Dir + Tap-confirm swaps (2,1) and (3,1); East deselects.
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert_eq!(app.board_cursor, Some((2, 1)));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        assert_eq!(app.campaign_sim.as_ref().unwrap().selected, Some((2, 1)));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.campaign_sim.as_ref().unwrap().selected, None);

        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert_eq!(app.board_cursor, Some((3, 1)));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        for _ in 0..10 {
            app.update(0.05);
        }
        assert_eq!(
            app.campaign_sim.as_ref().unwrap().tiles[1][2].shape,
            PieceShape::Elbow
        );
        assert_eq!(
            app.campaign_sim.as_ref().unwrap().tiles[1][3].shape,
            PieceShape::Straight
        );

        // 5. Hold South + Dir triggers instant drag-swap back and moves cursor with the piece.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert_eq!(app.gamepad_hold_swap, Some((3, 1)));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        assert_eq!(app.board_cursor, Some((2, 1)));
        assert!(app.gamepad_hold_swap.is_none());
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        for _ in 0..10 {
            app.update(0.05);
        }
        assert_eq!(
            app.campaign_sim.as_ref().unwrap().tiles[1][2].shape,
            PieceShape::Straight
        );
        assert_eq!(
            app.campaign_sim.as_ref().unwrap().tiles[1][3].shape,
            PieceShape::Elbow
        );

        // 6. Fast-forward on RightTrigger (R2) and Start/East pause-resume.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Paused);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.screen, Screen::Playing);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Paused);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Playing);

        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
        assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);

        // 7. Rendering in Gamepad mode draws the controller cursor frame and hides mouse cursor;
        //    micro mouse jitter keeps Gamepad mode while deliberate movement restores Mouse mode.
        let mut canvas = Canvas::new();
        canvas.begin_frame(1.0);
        app.render(&mut canvas);
        assert!(
            canvas.cmds.iter().any(|c| matches!(
                c,
                DrawCmd::Shape(sh) if (sh.meta[0] - 1.0).abs() < 0.1 && sh.p1[0] > 0.5
            )),
            "expected curved corner arcs from Aqualux gamepad board cursor"
        );
        assert!(
            canvas.cmds.iter().any(|c| matches!(
                c,
                DrawCmd::Shape(sh) if (sh.meta[0] - 3.0).abs() < 0.1 && sh.meta[3] > 1.5
            )),
            "expected luminous droplet orbs from Aqualux gamepad board cursor"
        );
        let arrow_tid = app
            .renderer
            .bank
            .cursor(crate::render::CursorKind::Arrow)
            .unwrap()
            .0;
        assert!(
            !canvas
                .cmds
                .iter()
                .any(|c| matches!(c, DrawCmd::SpriteTex(tid, _) if *tid == arrow_tid)),
            "software mouse cursor must be hidden while InputMode::Gamepad is active"
        );

        let (mx, my) = app.mouse_pos;
        app.on_mouse_move(mx + 0.5, my + 0.5);
        assert_eq!(app.input_mode, InputMode::Gamepad);
        app.on_mouse_move(mx + 12.0, my + 12.0);
        assert_eq!(app.input_mode, InputMode::Mouse);

        // 8. MatchPlaying controller flow: cursor, select/swap, hold-drag, East deselect, Start pause.
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(42);
        let mut msim = MatchSim::new(0, false, &mut rng);
        msim.start_level();
        // Find two horizontally or vertically adjacent movable tiles on the Match board.
        let (rows, cols) = (msim.level.rows, msim.level.cols);
        let mut pair = None;
        for (y, row) in msim.play_tiles.iter().enumerate().take(rows) {
            for x in 0..cols.saturating_sub(1) {
                if row[x].is_moveable
                    && row[x + 1].is_moveable
                    && !row[x].can_rotate
                    && !row[x + 1].can_rotate
                {
                    pair = Some(((x, y), (x + 1, y)));
                    break;
                }
            }
            if pair.is_some() {
                break;
            }
        }
        let (p0, p1) = pair.expect("match board should have adjacent movable tiles");
        let s0_before = msim.play_tiles[p0.1][p0.0].shape;
        let s1_before = msim.play_tiles[p1.1][p1.0].shape;

        app.campaign_sim = None;
        app.match_sim = Some(msim);
        app.screen = Screen::MatchPlaying;
        app.board_cursor = Some(p0);

        // Tap-select & East deselect.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert_eq!(app.match_sim.as_ref().unwrap().selected, Some(p0));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.match_sim.as_ref().unwrap().selected, None);

        // Hold South + Right drags/swaps p0 with p1.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        assert_eq!(app.board_cursor, Some(p1));
        for _ in 0..10 {
            app.update(0.05);
        }
        assert_eq!(
            app.match_sim.as_ref().unwrap().play_tiles[p0.1][p0.0].shape,
            s1_before
        );
        assert_eq!(
            app.match_sim.as_ref().unwrap().play_tiles[p1.1][p1.0].shape,
            s0_before
        );

        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Paused);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::MatchPlaying);
    }

    #[test]
    fn ds5_effect_packet_layout_and_trigger_encodings() {
        assert_eq!(std::mem::size_of::<Ds5EffectsState>(), 47);

        assert_eq!(
            TriggerEffect::Off.to_ds5_bytes(),
            [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            TriggerEffect::Continuous {
                start_pos: 24,
                force: 180
            }
            .to_ds5_bytes(),
            [0x01, 24, 180, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        // Weapon(2, 5, 4) -> zones = (1<<2)|(1<<5) = 0x0024, strength = 4-1 = 3.
        assert_eq!(
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 5,
                strength: 4
            }
            .to_ds5_bytes(),
            [0x25, 0x24, 0x00, 3, 0, 0, 0, 0, 0, 0, 0]
        );
        // Clamped out-of-range Weapon(0, 1, 20) -> start=2, end=3 (zones=0x000C), strength=8-1=7.
        assert_eq!(
            TriggerEffect::Weapon {
                start_zone: 0,
                end_zone: 1,
                strength: 20
            }
            .to_ds5_bytes(),
            [0x25, 0x0C, 0x00, 7, 0, 0, 0, 0, 0, 0, 0]
        );
        // Vibration clamps amplitude to 63.
        assert_eq!(
            TriggerEffect::Vibration {
                frequency_hz: 24,
                amplitude: 200,
                start_pos: 20
            }
            .to_ds5_bytes(),
            [0x06, 24, 63, 20, 0, 0, 0, 0, 0, 0, 0]
        );

        assert!(Ds5EffectsState::from_delta(None, None, None, None).is_none());

        let rt = TriggerEffect::Weapon {
            start_zone: 2,
            end_zone: 6,
            strength: 6,
        };
        let lt = TriggerEffect::Off;
        let pkt =
            Ds5EffectsState::from_delta(Some(lt), Some(rt), Some(PLAYER_LED_THREE), None).unwrap();
        assert_eq!(pkt.enable_bits1, 0x04 | 0x08);
        assert_eq!(pkt.enable_bits2, 0x10);
        assert_eq!(pkt.right_trigger_effect, rt.to_ds5_bytes());
        assert_eq!(pkt.left_trigger_effect, lt.to_ds5_bytes());
        assert_eq!(pkt.pad_lights, PLAYER_LED_THREE | PLAYER_LED_INSTANT_BIT);
        // Rumble & RGB LED bytes remain zeroed so SDL's managed LED/rumble state isn't clobbered.
        assert_eq!((pkt.rumble_right, pkt.rumble_left), (0, 0));
        assert_eq!((pkt.led_red, pkt.led_green, pkt.led_blue), (0, 0, 0));
        assert_eq!(pkt.enable_bits1 & 0x03, 0);
        assert_eq!(pkt.enable_bits2 & 0x04, 0);
    }

    #[test]
    fn adaptive_triggers_track_gameplay_fast_forward_editor_and_safety_cutoffs() {
        let mut fb = GamepadFeedback::new();

        // Title, MatchPlaying, Paused -> Off.
        for scr in [Screen::Title, Screen::MatchPlaying, Screen::Paused] {
            let out = fb.update(0.02, base_ctx(scr));
            assert_eq!(
                (out.left_trigger, out.right_trigger),
                (TriggerEffect::Off, TriggerEffect::Off)
            );
        }

        // Gameplay fast-forward guard before path_complete -> firm Weapon(2, 6, 6).
        let mut ctx = base_ctx(Screen::Playing);
        ctx.fast_forward_available = true;
        let firm = fb.update(0.02, ctx);
        assert_eq!(firm.left_trigger, TriggerEffect::Off);
        assert_eq!(
            firm.right_trigger,
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 6,
                strength: 6
            }
        );

        // Path complete -> lighter inviting break Weapon(2, 5, 4).
        ctx.path_complete = true;
        let ready = fb.update(0.02, ctx);
        assert_eq!(
            ready.right_trigger,
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 5,
                strength: 4
            }
        );

        // Released mid-flow -> light tactile valve detent Weapon(2, 4, 2).
        ctx.fast_forward_triggered = true;
        let mid_flow_detent = fb.update(0.02, ctx);
        assert_eq!(
            mid_flow_detent.right_trigger,
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 4,
                strength: 2
            }
        );

        // Fast-forward active -> flowing water Vibration; leak active -> stronger vibration.
        ctx.fast_forward_available = false;
        ctx.fast_forward_active = true;
        let rush = fb.update(0.02, ctx);
        assert_eq!(
            rush.right_trigger,
            TriggerEffect::Vibration {
                frequency_hz: 24,
                amplitude: 22,
                start_pos: 20
            }
        );
        ctx.has_active_leaks = true;
        let leak_rush = fb.update(0.02, ctx);
        assert_eq!(
            leak_rush.right_trigger,
            TriggerEffect::Vibration {
                frequency_hz: 16,
                amplitude: 42,
                start_pos: 10
            }
        );

        // Editor Canvas arms both triggers; Editor UI, Modal, Unfocused, and Rumble disabled clear them.
        let mut ed_ctx = base_ctx(Screen::Editor);
        ed_ctx.editor_canvas_active = true;
        let detent = TriggerEffect::Weapon {
            start_zone: 2,
            end_zone: 5,
            strength: 4,
        };
        let ed_on = fb.update(0.02, ed_ctx);
        assert_eq!((ed_on.left_trigger, ed_on.right_trigger), (detent, detent));

        for off_ctx in [
            FeedbackContext {
                editor_canvas_active: false,
                ..ed_ctx
            },
            FeedbackContext {
                modal_open: true,
                ..ed_ctx
            },
            FeedbackContext {
                window_focused: false,
                ..ed_ctx
            },
            FeedbackContext {
                rumble_enabled: false,
                ..ed_ctx
            },
        ] {
            let off = fb.update(0.02, off_ctx);
            assert_eq!(
                (off.left_trigger, off.right_trigger),
                (TriggerEffect::Off, TriggerEffect::Off)
            );
        }
    }

    #[test]
    fn player_leds_display_countdown_flow_trophies_and_champion_wave() {
        let mut fb = GamepadFeedback::new();

        // Countdown 3 -> 2 -> 1.
        let mut ctx = base_ctx(Screen::Playing);
        ctx.countdown_remaining_secs = Some(2.6);
        assert_eq!(fb.update(0.02, ctx).player_leds, PLAYER_LED_THREE);
        ctx.countdown_remaining_secs = Some(1.5);
        assert_eq!(fb.update(0.02, ctx).player_leds, PLAYER_LED_TWO);
        ctx.countdown_remaining_secs = Some(0.5);
        assert_eq!(fb.update(0.02, ctx).player_leds, PLAYER_LED_CENTER);

        // Path complete alternates beacon & center over time.
        ctx.countdown_remaining_secs = None;
        ctx.path_complete = true;
        let mut seen_beacon = false;
        let mut seen_center = false;
        for _ in 0..30 {
            let p = fb.update(0.04, ctx).player_leds;
            seen_beacon |= p == PLAYER_LED_BEACON;
            seen_center |= p == PLAYER_LED_CENTER;
        }
        assert!(seen_beacon && seen_center);

        // Fast-forward active steps through all 6 flow-chase frames.
        ctx.fast_forward_active = true;
        let mut chase_seen = Vec::new();
        for _ in 0..30 {
            let p = fb.update(0.04, ctx).player_leds;
            if !chase_seen.contains(&p) {
                chase_seen.push(p);
            }
        }
        assert_eq!(chase_seen.len(), 6);

        // Leaks alternate wings & center.
        ctx.has_active_leaks = true;
        let mut seen_wings = false;
        let mut seen_mid = false;
        for _ in 0..16 {
            let p = fb.update(0.03, ctx).player_leds;
            seen_wings |= p == PLAYER_LED_WINGS;
            seen_mid |= p == PLAYER_LED_CENTER;
        }
        assert!(seen_wings && seen_mid);

        // Summary trophy ranks.
        let mut sum_ctx = base_ctx(Screen::Summary);
        for (trophy, expected) in [
            (Trophy::Platinum, PLAYER_LED_ALL),
            (Trophy::Gold, PLAYER_LED_THREE),
            (Trophy::Silver, PLAYER_LED_TWO),
            (Trophy::Bronze, PLAYER_LED_CENTER),
            (Trophy::None, PLAYER_LED_OFF),
        ] {
            sum_ctx.summary_trophy = Some(trophy);
            assert_eq!(fb.update(0.02, sum_ctx).player_leds, expected);
        }

        // Champion symmetrical wave cycles cleanly, and focus loss turns all pips off.
        let mut champ_seen = Vec::new();
        for _ in 0..60 {
            let p = fb.update(0.04, base_ctx(Screen::Champion)).player_leds;
            if !champ_seen.contains(&p) {
                champ_seen.push(p);
            }
        }
        assert_eq!(champ_seen.len(), 6);

        let mut unfocused = base_ctx(Screen::Champion);
        unfocused.window_focused = false;
        assert_eq!(fb.update(0.02, unfocused).player_leds, PLAYER_LED_OFF);
    }

    #[test]
    fn pad_output_tracker_throttles_ds5_effects_and_heartbeats_player_leds() {
        let mut tracker = PadOutputTracker::default();
        let guard = TriggerEffect::Weapon {
            start_zone: 2,
            end_zone: 6,
            strength: 6,
        };
        let flow = TriggerEffect::Vibration {
            frequency_hz: 24,
            amplitude: 22,
            start_pos: 20,
        };

        // First call emits all three fields (speaker_route = false leaves audio flags untouched).
        let first = tracker
            .next_ds5_effect_update(0.0, TriggerEffect::Off, guard, PLAYER_LED_CENTER, false)
            .expect("initial packet");
        assert_eq!(first.enable_bits1, 0x04 | 0x08);
        assert_eq!(first.enable_bits2, 0x10);

        // Unchanged state returns None.
        assert_eq!(
            tracker.next_ds5_effect_update(
                0.016,
                TriggerEffect::Off,
                guard,
                PLAYER_LED_CENTER,
                false
            ),
            None
        );

        // Rapid player LED animation change within 50ms is throttled; passes at 50ms+.
        assert_eq!(
            tracker.next_ds5_effect_update(0.016, TriggerEffect::Off, guard, PLAYER_LED_TWO, false),
            None
        );
        let led_only = tracker
            .next_ds5_effect_update(0.025, TriggerEffect::Off, guard, PLAYER_LED_TWO, false)
            .expect("player LED update after 50ms");
        assert_eq!(led_only.enable_bits1, 0);
        assert_eq!(led_only.enable_bits2, 0x10);
        assert_eq!(led_only.pad_lights, PLAYER_LED_TWO | PLAYER_LED_INSTANT_BIT);

        // Trigger change fires immediately even within 16ms, with only the changed trigger bit set.
        let trig_only = tracker
            .next_ds5_effect_update(0.016, TriggerEffect::Off, flow, PLAYER_LED_TWO, false)
            .expect("trigger transitions immediately");
        assert_eq!(trig_only.enable_bits1, 0x04);
        assert_eq!(trig_only.enable_bits2, 0);
        assert_eq!(trig_only.right_trigger_effect, flow.to_ds5_bytes());

        // Steady player LED refreshes quietly at the 2.0s heartbeat.
        assert_eq!(
            tracker.next_ds5_effect_update(1.9, TriggerEffect::Off, flow, PLAYER_LED_TWO, false),
            None
        );
        let heartbeat = tracker
            .next_ds5_effect_update(0.2, TriggerEffect::Off, flow, PLAYER_LED_TWO, false)
            .expect("2s heartbeat refresh");
        assert_eq!(heartbeat.enable_bits1, 0);
        assert_eq!(heartbeat.enable_bits2, 0x10);
        assert_eq!(
            heartbeat.pad_lights,
            PLAYER_LED_TWO | PLAYER_LED_INSTANT_BIT
        );
    }

    #[test]
    fn game_app_drives_dualsense_triggers_and_player_leds() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_ds5_feedback_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");

        // Launch non-tutorial level -> fast_forward_available arming R2 guard -> path_complete -> fast-forward -> focus loss.
        app.clear_modals();
        app.launch_level_def(app.assets.campaign_levels[5].clone());
        app.board_pop_elapsed = None;
        let _ = app.campaign_sim.as_mut().unwrap().skip_tutorials();
        app.update(0.016);
        assert_eq!(
            app.feedback_output().right_trigger,
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 6,
                strength: 6
            }
        );

        app.campaign_sim.as_mut().unwrap().path_complete = true;
        app.update(0.016);
        assert_eq!(
            app.feedback_output().right_trigger,
            TriggerEffect::Weapon {
                start_zone: 2,
                end_zone: 5,
                strength: 4
            }
        );

        app.trigger_action(UiAction::FastForward);
        app.update(0.016);
        assert!(matches!(
            app.feedback_output().right_trigger,
            TriggerEffect::Vibration { .. }
        ));
        assert!(matches!(
            app.feedback_output().player_leds,
            0x01 | 0x03 | 0x06 | 0x0C | 0x18 | 0x10
        ));

        app.set_window_focused(false);
        assert_eq!(
            (
                app.feedback_output().left_trigger,
                app.feedback_output().right_trigger,
                app.feedback_output().player_leds,
            ),
            (TriggerEffect::Off, TriggerEffect::Off, PLAYER_LED_OFF)
        );
        app.set_window_focused(true);

        // Editor Canvas arms both triggers; Editor UI disarms them.
        app.custom_packs.packs = vec![crate::custom::LoadedPack {
            id: "ds5_ed".to_string(),
            path: std::path::PathBuf::new(),
            source: crate::custom::PackSource::UserDir,
            writable: true,
            pack: crate::game::level_io::CustomPackFile {
                meta: crate::game::level_io::CustomPackMeta {
                    name: "DS5 Ed".to_string(),
                    author: "Tester".to_string(),
                    description: String::new(),
                },
                levels: vec![crate::game::level_io::default_starter_level(1)],
            },
        }];
        app.custom_hub.selected_pack = 0;
        app.custom_hub.selected_level = 0;
        app.open_editor_for_selected_level();
        app.update(0.016);
        let detent = TriggerEffect::Weapon {
            start_zone: 2,
            end_zone: 5,
            strength: 4,
        };
        assert_eq!(
            (
                app.feedback_output().left_trigger,
                app.feedback_output().right_trigger,
            ),
            (detent, detent)
        );

        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::North));
        app.update(0.016);
        assert_eq!(
            (
                app.feedback_output().left_trigger,
                app.feedback_output().right_trigger,
            ),
            (TriggerEffect::Off, TriggerEffect::Off)
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn dualsense_audio_device_name_matching_and_scoring() {
        let speaker =
            dualsense_audio_device_score("DualSense Wireless Controller Speaker").unwrap();
        let stereo =
            dualsense_audio_device_score("DualSense Wireless Controller Analog Stereo").unwrap();
        let surround =
            dualsense_audio_device_score("DualSense Wireless Controller Analog Surround 4.0")
                .unwrap();
        let pro = dualsense_audio_device_score("DualSense Wireless Controller Pro").unwrap();
        let wasapi =
            dualsense_audio_device_score("Speakers (DualSense Wireless Controller)").unwrap();
        let saxense = dualsense_audio_device_score("SAxense DualSense Virtual Sink").unwrap();
        let wc_spk = dualsense_audio_device_score("Speakers (2- Wireless Controller)").unwrap();

        assert!(speaker > stereo && stereo > surround && surround == pro);
        assert_eq!(wasapi, 100);
        assert!(saxense > surround);
        assert!(wc_spk < dualsense_audio_device_score("DualSense").unwrap());

        assert!(dualsense_audio_device_score("DualSense Wireless Controller Microphone").is_none());
        assert!(dualsense_audio_device_score("Wireless Controller Mic").is_none());
        assert!(dualsense_audio_device_score("DualSense Input").is_none());
        assert!(dualsense_audio_device_score("Built-in Audio Analog Stereo").is_none());
        assert!(dualsense_audio_device_score("HDMI / DisplayPort 2").is_none());
    }

    #[test]
    fn dualsense_pcm_formatting_isolates_channels_on_4ch_and_decodes_real_chime() {
        let mono_src = DecodedPcm {
            sample_rate: 44100,
            channels: 1,
            samples: vec![0.5, -0.25],
        };
        assert_eq!(format_pcm_for_dualsense(&mono_src, 1, 0.8), vec![0.4, -0.2]);
        assert_eq!(
            format_pcm_for_dualsense(&mono_src, 2, 0.5),
            vec![0.25, 0.25, -0.125, -0.125]
        );
        assert_eq!(
            format_pcm_for_dualsense(&mono_src, 4, 1.0),
            vec![0.5, 0.5, 0.0, 0.0, -0.25, -0.25, 0.0, 0.0]
        );

        let stereo_src = DecodedPcm {
            sample_rate: 48000,
            channels: 2,
            samples: vec![0.8, 0.4, -0.6, 0.2],
        };
        let mono_downmix = format_pcm_for_dualsense(&stereo_src, 1, 0.5);
        assert_eq!(mono_downmix.len(), 2);
        assert!((mono_downmix[0] - 0.3).abs() < 1e-6);
        assert!((mono_downmix[1] - (-0.1)).abs() < 1e-6);
        let ch4 = format_pcm_for_dualsense(&stereo_src, 4, 0.5);
        assert_eq!(ch4, vec![0.4, 0.2, 0.0, 0.0, -0.3, 0.1, 0.0, 0.0]);
        assert_eq!(ch4[2], 0.0);
        assert_eq!(ch4[3], 0.0);
        assert_eq!(ch4[6], 0.0);
        assert_eq!(ch4[7], 0.0);

        if let Some(path) = asset_file_if_present() {
            let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
            for name in ["BonusOneSound", "BonusTwoSound"] {
                let bytes = bundle.sounds.get(name).expect("bonus sound present");
                let pcm = decode_sound_pcm(bytes).expect("bonus sound should decode to PCM");
                assert!(pcm.sample_rate >= 11025 && pcm.channels >= 1 && !pcm.samples.is_empty());
            }
        }
    }

    #[test]
    fn ds5_speaker_hid_routing_and_tracker_lifecycle() {
        let on = Ds5EffectsState::from_delta(None, None, None, Some(true)).unwrap();
        assert_eq!(on.enable_bits1, 0x20 | 0x80);
        assert_eq!(on.speaker_volume, DS5_SPEAKER_VOLUME_DEFAULT);
        assert_eq!(on.audio_enable_bits, DS5_AUDIO_ROUTE_SPEAKER);

        let off = Ds5EffectsState::from_delta(None, None, None, Some(false)).unwrap();
        assert_eq!(off.enable_bits1, 0x80);
        assert_eq!(off.audio_enable_bits, DS5_AUDIO_ROUTE_HEADPHONES);

        let mut tracker = PadOutputTracker::default();
        // Bluetooth / no USB sink: never touches speaker routing bits.
        let init = tracker
            .next_ds5_effect_update(
                0.0,
                TriggerEffect::Off,
                TriggerEffect::Off,
                PLAYER_LED_CENTER,
                false,
            )
            .unwrap();
        assert_eq!(init.enable_bits1 & (0x20 | 0x80), 0);
        assert!(!tracker.was_speaker_routed());

        // USB sink detected: arms speaker route immediately and tracks it.
        let arm = tracker
            .next_ds5_effect_update(
                0.016,
                TriggerEffect::Off,
                TriggerEffect::Off,
                PLAYER_LED_CENTER,
                true,
            )
            .unwrap();
        assert_eq!(arm.enable_bits1, 0x20 | 0x80);
        assert_eq!(arm.audio_enable_bits, DS5_AUDIO_ROUTE_SPEAKER);
        assert!(tracker.was_speaker_routed());

        // Steady state doesn't re-send.
        assert!(
            tracker
                .next_ds5_effect_update(
                    0.016,
                    TriggerEffect::Off,
                    TriggerEffect::Off,
                    PLAYER_LED_CENTER,
                    true
                )
                .is_none()
        );

        // User disables speaker -> immediately restores headphones path.
        let disarm = tracker
            .next_ds5_effect_update(
                0.016,
                TriggerEffect::Off,
                TriggerEffect::Off,
                PLAYER_LED_CENTER,
                false,
            )
            .unwrap();
        assert_eq!(disarm.enable_bits1, 0x80);
        assert_eq!(disarm.audio_enable_bits, DS5_AUDIO_ROUTE_HEADPHONES);
        assert!(!tracker.was_speaker_routed());
    }

    #[test]
    fn controller_speaker_option_routing_and_fallback_integration() {
        let legacy: AppConfig = serde_json::from_str(r#"{"sfx_volume":0.8}"#).unwrap();
        assert!(legacy.controller_speaker);

        for allow_diff in [false, true] {
            for show_cal in [false, true] {
                let lay = options_layout_for(allow_diff, show_cal);
                assert!(((lay.base_y + lay.bh * 0.5) - 300.0).abs() < 0.5);
                assert!(lay.rumble_y < lay.speaker_y && lay.speaker_y < lay.win_y);
            }
        }

        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_speaker_opt_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");

        app.trigger_action(UiAction::OpenOptions);
        let btns = build_modal_buttons(
            app.modals.last().unwrap(),
            &app.assets,
            &app.renderer.bank,
            &app.renderer.fonts,
            &app.save,
            app.hdr_available,
            app.hdr_manual_calibration,
        );
        let spk_btn = btns
            .iter()
            .find(|b| b.id == "opt_speaker" && b.enabled)
            .unwrap();
        assert!(spk_btn.rect.contains(
            options_layout(false).bx + 30.0,
            options_layout(false).speaker_y + 8.0
        ));

        // Toggle off -> silent; toggle on -> queues BonusOneSound controller test without main sfx_log.
        let _ = app.audio.take_sfx_log();
        let _ = app.audio.take_controller_sfx();
        assert!(app.save.config.controller_speaker);
        app.trigger_action(UiAction::ToggleControllerSpeaker);
        assert!(!app.save.config.controller_speaker);
        assert!(!app.audio.controller_speaker_enabled);
        assert!(app.audio.take_controller_sfx().is_empty());
        assert!(app.audio.take_sfx_log().is_empty());

        app.trigger_action(UiAction::ToggleControllerSpeaker);
        assert!(app.save.config.controller_speaker);
        assert!(app.audio.controller_speaker_enabled);
        assert!(app.audio.take_sfx_log().is_empty());
        let test_q = app.audio.take_controller_sfx();
        assert_eq!(test_q.len(), 1);
        assert_eq!(test_q[0].0, "BonusOneSound");

        // When DualSense USB speaker is active, +100 chimes and gameplay controller cues
        // route exclusively to the controller speaker and are completely muted on the PC.
        app.audio.controller_speaker_active = true;
        app.play_random_bonus_sfx();
        let q = app.audio.take_controller_sfx();
        assert_eq!(q.len(), 1);
        assert!(q[0].0 == "BonusOneSound" || q[0].0 == "BonusTwoSound");
        assert!(app.audio.take_sfx_log().is_empty());

        let layout =
            crate::render::BoardLayout::compute(6, 6, crate::ui::hud::campaign_board_area());
        app.handle_sim_events(
            vec![
                crate::game::SimEvent::PlaySfx("AlarmBeepSound"),
                crate::game::SimEvent::PlaySfx("BlubThreeSound"),
                crate::game::SimEvent::PlaySfx("SwishSound"),
            ],
            layout,
        );
        let sim_q: Vec<String> = app
            .audio
            .take_controller_sfx()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(
            sim_q,
            vec!["AlarmBeepSound", "BlubThreeSound", "SwishSound"]
        );
        assert!(app.audio.take_sfx_log().is_empty());

        // Toggling speaker OFF while DualSense is connected routes all cues back to PC.
        app.trigger_action(UiAction::ToggleControllerSpeaker);
        assert!(!app.save.config.controller_speaker);
        assert!(!app.audio.controller_speaker_enabled);
        assert!(app.audio.take_controller_sfx().is_empty());
        app.play_random_bonus_sfx();
        app.handle_sim_events(
            vec![
                crate::game::SimEvent::PlaySfx("AlarmBeepSound"),
                crate::game::SimEvent::PlaySfx("BlubThreeSound"),
                crate::game::SimEvent::PlaySfx("SwishSound"),
            ],
            layout,
        );
        assert!(app.audio.take_controller_sfx().is_empty());
        assert_eq!(app.audio.take_sfx_log().len(), 4);

        // Toggling back ON with controller_speaker_active == false (Bluetooth / unplugged)
        // keeps falling back purely to main PC speakers.
        app.trigger_action(UiAction::ToggleControllerSpeaker);
        let _ = app.audio.take_controller_sfx();
        app.audio.controller_speaker_active = false;
        app.play_random_bonus_sfx();
        app.handle_sim_events(vec![crate::game::SimEvent::PlaySfx("SwishSound")], layout);
        assert!(app.audio.take_controller_sfx().is_empty());
        assert_eq!(app.audio.take_sfx_log().len(), 2);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn hold_trigger_fast_forward_speed_timer_frost_portals_and_west_gating() {
        use crate::game::{PieceShape, PieceType};

        // 1. AppConfig default & legacy JSON compatibility + Options layout placement.
        let legacy: AppConfig = serde_json::from_str(r#"{"sfx_volume":0.8}"#).unwrap();
        assert!(legacy.hold_trigger_fast_forward);
        assert!(AppConfig::default().hold_trigger_fast_forward);
        for allow_diff in [false, true] {
            for show_cal in [false, true] {
                let lay = options_layout_for(allow_diff, show_cal);
                assert!(((lay.base_y + lay.bh * 0.5) - 300.0).abs() < 0.5);
                assert!(lay.speaker_y < lay.hold_ff_y && lay.hold_ff_y < lay.win_y);
            }
        }

        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_hold_ff_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");

        // Verify opt_hold_ff button + toggle action in Options.
        app.trigger_action(UiAction::OpenOptions);
        let btns = build_modal_buttons(
            app.modals.last().unwrap(),
            &app.assets,
            &app.renderer.bank,
            &app.renderer.fonts,
            &app.save,
            app.hdr_available,
            app.hdr_manual_calibration,
        );
        let hold_btn = btns
            .iter()
            .find(|b| b.id == "opt_hold_ff" && b.enabled)
            .unwrap();
        assert!(hold_btn.rect.contains(
            options_layout(false).bx + 30.0,
            options_layout(false).hold_ff_y + 8.0
        ));
        assert!(app.save.config.hold_trigger_fast_forward);
        app.trigger_action(UiAction::ToggleHoldFastForward);
        assert!(!app.save.config.hold_trigger_fast_forward);
        app.trigger_action(UiAction::ToggleHoldFastForward);
        assert!(app.save.config.hold_trigger_fast_forward);
        app.trigger_action(UiAction::OptionsDone);

        // Helper level with Source (with delay on Medium/Hard), Frosted straight pipe,
        // Portal pair, and normal pipes (no Drain hit so flow keeps running across checks).
        let mk_tile =
            |x: usize, y: usize, shape, piece_type, dir, is_freeze, sec: Option<GameColor>| {
                TileDef {
                    x,
                    y,
                    shape,
                    piece_type,
                    direction: dir,
                    is_moveable: false,
                    can_rotate: false,
                    is_gate: false,
                    is_freeze,
                    is_magic: false,
                    secondary_color: sec,
                }
            };
        let make_test_level = || LevelDef {
            index: 10,
            title: "HoldFF".into(),
            description: String::new(),
            background_id: "NightHills".into(),
            liquid_color: GameColor::Blue,
            start_delay: 4.0,
            liquid_speed: 3.0,
            rotater_color: GameColor::Blue,
            mover_color: GameColor::Green,
            stationary_color: GameColor::Orange,
            gate_color: GameColor::Violet,
            freeze_color: GameColor::White,
            magic_color: GameColor::Yellow,
            par_moves: 1,
            par_pipes: 4,
            par_time_ms: 10_000,
            cols: 5,
            rows: 2,
            tiles: vec![
                mk_tile(0, 0, PieceShape::Spigot, PieceType::Source, 3, false, None),
                mk_tile(
                    1,
                    0,
                    PieceShape::Straight,
                    PieceType::FrozenPipe,
                    1,
                    true,
                    None,
                ),
                mk_tile(
                    2,
                    0,
                    PieceShape::Spigot,
                    PieceType::Portal,
                    1,
                    false,
                    Some(GameColor::Green),
                ),
                mk_tile(
                    3,
                    0,
                    PieceShape::Spigot,
                    PieceType::Portal,
                    3,
                    false,
                    Some(GameColor::Green),
                ),
                mk_tile(4, 0, PieceShape::Elbow, PieceType::Pipe, 2, false, None),
                mk_tile(0, 1, PieceShape::Block, PieceType::Blocker, 0, false, None),
                mk_tile(1, 1, PieceShape::Block, PieceType::Blocker, 0, false, None),
                mk_tile(2, 1, PieceShape::Block, PieceType::Blocker, 0, false, None),
                mk_tile(3, 1, PieceShape::Block, PieceType::Blocker, 0, false, None),
                mk_tile(4, 1, PieceShape::Drain, PieceType::Drain, 0, false, None),
            ],
            tutorials: Vec::new(),
        };

        // 2. Hold / release / re-hold across Easy, Medium, Hard + elapsed_ms + West gating + DualSense feel.
        for diff in [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard] {
            let mut sim = LevelSim::new(make_test_level(), diff);
            let _ = sim.start_level();
            let base_spd = sim.level.liquid_speed * 0.5;
            assert!((sim.base_speed() - base_spd).abs() < 1e-4);
            app.campaign_sim = Some(sim);
            app.screen = Screen::Playing;
            app.board_pop_elapsed = None;
            app.hud_anim = crate::ui::hud::HudAnimState::fully_visible();
            app.sync_gamepad_caps(true, true);

            // West/X is disabled while controller has triggers and hold_trigger_fast_forward is ON.
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::West));
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::West));
            assert!(!app.campaign_sim.as_ref().unwrap().is_accelerated);
            assert!(!app.campaign_sim.as_ref().unwrap().fast_forward_triggered);

            // Hold R2 -> speed 120.0, elapsed_ms pauses, DualSense Vibration + FLOW_CHASE.
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            assert!(app.gamepad_trigger_ff_held);
            {
                let s = app.campaign_sim.as_ref().unwrap();
                assert!(s.is_accelerated);
                assert!(s.fast_forward_triggered);
                assert!(!s.fast_forward_latched);
                assert!((s.current_speed - 120.0).abs() < 1e-4);
            }
            app.update(0.02);
            let fb_held = app.feedback_output();
            assert!(matches!(
                fb_held.right_trigger,
                TriggerEffect::Vibration { .. }
            ));
            assert!(fb_held.player_leds != PLAYER_LED_CENTER);

            let t_before_held = app.campaign_sim.as_ref().unwrap().elapsed_ms;
            app.update(0.05);
            app.update(0.05);
            let t_after_held = app.campaign_sim.as_ref().unwrap().elapsed_ms;
            assert!((t_after_held - t_before_held).abs() < 1e-3);

            // Release R2 -> drops back to base_speed (standard difficulty speed, incl. Easy),
            // elapsed_ms resumes, DualSense enters light mid-flow detent Weapon(2, 4, 2).
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
            assert!(!app.gamepad_trigger_ff_held);
            {
                let s = app.campaign_sim.as_ref().unwrap();
                assert!(!s.is_accelerated);
                assert!(s.fast_forward_triggered);
                assert!(!s.fast_forward_latched);
                assert!((s.current_speed - base_spd).abs() < 1e-4);
            }
            app.update(0.05);
            app.update(0.05);
            let t_after_rel = app.campaign_sim.as_ref().unwrap().elapsed_ms;
            assert!(t_after_rel > t_after_held + 90.0);
            let fb_rel = app.feedback_output();
            assert_eq!(
                fb_rel.right_trigger,
                TriggerEffect::Weapon {
                    start_zone: 2,
                    end_zone: 4,
                    strength: 2,
                }
            );

            // HUD FF button stays enabled after trigger release (until permanently latched).
            let play_btns = crate::ui::hud::build_playing_buttons(
                app.campaign_sim.as_ref(),
                None,
                false,
                &app.hud_anim,
            );
            assert!(play_btns.iter().any(|b| b.id == "btn_ff" && b.enabled));

            // Re-hold R2 -> back to 120.0 speed & Vibration, elapsed_ms pauses again.
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);
            assert!((app.campaign_sim.as_ref().unwrap().current_speed - 120.0).abs() < 1e-4);
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
        }

        // 3. Frosted pipe slowdown overrides while R2 is held and restores when R2 is released.
        {
            let mut frost_lvl = make_test_level();
            frost_lvl.start_delay = 0.0;
            frost_lvl.liquid_speed = 10.0; // base_speed = 5.0
            let mut sim = LevelSim::new(frost_lvl, Difficulty::Medium);
            let _ = sim.start_level();
            // Advance source to fill into the frosted pipe at (1, 0).
            for _ in 0..80 {
                let _ = sim.update(0.1);
                if sim.tiles[0][1].has_filled {
                    break;
                }
            }
            assert!(sim.tiles[0][1].has_filled);
            app.campaign_sim = Some(sim);
            app.screen = Screen::Playing;
            app.sync_gamepad_caps(true, true);

            // Start with trigger hold/release once so we measure normal speed through frost pipe.
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
            let prog0 = app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].progress;
            app.update(0.05);
            app.update(0.05);
            let prog_rel = app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].progress;
            let delta_rel = prog_rel - prog0;
            // Frost divisor = 8000 => rate = (5.0 / 8000.0) * 30 = 0.01875/sec => ~0.001875 per 0.1s.
            assert!(delta_rel > 0.0 && delta_rel < 0.01);

            // Holding R2 overrides frost slowdown (divisor = 1000, speed = 120 => rate = 3.6/sec).
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            app.update(0.05);
            app.update(0.05);
            let prog_held = app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].progress;
            assert!(prog_held - prog_rel > 0.25);

            // Releasing R2 mid-frost-pipe restores frost slowdown (if still filling).
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
            if !app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].completed {
                let p_before = app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].progress;
                app.update(0.05);
                let p_after = app.campaign_sim.as_ref().unwrap().tiles[0][1].fills[0].progress;
                assert!(p_after - p_before < 0.01);
            }
        }

        // 4. Portal behavior unchanged: 5s timer before fast-forward triggered, no 5s timer after.
        {
            let portal_lvl = |cols: usize| {
                let mut l = make_test_level();
                l.cols = cols;
                l.rows = 1;
                l.start_delay = 0.0;
                l.liquid_speed = 20.0;
                l.tiles = vec![
                    mk_tile(0, 0, PieceShape::Spigot, PieceType::Source, 3, false, None),
                    mk_tile(
                        1,
                        0,
                        PieceShape::Spigot,
                        PieceType::Portal,
                        1,
                        false,
                        Some(GameColor::Green),
                    ),
                    mk_tile(
                        2,
                        0,
                        PieceShape::Spigot,
                        PieceType::Portal,
                        3,
                        false,
                        Some(GameColor::Green),
                    ),
                    mk_tile(3, 0, PieceShape::Drain, PieceType::Drain, 1, false, None),
                ];
                l
            };

            let mut sim_untouched = LevelSim::new(portal_lvl(4), Difficulty::Medium);
            let _ = sim_untouched.start_level();
            for _ in 0..120 {
                let _ = sim_untouched.update(0.1);
                if sim_untouched.tiles[0][2].timer.is_some() {
                    break;
                }
            }
            assert!(sim_untouched.tiles[0][2].timer.is_some());

            // With hold-trigger triggered and then released before portal entry, portal still flows immediately.
            let mut sim_rel = LevelSim::new(portal_lvl(4), Difficulty::Medium);
            let _ = sim_rel.start_level();
            let _ = sim_rel.set_trigger_fast_forward(true);
            let _ = sim_rel.set_trigger_fast_forward(false);
            assert!(!sim_rel.is_accelerated && sim_rel.fast_forward_triggered);
            for _ in 0..120 {
                let _ = sim_rel.update(0.1);
                if sim_rel.tiles[0][2].has_filled {
                    break;
                }
            }
            assert!(sim_rel.tiles[0][2].has_filled);
            assert!(sim_rel.tiles[0][2].timer.is_none());
        }

        // 5. West fallback when pad lacks triggers, and latch mode when hold option is OFF.
        {
            let mut l = make_test_level();
            l.start_delay = 0.0;
            app.campaign_sim = Some(LevelSim::new(l.clone(), Difficulty::Medium));
            let _ = app.campaign_sim.as_mut().unwrap().start_level();
            app.screen = Screen::Playing;
            app.sync_gamepad_caps(true, false); // triggerless pad
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::West));
            assert!(app.campaign_sim.as_ref().unwrap().fast_forward_latched);
            assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);

            // Turn hold option OFF with trigger-capable pad -> both R2 (even after release) and West latch.
            app.save.config.hold_trigger_fast_forward = false;
            app.sync_gamepad_caps(true, true);
            app.campaign_sim = Some(LevelSim::new(l.clone(), Difficulty::Medium));
            let _ = app.campaign_sim.as_mut().unwrap().start_level();
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
            assert!(app.campaign_sim.as_ref().unwrap().fast_forward_latched);
            assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);

            app.campaign_sim = Some(LevelSim::new(l, Difficulty::Medium));
            let _ = app.campaign_sim.as_mut().unwrap().start_level();
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::West));
            assert!(app.campaign_sim.as_ref().unwrap().fast_forward_latched);
            assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);
        }

        // 6. Safety cutoffs: PauseGame, focus loss, and pad disconnect release held trigger FF.
        app.save.config.hold_trigger_fast_forward = true;
        app.sync_gamepad_caps(true, true);
        for cutoff in 0..3 {
            let mut l = make_test_level();
            l.start_delay = 0.0;
            app.campaign_sim = Some(LevelSim::new(l, Difficulty::Medium));
            let _ = app.campaign_sim.as_mut().unwrap().start_level();
            app.screen = Screen::Playing;
            app.set_window_focused(true);
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
            assert!(app.campaign_sim.as_ref().unwrap().is_accelerated);
            match cutoff {
                0 => app.trigger_action(UiAction::PauseGame),
                1 => app.set_window_focused(false),
                _ => app.sync_gamepad_caps(false, false),
            }
            assert!(!app.gamepad_trigger_ff_held);
            assert!(!app.campaign_sim.as_ref().unwrap().is_accelerated);
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn xbox_trigger_rumble_water_release_ramp_flow_leaks_and_cutoffs() {
        let mut fb = GamepadFeedback::new();

        // Rest -> silent.
        let rest = fb.update(0.02, base_ctx(Screen::Playing));
        assert_eq!(
            (rest.trigger_rumble_left, rest.trigger_rumble_right),
            (0, 0)
        );

        // Pre-release squeeze ramp (below 0.08 deadzone is silent; rises monotonically to TRIGGER_PRESS).
        let mut ctx = base_ctx(Screen::Playing);
        ctx.fast_forward_available = true;
        ctx.right_trigger_depth = 0.05;
        assert_eq!(fb.update(0.02, ctx).trigger_rumble_right, 0);

        ctx.path_complete = true;
        ctx.right_trigger_depth = 0.20;
        let ready_low = fb.update(0.02, ctx).trigger_rumble_right;
        ctx.right_trigger_depth = 0.45;
        let ready_hi = fb.update(0.02, ctx).trigger_rumble_right;
        assert!(ready_low > 0 && ready_hi > ready_low);

        // Released mid-flow whisper is gentler than initial path_complete tension.
        ctx.fast_forward_triggered = true;
        let resurge_hi = fb.update(0.02, ctx).trigger_rumble_right;
        assert!(resurge_hi > 0 && resurge_hi < ready_hi);

        // Warning guard before path_complete is stronger than ready ramp at full squeeze.
        ctx.fast_forward_triggered = false;
        ctx.path_complete = false;
        let mut guard_peak = 0u16;
        for _ in 0..8 {
            guard_peak = guard_peak.max(fb.update(0.02, ctx).trigger_rumble_right);
        }
        assert!(guard_peak > ready_hi);

        // Initial vs re-surge valve release pulse decay cleanly while right-isolated.
        fb = GamepadFeedback::new();
        fb.on_valve_release(true);
        let init_kick = fb.update(0.01, base_ctx(Screen::Playing));
        assert_eq!(init_kick.trigger_rumble_left, 0);
        assert!(init_kick.trigger_rumble_right > (u16::MAX / 2));
        for _ in 0..5 {
            fb.update(0.02, base_ctx(Screen::Playing));
        }
        assert_eq!(
            fb.update(0.02, base_ctx(Screen::Playing))
                .trigger_rumble_right,
            0
        );

        fb.on_valve_release(false);
        let resurge_kick = fb.update(0.01, base_ctx(Screen::Playing));
        assert!(resurge_kick.trigger_rumble_right > 0);
        assert!(resurge_kick.trigger_rumble_right < init_kick.trigger_rumble_right);

        // Sustained rushing flow when fast-forwarding -> moderate RT buzz, LT silent.
        let mut ff_ctx = base_ctx(Screen::Playing);
        ff_ctx.fast_forward_active = true;
        let rush = fb.update(0.02, ff_ctx);
        assert_eq!(rush.trigger_rumble_left, 0);
        assert!(rush.trigger_rumble_right > 10_000);

        // Leak while fast-forwarding -> choppy double-trigger surge above clean flow.
        ff_ctx.has_active_leaks = true;
        let leak_ff = fb.update(0.02, ff_ctx);
        assert!(leak_ff.trigger_rumble_left > 0);
        assert!(leak_ff.trigger_rumble_right > rush.trigger_rumble_right);

        // Non-FF active leak feedback decays over time.
        let mut leak_ctx = base_ctx(Screen::Playing);
        leak_ctx.has_active_leaks = true;
        fb.on_leak_erupt();
        let leak_norm_0 = fb.update(0.02, leak_ctx);
        assert!(leak_norm_0.trigger_rumble_left > 0 && leak_norm_0.trigger_rumble_right > 0);
        let leak_norm_later = step_feedback(&mut fb, leak_ctx, 50, 0.05);
        assert_eq!(
            (
                leak_norm_later.trigger_rumble_left,
                leak_norm_later.trigger_rumble_right
            ),
            (0, 0)
        );

        // Editor trigger taps isolate Left vs Right trigger; Alarm pulses right trigger.
        fb = GamepadFeedback::new();
        fb.on_editor_trigger_rotate(false);
        let ed_lt = fb.update(0.01, base_ctx(Screen::Editor));
        assert!(ed_lt.trigger_rumble_left > 0 && ed_lt.trigger_rumble_right == 0);
        let _ = step_feedback(&mut fb, base_ctx(Screen::Editor), 3, 0.02);
        fb.on_editor_trigger_rotate(true);
        let ed_rt = fb.update(0.01, base_ctx(Screen::Editor));
        assert!(ed_rt.trigger_rumble_left == 0 && ed_rt.trigger_rumble_right > 0);

        fb = GamepadFeedback::new();
        fb.on_alarm_pulse();
        let alarm = fb.update(0.01, base_ctx(Screen::Playing));
        assert_eq!(alarm.trigger_rumble_left, 0);
        assert!(alarm.trigger_rumble_right > 0);

        // Safety cutoffs clear both continuous rumble and queued trigger impulses.
        for cutoff in [
            FeedbackContext {
                rumble_enabled: false,
                ..ff_ctx
            },
            FeedbackContext {
                window_focused: false,
                ..ff_ctx
            },
            FeedbackContext {
                modal_open: true,
                ..ff_ctx
            },
            FeedbackContext {
                screen: Screen::Paused,
                ..ff_ctx
            },
        ] {
            fb.on_valve_release(true);
            let cleared = fb.update(0.01, cutoff);
            assert_eq!(
                (cleared.trigger_rumble_left, cleared.trigger_rumble_right),
                (0, 0)
            );
        }

        fb.on_valve_release(true);
        fb.stop_rumble();
        assert_eq!(
            (
                fb.current_output().trigger_rumble_left,
                fb.current_output().trigger_rumble_right
            ),
            (0, 0)
        );
        fb.on_valve_release(true);
        fb.on_focus_lost();
        assert_eq!(
            (
                fb.current_output().trigger_rumble_left,
                fb.current_output().trigger_rumble_right
            ),
            (0, 0)
        );
    }

    #[test]
    fn pad_output_tracker_throttles_and_stops_xbox_trigger_rumble() {
        let mut tracker = PadOutputTracker::default();

        // Idle zero stays silent without USB/HID traffic.
        assert!(tracker.next_trigger_rumble_update(0.016, 0, 0).is_none());

        // First non-zero sends immediately with RUMBLE_SAFETY_TIMEOUT_MS.
        assert_eq!(
            tracker.next_trigger_rumble_update(0.016, 0, 18_000),
            Some((0, 18_000, RUMBLE_SAFETY_TIMEOUT_MS))
        );

        // Minor variation below threshold within refresh interval is suppressed.
        assert!(
            tracker
                .next_trigger_rumble_update(0.016, 0, 18_500)
                .is_none()
        );

        // Large jump triggers immediate update.
        assert_eq!(
            tracker.next_trigger_rumble_update(0.016, 0, 25_000),
            Some((0, 25_000, RUMBLE_SAFETY_TIMEOUT_MS))
        );

        // Keepalive refresh fires after RUMBLE_REFRESH_INTERVAL_SECS even if unchanged.
        assert!(
            tracker
                .next_trigger_rumble_update(0.02, 0, 25_000)
                .is_none()
        );
        assert_eq!(
            tracker.next_trigger_rumble_update(0.025, 0, 25_000),
            Some((0, 25_000, RUMBLE_SAFETY_TIMEOUT_MS))
        );

        // Dropping to zero sends a single stop packet, then stays silent.
        assert_eq!(
            tracker.next_trigger_rumble_update(0.016, 0, 0),
            Some((0, 0, 0))
        );
        assert!(tracker.next_trigger_rumble_update(0.016, 0, 0).is_none());

        // Resetting rumble allows immediate fresh start cleanly.
        assert_eq!(
            tracker.next_trigger_rumble_update(0.016, 10_000, 0),
            Some((10_000, 0, RUMBLE_SAFETY_TIMEOUT_MS))
        );
        tracker.reset_rumble();
        assert!(tracker.next_trigger_rumble_update(0.016, 0, 0).is_none());
    }

    #[test]
    fn xbox_trigger_rumble_app_integration_with_hold_fast_forward_and_editor() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_xbox_tr_app_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");

        // Launch a campaign level cleanly into started Playing state.
        let mut level = app.assets.campaign_levels[0].clone();
        level.tutorials.clear();
        let mut sim = LevelSim::new(level, Difficulty::Medium);
        let _ = sim.start_level();
        app.campaign_sim = Some(sim);
        app.screen = Screen::Playing;
        app.board_pop_elapsed = None;
        app.sync_gamepad_caps(true, true);

        // Pre-release analog squeeze builds right-trigger feedback.
        app.set_gamepad_trigger_depths(0.0, 0.35);
        app.update(0.02);
        let squeeze = app.feedback_output();
        assert!(squeeze.trigger_rumble_right > 0);
        assert_eq!(squeeze.trigger_rumble_left, 0);

        // Engaging R2 fires initial valve release pulse + sustained rushing flow.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
        app.update(0.01);
        let initial_kick = app.feedback_output().trigger_rumble_right;
        assert!(initial_kick > (u16::MAX / 2));

        // Release R2 -> drops to idle zero when depth returns to 0.
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::RightTrigger));
        app.set_gamepad_trigger_depths(0.0, 0.0);
        for _ in 0..5 {
            app.update(0.02);
        }
        assert_eq!(app.feedback_output().trigger_rumble_right, 0);

        // Re-hold R2 -> fires lighter mid-flow re-surge kick.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
        app.update(0.01);
        let resurge_kick = app.feedback_output().trigger_rumble_right;
        assert!(resurge_kick > 0 && resurge_kick < initial_kick);

        // Focus loss immediately zeroes trigger rumble and depth.
        app.set_window_focused(false);
        assert_eq!(app.gamepad_trigger_depths, (0.0, 0.0));
        assert_eq!(app.feedback_output().trigger_rumble_right, 0);

        // Editor L2/R2 rotation pulses corresponding LT/RT impulse motors.
        app.set_window_focused(true);
        app.custom_packs.packs = vec![crate::custom::LoadedPack {
            id: "xbox_ed_pack".to_string(),
            path: std::path::PathBuf::new(),
            source: crate::custom::PackSource::UserDir,
            writable: true,
            pack: crate::game::level_io::CustomPackFile {
                meta: crate::game::level_io::CustomPackMeta {
                    name: "Xbox Test".to_string(),
                    author: "Tester".to_string(),
                    description: String::new(),
                },
                levels: vec![crate::game::level_io::default_starter_level(1)],
            },
        }];
        app.custom_hub.selected_pack = 0;
        app.custom_hub.selected_level = 0;
        app.open_editor_for_selected_level();
        app.editor_gamepad_zone = crate::ui::EditorGamepadZone::Canvas;
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftTrigger));
        app.update(0.01);
        assert!(app.feedback_output().trigger_rumble_left > 0);
        for _ in 0..4 {
            app.update(0.02);
        }
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
        app.update(0.01);
        assert!(app.feedback_output().trigger_rumble_right > 0);

        // Disabling controller rumble suppresses all trigger rumble output.
        app.save.config.rumble = false;
        app.update(0.01);
        assert_eq!(
            (
                app.feedback_output().trigger_rumble_left,
                app.feedback_output().trigger_rumble_right
            ),
            (0, 0)
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
