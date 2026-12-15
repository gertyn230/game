//! Сервер Pixel Village: игроки, общий мир, рынок, рейтинги + страница «кто онлайн».
mod db;

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use shared::{
    Ban, ClientMsg, DeviceInfo, Mute, Offer, PlayerState, ServerMsg, ITEM_COUNT, MAX_NAME_CHARS, NODE_COUNT_MAX, RESPAWN_SECS, WORLD_SIZE,
};
use tokio::sync::{broadcast, mpsc, Mutex};
use sqlx::{SqlitePool, Row};

const MAX_PLAYERS: usize = 200;
const MAX_OFFERS: usize = 300;

// Admin API request structures
#[derive(serde::Deserialize)]
struct BanRequest {
    player: String,
    reason: Option<String>,
    hours: Option<i64>,
    admin: Option<String>,
}

#[derive(serde::Deserialize)]
struct UnbanRequest {
    player: String,
}

#[derive(serde::Deserialize)]
struct MuteRequest {
    player: String,
    reason: Option<String>,
    hours: Option<i64>,
    admin: Option<String>,
}

#[derive(serde::Deserialize)]
struct UnmuteRequest {
    player: String,
}

struct Conn {
    state: PlayerState,
    joined: Instant,
    last_move: Instant,
    ip: String,
    tx: mpsc::UnboundedSender<String>,
    score: u32,
    big: f32,
    fish: u32,
    device: Option<DeviceInfo>,
    account_email: Option<String>,
    account_gold: u32,
    last_quest_at: Option<Instant>,
    last_save_at: Option<Instant>,
}

#[derive(Clone, serde::Serialize)]
#[serde(tag = "type")]
enum DiscordEvent {
    Chat { sender: String, role: String, text: String },
    Report { reporter: String, target: String, reason: String },
    Ticket { player: String, ticket_type: String, subject: String },
    RecordFish { player: String, weight: f32 },
    SaleDm { discord_id: String, item: u8, qty: u32, gold: u32 },
    Event { title: String, minutes: u64, active: bool },
}

#[derive(Default)]
struct World {
    players: HashMap<u32, Conn>,
    next_id: u32,
    dead: HashMap<u32, Instant>,
    offers: Vec<Offer>,
    offer_emails: HashMap<u32, String>,
    next_offer: u32,
    bans: Vec<Ban>,
    mutes: Vec<Mute>,
    banned_ips: HashMap<String, String>, // IP -> Reason
    failed_auth_attempts: HashMap<String, (u32, Instant)>, // IP -> (count, last_attempt)
    kicked: HashMap<String, i64>, // Player name -> expires_at unix timestamp
    ticket_rate_limit: HashMap<String, (u32, Instant)>, // IP -> (count, first_attempt)
    promo_rate_limit: HashMap<String, (u32, Instant)>, // IP -> (count, first_attempt)
    auth_rate_limit: HashMap<String, (u32, Instant)>, // IP -> (count, first_attempt) for register/login
    chat_rate_limit: HashMap<String, (u32, Instant)>, // IP -> (count, first_attempt) for chat
    discord_outbox: std::collections::VecDeque<DiscordEvent>,
    record_big_fish: f32,
    active_event: Option<(String, String, Instant, u64)>,
    maintenance: bool,
    maintenance_message: String,
}

fn push_discord_event(w: &mut World, ev: DiscordEvent) {
    if w.discord_outbox.len() >= 100 {
        w.discord_outbox.pop_front();
    }
    w.discord_outbox.push_back(ev);
}

#[derive(Clone)]
struct CachedJwks {
    keys: HashMap<String, (Vec<u8>, Vec<u8>)>,
    fetched_at: Instant,
}

#[derive(Clone)]
struct App {
    world: Arc<Mutex<World>>,
    tx: broadcast::Sender<String>,
    admin_key: Option<String>,
    db: SqlitePool,
    http: reqwest::Client,
    jwks_cache: Arc<Mutex<Option<CachedJwks>>>,
}

#[derive(Clone, Debug)]
struct StaffAuth {
    actor_name: String,
    role: String,
    email: Option<String>,
}

fn get_client_ip(headers: &HeaderMap) -> String {
    headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-real-ip"))
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn enc(m: &ServerMsg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

// Constant-time comparison for admin key
// TODO #103: Use constant-time comparison for all admin key checks
fn constant_time_compare(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut result = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        result |= x ^ y;
    }
    result == 0
}

fn extract_auth_credential(headers: &HeaderMap) -> Option<String> {
    headers
        .get("X-Admin-Key")
        .or_else(|| headers.get("Authorization"))
        .and_then(|h| h.to_str().ok())
        .map(|s| s.strip_prefix("Bearer ").unwrap_or(s).trim().to_string())
        .filter(|s| !s.is_empty())
}

async fn authorize_staff(
    app: &App,
    headers: &HeaderMap,
    client_ip: &str,
    min_role: &str,
) -> Result<StaffAuth, StatusCode> {
    {
        let w = app.world.lock().await;
        if let Some((count, last)) = w.failed_auth_attempts.get(client_ip) {
            if *count >= 5 && last.elapsed().as_secs() < 300 {
                return Err(StatusCode::TOO_MANY_REQUESTS);
            }
        }
    }

    let provided = match extract_auth_credential(headers) {
        Some(k) => k,
        None => {
            record_failed_auth(app, client_ip).await;
            return Err(StatusCode::UNAUTHORIZED);
        }
    };

    // 1. Check master ADMIN_KEY (owner privileges)
    if let Some(admin_key) = &app.admin_key {
        if constant_time_compare(admin_key, &provided) {
            let mut w = app.world.lock().await;
            w.failed_auth_attempts.remove(client_ip);
            return Ok(StaffAuth {
                actor_name: "admin (key)".to_string(),
                role: "owner".to_string(),
                email: None,
            });
        }
    }

    // 2. Check user session token + role in SQLite
    if let Ok(Some(user)) = db::get_session_user(&app.db, &provided).await {
        let mut w = app.world.lock().await;
        w.failed_auth_attempts.remove(client_ip);
        drop(w);

        if db::role_level(&user.role) >= db::role_level(min_role) {
            return Ok(StaffAuth {
                actor_name: format!("{} ({})", user.username, user.role),
                role: user.role,
                email: Some(user.email),
            });
        }
        return Err(StatusCode::FORBIDDEN);
    }

    record_failed_auth(app, client_ip).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    Err(StatusCode::UNAUTHORIZED)
}

async fn verify_firebase_id_token(
    app: &App,
    id_token: &str,
) -> Result<(String, String), String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use rsa::{pkcs1v15::{Signature as RsaSignature, VerifyingKey}, signature::Verifier, BigUint, RsaPublicKey};
    use sha2::Sha256;

    let parts: Vec<&str> = id_token.trim().split('.').collect();
    if parts.len() != 3 {
        return Err("Некоректний формат Google-токена".to_string());
    }

    let header_bytes = URL_SAFE_NO_PAD
        .decode(parts[0])
        .map_err(|_| "Помилка декодування заголовка токена".to_string())?;
    let header_json: serde_json::Value = serde_json::from_slice(&header_bytes)
        .map_err(|_| "Невірний JSON заголовка токена".to_string())?;

    let alg = header_json.get("alg").and_then(|v| v.as_str()).unwrap_or("");
    let kid = header_json.get("kid").and_then(|v| v.as_str()).unwrap_or("");
    if alg != "RS256" || kid.is_empty() {
        return Err("Непідтримуваний алгоритм підпису токена".to_string());
    }

    // Load or refresh Google Firebase JWK public keys
    let keys = {
        let cached = app.jwks_cache.lock().await.clone();
        if let Some(c) = cached.filter(|c| c.fetched_at.elapsed().as_secs() < 3600 && c.keys.contains_key(kid)) {
            c.keys
        } else {
            let resp = app
                .http
                .get("https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount.com")
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| format!("Не вдалося перевірити Google-токен: {}", e))?;

            let jwks: serde_json::Value = resp
                .json()
                .await
                .map_err(|_| "Невірна відповідь сервісу ключів Google".to_string())?;

            let mut map = HashMap::new();
            if let Some(arr) = jwks.get("keys").and_then(|k| k.as_array()) {
                for key in arr {
                    if let (Some(k_id), Some(n_str), Some(e_str)) = (
                        key.get("kid").and_then(|v| v.as_str()),
                        key.get("n").and_then(|v| v.as_str()),
                        key.get("e").and_then(|v| v.as_str()),
                    ) {
                        if let (Ok(n), Ok(e)) = (URL_SAFE_NO_PAD.decode(n_str), URL_SAFE_NO_PAD.decode(e_str)) {
                            map.insert(k_id.to_string(), (n, e));
                        }
                    }
                }
            }

            let mut guard = app.jwks_cache.lock().await;
            *guard = Some(CachedJwks {
                keys: map.clone(),
                fetched_at: Instant::now(),
            });
            map
        }
    };

    let (n_bytes, e_bytes) = keys
        .get(kid)
        .ok_or_else(|| "Публічний ключ Google не знайдено".to_string())?;

    let pub_key = RsaPublicKey::new(
        BigUint::from_bytes_be(n_bytes),
        BigUint::from_bytes_be(e_bytes),
    )
    .map_err(|_| "Некоректний RSA-ключ Google".to_string())?;

    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| "Помилка декодування підпису токена".to_string())?;
    let signature = RsaSignature::try_from(sig_bytes.as_slice())
        .map_err(|_| "Невірний формат підпису токена".to_string())?;

    let signed_msg = format!("{}.{}", parts[0], parts[1]);
    VerifyingKey::<Sha256>::new(pub_key)
        .verify(signed_msg.as_bytes(), &signature)
        .map_err(|_| "Недійсний підпис Google-токена".to_string())?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| "Помилка декодування даних токена".to_string())?;
    let claims: serde_json::Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| "Невірний JSON токена".to_string())?;

    let project_id = std::env::var("FIREBASE_PROJECT_ID")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "pixel-village-3a275".to_string());
    let expected_iss = format!("https://securetoken.google.com/{}", project_id);

    let aud = claims.get("aud").and_then(|v| v.as_str()).unwrap_or("");
    let iss = claims.get("iss").and_then(|v| v.as_str()).unwrap_or("");
    let exp = claims.get("exp").and_then(|v| v.as_i64()).unwrap_or(0);
    let now = chrono::Utc::now().timestamp();

    if aud != project_id || iss != expected_iss || exp <= now {
        return Err("Google-токен прострочений або недійсний".to_string());
    }

    let sub = claims.get("sub").and_then(|v| v.as_str()).unwrap_or("").trim();
    let email = claims.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    if sub.is_empty() || email.is_empty() {
        return Err("У Google-токені відсутній email або UID".to_string());
    }

    Ok((email, sub.to_string()))
}

async fn verify_google_oauth_id_token(
    app: &App,
    id_token: &str,
) -> Result<(String, String, Option<String>), String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use rsa::{pkcs1v15::{Signature as RsaSignature, VerifyingKey}, signature::Verifier, BigUint, RsaPublicKey};
    use sha2::Sha256;

    let parts: Vec<&str> = id_token.trim().split('.').collect();
    if parts.len() != 3 {
        return Err("Некоректний формат Google-токена".to_string());
    }

    let header_bytes = URL_SAFE_NO_PAD
        .decode(parts[0])
        .map_err(|_| "Помилка декодування заголовка токена".to_string())?;
    let header_json: serde_json::Value = serde_json::from_slice(&header_bytes)
        .map_err(|_| "Невірний JSON заголовка токена".to_string())?;

    let alg = header_json.get("alg").and_then(|v| v.as_str()).unwrap_or("");
    let kid = header_json.get("kid").and_then(|v| v.as_str()).unwrap_or("");
    if alg != "RS256" || kid.is_empty() {
        return Err("Непідтримуваний алгоритм підпису токена".to_string());
    }

    let keys = {
        let cached = app.jwks_cache.lock().await.clone();
        if let Some(c) = cached.filter(|c| c.fetched_at.elapsed().as_secs() < 3600 && c.keys.contains_key(kid)) {
            c.keys
        } else {
            let resp = app
                .http
                .get("https://www.googleapis.com/oauth2/v3/certs")
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| format!("Не вдалося перевірити Google-токен: {}", e))?;

            let jwks: serde_json::Value = resp
                .json()
                .await
                .map_err(|_| "Невірна відповідь сервісу ключів Google".to_string())?;

            let mut map = app.jwks_cache.lock().await.as_ref().map(|c| c.keys.clone()).unwrap_or_default();
            if let Some(arr) = jwks.get("keys").and_then(|k| k.as_array()) {
                for key in arr {
                    if let (Some(k_id), Some(n_str), Some(e_str)) = (
                        key.get("kid").and_then(|v| v.as_str()),
                        key.get("n").and_then(|v| v.as_str()),
                        key.get("e").and_then(|v| v.as_str()),
                    ) {
                        if let (Ok(n), Ok(e)) = (URL_SAFE_NO_PAD.decode(n_str), URL_SAFE_NO_PAD.decode(e_str)) {
                            map.insert(k_id.to_string(), (n, e));
                        }
                    }
                }
            }

            let mut guard = app.jwks_cache.lock().await;
            *guard = Some(CachedJwks {
                keys: map.clone(),
                fetched_at: Instant::now(),
            });
            map
        }
    };

    let (n_bytes, e_bytes) = keys
        .get(kid)
        .ok_or_else(|| "Публічний ключ Google не знайдено".to_string())?;

    let pub_key = RsaPublicKey::new(
        BigUint::from_bytes_be(n_bytes),
        BigUint::from_bytes_be(e_bytes),
    )
    .map_err(|_| "Некоректний RSA-ключ Google".to_string())?;

    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| "Помилка декодування підпису токена".to_string())?;
    let signature = RsaSignature::try_from(sig_bytes.as_slice())
        .map_err(|_| "Невірний формат підпису токена".to_string())?;

    let signed_msg = format!("{}.{}", parts[0], parts[1]);
    VerifyingKey::<Sha256>::new(pub_key)
        .verify(signed_msg.as_bytes(), &signature)
        .map_err(|_| "Недійсний підпис Google-токена".to_string())?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| "Помилка декодування даних токена".to_string())?;
    let claims: serde_json::Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| "Невірний JSON токена".to_string())?;

    let aud = claims.get("aud").and_then(|v| v.as_str()).unwrap_or("");
    let iss = claims.get("iss").and_then(|v| v.as_str()).unwrap_or("");
    let exp = claims.get("exp").and_then(|v| v.as_i64()).unwrap_or(0);
    let email_verified = claims.get("email_verified").and_then(|v| v.as_bool()).unwrap_or(false);
    let now = chrono::Utc::now().timestamp();

    let expected_aud = std::env::var("GOOGLE_WEB_CLIENT_ID").unwrap_or_default();
    let aud_ok = if !expected_aud.trim().is_empty() {
        aud == expected_aud.trim()
    } else {
        aud.starts_with("429964932854-") && aud.ends_with(".apps.googleusercontent.com")
    };
    let iss_ok = iss == "https://accounts.google.com" || iss == "accounts.google.com";

    if !aud_ok || !iss_ok || !email_verified || exp <= now {
        return Err("Google-токен прострочений або недійсний".to_string());
    }

    let sub = claims.get("sub").and_then(|v| v.as_str()).unwrap_or("").trim();
    let email = claims.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let name = claims.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if sub.is_empty() || email.is_empty() {
        return Err("У Google-токені відсутній email або UID".to_string());
    }

    Ok((email, sub.to_string(), name))
}

async fn record_failed_auth(app: &App, client_ip: &str) {
    let mut w = app.world.lock().await;
    let entry = w.failed_auth_attempts.entry(client_ip.to_string()).or_insert((0, Instant::now()));
    entry.0 += 1;
    entry.1 = Instant::now();

    // Cleanup old entries (>1 hour)
    w.failed_auth_attempts.retain(|_, (_, time)| time.elapsed().as_secs() < 3600);
}

