//! Защищённое локальное хранилище профиля (ПК и Android) в одном файле `profile.dat`.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::data::{NI, NT};
use crate::settings::Settings;

const PROFILE_FILE: &str = "profile.dat";
const PROFILE_TMP: &str = "profile.tmp";
const MAGIC: &[u8; 4] = b"PVPF";
const VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const MAC_LEN: usize = 32;
// Ключи шифрования и подписи целостности локального профиля (не для сетевого протокола).
const STREAM_SECRET: &[u8] = b"PixelVillage::ProfileStream::v1::9f3a7c2e51b8d406";
const MAC_SECRET: &[u8] = b"PixelVillage::ProfileMac::v1::4d82e1a90c7b3f52";

static PROFILE_LOCK: Mutex<()> = Mutex::new(());
static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Save {
    pub name: String,
    pub inv: Vec<u32>,
    pub tools: Vec<i32>,
    pub gold: u32,
    pub x: f32,
    pub y: f32,
    pub hunger: f32,
    pub thirst: f32,
    pub energy: f32,
    pub hp: f32,
    /// (x, y, сколько секунд ещё горит)
    pub fires: Vec<(f32, f32, f64)>,
    pub furn: Vec<(f32, f32)>,
    pub bridges: Vec<(i32, i32)>,
    pub houses: u32,
    pub made: u32,
    pub got: u32,
    pub caught: u32,
    pub biggest: f32,
    pub has_pet: bool,
    pub in_boat: bool,
    #[serde(default)]
    pub skill_xp: [u32; 4],
    #[serde(default)]
    pub town_level: u8,
    #[serde(default)]
    pub kills: u32,
    #[serde(default)]
    pub ach_mask: u32,
    #[serde(default)]
    pub house_pos: Vec<(f32, f32)>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct AccountCredentials {
    pub email: String,
    pub password: String,
    pub username: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct ProfileData {
    #[serde(default)]
    save: Option<Save>,
    #[serde(default)]
    account: Option<AccountCredentials>,
    #[serde(default)]
    settings: Option<Settings>,
}

pub(crate) fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("PV_SAVE_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(target_os = "android")]
    {
        PathBuf::from("/data/data/com.gertyn.pixelvillage/files")
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Ok(a) = std::env::var("APPDATA") {
            return PathBuf::from(a).join("PixelVillage");
        }
        if let Ok(h) = std::env::var("HOME") {
            return PathBuf::from(h).join(".pixel_village");
        }
        PathBuf::from(".")
    }
}

fn generate_salt() -> [u8; SALT_LEN] {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    let digest = hasher.finalize();
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&digest[..SALT_LEN]);
    salt
}

fn xor_keystream(data: &mut [u8], salt: &[u8; SALT_LEN]) {
    for (block_idx, chunk) in data.chunks_mut(32).enumerate() {
        let mut hasher = Sha256::new();
        hasher.update(STREAM_SECRET);
        hasher.update(salt);
        hasher.update((block_idx as u32).to_le_bytes());
        let mask = hasher.finalize();
        for (b, m) in chunk.iter_mut().zip(mask.iter()) {
            *b ^= *m;
        }
    }
}

fn compute_mac(header_and_cipher: &[u8]) -> [u8; MAC_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(MAC_SECRET);
    hasher.update(header_and_cipher);
    let digest = hasher.finalize();
    let mut mac = [0u8; MAC_LEN];
    mac.copy_from_slice(&digest);
    mac
}

fn encode_profile(profile: &ProfileData) -> Option<Vec<u8>> {
    let mut payload = serde_json::to_vec(profile).ok()?;
    let salt = generate_salt();
    xor_keystream(&mut payload, &salt);

    let mut out = Vec::with_capacity(MAGIC.len() + 1 + SALT_LEN + payload.len() + MAC_LEN);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&payload);
    let mac = compute_mac(&out);
    out.extend_from_slice(&mac);
    Some(out)
}

fn decode_profile(bytes: &[u8]) -> Option<ProfileData> {
    let header_len = MAGIC.len() + 1 + SALT_LEN;
    if bytes.len() <= header_len + MAC_LEN {
        return None;
    }
    if &bytes[..MAGIC.len()] != MAGIC || bytes[MAGIC.len()] != VERSION {
        return None;
    }

    let mac_offset = bytes.len() - MAC_LEN;
    let expected_mac = compute_mac(&bytes[..mac_offset]);
    // Constant-time comparison to avoid timing side-channels
    let mut diff = 0u8;
    for (a, b) in bytes[mac_offset..].iter().zip(expected_mac.iter()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return None;
    }

    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&bytes[MAGIC.len() + 1..header_len]);
    let mut payload = bytes[header_len..mac_offset].to_vec();
    xor_keystream(&mut payload, &salt);
    serde_json::from_slice(&payload).ok()
}

fn write_profile_unlocked(profile: &ProfileData) -> bool {
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return false;
    }
    let Some(bytes) = encode_profile(profile) else {
        return false;
    };
    let tmp = d.join(PROFILE_TMP);
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    std::fs::rename(&tmp, d.join(PROFILE_FILE)).is_ok()
}

