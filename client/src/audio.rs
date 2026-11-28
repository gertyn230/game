//! Система звуків та музики — усі звуки згенеровано процедурно (CC0, без авторських прав)
use macroquad::audio::{load_sound, play_sound, play_sound_once, Sound, PlaySoundParams};
use std::collections::HashMap;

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
            music_volume: 0.5,
            sound_volume: 0.7,
            music_enabled: true,
            sounds_enabled: true,
        }
    }

    /// Завантажити всі звуки (викликати при старті)
    pub async fn load_all(&mut self) {
        // Ігрові дії (імена відповідають audio.play("…") у main.rs)
        self.try_load("hit",    "assets/sounds/hit").await;
        self.try_load("craft",  "assets/sounds/craft").await;
        self.try_load("eat",    "assets/sounds/eat").await;
        self.try_load("drink",  "assets/sounds/drink").await;
        self.try_load("pickup", "assets/sounds/pickup").await;
        self.try_load("step",   "assets/sounds/step").await;
        self.try_load("death",  "assets/sounds/death").await;
        self.try_load("crit",   "assets/sounds/crit").await;
        self.try_load("click",  "assets/sounds/click").await;

        // UI звуки (сумісність із підпапками)
        self.try_load("button_click", "assets/sounds/ui/button_click").await;

        // Дії (сумісність, якщо хтось додасть .ogg)
        self.try_load("chop_tree",  "assets/sounds/actions/chop_tree").await;
        self.try_load("mine_stone", "assets/sounds/actions/mine_stone").await;
        self.try_load("dig_dirt",   "assets/sounds/actions/dig_dirt").await;
        self.try_load("craft_item", "assets/sounds/actions/craft_item").await;

        // Гравець
        self.try_load("footstep_grass", "assets/sounds/player/footstep_grass").await;
        self.try_load("pickup_item",    "assets/sounds/player/pickup_item").await;

        // Фонова музика (пробуємо .wav та .ogg)
        self.try_load_music("assets/music/menu_music").await;
    }

    /// Спробувати завантажити .wav, потім .ogg
    async fn try_load(&mut self, name: &str, base: &str) {
        for ext in &["wav", "ogg"] {
            let path = format!("{}.{}", base, ext);
            if let Ok(sound) = load_sound(&path).await {
                self.sounds.insert(name.to_string(), sound);
                return;
            }
        }
    }

    /// Спробувати завантажити музику (.wav, потім .ogg)
    async fn try_load_music(&mut self, base: &str) {
        for ext in &["wav", "ogg"] {
            let path = format!("{}.{}", base, ext);
            if let Ok(sound) = load_sound(&path).await {
                self.music = Some(sound);
                return;
            }
        }
    }

    /// Програти звук
    pub fn play(&self, name: &str) {
        if !self.sounds_enabled {
            return;
        }
        if let Some(sound) = self.sounds.get(name) {
            macroquad::audio::set_sound_volume(sound, self.sound_volume);
            play_sound_once(sound);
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

        // Якщо музику вимкнули - зупинити
        if was_music_enabled && !music_enabled {
            self.stop_music();
        }
        // Якщо увімкнули - запустити
        else if !was_music_enabled && music_enabled {
            self.play_music();
        }
        // Якщо просто змінили гучність - оновити
        else if music_enabled {
            if let Some(ref music) = self.music {
                macroquad::audio::set_sound_volume(music, music_vol);
            }
        }
    }
}