#[tokio::main]
async fn main() {
    // Ініціалізувати базу даних
    let db = db::init_db().await.expect("Не вдалось підключитись до БД");

    let mut initial_world = World::default();
    if let Ok(Some(v)) = db::get_config(&db, "maintenance_active").await {
        initial_world.maintenance = v == "1" || v.eq_ignore_ascii_case("true");
    }
    initial_world.maintenance_message = db::get_config(&db, "maintenance_message")
        .await
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Сервер на технічному обслуговуванні. Спробуйте пізніше.".to_string());
    if let Ok(bans) = db::load_active_bans(&db).await {
        initial_world.bans = bans;
    }
    if let Ok(mutes) = db::load_active_mutes(&db).await {
        initial_world.mutes = mutes;
    }
    if let Ok(stored_offers) = db::load_market_offers(&db).await {
        let mut max_id = 0u32;
        for so in stored_offers {
            max_id = max_id.max(so.id);
            initial_world.offer_emails.insert(so.id, so.seller_email);
            initial_world.offers.push(Offer {
                id: so.id,
                seller: 0,
                seller_name: so.seller_name,
                item: so.item,
                qty: so.qty,
                price: so.price,
            });
        }
        initial_world.next_offer = max_id;
    }

    let (tx, _) = broadcast::channel::<String>(256);
    let app = App {
        world: Arc::new(Mutex::new(initial_world)),
        tx,
        admin_key: std::env::var("ADMIN_KEY").ok().filter(|k| !k.is_empty()),
        db,
        http: reqwest::Client::new(),
        jwks_cache: Arc::new(Mutex::new(None)),
    };

    // Снимок мира ~15 раз/с, таблицы лидеров каждые ~5 с.
    {
        let app = app.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_millis(66));
            let mut tick = 0u32;
            let mut last_auto_event = Instant::now();
            let mut auto_event_idx = 0usize;
            const AUTO_EVENT_INTERVAL_SECS: u64 = 2700; // 45 хв
            const AUTO_EVENT_DURATION_SECS: u64 = 600;  // 10 хв
            const EVENT_KINDS: [&str; 4] = ["gold_rush", "fishing_fest", "blood_moon", "meteor_shower"];
            loop {
                iv.tick().await;
                tick += 1;
                if app.tx.receiver_count() == 0 {
                    continue;
                }
                let (players, board, event_ended, auto_started) = {
                    let mut w = app.world.lock().await;
                    let players: Vec<PlayerState> = w.players.values().map(|c| c.state.clone()).collect();
                    let board = if tick.is_multiple_of(75) {
                        let now = chrono::Utc::now().timestamp();
                        w.bans.retain(|b| b.expires_at.is_none() || b.expires_at.unwrap() > now);
                        w.mutes.retain(|m| m.expires_at.is_none() || m.expires_at.unwrap() > now);
                        // TODO #100: Broadcast ServerMsg::Respawn when nodes are pruned from w.dead
                        w.dead.retain(|_, t| t.elapsed().as_secs() < RESPAWN_SECS as u64);
                        let mut sc: Vec<(String, u32)> = w.players.values().map(|c| (c.state.name.clone(), c.score)).collect();
                        sc.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                        sc.truncate(10);
                        let mut fi: Vec<(String, f32, u32)> =
                            w.players.values().filter(|c| c.big > 0.0).map(|c| (c.state.name.clone(), c.big, c.fish)).collect();
                        fi.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
                        fi.truncate(5);
                        Some(ServerMsg::Board { score: sc, fishers: fi })
                    } else {
                        None
                    };
                    let event_ended = if let Some((_, title, started, dur)) = &w.active_event {
                        if started.elapsed().as_secs() >= *dur {
                            let t = title.clone();
                            w.active_event = None;
                            last_auto_event = Instant::now();
                            Some(t)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let auto_started = if w.active_event.is_none()
                        && !w.players.is_empty()
                        && last_auto_event.elapsed().as_secs() >= AUTO_EVENT_INTERVAL_SECS
                        && is_weekend_or_holiday()
                    {
                        let kind = EVENT_KINDS[auto_event_idx % EVENT_KINDS.len()];
                        auto_event_idx = auto_event_idx.wrapping_add(1);
                        last_auto_event = Instant::now();
                        if let Some(title) = event_title_for_kind(kind) {
                            w.active_event = Some((kind.to_string(), title.to_string(), Instant::now(), AUTO_EVENT_DURATION_SECS));
                            if kind == "meteor_shower" {
                                w.dead.clear();
                            }
                            push_discord_event(&mut w, DiscordEvent::Event {
                                title: title.to_string(),
                                minutes: AUTO_EVENT_DURATION_SECS / 60,
                                active: true,
                            });
                            Some((kind.to_string(), title.to_string()))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    (players, board, event_ended, auto_started)
                };
                let _ = app.tx.send(enc(&ServerMsg::Snapshot { players }));
                if let Some(b) = board {
                    let _ = app.tx.send(enc(&b));
                }
                if let Some(t) = event_ended {
                    let _ = app.tx.send(enc(&ServerMsg::WorldEvent {
                        kind: String::new(),
                        title: String::new(),
                        secs_left: 0,
                    }));
                    let _ = app.tx.send(enc(&ServerMsg::Err {
                        text: format!("⏰ Івент «{}» завершився!", t),
                    }));
                }
                if let Some((kind, title)) = auto_started {
                    if kind == "meteor_shower" {
                        let _ = app.tx.send(enc(&ServerMsg::World { dead: vec![] }));
                    }
                    let _ = app.tx.send(enc(&ServerMsg::WorldEvent {
                        kind,
                        title: title.clone(),
                        secs_left: AUTO_EVENT_DURATION_SECS as u32,
                    }));
                    let _ = app.tx.send(enc(&ServerMsg::Err {
                        text: format!("🎉 ІВЕНТ РОЗПОЧАВСЯ (10 хв): {}!", title),
                    }));
                }
            }
        });
    }

    let router = Router::new()
        .route("/", get(index))
        .route("/admin", get(admin_page))
        .route("/admin.html", get(admin_page))
        .route("/api/players", get(api_players))
        .route("/api/stats/public", get(api_public_stats))
        .route("/api/admin/stats", get(api_admin_stats))
        .route("/api/admin/revenue", get(api_admin_revenue))
        .route("/api/admin/moderation-stats", get(api_admin_moderation_stats))
        .route("/api/admin/ban", post(api_ban))
        .route("/api/admin/unban", post(api_unban))
        .route("/api/admin/mute", post(api_mute))
        .route("/api/admin/unmute", post(api_unmute))
        .route("/api/admin/kick", post(api_kick))
        .route("/api/admin/broadcast", post(api_broadcast))
        .route("/api/admin/bans", get(api_list_bans))
        .route("/api/admin/logs", get(api_admin_logs))
        .route("/api/admin/tickets", get(api_tickets))
        .route("/api/admin/ticket/update", post(api_update_ticket))
        .route("/api/admin/promos", get(api_get_promos))
        .route("/api/admin/promo/create", post(api_create_promo))
        .route("/api/admin/promo/toggle", post(api_toggle_promo))
        .route("/api/admin/promo/delete", post(api_delete_promo))
        .route("/api/updates", get(api_get_updates))
        .route("/api/admin/updates", get(api_admin_get_updates))
        .route("/api/admin/update/create", post(api_create_update))
        .route("/api/admin/update/edit", post(api_edit_update))
        .route("/api/admin/update/delete", post(api_delete_update))
        .route("/api/account/register", post(api_account_register))
        .route("/api/account/login", post(api_account_login))
        .route("/api/account/logout", post(api_account_logout))
        .route("/api/account/me", get(api_account_me))
        .route("/api/admin/accounts", get(api_admin_accounts))
        .route("/api/admin/account/reset-password", post(api_admin_reset_password))
        .route("/api/admin/account/set-role", post(api_admin_set_role))
        .route("/api/account/change-password", post(api_account_change_password))
        .route("/api/account/google", post(api_account_google))
        .route("/api/account/one-time-code", post(api_account_one_time_code))
        .route("/api/account/code-login", post(api_account_code_login))
        .route("/api/account/profile", get(api_account_profile))
        .route("/api/account/tickets", get(api_account_tickets))
        .route("/api/account/delete", post(api_account_delete))
        .route("/api/account/discord-code", post(api_account_discord_code))
        .route("/api/account/discord-unlink", post(api_account_discord_unlink))
        .route("/api/account/discord-status", get(api_account_discord_status))
        .route("/api/promo/redeem", post(api_redeem_promo))
        .route("/api/store/packages", get(api_store_packages))
        .route("/api/store/checkout", post(api_store_checkout))
        .route("/api/tebex/webhook", post(api_tebex_webhook))
        .route("/api/ticket/create", post(api_create_ticket))
        .route("/api/admin/config", get(api_get_config))
        .route("/api/admin/config/set", post(api_set_config))
        .route("/api/event", get(api_get_event))
        .route("/api/admin/event/start", post(api_admin_event_start))
        .route("/api/admin/event/stop", post(api_admin_event_stop))
        .route("/api/maintenance", get(api_maintenance))
        .route("/api/admin/maintenance", get(api_admin_maintenance).post(api_admin_maintenance_set))
        .route("/api/version", get(api_version))
        .route("/api/leaderboard", get(api_leaderboard))
        .route("/api/player/:username", get(api_public_player))
        .route("/api/market", get(api_public_market))
        .route("/api/bot/events", get(api_bot_events))
        .route("/api/bot/chat", post(api_bot_chat))
        .route("/api/bot/link", post(api_bot_link))
        .route("/api/bot/player-roles", get(api_bot_player_roles))
        .route("/ws", get(ws_handler))
        .with_state(app);

    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Pixel Village server: http://{addr}  (WebSocket: /ws)");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("порт занят");
    axum::serve(listener, router).await.expect("сервер упал");
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <meta http-equiv=\"refresh\" content=\"3\"><title>{title}</title>\
         <style>body{{font:16px system-ui;background:#1d1f1b;color:#ece8dc;max-width:720px;margin:24px auto;padding:0 12px}}\
         table{{border-collapse:collapse;width:100%}}td,th{{border-bottom:1px solid #43473e;padding:6px;text-align:left}}</style>\
         </head><body>{body}</body></html>"
    ))
}

async fn admin_page() -> Html<String> {
    if let Ok(content) = tokio::fs::read_to_string("/app/admin.html").await {
        return Html(content);
    }
    if let Ok(content) = tokio::fs::read_to_string("admin.html").await {
        return Html(content);
    }
    if let Ok(content) = tokio::fs::read_to_string("server/admin.html").await {
        return Html(content);
    }
    Html(include_str!("../admin.html").to_string())
}

async fn index(headers: HeaderMap, State(app): State<App>) -> Response {
    if let Some(host) = headers.get("host").and_then(|h| h.to_str().ok()) {
        if host.starts_with("admin.") {
            return admin_page().await.into_response();
        }
    }
    let w = app.world.lock().await;
    let mut names: Vec<String> = w.players.values().map(|c| esc(&c.state.name)).collect();
    names.sort();
    let rows: String = names.iter().map(|n| format!("<li>{n}</li>")).collect();
    page("Pixel Village: онлайн", &format!("<h1>Онлайн: {}</h1><ul>{rows}</ul>", names.len())).into_response()
}

async fn api_version(State(app): State<App>) -> Json<serde_json::Value> {
    let latest = db::get_game_updates(&app.db)
        .await
        .ok()
        .and_then(|mut list| if list.is_empty() { None } else { Some(list.remove(0)) });

    let (date, changes) = if let Some(u) = latest {
        let lines: Vec<String> = u
            .description
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        (u.date, lines)
    } else {
        (
            chrono::Utc::now().format("%Y-%m-%d").to_string(),
            vec!["🚀 Pixel Village".to_string()],
        )
    };

    let (maintenance, maintenance_message) = {
        let w = app.world.lock().await;
        (w.maintenance, w.maintenance_message.clone())
    };

    Json(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "date": date,
        "changes": changes,
        "download": "https://pixel-village.online/#download",
        "maintenance": maintenance,
        "maintenance_message": maintenance_message
    }))
}

async fn api_ban(State(app): State<App>, headers: HeaderMap, Json(req): Json<BanRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let player_name = req.player;
    let reason = req.reason.unwrap_or_else(|| "Порушення правил".to_string());
    let duration_hours = req.hours;
    let banned_by = req.admin.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| staff.actor_name.clone());

    let now = chrono::Utc::now().timestamp();
    let expires_at = duration_hours.map(|h| {
        let h = h.clamp(1, 87600);
        now + h.saturating_mul(3600)
    });

    // Знайти email акаунту (спочатку серед онлайн гравців, потім у БД)
    let online_email = {
        let w = app.world.lock().await;
        w.players
            .values()
            .find(|c| c.state.name == player_name)
            .and_then(|c| c.account_email.clone())
    };
    let account_email = match online_email {
        Some(e) => Some(e),
        None => db::find_email_by_username(&app.db, &player_name).await,
    };

    let ban = Ban {
        player_name: player_name.clone(),
        reason: reason.clone(),
        banned_at: now,
        expires_at,
        banned_by: banned_by.clone(),
        account_email: account_email.clone(),
    };

    {
        let mut w = app.world.lock().await;

        // Видалити старий бан якщо є (по ніку або email)
        w.bans.retain(|b| {
            b.player_name != player_name
                && !(account_email.is_some() && b.account_email.as_deref() == account_email.as_deref())
        });
        w.bans.push(ban.clone());

        // Відключити гравця якщо він онлайн (по ніку або email) та заблокувати його IP
        let pids: Vec<(u32, String)> = w
            .players
            .iter()
            .filter(|(_, c)| {
                c.state.name == player_name
                    || (account_email.is_some() && c.account_email.as_deref() == account_email.as_deref())
            })
            .map(|(id, c)| (*id, c.ip.clone()))
            .collect();
        for (pid, ip) in pids {
            if !ip.is_empty() && ip != "127.0.0.1" {
                w.banned_ips.insert(ip, reason.clone());
            }
            if let Some(c) = w.players.get(&pid) {
                let msg = format!("Ви заблоковані: {}. Забанив: {}", reason, banned_by);
                reply(c, &ServerMsg::Err { text: msg });
            }
            w.players.remove(&pid);
        }
    }

    let _ = db::record_ban(&app.db, &ban).await;
    let _ = db::add_log(&app.db, &staff.actor_name, &format!("Бан гравця {}: {}", player_name, reason)).await;

    Json(serde_json::json!({
        "success": true,
        "ban": ban,
        "message": format!("Гравець {} заблокований", player_name)
    })).into_response()
}

async fn api_unban(State(app): State<App>, headers: HeaderMap, Json(req): Json<UnbanRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let player_name = req.player;

    let removed = {
        let mut w = app.world.lock().await;
        let before = w.bans.len();
        let needle_lc = player_name.trim().to_lowercase();
        w.bans.retain(|b| {
            b.player_name != player_name
                && b.account_email.as_deref().map(|e| e.to_lowercase() != needle_lc).unwrap_or(true)
        });
        before != w.bans.len()
    };

    let _ = db::deactivate_ban(&app.db, &player_name, &staff.actor_name).await;
    if removed {
        let _ = db::add_log(&app.db, &staff.actor_name, &format!("Розбан гравця {}", player_name)).await;
    }

    Json(serde_json::json!({
        "success": removed,
        "message": if removed {
            format!("Гравець {} розблокований", player_name)
        } else {
            format!("Гравець {} не знайдений у списку банів", player_name)
        }
    })).into_response()
}

