//! Система звуків та адаптивної музики — усі звуки та мелодії завантажуються або синтезуються в пам'яті
use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound};
use std::collections::HashMap;
use std::f32::consts::PI;

const HIT_WAV: &[u8] = include_bytes!("../assets/sounds/hit.wav");
const CRAFT_WAV: &[u8] = include_bytes!("../assets/sounds/craft.wav");
const PICKUP_WAV: &[u8] = include_bytes!("../assets/sounds/pickup.wav");
const EAT_WAV: &[u8] = include_bytes!("../assets/sounds/eat.wav");
const DRINK_WAV: &[u8] = include_bytes!("../assets/sounds/drink.wav");
const CLICK_WAV: &[u8] = include_bytes!("../assets/sounds/click.wav");
const STEP_WAV: &[u8] = include_bytes!("../assets/sounds/step.wav");
const DEATH_WAV: &[u8] = include_bytes!("../assets/sounds/death.wav");
const CRIT_WAV: &[u8] = include_bytes!("../assets/sounds/crit.wav");
const MENU_MUSIC_WAV: &[u8] = include_bytes!("../assets/music/menu_music.wav");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MusicMode {
    Menu,
    Day,
    Night,
    Mine,
}

fn encode_wav_i16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn synth_sfx<F: Fn(f32, f32) -> f32>(duration_sec: f32, sample_rate: u32, f: F) -> Vec<u8> {
    let total = (duration_sec * sample_rate as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f32 / sample_rate as f32;
        let progress = i as f32 / total.max(1) as f32;
        let v = f(t, progress).clamp(-1.0, 1.0);
        samples.push((v * 26000.0) as i16);
    }
    encode_wav_i16(sample_rate, &samples)
}

fn build_chop_wav() -> Vec<u8> {
    synth_sfx(0.11, 22050, |t, p| {
        let env = (1.0 - p).powf(2.2);
        let freq = 140.0 - 75.0 * p;
        let body = (2.0 * PI * freq * t).sin();
        body * 0.72 * env
    })
}

