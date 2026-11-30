// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use crate::game::GameColor;
use crate::gamepad::{GamepadButton, GamepadDir, GamepadEvent};
use crate::render::hdr::{HDR_PAPER_WHITE_MAX, HDR_PAPER_WHITE_MIN, HDR_PEAK_MAX, HDR_PEAK_MIN};
use crate::render::{Canvas, Rect};
use crate::ui::modals::options_layout_for;
use crate::ui::title::TitleSubmenu;
use crate::ui::trophy_room::trophy_room_slot_entries;
use crate::ui::widgets::{ModalState, UiAction, UiButton};
use crate::ui::{EditorGamepadZone, GameApp, InputMode, Screen};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionsSliderKind {
    Sfx,
    Music,
    HdrPaperWhite,
    HdrPeak,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum UiNavTarget {
    Action(UiAction),
    Slider(OptionsSliderKind),
    TrophyInspect(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct UiNavItem {
    pub id: &'static str,
    pub rect: Rect,
    pub target: UiNavTarget,
    pub hover_sfx: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiNavContext {
    Modal { depth: usize, tag: u8 },
    Title(TitleSubmenu),
    CustomHub,
    EditorUi,
    Paused,
    Summary,
    Champion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiFocusStyle {
    FloatingText,
    Slider,
    AquaFrame,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct UiFocusRender {
    pub rect: Rect,
    pub style: UiFocusStyle,
    pub alpha: f32,
    pub scale: f32,
    pub settle: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct UiFocusState {
    pub context: UiNavContext,
    pub target: UiNavTarget,
    pub id: &'static str,
    pub rect: Rect,
    pub display_rect: Rect,
    pub style: UiFocusStyle,
    pub settle: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoardCursorMode {
    Holding,
    Rotatable(GameColor),
    Movable(GameColor),
    Locked,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BoardCursorVisual {
    pub grid_x: f32,
    pub grid_y: f32,
    pub target: (usize, usize),
    pub settle: f32,
    pub appear_age: f32,
}

pub(crate) fn focus_style_for(context: UiNavContext, target: &UiNavTarget) -> UiFocusStyle {
    if matches!(target, UiNavTarget::Slider(_)) {
        return UiFocusStyle::Slider;
    }
    match context {
        UiNavContext::Title(_)
        | UiNavContext::Paused
        | UiNavContext::Summary
        | UiNavContext::Champion => UiFocusStyle::FloatingText,
        UiNavContext::Modal { .. } | UiNavContext::CustomHub | UiNavContext::EditorUi => {
            UiFocusStyle::AquaFrame
        }
    }
}

fn rect_center(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn edge_gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    if a1 >= b0 && b1 >= a0 {
        0.0
    } else {
        (b0 - a1).max(a0 - b1)
    }
}

fn button_to_nav(btn: UiButton) -> UiNavItem {
    UiNavItem {
        id: btn.id,
        rect: btn.rect,
        target: UiNavTarget::Action(btn.action),
        hover_sfx: btn.hover_sfx,
    }
}

fn modal_tag(m: &ModalState) -> u8 {
    match m {
        ModalState::Options { .. } => 1,
        ModalState::Difficulty { .. } => 2,
        ModalState::InGameDifficulty { .. } => 3,
        ModalState::Profile { .. } => 4,
        ModalState::EnterName { .. } => 5,
        ModalState::TextPrompt { .. } => 6,
        ModalState::Question { .. } => 7,
        ModalState::Award { .. } => 8,
        ModalState::LevelProps(_) => 9,
        ModalState::TrophyRoom { page, .. } => 10u8.saturating_add(*page as u8),
        ModalState::EndlessSetup(_) => 30,
    }
}

pub(crate) fn spatial_step(
    items: &[UiNavItem],
    cur_idx: usize,
    dir: GamepadDir,
    wrap_vertical: bool,
) -> Option<usize> {
    if items.len() <= 1 || cur_idx >= items.len() {
        return None;
    }
    let cur = items[cur_idx].rect;
    let (cx, cy) = rect_center(cur);
    let mut best: Option<(f32, usize)> = None;

    for (i, item) in items.iter().enumerate() {
        if i == cur_idx {
            continue;
        }
        let r = item.rect;
        let (nx, ny) = rect_center(r);
        let in_dir = match dir {
            GamepadDir::Up => ny < cy - 2.0,
            GamepadDir::Down => ny > cy + 2.0,
            GamepadDir::Left => nx < cx - 2.0,
            GamepadDir::Right => nx > cx + 2.0,
        };
        if !in_dir {
            continue;
        }
        let (primary, cross_gap, cross_center) = match dir {
            GamepadDir::Up | GamepadDir::Down => (
                (ny - cy).abs(),
                edge_gap(cur.x, cur.x + cur.w, r.x, r.x + r.w),
                (nx - cx).abs(),
            ),
            GamepadDir::Left | GamepadDir::Right => (
                (nx - cx).abs(),
                edge_gap(cur.y, cur.y + cur.h, r.y, r.y + r.h),
                (ny - cy).abs(),
            ),
        };
        let max_v_gap = if wrap_vertical { 20.0 } else { 180.0 };
        if matches!(dir, GamepadDir::Up | GamepadDir::Down) && cross_gap > max_v_gap {
            continue;
        }
        let score = primary + cross_gap * 3.5 + cross_center * 0.25;
        if best.is_none_or(|(b, _)| score < b) {
            best = Some((score, i));
        }
    }

    if let Some((_, idx)) = best {
        return Some(idx);
    }
    if wrap_vertical && matches!(dir, GamepadDir::Up | GamepadDir::Down) {
        return items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                edge_gap(cur.x, cur.x + cur.w, item.rect.x, item.rect.x + item.rect.w) <= 20.0
            })
            .max_by(|(_, a), (_, b)| {
                let ay = rect_center(a.rect).1;
                let by = rect_center(b.rect).1;
                if dir == GamepadDir::Up {
                    ay.total_cmp(&by)
                } else {
                    by.total_cmp(&ay)
                }
            })
            .map(|(i, _)| i)
            .filter(|&i| i != cur_idx);
    }
    None
}

fn scale_u8_alpha(base: f32, factor: f32) -> u8 {
    (base * factor).round().clamp(0.0, 255.0) as u8
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn damp_rect(cur: Rect, target: Rect, t: f32) -> Rect {
    if (cur.x - target.x).abs() <= 0.25
        && (cur.y - target.y).abs() <= 0.25
        && (cur.w - target.w).abs() <= 0.25
        && (cur.h - target.h).abs() <= 0.25
    {
        return target;
    }
    Rect::new(
        lerp_f32(cur.x, target.x, t),
        lerp_f32(cur.y, target.y, t),
        lerp_f32(cur.w, target.w, t),
        lerp_f32(cur.h, target.h, t),
    )
}

type RgbTriplet = ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8));

fn liquid_cursor_palette(color: GameColor) -> RgbTriplet {
    match color {
        GameColor::Blue => ((0x3A, 0xD4, 0xFF), (0x92, 0xF2, 0xFF), (0xD6, 0xFB, 0xFF)),
        GameColor::Green => ((0x38, 0xE8, 0x9C), (0x9C, 0xFF, 0xD2), (0xDB, 0xFF, 0xEE)),
        GameColor::Violet => ((0xB2, 0x7A, 0xFF), (0xDB, 0xBC, 0xFF), (0xF1, 0xE4, 0xFF)),
        GameColor::Red => ((0xFF, 0x62, 0x7A), (0xFF, 0xAE, 0xBC), (0xFF, 0xDE, 0xE5)),
        GameColor::Orange => ((0xFF, 0x9F, 0x45), (0xFF, 0xD2, 0x98), (0xFF, 0xEE, 0xD2)),
        GameColor::Yellow => ((0xFF, 0xDF, 0x52), (0xFF, 0xF1, 0x9E), (0xFF, 0xFA, 0xD6)),
        GameColor::White | GameColor::Grey => {
            ((0x72, 0xDE, 0xFF), (0xCD, 0xF4, 0xFF), (0xEC, 0xFC, 0xFF))
        }
    }
}

pub(crate) fn draw_gamepad_ui_focus(canvas: &mut Canvas, focus: UiFocusRender, time: f32) {
    if focus.alpha <= 0.004 || focus.scale <= 0.01 {
        return;
    }
    let rect = focus.rect;
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let start = canvas.cmds.len();
    let pulse = 0.5 + 0.5 * (time * 4.2).sin();
    let bloom = focus.settle.clamp(0.0, 1.0);
    let bloom = bloom * bloom;

    match focus.style {
        UiFocusStyle::FloatingText => {
            let pad_x = 14.0 + pulse * 1.6 + bloom * 3.0;
            let pad_y = 3.5 + pulse * 0.8 + bloom * 1.2;
            let pill = Rect::new(
                rect.x - pad_x,
                rect.y - pad_y,
                rect.w + pad_x * 2.0,
                rect.h + pad_y * 2.0,
            );
            let radius = (pill.h * 0.5).clamp(10.0, 22.0);
            let glow_fill_a = scale_u8_alpha(92.0 + pulse * 30.0 + bloom * 32.0, 1.0);
            let glow_halo_a = scale_u8_alpha(145.0 + pulse * 45.0 + bloom * 50.0, 1.0);
            canvas.draw_rounded_glow(
                pill,
                radius,
                (0x1B, 0x7A, 0xC8, glow_fill_a),
                Some((0x50, 0xDF, 0xFF, glow_halo_a, 2.2)),
                11.0 + bloom * 5.0,
            );
            let rim_a = scale_u8_alpha(185.0 + pulse * 30.0 + bloom * 15.0, 1.0);
            canvas.draw_rounded_rect(
                pill,
                radius,
                (0x12, 0x4D, 0x8F, 72),
                Some((0x72, 0xEC, 0xFF, rim_a, 1.5)),
            );
            let spec_h = (pill.h * 0.34).clamp(4.0, 10.0);
            let inset_x = (radius * 0.55).max(6.0);
            let spec = Rect::new(
                pill.x + inset_x,
                pill.y + 2.5,
                (pill.w - inset_x * 2.0).max(4.0),
                spec_h,
            );
            canvas.draw_rounded_rect(
                spec,
                (spec_h * 0.5).clamp(2.0, 6.0),
                (0xD8, 0xF8, 0xFF, scale_u8_alpha(38.0 + pulse * 14.0, 1.0)),
                None,
            );
            let bob = (time * 4.2).sin() * 2.2;
            let glow_r = 15.0 + pulse * 2.5 + bloom * 3.5;
            let orb_r = 9.5 + pulse * 1.4 + bloom * 2.2;
            for ox in [pill.x - 5.0 - bob, pill.x + pill.w + 5.0 + bob] {
                canvas.draw_tinted_glow(
                    ox,
                    cy,
                    glow_r,
                    (0x46, 0xDC, 0xFF, scale_u8_alpha(175.0 + bloom * 55.0, 1.0)),
                );
                canvas.draw_tinted_orb(ox, cy, orb_r, (0xCA, 0xF8, 0xFF, 240));
            }
        }
        UiFocusStyle::Slider => {
            let pad = 3.5 + pulse * 1.1 + bloom * 2.0;
            let outer = Rect::new(
                rect.x - pad,
                rect.y - pad,
                rect.w + pad * 2.0,
                rect.h + pad * 2.0,
            );
            let radius = (outer.h * 0.42).clamp(6.0, 14.0);
            canvas.draw_rounded_glow(
                outer,
                radius,
                (
                    0xFF,
                    0xD8,
                    0x48,
                    scale_u8_alpha(30.0 + pulse * 14.0 + bloom * 10.0, 1.0),
                ),
                Some((
                    0xFF,
                    0xE2,
                    0x62,
                    scale_u8_alpha(165.0 + pulse * 35.0 + bloom * 15.0, 1.0),
                    2.5,
                )),
                9.5 + bloom * 4.0,
            );
            canvas.draw_rounded_rect(outer, radius, (0, 0, 0, 0), Some((6, 18, 44, 210, 3.6)));
            canvas.draw_rounded_rect(
                outer,
                radius,
                (0, 0, 0, 0),
                Some((0xFF, 0xEE, 0x86, 245, 1.8)),
            );

            let nudge = pulse * 1.8;
            let lx = outer.x - 5.5 - nudge;
            let rx = outer.x + outer.w + 5.5 + nudge;
            let sz = 5.2;
            let gold = (0xFF, 0xEE, 0x80, 248);
            let shadow = (6, 18, 44, 210);
            canvas.draw_tinted_glow(lx - sz * 0.5, cy, 12.5, (0xFF, 0xDF, 0x58, 130));
            canvas.draw_tinted_glow(rx + sz * 0.5, cy, 12.5, (0xFF, 0xDF, 0x58, 130));
            canvas.draw_line(lx - sz, cy, lx, cy - sz, 3.8, shadow);
            canvas.draw_line(lx - sz, cy, lx, cy + sz, 3.8, shadow);
            canvas.draw_line(rx + sz, cy, rx, cy - sz, 3.8, shadow);
            canvas.draw_line(rx + sz, cy, rx, cy + sz, 3.8, shadow);
            canvas.draw_line(lx - sz, cy, lx, cy - sz, 2.0, gold);
            canvas.draw_line(lx - sz, cy, lx, cy + sz, 2.0, gold);
            canvas.draw_line(rx + sz, cy, rx, cy - sz, 2.0, gold);
            canvas.draw_line(rx + sz, cy, rx, cy + sz, 2.0, gold);
        }
        UiFocusStyle::AquaFrame => {
            let pad = 3.5 + pulse * 1.2 + bloom * 2.2;
            let outer = Rect::new(
                rect.x - pad,
                rect.y - pad,
                rect.w + pad * 2.0,
                rect.h + pad * 2.0,
            );
            let radius = (outer.h * 0.28).clamp(6.0, 14.0);
            canvas.draw_rounded_glow(
                outer,
                radius,
                (
                    0x45,
                    0xD8,
                    0xFF,
                    scale_u8_alpha(26.0 + pulse * 14.0 + bloom * 14.0, 1.0),
                ),
                Some((
                    0x48,
                    0xDE,
                    0xFF,
                    scale_u8_alpha(175.0 + pulse * 45.0 + bloom * 35.0, 1.0),
                    2.6,
                )),
                9.5 + bloom * 4.5,
            );
            canvas.draw_rounded_rect(outer, radius, (0, 0, 0, 0), Some((6, 18, 46, 215, 3.6)));
            canvas.draw_rounded_rect(
                outer,
                radius,
                (0, 0, 0, 0),
                Some((
                    0x96,
                    0xF4,
                    0xFF,
                    scale_u8_alpha(225.0 + bloom * 30.0, 1.0),
                    1.8,
                )),
            );
            let span = (outer.w.min(outer.h) * 0.26).clamp(8.0, 16.0);
            canvas.draw_corner_arcs(
                outer,
                radius,
                span,
                2.4,
                (0xE8, 0xFD, 0xFF, scale_u8_alpha(215.0 + bloom * 40.0, 1.0)),
                0.0,
            );
            let inset = radius * 0.293;
            let glint_r = (7.5 + pulse * 1.2 + bloom * 1.8).min(outer.h * 0.42);
            canvas.draw_tinted_orb(
                outer.x + inset,
                outer.y + inset,
                glint_r,
                (0xDC, 0xFC, 0xFF, 235),
            );
            canvas.draw_tinted_orb(
                outer.x + outer.w - inset,
                outer.y + outer.h - inset,
                glint_r,
                (0xDC, 0xFC, 0xFF, 235),
            );
        }
    }

    canvas.transform_cmds_since(start, cx, cy, focus.scale, focus.alpha);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_aqualux_board_cursor(
    canvas: &mut Canvas,
    cx: f32,
    cy: f32,
    tile_px: f32,
    mode: BoardCursorMode,
    alpha: f32,
    scale: f32,
    settle: f32,
    time: f32,
) {
    if alpha <= 0.004 || scale <= 0.01 || tile_px <= 1.0 {
        return;
    }
    let pulse = 0.5 + 0.5 * (time * 4.8).sin();
    let bloom = settle.clamp(0.0, 1.0);
    let bloom = bloom * bloom;
    let (halo, rim, orb, mode_alpha, glow_boost) = match mode {
        BoardCursorMode::Holding => (
            (0xFF, 0xDF, 0x50),
            (0xFF, 0xF3, 0x9C),
            (0xFF, 0xFA, 0xC4),
            1.0,
            1.2,
        ),
        BoardCursorMode::Rotatable(color) => {
            let (h, r, o) = liquid_cursor_palette(color);
            (h, r, o, 1.0, 1.15)
        }
        BoardCursorMode::Movable(color) => {
            let (h, r, o) = liquid_cursor_palette(color);
            (h, r, o, 0.98, 1.0)
        }
        BoardCursorMode::Locked => (
            (0x7A, 0xA6, 0xC8),
            (0xB6, 0xD2, 0xEA),
            (0xD8, 0xEC, 0xFA),
            0.68,
            0.7,
        ),
    };

    let half = tile_px * 0.5 + 1.5 + pulse * 1.4 + bloom * 2.0;
    let rect = Rect::new(cx - half, cy - half, half * 2.0, half * 2.0);
    let radius = (tile_px * 0.22).clamp(9.0, 18.0);
    let start = canvas.cmds.len();

    canvas.draw_rounded_glow(
        rect,
        radius,
        (
            halo.0,
            halo.1,
            halo.2,
            scale_u8_alpha((26.0 + pulse * 12.0 + bloom * 14.0) * glow_boost, 1.0),
        ),
        Some((
            halo.0,
            halo.1,
            halo.2,
            scale_u8_alpha((170.0 + pulse * 45.0 + bloom * 35.0) * glow_boost, 1.0),
            2.8,
        )),
        10.0 + bloom * 4.0,
    );
    canvas.draw_rounded_rect(
        rect,
        radius,
        (0, 0, 0, 0),
        Some((
            rim.0,
            rim.1,
            rim.2,
            scale_u8_alpha(105.0 + pulse * 20.0, 1.0),
            1.3,
        )),
    );

    let outer_pad = 2.5 + pulse * 0.6;
    let outer = Rect::new(
        rect.x - outer_pad,
        rect.y - outer_pad,
        rect.w + outer_pad * 2.0,
        rect.h + outer_pad * 2.0,
    );
    let outer_radius = radius + outer_pad;
    let corner_span = (tile_px * 0.28).clamp(11.0, 24.0);
    canvas.draw_corner_arcs(
        outer,
        outer_radius,
        corner_span,
        3.2,
        (
            halo.0,
            halo.1,
            halo.2,
            scale_u8_alpha(190.0 * glow_boost, 1.0),
        ),
        6.0,
    );
    canvas.draw_corner_arcs(outer, outer_radius, corner_span, 4.6, (5, 16, 44, 185), 0.0);
    canvas.draw_corner_arcs(
        outer,
        outer_radius,
        corner_span,
        2.4,
        (rim.0, rim.1, rim.2, 248),
        0.0,
    );

    let inset = outer_radius * 0.293;
    let orb_r = (tile_px * 0.105).clamp(6.5, 10.5) + pulse * 1.0 + bloom * 1.6;
    for (ox, oy) in [
        (outer.x + inset, outer.y + inset),
        (outer.x + outer.w - inset, outer.y + inset),
        (outer.x + inset, outer.y + outer.h - inset),
        (outer.x + outer.w - inset, outer.y + outer.h - inset),
    ] {
        canvas.draw_tinted_orb(ox, oy, orb_r, (orb.0, orb.1, orb.2, 242));
    }

    canvas.transform_cmds_since(start, cx, cy, scale, alpha * mode_alpha);
}

impl GameApp {
    pub(crate) fn collect_ui_nav(&self) -> Option<(UiNavContext, Vec<UiNavItem>, bool)> {
        if let Some(top) = self.modals.last() {
            let ctx = UiNavContext::Modal {
                depth: self.modals.len(),
                tag: modal_tag(top),
            };
            match top {
                ModalState::Options { allow_difficulty } => {
                    let show_cal = self.hdr_available && self.hdr_manual_calibration;
                    let hdr_checked = self.hdr_available
                        && self.options_pending_hdr.unwrap_or(self.save.config.hdr);
                    let lay = options_layout_for(*allow_difficulty, show_cal);
                    let btns: Vec<UiButton> = self
                        .current_buttons()
                        .into_iter()
                        .filter(|b| b.enabled)
                        .collect();
                    let mut items = vec![
                        UiNavItem {
                            id: "opt_sfx_slider",
                            rect: Rect::new(lay.bx + 16.0, lay.fx_y - 4.0, 338.0, 26.0),
                            target: UiNavTarget::Slider(OptionsSliderKind::Sfx),
                            hover_sfx: None,
                        },
                        UiNavItem {
                            id: "opt_music_slider",
                            rect: Rect::new(lay.bx + 16.0, lay.music_y - 4.0, 338.0, 26.0),
                            target: UiNavTarget::Slider(OptionsSliderKind::Music),
                            hover_sfx: None,
                        },
                    ];
                    for id in [
                        "opt_diff",
                        "opt_cb",
                        "opt_rumble",
                        "opt_speaker",
                        "opt_hold_ff",
                        "opt_win",
                        "opt_hdr",
                    ] {
                        if let Some(b) = btns.iter().find(|b| b.id == id) {
                            items.push(button_to_nav(b.clone()));
                        }
                    }
                    if show_cal && hdr_checked {
                        if let Some(wy) = lay.hdr_white_y {
                            items.push(UiNavItem {
                                id: "opt_hdr_white_slider",
                                rect: Rect::new(lay.bx + 16.0, wy - 4.0, 338.0, 26.0),
                                target: UiNavTarget::Slider(OptionsSliderKind::HdrPaperWhite),
                                hover_sfx: None,
                            });
                        }
                        if let Some(py) = lay.hdr_peak_y {
                            items.push(UiNavItem {
                                id: "opt_hdr_peak_slider",
                                rect: Rect::new(lay.bx + 16.0, py - 4.0, 338.0, 26.0),
                                target: UiNavTarget::Slider(OptionsSliderKind::HdrPeak),
                                hover_sfx: None,
                            });
                        }
                    }
                    for id in ["opt_fps", "opt_done"] {
                        if let Some(b) = btns.iter().find(|b| b.id == id) {
                            items.push(button_to_nav(b.clone()));
                        }
                    }
                    Some((ctx, items, true))
                }
                ModalState::TrophyRoom { page, .. } => {
                    let mut items: Vec<UiNavItem> = trophy_room_slot_entries(
                        &self.assets,
                        &self.renderer.bank,
                        &self.save,
                        *page,
                    )
                    .into_iter()
                    .map(|(slot, rect, unlocked)| UiNavItem {
                        id: if unlocked { "tr_level" } else { "tr_slot" },
                        rect,
                        target: if unlocked {
                            UiNavTarget::Action(UiAction::TrophyPickLevel(slot))
                        } else {
                            UiNavTarget::TrophyInspect(slot)
                        },
                        hover_sfx: Some("ClickOneSound"),
                    })
                    .collect();
                    for b in self.current_buttons() {
                        if b.enabled && b.id != "tr_level" {
                            items.push(button_to_nav(b));
                        }
                    }
                    Some((ctx, items, false))
                }
                _ => {
                    let wrap_vertical = matches!(top, ModalState::Difficulty { .. });
                    let items = self
                        .current_buttons()
                        .into_iter()
                        .filter(|b| b.enabled)
                        .map(button_to_nav)
                        .collect();
                    Some((ctx, items, wrap_vertical))
                }
            }
        } else {
            let (ctx, wrap_vertical) = match self.screen {
                Screen::Title => (UiNavContext::Title(self.title_submenu), true),
                Screen::Paused => (UiNavContext::Paused, true),
                Screen::Summary => (UiNavContext::Summary, true),
                Screen::Champion => (UiNavContext::Champion, false),
                Screen::CustomHub => (UiNavContext::CustomHub, false),
                Screen::Editor if self.editor_gamepad_zone == EditorGamepadZone::Ui => {
                    (UiNavContext::EditorUi, false)
                }
                Screen::Splash | Screen::Playing | Screen::MatchPlaying | Screen::Editor => {
                    return None;
                }
            };
            let items = self
                .current_buttons()
                .into_iter()
                .filter(|b| b.enabled && !(self.screen == Screen::Summary && b.id == "sum_trophy"))
                .map(button_to_nav)
                .collect();
            Some((ctx, items, wrap_vertical))
        }
    }

    fn pick_default_focus_idx(&self, items: &[UiNavItem]) -> usize {
        match self.modals.last() {
            Some(ModalState::Difficulty { selected, .. }) => items
                .iter()
                .position(|i| {
                    i.target == UiNavTarget::Action(UiAction::SelectDifficultyRadio(*selected))
                })
                .unwrap_or(0),
            Some(ModalState::Profile { selected, .. }) => items
                .iter()
                .position(|i| {
                    i.target == UiNavTarget::Action(UiAction::ProfileSelectIdx(*selected))
                })
                .unwrap_or(0),
            Some(ModalState::InGameDifficulty { .. }) => {
                items.iter().position(|i| i.id == "igd_yes").unwrap_or(0)
            }
            Some(ModalState::EndlessSetup(cfg)) if cfg.custom => {
                items.iter().position(|i| i.id == "end_custom").unwrap_or(0)
            }
            None if self.screen == Screen::CustomHub => items
                .iter()
                .position(|i| {
                    i.target
                        == UiNavTarget::Action(UiAction::HubSelectPack(
                            self.custom_hub.selected_pack,
                        ))
                })
                .unwrap_or(0),
            None if self.screen == Screen::Editor => self
                .editor
                .as_ref()
                .and_then(|ed| {
                    items.iter().position(|i| {
                        i.target == UiNavTarget::Action(UiAction::EditorSelectTool(ed.tool))
                    })
                })
                .unwrap_or(0),
            _ => 0,
        }
    }

    fn set_ui_focus(&mut self, context: UiNavContext, item: UiNavItem) {
        let style = focus_style_for(context, &item.target);
        let (display_rect, settle) = match &self.ui_focus {
            Some(prev) if prev.context == context && prev.target == item.target => {
                (prev.display_rect, prev.settle)
            }
            Some(prev) if prev.context == context => (prev.display_rect, 1.0),
            _ => (item.rect, 0.65),
        };
        if matches!(
            context,
            UiNavContext::Title(_) | UiNavContext::Summary | UiNavContext::Champion
        ) {
            self.last_floating_focus = Some((self.screen, item.id, item.rect));
        }
        self.ui_focus = Some(UiFocusState {
            context,
            target: item.target,
            id: item.id,
            rect: item.rect,
            display_rect,
            style,
            settle,
        });
        self.sync_trophy_hover_from_focus();
    }

    pub(crate) fn tick_focus_visuals(&mut self, dt: f32) {
        let t = 1.0 - (-24.0 * dt).exp();
        if let Some(focus) = &mut self.ui_focus {
            focus.display_rect = damp_rect(focus.display_rect, focus.rect, t);
            focus.settle = (focus.settle - dt * 4.5).max(0.0);
        }

        if self.input_mode != InputMode::Gamepad {
            self.board_cursor_visual = None;
            self.editor_cursor_visual = None;
            return;
        }

        if self.modals.is_empty() {
            match self.screen {
                Screen::Playing => {
                    let click_to_continue = self
                        .campaign_sim
                        .as_ref()
                        .and_then(|s| s.active_tutorial())
                        .is_some_and(|tut| tut.click_to_continue());
                    if self.campaign_sim.is_some()
                        && !click_to_continue
                        && self.board_cursor.is_none()
                    {
                        let _ = self.ensure_campaign_cursor();
                    }
                }
                Screen::MatchPlaying => {
                    if self.match_sim.is_some() && self.board_cursor.is_none() {
                        let _ = self.ensure_match_cursor();
                    }
                }
                Screen::Editor
                    if self.editor_gamepad_zone == EditorGamepadZone::Canvas
                        && self.editor_cursor.is_none() =>
                {
                    let _ = self.ensure_editor_cursor();
                }
                _ => {}
            }
        }

        let update_board_vis = |vis: &mut Option<BoardCursorVisual>,
                                pos: Option<(usize, usize)>| {
            let Some((tx, ty)) = pos else {
                *vis = None;
                return;
            };
            let fx = tx as f32;
            let fy = ty as f32;
            if let Some(v) = vis {
                if v.target != (tx, ty) {
                    v.target = (tx, ty);
                    v.settle = 1.0;
                }
                if (v.grid_x - fx).abs() <= 0.005 {
                    v.grid_x = fx;
                } else {
                    v.grid_x = lerp_f32(v.grid_x, fx, t);
                }
                if (v.grid_y - fy).abs() <= 0.005 {
                    v.grid_y = fy;
                } else {
                    v.grid_y = lerp_f32(v.grid_y, fy, t);
                }
                v.appear_age += dt;
                v.settle = (v.settle - dt * 4.5).max(0.0);
            } else {
                *vis = Some(BoardCursorVisual {
                    grid_x: fx,
                    grid_y: fy,
                    target: (tx, ty),
                    settle: 0.7,
                    appear_age: 0.0,
                });
            }
        };

        if matches!(self.screen, Screen::Playing | Screen::MatchPlaying) {
            update_board_vis(&mut self.board_cursor_visual, self.board_cursor);
        } else {
            self.board_cursor_visual = None;
        }

        if self.screen == Screen::Editor
            && self.editor_gamepad_zone == crate::ui::EditorGamepadZone::Canvas
        {
            update_board_vis(&mut self.editor_cursor_visual, self.editor_cursor);
        } else {
            self.editor_cursor_visual = None;
        }
    }

    pub(crate) fn sync_trophy_hover_from_focus(&mut self) {
        if let Some(ModalState::TrophyRoom { hover_idx, .. }) = self.modals.last_mut() {
            let next = match self.ui_focus.as_ref().map(|f| &f.target) {
                Some(
                    UiNavTarget::Action(UiAction::TrophyPickLevel(s))
                    | UiNavTarget::TrophyInspect(s),
                ) => Some(*s),
                _ => None,
            };
            if next != *hover_idx {
                *hover_idx = next;
                self.trophy_hover_age = 0.0;
            }
        }
    }

    pub(crate) fn sync_ui_focus(&mut self) {
        if self.input_mode != InputMode::Gamepad {
            self.ui_focus = None;
            return;
        }
        let Some((ctx, items, _)) = self.collect_ui_nav() else {
            self.ui_focus = None;
            return;
        };
        if items.is_empty() {
            self.ui_focus = None;
            return;
        }
        if let Some(prev) = self.ui_focus.clone()
            && prev.context == ctx
        {
            if let Some(found) = items.iter().find(|i| i.target == prev.target) {
                self.set_ui_focus(ctx, found.clone());
                return;
            }
            let (px, py) = rect_center(prev.rect);
            if let Some(nearest) = items.iter().min_by(|a, b| {
                let (ax, ay) = rect_center(a.rect);
                let (bx, by) = rect_center(b.rect);
                let da = (ax - px) * (ax - px) + (ay - py) * (ay - py);
                let db = (bx - px) * (bx - px) + (by - py) * (by - py);
                da.total_cmp(&db)
            }) {
                self.set_ui_focus(ctx, nearest.clone());
                return;
            }
        }
        let idx = self.pick_default_focus_idx(&items);
        self.set_ui_focus(ctx, items[idx].clone());
    }

    fn adjust_options_slider(&mut self, kind: OptionsSliderKind, sign: f32, coarse: bool) {
        match kind {
            OptionsSliderKind::Sfx => {
                let step = if coarse { 0.15 } else { 0.05 };
                let v = (self.save.config.sfx_volume + sign * step).clamp(0.0, 1.0);
                self.trigger_action(UiAction::SetSfxVol(v));
            }
            OptionsSliderKind::Music => {
                let step = if coarse { 0.15 } else { 0.05 };
                let v = (self.save.config.music_volume + sign * step).clamp(0.0, 1.0);
                self.trigger_action(UiAction::SetMusicVol(v));
            }
            OptionsSliderKind::HdrPaperWhite => {
                let step = if coarse { 30.0 } else { 10.0 };
                let next_nits = (self.save.config.hdr_paper_white_nits + sign * step)
                    .clamp(HDR_PAPER_WHITE_MIN, HDR_PAPER_WHITE_MAX);
                let norm =
                    (next_nits - HDR_PAPER_WHITE_MIN) / (HDR_PAPER_WHITE_MAX - HDR_PAPER_WHITE_MIN);
                self.trigger_action(UiAction::SetHdrPaperWhite(norm));
            }
            OptionsSliderKind::HdrPeak => {
                let step = if coarse { 150.0 } else { 50.0 };
                let next_nits = (self.save.config.hdr_peak_nits + sign * step)
                    .clamp(HDR_PEAK_MIN, HDR_PEAK_MAX);
                let norm = (next_nits - HDR_PEAK_MIN) / (HDR_PEAK_MAX - HDR_PEAK_MIN);
                self.trigger_action(UiAction::SetHdrPeak(norm));
            }
        }
    }

    fn handle_ui_shoulder(&mut self, next: bool, ctx: UiNavContext, items: &[UiNavItem]) {
        if let Some(focus) = self.ui_focus.as_ref()
            && let UiNavTarget::Slider(kind) = focus.target
        {
            self.adjust_options_slider(kind, if next { 1.0 } else { -1.0 }, true);
            return;
        }
        match self.modals.last_mut() {
            Some(ModalState::TrophyRoom { page, hover_idx }) => {
                let pages = (self.assets.campaign_levels.len() + 4).div_ceil(26);
                if pages > 1 {
                    *page = if next {
                        (*page + 1) % pages
                    } else {
                        (*page + pages - 1) % pages
                    };
                    *hover_idx = None;
                    self.trophy_hover_age = 0.0;
                    self.audio.play_sfx("ClickOneSound");
                }
            }
            Some(ModalState::EndlessSetup(cfg)) if cfg.custom => {
                let want_right = next;
                let cur_y = self
                    .ui_focus
                    .as_ref()
                    .map(|f| rect_center(f.rect).1)
                    .unwrap_or(240.0);
                if let Some(target_item) = items
                    .iter()
                    .filter(|i| {
                        let cx = rect_center(i.rect).0;
                        if want_right { cx >= 408.0 } else { cx < 408.0 }
                    })
                    .min_by(|a, b| {
                        let da = (rect_center(a.rect).1 - cur_y).abs();
                        let db = (rect_center(b.rect).1 - cur_y).abs();
                        da.total_cmp(&db)
                    })
                {
                    self.set_ui_focus(ctx, target_item.clone());
                    self.audio.play_sfx("PopTwoSound");
                }
            }
            None if self.screen == Screen::CustomHub => {
                let in_left = self.ui_focus.as_ref().is_none_or(|f| f.rect.x < 305.0);
                let act = match (in_left, next) {
                    (true, true) => UiAction::HubPackNextPage,
                    (true, false) => UiAction::HubPackPrevPage,
                    (false, true) => UiAction::HubLevelNextPage,
                    (false, false) => UiAction::HubLevelPrevPage,
                };
                if items
                    .iter()
                    .any(|i| i.target == UiNavTarget::Action(act.clone()))
                {
                    self.trigger_action(act);
                }
            }
            None if self.screen == Screen::Editor => {
                if next {
                    let target = items
                        .iter()
                        .find(|i| i.id == "ed_verify")
                        .or_else(|| items.iter().find(|i| i.id == "ed_props"))
                        .or_else(|| items.iter().find(|i| i.rect.y >= 525.0));
                    if let Some(item) = target {
                        self.set_ui_focus(ctx, item.clone());
                        self.audio.play_sfx("PopTwoSound");
                    }
                } else {
                    let active_tool = self.editor.as_ref().map(|ed| ed.tool);
                    let target = active_tool
                        .and_then(|t| {
                            items.iter().find(|i| {
                                i.target == UiNavTarget::Action(UiAction::EditorSelectTool(t))
                            })
                        })
                        .or_else(|| items.iter().find(|i| i.rect.y < 525.0));
                    if let Some(item) = target {
                        self.set_ui_focus(ctx, item.clone());
                        self.audio.play_sfx("PopTwoSound");
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_gamepad_ui(&mut self, event: GamepadEvent) -> bool {
        let Some((ctx, items, wrap_vertical)) = self.collect_ui_nav() else {
            self.ui_focus = None;
            return false;
        };
        self.sync_ui_focus();
        if matches!(event, GamepadEvent::ButtonUp(_)) {
            return true;
        }
        let cur_idx = self
            .ui_focus
            .as_ref()
            .and_then(|f| items.iter().position(|i| i.target == f.target))
            .unwrap_or(0);

        match event {
            GamepadEvent::Dir(dir) => {
                if let Some(focus) = self.ui_focus.as_ref()
                    && let UiNavTarget::Slider(kind) = focus.target
                    && matches!(dir, GamepadDir::Left | GamepadDir::Right)
                {
                    self.adjust_options_slider(
                        kind,
                        if dir == GamepadDir::Right { 1.0 } else { -1.0 },
                        false,
                    );
                    return true;
                }
                if let Some(next_idx) = spatial_step(&items, cur_idx, dir, wrap_vertical) {
                    let next = items[next_idx].clone();
                    let sfx = next.hover_sfx;
                    self.set_ui_focus(ctx, next);
                    if let Some(sfx) = sfx {
                        self.audio.play_sfx(sfx);
                    }
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::South) => {
                if let Some(focus) = self.ui_focus.as_ref()
                    && let UiNavTarget::Action(act) = &focus.target
                {
                    let resolved = match (act, self.modals.last()) {
                        (UiAction::HubSelectLevel(idx), None)
                            if self.screen == Screen::CustomHub
                                && *idx == self.custom_hub.selected_level =>
                        {
                            UiAction::HubPlayLevel
                        }
                        (
                            UiAction::ProfileSelectIdx(idx),
                            Some(ModalState::Profile { selected, .. }),
                        ) if *idx == *selected => UiAction::ProfileAccept,
                        _ => act.clone(),
                    };
                    self.trigger_action(resolved);
                    self.sync_ui_focus();
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::North)
                if self.modals.is_empty() && self.screen == Screen::Editor =>
            {
                self.editor_gamepad_zone = EditorGamepadZone::Canvas;
                self.ui_focus = None;
                self.audio.play_sfx("ClickOneSound");
                return true;
            }
            GamepadEvent::ButtonDown(GamepadButton::East) => {
                if self.modals.is_empty() && self.screen == Screen::Editor {
                    self.editor_gamepad_zone = EditorGamepadZone::Canvas;
                    self.ui_focus = None;
                    self.audio.play_sfx("ClickOneSound");
                    return true;
                }
                if matches!(
                    self.modals.last(),
                    Some(ModalState::Question {
                        no_label: Some(_),
                        ..
                    })
                ) {
                    self.trigger_action(UiAction::QuestionNo);
                } else if matches!(self.modals.last(), Some(ModalState::Options { .. })) {
                    self.trigger_action(UiAction::OptionsDone);
                } else {
                    self.on_key_escape();
                }
                self.sync_ui_focus();
            }
            GamepadEvent::ButtonDown(
                btn @ (GamepadButton::LeftShoulder | GamepadButton::RightShoulder),
            ) => {
                self.handle_ui_shoulder(btn == GamepadButton::RightShoulder, ctx, &items);
                self.sync_ui_focus();
            }
            GamepadEvent::ButtonDown(GamepadButton::Start) => {
                match self.modals.last() {
                    Some(ModalState::EnterName { .. }) => self.trigger_action(UiAction::SubmitName),
                    Some(ModalState::TextPrompt { .. }) => {
                        self.trigger_action(UiAction::SubmitTextPrompt)
                    }
                    Some(ModalState::EndlessSetup(cfg)) if cfg.any_enabled() => {
                        self.trigger_action(UiAction::StartEndlessRun)
                    }
                    Some(ModalState::LevelProps(_)) => {
                        self.trigger_action(UiAction::PropsApply);
                    }
                    None if self.screen == Screen::Editor => {
                        self.editor_gamepad_zone = EditorGamepadZone::Canvas;
                        self.ui_focus = None;
                        self.trigger_action(UiAction::EditorTest);
                        return true;
                    }
                    None if self.screen == Screen::Paused => {
                        self.trigger_action(UiAction::ResumeGame)
                    }
                    None if self.screen == Screen::Summary
                        && items
                            .iter()
                            .any(|i| i.target == UiNavTarget::Action(UiAction::NextLevel)) =>
                    {
                        self.trigger_action(UiAction::NextLevel);
                    }
                    None if self.screen == Screen::CustomHub
                        && items
                            .iter()
                            .any(|i| i.target == UiNavTarget::Action(UiAction::HubPlayLevel)) =>
                    {
                        self.trigger_action(UiAction::HubPlayLevel);
                    }
                    _ => {}
                }
                self.sync_ui_focus();
            }
            GamepadEvent::ButtonDown(_) | GamepadEvent::ButtonUp(_) => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::AssetBundle;
    use crate::custom::{LoadedPack, PackSource};
    use crate::game::generator::MIN_GEN_COLS;
    use crate::game::level_io::{CustomPackFile, CustomPackMeta, default_starter_level};
    use crate::game::scoring::calculate_score;
    use crate::render::canvas::DrawCmd;
    use crate::render::{Canvas, CursorKind};
    use crate::tests::{asset_file_if_present, test_gpu};
    use crate::ui::summary::SummaryState;
    use crate::ui::title::TitleMenuAnim;
    use crate::ui::widgets::ModalState;
    use std::path::PathBuf;

    #[test]
    fn shoulder_buttons_tracked_in_input_tracker() {
        use crate::gamepad::{GamepadInputTracker, GamepadRawSnapshot};
        let mut tracker = GamepadInputTracker::default();
        let pressed = GamepadRawSnapshot {
            left_shoulder: true,
            right_shoulder: true,
            ..Default::default()
        };
        assert_eq!(
            tracker.update(0.016, pressed),
            vec![
                GamepadEvent::ButtonDown(GamepadButton::LeftShoulder),
                GamepadEvent::ButtonDown(GamepadButton::RightShoulder),
            ]
        );
        assert_eq!(
            tracker.update(0.016, GamepadRawSnapshot::default()),
            vec![
                GamepadEvent::ButtonUp(GamepadButton::LeftShoulder),
                GamepadEvent::ButtonUp(GamepadButton::RightShoulder),
            ]
        );
    }

    #[test]
    fn menu_modal_options_endless_trophy_and_hub_controller_navigation() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_menu_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        if !app.save.has_profile() {
            app.save.set_or_create_profile("TestPilot");
        }
        app.clear_modals();
        app.enter_title_screen();
        app.title_age = 8.0;
        app.title_menu_anim = TitleMenuAnim::Instant;
        if let Some(pa) = &mut app.title_profile_anim {
            pa.elapsed = 10.0;
        }

        // 1. Title navigation: Dir enters Gamepad mode, wraps Up/Down, South opens Play menu, East backs out.
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(app.input_mode, InputMode::Gamepad);
        let second_focus = app.ui_focus.as_ref().expect("title focus").target.clone();
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Up));
        let first_focus = app
            .ui_focus
            .as_ref()
            .expect("first title focus")
            .target
            .clone();
        assert_ne!(first_focus, second_focus);
        // Wrapping Up from top item jumps to bottom item.
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Up));
        let bottom_focus = app
            .ui_focus
            .as_ref()
            .expect("wrapped title focus")
            .target
            .clone();
        assert_ne!(bottom_focus, first_focus);
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(app.ui_focus.as_ref().unwrap().target, first_focus);

        // Navigate explicitly to "Play" entry and press South -> opens PlayChoices submenu.
        for _ in 0..8 {
            if app.ui_focus.as_ref().unwrap().target == UiNavTarget::Action(UiAction::OpenPlayMenu)
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::OpenPlayMenu)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert_eq!(app.title_submenu, TitleSubmenu::PlayChoices);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.title_submenu, TitleSubmenu::Main);

        // 2. Options modal: sliders, rumble toggle, HDR calibration sliders, East commits & closes.
        app.set_hdr_display_state(true, true);
        app.save.config.sfx_volume = 0.50;
        app.save.config.music_volume = 0.50;
        app.save.config.hdr = false;
        app.trigger_action(UiAction::OpenOptions);
        app.sync_ui_focus();
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Slider(OptionsSliderKind::Sfx)
        );
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert!((app.save.config.sfx_volume - 0.55).abs() < 1e-4);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        assert!((app.save.config.sfx_volume - 0.70).abs() < 1e-4);

        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Slider(OptionsSliderKind::Music)
        );
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        assert!((app.save.config.music_volume - 0.45).abs() < 1e-4);

        // Render verification while Options is open (slider gold outline + no arrow cursor).
        app.modal_ages.fill(1.0);
        let mut c = Canvas::new();
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            c.cmds
                .iter()
                .any(|cmd| matches!(cmd, DrawCmd::Shape(sh) if (sh.meta[0] - 4.0).abs() < 0.1)),
            "expected slider focus chevrons on Options modal"
        );
        let arrow_tid = app.renderer.bank.cursor(CursorKind::Arrow).unwrap().0;
        assert!(
            !c.cmds
                .iter()
                .any(|cmd| matches!(cmd, DrawCmd::SpriteTex(t, _) if *t == arrow_tid)),
            "mouse cursor must remain hidden in Gamepad UI mode"
        );

        // Navigate down to rumble and HDR checkboxes, enable HDR, adjust HDR sliders, close with East.
        for _ in 0..10 {
            if app.ui_focus.as_ref().unwrap().target == UiNavTarget::Action(UiAction::ToggleRumble)
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::ToggleRumble)
        );
        let rumble_before = app.save.config.rumble;
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert_eq!(app.save.config.rumble, !rumble_before);

        for _ in 0..6 {
            if app.ui_focus.as_ref().unwrap().target == UiNavTarget::Action(UiAction::ToggleHdr) {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::ToggleHdr)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Slider(OptionsSliderKind::HdrPaperWhite)
        );
        let pw_before = app.save.config.hdr_paper_white_nits;
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert!(app.save.config.hdr_paper_white_nits > pw_before);

        let saves_before = app.save.save_count.get();
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(app.modals.is_empty());
        assert_eq!(app.save.save_count.get(), saves_before + 1);
        assert!(app.save.config.hdr);

        // 3. EndlessSetup modal: toggle Custom, R1/L1 column jumps, card toggle, stepper disabling fallback.
        app.trigger_action(UiAction::OpenEndlessSetup);
        app.sync_ui_focus();
        for _ in 0..6 {
            if app.ui_focus.as_ref().unwrap().target
                == UiNavTarget::Action(UiAction::EndlessToggleCustom)
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::EndlessToggleCustom)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::EndlessSetup(cfg)) if cfg.custom
        ));

        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        assert!(app.ui_focus.as_ref().unwrap().rect.x >= 408.0);
        assert!(matches!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::EndlessToggleElement(_))
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftShoulder));
        assert!(app.ui_focus.as_ref().unwrap().rect.x < 408.0);

        // Focus min_cols decrement, press South down to MIN_GEN_COLS -> button disables, focus stays valid.
        for _ in 0..8 {
            if app.ui_focus.as_ref().unwrap().target
                == UiNavTarget::Action(UiAction::EndlessAdjustMinCols(-1))
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        for _ in 0..10 {
            if app.ui_focus.as_ref().unwrap().target
                == UiNavTarget::Action(UiAction::EndlessAdjustMinCols(-1))
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        }
        for _ in 0..12 {
            let at_min = matches!(
                app.modals.last(),
                Some(ModalState::EndlessSetup(cfg)) if cfg.min_cols == MIN_GEN_COLS
            );
            if at_min {
                break;
            }
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        }
        assert!(app.ui_focus.is_some());
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(app.modals.is_empty());

        // 4. TrophyRoom: Question modal dismiss, slot hover tooltip sync, R1/L1 page turn, South on unlocked slot 0 -> Difficulty, East x2 closes.
        if let Some(prof) = app.save.active_profile_mut()
            && !prof.has_saved_game()
        {
            let r0 = calculate_score(4, 5, 5000, 4, 5, 8000, true);
            prof.record_win(0, r0, 4, 5000);
        }
        app.trigger_action(UiAction::OpenTrophyRoom);
        app.sync_ui_focus();
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::TrophyRoom {
                page: 0,
                hover_idx: Some(0)
            })
        ));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::TrophyRoom {
                page: 0,
                hover_idx: Some(1)
            })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::TrophyRoom { page: 1, .. })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftShoulder));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::TrophyRoom {
                page: 0,
                hover_idx: Some(0)
            })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::Difficulty { .. })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::TrophyRoom { .. })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(app.modals.is_empty());

        // 5. Pause & Summary navigation.
        let lvl = app.assets.campaign_levels[0].clone();
        app.launch_level_def(lvl);
        app.trigger_action(UiAction::PauseGame);
        app.sync_ui_focus();
        assert_eq!(app.screen, Screen::Paused);
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::ResumeGame)
        );
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::OpenOptions)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::Options { .. })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(app.modals.is_empty());
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.screen, Screen::Playing);

        let res = calculate_score(4, 5, 5000, 4, 5, 8000, true);
        app.summary_state = Some(SummaryState::new(res, 0, res.total_score));
        if let Some(sum) = &mut app.summary_state {
            sum.age = 4.0;
        }
        app.screen = Screen::Summary;
        app.sync_ui_focus();
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::NextLevel)
        );
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::RetryLevel)
        );
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::MainMenuConfirmFromSummary)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert!(app.summary_state.as_ref().unwrap().hiding.is_some());

        // 6. CustomHub navigation + mouse handoff clearing ui_focus.
        app.summary_state = None;
        app.custom_packs.packs = vec![LoadedPack {
            id: "test_pack".to_string(),
            path: PathBuf::new(),
            source: PackSource::UserDir,
            writable: true,
            pack: CustomPackFile {
                meta: CustomPackMeta {
                    name: "Pack One".to_string(),
                    author: "Tester".to_string(),
                    description: String::new(),
                },
                levels: vec![default_starter_level(1)],
            },
        }];
        app.open_custom_hub(true);
        app.sync_ui_focus();
        assert_eq!(app.screen, Screen::CustomHub);
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert!(app.ui_focus.as_ref().unwrap().rect.x >= 305.0);
        // Navigate to level item and press South to play it (already selected -> HubPlayLevel!).
        for _ in 0..8 {
            if app.ui_focus.as_ref().unwrap().target
                == UiNavTarget::Action(UiAction::HubSelectLevel(0))
            {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        }
        if app.ui_focus.as_ref().unwrap().target == UiNavTarget::Action(UiAction::HubSelectLevel(0))
        {
            app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
            assert_eq!(app.screen, Screen::Playing);
        }
        // Return to CustomHub & press East -> returns to Title; deliberate mouse move clears ui_focus.
        app.open_custom_hub(true);
        app.sync_ui_focus();
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.screen, Screen::Title);
        app.title_age = 8.0;
        app.title_menu_anim = TitleMenuAnim::Instant;
        app.update(0.016);
        assert!(app.ui_focus.is_some());

        let (mx, my) = app.mouse_pos;
        app.on_mouse_move(mx + 15.0, my + 15.0);
        assert_eq!(app.input_mode, InputMode::Mouse);
        assert!(app.ui_focus.is_none());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn left_trigger_hysteresis_in_input_tracker() {
        use crate::gamepad::{GamepadInputTracker, GamepadRawSnapshot};
        let mut tracker = GamepadInputTracker::default();
        assert!(
            tracker
                .update(
                    0.016,
                    GamepadRawSnapshot {
                        left_trigger: 0.40,
                        ..Default::default()
                    }
                )
                .is_empty()
        );
        assert_eq!(
            tracker.update(
                0.016,
                GamepadRawSnapshot {
                    left_trigger: 0.55,
                    ..Default::default()
                }
            ),
            vec![GamepadEvent::ButtonDown(GamepadButton::LeftTrigger)]
        );
        assert!(
            tracker
                .update(
                    0.016,
                    GamepadRawSnapshot {
                        left_trigger: 0.35,
                        ..Default::default()
                    }
                )
                .is_empty()
        );
        assert_eq!(
            tracker.update(
                0.016,
                GamepadRawSnapshot {
                    left_trigger: 0.25,
                    ..Default::default()
                }
            ),
            vec![GamepadEvent::ButtonUp(GamepadButton::LeftTrigger)]
        );
    }

    #[test]
    fn editor_controller_canvas_paint_drag_rotate_palette_and_playtest() {
        use crate::game::types::{PieceShape, PieceType};
        use crate::ui::editor::EditorTool;

        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_menu_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        app.custom_packs.packs = vec![LoadedPack {
            id: "ed_gp_pack".to_string(),
            path: PathBuf::new(),
            source: PackSource::UserDir,
            writable: true,
            pack: CustomPackFile {
                meta: CustomPackMeta {
                    name: "Editor Pack".to_string(),
                    author: "Tester".to_string(),
                    description: String::new(),
                },
                levels: vec![default_starter_level(1)],
            },
        }];
        app.custom_hub.selected_pack = 0;
        app.custom_hub.selected_level = 0;
        app.open_editor_for_selected_level();
        assert_eq!(app.screen, Screen::Editor);
        assert_eq!(app.editor_gamepad_zone, EditorGamepadZone::Canvas);

        // 1. Dir enters Gamepad Canvas cursor & clamps at borders.
        app.editor_cursor = Some((0, 0));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        assert_eq!(app.editor_cursor, Some((0, 0)));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Up));
        assert_eq!(app.editor_cursor, Some((0, 0)));

        // 2. R1/L1 cycle tool; R2/L2 rotate brush orientation CW/CCW.
        assert_eq!(app.editor.as_ref().unwrap().tool, EditorTool::Elbow);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        assert_eq!(app.editor.as_ref().unwrap().tool, EditorTool::Straight);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftShoulder));
        assert_eq!(app.editor.as_ref().unwrap().tool, EditorTool::Elbow);

        assert_eq!(app.editor.as_ref().unwrap().brush_dir, 0);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightTrigger));
        assert_eq!(app.editor.as_ref().unwrap().brush_dir, 1);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftTrigger));
        assert_eq!(app.editor.as_ref().unwrap().brush_dir, 0);

        // 3. Hold South + Right + Right + Up drags & paints 3 Elbow cells as ONE Undo step.
        app.editor_cursor = Some((0, 0));
        let undo_before = app.editor.as_ref().unwrap().undo_stack.len();
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South));
        assert!(app.gamepad_editor_painting);
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        app.on_gamepad_event(GamepadEvent::ButtonUp(GamepadButton::South));
        assert!(!app.gamepad_editor_painting);
        assert_eq!(app.editor_cursor, Some((2, 0)));
        {
            let ed = app.editor.as_ref().unwrap();
            assert_eq!(ed.undo_stack.len(), undo_before + 1);
            for cx in 0..=2 {
                let idx = ed.tile_index(cx, 0).unwrap();
                assert_eq!(ed.draft.tiles[idx].shape, PieceShape::Elbow);
                assert_eq!(ed.draft.tiles[idx].piece_type, PieceType::Pipe);
            }
        }

        // 4. Render in Canvas mode shows controller ticks and hides mouse cursor.
        let mut c = Canvas::new();
        c.begin_frame(1.0);
        app.render(&mut c);
        let arrow_tid = app.renderer.bank.cursor(CursorKind::Arrow).unwrap().0;
        assert!(
            !c.cmds
                .iter()
                .any(|cmd| matches!(cmd, DrawCmd::SpriteTex(t, _) if *t == arrow_tid))
        );
        assert!(
            c.cmds.iter().any(|cmd| matches!(
                cmd,
                DrawCmd::Shape(sh) if (sh.meta[0] - 1.0).abs() < 0.1 && sh.p1[0] > 0.5
            )),
            "expected curved corner arcs from Aqualux editor canvas cursor"
        );
        assert!(
            c.cmds.iter().any(|cmd| matches!(
                cmd,
                DrawCmd::Shape(sh) if (sh.meta[0] - 3.0).abs() < 0.1 && sh.meta[3] > 1.5
            )),
            "expected luminous droplet orbs from Aqualux editor canvas cursor"
        );

        // 5. West (Square) rotates tile under cursor 90 deg CW directly.
        let dir_before = {
            let ed = app.editor.as_ref().unwrap();
            let idx = ed.tile_index(2, 0).unwrap();
            ed.draft.tiles[idx].direction
        };
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::West));
        {
            let ed = app.editor.as_ref().unwrap();
            let idx = ed.tile_index(2, 0).unwrap();
            assert_eq!(ed.draft.tiles[idx].direction, (dir_before + 1) % 4);
        }

        // 6. North (Triangle) toggles to Ui zone; R1/L1 jump bottom bar <-> left palette;
        //    Undo reverts stroke; East returns cleanly to Canvas without exiting editor.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::North));
        assert_eq!(app.editor_gamepad_zone, EditorGamepadZone::Ui);
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::EditorSelectTool(EditorTool::Elbow))
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        assert!(app.ui_focus.as_ref().unwrap().rect.y >= 525.0);
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::LeftShoulder));
        assert!(app.ui_focus.as_ref().unwrap().rect.y < 525.0);

        // Render in Ui mode still hides software mouse cursor.
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            !c.cmds
                .iter()
                .any(|cmd| matches!(cmd, DrawCmd::SpriteTex(t, _) if *t == arrow_tid))
        );

        // Undo rotate and drag-paint via Ui bottom bar.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::RightShoulder));
        for _ in 0..8 {
            if app.ui_focus.as_ref().unwrap().target == UiNavTarget::Action(UiAction::EditorUndo) {
                break;
            }
            app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Left));
        }
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Action(UiAction::EditorUndo)
        );
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South)); // undo rotate
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::South)); // undo 3-cell stroke
        {
            let ed = app.editor.as_ref().unwrap();
            let idx = ed.tile_index(0, 0).unwrap();
            assert_eq!(ed.draft.tiles[idx].piece_type, PieceType::Blocker);
        }

        // East returns from Ui zone back to Canvas zone cleanly.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.screen, Screen::Editor);
        assert_eq!(app.editor_gamepad_zone, EditorGamepadZone::Canvas);
        assert!(app.ui_focus.is_none());

        // 7. Start launches Playtest; return_to_editor restores Canvas mode.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Playing);
        app.return_to_editor();
        assert_eq!(app.screen, Screen::Editor);
        assert_eq!(app.editor_gamepad_zone, EditorGamepadZone::Canvas);

        // 8. East (Circle) on Canvas when dirty prompts ConfirmDiscardEditor; East cancels modal back to Editor;
        //    when clean, East exits cleanly to CustomHub.
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(matches!(
            app.modals.last(),
            Some(ModalState::Question { .. })
        ));
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert!(app.modals.is_empty());
        assert_eq!(app.screen, Screen::Editor);

        app.editor.as_mut().unwrap().dirty = false;
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::East));
        assert_eq!(app.screen, Screen::CustomHub);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn modal_focus_pops_in_with_modal_transform() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_modal_popin_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        app.input_mode = InputMode::Gamepad;
        app.clear_modals();
        app.enter_title_screen();
        app.title_age = 7.0;
        app.title_menu_anim = TitleMenuAnim::Instant;
        app.trigger_action(UiAction::OpenOptions);
        app.sync_ui_focus();
        assert_eq!(
            app.ui_focus.as_ref().unwrap().target,
            UiNavTarget::Slider(OptionsSliderKind::Sfx)
        );

        // At modal_age = 0.10 (below the old 0.20 cutoff), slider chevrons still emit with reduced alpha.
        app.modal_ages = vec![0.10];
        let mut c_early = Canvas::new();
        c_early.begin_frame(1.0);
        app.render(&mut c_early);
        let early_chevrons: Vec<_> = c_early
            .cmds
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Shape(sh) if (sh.meta[0] - 4.0).abs() < 0.1 => Some(*sh),
                _ => None,
            })
            .collect();
        assert!(
            !early_chevrons.is_empty(),
            "modal slider focus should render immediately during pop-in"
        );
        let early_max_alpha = early_chevrons
            .iter()
            .map(|sh| sh.fill[3])
            .fold(0.0_f32, f32::max);
        assert!(
            early_max_alpha < 0.85,
            "expected partial alpha during modal pop-in, got {early_max_alpha}"
        );

        // At full age = 1.0, chevrons expand outward from (400, 300) and reach full opacity.
        app.modal_ages = vec![1.0];
        let mut c_full = Canvas::new();
        c_full.begin_frame(1.0);
        app.render(&mut c_full);
        let full_chevrons: Vec<_> = c_full
            .cmds
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Shape(sh) if (sh.meta[0] - 4.0).abs() < 0.1 => Some(*sh),
                _ => None,
            })
            .collect();
        assert!(!full_chevrons.is_empty());
        let full_max_alpha = full_chevrons
            .iter()
            .map(|sh| sh.fill[3])
            .fold(0.0_f32, f32::max);
        assert!(full_max_alpha > early_max_alpha);
        let early_span_y = early_chevrons
            .iter()
            .map(|sh| (sh.p0[1] - 300.0).abs())
            .fold(0.0_f32, f32::max);
        let full_span_y = full_chevrons
            .iter()
            .map(|sh| (sh.p0[1] - 300.0).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            early_span_y < full_span_y,
            "expected modal pop-in transform to scale focus toward (400, 300): {early_span_y} vs {full_span_y}"
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn title_pause_summary_focus_syncs_with_menu_animations() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_menu_sync_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        if !app.save.has_profile() {
            app.save.set_or_create_profile("TestPilot");
        }
        app.input_mode = InputMode::Gamepad;
        app.clear_modals();
        app.enter_title_screen();
        app.title_wait_profile_latched = false;

        let count_focus_pills = |c: &Canvas| -> (usize, f32) {
            let glows: Vec<f32> = c
                .cmds
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCmd::Shape(sh) if (sh.meta[0] - 1.0).abs() < 0.1 && sh.meta[3] > 1.0 => {
                        Some(sh.stroke[3].max(sh.fill[3]))
                    }
                    _ => None,
                })
                .collect();
            let max_a = glows.iter().copied().fold(0.0_f32, f32::max);
            (glows.len(), max_a)
        };

        // 1. Title FadeIn and InitialSlide + title_hiding emit Aqualux capsule focus.
        app.title_menu_anim = TitleMenuAnim::FadeIn { elapsed: 0.15 };
        let mut c = Canvas::new();
        c.begin_frame(1.0);
        app.render(&mut c);
        let (n, max_a) = count_focus_pills(&c);
        assert!(
            n > 0 && max_a < 0.95,
            "FadeIn title should show partial-alpha capsule"
        );

        app.title_menu_anim = TitleMenuAnim::InitialSlide;
        app.title_age = 4.5;
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            count_focus_pills(&c).0 > 0,
            "InitialSlide title should show sliding capsule"
        );

        app.title_menu_anim = TitleMenuAnim::Instant;
        app.title_age = 7.0;
        app.sync_ui_focus();
        app.title_hiding = Some((0.20, crate::ui::widgets::LaunchSource::ContinueCampaign));
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            count_focus_pills(&c).0 > 0,
            "title_hiding should fade focus out cleanly"
        );

        // 2. Paused menu focus scales & fades in lockstep with pause_elapsed.
        app.title_hiding = None;
        app.launch_level_def(app.assets.campaign_levels[5].clone());
        app.board_pop_elapsed = None;
        let _ = app.campaign_sim.as_mut().unwrap().skip_tutorials();
        app.on_gamepad_event(GamepadEvent::ButtonDown(GamepadButton::Start));
        assert_eq!(app.screen, Screen::Paused);
        app.sync_ui_focus();
        app.pause_elapsed = 0.25;
        c.begin_frame(1.0);
        app.render(&mut c);
        let (pn, pmax) = count_focus_pills(&c);
        assert!(
            pn > 0 && pmax < 0.75,
            "Paused focus should fade in with pause_elapsed"
        );

        // 3. Summary screen shows focus during early 2.9..3.7 fade-in.
        let res = calculate_score(4, 5, 5000, 4, 5, 8000, true);
        app.summary_state = Some(SummaryState::new(res, 0, 1000));
        app.summary_state.as_mut().unwrap().age = 3.2;
        app.screen = Screen::Summary;
        app.ui_focus = None;
        c.begin_frame(1.0);
        app.render(&mut c);
        let (sn, smax) = count_focus_pills(&c);
        assert!(
            sn > 0 && smax < 0.80,
            "Summary focus should fade in at age=3.2"
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn focus_glides_within_context_and_snaps_across_contexts() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_glide_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        if !app.save.has_profile() {
            app.save.set_or_create_profile("TestPilot");
        }
        app.input_mode = InputMode::Gamepad;
        app.clear_modals();
        app.enter_title_screen();
        app.title_age = 7.0;
        app.title_menu_anim = TitleMenuAnim::Instant;
        app.title_wait_profile_latched = false;
        app.sync_ui_focus();

        let start_y = app.ui_focus.as_ref().unwrap().rect.y;
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Down));
        let target_y = app.ui_focus.as_ref().unwrap().rect.y;
        assert!((target_y - start_y).abs() > 10.0);
        assert!(
            (app.ui_focus.as_ref().unwrap().display_rect.y - start_y).abs() < 0.01,
            "newly moved focus should start display_rect at previous item before gliding"
        );

        app.update(0.016);
        let mid_y = app.ui_focus.as_ref().unwrap().display_rect.y;
        assert!(
            (mid_y - start_y).abs() > 1.0 && (mid_y - target_y).abs() > 1.0,
            "display_rect.y should be midway between {start_y} and {target_y}, got {mid_y}"
        );

        for _ in 0..12 {
            app.update(0.035);
        }
        assert!(
            (app.ui_focus.as_ref().unwrap().display_rect.y - target_y).abs() < 0.5,
            "display_rect.y should converge to target_y"
        );

        // Opening Options switches context -> display_rect must snap immediately (not glide from Title).
        app.trigger_action(UiAction::OpenOptions);
        app.sync_ui_focus();
        let f = app.ui_focus.as_ref().unwrap();
        assert!((f.display_rect.x - f.rect.x).abs() < 1e-4);
        assert!((f.display_rect.y - f.rect.y).abs() < 1e-4);
        assert!((f.display_rect.w - f.rect.w).abs() < 1e-4);
        assert!((f.display_rect.h - f.rect.h).abs() < 1e-4);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn board_cursor_pops_in_and_glides_with_liquid_tint() {
        let Some(path) = asset_file_if_present() else {
            return;
        };
        let bundle = AssetBundle::load_from_path(path).expect("real assets should load");
        let tmp_dir = std::env::temp_dir().join("aqualux_nav_board_cursor_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut app = GameApp::new_with_custom_dir(bundle, Some(120), Some(&tmp_dir), test_gpu())
            .expect("init app");
        app.input_mode = InputMode::Gamepad;
        app.clear_modals();
        app.launch_level_def(app.assets.campaign_levels[5].clone());
        assert!(app.board_pop_elapsed.is_some());

        // Single update auto-initializes board_cursor during Gamepad mode.
        app.update(0.016);
        assert!(app.board_cursor.is_some());

        // Advance past tile PopIn delay so tiles & cursor are visible and scaling/bouncing.
        app.board_pop_elapsed = Some((5.5, 3.5, 9.0, 0));
        let mut c = Canvas::new();
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            c.cmds.iter().any(|cmd| matches!(
                cmd,
                DrawCmd::Shape(sh) if (sh.meta[0] - 1.0).abs() < 0.1 && sh.p1[0] > 0.5
            )),
            "expected board cursor corner arcs during PopIn"
        );

        // Finish PopIn -> move Right -> visual grid_x glides smoothly.
        app.board_pop_elapsed = None;
        let _ = app.campaign_sim.as_mut().unwrap().skip_tutorials();
        app.board_cursor = Some((0, 0));
        app.board_cursor_visual = None;
        app.update(0.016);
        app.on_gamepad_event(GamepadEvent::Dir(GamepadDir::Right));
        assert_eq!(app.board_cursor, Some((1, 0)));
        app.update(0.016);
        let gx = app.board_cursor_visual.as_ref().unwrap().grid_x;
        assert!(
            gx > 0.05 && gx < 0.95,
            "expected smooth glide grid_x, got {gx}"
        );

        // During HideDrop -> cursor fades cleanly without panic.
        app.board_hide = Some((0.10, 0.0, 1.0, crate::ui::HideAfterBoard::None));
        c.begin_frame(1.0);
        app.render(&mut c);
        assert!(
            c.cmds.iter().any(|cmd| matches!(
                cmd,
                DrawCmd::Shape(sh) if (sh.meta[0] - 1.0).abs() < 0.1 && sh.p1[0] > 0.5
            )),
            "expected fading board cursor during early HideDrop"
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