async fn api_mute(State(app): State<App>, headers: HeaderMap, Json(req): Json<MuteRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let player_name = req.player;
    let reason = req.reason.unwrap_or_else(|| "Порушення правил спілкування".to_string());
    let duration_hours = req.hours;
    let muted_by = req.admin.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| staff.actor_name.clone());

    let now = chrono::Utc::now().timestamp();
    let expires_at = duration_hours.map(|h| {
        let h = h.clamp(1, 87600);
        now + h.saturating_mul(3600)
    });

    let mut account_email = {
        let w = app.world.lock().await;
        w.players
            .iter()
            .find(|(_, c)| c.state.name == player_name)
            .and_then(|(_, c)| c.account_email.clone())
    };
    if account_email.is_none() {
        account_email = db::find_email_by_username(&app.db, &player_name).await;
    }

    let mute = Mute {
        player_name: player_name.clone(),
        account_email: account_email.clone(),
        reason: reason.clone(),
        muted_at: now,
        expires_at,
        muted_by: muted_by.clone(),
    };

    {
        let mut w = app.world.lock().await;

        // Видалити старий мут якщо є
        w.mutes.retain(|m| {
            if m.player_name == player_name {
                return false;
            }
            if let (Some(a), Some(ma)) = (&account_email, &m.account_email) {
                if !ma.is_empty() && ma.eq_ignore_ascii_case(a) {
                    return false;
                }
            }
            true
        });
        w.mutes.push(mute.clone());

        // Повідомити гравця якщо він онлайн
        for (_, c) in w.players.iter() {
            let match_name = c.state.name == player_name;
            let match_email = match (&account_email, &c.account_email) {
                (Some(a), Some(ce)) => ce.eq_ignore_ascii_case(a),
                _ => false,
            };
            if match_name || match_email {
                let msg = format!("Вам видано мут: {}. Видав: {}", reason, muted_by);
                reply(c, &ServerMsg::Err { text: msg });
            }
        }
    }

    let _ = db::record_mute(&app.db, &mute).await;
    let _ = db::add_log(&app.db, &staff.actor_name, &format!("Мут гравця {}: {}", player_name, reason)).await;

    Json(serde_json::json!({
        "success": true,
        "mute": mute,
        "message": format!("Гравцю {} видано мут", player_name)
    })).into_response()
}

async fn api_unmute(State(app): State<App>, headers: HeaderMap, Json(req): Json<UnmuteRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let player_name = req.player;
    let mut account_email = {
        let w = app.world.lock().await;
        w.players
            .iter()
            .find(|(_, c)| c.state.name == player_name)
            .and_then(|(_, c)| c.account_email.clone())
    };
    if account_email.is_none() {
        account_email = db::find_email_by_username(&app.db, &player_name).await;
    }

    let removed = {
        let mut w = app.world.lock().await;
        let before = w.mutes.len();
        w.mutes.retain(|m| {
            if m.player_name == player_name {
                return false;
            }
            if let (Some(a), Some(ma)) = (&account_email, &m.account_email) {
                if !ma.is_empty() && ma.eq_ignore_ascii_case(a) {
                    return false;
                }
            }
            true
        });
        before != w.mutes.len()
    };

    let _ = db::deactivate_mute(&app.db, &player_name, &staff.actor_name).await;
    if let Some(email) = account_email.as_deref() {
        let _ = db::deactivate_mute(&app.db, email, &staff.actor_name).await;
    }
    if removed {
        let _ = db::add_log(&app.db, &staff.actor_name, &format!("Знято мут з гравця {}", player_name)).await;
    }

    Json(serde_json::json!({
        "success": removed,
        "message": if removed {
            format!("З гравця {} знято мут", player_name)
        } else {
            format!("Гравець {} не знайдений у списку мутів", player_name)
        }
    })).into_response()
}

async fn api_list_bans(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "moderator").await {
        return status.into_response();
    }

    let w = app.world.lock().await;
    let now = chrono::Utc::now().timestamp();

    // Видалити прострочені бани та мути
    let active_bans: Vec<&Ban> = w.bans.iter()
        .filter(|b| b.expires_at.is_none() || b.expires_at.unwrap() > now)
        .collect();

    let active_mutes: Vec<&Mute> = w.mutes.iter()
        .filter(|m| m.expires_at.is_none() || m.expires_at.unwrap() > now)
        .collect();

    Json(serde_json::json!({
        "bans": active_bans,
        "mutes": active_mutes,
        "total_bans": active_bans.len(),
        "total_mutes": active_mutes.len(),
    })).into_response()
}

// Public online players list - coordinates hidden to prevent wallhack/stalking
async fn api_players(State(app): State<App>) -> Json<serde_json::Value> {
    let w = app.world.lock().await;
    let players: Vec<serde_json::Value> = w.players.values().map(|c| {
        serde_json::json!({
            "id": c.state.id,
            "name": c.state.name,
            "face": c.state.face,
            "moving": c.state.moving,
            "status": "online"
        })
    }).collect();
    Json(serde_json::json!({ "count": players.len(), "players": players }))
}

