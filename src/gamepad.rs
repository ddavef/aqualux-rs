// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use crate::game::{GameColor, Trophy};
use crate::ui::Screen;
use sdl3_sys::events::{
    SDL_EVENT_GAMEPAD_ADDED, SDL_EVENT_GAMEPAD_REMOVED, SDL_Event, SDL_PollEvent,
};
use sdl3_sys::gamepad::{
    SDL_CloseGamepad, SDL_GAMEPAD_AXIS_LEFT_TRIGGER, SDL_GAMEPAD_AXIS_LEFTX,
    SDL_GAMEPAD_AXIS_LEFTY, SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, SDL_GAMEPAD_BUTTON_DPAD_DOWN,
    SDL_GAMEPAD_BUTTON_DPAD_LEFT, SDL_GAMEPAD_BUTTON_DPAD_RIGHT, SDL_GAMEPAD_BUTTON_DPAD_UP,
    SDL_GAMEPAD_BUTTON_EAST, SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, SDL_GAMEPAD_BUTTON_NORTH,
    SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, SDL_GAMEPAD_BUTTON_SOUTH, SDL_GAMEPAD_BUTTON_START,
    SDL_GAMEPAD_BUTTON_WEST, SDL_Gamepad, SDL_GetGamepadAxis, SDL_GetGamepadButton,
    SDL_GetGamepads, SDL_OpenGamepad, SDL_RumbleGamepad, SDL_SetGamepadLED,
};
use sdl3_sys::hints::{
    SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, SDL_HINT_JOYSTICK_ENHANCED_REPORTS, SDL_SetHint,
};
use sdl3_sys::init::{SDL_INIT_GAMEPAD, SDL_InitSubSystem, SDL_QuitSubSystem};
use sdl3_sys::joystick::SDL_JoystickID;
use sdl3_sys::stdinc::SDL_free;

const DEFAULT_LED_RGB: (f32, f32, f32) = (20.0, 136.0, 255.0);
const LED_UPDATE_INTERVAL_SECS: f32 = 0.033;
const RUMBLE_REFRESH_INTERVAL_SECS: f32 = 0.040;
const RUMBLE_SAFETY_TIMEOUT_MS: u32 = 180;
const RUMBLE_CHANGE_THRESHOLD: u16 = 2000;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackOutput {
    pub led_rgb: (u8, u8, u8),
    pub rumble_low: u16,
    pub rumble_high: u16,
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedbackContext {
    pub screen: Screen,
    pub window_focused: bool,
    pub rumble_enabled: bool,
    pub liquid_color: Option<GameColor>,
    pub countdown_warning_red: bool,
    pub countdown_urgent: bool,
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
        self.alarm_flash = 0.25;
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
        self.leak_active = false;
        self.leak_elapsed = 0.0;
        self.last_output.rumble_low = 0;
        self.last_output.rumble_high = 0;
    }

    pub fn on_focus_lost(&mut self) {
        self.pulse = None;
        self.last_output.rumble_low = 0;
        self.last_output.rumble_high = 0;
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
        let out = FeedbackOutput {
            led_rgb: to_u8_rgb(self.led_rgb),
            rumble_low,
            rumble_high,
        };
        self.last_output = out;
        out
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
        if low == 0 && high == 0 {
            if self.last_rumble != (0, 0) {
                self.last_rumble = (0, 0);
                self.rumble_elapsed = 0.0;
                return Some((0, 0, 0));
            }
            return None;
        }
        self.rumble_elapsed += dt.max(0.0);
        if self.last_rumble == (0, 0)
            || low.abs_diff(self.last_rumble.0) >= RUMBLE_CHANGE_THRESHOLD
            || high.abs_diff(self.last_rumble.1) >= RUMBLE_CHANGE_THRESHOLD
            || self.rumble_elapsed >= RUMBLE_REFRESH_INTERVAL_SECS
        {
            self.last_rumble = (low, high);
            self.rumble_elapsed = 0.0;
            return Some((low, high, RUMBLE_SAFETY_TIMEOUT_MS));
        }
        None
    }

    fn reset_rumble(&mut self) {
        self.last_rumble = (0, 0);
        self.rumble_elapsed = 0.0;
    }
}

struct ConnectedPad {
    id: SDL_JoystickID,
    raw: *mut SDL_Gamepad,
    tracker: PadOutputTracker,
}

pub struct SdlGamepadHost {
    pads: Vec<ConnectedPad>,
    input: GamepadInputTracker,
}

impl SdlGamepadHost {
    pub fn try_init() -> Option<Self> {
        // SAFETY: Setting hints and initializing only SDL's gamepad subsystem (never video)
        // does not touch winit's display connection and degrades cleanly if SDL init fails.
        unsafe {
            SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            SDL_SetHint(SDL_HINT_JOYSTICK_ENHANCED_REPORTS, c"1".as_ptr());
            if !SDL_InitSubSystem(SDL_INIT_GAMEPAD) {
                return None;
            }
        }
        let mut host = Self {
            pads: Vec::new(),
            input: GamepadInputTracker::default(),
        };
        host.open_existing_gamepads();
        Some(host)
    }

    pub fn reset_input(&mut self) {
        self.input.reset();
    }

    pub fn poll_input(&mut self, dt: f32, focused: bool) -> Vec<GamepadEvent> {
        self.poll_events();
        if !focused || self.pads.is_empty() {
            self.input.reset();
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
        self.input.update(dt, snap)
    }

    fn poll_events(&mut self) {
        let mut ev = std::mem::MaybeUninit::<SDL_Event>::zeroed();
        // SAFETY: `SDL_PollEvent` writes an initialized `SDL_Event` when returning `true`.
        while unsafe { SDL_PollEvent(ev.as_mut_ptr()) } {
            let ev = unsafe { ev.assume_init() };
            let ev_type = unsafe { ev.r#type };
            if ev_type == SDL_EVENT_GAMEPAD_ADDED.0 {
                let id = unsafe { ev.gdevice.which };
                self.open_pad(id);
            } else if ev_type == SDL_EVENT_GAMEPAD_REMOVED.0 {
                let id = unsafe { ev.gdevice.which };
                self.close_pad(id);
            }
        }
    }

    pub fn apply_feedback(&mut self, dt: f32, out: FeedbackOutput) {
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
        }
    }

    pub fn stop_all_rumble(&mut self) {
        for pad in &mut self.pads {
            // SAFETY: `pad.raw` is a valid opened `SDL_Gamepad` handle owned by `self.pads`.
            unsafe {
                SDL_RumbleGamepad(pad.raw, 0, 0, 0);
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
        self.pads.push(ConnectedPad {
            id,
            raw,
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
        self.stop_all_rumble();
        for pad in self.pads.drain(..) {
            // SAFETY: Every handle in `self.pads` was opened via `SDL_OpenGamepad`.
            unsafe {
                SDL_CloseGamepad(pad.raw);
            }
        }
        // SAFETY: Matches the `SDL_InitSubSystem(SDL_INIT_GAMEPAD)` call in `try_init`.
        unsafe {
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
            liquid_color: None,
            countdown_warning_red: false,
            countdown_urgent: false,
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
}
