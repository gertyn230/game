//! Система звуків та музики — усі звуки вбудовано безпосередньо в бінарник (CC0, без авторських прав)
use macroquad::audio::{load_sound_from_bytes, play_sound, Sound, PlaySoundParams};
use std::collections::HashMap;

const HIT_WAV: &[u8] = include_bytes!("../assets/sounds/hit.wav");
const CRAFT_WAV: &[u8] = include_bytes!("../assets/sounds/craft.wav");
const PICKUP_WAV: &[u8] = include_bytes!("../assets/sounds/pickup.wav");
const EAT_WAV: &[u8] = include_bytes!("../assets/sounds/eat.wav");
const DRINK_WAV: &[u8] = include_bytes!("../assets/sounds/drink.wav");
const CLICK_WAV: &[u8] = include_bytes!("../assets/sounds/click.wav");
const STEP_WAV: &[u8] = include_bytes!("../assets/sounds/step.wav");
const DEATH_WAV: &[u8] = include_bytes!("../assets/sounds/death.wav");
const CRIT_WAV: &[u8] = include_bytes!("../assets/sounds/crit.wav");
const MUSIC_WAV: &[u8] = include_bytes!("../assets/music/menu_music.wav");

pub struct AudioManager {
    pub sounds: HashMap<String, Sound>,
    pub music: Option<Sound>,
    pub music_volume: f32,
    pub sound_volume: f32,
    pub music_enabled: bool,
    pub sounds_enabled: bool,
}

impl AudioManager {
    pub fn new() -> Self {
        AudioManager {
            sounds: HashMap::new(),
            music: None,
            music_volume: 0.8,
            sound_volume: 1.0,
            music_enabled: true,
            sounds_enabled: true,
        }
    }

    /// Завантажити всі звуки (викликати при старті) — завантажуються напряму з пам'яті
    pub async fn load_all(&mut self) {
        let entries: [(&str, &[u8]); 9] = [
            ("hit", HIT_WAV),
            ("craft", CRAFT_WAV),
            ("pickup", PICKUP_WAV),
            ("eat", EAT_WAV),
            ("drink", DRINK_WAV),
            ("click", CLICK_WAV),
            ("step", STEP_WAV),
            ("death", DEATH_WAV),
            ("crit", CRIT_WAV),
        ];

        for (name, data) in entries {
            match load_sound_from_bytes(data).await {
                Ok(sound) => {
                    self.sounds.insert(name.to_string(), sound);
                }
                Err(e) => {
                    eprintln!("Warning: failed to load sound {}: {:?}", name, e);
                }
            }
        }

        // Псевдоніми для зворотної сумісності
        if let Some(click) = self.sounds.get("click").cloned() {
            self.sounds.insert("button_click".to_string(), click);
        }
        if let Some(hit) = self.sounds.get("hit").cloned() {
            self.sounds.insert("chop_tree".to_string(), hit.clone());
            self.sounds.insert("mine_stone".to_string(), hit.clone());
            self.sounds.insert("dig_dirt".to_string(), hit);
        }
        if let Some(craft) = self.sounds.get("craft").cloned() {
            self.sounds.insert("craft_item".to_string(), craft);
        }
        if let Some(pickup) = self.sounds.get("pickup").cloned() {
            self.sounds.insert("pickup_item".to_string(), pickup);
        }
        if let Some(step) = self.sounds.get("step").cloned() {
            self.sounds.insert("footstep_grass".to_string(), step);
        }

        // Фонова музика
        match load_sound_from_bytes(MUSIC_WAV).await {
            Ok(sound) => {
                self.music = Some(sound);
            }
            Err(e) => {
                eprintln!("Warning: failed to load music: {:?}", e);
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

    /// Запустити фонову музику (loop)
    pub fn play_music(&self) {
        if !self.music_enabled {
            return;
        }
        if let Some(ref music) = self.music {
            play_sound(
                music,
                PlaySoundParams {
                    looped: true,
                    volume: self.music_volume,
                },
            );
        }
    }

    /// Зупинити музику
    pub fn stop_music(&self) {
        if let Some(ref music) = self.music {
            macroquad::audio::stop_sound(music);
        }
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
        } else if music_enabled {
            if let Some(ref music) = self.music {
                macroquad::audio::set_sound_volume(music, music_vol);
            }
        }
    }
}