async fn api_admin_moderation_stats(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    match db::get_moderation_stats(&app.db).await {
        Ok(stats) => Json(serde_json::json!({
            "success": true,
            "viewer_role": staff.role,
            "stats": stats
        })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

async fn api_admin_stats(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let w = app.world.lock().await;
    let mut os_stats: HashMap<String, usize> = HashMap::new();
    let mut version_stats: HashMap<String, usize> = HashMap::new();
    let mut arch_stats: HashMap<String, usize> = HashMap::new();

    let players: Vec<serde_json::Value> = w.players.values().map(|c| {
        if let Some(dev) = &c.device {
            *os_stats.entry(dev.os.clone()).or_insert(0) += 1;
            *version_stats.entry(dev.version.clone()).or_insert(0) += 1;
            *arch_stats.entry(dev.arch.clone()).or_insert(0) += 1;
        }

        serde_json::json!({
            "id": c.state.id,
            "name": c.state.name,
            "position": {"x": c.state.x, "y": c.state.y},
            "score": c.score,
            "big_fish": c.big,
            "fish_count": c.fish,
            "online_seconds": c.joined.elapsed().as_secs(),
            "device": c.device.as_ref().map(|d| serde_json::json!({
                "os": d.os,
                "version": d.version,
                "arch": d.arch,
            }))
        })
    }).collect();

    // Активні бани та мути
    let now = chrono::Utc::now().timestamp();
    let active_bans: Vec<serde_json::Value> = w.bans.iter()
        .filter(|b| b.expires_at.is_none() || b.expires_at.unwrap() > now)
        .map(|b| serde_json::json!({
            "player_name": b.player_name,
            "reason": b.reason,
            "banned_by": b.banned_by,
            "banned_at": b.banned_at,
            "expires_at": b.expires_at,
        }))
        .collect();

    let active_mutes: Vec<serde_json::Value> = w.mutes.iter()
        .filter(|m| m.expires_at.is_none() || m.expires_at.unwrap() > now)
        .map(|m| serde_json::json!({
            "player_name": m.player_name,
            "reason": m.reason,
            "muted_by": m.muted_by,
            "muted_at": m.muted_at,
            "expires_at": m.expires_at,
        }))
        .collect();

    // Торгові пропозиції
    let offers: Vec<serde_json::Value> = w.offers.iter()
        .map(|o| serde_json::json!({
            "id": o.id,
            "seller_name": o.seller_name,
            "item": o.item,
            "qty": o.qty,
            "price": o.price,
        }))
        .collect();

    Json(serde_json::json!({
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "auth": {
            "actor": staff.actor_name,
            "role": staff.role,
            "email": staff.email,
        },
        "players": {
            "online": players.len(),
            "list": players,
        },
        "market": {
            "offers_count": w.offers.len(),
            "offers": offers,
        },
        "moderation": {
            "active_bans": active_bans.len(),
            "bans": active_bans,
            "active_mutes": active_mutes.len(),
            "mutes": active_mutes,
        },
        "stats": {
            "by_os": os_stats,
            "by_version": version_stats,
            "by_arch": arch_stats,
        }
    })).into_response()
}

async fn ws_handler(ws: WebSocketUpgrade, headers: HeaderMap, State(app): State<App>) -> impl IntoResponse {
    let client_ip = get_client_ip(&headers);
    ws.max_message_size(262144).on_upgrade(move |socket| client_loop(socket, app, client_ip))
}

fn clean_name(raw: &str) -> Option<String> {
    let s: String = raw.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

async fn client_loop(socket: WebSocket, app: App, client_ip: String) {
    let (mut sink, mut stream) = socket.split();

    // Check if IP is banned
    {
        let w = app.world.lock().await;
        if let Some(reason) = w.banned_ips.get(&client_ip) {
            let msg = format!("Ваша IP-адреса заблокована: {}", reason);
            let _ = sink.send(Message::Text(enc(&ServerMsg::Err { text: msg }))).await;
            return;
        }
    }

    let mut rx = app.tx.subscribe();
    // TODO #101: Use bounded channel to prevent memory DoS
    let (dtx, mut drx) = mpsc::unbounded_channel::<String>();

    let (id, welcome_pack) = {
        let mut w = app.world.lock().await;
        if w.players.len() >= MAX_PLAYERS {
            return;
        }
        let same_ip_count = w.players.values().filter(|c| c.ip == client_ip).count();
        if same_ip_count >= 5 {
            return;
        }
        w.next_id += 1;
        let id = w.next_id;
        // TODO #13: Don't insert player until Join is received and ban check passes. Reject all messages from unjoined sessions.
        w.players.insert(
            id,
            Conn {
                state: PlayerState {
                    id,
                    name: format!("Игрок{id}"),
                    role: "player".to_string(),
                    x: 20.5,
                    y: 20.5,
                    face: 0,
                    moving: false,
                    color: (id % 5) as u8,
                    boat: false,
                    coat: false,
                    held: 0,
                },
                joined: Instant::now(),
                last_move: Instant::now(),
                ip: client_ip.clone(),
                tx: dtx,
                score: 0,
                big: 0.0,
                fish: 0,
                device: None,
                account_email: None,
                account_gold: 0,
                last_quest_at: None,
                last_save_at: None,
            },
        );
        let dead: Vec<(u32, u32)> = w
            .dead
            .iter()
            .filter_map(|(i, t)| {
                let e = t.elapsed().as_secs() as u32;
                (e < RESPAWN_SECS).then_some((*i, RESPAWN_SECS - e))
            })
            .collect();
        let mut pack = vec![
            enc(&ServerMsg::Welcome { id, version: env!("CARGO_PKG_VERSION").to_string() }),
            enc(&ServerMsg::World { dead }),
            enc(&ServerMsg::Market { offers: w.offers.clone() }),
        ];
        if let Some((kind, title, started, dur)) = &w.active_event {
            let elapsed = started.elapsed().as_secs();
            if elapsed < *dur {
                pack.push(enc(&ServerMsg::WorldEvent {
                    kind: kind.clone(),
                    title: title.clone(),
                    secs_left: (*dur - elapsed) as u32,
                }));
            }
        }
        (id, pack)
    };

    let mut ok = true;
    for m in welcome_pack {
        if sink.send(Message::Text(m)).await.is_err() {
            ok = false;
            break;
        }
    }
    if ok {
        loop {
            tokio::select! {
                msg = stream.next() => match msg {
                    Some(Ok(Message::Text(t))) => handle_msg(&app, id, &t).await,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                },
                snap = rx.recv() => match snap {
                    Ok(s) => { if sink.send(Message::Text(s)).await.is_err() { break; } }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                },
                direct = drx.recv() => match direct {
                    Some(s) => { if sink.send(Message::Text(s)).await.is_err() { break; } }
                    None => break,
                },
            }
        }
    }

    // Гість вийшов: його ефемерні пропозиції знімаються. Пропозиції авторизованих гравців залишаються в БД.
    let mut w = app.world.lock().await;
    let removed = w.players.remove(&id);
    let before = w.offers.len();
    let w_ref = &mut *w;
    let offer_emails = &w_ref.offer_emails;
    let mut kept_offers = Vec::with_capacity(w_ref.offers.len());
    for o in w_ref.offers.drain(..) {
        if o.seller != id || offer_emails.contains_key(&o.id) {
            kept_offers.push(o);
        }
    }
    w_ref.offers = kept_offers;
    if w_ref.offers.len() != before {
        let _ = app.tx.send(enc(&ServerMsg::Market { offers: w_ref.offers.clone() }));
    }

    if let Some(c) = removed {
        if let Some(email) = c.account_email {
            let pool = app.db.clone();
            tokio::spawn(async move {
                let _ = sqlx::query("UPDATE accounts SET last_x = ?, last_y = ?, score = ?, fish = ? WHERE email = ?")
                    .bind(c.state.x as f64)
                    .bind(c.state.y as f64)
                    .bind(c.score as i64)
                    .bind(c.fish as i64)
                    .bind(&email)
                    .execute(&pool)
                    .await;
            });
        }
    }
}

fn reply(conn: &Conn, m: &ServerMsg) {
    let _ = conn.tx.send(enc(m));
}

fn find_active_ban(w: &World, name: &str, email: Option<&str>) -> Option<Ban> {
    let now = chrono::Utc::now().timestamp();
    let email_lc = email.map(|e| e.trim().to_lowercase());
    w.bans
        .iter()
        .find(|b| {
            let active = b.expires_at.is_none() || b.expires_at.unwrap() > now;
            if !active {
                return false;
            }
            let name_match = !name.is_empty() && b.player_name == name;
            let email_match = match (&email_lc, &b.account_email) {
                (Some(a), Some(be)) => !be.is_empty() && be.eq_ignore_ascii_case(a),
                _ => false,
            };
            name_match || email_match
        })
        .cloned()
}

fn find_active_mute(w: &World, name: &str, email: Option<&str>) -> Option<Mute> {
    let now = chrono::Utc::now().timestamp();
    let email_lc = email.map(|e| e.trim().to_lowercase());
    w.mutes
        .iter()
        .find(|m| {
            let active = m.expires_at.is_none() || m.expires_at.unwrap() > now;
            if !active {
                return false;
            }
            let name_match = !name.is_empty() && m.player_name == name;
            let email_match = match (&email_lc, &m.account_email) {
                (Some(a), Some(me)) => !me.is_empty() && me.eq_ignore_ascii_case(a),
                _ => false,
            };
            name_match || email_match
        })
        .cloned()
}

fn apply_authenticated_account(
    w: &mut World,
    pool: &sqlx::SqlitePool,
    id: u32,
    account: shared::AccountData,
    device_info: Option<DeviceInfo>,
) {
    if let Some(ban) = find_active_ban(w, &account.username, Some(&account.email)) {
        let reason = format!("Акаунт заблоковано: {}. Забанив: {}", ban.reason, ban.banned_by);
        if let Some(c) = w.players.get(&id) {
            reply(c, &ServerMsg::AuthFailed { reason });
        }
        return;
    }
    let email = account.email.clone();
    let mut tx_opt = None;
    for o in w.offers.iter_mut() {
        if let Some(se) = w.offer_emails.get(&o.id) {
            if se.eq_ignore_ascii_case(&email) {
                o.seller = id;
            }
        }
    }
    if let Some(c) = w.players.get_mut(&id) {
        c.account_email = Some(email.clone());
        c.account_gold = account.gold;
        c.state.name = account.username.clone();
        c.state.role = account.role.clone();
        c.score = account.score;
        c.fish = account.fish;
        c.big = account.big_fish;
        c.state.x = account.x;
        c.state.y = account.y;
        c.device = device_info;
        tx_opt = Some(c.tx.clone());
        reply(c, &ServerMsg::AuthSuccess { account });
    }
    if let Some(tx) = tx_opt {
        let pool = pool.clone();
        tokio::spawn(async move {
            if let Ok(gold) = db::claim_pending_gold(&pool, &email).await {
                if gold > 0 {
                    let _ = tx.send(enc(&ServerMsg::Sold { id: 0, gold }));
                }
            }
            if let Ok(state) = db::get_daily_state(&pool, &email).await {
                let _ = tx.send(enc(&ServerMsg::DailyState { state }));
            }
        });
    }
}

async fn handle_msg(app: &App, id: u32, text: &str) {
    let Ok(msg) = serde_json::from_str::<ClientMsg>(text) else { return };
    let mut w = app.world.lock().await;
    if !w.players.contains_key(&id) {
        return;
    }
    match msg {
        ClientMsg::Join { name, device_info } => {
            if w.maintenance {
                let is_staff = w
                    .players
                    .get(&id)
                    .map(|c| db::role_level(&c.state.role) >= db::role_level("moderator"))
                    .unwrap_or(false);
                if !is_staff {
                    let msg = format!("🔧 Технічні роботи: {}", w.maintenance_message);
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::Err { text: msg });
                    }
                    w.players.remove(&id);
                    return;
                }
            }
            if let Some(n) = clean_name(&name) {
                // Перевірка бану (по ніку або прив'язаному email акаунту)
                let now = chrono::Utc::now().timestamp();
                let cur_email = w.players.get(&id).and_then(|c| c.account_email.clone());
                if let Some(ban) = find_active_ban(&w, &n, cur_email.as_deref()) {
                    let reason = format!("Ви заблоковані: {}. Забанив: {}", ban.reason, ban.banned_by);
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::Err { text: reason });
                    }
                    w.players.remove(&id);
                    return;
                }

                // Перевірка кіку (cooldown щоб уникнути миттєвого автоперепідключення)
                if let Some(&expires_at) = w.kicked.get(&n) {
                    if expires_at > now {
                        let remaining = expires_at - now;
                        let reason = format!("Вас було відключено адміністратором. Зачекайте ще {} с.", remaining);
                        if let Some(c) = w.players.get(&id) {
                            reply(c, &ServerMsg::Err { text: reason });
                        }
                        w.players.remove(&id);
                        return;
                    }
                }

                // Перевірка муту
                // TODO #71: Check mute by player identity (IP/session), not by requested name
                let is_muted = w.mutes.iter().any(|m| {
                    m.player_name == n && (m.expires_at.is_none() || m.expires_at.unwrap() > now)
                });

                if let Some(c) = w.players.get_mut(&id) {
                    // Якщо гравець замучений, не дозволяємо змінювати ім'я
                    if !is_muted || c.state.name == format!("Игрок{id}") {
                        c.state.name = n;
                    } else {
                        reply(c, &ServerMsg::Err { text: "У вас мут, не можна змінювати ім'я".to_string() });
                    }
                    c.device = device_info;
                }
            }
        }
        ClientMsg::Move { x, y, face, moving, boat, coat, held } => {
            if x.is_finite() && y.is_finite() {
                if let Some(c) = w.players.get_mut(&id) {
                    let dt = c.last_move.elapsed().as_secs_f32().max(0.01);
                    c.last_move = Instant::now();
                    let target_x = x.clamp(0.0, WORLD_SIZE - 0.001);
                    let target_y = y.clamp(0.0, WORLD_SIZE - 0.001);
                    let dx = target_x - c.state.x;
                    let dy = target_y - c.state.y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    // Normal speed ~5-7 tiles/sec. Allow network lag bursts up to 14.0 * dt + 3.0 tiles
                    let max_allowed = 14.0 * dt + 3.0;
                    if dist <= max_allowed {
                        c.state.x = target_x;
                        c.state.y = target_y;
                    }
                    c.state.face = face.min(3);
                    c.state.moving = moving;
                    c.state.boat = boat;
                    c.state.coat = coat;
                    c.state.held = held.min(3);
                }
            }
        }
        ClientMsg::Dead { idx } => {
            if idx < NODE_COUNT_MAX {
                if w.dead.contains_key(&idx) {
                    return;
                }
                // Check that player is close enough to harvest the node (<= 4.5 tiles)
                if let Some(c) = w.players.get(&id) {
                    let w_size = WORLD_SIZE as u32;
                    let node_x = (idx % w_size) as f32 + 0.5;
                    let node_y = (idx / w_size) as f32 + 0.5;
                    let dx = c.state.x - node_x;
                    let dy = c.state.y - node_y;
                    if (dx * dx + dy * dy) > 20.25 {
                        return; // Too far from node
                    }
                }
                w.dead.insert(idx, Instant::now());
                let _ = app.tx.send(enc(&ServerMsg::Dead { idx, left: RESPAWN_SECS }));
            }
        }
        ClientMsg::Stats { score, big, fish } => {
            let mut new_record = None;
            let prev_record = w.record_big_fish;
            if let Some(c) = w.players.get_mut(&id) {
                c.score = score.min(100_000);
                let clean_big = if big.is_finite() { big.clamp(0.0, 50.0) } else { 0.0 };
                c.big = clean_big;
                c.fish = fish.min(5_000);
                if clean_big >= 12.0 && clean_big > prev_record {
                    new_record = Some((c.state.name.clone(), clean_big));
                }
            }
            if let Some((pname, weight)) = new_record {
                w.record_big_fish = weight;
                push_discord_event(&mut w, DiscordEvent::RecordFish { player: pname, weight });
            }
        }
        ClientMsg::Post { item, qty, price } => {
            if item >= ITEM_COUNT || qty == 0 || qty > 100 || price == 0 || price > 50_000 {
                return;
            }
            let Some(email) = w.players.get(&id).and_then(|c| c.account_email.clone()) else {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Увійдіть в акаунт для торгівлі на ринку!".into() });
                }
                return;
            };
            let email_opt = Some(email.clone());
            // Limit to max 5 concurrent market offers per player
            let player_offers_count = w.offers.iter().filter(|o| {
                o.seller == id || match (&email_opt, w.offer_emails.get(&o.id)) {
                    (Some(e), Some(se)) => e.eq_ignore_ascii_case(se),
                    _ => false,
                }
            }).count();
            if player_offers_count >= 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Максимум 5 активних пропозицій на ринку".into() });
                }
                return;
            }
            if w.offers.len() >= MAX_OFFERS {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Ринок переповнений".into() });
                }
                return;
            }
            let name = w.players.get(&id).map(|c| c.state.name.clone()).unwrap_or_default();
            if let Some(email) = email_opt {
                drop(w);
                match db::insert_market_offer(&app.db, &email, &name, item, qty, price).await {
                    Ok(db_id) => {
                        let mut w = app.world.lock().await;
                        w.next_offer = w.next_offer.max(db_id);
                        let offer = Offer { id: db_id, seller: id, seller_name: name, item, qty, price };
                        w.offer_emails.insert(db_id, email);
                        w.offers.push(offer.clone());
                        if let Some(c) = w.players.get(&id) {
                            reply(c, &ServerMsg::Posted { offer });
                        }
                        let _ = app.tx.send(enc(&ServerMsg::Market { offers: w.offers.clone() }));
                    }
                    Err(_) => {
                        let w = app.world.lock().await;
                        if let Some(c) = w.players.get(&id) {
                            reply(c, &ServerMsg::Err { text: "Помилка збереження лоту на ринку".into() });
                        }
                    }
                }
            } else {
                w.next_offer += 1;
                let offer = Offer { id: w.next_offer, seller: id, seller_name: name, item, qty, price };
                w.offers.push(offer.clone());
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Posted { offer });
                }
                let _ = app.tx.send(enc(&ServerMsg::Market { offers: w.offers.clone() }));
            }
        }
        ClientMsg::Buy { id: oid } => {
            let Some(buyer_email) = w.players.get(&id).and_then(|c| c.account_email.clone()) else {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Увійдіть в акаунт для покупок на ринку!".into() });
                }
                return;
            };
            let Some(pos) = w.offers.iter().position(|o| o.id == oid) else {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Уже продано".into() });
                }
                return;
            };
            let offer_price = w.offers[pos].price;
            let buyer_gold = w.players.get(&id).map(|c| c.account_gold).unwrap_or(0);
            if buyer_gold < offer_price {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Недостатньо золота для покупки!".into() });
                }
                return;
            }
            let seller_email = w.offer_emails.get(&oid).cloned();
            let same_email = seller_email.as_ref().map(|se| buyer_email.eq_ignore_ascii_case(se)).unwrap_or(false);
            if w.offers[pos].seller == id || same_email {
                return;
            }
            let offer = w.offers.remove(pos);
            w.offer_emails.remove(&oid);
            if let Some(c) = w.players.get_mut(&id) {
                c.account_gold = c.account_gold.saturating_sub(offer.price);
                reply(c, &ServerMsg::Bought { offer: offer.clone() });
            }
            {
                let pool = app.db.clone();
                let be = buyer_email.clone();
                let spent = offer.price;
                tokio::spawn(async move {
                    let _ = db::deduct_account_gold(&pool, &be, spent).await;
                });
            }
            let online_seller = w.players.get(&offer.seller).or_else(|| {
                seller_email.as_ref().and_then(|se| {
                    w.players.values().find(|c| {
                        c.account_email.as_ref().map(|ce| ce.eq_ignore_ascii_case(se)).unwrap_or(false)
                    })
                })
            });
            if let Some(s) = online_seller {
                reply(s, &ServerMsg::Sold { id: offer.id, gold: offer.price });
                if let Some(se) = seller_email {
                    let pool = app.db.clone();
                    let world_arc = app.world.clone();
                    let item = offer.item;
                    let qty = offer.qty;
                    let gold = offer.price;
                    tokio::spawn(async move {
                        let _ = db::delete_market_offer(&pool, oid).await;
                        if let Some((did, _)) = db::get_discord_info_by_email(&pool, &se).await {
                            let mut w = world_arc.lock().await;
                            push_discord_event(&mut w, DiscordEvent::SaleDm { discord_id: did, item, qty, gold });
                        }
                    });
                }
            } else if let Some(se) = seller_email {
                let pool = app.db.clone();
                let world_arc = app.world.clone();
                let item = offer.item;
                let qty = offer.qty;
                let gold = offer.price;
                tokio::spawn(async move {
                    let _ = db::delete_market_offer(&pool, oid).await;
                    let _ = db::credit_offline_sale_gold(&pool, &se, gold).await;
                    if let Some((did, _)) = db::get_discord_info_by_email(&pool, &se).await {
                        let mut w = world_arc.lock().await;
                        push_discord_event(&mut w, DiscordEvent::SaleDm { discord_id: did, item, qty, gold });
                    }
                });
            }
            let _ = app.tx.send(enc(&ServerMsg::Market { offers: w.offers.clone() }));
        }
        ClientMsg::Withdraw { id: oid } => {
            let caller_email = w.players.get(&id).and_then(|c| c.account_email.clone());
            let pos = w.offers.iter().position(|o| {
                if o.id != oid {
                    return false;
                }
                if o.seller == id {
                    return true;
                }
                match (&caller_email, w.offer_emails.get(&oid)) {
                    (Some(ce), Some(se)) => ce.eq_ignore_ascii_case(se),
                    _ => false,
                }
            });
            if let Some(pos) = pos {
                let offer = w.offers.remove(pos);
                let persisted = w.offer_emails.remove(&oid).is_some();
                if persisted {
                    let pool = app.db.clone();
                    tokio::spawn(async move {
                        let _ = db::delete_market_offer(&pool, oid).await;
                    });
                }
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Withdrawn { offer });
                }
                let _ = app.tx.send(enc(&ServerMsg::Market { offers: w.offers.clone() }));
            }
        }
        ClientMsg::Register { email, username, password, device_info } => {
            // Rate limit: max 5 register/login attempts per 2 minutes per IP
            let client_ip = w.players.get(&id).map(|c| c.ip.clone()).unwrap_or_default();
            let entry = w.auth_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 120 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::AuthFailed { reason: "Забагато спроб. Зачекайте 2 хвилини".to_string() });
                }
                return;
            }
            drop(w);
            let res = db::register_account(&app.db, &email, &username, &password).await;
            let mut w = app.world.lock().await;
            match res {
                Ok(account) => apply_authenticated_account(&mut w, &app.db, id, account, device_info),
                Err(reason) => {
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::AuthFailed { reason });
                    }
                }
            }
        }
        ClientMsg::Login { email, password, device_info } => {
            // Rate limit: max 5 register/login attempts per 2 minutes per IP
            let client_ip = w.players.get(&id).map(|c| c.ip.clone()).unwrap_or_default();
            let entry = w.auth_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 120 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::AuthFailed { reason: "Забагато спроб. Зачекайте 2 хвилини".to_string() });
                }
                return;
            }
            drop(w);
            let res = db::login_account(&app.db, &email, &password).await;
            let mut w = app.world.lock().await;
            match res {
                Ok(account) => apply_authenticated_account(&mut w, &app.db, id, account, device_info),
                Err(reason) => {
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::AuthFailed { reason });
                    }
                }
            }
        }
        ClientMsg::GoogleLogin { .. } => {
            // Direct WebSocket GoogleLogin without a verified Firebase JWT is disabled to prevent impersonation.
            if let Some(c) = w.players.get(&id) {
                reply(c, &ServerMsg::AuthFailed {
                    reason: "Увійдіть через Google на сайті pixel-village.online/cabinet та використайте 6-значний код".to_string(),
                });
            }
        }
        ClientMsg::CodeLogin { code, device_info } => {
            // Rate limit: max 5 code login attempts per 2 minutes per IP
            let client_ip = w.players.get(&id).map(|c| c.ip.clone()).unwrap_or_default();
            if w.auth_rate_limit.len() > 2000 {
                w.auth_rate_limit.retain(|_, (_, t)| t.elapsed().as_secs() <= 120);
            }
            let entry = w.auth_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 120 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::AuthFailed { reason: "Забагато спроб. Зачекайте 2 хвилини".to_string() });
                }
                return;
            }
            drop(w);
            let res = db::login_with_code(&app.db, &code).await;
            let mut w = app.world.lock().await;
            match res {
                Ok(account) => apply_authenticated_account(&mut w, &app.db, id, account, device_info),
                Err(reason) => {
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::AuthFailed { reason });
                    }
                }
            }
        }
        ClientMsg::GoogleIdTokenLogin { id_token, device_info } => {
            let client_ip = w.players.get(&id).map(|c| c.ip.clone()).unwrap_or_default();
            if w.auth_rate_limit.len() > 2000 {
                w.auth_rate_limit.retain(|_, (_, t)| t.elapsed().as_secs() <= 120);
            }
            let entry = w.auth_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 120 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::AuthFailed { reason: "Забагато спроб. Зачекайте 2 хвилини".to_string() });
                }
                return;
            }
            drop(w);
            let verified = match verify_google_oauth_id_token(&app, &id_token).await {
                Ok(res) => Ok(res),
                Err(_) => verify_firebase_id_token(&app, &id_token).await.map(|(e, s)| (e, s, None)),
            };
            let res = match verified {
                Ok((email, sub, name_opt)) => {
                    let username = name_opt.unwrap_or_else(|| email.split('@').next().unwrap_or("Player").to_string());
                    db::google_login_account(&app.db, &email, &username, &sub).await
                }
                Err(reason) => Err(reason),
            };
            let mut w = app.world.lock().await;
            match res {
                Ok(account) => apply_authenticated_account(&mut w, &app.db, id, account, device_info),
                Err(reason) => {
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::AuthFailed { reason });
                    }
                }
            }
        }
        ClientMsg::SaveAccount { gold, score, fish, big_fish, inventory, tools, houses, x, y } => {
            let email_opt = w.players.get(&id).and_then(|c| c.account_email.clone());
            if let Some(email) = email_opt {
                if let Some(prev) = w.players.get(&id).and_then(|c| c.last_save_at) {
                    if prev.elapsed().as_secs() < 2 {
                        return;
                    }
                }
                let clean_score = score.min(100_000);
                let clean_big = if big_fish.is_finite() { big_fish.clamp(0.0, 50.0) } else { 0.0 };
                let clean_fish = fish.min(5_000);
                let clean_houses = houses.min(500);
                let clean_x = if x.is_finite() { x.clamp(0.0, WORLD_SIZE) } else { 20.5 };
                let clean_y = if y.is_finite() { y.clamp(0.0, WORLD_SIZE) } else { 20.5 };
                let clean_inv: Vec<u32> = inventory.into_iter().take(32).map(|v| v.min(9_999)).collect();
                let clean_tools: Vec<i32> = tools.into_iter().take(20).map(|v| v.clamp(-1, 500)).collect();
                let clean_gold = if let Some(c) = w.players.get_mut(&id) {
                    c.last_save_at = Some(Instant::now());
                    c.score = clean_score;
                    c.big = clean_big;
                    c.fish = clean_fish;
                    let capped = gold.min(c.account_gold.saturating_add(1_500));
                    c.account_gold = capped;
                    capped
                } else {
                    return;
                };
                let db_pool = app.db.clone();
                tokio::spawn(async move {
                    let _ = db::save_account_data(
                        &db_pool,
                        &email,
                        clean_gold,
                        clean_score,
                        clean_fish,
                        clean_big,
                        &clean_inv,
                        &clean_tools,
                        clean_houses,
                        clean_x,
                        clean_y,
                    ).await;
                });
            }
        }
        ClientMsg::ChangePassword { old_password, new_password } => {
            let email_opt = w.players.get(&id).and_then(|c| c.account_email.clone());
            if let Some(email) = email_opt {
                drop(w);
                let res = db::change_account_password(&app.db, &email, &old_password, &new_password).await;
                let w = app.world.lock().await;
                match res {
                    Ok(()) => {
                        if let Some(c) = w.players.get(&id) {
                            reply(c, &ServerMsg::PasswordChanged);
                        }
                    }
                    Err(reason) => {
                        if let Some(c) = w.players.get(&id) {
                            reply(c, &ServerMsg::AuthFailed { reason });
                        }
                    }
                }
            } else {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::AuthFailed { reason: "Спочатку увійдіть в акаунт".to_string() });
                }
            }
        }
        ClientMsg::Report { target, reason } => {
            let Some(c) = w.players.get(&id) else { return };
            let client_ip = c.ip.clone();
            let reporter_name = c.state.name.clone();
            let reporter_email = c.account_email.clone().unwrap_or_default();

            // Rate limit: max 3 reports per 5 minutes per IP
            let entry = w.ticket_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 300 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 3 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Забагато скарг. Зачекайте кілька хвилин.".to_string() });
                }
                return;
            }
            drop(w);

            let clean_target: String = target.trim().chars().take(32).collect();
            let clean_reason: String = reason.trim().chars().take(300).collect();
            if clean_target.is_empty() || clean_reason.is_empty() {
                return;
            }

            let subject = format!("Скарга на {}", clean_target);
            let body = format!("Гравець {} поскаржився з гри на {}: {}", reporter_name, clean_target, clean_reason);
            let _ = db::create_ticket(&app.db, &reporter_name, &reporter_email, "скарга", &subject, &body).await;
            let _ = db::add_log(&app.db, &reporter_name, &format!("Репорт з гри на {}: {}", clean_target, clean_reason)).await;

            let mut w = app.world.lock().await;
            push_discord_event(&mut w, DiscordEvent::Report {
                reporter: reporter_name,
                target: clean_target.clone(),
                reason: clean_reason,
            });
            if let Some(c) = w.players.get(&id) {
                reply(c, &ServerMsg::Err { text: format!("✅ Скаргу на {} надіслано модераторам!", clean_target) });
            }
        }
        ClientMsg::Chat { text } => {
            let Some(c) = w.players.get(&id) else { return };
            if c.state.name.is_empty() {
                return;
            }
            let sender_name = c.state.name.clone();
            let sender_role = c.state.role.clone();
            let sender_email = c.account_email.clone();
            let client_ip = c.ip.clone();

            if let Some(m) = find_active_mute(&w, &sender_name, sender_email.as_deref()) {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: format!("🔇 Ви в муті: {}. Видав: {}", m.reason, m.muted_by) });
                }
                return;
            }

            let entry = w.chat_rate_limit.entry(client_ip).or_insert((0, Instant::now()));
            if entry.1.elapsed().as_secs() > 5 {
                entry.0 = 0;
                entry.1 = Instant::now();
            }
            entry.0 += 1;
            if entry.0 > 5 {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Занадто часто! Зачекайте кілька секунд.".to_string() });
                }
                return;
            }

            let clean: String = text
                .trim()
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .take(160)
                .collect();
            let clean = clean.trim().to_string();
            if clean.is_empty() {
                return;
            }

            if clean == "/online" {
                let names: Vec<String> = w.players.values().map(|p| p.state.name.clone()).filter(|n| !n.is_empty()).collect();
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: format!("Онлайн ({}): {}", names.len(), names.join(", ")) });
                }
                return;
            }

            if let Some(rest) = clean.strip_prefix("/w ").or_else(|| clean.strip_prefix("/whisper ")).or_else(|| clean.strip_prefix("/msg ")) {
                let mut parts = rest.trim().splitn(2, ' ');
                let target_arg = parts.next().unwrap_or("").trim();
                let msg_body = parts.next().unwrap_or("").trim();
                if target_arg.is_empty() || msg_body.is_empty() {
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &ServerMsg::Err { text: "Використання: /w <нік> <повідомлення>".to_string() });
                    }
                    return;
                }
                if let Some((_, target_conn)) = w.players.iter().find(|(_, p)| p.state.name.eq_ignore_ascii_case(target_arg)) {
                    let to_name = target_conn.state.name.clone();
                    let w_msg = ServerMsg::Whisper {
                        from: sender_name.clone(),
                        to: to_name,
                        text: msg_body.to_string(),
                    };
                    reply(target_conn, &w_msg);
                    if let Some(c) = w.players.get(&id) {
                        reply(c, &w_msg);
                    }
                } else if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: format!("Гравець '{}' не в мережі", target_arg) });
                }
                return;
            }

            let _ = app.tx.send(enc(&ServerMsg::Chat {
                sender: sender_name.clone(),
                role: sender_role.clone(),
                text: clean.clone(),
            }));
            push_discord_event(&mut w, DiscordEvent::Chat {
                sender: sender_name,
                role: sender_role,
                text: clean,
            });
        }
        ClientMsg::Whisper { target, text } => {
            let Some(c) = w.players.get(&id) else { return };
            let sender_name = c.state.name.clone();
            let sender_email = c.account_email.clone();
            if sender_name.is_empty() {
                return;
            }
            if let Some(m) = find_active_mute(&w, &sender_name, sender_email.as_deref()) {
                reply(c, &ServerMsg::Err { text: format!("🔇 Ви в муті: {}. Видав: {}", m.reason, m.muted_by) });
                return;
            }
            let clean: String = text.trim().chars().map(|ch| if ch.is_control() { ' ' } else { ch }).take(160).collect();
            let clean = clean.trim().to_string();
            if clean.is_empty() {
                return;
            }
            if let Some((_, target_conn)) = w.players.iter().find(|(_, p)| p.state.name.eq_ignore_ascii_case(target.trim())) {
                let w_msg = ServerMsg::Whisper {
                    from: sender_name,
                    to: target_conn.state.name.clone(),
                    text: clean,
                };
                reply(target_conn, &w_msg);
                if let Some(c) = w.players.get(&id) {
                    reply(c, &w_msg);
                }
            } else if let Some(c) = w.players.get(&id) {
                reply(c, &ServerMsg::Err { text: format!("Гравець '{}' не в мережі", target.trim()) });
            }
        }
        ClientMsg::ClaimDaily => {
            let Some(email) = w.players.get(&id).and_then(|c| c.account_email.clone()) else {
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::Err { text: "Увійдіть в акаунт для щоденних бонусів!".to_string() });
                }
                return;
            };
            let is_gold_rush = w.active_event.as_ref().map(|e| e.0 == "gold_rush").unwrap_or(false);
            drop(w);
            if let Ok(Some((state, base_gold))) = db::claim_daily_reward(&app.db, &email).await {
                let gold = if is_gold_rush {
                    let _ = db::add_account_gold(&app.db, &email, base_gold).await;
                    base_gold * 2
                } else {
                    base_gold
                };
                let mut w = app.world.lock().await;
                if let Some(c) = w.players.get_mut(&id) {
                    c.account_gold = c.account_gold.saturating_add(gold);
                    reply(c, &ServerMsg::DailyState { state: state.clone() });
                    reply(c, &ServerMsg::RewardGold {
                        gold,
                        reason: format!("🎁 Daily Bonus (Day {}): +{} gold!", state.streak, gold),
                    });
                }
            }
        }
        ClientMsg::QuestProgress { kind, amount } => {
            let Some(c) = w.players.get_mut(&id) else { return };
            let Some(email) = c.account_email.clone() else {
                return;
            };
            if let Some(prev) = c.last_quest_at {
                if prev.elapsed().as_millis() < 500 {
                    return;
                }
            }
            c.last_quest_at = Some(Instant::now());
            let amount = amount.min(5);
            drop(w);
            if let Ok(state) = db::add_quest_progress(&app.db, &email, kind, amount).await {
                let w = app.world.lock().await;
                if let Some(c) = w.players.get(&id) {
                    reply(c, &ServerMsg::DailyState { state });
                }
            }
        }
        ClientMsg::ClaimQuest { idx } => {
            let Some(email) = w.players.get(&id).and_then(|c| c.account_email.clone()) else {
                return;
            };
            let is_gold_rush = w.active_event.as_ref().map(|e| e.0 == "gold_rush").unwrap_or(false);
            drop(w);
            if let Ok(Some((state, base_gold))) = db::claim_quest_reward(&app.db, &email, idx).await {
                let gold = if is_gold_rush {
                    let _ = db::add_account_gold(&app.db, &email, base_gold).await;
                    base_gold * 2
                } else {
                    base_gold
                };
                let mut w = app.world.lock().await;
                if let Some(c) = w.players.get_mut(&id) {
                    c.account_gold = c.account_gold.saturating_add(gold);
                    reply(c, &ServerMsg::DailyState { state });
                    reply(c, &ServerMsg::RewardGold {
                        gold,
                        reason: format!("✅ Quest Completed: +{} gold!", gold),
                    });
                }
            }
        }
    }
}

