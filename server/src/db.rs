//! База даних для адмінки: логи, налаштування, історія дій
use sqlx::{SqlitePool, Row};
use serde::{Serialize, Deserialize};
use sha2::{Digest, Sha256};
use rand::Rng;
use shared::{AccountData, Ban, Mute};

pub fn configured_owner_emails() -> Vec<String> {
    let mut out = Vec::new();
    for var in ["OWNER_EMAIL", "OWNER_EMAILS"] {
        if let Ok(val) = std::env::var(var) {
            for part in val.split(',') {
                let e = part.trim().to_lowercase();
                if !e.is_empty() && !out.contains(&e) {
                    out.push(e);
                }
            }
        }
    }
    out
}

pub fn is_owner_email(email: &str) -> bool {
    let e = email.trim().to_lowercase();
    configured_owner_emails().iter().any(|o| o == &e)
}

pub fn normalize_role(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "owner" => "owner",
        "developer" | "dev" => "developer",
        "admin" => "admin",
        "moderator" | "mod" => "moderator",
        _ => "player",
    }
}

pub fn is_valid_role(raw: &str) -> bool {
    matches!(
        raw.trim().to_lowercase().as_str(),
        "player" | "moderator" | "admin" | "developer" | "owner"
    )
}

pub fn role_level(role: &str) -> u8 {
    match normalize_role(role) {
        "owner" => 4,
        "developer" => 3,
        "admin" => 2,
        "moderator" => 1,
        _ => 0,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminLog {
    pub id: i64,
    pub admin: String,
    pub action: String,
    pub timestamp: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub key: String,
    pub value: String,
}

pub async fn init_db() -> Result<SqlitePool, sqlx::Error> {
    // Use persistent file database by default for production
    std::fs::create_dir_all("data").ok();
    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://./data/game.db?mode=rwc".to_string());

    let pool = SqlitePool::connect(&db_url).await?;

    // Створити таблиці
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS admin_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            admin TEXT NOT NULL,
            action TEXT NOT NULL,
            timestamp INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS server_config (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS tickets (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            player TEXT NOT NULL,
            type TEXT NOT NULL,
            subject TEXT NOT NULL,
            message TEXT NOT NULL,
            status TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS news (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            body TEXT NOT NULL,
            audience TEXT NOT NULL,
            type TEXT NOT NULL,
            send_at INTEGER NOT NULL,
            status TEXT NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS promocodes (
            code TEXT PRIMARY KEY,
            reward TEXT NOT NULL,
            used INTEGER NOT NULL DEFAULT 0,
            limit_uses INTEGER NOT NULL,
            expires TEXT NOT NULL,
            active INTEGER NOT NULL DEFAULT 1
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS promocode_redemptions (
            code TEXT NOT NULL,
            player TEXT NOT NULL,
            redeemed_at INTEGER NOT NULL,
            PRIMARY KEY (code, player)
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS game_updates (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            version TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL,
            date TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            email TEXT UNIQUE NOT NULL COLLATE NOCASE,
            username TEXT NOT NULL,
            password_hash TEXT NOT NULL,
            firebase_uid TEXT,
            role TEXT NOT NULL DEFAULT 'player',
            gold INTEGER NOT NULL DEFAULT 0,
            score INTEGER NOT NULL DEFAULT 0,
            fish INTEGER NOT NULL DEFAULT 0,
            big_fish REAL NOT NULL DEFAULT 0.0,
            inventory TEXT NOT NULL DEFAULT '[]',
            tools TEXT NOT NULL DEFAULT '[]',
            houses INTEGER NOT NULL DEFAULT 0,
            last_x REAL NOT NULL DEFAULT 20.5,
            last_y REAL NOT NULL DEFAULT 20.5,
            created_at INTEGER NOT NULL,
            last_login INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    let _ = sqlx::query("ALTER TABLE accounts ADD COLUMN role TEXT NOT NULL DEFAULT 'player'")
        .execute(&pool)
        .await;

    let _ = sqlx::query("CREATE INDEX IF NOT EXISTS idx_accounts_email ON accounts(email)")
        .execute(&pool)
        .await;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
            token TEXT PRIMARY KEY,
            email TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            expires_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    let _ = sqlx::query("CREATE INDEX IF NOT EXISTS idx_sessions_email ON sessions(email)")
        .execute(&pool)
        .await;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS bans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            player_name TEXT NOT NULL,
            account_email TEXT DEFAULT '',
            reason TEXT NOT NULL,
            banned_by TEXT NOT NULL,
            banned_at INTEGER NOT NULL,
            expires_at INTEGER,
            active INTEGER NOT NULL DEFAULT 1,
            unbanned_at INTEGER,
            unbanned_by TEXT
        )
        "#
    )
    .execute(&pool)
    .await?;

    let _ = sqlx::query("ALTER TABLE bans ADD COLUMN account_email TEXT DEFAULT ''")
        .execute(&pool)
        .await;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS mutes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            player_name TEXT NOT NULL,
            account_email TEXT DEFAULT '',
            reason TEXT NOT NULL,
            muted_by TEXT NOT NULL,
            muted_at INTEGER NOT NULL,
            expires_at INTEGER,
            active INTEGER NOT NULL DEFAULT 1,
            unmuted_at INTEGER,
            unmuted_by TEXT
        )
        "#
    )
    .execute(&pool)
    .await?;

    let _ = sqlx::query("ALTER TABLE mutes ADD COLUMN account_email TEXT DEFAULT ''")
        .execute(&pool)
        .await;

    let _ = sqlx::query("ALTER TABLE accounts ADD COLUMN pending_gold INTEGER NOT NULL DEFAULT 0")
        .execute(&pool)
        .await;
    for col_sql in [
        "ALTER TABLE accounts ADD COLUMN discord_id TEXT DEFAULT ''",
        "ALTER TABLE accounts ADD COLUMN discord_username TEXT DEFAULT ''",
        "ALTER TABLE accounts ADD COLUMN discord_link_code TEXT DEFAULT ''",
        "ALTER TABLE accounts ADD COLUMN daily_streak INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE accounts ADD COLUMN last_daily_date TEXT DEFAULT ''",
        "ALTER TABLE accounts ADD COLUMN quest_date TEXT DEFAULT ''",
        "ALTER TABLE accounts ADD COLUMN quest_progress TEXT DEFAULT '[0,0,0]'",
        "ALTER TABLE accounts ADD COLUMN quest_claimed TEXT DEFAULT '[false,false,false]'",
    ] {
        let _ = sqlx::query(col_sql).execute(&pool).await;
    }

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS market_offers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            seller_email TEXT NOT NULL DEFAULT '',
            seller_name TEXT NOT NULL,
            item INTEGER NOT NULL,
            qty INTEGER NOT NULL,
            price INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    for owner_email in configured_owner_emails() {
        let _ = sqlx::query("UPDATE accounts SET role = 'owner' WHERE email = ?")
            .bind(&owner_email)
            .execute(&pool)
            .await;
    }

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS login_codes (
            code TEXT PRIMARY KEY,
            email TEXT NOT NULL,
            expires_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS tebex_orders (
            tx_id TEXT PRIMARY KEY,
            username TEXT NOT NULL,
            account_email TEXT NOT NULL,
            package_name TEXT NOT NULL DEFAULT '',
            gold_granted INTEGER NOT NULL,
            amount TEXT NOT NULL,
            currency TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )
        "#
    )
    .execute(&pool)
    .await?;
    let _ = sqlx::query("ALTER TABLE tebex_orders ADD COLUMN package_name TEXT NOT NULL DEFAULT ''").execute(&pool).await;

    // Add multilang columns (ignore errors if they already exist)
    let _ = sqlx::query("ALTER TABLE game_updates ADD COLUMN title_en TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE game_updates ADD COLUMN description_en TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE game_updates ADD COLUMN title_ru TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE game_updates ADD COLUMN description_ru TEXT DEFAULT ''").execute(&pool).await;

    // Add ticket email & moderator reply columns (ignore errors if they already exist)
    let _ = sqlx::query("ALTER TABLE tickets ADD COLUMN email TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE tickets ADD COLUMN admin_reply TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE tickets ADD COLUMN replied_by TEXT DEFAULT ''").execute(&pool).await;
    let _ = sqlx::query("ALTER TABLE tickets ADD COLUMN replied_at INTEGER").execute(&pool).await;

    let upd_count: i64 = sqlx::query_scalar("SELECT count(*) FROM game_updates")
        .fetch_one(&pool)
        .await
        .unwrap_or(0);

    let has_180: Option<i64> = sqlx::query_scalar("SELECT 1 FROM game_updates WHERE version = 'v1.8.0'")
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    if has_180.is_none() {
        let _ = create_game_update(&pool, "v1.8.0", "Особистий кабінет, Google авторизація та обов'язковий вхід", "Додано багатосторінковий портал з особистим кабінетом, вхід через Google та 6-значний код, обов'язкову авторизацію перед грою та самостійну зміну пароля.", "26 Листопада 2026", "Player cabinet, Google Auth and mandatory login", "Added multi-page portal with player cabinet, Google login and one-time code, mandatory authorization before playing and password change.", "Личный кабинет, Google авторизация и обязательный вход", "Добавлен многостраничный портал с личным кабинетом, вход через Google и 6-значный код, обязательная авторизация перед игрой и смена пароля.").await;
    }

    if upd_count == 0 {
        let _ = create_game_update(&pool, "v1.7.5", "Онлайн мультиплеєр та оптимізація", "Підключено високошвидкісний європейський сервер pixel-village.online, додано підтримку промокодів та систему тікетів.", "21 Листопада 2026", "Online multiplayer and optimization", "Connected high-speed European server pixel-village.online, added promo code support and ticket system.", "Онлайн мультиплеер и оптимизация", "Подключен высокоскоростной европейский сервер pixel-village.online, добавлена поддержка промокодов и система тикетов.").await;
        let _ = create_game_update(&pool, "v1.7.3", "Новий інвентар та крафт", "Додано крафт на гарячі клавіші, налаштування керування та покращено штучний інтелект мобів.", "18 Листопада 2026", "New inventory and craft", "Added hotkey craft, control settings and improved mob AI.", "Новый инвентарь и крафт", "Добавлен крафт на горячие клавиши, настройки управления и улучшен искусственный интеллект мобов.").await;
        let _ = create_game_update(&pool, "v1.6.0", "Переробка меню налаштувань", "Повністю переписане меню з 4 категоріями: Мова, Аудіо, Керування, Графіка. Покращена структура коду.", "12 Листопада 2026", "Settings menu redesign", "Completely rewritten menu with 4 categories: Language, Audio, Controls, Graphics. Improved code structure.", "Переработка меню настроек", "Полностью переписанное меню с 4 категориями: Язык, Аудио, Управление, Графика. Улучшена структура кода.").await;
        let _ = create_game_update(&pool, "v1.5.0", "Система автооновлення", "Гра автоматично перевіряє наявність нових версій та завантажує оновлення прямо в клієнті.", "07 Листопада 2026", "Auto-update system", "The game automatically checks for updates and downloads them in client.", "Система автообновления", "Игра автоматически проверяет наличие новых версий и скачивает их прямо в клиенте.").await;
    }

    Ok(pool)
}

pub async fn add_log(pool: &SqlitePool, admin: &str, action: &str) -> Result<(), sqlx::Error> {
    let timestamp = chrono::Utc::now().timestamp();
    sqlx::query(
        "INSERT INTO admin_logs (admin, action, timestamp) VALUES (?, ?, ?)"
    )
    .bind(admin)
    .bind(action)
    .bind(timestamp)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_logs(pool: &SqlitePool, limit: i32) -> Result<Vec<AdminLog>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, admin, action, timestamp FROM admin_logs ORDER BY id DESC LIMIT ?"
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows.iter().map(|row| AdminLog {
        id: row.get("id"),
        admin: row.get("admin"),
        action: row.get("action"),
        timestamp: row.get("timestamp"),
    }).collect())
}

pub async fn set_config(pool: &SqlitePool, key: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT OR REPLACE INTO server_config (key, value) VALUES (?, ?)"
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_config(pool: &SqlitePool, key: &str) -> Result<Option<String>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT value FROM server_config WHERE key = ?"
    )
    .bind(key)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| r.get("value")))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ticket {
    pub id: i64,
    pub player: String,
    #[serde(default)]
    pub email: String,
    pub ticket_type: String,
    pub subject: String,
    pub message: String,
    pub status: String,
    pub created_at: i64,
    #[serde(default)]
    pub admin_reply: String,
    #[serde(default)]
    pub replied_by: String,
    #[serde(default)]
    pub replied_at: Option<i64>,
}

fn ticket_from_row(row: &sqlx::sqlite::SqliteRow) -> Ticket {
    Ticket {
        id: row.get("id"),
        player: row.get("player"),
        email: row.try_get::<Option<String>, _>("email").ok().flatten().unwrap_or_default(),
        ticket_type: row.get("type"),
        subject: row.get("subject"),
        message: row.get("message"),
        status: row.get("status"),
        created_at: row.get("created_at"),
        admin_reply: row.try_get::<Option<String>, _>("admin_reply").ok().flatten().unwrap_or_default(),
        replied_by: row.try_get::<Option<String>, _>("replied_by").ok().flatten().unwrap_or_default(),
        replied_at: row.try_get::<Option<i64>, _>("replied_at").ok().flatten(),
    }
}

pub async fn create_ticket(pool: &SqlitePool, player: &str, email: &str, ticket_type: &str, subject: &str, message: &str) -> Result<i64, sqlx::Error> {
    let timestamp = chrono::Utc::now().timestamp();
    let result = sqlx::query(
        "INSERT INTO tickets (player, email, type, subject, message, status, created_at) VALUES (?, ?, ?, ?, ?, 'нова', ?)"
    )
    .bind(player)
    .bind(email.trim().to_lowercase())
    .bind(ticket_type)
    .bind(subject)
    .bind(message)
    .bind(timestamp)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn get_tickets(pool: &SqlitePool, status_filter: Option<&str>) -> Result<Vec<Ticket>, sqlx::Error> {
    let rows = if let Some(status) = status_filter {
        sqlx::query("SELECT * FROM tickets WHERE status = ? ORDER BY id DESC")
            .bind(status)
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query("SELECT * FROM tickets ORDER BY id DESC")
            .fetch_all(pool)
            .await?
    };

    Ok(rows.iter().map(ticket_from_row).collect())
}

pub async fn get_user_tickets(pool: &SqlitePool, email: &str, username: &str) -> Result<Vec<Ticket>, sqlx::Error> {
    let email_lc = email.trim().to_lowercase();
    let rows = sqlx::query(
        r#"
        SELECT * FROM tickets
        WHERE LOWER(COALESCE(email, '')) = ?
           OR (COALESCE(email, '') = '' AND player = ?)
        ORDER BY id DESC
        LIMIT 50
        "#
    )
    .bind(&email_lc)
    .bind(username.trim())
    .fetch_all(pool)
    .await?;

    Ok(rows.iter().map(ticket_from_row).collect())
}

pub async fn update_ticket_status(
    pool: &SqlitePool,
    id: i64,
    status: &str,
    reply_text: Option<&str>,
    replied_by: Option<&str>,
) -> Result<(), sqlx::Error> {
    if let Some(reply) = reply_text.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let now = chrono::Utc::now().timestamp();
        sqlx::query("UPDATE tickets SET status = ?, admin_reply = ?, replied_by = ?, replied_at = ? WHERE id = ?")
            .bind(status)
            .bind(reply)
            .bind(replied_by.unwrap_or("Модератор"))
            .bind(now)
            .bind(id)
            .execute(pool)
            .await?;
    } else {
        sqlx::query("UPDATE tickets SET status = ? WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromoCode {
    pub code: String,
    pub reward: String,
    pub used: i64,
    pub limit_uses: i64,
    pub expires: String,
    pub active: i64,
}

pub async fn get_promocodes(pool: &SqlitePool) -> Result<Vec<PromoCode>, sqlx::Error> {
    let rows = sqlx::query("SELECT code, reward, used, limit_uses, expires, active FROM promocodes ORDER BY code ASC")
        .fetch_all(pool)
        .await?;

    Ok(rows.iter().map(|row| PromoCode {
        code: row.get("code"),
        reward: row.get("reward"),
        used: row.get("used"),
        limit_uses: row.get("limit_uses"),
        expires: row.get("expires"),
        active: row.get("active"),
    }).collect())
}

pub async fn add_promocode(pool: &SqlitePool, code: &str, reward: &str, limit_uses: i64, expires: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT OR REPLACE INTO promocodes (code, reward, used, limit_uses, expires, active) VALUES (?, ?, 0, ?, ?, 1)"
    )
    .bind(code)
    .bind(reward)
    .bind(limit_uses)
    .bind(expires)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn toggle_promocode(pool: &SqlitePool, code: &str) -> Result<i64, sqlx::Error> {
    let row = sqlx::query("SELECT active FROM promocodes WHERE code = ?")
        .bind(code)
        .fetch_optional(pool)
        .await?;

    if let Some(r) = row {
        let act: i64 = r.get("active");
        let new_act = if act == 1 { 0 } else { 1 };
        sqlx::query("UPDATE promocodes SET active = ? WHERE code = ?")
            .bind(new_act)
            .bind(code)
            .execute(pool)
            .await?;
        Ok(new_act)
    } else {
        Ok(0)
    }
}

pub async fn delete_promocode(pool: &SqlitePool, code: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM promocodes WHERE code = ?")
        .bind(code)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum RedeemResult {
    Success(String),
    AlreadyRedeemed,
    InvalidOrExpired,
}

pub async fn redeem_promocode(pool: &SqlitePool, code: &str, player: &str) -> Result<RedeemResult, sqlx::Error> {
    let row = sqlx::query("SELECT reward, used, limit_uses, active FROM promocodes WHERE code = ?")
        .bind(code)
        .fetch_optional(pool)
        .await?;

    if let Some(r) = row {
        let active: i64 = r.get("active");
        let used: i64 = r.get("used");
        let limit_uses: i64 = r.get("limit_uses");
        let reward: String = r.get("reward");

        if active == 0 || used >= limit_uses {
            return Ok(RedeemResult::InvalidOrExpired);
        }

        let clean_player = player.trim();
        if !clean_player.is_empty() {
            let already: Option<i64> = sqlx::query_scalar("SELECT 1 FROM promocode_redemptions WHERE code = ? AND player = ?")
                .bind(code)
                .bind(clean_player)
                .fetch_optional(pool)
                .await?;
            if already.is_some() {
                return Ok(RedeemResult::AlreadyRedeemed);
            }
        }

        sqlx::query("UPDATE promocodes SET used = used + 1 WHERE code = ?")
            .bind(code)
            .execute(pool)
            .await?;

        if !clean_player.is_empty() {
            let now = chrono::Utc::now().timestamp();
            let _ = sqlx::query("INSERT INTO promocode_redemptions (code, player, redeemed_at) VALUES (?, ?, ?)")
                .bind(code)
                .bind(clean_player)
                .bind(now)
                .execute(pool)
                .await;
        }

        Ok(RedeemResult::Success(reward))
    } else {
        Ok(RedeemResult::InvalidOrExpired)
    }
}




#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameUpdate {
    pub id: i64,
    pub version: String,
    pub title: String,
    pub description: String,
    pub date: String,
    #[serde(default)]
    pub title_en: String,
    #[serde(default)]
    pub description_en: String,
    #[serde(default)]
    pub title_ru: String,
    #[serde(default)]
    pub description_ru: String,
    pub created_at: i64,
}

pub async fn get_game_updates(pool: &SqlitePool) -> Result<Vec<GameUpdate>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, version, title, description, date, COALESCE(title_en, '') as title_en, COALESCE(description_en, '') as description_en, COALESCE(title_ru, '') as title_ru, COALESCE(description_ru, '') as description_ru, created_at FROM game_updates ORDER BY id DESC")
        .fetch_all(pool)
        .await?;

    Ok(rows.iter().map(|row| GameUpdate {
        id: row.get("id"),
        version: row.get("version"),
        title: row.get("title"),
        description: row.get("description"),
        date: row.get("date"),
        title_en: row.get("title_en"),
        description_en: row.get("description_en"),
        title_ru: row.get("title_ru"),
        description_ru: row.get("description_ru"),
        created_at: row.get("created_at"),
    }).collect())
}

pub async fn create_game_update(
    pool: &SqlitePool,
    version: &str,
    title: &str,
    description: &str,
    date: &str,
    title_en: &str,
    description_en: &str,
    title_ru: &str,
    description_ru: &str,
) -> Result<i64, sqlx::Error> {
    let timestamp = chrono::Utc::now().timestamp();
    let result = sqlx::query(
        "INSERT INTO game_updates (version, title, description, date, title_en, description_en, title_ru, description_ru, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(version)
    .bind(title)
    .bind(description)
    .bind(date)
    .bind(title_en)
    .bind(description_en)
    .bind(title_ru)
    .bind(description_ru)
    .bind(timestamp)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_game_update(
    pool: &SqlitePool,
    id: i64,
    version: &str,
    title: &str,
    description: &str,
    date: &str,
    title_en: &str,
    description_en: &str,
    title_ru: &str,
    description_ru: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE game_updates SET version = ?, title = ?, description = ?, date = ?, title_en = ?, description_en = ?, title_ru = ?, description_ru = ? WHERE id = ?"
    )
    .bind(version)
    .bind(title)
    .bind(description)
    .bind(date)
    .bind(title_en)
    .bind(description_en)
    .bind(title_ru)
    .bind(description_ru)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_game_update(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM game_updates WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------
// Система акаунтів (Email + Пароль)
// ---------------------------------------------------------

pub fn hash_password(password: &str) -> String {
    let mut salt_bytes = [0u8; 16];
    rand::thread_rng().fill(&mut salt_bytes);
    let salt = hex::encode(salt_bytes);
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(password.as_bytes());
    let hash = hex::encode(hasher.finalize());
    format!("{}:{}", salt, hash)
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split(':').collect();
    if parts.len() != 2 {
        return false;
    }
    let salt = parts[0];
    let expected_hash = parts[1];
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(password.as_bytes());
    let hash = hex::encode(hasher.finalize());
    hash == expected_hash
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountAdminView {
    pub id: i64,
    pub email: String,
    pub username: String,
    pub role: String,
    pub gold: i64,
    pub score: i64,
    pub fish: i64,
    pub houses: i64,
    pub created_at: i64,
    pub last_login: i64,
}

fn account_from_row(row: &sqlx::sqlite::SqliteRow) -> AccountData {
    let email: String = row.get("email");
    let username: String = row.get("username");
    let raw_role: String = row.try_get("role").unwrap_or_else(|_| "player".to_string());
    let role = if is_owner_email(&email) {
        "owner".to_string()
    } else {
        normalize_role(&raw_role).to_string()
    };
    let gold: i64 = row.get("gold");
    let score: i64 = row.get("score");
    let fish: i64 = row.get("fish");
    let big_fish: f64 = row.get("big_fish");
    let inv_str: String = row.get("inventory");
    let tools_str: String = row.get("tools");
    let houses: i64 = row.get("houses");
    let x: f64 = row.get("last_x");
    let y: f64 = row.get("last_y");

    let inventory: Vec<u32> = serde_json::from_str(&inv_str).unwrap_or_default();
    let tools: Vec<i32> = serde_json::from_str(&tools_str).unwrap_or_default();

    AccountData {
        email,
        username,
        role,
        gold: gold.max(0) as u32,
        score: score.max(0) as u32,
        fish: fish.max(0) as u32,
        big_fish: big_fish as f32,
        inventory,
        tools,
        houses: houses.max(0) as u32,
        x: x as f32,
        y: y as f32,
    }
}

pub async fn register_account(
    pool: &SqlitePool,
    email: &str,
    username: &str,
    password: &str,
) -> Result<AccountData, String> {
    let email = email.trim().to_lowercase();
    let username = username.trim().to_string();

    if email.len() < 5 || email.len() > 100 || !email.contains('@') || !email.contains('.') {
        return Err("Введіть коректну адресу електронної пошти (наприклад: name@gmail.com)".to_string());
    }

    if username.len() < 2 || username.len() > 24 {
        return Err("Нікнейм має містити від 2 до 24 символів".to_string());
    }

    if password.len() < 6 {
        return Err("Пароль має містити щонайменше 6 символів".to_string());
    }

    if password.len() > 128 {
        return Err("Пароль занадто довгий".to_string());
    }

    // Перевірка чи пошта вже зайнята
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM accounts WHERE email = ?")
        .bind(&email)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Помилка бази даних: {}", e))?;

    if existing.is_some() {
        return Err("Акаунт з такою поштою вже існує. Будь ласка, увійдіть".to_string());
    }

    let password_hash = hash_password(password);
    let now = chrono::Utc::now().timestamp();
    let role = if is_owner_email(&email) { "owner" } else { "player" }.to_string();

    let res = sqlx::query(
        r#"
        INSERT INTO accounts (
            email, username, password_hash, role, gold, score, fish, big_fish,
            inventory, tools, houses, last_x, last_y, created_at, last_login
        ) VALUES (?, ?, ?, ?, 0, 0, 0, 0.0, '[]', '[]', 0, 20.5, 20.5, ?, ?)
        "#
    )
    .bind(&email)
    .bind(&username)
    .bind(&password_hash)
    .bind(&role)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await
    .map_err(|e| format!("Помилка збереження акаунту: {}", e))?;

    if res.rows_affected() == 0 {
        return Err("Не вдалося створити акаунт".to_string());
    }

    Ok(AccountData {
        email,
        username,
        role,
        gold: 0,
        score: 0,
        fish: 0,
        big_fish: 0.0,
        inventory: Vec::new(),
        tools: Vec::new(),
        houses: 0,
        x: 20.5,
        y: 20.5,
    })
}

pub async fn login_account(
    pool: &SqlitePool,
    email: &str,
    password: &str,
) -> Result<AccountData, String> {
    let email = email.trim().to_lowercase();

    let row = sqlx::query(
        r#"
        SELECT email, username, password_hash, COALESCE(role, 'player') as role,
               gold, score, fish, big_fish, inventory, tools, houses, last_x, last_y
        FROM accounts WHERE email = ?
        "#
    )
    .bind(&email)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("Помилка бази даних: {}", e))?;

    let row = match row {
        Some(r) => r,
        None => return Err("Акаунт з такою поштою не знайдено".to_string()),
    };

    let stored_hash: String = row.get("password_hash");
    if !verify_password(password, &stored_hash) {
        return Err("Невірний пароль".to_string());
    }

    let now = chrono::Utc::now().timestamp();
    if is_owner_email(&email) {
        let _ = sqlx::query("UPDATE accounts SET last_login = ?, role = 'owner' WHERE email = ?")
            .bind(now)
            .bind(&email)
            .execute(pool)
            .await;
    } else {
        let _ = sqlx::query("UPDATE accounts SET last_login = ? WHERE email = ?")
            .bind(now)
            .bind(&email)
            .execute(pool)
            .await;
    }

    Ok(account_from_row(&row))
}

pub async fn save_account_data(
    pool: &SqlitePool,
    email: &str,
    gold: u32,
    score: u32,
    fish: u32,
    big_fish: f32,
    inventory: &[u32],
    tools: &[i32],
    houses: u32,
    x: f32,
    y: f32,
) -> Result<(), sqlx::Error> {
    let email = email.trim().to_lowercase();
    let inv_json = serde_json::to_string(inventory).unwrap_or_else(|_| "[]".to_string());
    let tools_json = serde_json::to_string(tools).unwrap_or_else(|_| "[]".to_string());

    sqlx::query(
        r#"
        UPDATE accounts SET
            gold = ?,
            score = ?,
            fish = ?,
            big_fish = ?,
            inventory = ?,
            tools = ?,
            houses = ?,
            last_x = ?,
            last_y = ?
        WHERE email = ?
        "#
    )
    .bind(gold as i64)
    .bind(score as i64)
    .bind(fish as i64)
    .bind(big_fish as f64)
    .bind(inv_json)
    .bind(tools_json)
    .bind(houses as i64)
    .bind(x as f64)
    .bind(y as f64)
    .bind(&email)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn admin_list_accounts(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<AccountAdminView>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT id, email, username, COALESCE(role, 'player') as role, gold, score, fish, houses, created_at, last_login
        FROM accounts
        ORDER BY last_login DESC
        LIMIT ?
        "#
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|row| AccountAdminView {
            id: row.get("id"),
            email: row.get("email"),
            username: row.get("username"),
            role: normalize_role(&row.get::<String, _>("role")).to_string(),
            gold: row.get("gold"),
            score: row.get("score"),
            fish: row.get("fish"),
            houses: row.get("houses"),
            created_at: row.get("created_at"),
            last_login: row.get("last_login"),
        })
        .collect())
}

pub async fn admin_reset_account_password(
    pool: &SqlitePool,
    email: &str,
    new_password: &str,
) -> Result<bool, sqlx::Error> {
    let email = email.trim().to_lowercase();
    let new_hash = hash_password(new_password);

    let res = sqlx::query("UPDATE accounts SET password_hash = ? WHERE email = ?")
        .bind(new_hash)
        .bind(&email)
        .execute(pool)
        .await?;

    Ok(res.rows_affected() > 0)
}

pub async fn change_account_password(
    pool: &SqlitePool,
    email: &str,
    old_password: &str,
    new_password: &str,
) -> Result<(), String> {
    let email = email.trim().to_lowercase();

    if new_password.len() < 6 {
        return Err("Новий пароль має містити щонайменше 6 символів".to_string());
    }
    if new_password.len() > 128 {
        return Err("Пароль занадто довгий".to_string());
    }

    let row = sqlx::query("SELECT password_hash FROM accounts WHERE email = ?")
        .bind(&email)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Помилка бази даних: {}", e))?;

    let row = match row {
        Some(r) => r,
        None => return Err("Акаунт не знайдено".to_string()),
    };

    let stored_hash: String = row.get("password_hash");
    if !verify_password(old_password, &stored_hash) {
        return Err("Невірний поточний пароль".to_string());
    }

    let new_hash = hash_password(new_password);
    sqlx::query("UPDATE accounts SET password_hash = ? WHERE email = ?")
        .bind(&new_hash)
        .bind(&email)
        .execute(pool)
        .await
        .map_err(|e| format!("Помилка збереження: {}", e))?;

    Ok(())
}


pub async fn google_login_account(
    pool: &SqlitePool,
    email: &str,
    username: &str,
    firebase_uid: &str,
) -> Result<AccountData, String> {
    let email = email.trim().to_lowercase();
    let mut username = username.trim().to_string();

    if email.is_empty() || !email.contains('@') {
        return Err("Некоректний email від Google".to_string());
    }

    if username.is_empty() {
        username = email.split('@').next().unwrap_or("Player").to_string();
    }
    if username.chars().count() > 20 {
        username = username.chars().take(20).collect();
    }
    if username.chars().count() < 2 {
        let prefix: String = email.chars().take_while(|&c| c != '@').take(8).collect();
        username = if prefix.len() >= 2 { format!("User_{}", prefix) } else { "Player".to_string() };
    }

    let existing = sqlx::query(
        r#"
        SELECT email, username, COALESCE(role, 'player') as role, gold, score, fish, big_fish,
               inventory, tools, houses, last_x, last_y
        FROM accounts WHERE email = ?
        "#
    )
    .bind(&email)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("Помилка бази даних: {}", e))?;

    let now = chrono::Utc::now().timestamp();

    if let Some(row) = existing {
        if is_owner_email(&email) {
            let _ = sqlx::query("UPDATE accounts SET firebase_uid = ?, last_login = ?, role = 'owner' WHERE email = ?")
                .bind(firebase_uid)
                .bind(now)
                .bind(&email)
                .execute(pool)
                .await;
        } else {
            let _ = sqlx::query("UPDATE accounts SET firebase_uid = ?, last_login = ? WHERE email = ?")
                .bind(firebase_uid)
                .bind(now)
                .bind(&email)
                .execute(pool)
                .await;
        }

        Ok(account_from_row(&row))
    } else {
        // Create new account via Google
        let mut random_pwd = [0u8; 16];
        rand::thread_rng().fill(&mut random_pwd);
        let random_pwd_str = hex::encode(random_pwd);
        let password_hash = hash_password(&random_pwd_str);
        let role = if is_owner_email(&email) { "owner" } else { "player" }.to_string();

        sqlx::query(
            r#"
            INSERT INTO accounts (
                email, username, password_hash, firebase_uid, role, gold, score, fish, big_fish,
                inventory, tools, houses, last_x, last_y, created_at, last_login
            ) VALUES (?, ?, ?, ?, ?, 0, 0, 0, 0.0, '[]', '[]', 0, 20.5, 20.5, ?, ?)
            "#
        )
        .bind(&email)
        .bind(&username)
        .bind(&password_hash)
        .bind(firebase_uid)
        .bind(&role)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .map_err(|e| format!("Помилка створення акаунту через Google: {}", e))?;

        Ok(AccountData {
            email,
            username,
            role,
            gold: 0,
            score: 0,
            fish: 0,
            big_fish: 0.0,
            inventory: Vec::new(),
            tools: Vec::new(),
            houses: 0,
            x: 20.5,
            y: 20.5,
        })
    }
}

pub async fn generate_login_code(pool: &SqlitePool, email: &str) -> Result<String, String> {
    let email = email.trim().to_lowercase();
    let code: u32 = rand::thread_rng().gen_range(100_000..999_999);
    let code_str = code.to_string();
    let expires_at = chrono::Utc::now().timestamp() + 900; // 15 mins

    sqlx::query("INSERT OR REPLACE INTO login_codes (code, email, expires_at) VALUES (?, ?, ?)")
        .bind(&code_str)
        .bind(&email)
        .bind(expires_at)
        .execute(pool)
        .await
        .map_err(|e| format!("Помилка збереження коду: {}", e))?;

    Ok(code_str)
}

pub async fn login_with_code(pool: &SqlitePool, code: &str) -> Result<AccountData, String> {
    let code = code.trim();
    let now = chrono::Utc::now().timestamp();

    let row = sqlx::query("SELECT email, expires_at FROM login_codes WHERE code = ?")
        .bind(code)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Помилка бази даних: {}", e))?;

    let row = match row {
        Some(r) => r,
        None => return Err("Невірний або застарілий код входу".to_string()),
    };

    let expires_at: i64 = row.get("expires_at");
    if expires_at < now {
        let _ = sqlx::query("DELETE FROM login_codes WHERE code = ?").bind(code).execute(pool).await;
        return Err("Термін дії коду вичерпано. Згенеруйте новий в кабінеті".to_string());
    }

    let email: String = row.get("email");
    let _ = sqlx::query("DELETE FROM login_codes WHERE code = ?").bind(code).execute(pool).await;

    let acc_row = sqlx::query(
        r#"
        SELECT email, username, COALESCE(role, 'player') as role, gold, score, fish, big_fish,
               inventory, tools, houses, last_x, last_y
        FROM accounts WHERE email = ?
        "#
    )
    .bind(&email)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("Помилка: {}", e))?;

    let acc_row = match acc_row {
        Some(r) => r,
        None => {
            let prefix: String = email.chars().take_while(|&c| c != '@').take(12).collect();
            let default_username = if prefix.len() >= 2 { prefix } else { "Player".to_string() };
            let role = if is_owner_email(&email) { "owner" } else { "player" }.to_string();
            let _ = sqlx::query(
                r#"
                INSERT INTO accounts (email, username, password_hash, role, gold, score, fish, big_fish, inventory, tools, houses, last_x, last_y, created_at, last_login)
                VALUES (?, ?, '', ?, 0, 0, 0, 0.0, '[]', '[]', 0, 0.0, 0.0, ?, ?)
                "#
            )
            .bind(&email)
            .bind(&default_username)
            .bind(&role)
            .bind(now)
            .bind(now)
            .execute(pool)
            .await;

            return Ok(AccountData {
                email,
                username: default_username,
                role,
                gold: 0,
                score: 0,
                fish: 0,
                big_fish: 0.0,
                inventory: vec![],
                tools: vec![],
                houses: 0,
                x: 0.0,
                y: 0.0,
            });
        }
    };

    Ok(account_from_row(&acc_row))
}

// ---------------------------------------------------------
// Сесії, Ролі та Модераційна Статистика
// ---------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionUser {
    pub email: String,
    pub username: String,
    pub role: String,
}

pub async fn create_session(pool: &SqlitePool, email: &str) -> Result<String, sqlx::Error> {
    let email = email.trim().to_lowercase();
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    let token = hex::encode(bytes);
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + 7 * 24 * 3600; // 7 днів

    // Очистити прострочені сесії для підтримки чистоти БД
    let _ = sqlx::query("DELETE FROM sessions WHERE expires_at < ?")
        .bind(now)
        .execute(pool)
        .await;

    sqlx::query("INSERT INTO sessions (token, email, created_at, expires_at) VALUES (?, ?, ?, ?)")
        .bind(&token)
        .bind(&email)
        .bind(now)
        .bind(expires_at)
        .execute(pool)
        .await?;

    Ok(token)
}

pub async fn get_session_user(pool: &SqlitePool, token: &str) -> Result<Option<SessionUser>, sqlx::Error> {
    let token = token.trim();
    if token.is_empty() {
        return Ok(None);
    }
    let now = chrono::Utc::now().timestamp();
    let row = sqlx::query(
        r#"
        SELECT s.email, s.expires_at, a.username, COALESCE(a.role, 'player') as role
        FROM sessions s
        JOIN accounts a ON a.email = s.email
        WHERE s.token = ?
        "#
    )
    .bind(token)
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(None);
    };

    let expires_at: i64 = r.get("expires_at");
    if expires_at < now {
        let _ = sqlx::query("DELETE FROM sessions WHERE token = ?")
            .bind(token)
            .execute(pool)
            .await;
        return Ok(None);
    }

    let email: String = r.get("email");
    let username: String = r.get("username");
    let raw_role: String = r.get("role");
    let role = if is_owner_email(&email) {
        "owner".to_string()
    } else {
        normalize_role(&raw_role).to_string()
    };

    Ok(Some(SessionUser {
        email,
        username,
        role,
    }))
}

