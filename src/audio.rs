// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ddavef aqualux-rs

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::collections::HashMap;
use std::io::Cursor;

pub fn music_for_background(bg_id: &str) -> &'static str {
    match bg_id.trim().to_ascii_lowercase().as_str() {
        "nighthills" => "GlideMusic",
        "daysky" | "bluesky" => "InGameLittleRayMusic",
        "snowyhills" | "snowhills" => "IstanbulMusic",
        "outerspace" | "spacesky" => "DriftingMusic",
        _ => "GlideMusic",
    }
}

struct DelayedAudio {
    remaining: f32,
    is_music: bool,
    name: String,
    vol_scale: f32,
    loop_forever: bool,
}

pub struct DecodedPcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

/// Decodes an embedded MP3/WAV asset buffer into interleaved `f32` PCM samples.
pub fn decode_sound_pcm(bytes: &[u8]) -> Option<DecodedPcm> {
    let dec = Decoder::new(Cursor::new(bytes.to_vec())).ok()?;
    let sample_rate = dec.sample_rate().get();
    let channels = dec.channels().get();
    let samples: Vec<f32> = dec.collect();
    if samples.is_empty() {
        return None;
    }
    Some(DecodedPcm {
        sample_rate,
        channels,
        samples,
    })
}

/// Formats decoded PCM for a DualSense USB audio output sink, leaving channels 2+ strictly silent
/// so chimes on 4-channel Surround/Pro sinks never buzz the VCM haptic actuators.
pub fn format_pcm_for_dualsense(src: &DecodedPcm, out_channels: u16, volume: f32) -> Vec<f32> {
    let src_ch = src.channels.max(1) as usize;
    let out_ch = out_channels.max(1) as usize;
    let vol = volume.clamp(0.0, 1.0);
    let frames = src.samples.len() / src_ch;
    let mut out = Vec::with_capacity(frames * out_ch);
    for frame in src.samples.chunks_exact(src_ch) {
        let (l, r) = if src_ch == 1 {
            (frame[0] * vol, frame[0] * vol)
        } else {
            (frame[0] * vol, frame[1] * vol)
        };
        if out_ch == 1 {
            out.push((l + r) * 0.5);
        } else {
            out.push(l);
            out.push(r);
            out.extend(std::iter::repeat_n(0.0, out_ch - 2));
        }
    }
    out
}

pub struct AudioEngine {
    device_sink: Option<MixerDeviceSink>,
    music_player: Option<Player>,
    current_music: Option<String>,
    sounds: HashMap<String, Vec<u8>>,
    delayed: Vec<DelayedAudio>,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub controller_speaker_enabled: bool,
    pub controller_speaker_active: bool,
    controller_sfx_queue: std::cell::RefCell<Vec<(String, f32)>>,
    window_focused: bool,
    #[cfg(test)]
    music_play_count: u32,
    #[cfg(test)]
    sfx_log: std::cell::RefCell<Vec<String>>,
}

impl AudioEngine {
    pub fn new(sounds: HashMap<String, Vec<u8>>, music_vol: f32, sfx_vol: f32) -> Self {
        let device_sink = DeviceSinkBuilder::open_default_sink().ok().map(|mut s| {
            s.log_on_drop(false);
            s
        });
        Self {
            device_sink,
            music_player: None,
            current_music: None,
            sounds,
            delayed: Vec::new(),
            music_volume: music_vol.clamp(0.0, 1.0),
            sfx_volume: sfx_vol.clamp(0.0, 1.0),
            controller_speaker_enabled: true,
            controller_speaker_active: false,
            controller_sfx_queue: std::cell::RefCell::new(Vec::new()),
            window_focused: true,
            #[cfg(test)]
            music_play_count: 0,
            #[cfg(test)]
            sfx_log: std::cell::RefCell::new(Vec::new()),
        }
    }

    pub fn effective_music_volume(&self) -> f32 {
        if self.window_focused {
            self.music_volume
        } else {
            0.0
        }
    }

    pub fn effective_sfx_volume(&self) -> f32 {
        if self.window_focused {
            self.sfx_volume
        } else {
            0.0
        }
    }

    pub fn set_window_focused(&mut self, focused: bool) {
        self.window_focused = focused;
        self.apply_volumes();
    }

    pub fn apply_volumes(&self) {
        if let Some(player) = &self.music_player {
            player.set_volume(self.effective_music_volume());
        }
    }