// ============ Нові API endpoints для адмінки ============

async fn api_admin_logs(State(app): State<App>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "admin").await {
        return status.into_response();
    }

    let limit = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(50);

    match db::get_logs(&app.db, limit).await {
        Ok(logs) => Json(logs).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct TicketCreateReq {
    #[allow(dead_code)]
    key: Option<String>,
    player: String,
    ticket_type: String,
    subject: String,
    message: String,
}

async fn api_create_ticket(State(app): State<App>, headers: HeaderMap, Json(req): Json<TicketCreateReq>) -> Response {
    let client_ip = get_client_ip(&headers);

    // Rate limit: max 3 tickets per 5 minutes per IP
    {
        let mut w = app.world.lock().await;
        let entry = w.ticket_rate_limit.entry(client_ip.clone()).or_insert((0, Instant::now()));
        if entry.1.elapsed().as_secs() > 300 {
            entry.0 = 0;
            entry.1 = Instant::now();
        }
        entry.0 += 1;
        if entry.0 > 3 {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Ви надіслали забагато тікетів. Будь ласка, зачекайте 5 хвилин."
            ).into_response();
        }
    }

    let mut player: String = req.player.trim().chars().take(32).collect();
    let mut email = String::new();
    if let Some(token) = extract_auth_credential(&headers) {
        if let Ok(Some(user)) = db::get_session_user(&app.db, &token).await {
            email = user.email;
            if player.is_empty() {
                player = user.username;
            }
        }
    }

    let ticket_type: String = req.ticket_type.trim().chars().take(32).collect();
    let subject: String = req.subject.trim().chars().take(100).collect();
    let message: String = req.message.trim().chars().take(1500).collect();

    if player.is_empty() || message.is_empty() {
        return (StatusCode::BAD_REQUEST, "Вкажіть нікнейм та текст повідомлення").into_response();
    }

    match db::create_ticket(&app.db, &player, &email, &ticket_type, &subject, &message).await {
        Ok(id) => {
            {
                let mut w = app.world.lock().await;
                push_discord_event(&mut w, DiscordEvent::Ticket {
                    player: player.clone(),
                    ticket_type: ticket_type.clone(),
                    subject: if subject.is_empty() { message.chars().take(80).collect() } else { subject.clone() },
                });
            }
            Json(serde_json::json!({
                "success": true,
                "id": id,
                "status": "created",
                "message": "Тікет успішно надіслано"
            })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct PromoRedeemReq {
    code: String,
}

async fn api_redeem_promo(State(app): State<App>, headers: HeaderMap, Json(req): Json<PromoRedeemReq>) -> Response {
    let client_ip = get_client_ip(&headers);

    // Rate limit: max 6 redemption attempts per minute per IP to prevent brute-force
    {
        let mut w = app.world.lock().await;
        let entry = w.promo_rate_limit.entry(client_ip.clone()).or_insert((0, Instant::now()));
        if entry.1.elapsed().as_secs() > 60 {
            entry.0 = 0;
            entry.1 = Instant::now();
        }
        entry.0 += 1;
        if entry.0 > 6 {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({
                    "success": false,
                    "message": "Забагато спроб введення промокодів. Зачекайте 1 хвилину."
                }))
            ).into_response();
        }
    }

    let Some(token) = extract_auth_credential(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "success": false, "message": "Увійдіть у кабінет для активації промокоду" })),
        ).into_response();
    };
    let Ok(Some(user)) = db::get_session_user(&app.db, &token).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "success": false, "message": "Сесія недійсна. Перезайдіть у кабінет" })),
        ).into_response();
    };

    let code: String = req.code.trim().to_uppercase().chars().take(32).collect();
    if code.is_empty() {
        return Json(serde_json::json!({ "success": false, "message": "Введіть промокод" })).into_response();
    }
    let player: String = user.username;

    match db::redeem_promocode(&app.db, &code, &player).await {
        Ok(db::RedeemResult::Success(reward)) => {
            let _ = db::add_log(&app.db, &player, &format!("Активовано промокод {}: {}", code, reward)).await;

            // If player is currently online, send celebratory in-game announcement
            {
                let w = app.world.lock().await;
                if let Some((_, c)) = w.players.iter().find(|(_, c)| c.state.name == player) {
                    let msg = format!("🎁 Промокод активовано! Отримано: {}", reward);
                    reply(c, &ServerMsg::Err { text: msg });
                }
            }

            Json(serde_json::json!({
                "success": true,
                "reward": reward,
                "message": format!("Промокод активовано! Отримано: {}", reward)
            })).into_response()
        }
        Ok(db::RedeemResult::AlreadyRedeemed) => Json(serde_json::json!({
            "success": false,
            "message": "Ви вже активували цей промокод раніше!"
        })).into_response(),
        Ok(db::RedeemResult::InvalidOrExpired) => Json(serde_json::json!({
            "success": false,
            "message": "Промокод недійсний, вимкнений або вичерпано ліміт"
        })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}

async fn api_tickets(State(app): State<App>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "moderator").await {
        return status.into_response();
    }

    let status = q.get("status").map(|s| s.as_str());

    match db::get_tickets(&app.db, status).await {
        Ok(tickets) => Json(tickets).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct TicketUpdateReq {
    #[serde(default)]
    key: String,
    id: i64,
    status: String,
    #[serde(default)]
    reply: Option<String>,
}

async fn api_update_ticket(State(app): State<App>, headers: HeaderMap, Json(req): Json<TicketUpdateReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let actor = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(staff) => staff.actor_name,
        Err(status) => {
            let admin_key = match &app.admin_key {
                Some(k) => k,
                None => return status.into_response(),
            };
            if !constant_time_compare(admin_key, &req.key) {
                return status.into_response();
            }
            "admin (key)".to_string()
        }
    };

    let reply_trimmed = req.reply.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty());
    let log_msg = if reply_trimmed.is_some() {
        format!("Тікет #{} -> {} (+ відповідь)", req.id, req.status)
    } else {
        format!("Тікет #{} -> {}", req.id, req.status)
    };
    let _ = db::add_log(&app.db, &actor, &log_msg).await;

    match db::update_ticket_status(&app.db, req.id, &req.status, reply_trimmed, Some(&actor)).await {
        Ok(_) => Json(serde_json::json!({"status": "updated"})).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка: {}", e)).into_response()
    }
}

async fn api_get_config(State(app): State<App>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "developer").await {
        return status.into_response();
    }

    let config_key = match q.get("config_key") {
        Some(k) => k,
        None => return (StatusCode::BAD_REQUEST, "Потрібен параметр config_key").into_response()
    };

    match db::get_config(&app.db, config_key).await {
        Ok(Some(value)) => Json(serde_json::json!({"key": config_key, "value": value})).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "Налаштування не знайдено").into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct ConfigSetReq {
    #[serde(default)]
    key: String,
    config_key: String,
    value: String,
}

