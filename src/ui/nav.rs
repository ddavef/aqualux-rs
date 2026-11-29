// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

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

#[derive(Debug, Clone)]
pub(crate) struct UiFocusState {
    pub context: UiNavContext,
    pub target: UiNavTarget,
    pub rect: Rect,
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

pub(crate) fn draw_gamepad_ui_focus(canvas: &mut Canvas, rect: Rect, is_slider: bool, time: f32) {
    let pulse = 0.5 + 0.5 * (time * 6.0).sin();
    let pad = 3.0 + pulse * 1.2;
    let outer = Rect::new(
        rect.x - pad,
        rect.y - pad,
        rect.w + pad * 2.0,
        rect.h + pad * 2.0,
    );
    let radius = (rect.h * 0.25).clamp(5.0, 12.0);
    let accent = if is_slider {
        (0xFF, 0xE6, 0x60, 248)
    } else {
        (0x70, 0xEA, 0xFF, 245)
    };
    canvas.draw_rounded_rect(outer, radius, (0, 0, 0, 0), Some((8, 20, 48, 210, 4.2)));
    canvas.draw_rounded_rect(
        outer,
        radius,
        (0, 0, 0, 0),
        Some((accent.0, accent.1, accent.2, accent.3, 2.2)),
    );

    if is_slider {
        let cy = outer.y + outer.h * 0.5;
        let lx = outer.x - 5.0;
        let rx = outer.x + outer.w + 5.0;
        let sz = 5.0;
        canvas.draw_line(lx - sz, cy, lx, cy - sz, 2.2, accent);
        canvas.draw_line(lx - sz, cy, lx, cy + sz, 2.2, accent);
        canvas.draw_line(rx + sz, cy, rx, cy - sz, 2.2, accent);
        canvas.draw_line(rx + sz, cy, rx, cy + sz, 2.2, accent);
    }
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
                    for id in ["opt_diff", "opt_cb", "opt_rumble", "opt_win", "opt_hdr"] {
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
        self.ui_focus = Some(UiFocusState {
            context,
            target: item.target,
            rect: item.rect,
        });
        self.sync_trophy_hover_from_focus();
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
            c.cmds
                .iter()
                .any(|cmd| matches!(cmd, DrawCmd::Shape(sh) if (sh.meta[0] - 4.0).abs() < 0.1))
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
}
