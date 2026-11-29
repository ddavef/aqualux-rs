// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use crate::game::{GameColor, Tile};
use crate::render::board_underlay::tile_xform;
use crate::render::easing::{back_out, quad_out, strong_in};
use crate::render::{
    BoardAnim, BoardLayout, Canvas, Rect, draw_cursor, draw_fireworks, draw_score_blurbs,
};
use crate::ui::champion::{
    ChampionState, build_champion_buttons, render_champion_screen_with_focus,
};
use crate::ui::nav::{BoardCursorMode, UiFocusRender, UiFocusStyle, UiNavContext};
use crate::ui::summary::{SummaryState, build_summary_buttons, render_summary_screen_with_focus};
use crate::ui::widgets::UiButton;
use crate::ui::{
    EditorGamepadZone, GameApp, InputMode, PlayMode, Screen, custom_hub, editor, hud, modals, nav,
    splash, title,
};

impl GameApp {
    fn gamepad_modal_focus(&self) -> Option<UiFocusRender> {
        if self.input_mode != InputMode::Gamepad || self.modals.is_empty() {
            return None;
        }
        let focus = self.ui_focus.as_ref()?;
        if !matches!(focus.context, UiNavContext::Modal { .. }) {
            return None;
        }
        Some(UiFocusRender {
            rect: focus.display_rect,
            style: focus.style,
            alpha: 1.0,
            scale: 1.0,
            settle: focus.settle,
        })
    }

    fn gamepad_title_focus(&self) -> Option<UiFocusRender> {
        if self.input_mode != InputMode::Gamepad || !self.modals.is_empty() {
            return None;
        }
        if self.title_hiding.is_none()
            && let Some(focus) = &self.ui_focus
            && matches!(focus.context, UiNavContext::Title(_))
        {
            return Some(UiFocusRender {
                rect: focus.display_rect,
                style: focus.style,
                alpha: 1.0,
                scale: 1.0,
                settle: focus.settle,
            });
        }
        let last_btn_id = self
            .last_floating_focus
            .filter(|(scr, _, _)| *scr == Screen::Title)
            .map(|(_, id, _)| id);
        title::title_button_visual_pose(
            self.title_submenu,
            &self.save,
            &self.renderer.fonts,
            self.title_age,
            self.title_menu_anim,
            self.title_wait_profile_latched,
            self.title_hiding.as_ref().map(|h| h.0),
            last_btn_id,
        )
        .map(|(rect, alpha, scale)| UiFocusRender {
            rect,
            style: UiFocusStyle::FloatingText,
            alpha,
            scale,
            settle: 0.0,
        })
    }

    fn gamepad_pause_focus(&self) -> Option<UiFocusRender> {
        if self.input_mode != InputMode::Gamepad || !self.modals.is_empty() {
            return None;
        }
        let focus = self.ui_focus.as_ref()?;
        if focus.context != UiNavContext::Paused {
            return None;
        }
        let scale = 0.88 + 0.12 * back_out((self.pause_elapsed / 0.35).clamp(0.0, 1.0));
        Some(UiFocusRender {
            rect: focus.display_rect,
            style: focus.style,
            alpha: 1.0,
            scale,
            settle: focus.settle,
        })
    }

    fn gamepad_summary_focus(&self, sum: &SummaryState) -> Option<UiFocusRender> {
        if self.input_mode != InputMode::Gamepad || !self.modals.is_empty() {
            return None;
        }
        if sum.age < 2.9 {
            return None;
        }
        let fade_late = sum
            .hiding
            .map(|(h, _)| 1.0 - quad_out(((h - 0.5) / 1.5).clamp(0.0, 1.0)))
            .unwrap_or(1.0);
        let ba = strong_in(((sum.age - 2.9) / 0.8).clamp(0.0, 1.0)) * fade_late;
        if sum.hiding.is_some() {
            let rect = self
                .last_floating_focus
                .filter(|(scr, _, _)| *scr == Screen::Summary)
                .map(|(_, _, r)| r)
                .unwrap_or_else(|| Rect::new(255.0, 494.0, 320.0, 38.0));
            return Some(UiFocusRender {
                rect,
                style: UiFocusStyle::FloatingText,
                alpha: ba,
                scale: 1.0,
                settle: 0.0,
            });
        }
        if let Some(focus) = &self.ui_focus
            && focus.context == UiNavContext::Summary
        {
            return Some(UiFocusRender {
                rect: focus.display_rect,
                style: focus.style,
                alpha: ba,
                scale: 1.0,
                settle: focus.settle,
            });
        }
        let u = ((sum.age - 2.9) / 0.65).clamp(0.0, 1.0);
        Some(UiFocusRender {
            rect: Rect::new(255.0, 494.0, 320.0, 38.0),
            style: UiFocusStyle::FloatingText,
            alpha: ba,
            scale: 0.86 + 0.14 * back_out(u),
            settle: (1.0 - u) * 0.5,
        })
    }