async fn api_set_config(State(app): State<App>, headers: HeaderMap, Json(req): Json<ConfigSetReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let actor = match authorize_staff(&app, &headers, &client_ip, "developer").await {
        Ok(staff) => staff.actor_name,
        Err(status) => {
            let admin_key = match &app.admin_key {
                Some(k) => k,
                None => return status.into_response(),
            };
            if !constant_time_compare(admin_key, &req.key) {
                return status.into_response();
            }
            "admin (key)".to_string()
        }
    };

    let _ = db::add_log(&app.db, &actor, &format!("Змінено налаштування: {} = {}", req.config_key, req.value)).await;

    match db::set_config(&app.db, &req.config_key, &req.value).await {
        Ok(_) => Json(serde_json::json!({"status": "updated"})).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct KickRequest {
    player: String,
    reason: Option<String>,
    admin: Option<String>,
}

async fn api_kick(State(app): State<App>, headers: HeaderMap, Json(req): Json<KickRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "moderator").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let player_name = req.player;
    let reason = req.reason.unwrap_or_else(|| "Відключено адміністратором".to_string());
    let admin = req.admin.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| staff.actor_name.clone());

    let mut w = app.world.lock().await;
    let now = chrono::Utc::now().timestamp();
    // 60 секунд кік-таймауту (щоб клієнт не міг миттєво автоперепідключитися)
    w.kicked.insert(player_name.clone(), now + 60);

    let player_id = w.players.iter().find(|(_, c)| c.state.name == player_name).map(|(id, _)| *id);

    if let Some(pid) = player_id {
        if let Some(c) = w.players.get(&pid) {
            let msg = format!("Вас відключено адміністратором: {}. Адмін: {}", reason, admin);
            reply(c, &ServerMsg::Err { text: msg });
        }
        w.players.remove(&pid);
        drop(w);
        let _ = db::add_log(&app.db, &admin, &format!("Кік гравця {}: {}", player_name, reason)).await;
        Json(serde_json::json!({
            "success": true,
            "message": format!("Гравця {} відключено на 60 секунд", player_name)
        })).into_response()
    } else {
        drop(w);
        let _ = db::add_log(&app.db, &admin, &format!("Кік гравця {} (таймаут 60с): {}", player_name, reason)).await;
        Json(serde_json::json!({
            "success": true,
            "message": format!("Гравця {} додано до списку відключених на 60 секунд", player_name)
        })).into_response()
    }
}

#[derive(serde::Deserialize)]
struct BroadcastRequest {
    message: String,
    admin: Option<String>,
}

async fn api_broadcast(State(app): State<App>, headers: HeaderMap, Json(req): Json<BroadcastRequest>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let text = req.message.trim().to_string();
    if text.is_empty() {
        return (StatusCode::BAD_REQUEST, "Повідомлення не може бути порожнім").into_response();
    }
    let admin = req.admin.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| staff.actor_name.clone());

    let broadcast_msg = format!("📢 [Оголошення] {}", text);
    let msg_obj = ServerMsg::Err { text: broadcast_msg };
    let json_msg = enc(&msg_obj);

    // Send to broadcast channel
    let _ = app.tx.send(json_msg.clone());

    // Also send directly to each player
    {
        let w = app.world.lock().await;
        for c in w.players.values() {
            let _ = c.tx.send(json_msg.clone());
        }
    }

    let _ = db::add_log(&app.db, &admin, &format!("Оголошення: {}", text)).await;

    Json(serde_json::json!({
        "success": true,
        "message": "Оголошення надіслано всім гравцям"
    })).into_response()
}

async fn api_get_promos(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "admin").await {
        return status.into_response();
    }

    match db::get_promocodes(&app.db).await {
        Ok(promos) => Json(promos).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct PromoCreateReq {
    code: String,
    reward: String,
    limit_uses: i64,
    expires: String,
}

async fn api_create_promo(State(app): State<App>, headers: HeaderMap, Json(req): Json<PromoCreateReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let code: String = req.code.trim().to_uppercase().chars().take(32).collect();
    if code.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "success": false, "message": "Введіть код промокоду" }))).into_response();
    }
    let limit_uses = req.limit_uses.clamp(1, 1_000_000);

    match db::add_promocode(&app.db, &code, &req.reward, limit_uses, &req.expires).await {
        Ok(_) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Створено промокод: {}", code)).await;
            Json(serde_json::json!({ "success": true, "message": "Промокод створено" })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}

#[derive(serde::Deserialize)]
struct PromoActionReq {
    code: String,
}

async fn api_toggle_promo(State(app): State<App>, headers: HeaderMap, Json(req): Json<PromoActionReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    match db::toggle_promocode(&app.db, &req.code).await {
        Ok(new_status) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Статус промокоду {}: {}", req.code, if new_status == 1 { "увімкнено" } else { "вимкнено" })).await;
            Json(serde_json::json!({ "success": true, "active": new_status })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}

async fn api_delete_promo(State(app): State<App>, headers: HeaderMap, Json(req): Json<PromoActionReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    match db::delete_promocode(&app.db, &req.code).await {
        Ok(_) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Видалено промокод: {}", req.code)).await;
            Json(serde_json::json!({ "success": true })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response()
    }
}



async fn api_get_updates(State(app): State<App>) -> Response {
    match db::get_game_updates(&app.db).await {
        Ok(updates) => Json(updates).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

async fn api_admin_get_updates(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "admin").await {
        return status.into_response();
    }
    match db::get_game_updates(&app.db).await {
        Ok(updates) => Json(updates).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct UpdateCreateReq {
    version: String,
    title: String,
    description: String,
    date: String,
    #[serde(default)]
    title_en: Option<String>,
    #[serde(default)]
    description_en: Option<String>,
    #[serde(default)]
    title_ru: Option<String>,
    #[serde(default)]
    description_ru: Option<String>,
}

async fn api_create_update(State(app): State<App>, headers: HeaderMap, Json(req): Json<UpdateCreateReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let ver = req.version.trim();
    let title = req.title.trim();
    let desc = req.description.trim();
    let date = req.date.trim();
    let title_en = req.title_en.as_deref().unwrap_or("").trim();
    let desc_en = req.description_en.as_deref().unwrap_or("").trim();
    let title_ru = req.title_ru.as_deref().unwrap_or("").trim();
    let desc_ru = req.description_ru.as_deref().unwrap_or("").trim();

    if ver.is_empty() || title.is_empty() || desc.is_empty() {
        return (StatusCode::BAD_REQUEST, "Всі поля обов'язкові").into_response();
    }

    match db::create_game_update(&app.db, ver, title, desc, date, title_en, desc_en, title_ru, desc_ru).await {
        Ok(id) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Опубліковано оновлення: {} — {}", ver, title)).await;
            Json(serde_json::json!({ "success": true, "id": id, "message": "Оновлення опубліковано на сайті" })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct UpdateEditReq {
    id: i64,
    version: String,
    title: String,
    description: String,
    date: String,
    #[serde(default)]
    title_en: Option<String>,
    #[serde(default)]
    description_en: Option<String>,
    #[serde(default)]
    title_ru: Option<String>,
    #[serde(default)]
    description_ru: Option<String>,
}

async fn api_edit_update(State(app): State<App>, headers: HeaderMap, Json(req): Json<UpdateEditReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let ver = req.version.trim();
    let title = req.title.trim();
    let desc = req.description.trim();
    let date = req.date.trim();
    let title_en = req.title_en.as_deref().unwrap_or("").trim();
    let desc_en = req.description_en.as_deref().unwrap_or("").trim();
    let title_ru = req.title_ru.as_deref().unwrap_or("").trim();
    let desc_ru = req.description_ru.as_deref().unwrap_or("").trim();

    if ver.is_empty() || title.is_empty() || desc.is_empty() {
        return (StatusCode::BAD_REQUEST, "Всі поля обов'язкові").into_response();
    }

    match db::update_game_update(&app.db, req.id, ver, title, desc, date, title_en, desc_en, title_ru, desc_ru).await {
        Ok(_) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Змінено оновлення #{}: {}", req.id, ver)).await;
            Json(serde_json::json!({ "success": true, "message": "Оновлення збережено" })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct UpdateDeleteReq {
    id: i64,
}

async fn api_delete_update(State(app): State<App>, headers: HeaderMap, Json(req): Json<UpdateDeleteReq>) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    match db::delete_game_update(&app.db, req.id).await {
        Ok(_) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Видалено оновлення сайту #{}", req.id)).await;
            Json(serde_json::json!({ "success": true, "message": "Оновлення видалено" })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

// ============ API акаунтів (Email + Пароль + Ролі) ============

#[derive(serde::Deserialize)]
struct ApiRegisterReq {
    email: String,
    username: String,
    password: String,
}

#[derive(serde::Deserialize)]
struct ApiLoginReq {
    email: String,
    password: String,
}

#[derive(serde::Deserialize)]
struct ApiResetPasswordReq {
    email: String,
    new_password: String,
}

#[derive(serde::Deserialize)]
struct ApiSetRoleReq {
    email: String,
    role: String,
}

async fn check_auth_rate_limit(app: &App, client_ip: &str) -> bool {
    let mut w = app.world.lock().await;
    if w.auth_rate_limit.len() > 2000 {
        w.auth_rate_limit.retain(|_, (_, t)| t.elapsed().as_secs() <= 120);
    }
    let entry = w.auth_rate_limit.entry(client_ip.to_string()).or_insert((0, Instant::now()));
    if entry.1.elapsed().as_secs() > 120 {
        entry.0 = 0;
        entry.1 = Instant::now();
    }
    entry.0 += 1;
    entry.0 <= 5
}

async fn api_account_register(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiRegisterReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if !check_auth_rate_limit(&app, &client_ip).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "success": false, "error": "Забагато спроб. Зачекайте 2 хвилини" })),
        ).into_response();
    }
    match db::register_account(&app.db, &payload.email, &payload.username, &payload.password).await {
        Ok(acc) => {
            let session_token = db::create_session(&app.db, &acc.email).await.unwrap_or_default();
            Json(serde_json::json!({ "success": true, "account": acc, "session_token": session_token })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

async fn api_account_login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiLoginReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if !check_auth_rate_limit(&app, &client_ip).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "success": false, "error": "Забагато спроб. Зачекайте 2 хвилини" })),
        ).into_response();
    }
    match db::login_account(&app.db, &payload.email, &payload.password).await {
        Ok(acc) => {
            let session_token = db::create_session(&app.db, &acc.email).await.unwrap_or_default();
            Json(serde_json::json!({ "success": true, "account": acc, "session_token": session_token })).into_response()
        }
        Err(err) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

async fn api_account_logout(State(app): State<App>, headers: HeaderMap) -> Response {
    if let Some(token) = extract_auth_credential(&headers) {
        let _ = db::delete_session(&app.db, &token).await;
    }
    Json(serde_json::json!({ "success": true })).into_response()
}

async fn api_admin_accounts(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "admin").await {
        return status.into_response();
    }
    let limit = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100);
    match db::admin_list_accounts(&app.db, limit).await {
        Ok(accounts) => Json(serde_json::json!({ "accounts": accounts })).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        ).into_response(),
    }
}

async fn api_admin_reset_password(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiResetPasswordReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };
    if payload.new_password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": "Пароль має містити щонайменше 6 символів" })),
        ).into_response();
    }
    match db::admin_reset_account_password(&app.db, &payload.email, &payload.new_password).await {
        Ok(true) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Скинуто пароль для акаунту {}", payload.email)).await;
            Json(serde_json::json!({ "success": true, "message": "Пароль успішно змінено" })).into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "success": false, "error": "Акаунт з такою поштою не знайдено" })),
        ).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "success": false, "error": err.to_string() })),
        ).into_response(),
    }
}

async fn api_admin_set_role(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiSetRoleReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "owner").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let target_email = payload.email.trim().to_lowercase();
    let new_role = db::normalize_role(&payload.role);
    if !db::is_valid_role(&payload.role) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": "Невірна роль" })),
        ).into_response();
    }

    // Захист від випадкового зняття ролі з себе самого або з OWNER_EMAIL
    if db::is_owner_email(&target_email) && new_role != "owner" {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": "Неможливо знизити роль основного власника (OWNER_EMAIL)" })),
        ).into_response();
    }
    if staff.email.as_deref() == Some(target_email.as_str()) && new_role != "owner" {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": "Ви не можете зняти роль власника самі з себе" })),
        ).into_response();
    }

    match db::set_account_role(&app.db, &target_email, new_role).await {
        Ok(true) => {
            let _ = db::add_log(&app.db, &staff.actor_name, &format!("Змінено роль {} -> {}", target_email, new_role)).await;
            Json(serde_json::json!({
                "success": true,
                "email": target_email,
                "role": new_role,
                "message": format!("Роль для {} оновлено на {}", target_email, new_role)
            })).into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "success": false, "error": "Акаунт не знайдено" })),
        ).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ApiChangePasswordReq {
    email: String,
    old_password: String,
    new_password: String,
}

async fn api_account_change_password(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiChangePasswordReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if !check_auth_rate_limit(&app, &client_ip).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "success": false, "error": "Забагато спроб. Зачекайте 2 хвилини" })),
        ).into_response();
    }

    let req_email = payload.email.trim().to_lowercase();
    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація. Перезайдіть у кабінет" })),
            ).into_response();
        }
    };
    match db::get_session_user(&app.db, &token).await {
        Ok(Some(user)) if user.email == req_email => {}
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": "Сесія недійсна або не відповідає акаунту" })),
            ).into_response();
        }
    }

    match db::change_account_password(&app.db, &req_email, &payload.old_password, &payload.new_password).await {
        Ok(()) => Json(serde_json::json!({ "success": true, "message": "Пароль успішно змінено" })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ApiGoogleLoginReq {
    #[serde(default)]
    email: String,
    username: Option<String>,
    #[serde(default)]
    firebase_uid: String,
    #[serde(default)]
    id_token: Option<String>,
}

async fn api_account_google(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiGoogleLoginReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if !check_auth_rate_limit(&app, &client_ip).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "success": false, "error": "Забагато спроб. Зачекайте 2 хвилини" })),
        ).into_response();
    }
    let id_token = match payload.id_token.as_deref() {
        Some(t) if !t.trim().is_empty() => t,
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": "Необхідний дійсний Google id_token. Оновіть сторінку та спробуйте знову" })),
            ).into_response();
        }
    };

    let (verified_email, verified_uid) = match verify_firebase_id_token(&app, id_token).await {
        Ok(pair) => pair,
        Err(err) => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": err })),
            ).into_response();
        }
    };

    if !payload.firebase_uid.is_empty() && payload.firebase_uid != verified_uid {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "success": false, "error": "UID користувача не збігається з токеном" })),
        ).into_response();
    }
    let _ = &payload.email;

    let username = payload.username.unwrap_or_default();
    match db::google_login_account(&app.db, &verified_email, &username, &verified_uid).await {
        Ok(account) => {
            let session_token = db::create_session(&app.db, &account.email).await.unwrap_or_default();
            Json(serde_json::json!({ "success": true, "account": account, "session_token": session_token })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ApiOneTimeCodeReq {
    #[serde(default)]
    email: String,
}

async fn api_account_one_time_code(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiOneTimeCodeReq>,
) -> Response {
    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація" })),
            ).into_response();
        }
    };

    let session_user = match db::get_session_user(&app.db, &token).await {
        Ok(Some(u)) => u,
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "success": false, "error": "Сесія завершена, увійдіть знову" })),
            ).into_response();
        }
    };

    if !payload.email.trim().is_empty() && payload.email.trim().to_lowercase() != session_user.email {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "success": false, "error": "Немає доступу до цього акаунту" })),
        ).into_response();
    }

    match db::generate_login_code(&app.db, &session_user.email).await {
        Ok(code) => Json(serde_json::json!({ "success": true, "code": code, "expires_in": 900 })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ApiCodeLoginReq {
    code: String,
}

async fn api_account_code_login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiCodeLoginReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    if !check_auth_rate_limit(&app, &client_ip).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "success": false, "error": "Забагато спроб. Зачекайте 2 хвилини" })),
        ).into_response();
    }
    match db::login_with_code(&app.db, &payload.code).await {
        Ok(account) => {
            let session_token = db::create_session(&app.db, &account.email).await.unwrap_or_default();
            Json(serde_json::json!({ "success": true, "account": account, "session_token": session_token })).into_response()
        }
        Err(err) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

async fn build_profile_json(app: &App, email: &str) -> Response {
    let row = sqlx::query(
        r#"
        SELECT id, email, username, COALESCE(role, 'player') as role, gold, score, fish, big_fish,
               inventory, tools, houses, last_x, last_y, created_at, last_login
        FROM accounts WHERE email = ?
        "#
    )
    .bind(email)
    .fetch_optional(&app.db)
    .await;

    match row {
        Ok(Some(r)) => {
            let inv_str: String = r.get("inventory");
            let tools_str: String = r.get("tools");
            let inventory: Vec<u32> = serde_json::from_str(&inv_str).unwrap_or_default();
            let tools: Vec<i32> = serde_json::from_str(&tools_str).unwrap_or_default();
            let raw_role: String = r.get("role");
            let role = if db::is_owner_email(email) {
                "owner".to_string()
            } else {
                db::normalize_role(&raw_role).to_string()
            };

            let is_online = {
                let w = app.world.lock().await;
                w.players.values().any(|c| c.account_email.as_deref() == Some(email))
            };

            Json(serde_json::json!({
                "success": true,
                "profile": {
                    "id": r.get::<i64, _>("id"),
                    "email": r.get::<String, _>("email"),
                    "username": r.get::<String, _>("username"),
                    "role": role,
                    "gold": r.get::<i64, _>("gold"),
                    "score": r.get::<i64, _>("score"),
                    "fish": r.get::<i64, _>("fish"),
                    "big_fish": r.get::<f64, _>("big_fish"),
                    "houses": r.get::<i64, _>("houses"),
                    "inventory": inventory,
                    "tools": tools,
                    "x": r.get::<f64, _>("last_x"),
                    "y": r.get::<f64, _>("last_y"),
                    "created_at": r.get::<i64, _>("created_at"),
                    "last_login": r.get::<i64, _>("last_login"),
                    "is_online": is_online
                }
            })).into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "Акаунт не знайдено" }))).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_account_me(State(app): State<App>, headers: HeaderMap) -> Response {
    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Не авторизовано" }))).into_response(),
    };
    let user = match db::get_session_user(&app.db, &token).await {
        Ok(Some(u)) => u,
        _ => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Сесія недійсна" }))).into_response(),
    };
    build_profile_json(&app, &user.email).await
}

