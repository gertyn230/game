//! Общий протокол между клиентом и сервером.
use serde::{Deserialize, Serialize};

pub const WORLD_SIZE: f32 = 128.0;
pub const MAX_NAME_CHARS: usize = 16;
pub const RESPAWN_SECS: u32 = 480;
pub const NODE_COUNT_MAX: u32 = 16384;
pub const ITEM_COUNT: u8 = 19;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DeviceInfo {
    pub os: String,
    pub version: String,
    pub arch: String,
}

impl DeviceInfo {
    pub fn detect() -> Self {
        let os = if cfg!(target_os = "windows") {
            "Windows"
        } else if cfg!(target_os = "macos") {
            "macOS"
        } else if cfg!(target_os = "linux") {
            "Linux"
        } else if cfg!(target_os = "android") {
            "Android"
        } else if cfg!(target_os = "ios") {
            "iOS"
        } else {
            "Unknown"
        };

        let arch = if cfg!(target_arch = "x86_64") {
            "x64"
        } else if cfg!(target_arch = "aarch64") {
            "ARM64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else if cfg!(target_arch = "arm") {
            "ARM"
        } else {
            "unknown"
        };

        Self {
            os: os.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            arch: arch.to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Ban {
    pub player_name: String,
    pub reason: String,
    pub banned_at: i64,
    pub expires_at: Option<i64>, // None = permanent
    pub banned_by: String,
    #[serde(default)]
    pub account_email: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mute {
    pub player_name: String,
    pub reason: String,
    pub muted_at: i64,
    pub expires_at: Option<i64>,
    pub muted_by: String,
    #[serde(default)]
    pub account_email: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PlayerState {
    pub id: u32,
    pub name: String,
    #[serde(default = "default_role")]
    pub role: String,
    pub x: f32,
    pub y: f32,
    /// 0 вниз, 1 вверх, 2 влево, 3 вправо
    pub face: u8,
    pub moving: bool,
    pub color: u8,
    pub boat: bool,
    pub coat: bool,
    /// 0 ничего, 1 копьё, 2 топор, 3 кирка
    pub held: u8,
}

pub fn role_tag(role: &str) -> &'static str {
    match role {
        "owner" => "[OWNER] ",
        "developer" => "[DEV] ",
        "admin" => "[ADMIN] ",
        "moderator" => "[MOD] ",
        "discord" => "[DC] ",
        _ => "",
    }
}

pub fn role_color_hex(role: &str) -> u32 {
    match role {
        "owner" => 0xffd666,
        "developer" => 0xd8b4fe,
        "admin" => 0x86efac,
        "moderator" => 0x7dd3fc,
        "discord" => 0x5865f2,
        _ => 0xffffff,
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DailyState {
    pub streak: u32,
    pub claimed_today: bool,
    pub quest_progress: [u32; 3],
    pub quest_targets: [u32; 3],
    pub quest_claimed: [bool; 3],
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Offer {
    pub id: u32,
    pub seller: u32,
    pub seller_name: String,
    pub item: u8,
    pub qty: u32,
    pub price: u32,
}

fn default_role() -> String {
    "player".to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AccountData {
    pub email: String,
    pub username: String,
    #[serde(default = "default_role")]
    pub role: String,
    pub gold: u32,
    pub score: u32,
    pub fish: u32,
    pub big_fish: f32,
    pub inventory: Vec<u32>,
    pub tools: Vec<i32>,
    pub houses: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
pub enum ClientMsg {
    Join {
        name: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    Register {
        email: String,
        username: String,
        password: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    Login {
        email: String,
        password: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    GoogleLogin {
        email: String,
        username: String,
        firebase_uid: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    CodeLogin {
        code: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    GoogleIdTokenLogin {
        id_token: String,
        #[serde(default)]
        device_info: Option<DeviceInfo>,
    },
    SaveAccount {
        gold: u32,
        score: u32,
        fish: u32,
        big_fish: f32,
        inventory: Vec<u32>,
        tools: Vec<i32>,
        houses: u32,
        x: f32,
        y: f32,
    },
    ChangePassword {
        old_password: String,
        new_password: String,
    },
    Move { x: f32, y: f32, face: u8, moving: bool, boat: bool, coat: bool, held: u8 },
    /// Ресурс на карте добыт (индекс клетки y*40+x).
    Dead { idx: u32 },
    Stats { score: u32, big: f32, fish: u32 },
    Post { item: u8, qty: u32, price: u32 },
    Buy { id: u32 },
    Withdraw { id: u32 },
    Report { target: String, reason: String },
    Chat { text: String },
    Whisper { target: String, text: String },
    ClaimDaily,
    QuestProgress { kind: u8, amount: u32 },
    ClaimQuest { idx: u8 },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t")]
pub enum ServerMsg {
    Welcome { id: u32, version: String },
    Snapshot { players: Vec<PlayerState> },
    AuthSuccess { account: AccountData },
    AuthFailed { reason: String },
    PasswordChanged,
    Dead { idx: u32, left: u32 },
    World { dead: Vec<(u32, u32)> },
    Market { offers: Vec<Offer> },
    Board { score: Vec<(String, u32)>, fishers: Vec<(String, f32, u32)> },
    Posted { offer: Offer },
    Bought { offer: Offer },
    Sold { id: u32, gold: u32 },
    Withdrawn { offer: Offer },
    Chat { sender: String, role: String, text: String },
    Whisper { from: String, to: String, text: String },
    DailyState { state: DailyState },
    RewardGold { gold: u32, reason: String },
    WorldEvent { kind: String, title: String, secs_left: u32 },
    Err { text: String },
}
