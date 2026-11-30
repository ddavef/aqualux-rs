// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use crate::gamepad::{GamepadButton, GamepadDir, GamepadEvent};
use crate::render::{BoardLayout, CursorKind, Rect};
use crate::ui::editor::{EditorTool, build_editor_buttons, editor_board_area};
use crate::ui::hud;
use crate::ui::modals::{OPTIONS_SLIDER_X, options_layout_for};
use crate::ui::title::TitleSubmenu;
use crate::ui::widgets::{ModalState, QuestionId, UiAction};
use crate::ui::{DragSlider, EditorGamepadZone, GameApp, InputMode, Screen};

fn step_grid_pos(pos: (usize, usize), cols: usize, rows: usize, dir: GamepadDir) -> (usize, usize) {
    match dir {
        GamepadDir::Up => (pos.0, pos.1.saturating_sub(1)),
        GamepadDir::Down => (pos.0, (pos.1 + 1).min(rows.saturating_sub(1))),
        GamepadDir::Left => (pos.0.saturating_sub(1), pos.1),
        GamepadDir::Right => ((pos.0 + 1).min(cols.saturating_sub(1)), pos.1),
    }
}

fn pick_initial_cursor(
    cols: usize,
    rows: usize,
    hovered: Option<(usize, usize)>,
    priority: Option<(usize, usize)>,
    tile_interactive: impl Fn(usize, usize) -> bool,
) -> (usize, usize) {
    if let Some((x, y)) = hovered
        && x < cols
        && y < rows
    {
        return (x, y);
    }
    if let Some((x, y)) = priority
        && x < cols
        && y < rows
    {
        return (x, y);
    }
    let center = (cols / 2, rows / 2);
    let mut best = center;
    let mut best_dist = usize::MAX;
    for y in 0..rows {
        for x in 0..cols {
            if !tile_interactive(x, y) {
                continue;
            }
            let d = x.abs_diff(center.0) + y.abs_diff(center.1);
            if d < best_dist {
                best_dist = d;
                best = (x, y);
            }
        }
    }
    best
}