async fn api_account_profile(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let email = match q.get("email") {
        Some(e) if !e.trim().is_empty() => e.trim().to_lowercase(),
        _ => return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": "Потрібен email" }))).into_response(),
    };

    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Потрібна авторизація" }))).into_response(),
    };

    let allowed = if let Some(admin_key) = &app.admin_key {
        constant_time_compare(admin_key, &token)
    } else {
        false
    };

    if !allowed {
        match db::get_session_user(&app.db, &token).await {
            Ok(Some(user)) if user.email == email || db::role_level(&user.role) >= db::role_level("moderator") => {}
            _ => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Сесія недійсна" }))).into_response(),
        }
    }

    build_profile_json(&app, &email).await
}

async fn api_account_tickets(State(app): State<App>, headers: HeaderMap) -> Response {
    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Потрібна авторизація" }))).into_response(),
    };
    let user = match db::get_session_user(&app.db, &token).await {
        Ok(Some(u)) => u,
        _ => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "Сесія недійсна" }))).into_response(),
    };

    match db::get_user_tickets(&app.db, &user.email, &user.username).await {
        Ok(tickets) => Json(serde_json::json!({ "success": true, "tickets": tickets })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(serde::Deserialize)]
struct ApiDeleteAccountReq {
    confirm_email: String,
}

async fn api_account_delete(
    State(app): State<App>,
    headers: HeaderMap,
    Json(payload): Json<ApiDeleteAccountReq>,
) -> Response {
    let token = match extract_auth_credential(&headers) {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація" }))).into_response(),
    };
    let user = match db::get_session_user(&app.db, &token).await {
        Ok(Some(u)) => u,
        _ => return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Сесія недійсна" }))).into_response(),
    };

    if payload.confirm_email.trim().to_lowercase() != user.email {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": "Введений email не збігається з вашим акаунтом" })),
        ).into_response();
    }

    match db::delete_account_gdpr(&app.db, &user.email).await {
        Ok(acc_id) => {
            // Відключити гравця з гри, якщо він зараз онлайн
            {
                let mut w = app.world.lock().await;
                let online_ids: Vec<u32> = w
                    .players
                    .iter()
                    .filter(|(_, c)| c.account_email.as_deref() == Some(user.email.as_str()))
                    .map(|(id, _)| *id)
                    .collect();
                for pid in online_ids {
                    if let Some(c) = w.players.get(&pid) {
                        reply(c, &ServerMsg::Err { text: "Акаунт видалено за запитом користувача (GDPR).".to_string() });
                    }
                    w.players.remove(&pid);
                }
            }
            let _ = db::add_log(&app.db, "system", &format!("Видалено акаунт #{} за запитом користувача (GDPR)", acc_id)).await;
            Json(serde_json::json!({ "success": true, "message": "Акаунт та всі персональні дані остаточно видалено" })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "error": err })),
        ).into_response(),
    }
}

async fn api_leaderboard(State(app): State<App>) -> Response {
    match db::get_public_leaderboard(&app.db).await {
        Ok(lb) => Json(serde_json::json!({
            "success": true,
            "score": lb.by_score,
            "gold": lb.by_gold,
            "big_fish": lb.by_fish,
            "houses": lb.by_houses,
        })).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "success": false, "error": "Database error" })),
        ).into_response(),
    }
}

async fn api_public_player(
    State(app): State<App>,
    axum::extract::Path(username): axum::extract::Path<String>,
) -> Response {
    match db::get_public_player_profile(&app.db, &username).await {
        Ok(Some(profile)) => {
            let online = {
                let w = app.world.lock().await;
                w.players.values().any(|c| c.state.name.eq_ignore_ascii_case(&profile.username))
            };
            Json(serde_json::json!({
                "success": true,
                "online": online,
                "player": profile,
            })).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "success": false, "error": "Гравця не знайдено" })),
        ).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "success": false, "error": "Database error" })),
        ).into_response(),
    }
}

async fn api_public_market(State(app): State<App>) -> Response {
    let w = app.world.lock().await;
    let offers: Vec<serde_json::Value> = w.offers.iter().map(|o| {
        serde_json::json!({
            "id": o.id,
            "seller_name": o.seller_name,
            "item": o.item,
            "qty": o.qty,
            "price": o.price,
        })
    }).collect();
    Json(serde_json::json!({
        "success": true,
        "count": offers.len(),
        "offers": offers,
    })).into_response()
}

async fn api_account_discord_status(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(token) = extract_auth_credential(&headers) else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація" }))).into_response();
    };
    let Ok(Some(user)) = db::get_session_user(&app.db, &token).await else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Сесія недійсна" }))).into_response();
    };
    let linked = db::get_discord_info_by_email(&app.db, &user.email).await;
    Json(serde_json::json!({
        "success": true,
        "linked": linked.is_some(),
        "discord_id": linked.as_ref().map(|x| x.0.clone()).unwrap_or_default(),
        "discord_username": linked.as_ref().map(|x| x.1.clone()).unwrap_or_default(),
    })).into_response()
}

async fn api_account_discord_code(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(token) = extract_auth_credential(&headers) else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація" }))).into_response();
    };
    let Ok(Some(user)) = db::get_session_user(&app.db, &token).await else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Сесія недійсна" }))).into_response();
    };
    match db::generate_discord_link_code(&app.db, &user.email).await {
        Ok(code) => Json(serde_json::json!({ "success": true, "code": code })).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "success": false, "error": "Database error" }))).into_response(),
    }
}

async fn api_account_discord_unlink(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(token) = extract_auth_credential(&headers) else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Потрібна авторизація" }))).into_response();
    };
    let Ok(Some(user)) = db::get_session_user(&app.db, &token).await else {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "success": false, "error": "Сесія недійсна" }))).into_response();
    };
    let _ = db::unlink_discord(&app.db, &user.email).await;
    Json(serde_json::json!({ "success": true })).into_response()
}

fn check_bot_key(app: &App, headers: &HeaderMap) -> bool {
    let Some(provided) = extract_auth_credential(headers) else { return false };
    let Some(admin_key) = &app.admin_key else { return false };
    constant_time_compare(admin_key, &provided)
}

async fn api_bot_events(State(app): State<App>, headers: HeaderMap) -> Response {
    if !check_bot_key(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut w = app.world.lock().await;
    let events: Vec<DiscordEvent> = w.discord_outbox.drain(..).collect();
    Json(serde_json::json!({ "success": true, "events": events })).into_response()
}

#[derive(serde::Deserialize)]
struct BotChatReq {
    sender: String,
    text: String,
}

async fn api_bot_chat(State(app): State<App>, headers: HeaderMap, Json(req): Json<BotChatReq>) -> Response {
    if !check_bot_key(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let sender: String = req.sender.trim().chars().take(32).collect();
    let text: String = req.text.trim().chars().map(|ch| if ch.is_control() { ' ' } else { ch }).take(160).collect();
    let text = text.trim().to_string();
    if sender.is_empty() || text.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "success": false }))).into_response();
    }
    let _ = app.tx.send(enc(&ServerMsg::Chat {
        sender,
        role: "discord".to_string(),
        text,
    }));
    Json(serde_json::json!({ "success": true })).into_response()
}

#[derive(serde::Deserialize)]
struct BotLinkReq {
    code: String,
    discord_id: String,
    discord_username: String,
}

async fn api_bot_link(State(app): State<App>, headers: HeaderMap, Json(req): Json<BotLinkReq>) -> Response {
    if !check_bot_key(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match db::link_discord_by_code(&app.db, &req.code, &req.discord_id, &req.discord_username).await {
        Ok(Some(username)) => Json(serde_json::json!({ "success": true, "username": username })).into_response(),
        Ok(None) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "success": false, "error": "Невірний або застарілий код прив'язки" }))).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "success": false, "error": "Database error" }))).into_response(),
    }
}

async fn api_bot_player_roles(State(app): State<App>, headers: HeaderMap) -> Response {
    if !check_bot_key(&app, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match db::get_linked_discord_roles(&app.db).await {
        Ok(players) => Json(serde_json::json!({ "success": true, "players": players })).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({ "success": false }))).into_response(),
    }
}

async fn api_get_event(State(app): State<App>) -> Response {
    let mut w = app.world.lock().await;
    if let Some((kind, title, started, dur)) = &w.active_event {
        let elapsed = started.elapsed().as_secs();
        if elapsed < *dur {
            return Json(serde_json::json!({
                "active": true,
                "kind": kind,
                "title": title,
                "secs_left": *dur - elapsed,
            })).into_response();
        }
        w.active_event = None;
    }
    Json(serde_json::json!({ "active": false, "kind": "", "title": "", "secs_left": 0 })).into_response()
}

#[derive(serde::Deserialize)]
struct EventStartReq {
    kind: String,
    minutes: Option<u64>,
}

fn is_weekend_or_holiday() -> bool {
    use chrono::Datelike;
    // Використовуємо київський час (UTC+2)
    let now = chrono::Utc::now() + chrono::Duration::hours(2);
    if matches!(now.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
        return true;
    }
    matches!(
        (now.month(), now.day()),
        (1, 1)    // Новий рік
        | (2, 14) // День святого Валентина
        | (5, 8)  // День пам'яті та перемоги
        | (6, 28) // День Конституції України
        | (8, 24) // День Незалежності України
        | (10, 1) // День захисників і захисниць України
        | (10, 31)// Гелловін
        | (12, 6) // День Святого Миколая / День ЗСУ
        | (12, 25)// Різдво
        | (12, 31)// Передноворіччя
    )
}

fn event_title_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "gold_rush" => Some("🪙 Gold Rush (×2 resources & gold)"),
        "fishing_fest" => Some("🎣 Fishing Festival (×2 bite rate)"),
        "blood_moon" => Some("🌑 Blood Moon (×2 hunting score)"),
        "meteor_shower" => Some("☄️ Meteor Shower (all resources restored)"),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
struct MaintenanceReq {
    active: bool,
    message: Option<String>,
}

async fn api_maintenance(State(app): State<App>) -> Json<serde_json::Value> {
    let w = app.world.lock().await;
    Json(serde_json::json!({
        "active": w.maintenance,
        "message": w.maintenance_message
    }))
}

async fn api_admin_maintenance(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "moderator").await {
        return status.into_response();
    }
    let w = app.world.lock().await;
    Json(serde_json::json!({
        "success": true,
        "active": w.maintenance,
        "message": w.maintenance_message
    }))
    .into_response()
}

async fn api_admin_maintenance_set(
    State(app): State<App>,
    headers: HeaderMap,
    Json(req): Json<MaintenanceReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let msg = req
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect::<String>())
        .unwrap_or_else(|| "Сервер на технічному обслуговуванні. Спробуйте пізніше.".to_string());

    let mut kicked_count = 0usize;
    {
        let mut w = app.world.lock().await;
        w.maintenance = req.active;
        w.maintenance_message = msg.clone();

        if req.active {
            let notice = format!("🔧 Сервер переходить на технічні роботи: {}", msg);
            let non_staff_ids: Vec<u32> = w
                .players
                .iter()
                .filter(|(_, c)| db::role_level(&c.state.role) < db::role_level("moderator"))
                .map(|(&pid, _)| pid)
                .collect();
            for pid in non_staff_ids {
                if let Some(c) = w.players.remove(&pid) {
                    reply(&c, &ServerMsg::Err { text: notice.clone() });
                    kicked_count += 1;
                }
            }
        }
    }

    let _ = db::set_config(&app.db, "maintenance_active", if req.active { "1" } else { "0" }).await;
    let _ = db::set_config(&app.db, "maintenance_message", &msg).await;
    let action_log = if req.active {
        format!("Увімкнено технічні роботи (відключено гравців: {}): {}", kicked_count, msg)
    } else {
        "Вимкнено технічні роботи — сервер відкрито для всіх".to_string()
    };
    let _ = db::add_log(&app.db, &staff.actor_name, &action_log).await;

    Json(serde_json::json!({
        "success": true,
        "active": req.active,
        "message": msg,
        "kicked": kicked_count
    }))
    .into_response()
}

async fn api_admin_event_start(
    State(app): State<App>,
    headers: HeaderMap,
    Json(req): Json<EventStartReq>,
) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let kind = req.kind.trim().to_lowercase();
    let Some(title) = event_title_for_kind(&kind) else {
        return (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "success": false, "error": "Невідомий тип івенту" }))).into_response();
    };
    let mins = req.minutes.unwrap_or(10).clamp(1, 120);
    let dur_secs = mins * 60;

    {
        let mut w = app.world.lock().await;
        w.active_event = Some((kind.clone(), title.to_string(), Instant::now(), dur_secs));
        if kind == "meteor_shower" {
            w.dead.clear();
        }
        push_discord_event(&mut w, DiscordEvent::Event {
            title: title.to_string(),
            minutes: mins,
            active: true,
        });
    }

    if kind == "meteor_shower" {
        let _ = app.tx.send(enc(&ServerMsg::World { dead: vec![] }));
    }
    let _ = app.tx.send(enc(&ServerMsg::WorldEvent {
        kind: kind.clone(),
        title: title.to_string(),
        secs_left: dur_secs as u32,
    }));
    let _ = app.tx.send(enc(&ServerMsg::Err {
        text: format!("🎉 ІВЕНТ РОЗПОЧАВСЯ ({} хв): {}!", mins, title),
    }));
    let _ = db::add_log(&app.db, &staff.actor_name, &format!("Запущено івент {} на {} хв", kind, mins)).await;

    Json(serde_json::json!({
        "success": true,
        "kind": kind,
        "title": title,
        "secs_left": dur_secs,
        "message": format!("Івент «{}» запущено на {} хв", title, mins)
    })).into_response()
}