pub async fn delete_session(pool: &SqlitePool, token: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token = ?")
        .bind(token.trim())
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_account_role(
    pool: &SqlitePool,
    email: &str,
    new_role: &str,
) -> Result<bool, String> {
    if !is_valid_role(new_role) {
        return Err("Невідома роль. Доступні: player, moderator, admin, developer, owner".to_string());
    }
    let email = email.trim().to_lowercase();
    let normalized = normalize_role(new_role);

    let res = sqlx::query("UPDATE accounts SET role = ? WHERE email = ?")
        .bind(normalized)
        .bind(&email)
        .execute(pool)
        .await
        .map_err(|e| format!("Помилка БД: {}", e))?;

    Ok(res.rows_affected() > 0)
}

pub async fn find_email_by_username(pool: &SqlitePool, username: &str) -> Option<String> {
    let uname = username.trim();
    if uname.is_empty() {
        return None;
    }
    sqlx::query_scalar::<_, String>("SELECT email FROM accounts WHERE LOWER(username) = LOWER(?) LIMIT 1")
        .bind(uname)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

pub async fn record_ban(pool: &SqlitePool, ban: &Ban) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let email_str = ban.account_email.as_deref().unwrap_or("").trim().to_lowercase();
    // Деактивувати попередні активні бани цього гравця (по ніку або email)
    sqlx::query("UPDATE bans SET active = 0, unbanned_at = ?, unbanned_by = ? WHERE (player_name = ? OR (? != '' AND LOWER(COALESCE(account_email, '')) = ?)) AND active = 1")
        .bind(now)
        .bind(&ban.banned_by)
        .bind(&ban.player_name)
        .bind(&email_str)
        .bind(&email_str)
        .execute(pool)
        .await?;

    sqlx::query(
        "INSERT INTO bans (player_name, account_email, reason, banned_by, banned_at, expires_at, active) VALUES (?, ?, ?, ?, ?, ?, 1)"
    )
    .bind(&ban.player_name)
    .bind(&email_str)
    .bind(&ban.reason)
    .bind(&ban.banned_by)
    .bind(ban.banned_at)
    .bind(ban.expires_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn deactivate_ban(pool: &SqlitePool, player_or_email: &str, unbanned_by: &str) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let needle = player_or_email.trim();
    sqlx::query("UPDATE bans SET active = 0, unbanned_at = ?, unbanned_by = ? WHERE (player_name = ? OR LOWER(COALESCE(account_email, '')) = LOWER(?)) AND active = 1")
        .bind(now)
        .bind(unbanned_by)
        .bind(needle)
        .bind(needle)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn load_active_bans(pool: &SqlitePool) -> Result<Vec<Ban>, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let _ = sqlx::query("UPDATE bans SET active = 0 WHERE active = 1 AND expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await;

    let rows = sqlx::query(
        "SELECT player_name, COALESCE(account_email, '') as account_email, reason, banned_at, expires_at, banned_by FROM bans WHERE active = 1 ORDER BY id DESC"
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            let em: String = r.get("account_email");
            Ban {
                player_name: r.get("player_name"),
                reason: r.get("reason"),
                banned_at: r.get("banned_at"),
                expires_at: r.get("expires_at"),
                banned_by: r.get("banned_by"),
                account_email: if em.trim().is_empty() { None } else { Some(em) },
            }
        })
        .collect())
}

pub async fn record_mute(pool: &SqlitePool, mute: &Mute) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let email_str = mute.account_email.as_deref().unwrap_or("").trim().to_lowercase();
    sqlx::query("UPDATE mutes SET active = 0, unmuted_at = ?, unmuted_by = ? WHERE (player_name = ? OR (? != '' AND LOWER(COALESCE(account_email, '')) = ?)) AND active = 1")
        .bind(now)
        .bind(&mute.muted_by)
        .bind(&mute.player_name)
        .bind(&email_str)
        .bind(&email_str)
        .execute(pool)
        .await?;

    sqlx::query(
        "INSERT INTO mutes (player_name, account_email, reason, muted_by, muted_at, expires_at, active) VALUES (?, ?, ?, ?, ?, ?, 1)"
    )
    .bind(&mute.player_name)
    .bind(&email_str)
    .bind(&mute.reason)
    .bind(&mute.muted_by)
    .bind(mute.muted_at)
    .bind(mute.expires_at)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn deactivate_mute(pool: &SqlitePool, player_or_email: &str, unmuted_by: &str) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let needle = player_or_email.trim();
    sqlx::query("UPDATE mutes SET active = 0, unmuted_at = ?, unmuted_by = ? WHERE (player_name = ? OR LOWER(COALESCE(account_email, '')) = LOWER(?)) AND active = 1")
        .bind(now)
        .bind(unmuted_by)
        .bind(needle)
        .bind(needle)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn load_active_mutes(pool: &SqlitePool) -> Result<Vec<Mute>, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let _ = sqlx::query("UPDATE mutes SET active = 0 WHERE active = 1 AND expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await;

    let rows = sqlx::query(
        "SELECT player_name, COALESCE(account_email, '') as account_email, reason, muted_at, expires_at, muted_by FROM mutes WHERE active = 1 ORDER BY id DESC"
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            let em: String = r.get("account_email");
            Mute {
                player_name: r.get("player_name"),
                reason: r.get("reason"),
                muted_at: r.get("muted_at"),
                expires_at: r.get("expires_at"),
                muted_by: r.get("muted_by"),
                account_email: if em.trim().is_empty() { None } else { Some(em) },
            }
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanHistoryEntry {
    pub id: i64,
    pub player_name: String,
    pub reason: String,
    pub banned_by: String,
    pub banned_at: i64,
    pub expires_at: Option<i64>,
    pub active: bool,
    pub unbanned_at: Option<i64>,
    pub unbanned_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeratorStatEntry {
    pub moderator: String,
    pub bans: i64,
    pub mutes: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyActivityEntry {
    pub label: String,
    pub bans: i64,
    pub reports: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModerationStats {
    pub total_bans: i64,
    pub active_bans: i64,
    pub permanent_bans: i64,
    pub expired_or_unbanned: i64,
    pub total_mutes: i64,
    pub active_mutes: i64,
    pub total_kicks: i64,
    pub tickets_total: i64,
    pub tickets_open: i64,
    pub tickets_in_progress: i64,
    pub tickets_resolved: i64,
    pub reports_total: i64,
    pub reports_open: i64,
    pub reports_resolved: i64,
    pub recent_bans: Vec<BanHistoryEntry>,
    pub recent_reports: Vec<Ticket>,
    pub top_moderators: Vec<ModeratorStatEntry>,
    pub daily_activity: Vec<DailyActivityEntry>,
}

pub async fn get_moderation_stats(pool: &SqlitePool) -> Result<ModerationStats, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let _ = sqlx::query("UPDATE bans SET active = 0 WHERE active = 1 AND expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await;
    let _ = sqlx::query("UPDATE mutes SET active = 0 WHERE active = 1 AND expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await;

    let total_bans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bans").fetch_one(pool).await.unwrap_or(0);
    let active_bans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bans WHERE active = 1").fetch_one(pool).await.unwrap_or(0);
    let permanent_bans: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bans WHERE active = 1 AND expires_at IS NULL").fetch_one(pool).await.unwrap_or(0);
    let expired_or_unbanned = (total_bans - active_bans).max(0);

    let total_mutes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mutes").fetch_one(pool).await.unwrap_or(0);
    let active_mutes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mutes WHERE active = 1").fetch_one(pool).await.unwrap_or(0);
    let total_kicks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM admin_logs WHERE action LIKE 'Кік гравця%'").fetch_one(pool).await.unwrap_or(0);

    let tickets_total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets").fetch_one(pool).await.unwrap_or(0);
    let tickets_open: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE status = 'нова'").fetch_one(pool).await.unwrap_or(0);
    let tickets_in_progress: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE status = 'в роботі'").fetch_one(pool).await.unwrap_or(0);
    let tickets_resolved: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE status IN ('вирішено', 'закрито')").fetch_one(pool).await.unwrap_or(0);

    let reports_total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE LOWER(type) IN ('скарга', 'report', 'жалоба')").fetch_one(pool).await.unwrap_or(0);
    let reports_open: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE LOWER(type) IN ('скарга', 'report', 'жалоба') AND status IN ('нова', 'в роботі')").fetch_one(pool).await.unwrap_or(0);
    let reports_resolved: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE LOWER(type) IN ('скарга', 'report', 'жалоба') AND status IN ('вирішено', 'закрито')").fetch_one(pool).await.unwrap_or(0);

    let ban_rows = sqlx::query(
        "SELECT id, player_name, reason, banned_by, banned_at, expires_at, active, unbanned_at, unbanned_by FROM bans ORDER BY id DESC LIMIT 30"
    )
    .fetch_all(pool)
    .await?;

    let recent_bans = ban_rows
        .iter()
        .map(|r| BanHistoryEntry {
            id: r.get("id"),
            player_name: r.get("player_name"),
            reason: r.get("reason"),
            banned_by: r.get("banned_by"),
            banned_at: r.get("banned_at"),
            expires_at: r.get("expires_at"),
            active: r.get::<i64, _>("active") == 1,
            unbanned_at: r.get("unbanned_at"),
            unbanned_by: r.get("unbanned_by"),
        })
        .collect();

    let report_rows = sqlx::query(
        "SELECT * FROM tickets WHERE LOWER(type) IN ('скарга', 'report', 'жалоба') ORDER BY id DESC LIMIT 20"
    )
    .fetch_all(pool)
    .await?;

    let recent_reports = report_rows
        .iter()
        .map(ticket_from_row)
        .collect();

    // Підрахунок активності модераторів
    let mut mod_map: std::collections::HashMap<String, (i64, i64)> = std::collections::HashMap::new();
    let ban_mod_rows = sqlx::query("SELECT banned_by, COUNT(*) as cnt FROM bans GROUP BY banned_by")
        .fetch_all(pool)
        .await?;
    for r in ban_mod_rows {
        let name: String = r.get("banned_by");
        let cnt: i64 = r.get("cnt");
        mod_map.entry(name).or_insert((0, 0)).0 += cnt;
    }
    let mute_mod_rows = sqlx::query("SELECT muted_by, COUNT(*) as cnt FROM mutes GROUP BY muted_by")
        .fetch_all(pool)
        .await?;
    for r in mute_mod_rows {
        let name: String = r.get("muted_by");
        let cnt: i64 = r.get("cnt");
        mod_map.entry(name).or_insert((0, 0)).1 += cnt;
    }
    let mut top_moderators: Vec<ModeratorStatEntry> = mod_map
        .into_iter()
        .map(|(moderator, (bans, mutes))| ModeratorStatEntry {
            moderator,
            bans,
            mutes,
            total: bans + mutes,
        })
        .collect();
    top_moderators.sort_by(|a, b| b.total.cmp(&a.total));
    top_moderators.truncate(10);

    // Активність за останні 7 днів
    let mut daily_activity = Vec::with_capacity(7);
    let today_start = now - (now % 86400);
    for day_offset in (0..7).rev() {
        let start = today_start - day_offset * 86400;
        let end = start + 86400;
        let day_dt = chrono::DateTime::from_timestamp(start, 0).unwrap_or_else(chrono::Utc::now);
        let label = day_dt.format("%d.%m").to_string();

        let bans_day: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bans WHERE banned_at >= ? AND banned_at < ?")
            .bind(start)
            .bind(end)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let reports_day: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE LOWER(type) IN ('скарга', 'report', 'жалоба') AND created_at >= ? AND created_at < ?")
            .bind(start)
            .bind(end)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        daily_activity.push(DailyActivityEntry {
            label,
            bans: bans_day,
            reports: reports_day,
        });
    }

    Ok(ModerationStats {
        total_bans,
        active_bans,
        permanent_bans,
        expired_or_unbanned,
        total_mutes,
        active_mutes,
        total_kicks,
        tickets_total,
        tickets_open,
        tickets_in_progress,
        tickets_resolved,
        reports_total,
        reports_open,
        reports_resolved,
        recent_bans,
        recent_reports,
        top_moderators,
        daily_activity,
    })
}

/// Повне видалення акаунту та персональних даних користувача (GDPR / Google Play / App Store)
pub async fn delete_account_gdpr(pool: &SqlitePool, email: &str) -> Result<u64, String> {
    let email = email.trim().to_lowercase();
    if is_owner_email(&email) {
        return Err("Основний акаунт власника захищено від випадкового видалення".to_string());
    }

    let row = sqlx::query("SELECT id, username FROM accounts WHERE email = ?")
        .bind(&email)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Помилка БД: {}", e))?;

    let Some(r) = row else {
        return Err("Акаунт не знайдено".to_string());
    };

    let acc_id: i64 = r.get("id");
    let username: String = r.get("username");

    let _ = sqlx::query("DELETE FROM sessions WHERE email = ?").bind(&email).execute(pool).await;
    let _ = sqlx::query("DELETE FROM login_codes WHERE email = ?").bind(&email).execute(pool).await;
    let _ = sqlx::query("DELETE FROM promocode_redemptions WHERE player = ?").bind(&username).execute(pool).await;
    let _ = sqlx::query("DELETE FROM tickets WHERE LOWER(COALESCE(email, '')) = ?").bind(&email).execute(pool).await;

    let res = sqlx::query("DELETE FROM accounts WHERE id = ?")
        .bind(acc_id)
        .execute(pool)
        .await
        .map_err(|e| format!("Помилка видалення акаунту: {}", e))?;

    if res.rows_affected() == 0 {
        return Err("Не вдалося видалити акаунт".to_string());
    }

    Ok(acc_id as u64)
}

// ---------------------------------------------------------
// Постійний ринок, офлайн-продажі та публічний рейтинг
// ---------------------------------------------------------

#[derive(Debug, Clone)]
pub struct StoredMarketOffer {
    pub id: u32,
    pub seller_email: String,
    pub seller_name: String,
    pub item: u8,
    pub qty: u32,
    pub price: u32,
}

pub async fn load_market_offers(pool: &SqlitePool) -> Result<Vec<StoredMarketOffer>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, seller_email, seller_name, item, qty, price FROM market_offers ORDER BY id ASC")
        .fetch_all(pool)
        .await?;

    Ok(rows
        .iter()
        .map(|r| StoredMarketOffer {
            id: r.get::<i64, _>("id").max(1) as u32,
            seller_email: r.get("seller_email"),
            seller_name: r.get("seller_name"),
            item: r.get::<i64, _>("item").clamp(0, 255) as u8,
            qty: r.get::<i64, _>("qty").max(1) as u32,
            price: r.get::<i64, _>("price").max(1) as u32,
        })
        .collect())
}

pub async fn insert_market_offer(
    pool: &SqlitePool,
    seller_email: &str,
    seller_name: &str,
    item: u8,
    qty: u32,
    price: u32,
) -> Result<u32, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let res = sqlx::query(
        "INSERT INTO market_offers (seller_email, seller_name, item, qty, price, created_at) VALUES (?, ?, ?, ?, ?, ?)"
    )
    .bind(seller_email.trim().to_lowercase())
    .bind(seller_name.trim())
    .bind(item as i64)
    .bind(qty as i64)
    .bind(price as i64)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid() as u32)
}

pub async fn delete_market_offer(pool: &SqlitePool, id: u32) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM market_offers WHERE id = ?")
        .bind(id as i64)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn add_account_gold(pool: &SqlitePool, email: &str, gold: u32) -> Result<(), sqlx::Error> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || gold == 0 {
        return Ok(());
    }
    sqlx::query("UPDATE accounts SET gold = gold + ? WHERE email = ?")
        .bind(gold as i64)
        .bind(&email)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn deduct_account_gold(pool: &SqlitePool, email: &str, gold: u32) -> Result<(), sqlx::Error> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || gold == 0 {
        return Ok(());
    }
    sqlx::query("UPDATE accounts SET gold = MAX(0, gold - ?) WHERE email = ?")
        .bind(gold as i64)
        .bind(&email)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn credit_offline_sale_gold(pool: &SqlitePool, seller_email: &str, gold: u32) -> Result<(), sqlx::Error> {
    let email = seller_email.trim().to_lowercase();
    if email.is_empty() || gold == 0 {
        return Ok(());
    }
    sqlx::query("UPDATE accounts SET pending_gold = pending_gold + ? WHERE email = ?")
        .bind(gold as i64)
        .bind(&email)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn claim_pending_gold(pool: &SqlitePool, email: &str) -> Result<u32, sqlx::Error> {
    let email = email.trim().to_lowercase();
    let pending: i64 = sqlx::query_scalar("SELECT COALESCE(pending_gold, 0) FROM accounts WHERE email = ?")
        .bind(&email)
        .fetch_optional(pool)
        .await?
        .unwrap_or(0);

    if pending > 0 {
        sqlx::query("UPDATE accounts SET pending_gold = 0, gold = gold + ? WHERE email = ?")
            .bind(pending)
            .bind(&email)
            .execute(pool)
            .await?;
        Ok(pending.min(u32::MAX as i64) as u32)
    } else {
        Ok(0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderboardPlayer {
    pub username: String,
    pub role: String,
    pub score: i64,
    pub gold: i64,
    pub fish: i64,
    pub big_fish: f64,
    pub houses: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicLeaderboard {
    pub by_score: Vec<LeaderboardPlayer>,
    pub by_gold: Vec<LeaderboardPlayer>,
    pub by_fish: Vec<LeaderboardPlayer>,
    pub by_houses: Vec<LeaderboardPlayer>,
}

async fn query_top_players(pool: &SqlitePool, order_col: &str) -> Result<Vec<LeaderboardPlayer>, sqlx::Error> {
    let sql = format!(
        "SELECT email, username, COALESCE(role, 'player') as role, score, gold, fish, big_fish, houses FROM accounts ORDER BY {} DESC, id ASC LIMIT 10",
        order_col
    );
    let rows = sqlx::query(&sql).fetch_all(pool).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let email: String = r.get("email");
            let raw_role: String = r.get("role");
            let role = if is_owner_email(&email) {
                "owner".to_string()
            } else {
                normalize_role(&raw_role).to_string()
            };
            LeaderboardPlayer {
                username: r.get("username"),
                role,
                score: r.get("score"),
                gold: r.get("gold"),
                fish: r.get("fish"),
                big_fish: r.get("big_fish"),
                houses: r.get("houses"),
            }
        })
        .collect())
}

pub async fn get_public_leaderboard(pool: &SqlitePool) -> Result<PublicLeaderboard, sqlx::Error> {
    Ok(PublicLeaderboard {
        by_score: query_top_players(pool, "score").await?,
        by_gold: query_top_players(pool, "gold").await?,
        by_fish: query_top_players(pool, "big_fish").await?,
        by_houses: query_top_players(pool, "houses").await?,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicPlayerProfile {
    pub username: String,
    pub role: String,
    pub score: i64,
    pub gold: i64,
    pub fish: i64,
    pub big_fish: f64,
    pub houses: i64,
    pub daily_streak: i64,
    pub created_at: i64,
    pub discord_linked: bool,
    pub discord_username: String,
}

pub async fn get_public_player_profile(pool: &SqlitePool, username: &str) -> Result<Option<PublicPlayerProfile>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT email, username, COALESCE(role, 'player') as role, score, gold, fish, big_fish, houses, daily_streak, created_at, COALESCE(discord_id, '') as discord_id, COALESCE(discord_username, '') as discord_username FROM accounts WHERE LOWER(username) = LOWER(?) LIMIT 1"
    )
    .bind(username.trim())
    .fetch_optional(pool)
    .await?;

    Ok(row.map(|r| {
        let email: String = r.get("email");
        let raw_role: String = r.get("role");
        let role = if is_owner_email(&email) {
            "owner".to_string()
        } else {
            normalize_role(&raw_role).to_string()
        };
        let discord_id: String = r.get("discord_id");
        PublicPlayerProfile {
            username: r.get("username"),
            role,
            score: r.get("score"),
            gold: r.get("gold"),
            fish: r.get("fish"),
            big_fish: r.get("big_fish"),
            houses: r.get("houses"),
            daily_streak: r.get("daily_streak"),
            created_at: r.get("created_at"),
            discord_linked: !discord_id.trim().is_empty(),
            discord_username: r.get("discord_username"),
        }
    }))
}

pub async fn generate_discord_link_code(pool: &SqlitePool, email: &str) -> Result<String, sqlx::Error> {
    let code: String = (0..6)
        .map(|_| {
            let chars = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
            let idx = rand::thread_rng().gen_range(0..chars.len());
            chars[idx] as char
        })
        .collect();
    sqlx::query("UPDATE accounts SET discord_link_code = ? WHERE email = ?")
        .bind(&code)
        .bind(email)
        .execute(pool)
        .await?;
    Ok(code)
}

pub async fn link_discord_by_code(
    pool: &SqlitePool,
    code: &str,
    discord_id: &str,
    discord_username: &str,
) -> Result<Option<String>, sqlx::Error> {
    let clean_code = code.trim().to_uppercase();
    if clean_code.is_empty() {
        return Ok(None);
    }
    let row = sqlx::query("SELECT email, username FROM accounts WHERE discord_link_code = ? AND discord_link_code != '' LIMIT 1")
        .bind(&clean_code)
        .fetch_optional(pool)
        .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    let email: String = r.get("email");
    let username: String = r.get("username");
    sqlx::query("UPDATE accounts SET discord_id = ?, discord_username = ?, discord_link_code = '' WHERE email = ?")
        .bind(discord_id.trim())
        .bind(discord_username.trim())
        .bind(&email)
        .execute(pool)
        .await?;
    Ok(Some(username))
}

pub async fn unlink_discord(pool: &SqlitePool, email: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE accounts SET discord_id = '', discord_username = '', discord_link_code = '' WHERE email = ?")
        .bind(email)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_discord_info_by_email(pool: &SqlitePool, email: &str) -> Option<(String, String)> {
    let row = sqlx::query("SELECT COALESCE(discord_id, '') as discord_id, COALESCE(discord_username, '') as discord_username FROM accounts WHERE LOWER(email) = LOWER(?)")
        .bind(email.trim())
        .fetch_optional(pool)
        .await
        .ok()??;
    let id: String = row.get("discord_id");
    let name: String = row.get("discord_username");
    if id.trim().is_empty() {
        None
    } else {
        Some((id, name))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkedDiscordRoleRow {
    pub discord_id: String,
    pub username: String,
    pub role: String,
    pub score: i64,
    pub big_fish: f64,
    pub houses: i64,
}

pub async fn get_linked_discord_roles(pool: &SqlitePool) -> Result<Vec<LinkedDiscordRoleRow>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT email, username, COALESCE(role, 'player') as role, score, big_fish, houses, discord_id FROM accounts WHERE discord_id IS NOT NULL AND discord_id != ''"
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let email: String = r.get("email");
            let raw_role: String = r.get("role");
            let role = if is_owner_email(&email) {
                "owner".to_string()
            } else {
                normalize_role(&raw_role).to_string()
            };
            LinkedDiscordRoleRow {
                discord_id: r.get("discord_id"),
                username: r.get("username"),
                role,
                score: r.get("score"),
                big_fish: r.get("big_fish"),
                houses: r.get("houses"),
            }
        })
        .collect())
}

const QUEST_TARGETS: [u32; 3] = [10, 3, 2];
const QUEST_REWARDS: [u32; 3] = [25, 35, 40];

fn today_utc_str() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

fn yesterday_utc_str() -> String {
    (chrono::Utc::now() - chrono::Duration::days(1)).format("%Y-%m-%d").to_string()
}

pub async fn get_daily_state(pool: &SqlitePool, email: &str) -> Result<shared::DailyState, sqlx::Error> {
    let row = sqlx::query(
        "SELECT daily_streak, COALESCE(last_daily_date, '') as last_daily_date, COALESCE(quest_date, '') as quest_date, COALESCE(quest_progress, '[0,0,0]') as quest_progress, COALESCE(quest_claimed, '[false,false,false]') as quest_claimed FROM accounts WHERE email = ?"
    )
    .bind(email)
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(shared::DailyState {
            quest_targets: QUEST_TARGETS,
            ..Default::default()
        });
    };

    let today = today_utc_str();
    let streak: i64 = r.get("daily_streak");
    let last_daily: String = r.get("last_daily_date");
    let quest_date: String = r.get("quest_date");

    let (quest_progress, quest_claimed) = if quest_date == today {
        let p_str: String = r.get("quest_progress");
        let c_str: String = r.get("quest_claimed");
        let p: [u32; 3] = serde_json::from_str(&p_str).unwrap_or([0, 0, 0]);
        let c: [bool; 3] = serde_json::from_str(&c_str).unwrap_or([false, false, false]);
        (p, c)
    } else {
        let _ = sqlx::query("UPDATE accounts SET quest_date = ?, quest_progress = '[0,0,0]', quest_claimed = '[false,false,false]' WHERE email = ?")
            .bind(&today)
            .bind(email)
            .execute(pool)
            .await;
        ([0, 0, 0], [false, false, false])
    };

    Ok(shared::DailyState {
        streak: streak.max(0) as u32,
        claimed_today: last_daily == today,
        quest_progress,
        quest_targets: QUEST_TARGETS,
        quest_claimed,
    })
}

pub async fn claim_daily_reward(pool: &SqlitePool, email: &str) -> Result<Option<(shared::DailyState, u32)>, sqlx::Error> {
    let state = get_daily_state(pool, email).await?;
    if state.claimed_today {
        return Ok(None);
    }
    let row = sqlx::query("SELECT COALESCE(last_daily_date, '') as last_daily_date, daily_streak FROM accounts WHERE email = ?")
        .bind(email)
        .fetch_optional(pool)
        .await?;
    let Some(r) = row else { return Ok(None); };
    let last_daily: String = r.get("last_daily_date");
    let prev_streak: i64 = r.get("daily_streak");
    let new_streak = if last_daily == yesterday_utc_str() {
        (prev_streak.max(0) as u32 % 7) + 1
    } else {
        1
    };
    let reward = 15 + new_streak * 5;
    let today = today_utc_str();
    sqlx::query("UPDATE accounts SET daily_streak = ?, last_daily_date = ?, gold = gold + ? WHERE email = ?")
        .bind(new_streak as i64)
        .bind(&today)
        .bind(reward as i64)
        .bind(email)
        .execute(pool)
        .await?;
    let updated = get_daily_state(pool, email).await?;
    Ok(Some((updated, reward)))
}

pub async fn add_quest_progress(pool: &SqlitePool, email: &str, kind: u8, amount: u32) -> Result<shared::DailyState, sqlx::Error> {
    let mut state = get_daily_state(pool, email).await?;
    let idx = kind as usize;
    if idx < 3 && amount > 0 {
        state.quest_progress[idx] = (state.quest_progress[idx] + amount).min(QUEST_TARGETS[idx]);
        let p_json = serde_json::to_string(&state.quest_progress).unwrap_or_else(|_| "[0,0,0]".to_string());
        sqlx::query("UPDATE accounts SET quest_date = ?, quest_progress = ? WHERE email = ?")
            .bind(today_utc_str())
            .bind(p_json)
            .bind(email)
            .execute(pool)
            .await?;
    }
    Ok(state)
}

pub async fn claim_quest_reward(pool: &SqlitePool, email: &str, idx: u8) -> Result<Option<(shared::DailyState, u32)>, sqlx::Error> {
    let i = idx as usize;
    if i >= 3 {
        return Ok(None);
    }
    let mut state = get_daily_state(pool, email).await?;
    if state.quest_claimed[i] || state.quest_progress[i] < QUEST_TARGETS[i] {
        return Ok(None);
    }
    state.quest_claimed[i] = true;
    let reward = QUEST_REWARDS[i];
    let c_json = serde_json::to_string(&state.quest_claimed).unwrap_or_else(|_| "[false,false,false]".to_string());
    sqlx::query("UPDATE accounts SET quest_claimed = ?, gold = gold + ? WHERE email = ?")
        .bind(c_json)
        .bind(reward as i64)
        .bind(email)
        .execute(pool)
        .await?;
    Ok(Some((state, reward)))
}

/// Записує завершений платіж Tebex ідемпотентно. Повертає `true`, якщо транзакція нова.
pub async fn record_tebex_payment(
    pool: &SqlitePool,
    tx_id: &str,
    username: &str,
    account_email: &str,
    package_name: &str,
    gold_granted: u32,
    amount: &str,
    currency: &str,
) -> Result<bool, sqlx::Error> {
    let now = chrono::Utc::now().timestamp();
    let res = sqlx::query(
        "INSERT OR IGNORE INTO tebex_orders (tx_id, username, account_email, package_name, gold_granted, amount, currency, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(tx_id.trim())
    .bind(username.trim())
    .bind(account_email.trim().to_lowercase())
    .bind(package_name.trim())
    .bind(gold_granted as i64)
    .bind(amount.trim())
    .bind(currency.trim())
    .bind(now)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TebexOrderRow {
    pub tx_id: String,
    pub username: String,
    pub account_email: String,
    pub package_name: String,
    pub gold_granted: i64,
    pub amount: String,
    pub currency: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrencyRevenue {
    pub currency: String,
    pub total: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TebexRevenueSummary {
    pub total_orders: i64,
    pub total_gold: i64,
    pub today_orders: i64,
    pub revenue_by_currency: Vec<CurrencyRevenue>,
    pub today_revenue_by_currency: Vec<CurrencyRevenue>,
    pub orders: Vec<TebexOrderRow>,
}

pub async fn get_tebex_revenue(pool: &SqlitePool, limit: i64) -> Result<TebexRevenueSummary, sqlx::Error> {
    let all_rows = sqlx::query(
        "SELECT tx_id, username, account_email, COALESCE(package_name, '') as package_name, gold_granted, amount, currency, created_at FROM tebex_orders ORDER BY created_at DESC"
    )
    .fetch_all(pool)
    .await?;

    let today_start = chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|dt| dt.and_utc().timestamp())
        .unwrap_or(0);

    let mut total_orders: i64 = 0;
    let mut total_gold: i64 = 0;
    let mut today_orders: i64 = 0;
    let mut tot_by_cur: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    let mut day_by_cur: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    let mut orders = Vec::new();

    for r in all_rows {
        let tx_id: String = r.get("tx_id");
        let username: String = r.get("username");
        let account_email: String = r.get("account_email");
        let package_name: String = r.get("package_name");
        let gold_granted: i64 = r.get("gold_granted");
        let amount: String = r.get("amount");
        let currency: String = r.get("currency");
        let created_at: i64 = r.get("created_at");

        let amt_num: f64 = amount.trim().parse().unwrap_or(0.0);
        let cur_key = if currency.trim().is_empty() { "USD".to_string() } else { currency.trim().to_uppercase() };

        total_orders += 1;
        total_gold += gold_granted;
        *tot_by_cur.entry(cur_key.clone()).or_insert(0.0) += amt_num;
        if created_at >= today_start {
            today_orders += 1;
            *day_by_cur.entry(cur_key).or_insert(0.0) += amt_num;
        }

        if (orders.len() as i64) < limit {
            orders.push(TebexOrderRow {
                tx_id,
                username,
                account_email,
                package_name,
                gold_granted,
                amount,
                currency,
                created_at,
            });
        }
    }

    Ok(TebexRevenueSummary {
        total_orders,
        total_gold,
        today_orders,
        revenue_by_currency: tot_by_cur.into_iter().map(|(currency, total)| CurrencyRevenue { currency, total }).collect(),
        today_revenue_by_currency: day_by_cur.into_iter().map(|(currency, total)| CurrencyRevenue { currency, total }).collect(),
        orders,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicWorldStats {
    pub total_accounts: i64,
    pub total_houses: i64,
    pub total_fish: i64,
    pub market_offers: i64,
}

pub async fn get_public_world_stats(pool: &SqlitePool) -> Result<PublicWorldStats, sqlx::Error> {
    let acc_row = sqlx::query(
        "SELECT COUNT(*) as cnt, COALESCE(SUM(houses), 0) as houses, COALESCE(SUM(fish), 0) as fish FROM accounts"
    )
    .fetch_one(pool)
    .await?;
    let market_offers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM market_offers")
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    Ok(PublicWorldStats {
        total_accounts: acc_row.get("cnt"),
        total_houses: acc_row.get("houses"),
        total_fish: acc_row.get("fish"),
        market_offers,
    })
}