fn build_mine_wav() -> Vec<u8> {
    let mut seed: u32 = 0x7F4A_7C15;
    let sr = 22050u32;
    let total = (0.14 * sr as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    let mut lp = 0.0f32;
    for i in 0..total {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp = lp * 0.55 + noise * 0.45;
        let t = i as f32 / sr as f32;
        let p = i as f32 / total as f32;
        let env = (1.0 - p).powf(2.4);
        let thump = (2.0 * PI * (240.0 - 135.0 * p) * t).sin() * 0.65;
        let tap = (2.0 * PI * 520.0 * t).sin() * (1.0 - p).powi(4) * 0.22;
        samples.push(((thump + tap + lp * 0.25) * env * 22000.0) as i16);
    }
    encode_wav_i16(sr, &samples)
}

fn build_step_wav() -> Vec<u8> {
    let mut seed: u32 = 0x42A1_9C37;
    let sr = 22050u32;
    let total = (0.065 * sr as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    let mut lp = 0.0f32;
    for i in 0..total {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp = lp * 0.72 + noise * 0.28;
        let t = i as f32 / sr as f32;
        let p = i as f32 / total as f32;
        let env = (1.0 - p).powf(1.8);
        let thump = (2.0 * PI * (115.0 - 45.0 * p) * t).sin() * 0.55;
        samples.push(((thump + lp * 0.45) * env * 15000.0) as i16);
    }
    encode_wav_i16(sr, &samples)
}

fn build_dig_wav() -> Vec<u8> {
    let mut seed: u32 = 0x1234_5678;
    let sr = 22050u32;
    let total = (0.18 * sr as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    let mut lp = 0.0f32;
    for i in 0..total {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp = lp * 0.75 + noise * 0.25;
        let p = i as f32 / total as f32;
        let env = (p * 6.0).min(1.0) * (1.0 - p).powf(1.5);
        let thump = (2.0 * PI * (120.0 - 50.0 * p) * (i as f32 / sr as f32)).sin() * 0.35;
        samples.push(((lp * 0.85 + thump) * env * 22000.0) as i16);
    }
    encode_wav_i16(sr, &samples)
}

fn build_splash_wav() -> Vec<u8> {
    let mut seed: u32 = 0x9E37_79B9;
    let sr = 22050u32;
    let total = (0.28 * sr as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    let mut lp = 0.0f32;
    for i in 0..total {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp = lp * 0.65 + noise * 0.35;
        let t = i as f32 / sr as f32;
        let p = i as f32 / total as f32;
        let env = (p * 10.0).min(1.0) * (1.0 - p).powf(1.3);
        let bubble = (2.0 * PI * (320.0 + 380.0 * p) * t).sin() * 0.35;
        samples.push(((lp * 0.65 + bubble) * env * 22000.0) as i16);
    }
    encode_wav_i16(sr, &samples)
}

fn build_coin_wav() -> Vec<u8> {
    synth_sfx(0.26, 22050, |t, p| {
        let freq = if p < 0.28 { 987.77 } else { 1318.51 }; // B5 -> E6
        let env = if p < 0.28 {
            1.0 - p
        } else {
            (1.0 - (p - 0.28) / 0.72).powf(1.6)
        };
        let tone = (2.0 * PI * freq * t).sin() + 0.3 * (2.0 * PI * freq * 2.0 * t).sin();
        tone * env * 0.55
    })
}

fn build_mine_enter_wav() -> Vec<u8> {
    synth_sfx(0.45, 22050, |t, p| {
        let env = (p * 8.0).min(1.0) * (1.0 - p).powf(1.4);
        let f1 = 220.0 - 90.0 * p;
        let f2 = 330.0 - 135.0 * p;
        ((2.0 * PI * f1 * t).sin() * 0.6 + (2.0 * PI * f2 * t).sin() * 0.4) * env * 0.65
    })
}

/// Синтезувати плавну безшовну мелодію для вказаного біому/часу
fn build_ambient_music_wav(notes: &[f32], bass: &[f32], step_sec: f32, brightness: f32) -> Vec<u8> {
    let sr = 22050u32;
    let total_sec = notes.len() as f32 * step_sec;
    let total = (total_sec * sr as f32) as usize;
    let mut samples = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f32 / sr as f32;
        let step_idx = ((t / step_sec) as usize).min(notes.len() - 1);
        let local_t = t - step_idx as f32 * step_sec;
        let local_p = (local_t / step_sec).clamp(0.0, 1.0);
        let env = (local_p * 12.0).min(1.0) * (1.0 - local_p).powf(1.3);

        let f_mel = notes[step_idx];
        let f_bas = bass[step_idx % bass.len()];

        let mel = (2.0 * PI * f_mel * t).sin() * 0.65
            + (2.0 * PI * f_mel * 2.0 * t).sin() * (0.18 * brightness);
        let bas = (2.0 * PI * f_bas * t).sin() * 0.45;

        // Легкий fade на межах петлі для плавного зациклення
        let edge_fade = (t / 0.04).min(1.0).min(((total_sec - t) / 0.04).max(0.0));
        let v = (mel * env + bas * (0.65 + 0.35 * (1.0 - local_p))) * edge_fade * 0.42;
        samples.push((v.clamp(-1.0, 1.0) * 20000.0) as i16);
    }
    encode_wav_i16(sr, &samples)
}

pub struct AudioManager {
    pub sounds: HashMap<String, Sound>,
    pub music_tracks: HashMap<MusicMode, Sound>,
    pub current_mode: Option<MusicMode>,
    pub music_playing: bool,
    pub music_volume: f32,
    pub sound_volume: f32,
    pub music_enabled: bool,
    pub sounds_enabled: bool,
}

impl AudioManager {
    pub fn new() -> Self {
        AudioManager {
            sounds: HashMap::new(),
            music_tracks: HashMap::new(),
            current_mode: None,
            music_playing: false,
            music_volume: 0.8,
            sound_volume: 1.0,
            music_enabled: true,
            sounds_enabled: true,
        }
    }

    /// Завантажити всі звуки та синтезовані мелодії в пам'ять
    pub async fn load_all(&mut self) {
        let chop_wav = build_chop_wav();
        let mine_wav = build_mine_wav();
        let step_wav = build_step_wav();
        let dig_wav = build_dig_wav();
        let splash_wav = build_splash_wav();
        let coin_wav = build_coin_wav();
        let mine_enter_wav = build_mine_enter_wav();

        let entries: Vec<(&str, &[u8])> = vec![
            ("hit", HIT_WAV),
            ("craft", CRAFT_WAV),
            ("pickup", PICKUP_WAV),
            ("eat", EAT_WAV),
            ("drink", DRINK_WAV),
            ("click", CLICK_WAV),
            ("step", &step_wav),
            ("death", DEATH_WAV),
            ("crit", CRIT_WAV),
            ("chop", &chop_wav),
            ("mine", &mine_wav),
            ("dig", &dig_wav),
            ("splash", &splash_wav),
            ("coin", &coin_wav),
            ("mine_enter", &mine_enter_wav),
        ];

        for (name, data) in entries {
            if let Ok(sound) = load_sound_from_bytes(data).await {
                self.sounds.insert(name.to_string(), sound);
            }
        }

        // Адаптивні мелодії
        let day_wav = build_ambient_music_wav(
            &[
                261.63, 329.63, 392.00, 523.25, 493.88, 392.00, 329.63, 293.66,
                220.00, 261.63, 329.63, 440.00, 392.00, 329.63, 293.66, 261.63,
            ],
            &[130.81, 130.81, 130.81, 130.81, 98.00, 98.00, 98.00, 98.00, 110.00, 110.00, 110.00, 110.00, 87.31, 87.31, 98.00, 98.00],
            0.48,
            0.9,
        );
        let night_wav = build_ambient_music_wav(
            &[
                220.00, 261.63, 329.63, 293.66, 261.63, 220.00, 196.00, 220.00,
                174.61, 220.00, 261.63, 246.94, 220.00, 196.00, 164.81, 196.00,
            ],
            &[110.00, 110.00, 110.00, 110.00, 98.00, 98.00, 98.00, 98.00, 87.31, 87.31, 87.31, 87.31, 82.41, 82.41, 98.00, 98.00],
            0.62,
            0.4,
        );
        let mine_music_wav = build_ambient_music_wav(
            &[
                146.83, 220.00, 261.63, 196.00, 146.83, 174.61, 220.00, 164.81,
                130.81, 196.00, 246.94, 174.61, 146.83, 164.81, 196.00, 146.83,
            ],
            &[73.42, 73.42, 73.42, 73.42, 87.31, 87.31, 82.41, 82.41, 65.41, 65.41, 73.42, 73.42, 73.42, 73.42, 73.42, 73.42],
            0.55,
            0.6,
        );

        let track_defs: [(MusicMode, &[u8]); 4] = [
            (MusicMode::Menu, MENU_MUSIC_WAV),
            (MusicMode::Day, &day_wav),
            (MusicMode::Night, &night_wav),
            (MusicMode::Mine, &mine_music_wav),
        ];

        for (mode, bytes) in track_defs {
            if let Ok(sound) = load_sound_from_bytes(bytes).await {
                self.music_tracks.insert(mode, sound);
            }
        }
    }

    /// Програти звук із заданою гучністю
    pub fn play(&self, name: &str) {
        if !self.sounds_enabled {
            return;
        }
        if let Some(sound) = self.sounds.get(name) {
            play_sound(
                sound,
                PlaySoundParams {
                    looped: false,
                    volume: self.sound_volume,
                },
            );
        }
    }

    /// Перемкнути режим музики (без накладання треків)
    pub fn set_music_mode(&mut self, mode: MusicMode) {
        if self.current_mode == Some(mode) && self.music_playing {
            return;
        }
        self.stop_music();
        self.current_mode = Some(mode);
        if self.music_enabled {
            if let Some(track) = self.music_tracks.get(&mode) {
                play_sound(
                    track,
                    PlaySoundParams {
                        looped: true,
                        volume: self.music_volume,
                    },
                );
                self.music_playing = true;
            }
        }
    }

    /// Запустити поточну фонову музику (loop)
    pub fn play_music(&mut self) {
        let mode = self.current_mode.unwrap_or(MusicMode::Menu);
        self.current_mode = Some(mode);
        if !self.music_enabled || self.music_playing {
            return;
        }
        if let Some(track) = self.music_tracks.get(&mode) {
            play_sound(
                track,
                PlaySoundParams {
                    looped: true,
                    volume: self.music_volume,
                },
            );
            self.music_playing = true;
        }
    }

    /// Зупинити музику
    pub fn stop_music(&mut self) {
        for track in self.music_tracks.values() {
            stop_sound(track);
        }
        self.music_playing = false;
    }

    /// Оновити налаштування
    pub fn update_settings(&mut self, music_enabled: bool, sounds_enabled: bool, music_vol: f32, sound_vol: f32) {
        let was_music_enabled = self.music_enabled;

        self.music_enabled = music_enabled;
        self.sounds_enabled = sounds_enabled;
        self.music_volume = music_vol;
        self.sound_volume = sound_vol;

        if was_music_enabled && !music_enabled {
            self.stop_music();
        } else if !was_music_enabled && music_enabled {
            self.play_music();
        } else if music_enabled && self.music_playing {
            if let Some(mode) = self.current_mode {
                if let Some(track) = self.music_tracks.get(&mode) {
                    set_sound_volume(track, music_vol);
                }
            }
        }
    }
}