async fn api_admin_event_stop(State(app): State<App>, headers: HeaderMap) -> Response {
    let client_ip = get_client_ip(&headers);
    let staff = match authorize_staff(&app, &headers, &client_ip, "admin").await {
        Ok(s) => s,
        Err(status) => return status.into_response(),
    };

    let stopped = {
        let mut w = app.world.lock().await;
        let prev = w.active_event.take().map(|e| e.1);
        if let Some(ref t) = prev {
            push_discord_event(&mut w, DiscordEvent::Event {
                title: t.clone(),
                minutes: 0,
                active: false,
            });
        }
        prev
    };

    let _ = app.tx.send(enc(&ServerMsg::WorldEvent {
        kind: String::new(),
        title: String::new(),
        secs_left: 0,
    }));
    if let Some(t) = stopped {
        let _ = app.tx.send(enc(&ServerMsg::Err {
            text: format!("⏹️ Адміністратор завершив івент «{}»", t),
        }));
        let _ = db::add_log(&app.db, &staff.actor_name, &format!("Зупинено івент {}", t)).await;
    }

    Json(serde_json::json!({ "success": true, "message": "Івент зупинено" })).into_response()
}

// ---------------------------------------------------------------------------
// Магазин (Tebex Headless API + Webhook)
// ---------------------------------------------------------------------------

fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut k_pad = [0u8; BLOCK];
    if key.len() > BLOCK {
        let hashed = Sha256::digest(key);
        k_pad[..32].copy_from_slice(&hashed);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }

    let mut inner = [0x36u8; BLOCK];
    let mut outer = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        inner[i] ^= k_pad[i];
        outer[i] ^= k_pad[i];
    }

    let mut h_in = Sha256::new();
    h_in.update(&inner);
    h_in.update(data);
    let inner_digest = h_in.finalize();

    let mut h_out = Sha256::new();
    h_out.update(&outer);
    h_out.update(&inner_digest);
    hex::encode(h_out.finalize())
}

fn verify_tebex_signature(secret: &str, raw_body: &[u8], sig_header: &str) -> bool {
    use sha2::{Digest, Sha256};
    let body_hash = hex::encode(Sha256::digest(raw_body));
    let computed = hmac_sha256_hex(secret.as_bytes(), body_hash.as_bytes());
    constant_time_compare(&computed, sig_header.trim())
}

fn resolve_package_gold(pkg_id: i64, name: &str) -> u32 {
    if let Ok(map_str) = std::env::var("TEBEX_GOLD_MAP") {
        for entry in map_str.split(',') {
            let parts: Vec<&str> = entry.split(|c| c == ':' || c == '=').collect();
            if parts.len() == 2 {
                if let (Ok(id), Ok(gold)) = (parts[0].trim().parse::<i64>(), parts[1].trim().parse::<u32>()) {
                    if id == pkg_id {
                        return gold.min(1_000_000);
                    }
                }
            }
        }
    }
    let digits: String = name
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    digits.parse::<u32>().unwrap_or(0).min(1_000_000)
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn api_store_packages() -> Response {
    let token = std::env::var("TEBEX_PUBLIC_TOKEN").unwrap_or_default().trim().to_string();
    if token.is_empty() {
        return Json(serde_json::json!({
            "configured": false,
            "packages": [
                { "id": 1, "name": "100 Золота", "gold": 100, "price": 1.99, "currency": "USD", "description": "Стартовий мішечок золота для швидкого розвитку на сервері." },
                { "id": 2, "name": "500 Золота", "gold": 500, "price": 6.99, "currency": "USD", "description": "Популярний набір: вистачить на інструменти, броню та торгівлю." },
                { "id": 3, "name": "1500 Золота", "gold": 1500, "price": 14.99, "currency": "USD", "description": "Максимальна вигода для розвитку поселення та підтримки проєкту." }
            ]
        })).into_response();
    }

    let url = format!("https://headless.tebex.io/api/accounts/{}/packages", urlencoding::encode(&token));
    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap_or_else(|_| reqwest::Client::new());
    let resp = match client.get(&url).send().await {
        Ok(r) => r,
        Err(e) => {
            return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "configured": true, "error": format!("Tebex API error: {}", e), "packages": [] }))).into_response();
        }
    };

    let json: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "configured": true, "error": format!("Invalid Tebex response: {}", e), "packages": [] }))).into_response();
        }
    };

    let items = json.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
    let packages: Vec<serde_json::Value> = items.into_iter().filter_map(|p| {
        let id = p.get("id")?.as_i64()?;
        let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("Package").to_string();
        let desc = strip_html_tags(p.get("description").and_then(|v| v.as_str()).unwrap_or(""));
        let price = p.get("total_price").or_else(|| p.get("base_price")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let currency = p.get("currency").and_then(|v| v.as_str()).unwrap_or("USD").to_string();
        let image = p.get("image").and_then(|v| v.as_str()).map(|s| s.to_string());
        let gold = resolve_package_gold(id, &name);
        Some(serde_json::json!({
            "id": id,
            "name": name,
            "gold": gold,
            "price": price,
            "currency": currency,
            "description": desc,
            "image": image,
        }))
    }).collect();

    Json(serde_json::json!({ "configured": true, "packages": packages })).into_response()
}

#[derive(serde::Deserialize)]
struct StoreCheckoutReq {
    username: String,
    package_id: i64,
}

async fn api_store_checkout(
    State(app): State<App>,
    headers: HeaderMap,
    Json(req): Json<StoreCheckoutReq>,
) -> Response {
    let token = std::env::var("TEBEX_PUBLIC_TOKEN").unwrap_or_default().trim().to_string();
    if token.is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "success": false, "message": "Магазин ще підключається (очікуємо Tebex API ключ)." })),
        ).into_response();
    }

    let username = req.username.trim().to_string();
    if username.is_empty() || username.chars().count() > MAX_NAME_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "message": "Вкажіть коректний нікнейм у грі." })),
        ).into_response();
    }

    if db::find_email_by_username(&app.db, &username).await.is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "success": false, "message": "Гравця з таким нікнеймом не знайдено. Спочатку створіть акаунт у грі!" })),
        ).into_response();
    }

    let client_ip = get_client_ip(&headers);
    let private_key = std::env::var("TEBEX_PRIVATE_KEY").unwrap_or_default().trim().to_string();
    let client = reqwest::Client::builder().timeout(Duration::from_secs(12)).build().unwrap_or_else(|_| reqwest::Client::new());

    let mut basket_body = serde_json::json!({
        "complete_url": "https://pixel-village.online/?store=success#store",
        "cancel_url": "https://pixel-village.online/?store=cancel#store",
        "custom": { "username": username }
    });
    if !private_key.is_empty() && client_ip.parse::<std::net::IpAddr>().is_ok() {
        basket_body["ip_address"] = serde_json::json!(client_ip);
    }

    let basket_url = format!("https://headless.tebex.io/api/accounts/{}/baskets", urlencoding::encode(&token));
    let mut basket_req = client.post(&basket_url).json(&basket_body);
    if !private_key.is_empty() {
        basket_req = basket_req.basic_auth(&token, Some(&private_key));
    }
    let basket_resp = match basket_req.send().await {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": format!("Помилка з'єднання з Tebex: {}", e) }))).into_response(),
    };
    let basket_json: serde_json::Value = match basket_resp.json().await {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": format!("Помилка відповіді Tebex: {}", e) }))).into_response(),
    };

    let Some(ident) = basket_json.pointer("/data/ident").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
        let err_msg = basket_json.get("detail").or_else(|| basket_json.get("message")).and_then(|v| v.as_str()).unwrap_or("Не вдалося створити кошик Tebex.");
        return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": err_msg }))).into_response();
    };

    let pkg_url = format!("https://headless.tebex.io/api/baskets/{}/packages", urlencoding::encode(&ident));
    let pkg_resp = match client.post(&pkg_url).json(&serde_json::json!({ "package_id": req.package_id, "quantity": 1 })).send().await {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": format!("Помилка додавання товару: {}", e) }))).into_response(),
    };
    let pkg_json: serde_json::Value = match pkg_resp.json().await {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": format!("Помилка відповіді Tebex: {}", e) }))).into_response(),
    };

    let checkout_url = pkg_json
        .pointer("/data/links/checkout")
        .or_else(|| basket_json.pointer("/data/links/checkout"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    match checkout_url {
        Some(url) => Json(serde_json::json!({ "success": true, "checkout_url": url })).into_response(),
        None => {
            let err_msg = pkg_json.get("detail").or_else(|| pkg_json.get("message")).and_then(|v| v.as_str()).unwrap_or("Tebex не повернув посилання на оплату.");
            (StatusCode::BAD_GATEWAY, Json(serde_json::json!({ "success": false, "message": err_msg }))).into_response()
        }
    }
}

async fn api_tebex_webhook(
    State(app): State<App>,
    headers: HeaderMap,
    raw_body: axum::body::Bytes,
) -> Response {
    let secret = std::env::var("TEBEX_WEBHOOK_SECRET").unwrap_or_default().trim().to_string();
    if secret.is_empty() {
        return (StatusCode::SERVICE_UNAVAILABLE, "TEBEX_WEBHOOK_SECRET not configured").into_response();
    }

    let sig = headers.get("x-signature").and_then(|v| v.to_str().ok()).unwrap_or("");
    if sig.is_empty() || !verify_tebex_signature(&secret, &raw_body, sig) {
        return (StatusCode::FORBIDDEN, "Invalid signature").into_response();
    }

    let Ok(event) = serde_json::from_slice::<serde_json::Value>(&raw_body) else {
        return (StatusCode::BAD_REQUEST, "Invalid JSON").into_response();
    };

    let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if event_type == "validation.webhook" {
        let id = event.get("id").and_then(|v| v.as_str()).unwrap_or("");
        return Json(serde_json::json!({ "id": id })).into_response();
    }

    if event_type == "payment.completed" {
        let subject = &event["subject"];
        let tx_id = subject.get("transaction_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let username = subject.pointer("/custom/username")
            .or_else(|| subject.pointer("/customer/username/username"))
            .or_else(|| subject.pointer("/customer/username"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let amount = subject.pointer("/price/amount")
            .or_else(|| subject.get("price"))
            .map(|v| v.to_string().trim_matches('"').to_string())
            .unwrap_or_else(|| "0".to_string());
        let currency = subject.pointer("/price/currency")
            .or_else(|| subject.pointer("/currency/iso_code"))
            .and_then(|v| v.as_str())
            .unwrap_or("USD")
            .to_string();

        let mut total_gold: u32 = 0;
        let mut pkg_names: Vec<String> = Vec::new();
        if let Some(products) = subject.get("products").and_then(|v| v.as_array()) {
            for prod in products {
                let pkg_id = prod.get("id")
                    .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                    .unwrap_or(0);
                let pkg_name = prod.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let qty = prod.get("quantity").and_then(|v| v.as_u64()).unwrap_or(1).min(100) as u32;
                let per_unit = resolve_package_gold(pkg_id, pkg_name);
                total_gold = total_gold.saturating_add(per_unit.saturating_mul(qty));
                if !pkg_name.trim().is_empty() {
                    if qty > 1 {
                        pkg_names.push(format!("{} x{}", pkg_name.trim(), qty));
                    } else {
                        pkg_names.push(pkg_name.trim().to_string());
                    }
                }
            }
        }
        let package_name = pkg_names.join(", ");

        if !tx_id.is_empty() && !username.is_empty() && total_gold > 0 {
            if let Some(email) = db::find_email_by_username(&app.db, &username).await {
                match db::record_tebex_payment(&app.db, &tx_id, &username, &email, &package_name, total_gold, &amount, &currency).await {
                    Ok(true) => {
                        let mut delivered_online = false;
                        {
                            let mut w = app.world.lock().await;
                            if let Some((_, c)) = w.players.iter_mut().find(|(_, c)| c.account_email.as_deref() == Some(&email)) {
                                c.account_gold = c.account_gold.saturating_add(total_gold);
                                reply(c, &ServerMsg::Sold { id: 0, gold: total_gold });
                                reply(c, &ServerMsg::Err { text: format!("Дякуємо за покупку! Нараховано +{} золота.", total_gold) });
                                delivered_online = true;
                            }
                        }
                        if delivered_online {
                            let _ = db::add_account_gold(&app.db, &email, total_gold).await;
                        } else {
                            let _ = db::credit_offline_sale_gold(&app.db, &email, total_gold).await;
                        }
                        let _ = db::add_log(&app.db, &username, &format!("Tebex оплата {}: +{} золота ({} {})", tx_id, total_gold, amount, currency)).await;
                    }
                    Ok(false) => {} // Дубль webhook — ігноруємо
                    Err(e) => eprintln!("Tebex DB error: {}", e),
                }
            }
        }
    }

    (StatusCode::OK, "OK").into_response()
}

async fn api_public_stats(State(app): State<App>) -> Response {
    let online_now = {
        let w = app.world.lock().await;
        w.players.len()
    };
    match db::get_public_world_stats(&app.db).await {
        Ok(s) => Json(serde_json::json!({
            "online_now": online_now,
            "total_accounts": s.total_accounts,
            "total_houses": s.total_houses,
            "total_fish": s.total_fish,
            "market_offers": s.market_offers,
        })).into_response(),
        Err(_) => Json(serde_json::json!({
            "online_now": online_now,
            "total_accounts": 0,
            "total_houses": 0,
            "total_fish": 0,
            "market_offers": 0,
        })).into_response(),
    }
}

async fn api_admin_revenue(State(app): State<App>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let client_ip = get_client_ip(&headers);
    if let Err(status) = authorize_staff(&app, &headers, &client_ip, "admin").await {
        return status.into_response();
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100).clamp(1, 500);
    match db::get_tebex_revenue(&app.db, limit).await {
        Ok(summary) => Json(summary).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Помилка БД: {}", e)).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tebex_signature_and_gold_resolution() {
        use sha2::{Digest, Sha256};
        let secret = "test_secret_123";
        let body = br#"{"id":"evt_1","type":"payment.completed"}"#;
        let body_hash = hex::encode(Sha256::digest(body));
        let sig = hmac_sha256_hex(secret.as_bytes(), body_hash.as_bytes());
        assert!(verify_tebex_signature(secret, body, &sig));
        assert!(!verify_tebex_signature(secret, br#"{"id":"evt_2"}"#, &sig));

        assert_eq!(resolve_package_gold(7875966, "100 Gold"), 100);
        assert_eq!(resolve_package_gold(7875967, "500 Золота"), 500);
    }

    #[tokio::test]
    async fn tebex_payment_grants_gold_once_and_ignores_duplicate() {
        let db_path = std::env::temp_dir().join(format!("pv_tebex_test_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db_path);
        let url = format!("sqlite://{}?mode=rwc", db_path.display());
        std::env::set_var("DATABASE_URL", &url);
        let pool = db::init_db().await.expect("init_db");

        sqlx::query("INSERT INTO accounts (email, password_hash, username, gold, created_at, last_login) VALUES (?, ?, ?, ?, ?, ?)")
            .bind("buyer@example.com")
            .bind("hash")
            .bind("BuyerOne")
            .bind(50i64)
            .bind(1i64)
            .bind(1i64)
            .execute(&pool)
            .await
            .unwrap();

        let email = db::find_email_by_username(&pool, "BuyerOne").await.unwrap();
        assert_eq!(email, "buyer@example.com");

        let gold = resolve_package_gold(7875966, "100 Gold");
        assert_eq!(gold, 100);

        let is_new = db::record_tebex_payment(&pool, "tbx-123", "BuyerOne", &email, "100 Gold", gold, "1.19", "USD").await.unwrap();
        assert!(is_new);
        db::credit_offline_sale_gold(&pool, &email, gold).await.unwrap();

        // Duplicate webhook must not credit again
        let is_dup = db::record_tebex_payment(&pool, "tbx-123", "BuyerOne", &email, "100 Gold", gold, "1.19", "USD").await.unwrap();
        assert!(!is_dup);

        let rev = db::get_tebex_revenue(&pool, 50).await.unwrap();
        assert_eq!(rev.total_orders, 1);
        assert_eq!(rev.total_gold, 100);
        assert_eq!(rev.orders[0].package_name, "100 Gold");
        assert!((rev.revenue_by_currency[0].total - 1.19).abs() < 1e-6);

        let claimed = db::claim_pending_gold(&pool, &email).await.unwrap();
        assert_eq!(claimed, 100);

        let total: i64 = sqlx::query_scalar("SELECT gold FROM accounts WHERE email = ?")
            .bind(&email)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(total, 150);

        drop(pool);
        let _ = std::fs::remove_file(&db_path);
    }
}