    pub fn update(&mut self, dt: f32) {
        if self.delayed.is_empty() {
            return;
        }
        let mut ready = Vec::new();
        let mut i = 0;
        while i < self.delayed.len() {
            self.delayed[i].remaining -= dt;
            if self.delayed[i].remaining <= 0.0 {
                ready.push(self.delayed.swap_remove(i));
            } else {
                i += 1;
            }
        }
        for item in ready {
            if item.is_music {
                self.play_music(&item.name, item.loop_forever);
            } else {
                self.play_sfx_vol(&item.name, item.vol_scale);
            }
        }
    }

    pub fn clear_delayed(&mut self) {
        self.delayed.clear();
    }

    #[cfg(test)]
    pub fn delayed_sfx(&self) -> Vec<(&str, f32)> {
        self.delayed
            .iter()
            .filter(|item| !item.is_music)
            .map(|item| (item.name.as_str(), item.remaining))
            .collect()
    }

    #[cfg(test)]
    pub fn music_play_count(&self) -> u32 {
        self.music_play_count
    }

    #[cfg(test)]
    pub fn take_sfx_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.sfx_log.borrow_mut())
    }

    pub fn play_music(&mut self, name: &str, loop_forever: bool) {
        self.stop_music();
        self.current_music = Some(name.to_string());
        #[cfg(test)]
        {
            self.music_play_count += 1;
        }
        let Some(sink) = &self.device_sink else {
            return;
        };
        let Some(bytes) = self.sounds.get(name) else {
            return;
        };
        let Ok(decoder) = Decoder::new(Cursor::new(bytes.clone())) else {
            return;
        };
        let player = Player::connect_new(sink.mixer());
        player.set_volume(self.effective_music_volume());
        if loop_forever {
            player.append(decoder.repeat_infinite());
        } else {
            player.append(decoder);
        }
        self.music_player = Some(player);
    }

    pub fn play_music_delayed(&mut self, name: &str, delay_secs: f32, loop_forever: bool) {
        if delay_secs <= 0.0 {
            self.play_music(name, loop_forever);
            return;
        }
        self.delayed.push(DelayedAudio {
            remaining: delay_secs,
            is_music: true,
            name: name.to_string(),
            vol_scale: 1.0,
            loop_forever,
        });
    }

    pub fn stop_music(&mut self) {
        if let Some(player) = self.music_player.take() {
            player.stop();
        }
        self.current_music = None;
    }

    pub fn play_sfx(&self, name: &str) {
        self.play_sfx_vol(name, 1.0);
    }

    pub fn play_sfx_vol(&self, name: &str, vol_scale: f32) {
        let vol = (self.effective_sfx_volume() * vol_scale).clamp(0.0, 1.0);
        if vol <= 0.001 {
            return;
        }
        #[cfg(test)]
        {
            self.sfx_log.borrow_mut().push(name.to_string());
        }
        let Some(sink) = &self.device_sink else {
            return;
        };
        let Some(bytes) = self.sounds.get(name) else {
            return;
        };
        let Ok(decoder) = Decoder::new(Cursor::new(bytes.clone())) else {
            return;
        };
        let player = Player::connect_new(sink.mixer());
        player.set_volume(vol);
        player.append(decoder);
        player.detach();
    }

    pub fn play_controller_sfx_vol(&self, name: &str, vol_scale: f32) {
        let vol = (self.effective_sfx_volume() * vol_scale).clamp(0.0, 1.0);
        if vol <= 0.001 {
            return;
        }
        if self.controller_speaker_enabled && self.controller_speaker_active {
            self.controller_sfx_queue
                .borrow_mut()
                .push((name.to_string(), vol));
        } else {
            self.play_sfx_vol(name, vol_scale);
        }
    }

    pub fn play_controller_speaker_test(&self, name: &str) {
        if !self.controller_speaker_enabled {
            return;
        }
        let vol = self.effective_sfx_volume().clamp(0.0, 1.0);
        if vol > 0.001 {
            self.controller_sfx_queue
                .borrow_mut()
                .push((name.to_string(), vol));
        }
    }

    pub fn take_controller_sfx(&self) -> Vec<(String, f32)> {
        std::mem::take(&mut *self.controller_sfx_queue.borrow_mut())
    }

    pub fn play_sfx_delayed(&mut self, name: &str, delay_secs: f32, vol_scale: f32) {
        if delay_secs <= 0.0 {
            self.play_sfx_vol(name, vol_scale);
            return;
        }
        self.delayed.push(DelayedAudio {
            remaining: delay_secs,
            is_music: false,
            name: name.to_string(),
            vol_scale,
            loop_forever: false,
        });
    }
}