    fn gamepad_champion_focus(&self, ch: &ChampionState) -> Option<UiFocusRender> {
        if self.input_mode != InputMode::Gamepad || !self.modals.is_empty() {
            return None;
        }
        let hide_a = ch
            .hiding
            .map(|(h, _)| 1.0 - quad_out(h.clamp(0.0, 1.0)))
            .unwrap_or(1.0);
        if ch.hiding.is_some() {
            let (id, rect) = self
                .last_floating_focus
                .filter(|(scr, _, _)| *scr == Screen::Champion)
                .map(|(_, id, r)| (id, r))
                .unwrap_or(("ch_menu", Rect::new(220.0, 526.0, 230.0, 40.0)));
            let start_t = if id == "ch_quit" { 8.3 } else { 8.0 };
            if ch.age < start_t {
                return None;
            }
            let alpha = quad_out(((ch.age - start_t) / 2.0).clamp(0.0, 1.0)) * hide_a;
            return Some(UiFocusRender {
                rect,
                style: UiFocusStyle::FloatingText,
                alpha,
                scale: 1.0,
                settle: 0.0,
            });
        }
        let focus = self.ui_focus.as_ref()?;
        if focus.context != UiNavContext::Champion {
            return None;
        }
        let start_t = if focus.id == "ch_quit" { 8.3 } else { 8.0 };
        let alpha = quad_out(((ch.age - start_t) / 2.0).clamp(0.0, 1.0)) * hide_a;
        Some(UiFocusRender {
            rect: focus.display_rect,
            style: focus.style,
            alpha,
            scale: 1.0,
            settle: focus.settle,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sim_board_cursor(
        &self,
        canvas: &mut Canvas,
        tiles: &[Vec<Tile>],
        layout: BoardLayout,
        liquid_color: GameColor,
        selected: Option<(usize, usize)>,
        board_anim: BoardAnim,
        board_interactive: bool,
        allow_popin: bool,
    ) {
        if self.input_mode != InputMode::Gamepad || !self.modals.is_empty() {
            return;
        }
        let Some((gx, gy)) = self.board_cursor else {
            return;
        };
        let Some(tile) = tiles.get(gy).and_then(|row| row.get(gx)) else {
            return;
        };
        let cols = tiles.first().map(|r| r.len()).unwrap_or(0);
        let mode = if self.gamepad_hold_swap == Some((gx, gy)) || selected == Some((gx, gy)) {
            BoardCursorMode::Holding
        } else if tile.can_rotate && !tile.is_locked_or_active() {
            BoardCursorMode::Rotatable(liquid_color)
        } else if tile.is_moveable && !tile.is_locked_or_active() {
            BoardCursorMode::Movable(liquid_color)
        } else {
            BoardCursorMode::Locked
        };

        match board_anim {
            BoardAnim::HideDrop { elapsed, .. } => {
                let alpha = 1.0 - quad_out((elapsed / 0.22).clamp(0.0, 1.0));
                if alpha <= 0.004 {
                    return;
                }
                let (fx, fy) = self
                    .board_cursor_visual
                    .map(|v| (v.grid_x, v.grid_y))
                    .unwrap_or((gx as f32, gy as f32));
                let cx = layout.origin_x + (fx + 0.5) * layout.tile_px;
                let cy = layout.origin_y + (fy + 0.5) * layout.tile_px;
                nav::draw_aqualux_board_cursor(
                    canvas,
                    cx,
                    cy,
                    layout.tile_px,
                    mode,
                    alpha,
                    1.0,
                    0.0,
                    self.time,
                );
            }
            BoardAnim::PopIn { .. } if allow_popin => {
                let (tx, ty, tpx, alpha, _) =
                    tile_xform(tile, 0, cols, 0.0, layout, false, board_anim);
                if alpha <= 0.01 || tpx <= 1.0 {
                    return;
                }
                let scale = (tpx / layout.tile_px).max(0.01);
                nav::draw_aqualux_board_cursor(
                    canvas,
                    tx,
                    ty,
                    layout.tile_px,
                    mode,
                    alpha,
                    scale,
                    0.0,
                    self.time,
                );
            }
            BoardAnim::Active if board_interactive => {
                let (fx, fy, settle, appear_age) = self
                    .board_cursor_visual
                    .map(|v| (v.grid_x, v.grid_y, v.settle, v.appear_age))
                    .unwrap_or((gx as f32, gy as f32, 0.0, 1.0));
                let cx = layout.origin_x + (fx + 0.5) * layout.tile_px;
                let cy = layout.origin_y + (fy + 0.5) * layout.tile_px;
                let appear_scale = 0.72 + 0.28 * back_out((appear_age / 0.24).clamp(0.0, 1.0));
                let appear_alpha = quad_out((appear_age / 0.18).clamp(0.0, 1.0));
                nav::draw_aqualux_board_cursor(
                    canvas,
                    cx,
                    cy,
                    layout.tile_px,
                    mode,
                    appear_alpha,
                    appear_scale,
                    settle,
                    self.time,
                );
            }
            _ => {}
        }
    }
}

impl GameApp {
    pub(crate) fn current_buttons(&self) -> Vec<UiButton> {
        if let Some(top) = self.modals.last() {
            return modals::build_modal_buttons(
                top,
                &self.assets,
                &self.renderer.bank,
                &self.renderer.fonts,
                &self.save,
                self.hdr_available,
                self.hdr_manual_calibration,
            );
        }
        match self.screen {
            Screen::Splash => Vec::new(),
            Screen::Title => title::build_title_buttons(
                self.title_submenu,
                &self.save,
                &self.renderer.fonts,
                self.title_age,
                self.title_menu_anim,
                self.title_profile_anim,
                self.title_wait_profile_latched,
                self.title_hiding.as_ref().map(|h| h.0),
            ),
            Screen::CustomHub => {
                custom_hub::build_custom_hub_buttons(&self.custom_packs, &self.custom_hub)
            }
            Screen::Editor => self
                .editor
                .as_ref()
                .map(editor::build_editor_buttons)
                .unwrap_or_default(),
            Screen::Playing | Screen::MatchPlaying => hud::build_playing_buttons(
                self.campaign_sim.as_ref(),
                self.match_sim.as_ref(),
                self.is_board_busy(),
                &self.hud_anim,
            ),
            Screen::Paused => modals::build_pause_buttons(),
            Screen::Summary => self
                .summary_state
                .as_ref()
                .map(build_summary_buttons)
                .unwrap_or_default(),
            Screen::Champion => self
                .champion_state
                .as_ref()
                .map(build_champion_buttons)
                .unwrap_or_default(),
        }
    }

    pub fn render(&mut self, canvas: &mut Canvas) {
        if self.screen == Screen::Splash {
            splash::render_splash(canvas, &self.renderer.bank, self.splash_age);
            if self.cursor_in_window && self.input_mode == InputMode::Mouse {
                draw_cursor(
                    canvas,
                    &self.renderer.bank,
                    self.current_cursor(),
                    self.mouse_pos.0,
                    self.mouse_pos.1,
                );
            }
            return;
        }

        let ui_mouse_pos = if self.input_mode == InputMode::Gamepad {
            self.ui_focus
                .as_ref()
                .map(|f| (f.rect.x + f.rect.w * 0.5, f.rect.y + f.rect.h * 0.5))
                .unwrap_or((-999.0, -999.0))
        } else {
            self.mouse_pos
        };
        let bg_ui_mouse_pos = if self.input_mode == InputMode::Gamepad && !self.modals.is_empty() {
            (-999.0, -999.0)
        } else {
            ui_mouse_pos
        };

        if self.screen == Screen::Title {
            let title_focus = self.gamepad_title_focus();
            let title_ui_mouse = if self.input_mode == InputMode::Gamepad && self.modals.is_empty()
            {
                title_focus
                    .map(|f| (f.rect.x + f.rect.w * 0.5, f.rect.y + f.rect.h * 0.5))
                    .unwrap_or(bg_ui_mouse_pos)
            } else {
                bg_ui_mouse_pos
            };
            title::render_title_screen(
                canvas,
                &self.assets,
                &self.renderer.bank,
                &self.renderer.backgrounds,
                &self.renderer.fonts,
                &self.bg_anim,
                &self.save,
                self.title_submenu,
                self.title_age,
                self.title_menu_anim,
                self.title_profile_anim,
                self.title_wait_profile_latched,
                self.title_hiding.as_ref().map(|h| h.0),
                !self.modals.is_empty(),
                title_ui_mouse,
                title_focus,
                self.time,
            );
            if let Some(ch) = &self.champion_state {
                let ch_focus = self.gamepad_champion_focus(ch);
                render_champion_screen_with_focus(
                    canvas,
                    &self.renderer.bank,
                    &self.renderer.fonts,
                    ch,
                    bg_ui_mouse_pos,
                    ch_focus,
                    self.time,
                );
            }
        } else if self.screen == Screen::CustomHub {
            self.renderer
                .draw_background(canvas, &self.assets, &self.bg_anim);
            custom_hub::render_custom_hub(
                canvas,
                &self.renderer.bank,
                &self.renderer.fonts,
                &self.custom_packs,
                &self.custom_hub,
                bg_ui_mouse_pos,
            );
        } else if self.screen == Screen::Editor {
            self.renderer
                .draw_background(canvas, &self.assets, &self.bg_anim);
            if let Some(ed) = &self.editor {
                let (editor_ui_mouse, gamepad_cell, gamepad_vis) =
                    if self.input_mode == InputMode::Gamepad && self.modals.is_empty() {
                        if self.editor_gamepad_zone == EditorGamepadZone::Canvas {
                            let cell = self
                                .editor_cursor
                                .filter(|&(x, y)| x < ed.draft.cols && y < ed.draft.rows)
                                .or(Some((ed.draft.cols / 2, ed.draft.rows / 2)));
                            let vis = self.editor_cursor_visual.map(|v| {
                                let asc =
                                    0.72 + 0.28 * back_out((v.appear_age / 0.24).clamp(0.0, 1.0));
                                let aa = quad_out((v.appear_age / 0.18).clamp(0.0, 1.0));
                                (v.grid_x, v.grid_y, aa, asc, v.settle)
                            });
                            ((-999.0, -999.0), cell, vis)
                        } else {
                            (bg_ui_mouse_pos, None, None)
                        }
                    } else {
                        (self.mouse_pos, None, None)
                    };
                editor::render_editor(
                    canvas,
                    &mut self.renderer,
                    ed,
                    self.save.config.color_blind,
                    self.time,
                    editor_ui_mouse,
                    !self.modals.is_empty(),
                    gamepad_cell,
                    gamepad_vis,
                    self.gamepad_editor_painting,
                );
            }
        } else if self.screen == Screen::Champion {
            self.renderer
                .draw_background(canvas, &self.assets, &self.bg_anim);
            if let Some(ch) = &self.champion_state {
                let ch_focus = self.gamepad_champion_focus(ch);
                render_champion_screen_with_focus(
                    canvas,
                    &self.renderer.bank,
                    &self.renderer.fonts,
                    ch,
                    bg_ui_mouse_pos,
                    ch_focus,
                    self.time,
                );
            }
        } else {
            self.renderer
                .draw_background(canvas, &self.assets, &self.bg_anim);
            let keep_paused_dim = self.screen == Screen::Paused;
            if self.campaign_sim.is_some()
                && (self.screen != Screen::Summary
                    || self.board_hide.is_some()
                    || self.hud_anim.overlay_alpha > 0.004)
            {
                self.render_campaign(canvas, keep_paused_dim);
            } else if self.match_sim.is_some() {
                self.render_match(canvas, keep_paused_dim);
            }
            if self.screen == Screen::Paused {
                let exit_label = match self.play_mode {
                    PlayMode::EditorTest { .. } => "Back to Editor",
                    PlayMode::CustomPack { .. } => "Custom Packs",
                    _ => "Main Menu",
                };
                let pause_mouse = if self.modals.is_empty() {
                    bg_ui_mouse_pos
                } else {
                    (-999.0, -999.0)
                };
                let pause_focus = self.gamepad_pause_focus();
                modals::render_pause_menu_with_focus(
                    canvas,
                    &self.renderer.fonts,
                    exit_label,
                    pause_mouse,
                    self.pause_elapsed,
                    pause_focus,
                    self.time,
                );
            } else if self.screen == Screen::Summary
                && let Some(sum) = &self.summary_state
            {
                let fw_alpha = sum
                    .hiding
                    .map(|(h, _)| 1.0 - crate::render::easing::quad_out(h.clamp(0.0, 1.0)))
                    .unwrap_or(1.0);
                draw_fireworks(canvas, &self.renderer.bank, &self.fireworks, fw_alpha);
                let sum_focus = self.gamepad_summary_focus(sum);
                render_summary_screen_with_focus(
                    canvas,
                    &self.renderer.bank,
                    &self.renderer.fonts,
                    sum,
                    bg_ui_mouse_pos,
                    sum_focus,
                    self.time,
                );
            }
        }

        draw_score_blurbs(canvas, &self.renderer.fonts, &self.blurbs);
        if let Some(banner) = &self.info_banner {
            hud::draw_level_info_screen(
                canvas,
                &self.renderer.fonts,
                &banner.title,
                &banner.description,
                banner.elapsed,
                banner.delay,
            );
        }
        if let Some((txt, age)) = &self.status_toast {
            if self.screen == Screen::Editor {
                hud::draw_editor_toast(canvas, &self.renderer.fonts, txt, *age);
            } else {
                hud::draw_status_toast(canvas, &self.renderer.fonts, txt, *age);
            }
        }
        if !self.modals.is_empty() {
            let win_chk = !self
                .options_pending_fullscreen
                .unwrap_or(self.save.config.fullscreen);
            let hdr_chk =
                self.hdr_available && self.options_pending_hdr.unwrap_or(self.save.config.hdr);
            let modal_focus = self.gamepad_modal_focus();
            modals::render_modal_stack_with_focus(
                canvas,
                &self.assets,
                &self.renderer.bank,
                &self.renderer.fonts,
                &self.save,
                &self.modals,
                &self.modal_ages,
                self.trophy_hover_age,
                win_chk,
                hdr_chk,
                self.hdr_available,
                self.hdr_manual_calibration,
                self.time,
                ui_mouse_pos,
                modal_focus,
            );
        }
        if self.input_mode == InputMode::Gamepad
            && self.modals.is_empty()
            && let Some(focus) = &self.ui_focus
            && matches!(
                focus.context,
                UiNavContext::CustomHub | UiNavContext::EditorUi
            )
        {
            nav::draw_gamepad_ui_focus(
                canvas,
                UiFocusRender {
                    rect: focus.display_rect,
                    style: focus.style,
                    alpha: 1.0,
                    scale: 1.0,
                    settle: focus.settle,
                },
                self.time,
            );
        }
        if let Some(sa) = self.splash_overlay_age {
            splash::render_splash_overlay(canvas, &self.renderer.bank, sa);
        }
        if self.cursor_in_window && self.input_mode == InputMode::Mouse {
            draw_cursor(
                canvas,
                &self.renderer.bank,
                self.current_cursor(),
                self.mouse_pos.0,
                self.mouse_pos.1,
            );
        }
    }

    fn current_board_anim(&self) -> BoardAnim {
        if let Some((elapsed, delay, _, _)) = self.board_hide {
            BoardAnim::HideDrop { elapsed, delay }
        } else if let Some((elapsed, start_delay, _, _)) = self.board_pop_elapsed {
            BoardAnim::PopIn {
                elapsed,
                start_delay,
            }
        } else if self.screen == Screen::Paused {
            BoardAnim::Obscured {
                alpha: self.pause_fade,
            }
        } else {
            BoardAnim::Active
        }
    }

    fn render_campaign(&mut self, canvas: &mut Canvas, paused: bool) {
        let board_anim = self.current_board_anim();
        let Some(sim) = self.campaign_sim.as_ref() else {
            return;
        };
        let layout =
            BoardLayout::compute(sim.level.cols, sim.level.rows, hud::campaign_board_area());
        let board_interactive = self.modals.is_empty()
            && !paused
            && self.screen != Screen::Summary
            && !self.is_board_busy()
            && sim.is_ready
            && (sim.is_started || sim.active_tutorial().is_some())
            && !sim.active_tutorial().is_some_and(|t| t.click_to_continue());
        let gp_pos = if board_interactive && self.input_mode == InputMode::Gamepad {
            self.board_cursor
                .filter(|&(x, y)| x < sim.level.cols && y < sim.level.rows)
        } else {
            None
        };
        let hover = if !board_interactive {
            None
        } else if self.input_mode == InputMode::Gamepad {
            gp_pos
        } else {
            layout.hit_test(self.mouse_pos.0, self.mouse_pos.1)
        };
        let swap_elig = sim
            .selected
            .map(|s| sim.get_swap_eligible(s))
            .unwrap_or_default();
        let color_blind = self
            .options_board_color_blind
            .unwrap_or(self.save.config.color_blind);

        if self.screen != Screen::Summary || self.board_hide.is_some() {
            self.renderer.draw_board(
                canvas,
                &sim.tiles,
                layout,
                sim.selected,
                &swap_elig,
                hover,
                sim.select_age,
                &self.leaks,
                color_blind,
                false,
                board_anim,
                self.board_age,
            );
            let allow_popin = !paused
                && self.screen != Screen::Summary
                && !sim.finished
                && !sim.active_tutorial().is_some_and(|t| t.click_to_continue());
            self.draw_sim_board_cursor(
                canvas,
                &sim.tiles,
                layout,
                sim.level.liquid_color,
                sim.selected,
                board_anim,
                board_interactive,
                allow_popin,
            );
        }
        if self.hud_anim.overlay_alpha > 0.004
            || (!paused && self.screen != Screen::Summary && sim.active_tutorial().is_some())
        {
            hud::render_campaign_hud(
                canvas,
                &self.renderer.bank,
                &self.renderer.fonts,
                sim,
                layout,
                self.hud_score_roller.value(),
                self.hud_moves_roller.value(),
                self.hud_time_roller.value(),
                self.tut_age,
                self.ff_hint_age,
                self.mouse_pos,
                self.is_board_busy(),
                self.play_mode == PlayMode::Campaign,
                &self.hud_anim,
                !paused && self.screen != Screen::Summary,
            );
        }
    }

    pub(crate) fn match_preview_alpha(&self) -> f32 {
        if let Some((elapsed, _, _, _)) = self.board_hide {
            1.0 - crate::render::easing::quad_out((elapsed / 1.0).clamp(0.0, 1.0))
        } else if let Some((elapsed, _, _, _)) = self.board_pop_elapsed {
            crate::render::easing::quad_out(((elapsed - 1.0) / 1.0).clamp(0.0, 1.0))
        } else {
            1.0
        }
    }

    fn render_match(&mut self, canvas: &mut Canvas, paused: bool) {
        let board_anim = self.current_board_anim();
        let preview_alpha = self.match_preview_alpha();
        let Some(sim) = self.match_sim.as_ref() else {
            return;
        };
        let play_layout =
            BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_play_area());
        let board_interactive = self.modals.is_empty()
            && !paused
            && !self.is_board_busy()
            && sim.is_ready
            && sim.is_started;
        let gp_pos = if board_interactive && self.input_mode == InputMode::Gamepad {
            self.board_cursor
                .filter(|&(x, y)| x < sim.level.cols && y < sim.level.rows)
        } else {
            None
        };
        let hover = if !board_interactive {
            None
        } else if self.input_mode == InputMode::Gamepad {
            gp_pos
        } else {
            play_layout.hit_test(self.mouse_pos.0, self.mouse_pos.1)
        };
        let swap_elig = sim
            .selected
            .map(|s| sim.get_swap_eligible(s))
            .unwrap_or_default();
        let color_blind = self
            .options_board_color_blind
            .unwrap_or(self.save.config.color_blind);

        self.renderer.draw_board(
            canvas,
            &sim.play_tiles,
            play_layout,
            sim.selected,
            &swap_elig,
            hover,
            sim.select_age,
            &[],
            color_blind,
            false,
            board_anim,
            self.board_age,
        );
        self.draw_sim_board_cursor(
            canvas,
            &sim.play_tiles,
            play_layout,
            sim.level.liquid_color,
            sim.selected,
            board_anim,
            board_interactive,
            !paused && !sim.finished,
        );

        if !paused && preview_alpha > 0.004 {
            let goal_layout =
                BoardLayout::compute(sim.level.cols, sim.level.rows, hud::match_preview_area());
            self.renderer.draw_board(
                canvas,
                &sim.goal_tiles,
                goal_layout,
                None,
                &[],
                None,
                0.0,
                &[],
                color_blind,
                sim.mirror_mode,
                BoardAnim::Preview {
                    alpha: preview_alpha,
                },
                self.board_age,
            );
        }
        if self.hud_anim.overlay_alpha > 0.004 || (!paused && preview_alpha > 0.004) {
            hud::render_match_hud(
                canvas,
                &self.renderer.bank,
                &self.renderer.fonts,
                sim,
                self.hud_score_roller.value(),
                self.mouse_pos,
                self.is_board_busy(),
                preview_alpha,
                &self.hud_anim,
                !paused,
            );
        }
    }
}