impl GameApp {
    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        if self.input_mode == InputMode::Gamepad {
            if (x - self.mouse_pos.0).hypot(y - self.mouse_pos.1) < 2.0 {
                return;
            }
            self.input_mode = InputMode::Mouse;
            self.gamepad_hold_swap = None;
            self.finish_gamepad_editor_stroke();
            self.ui_focus = None;
            self.last_floating_focus = None;
            self.board_cursor_visual = None;
            self.editor_cursor_visual = None;
        }
        self.mouse_pos = (x, y);
        if let Some(sl) = self.dragging_slider {
            let v = ((x - OPTIONS_SLIDER_X) / 120.0).clamp(0.0, 1.0);
            match sl {
                DragSlider::Music => self.trigger_action(UiAction::SetMusicVol(v)),
                DragSlider::Sfx => self.trigger_action(UiAction::SetSfxVol(v)),
                DragSlider::HdrPaperWhite => self.trigger_action(UiAction::SetHdrPaperWhite(v)),
                DragSlider::HdrPeak => self.trigger_action(UiAction::SetHdrPeak(v)),
            }
        }
        if self.screen == Screen::Editor && self.modals.is_empty() {
            self.editor_mouse_move(x, y);
        }
        self.update_hover_sounds(x, y);
    }

    fn update_hover_sounds(&mut self, x: f32, y: f32) {
        let mut new_btn: Option<(&'static str, Option<&'static str>)> = None;
        for btn in self.current_buttons() {
            if btn.enabled && btn.rect.contains(x, y) {
                new_btn = Some((btn.id, btn.hover_sfx));
                break;
            }
        }
        let next_key = new_btn.map(|b| b.0);
        if next_key != self.hovered_button_id {
            self.hovered_button_id = next_key;
            if let Some((_, Some(sfx))) = new_btn {
                self.audio.play_sfx(sfx);
            }
        }

        if let Some(ModalState::TrophyRoom { page, hover_idx }) = self.modals.last_mut() {
            let next_slot = crate::ui::trophy_room::hit_test_trophy_slot(
                &self.assets,
                &self.renderer.bank,
                *page,
                x,
                y,
            );
            if next_slot != *hover_idx {
                *hover_idx = next_slot;
                self.trophy_hover_age = 0.0;
                if next_slot.is_some() {
                    self.audio.play_sfx("ClickOneSound");
                }
            }
        }

        if self.modals.is_empty() && !self.is_board_busy() {
            let next_tile = if self.screen == Screen::Playing {
                self.campaign_sim.as_ref().and_then(|sim| {
                    let l = BoardLayout::compute(
                        sim.level.cols,
                        sim.level.rows,
                        hud::campaign_board_area(),
                    );
                    l.hit_test(x, y)
                })
            } else if self.screen == Screen::MatchPlaying {
                self.match_sim.as_ref().and_then(|sim| {
                    let l = BoardLayout::compute(
                        sim.level.cols,
                        sim.level.rows,
                        hud::match_play_area(),
                    );
                    l.hit_test(x, y)
                })
            } else {
                None
            };
            if next_tile != self.hovered_tile {
                self.hovered_tile = next_tile;
                if let Some((tx, ty)) = next_tile {
                    let is_mover = if self.screen == Screen::Playing {
                        self.campaign_sim.as_ref().is_some_and(|s| {
                            s.tiles[ty][tx].is_moveable && !s.tiles[ty][tx].is_acting()
                        })
                    } else {
                        self.match_sim.as_ref().is_some_and(|s| {
                            s.play_tiles[ty][tx].is_moveable && !s.play_tiles[ty][tx].is_acting()
                        })
                    };
                    if is_mover {
                        self.audio.play_sfx("ClickOneSound");
                    }
                }
            }
        } else {
            self.hovered_tile = None;
        }
    }

    pub fn on_mouse_down(&mut self, x: f32, y: f32) {
        self.input_mode = InputMode::Mouse;
        self.gamepad_hold_swap = None;
        self.finish_gamepad_editor_stroke();
        self.ui_focus = None;
        self.last_floating_focus = None;
        self.board_cursor_visual = None;
        self.editor_cursor_visual = None;
        self.mouse_pos = (x, y);
        if let Some(ModalState::Options { allow_difficulty }) = self.modals.last() {
            let show_cal = self.hdr_available && self.hdr_manual_calibration;
            let lay = options_layout_for(*allow_difficulty, show_cal);
            if Rect::new(OPTIONS_SLIDER_X - 10.0, lay.fx_y - 4.0, 140.0, 28.0).contains(x, y) {
                self.dragging_slider = Some(DragSlider::Sfx);
                let v = ((x - OPTIONS_SLIDER_X) / 120.0).clamp(0.0, 1.0);
                self.trigger_action(UiAction::SetSfxVol(v));
                return;
            }
            if Rect::new(OPTIONS_SLIDER_X - 10.0, lay.music_y - 4.0, 140.0, 28.0).contains(x, y) {
                self.dragging_slider = Some(DragSlider::Music);
                let v = ((x - OPTIONS_SLIDER_X) / 120.0).clamp(0.0, 1.0);
                self.trigger_action(UiAction::SetMusicVol(v));
                return;
            }
            let hdr_checked =
                self.hdr_available && self.options_pending_hdr.unwrap_or(self.save.config.hdr);
            if show_cal && hdr_checked {
                if let Some(wy) = lay.hdr_white_y
                    && Rect::new(OPTIONS_SLIDER_X - 10.0, wy - 4.0, 140.0, 28.0).contains(x, y)
                {
                    self.dragging_slider = Some(DragSlider::HdrPaperWhite);
                    let v = ((x - OPTIONS_SLIDER_X) / 120.0).clamp(0.0, 1.0);
                    self.trigger_action(UiAction::SetHdrPaperWhite(v));
                    return;
                }
                if let Some(py) = lay.hdr_peak_y
                    && Rect::new(OPTIONS_SLIDER_X - 10.0, py - 4.0, 140.0, 28.0).contains(x, y)
                {
                    self.dragging_slider = Some(DragSlider::HdrPeak);
                    let v = ((x - OPTIONS_SLIDER_X) / 120.0).clamp(0.0, 1.0);
                    self.trigger_action(UiAction::SetHdrPeak(v));
                    return;
                }
            }
        }

        for btn in self.current_buttons() {
            if btn.enabled && btn.rect.contains(x, y) {
                self.drag_start_tile = None;
                self.trigger_action(btn.action);
                return;
            }
        }

        if !self.modals.is_empty() || self.is_board_busy() {
            return;
        }

        if self.screen == Screen::Editor {
            self.editor_mouse_down(x, y);
            return;
        }

        if self.screen == Screen::Playing {
            if let Some(sim) = &mut self.campaign_sim {
                if let Some(tut) = sim.active_tutorial()
                    && tut.click_to_continue()
                {
                    let evs = sim.next_tutorial();
                    let l = BoardLayout::compute(
                        sim.level.cols,
                        sim.level.rows,
                        hud::campaign_board_area(),
                    );
                    self.handle_sim_events(evs, l);
                    return;
                }
                let layout = BoardLayout::compute(
                    sim.level.cols,
                    sim.level.rows,
                    hud::campaign_board_area(),
                );
                self.drag_start_tile = layout.hit_test(x, y);
            }
        } else if self.screen == Screen::MatchPlaying
            && let Some(sim) = &self.match_sim
        {
            let layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_play_area());
            self.drag_start_tile = layout.hit_test(x, y);
        }
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) {
        self.mouse_pos = (x, y);
        self.dragging_slider = None;
        if self.screen == Screen::Editor {
            self.editor_mouse_up();
        }
        let Some(start) = self.drag_start_tile.take() else {
            return;
        };
        if !self.modals.is_empty() || self.is_board_busy() {
            return;
        }
        if self.screen == Screen::Playing {
            let Some(sim) = &mut self.campaign_sim else {
                return;
            };
            let layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::campaign_board_area());
            if let Some(end) = layout.hit_test(x, y) {
                let ev = if end != start {
                    sim.try_swap_drag(start, end)
                } else {
                    sim.click_tile(end.0, end.1)
                };
                self.handle_sim_events(ev, layout);
            }
        } else if self.screen == Screen::MatchPlaying {
            let Some(sim) = &mut self.match_sim else {
                return;
            };
            let layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_play_area());
            if let Some(end) = layout.hit_test(x, y) {
                let ev = if end != start {
                    sim.try_swap_drag(start, end)
                } else {
                    sim.click_tile(end.0, end.1)
                };
                self.handle_sim_events(ev, layout);
            }
        }
    }

    pub fn has_text_modal(&self) -> bool {
        matches!(
            self.modals.last(),
            Some(ModalState::EnterName { .. } | ModalState::TextPrompt { .. })
        )
    }

    pub fn on_text_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        match self.modals.last_mut() {
            Some(ModalState::EnterName { input, .. }) if input.chars().count() < 32 => {
                input.push(ch);
            }
            Some(ModalState::TextPrompt { input, max_len, .. })
                if input.chars().count() < *max_len =>
            {
                input.push(ch);
            }
            _ => {}
        }
    }

    pub fn on_key_backspace(&mut self) {
        if let Some(ModalState::EnterName { input, .. } | ModalState::TextPrompt { input, .. }) =
            self.modals.last_mut()
        {
            input.pop();
        }
    }

    pub fn on_key_enter(&mut self) {
        match self.modals.last() {
            Some(ModalState::EnterName { .. }) => self.trigger_action(UiAction::SubmitName),
            Some(ModalState::TextPrompt { .. }) => self.trigger_action(UiAction::SubmitTextPrompt),
            Some(ModalState::EndlessSetup(cfg)) if cfg.any_enabled() => {
                self.trigger_action(UiAction::StartEndlessRun)
            }
            _ => {}
        }
    }

    pub fn on_key_escape(&mut self) {
        if let Some(ModalState::EnterName { allow_cancel, .. }) = self.modals.last() {
            if *allow_cancel {
                self.pop_modal();
            }
            return;
        }
        if let Some(ModalState::Options { .. }) = self.modals.last() {
            self.commit_options_done();
            return;
        }
        if let Some(top) = self.modals.last() {
            match top {
                ModalState::InGameDifficulty { .. }
                | ModalState::Award { .. }
                | ModalState::Question {
                    id: QuestionId::UnlockMatchNotice(_) | QuestionId::UnlockMirrorNotice(_),
                    ..
                } => return,
                _ => {
                    self.pop_modal();
                    return;
                }
            }
        }
        match self.screen {
            Screen::CustomHub => self.trigger_action(UiAction::HubBackToTitle),
            Screen::Editor => self.trigger_action(UiAction::EditorBack),
            Screen::Playing | Screen::MatchPlaying if self.can_pause() => {
                self.trigger_action(UiAction::PauseGame)
            }
            Screen::Paused => self.trigger_action(UiAction::ResumeGame),
            Screen::Title => {
                if self.title_submenu == TitleSubmenu::DifficultyChoices {
                    self.trigger_action(UiAction::BackToPlayMenu);
                } else if self.title_submenu == TitleSubmenu::PlayChoices {
                    self.trigger_action(UiAction::BackToMainMenu);
                }
            }
            _ => {}
        }
    }

    pub fn current_cursor(&self) -> CursorKind {
        if !self.modals.is_empty() || self.is_board_busy() {
            return CursorKind::Arrow;
        }
        let (mx, my) = self.mouse_pos;
        if self.screen == Screen::Editor {
            let Some(ed) = self.editor.as_ref() else {
                return CursorKind::Arrow;
            };
            for b in build_editor_buttons(ed) {
                if b.enabled && b.rect.contains(mx, my) {
                    return CursorKind::Arrow;
                }
            }
            let layout = BoardLayout::compute(ed.draft.cols, ed.draft.rows, editor_board_area());
            if layout.hit_test(mx, my).is_some() && ed.tool == EditorTool::Rotate {
                return CursorKind::Rotate;
            }
            return CursorKind::Arrow;
        }
        if self.screen == Screen::Playing {
            let Some(sim) = self.campaign_sim.as_ref() else {
                return CursorKind::Arrow;
            };
            if sim.active_tutorial().is_some_and(|t| t.click_to_continue()) {
                return CursorKind::Arrow;
            }
            if !sim.is_ready || (!sim.is_started && sim.active_tutorial().is_none()) {
                return CursorKind::Arrow;
            }
            for b in hud::build_playing_buttons(Some(sim), None, false, &self.hud_anim) {
                if b.enabled && b.rect.contains(mx, my) {
                    return CursorKind::Arrow;
                }
            }
            let layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::campaign_board_area());
            if let Some((tx, ty)) = layout.hit_test(mx, my) {
                let t = &sim.tiles[ty][tx];
                return if t.is_acting() {
                    CursorKind::Wait
                } else if t.is_moveable {
                    CursorKind::Arrow
                } else if t.can_rotate {
                    if sim.is_acting() {
                        CursorKind::Wait
                    } else {
                        CursorKind::Rotate
                    }
                } else {
                    CursorKind::Stop
                };
            }
        } else if self.screen == Screen::MatchPlaying {
            let Some(sim) = self.match_sim.as_ref() else {
                return CursorKind::Arrow;
            };
            if !sim.is_ready || !sim.is_started {
                return CursorKind::Arrow;
            }
            for b in hud::build_playing_buttons(None, Some(sim), false, &self.hud_anim) {
                if b.enabled && b.rect.contains(mx, my) {
                    return CursorKind::Arrow;
                }
            }
            let layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_play_area());
            if let Some((tx, ty)) = layout.hit_test(mx, my) {
                let t = &sim.play_tiles[ty][tx];
                return if t.is_acting() {
                    CursorKind::Wait
                } else if t.is_moveable {
                    CursorKind::Arrow
                } else if t.can_rotate {
                    if sim.is_acting() {
                        CursorKind::Wait
                    } else {
                        CursorKind::Rotate
                    }
                } else {
                    CursorKind::Stop
                };
            }
        }
        CursorKind::Arrow
    }

    pub fn on_gamepad_event(&mut self, event: GamepadEvent) {
        self.input_mode = InputMode::Gamepad;
        if self.handle_gamepad_ui(event) {
            if matches!(event, GamepadEvent::ButtonUp(GamepadButton::South)) {
                self.gamepad_hold_swap = None;
                self.finish_gamepad_editor_stroke();
            } else if matches!(event, GamepadEvent::ButtonUp(GamepadButton::RightTrigger)) {
                self.release_gamepad_trigger_ff();
            }
            return;
        }
        match event {
            GamepadEvent::ButtonUp(GamepadButton::South) => {
                self.gamepad_hold_swap = None;
                self.finish_gamepad_editor_stroke();
            }
            GamepadEvent::ButtonUp(GamepadButton::RightTrigger) => {
                self.release_gamepad_trigger_ff();
            }
            GamepadEvent::ButtonUp(_) => {}
            _ if self.screen == Screen::Editor => {
                self.handle_gamepad_editor_canvas(event);
            }
            _ if self.screen == Screen::Playing && !self.is_board_busy() => {
                self.handle_gamepad_campaign(event);
            }
            _ if self.screen == Screen::MatchPlaying && !self.is_board_busy() => {
                self.handle_gamepad_match(event);
            }
            _ => {}
        }
    }

    fn finish_gamepad_editor_stroke(&mut self) {
        if self.gamepad_editor_painting {
            self.gamepad_editor_painting = false;
            self.editor_mouse_up();
        }
    }

    pub(crate) fn ensure_editor_cursor(&mut self) -> Option<(usize, usize)> {
        let (cols, rows) = self
            .editor
            .as_ref()
            .map(|ed| (ed.draft.cols, ed.draft.rows))?;
        if cols == 0 || rows == 0 {
            return None;
        }
        if let Some((x, y)) = self.editor_cursor
            && x < cols
            && y < rows
        {
            return Some((x, y));
        }
        let layout = BoardLayout::compute(cols, rows, editor_board_area());
        let pos = layout
            .hit_test(self.mouse_pos.0, self.mouse_pos.1)
            .unwrap_or((cols / 2, rows / 2));
        self.editor_cursor = Some(pos);
        Some(pos)
    }

    fn handle_gamepad_editor_canvas(&mut self, event: GamepadEvent) {
        match event {
            GamepadEvent::ButtonUp(GamepadButton::South) => {
                self.finish_gamepad_editor_stroke();
            }
            GamepadEvent::ButtonUp(_) => {}
            GamepadEvent::ButtonDown(GamepadButton::North) => {
                self.finish_gamepad_editor_stroke();
                self.editor_gamepad_zone = EditorGamepadZone::Ui;
                self.sync_ui_focus();
                self.audio.play_sfx("ClickOneSound");
            }
            GamepadEvent::ButtonDown(GamepadButton::East) => {
                self.finish_gamepad_editor_stroke();
                self.trigger_action(UiAction::EditorBack);
                self.sync_ui_focus();
            }
            GamepadEvent::ButtonDown(GamepadButton::Start) => {
                self.finish_gamepad_editor_stroke();
                self.trigger_action(UiAction::EditorTest);
            }
            GamepadEvent::ButtonDown(
                btn @ (GamepadButton::LeftShoulder | GamepadButton::RightShoulder),
            ) => {
                if let Some(ed) = &mut self.editor {
                    let all = EditorTool::ALL;
                    let idx = all.iter().position(|&t| t == ed.tool).unwrap_or(0);
                    let next = if btn == GamepadButton::RightShoulder {
                        (idx + 1) % all.len()
                    } else {
                        (idx + all.len() - 1) % all.len()
                    };
                    ed.tool = all[next];
                    self.audio.play_sfx("ClickOneSound");
                }
            }
            GamepadEvent::ButtonDown(
                btn @ (GamepadButton::LeftTrigger | GamepadButton::RightTrigger),
            ) => {
                if let Some(ed) = &mut self.editor {
                    let delta = if btn == GamepadButton::RightTrigger {
                        1
                    } else {
                        3
                    };
                    ed.brush_dir = (ed.brush_dir + delta) % 4;
                    self.audio.play_sfx("ClickOneSound");
                    self.feedback
                        .on_editor_trigger_rotate(btn == GamepadButton::RightTrigger);
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::West) => {
                let Some((cx, cy)) = self.ensure_editor_cursor() else {
                    return;
                };
                if self
                    .editor
                    .as_mut()
                    .is_some_and(|ed| ed.rotate_cell(cx, cy, 1))
                {
                    self.audio.play_sfx("TwistPieceSound");
                    self.feedback.on_pipe_rotated();
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::South) => {
                let Some((cx, cy)) = self.ensure_editor_cursor() else {
                    return;
                };
                let is_rotate = self
                    .editor
                    .as_ref()
                    .is_some_and(|ed| ed.tool == EditorTool::Rotate);
                if is_rotate {
                    if self
                        .editor
                        .as_mut()
                        .is_some_and(|ed| ed.rotate_cell(cx, cy, 1))
                    {
                        self.audio.play_sfx("TwistPieceSound");
                        self.feedback.on_pipe_rotated();
                    }
                } else {
                    let painted = if let Some(ed) = &mut self.editor {
                        ed.is_painting = true;
                        ed.stroke_undo_pushed = false;
                        ed.last_painted_cell = Some((cx, cy));
                        let ok = ed.paint_cell(cx, cy, true);
                        if ok {
                            ed.stroke_undo_pushed = true;
                        }
                        ok
                    } else {
                        false
                    };
                    self.gamepad_editor_painting = true;
                    if painted {
                        self.audio.play_sfx("PopTwoSound");
                        self.feedback.on_pipe_rotated();
                    }
                }
            }
            GamepadEvent::Dir(dir) => {
                let Some((cx, cy)) = self.ensure_editor_cursor() else {
                    return;
                };
                let Some((cols, rows)) = self
                    .editor
                    .as_ref()
                    .map(|ed| (ed.draft.cols, ed.draft.rows))
                else {
                    return;
                };
                let (nx, ny) = step_grid_pos((cx, cy), cols, rows, dir);
                if (nx, ny) == (cx, cy) {
                    return;
                }
                self.editor_cursor = Some((nx, ny));
                if self.gamepad_editor_painting
                    && let Some(ed) = &mut self.editor
                    && ed.is_painting
                    && ed.tool.supports_drag_paint()
                    && ed.last_painted_cell != Some((nx, ny))
                {
                    ed.last_painted_cell = Some((nx, ny));
                    let need_undo = !ed.stroke_undo_pushed;
                    if ed.paint_cell(nx, ny, need_undo) {
                        ed.stroke_undo_pushed = true;
                        self.audio.play_sfx("PopTwoSound");
                        self.feedback.on_pipe_rotated();
                    }
                }
            }
        }
    }

    pub(crate) fn ensure_campaign_cursor(&mut self) -> Option<(usize, usize)> {
        let sim = self.campaign_sim.as_ref()?;
        let (cols, rows) = (sim.level.cols, sim.level.rows);
        if cols == 0 || rows == 0 {
            return None;
        }
        if let Some((x, y)) = self.board_cursor
            && x < cols
            && y < rows
        {
            return Some((x, y));
        }
        let priority = sim.active_tutorial().and_then(|t| {
            t.wait_for_select
                .or_else(|| t.wait_for_swap.first().copied())
                .or_else(|| t.wait_for_drag.first().copied())
        });
        let pos = pick_initial_cursor(cols, rows, self.hovered_tile, priority, |x, y| {
            let tile = &sim.tiles[y][x];
            (tile.is_moveable || tile.can_rotate) && !tile.is_locked_or_active()
        });
        self.board_cursor = Some(pos);
        Some(pos)
    }

    pub(crate) fn ensure_match_cursor(&mut self) -> Option<(usize, usize)> {
        let sim = self.match_sim.as_ref()?;
        let (cols, rows) = (sim.level.cols, sim.level.rows);
        if cols == 0 || rows == 0 {
            return None;
        }
        if let Some((x, y)) = self.board_cursor
            && x < cols
            && y < rows
        {
            return Some((x, y));
        }
        let pos = pick_initial_cursor(cols, rows, self.hovered_tile, None, |x, y| {
            let tile = &sim.play_tiles[y][x];
            (tile.is_moveable || tile.can_rotate) && !tile.is_locked_or_active()
        });
        self.board_cursor = Some(pos);
        Some(pos)
    }

    fn handle_gamepad_campaign(&mut self, event: GamepadEvent) {
        match event {
            GamepadEvent::ButtonDown(GamepadButton::Start) => {
                if self.can_pause() {
                    self.gamepad_hold_swap = None;
                    self.trigger_action(UiAction::PauseGame);
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::RightTrigger) => {
                let can_ff = self.campaign_sim.as_ref().is_some_and(|s| {
                    s.is_started
                        && !s.finished
                        && !s.fast_forward_latched
                        && s.active_tutorial().is_none()
                });
                if can_ff {
                    if self.save.config.hold_trigger_fast_forward {
                        let initial = !self
                            .campaign_sim
                            .as_ref()
                            .is_some_and(|s| s.fast_forward_triggered);
                        self.gamepad_trigger_ff_held = true;
                        self.feedback.on_valve_release(initial);
                        self.dispatch_campaign_sim(|s| s.set_trigger_fast_forward(true));
                    } else if !self.campaign_sim.as_ref().is_some_and(|s| s.is_accelerated) {
                        self.trigger_action(UiAction::FastForward);
                    }
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::West) => {
                let allow_west_ff =
                    !self.save.config.hold_trigger_fast_forward || !self.gamepad_has_triggers;
                if allow_west_ff
                    && self.campaign_sim.as_ref().is_some_and(|s| {
                        s.is_started
                            && !s.finished
                            && !s.fast_forward_latched
                            && !s.is_accelerated
                            && s.active_tutorial().is_none()
                    })
                {
                    self.trigger_action(UiAction::FastForward);
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::North) => {
                if self
                    .campaign_sim
                    .as_ref()
                    .is_some_and(|s| s.active_tutorial().is_some())
                    && self.hud_anim.skip_clickable()
                {
                    self.gamepad_hold_swap = None;
                    self.trigger_action(UiAction::SkipTutorials);
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::East) => {
                self.gamepad_hold_swap = None;
                if let Some(sim) = &mut self.campaign_sim {
                    sim.selected = None;
                    sim.select_age = 0.0;
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::South) => {
                if self
                    .campaign_sim
                    .as_ref()
                    .is_some_and(|s| s.active_tutorial().is_some_and(|t| t.click_to_continue()))
                {
                    self.gamepad_hold_swap = None;
                    if let Some(sim) = &mut self.campaign_sim {
                        let evs = sim.next_tutorial();
                        let layout = BoardLayout::compute(
                            sim.level.cols,
                            sim.level.rows,
                            hud::campaign_board_area(),
                        );
                        self.handle_sim_events(evs, layout);
                    }
                    return;
                }
                let Some((cx, cy)) = self.ensure_campaign_cursor() else {
                    return;
                };
                let Some(sim) = &mut self.campaign_sim else {
                    return;
                };
                let layout = BoardLayout::compute(
                    sim.level.cols,
                    sim.level.rows,
                    hud::campaign_board_area(),
                );
                let evs = sim.click_tile(cx, cy);
                self.gamepad_hold_swap = (sim.selected == Some((cx, cy))).then_some((cx, cy));
                self.handle_sim_events(evs, layout);
            }
            GamepadEvent::Dir(dir) => {
                let interactive = self.campaign_sim.as_ref().is_some_and(|s| {
                    s.is_ready
                        && (s.is_started || s.active_tutorial().is_some())
                        && !s.finished
                        && !s.active_tutorial().is_some_and(|t| t.click_to_continue())
                });
                if !interactive {
                    return;
                }
                let Some((cx, cy)) = self.ensure_campaign_cursor() else {
                    return;
                };
                let Some((cols, rows)) = self
                    .campaign_sim
                    .as_ref()
                    .map(|s| (s.level.cols, s.level.rows))
                else {
                    return;
                };
                let (nx, ny) = step_grid_pos((cx, cy), cols, rows, dir);
                if (nx, ny) == (cx, cy) {
                    return;
                }
                if self.gamepad_hold_swap == Some((cx, cy)) {
                    self.gamepad_hold_swap = None;
                    if let Some(sim) = &mut self.campaign_sim {
                        let evs = sim.try_swap_drag((cx, cy), (nx, ny));
                        if !evs.is_empty() {
                            self.board_cursor = Some((nx, ny));
                            let layout =
                                BoardLayout::compute(cols, rows, hud::campaign_board_area());
                            self.handle_sim_events(evs, layout);
                            return;
                        }
                    }
                }
                self.board_cursor = Some((nx, ny));
                if self
                    .campaign_sim
                    .as_ref()
                    .is_some_and(|s| s.tiles[ny][nx].is_moveable && !s.tiles[ny][nx].is_acting())
                {
                    self.audio.play_sfx("ClickOneSound");
                }
            }
            GamepadEvent::ButtonDown(_) | GamepadEvent::ButtonUp(_) => {}
        }
    }

    fn handle_gamepad_match(&mut self, event: GamepadEvent) {
        match event {
            GamepadEvent::ButtonDown(GamepadButton::Start) => {
                if self.can_pause() {
                    self.gamepad_hold_swap = None;
                    self.trigger_action(UiAction::PauseGame);
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::East) => {
                self.gamepad_hold_swap = None;
                if let Some(sim) = &mut self.match_sim {
                    sim.selected = None;
                    sim.select_age = 0.0;
                }
            }
            GamepadEvent::ButtonDown(GamepadButton::South) => {
                let Some((cx, cy)) = self.ensure_match_cursor() else {
                    return;
                };
                let Some(sim) = &mut self.match_sim else {
                    return;
                };
                let layout =
                    BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_play_area());
                let evs = sim.click_tile(cx, cy);
                self.gamepad_hold_swap = (sim.selected == Some((cx, cy))).then_some((cx, cy));
                self.handle_sim_events(evs, layout);
            }
            GamepadEvent::Dir(dir) => {
                let interactive = self
                    .match_sim
                    .as_ref()
                    .is_some_and(|s| s.is_ready && s.is_started && !s.finished);
                if !interactive {
                    return;
                }
                let Some((cx, cy)) = self.ensure_match_cursor() else {
                    return;
                };
                let Some((cols, rows)) = self
                    .match_sim
                    .as_ref()
                    .map(|s| (s.level.cols, s.level.rows))
                else {
                    return;
                };
                let (nx, ny) = step_grid_pos((cx, cy), cols, rows, dir);
                if (nx, ny) == (cx, cy) {
                    return;
                }
                if self.gamepad_hold_swap == Some((cx, cy)) {
                    self.gamepad_hold_swap = None;
                    if let Some(sim) = &mut self.match_sim {
                        let evs = sim.try_swap_drag((cx, cy), (nx, ny));
                        if !evs.is_empty() {
                            self.board_cursor = Some((nx, ny));
                            let layout = BoardLayout::compute(cols, rows, hud::match_play_area());
                            self.handle_sim_events(evs, layout);
                            return;
                        }
                    }
                }
                self.board_cursor = Some((nx, ny));
                if self.match_sim.as_ref().is_some_and(|s| {
                    s.play_tiles[ny][nx].is_moveable && !s.play_tiles[ny][nx].is_acting()
                }) {
                    self.audio.play_sfx("ClickOneSound");
                }
            }
            GamepadEvent::ButtonDown(_) | GamepadEvent::ButtonUp(_) => {}
        }
    }
}