fn load_profile_unlocked() -> ProfileData {
    let d = dir();
    let mut profile = std::fs::read(d.join(PROFILE_FILE))
        .ok()
        .and_then(|bytes| decode_profile(&bytes))
        .unwrap_or_default();

    // Автоматическая миграция старых .json файлов в единый profile.dat
    let legacy_save = d.join("save.json");
    let legacy_account = d.join("account.json");
    let legacy_settings = d.join("settings.json");
    let mut migrated = false;

    if legacy_save.exists() {
        if profile.save.is_none() {
            if let Ok(s) = std::fs::read_to_string(&legacy_save) {
                if let Ok(sv) = serde_json::from_str::<Save>(&s) {
                    profile.save = Some(sv);
                }
            }
        }
        migrated = true;
    }
    if legacy_account.exists() {
        if profile.account.is_none() {
            if let Ok(s) = std::fs::read_to_string(&legacy_account) {
                if let Ok(acc) = serde_json::from_str::<AccountCredentials>(&s) {
                    profile.account = Some(acc);
                }
            }
        }
        migrated = true;
    }
    if legacy_settings.exists() {
        if profile.settings.is_none() {
            if let Ok(s) = std::fs::read_to_string(&legacy_settings) {
                if let Ok(st) = serde_json::from_str::<Settings>(&s) {
                    profile.settings = Some(st);
                }
            }
        }
        migrated = true;
    }

    if migrated && write_profile_unlocked(&profile) {
        let _ = std::fs::remove_file(&legacy_save);
        let _ = std::fs::remove_file(&legacy_account);
        let _ = std::fs::remove_file(&legacy_settings);
    }

    profile
}

fn sanitize_save(mut save: Save) -> Save {
    if save.inv.len() < NI { save.inv.resize(NI, 0); }
    if save.tools.len() < NT { save.tools.resize(NT, 0); }
    save.gold = save.gold.min(999_999);
    save.hp = save.hp.clamp(0.0, 100.0);
    save.hunger = save.hunger.clamp(0.0, 100.0);
    save.thirst = save.thirst.clamp(0.0, 100.0);
    save.energy = save.energy.clamp(0.0, 100.0);
    for count in &mut save.inv {
        *count = (*count).min(999);
    }
    save
}

pub fn load() -> Option<Save> {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_profile_unlocked().save.map(sanitize_save)
}

pub fn store(s: &Save) {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut profile = load_profile_unlocked();
    profile.save = Some(s.clone());
    let _ = write_profile_unlocked(&profile);
}

pub fn load_account_creds() -> Option<AccountCredentials> {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_profile_unlocked().account
}

pub fn store_account_creds(creds: &AccountCredentials) {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut profile = load_profile_unlocked();
    profile.account = Some(creds.clone());
    let _ = write_profile_unlocked(&profile);
}

pub fn clear_account_creds() {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut profile = load_profile_unlocked();
    profile.account = None;
    let _ = write_profile_unlocked(&profile);
}

pub(crate) fn load_settings_entry() -> Option<Settings> {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_profile_unlocked().settings
}

pub(crate) fn store_settings_entry(settings: &Settings) {
    let _guard = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut profile = load_profile_unlocked();
    profile.settings = Some(settings.clone());
    let _ = write_profile_unlocked(&profile);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn profile_encrypts_and_detects_tampering() {
        let mut save = Save::default();
        save.name = "Hero".to_string();
        save.gold = 777;
        let creds = AccountCredentials {
            email: "hero@example.com".to_string(),
            password: "SuperSecretPassword123".to_string(),
            username: "Hero".to_string(),
        };
        let profile = ProfileData {
            save: Some(save),
            account: Some(creds),
            settings: Some(Settings::default()),
        };

        let encoded = encode_profile(&profile).expect("encode should succeed");
        let as_text = String::from_utf8_lossy(&encoded);
        assert!(!as_text.contains("SuperSecretPassword123"));
        assert!(!as_text.contains("hero@example.com"));
        assert!(!as_text.contains("777"));

        let decoded = decode_profile(&encoded).expect("valid profile should decode");
        assert_eq!(decoded.save.as_ref().unwrap().gold, 777);
        assert_eq!(decoded.account.as_ref().unwrap().password, "SuperSecretPassword123");

        // Any 1-bit tamper in ciphertext or header must fail MAC verification
        let mut tampered = encoded.clone();
        tampered[MAGIC.len() + 1 + SALT_LEN + 2] ^= 0x01;
        assert!(decode_profile(&tampered).is_none());
    }

    #[test]
    fn migrates_legacy_json_files_into_single_profile_dat() {
        let _env_guard = TEST_ENV_LOCK.lock().unwrap();
        let tmp_dir = std::env::temp_dir().join(format!("pv_migrate_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        std::env::set_var("PV_SAVE_DIR", &tmp_dir);

        let mut sv = Save::default();
        sv.name = "OldPlayer".to_string();
        sv.gold = 42;
        sv.hp = 85.0;
        std::fs::write(tmp_dir.join("save.json"), serde_json::to_string(&sv).unwrap()).unwrap();

        let acc = AccountCredentials {
            email: "a@b.c".to_string(),
            password: "pw".to_string(),
            username: "OldPlayer".to_string(),
        };
        std::fs::write(tmp_dir.join("account.json"), serde_json::to_string(&acc).unwrap()).unwrap();

        let mut st = Settings::default();
        st.music_volume = 0.25;
        std::fs::write(tmp_dir.join("settings.json"), serde_json::to_string(&st).unwrap()).unwrap();

        let loaded_save = load().expect("migrated save should load");
        assert_eq!(loaded_save.name, "OldPlayer");
        assert_eq!(loaded_save.gold, 42);
        assert_eq!(load_account_creds().unwrap().email, "a@b.c");
        assert!((load_settings_entry().unwrap().music_volume - 0.25).abs() < 1e-5);

        assert!(tmp_dir.join(PROFILE_FILE).exists());
        assert!(!tmp_dir.join("save.json").exists());
        assert!(!tmp_dir.join("account.json").exists());
        assert!(!tmp_dir.join("settings.json").exists());

        std::env::remove_var("PV_SAVE_DIR");
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
