#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod audio;
mod data;
mod game;
mod game_state;
mod i18n;
mod menu;
mod settings_menu;
mod net;
mod save;
mod settings;
mod ui;
mod world;
mod updater;
mod discord_rpc;
mod particles;
mod translate_messages;

// Ігрові модулі (розширення для game)
mod game_survival;
mod game_actions;
mod game_fishing;
mod game_mobs;
mod game_crafting;

use std::collections::HashMap;

use macroquad::prelude::*;
use shared::{ClientMsg, DeviceInfo, Offer, PlayerState, ServerMsg};

use art::*;
use audio::*;
use data::*;
use game::*;
use game_state::*;
use i18n::*;
use menu::{MenuAction, MenuState};
use net::{Net, NetEvent};
use settings::*;
use ui::*;
use world::*;

#[derive(Default, Clone)]
pub struct AccountUiState {
    pub active: Option<shared::AccountData>,
    pub mode: u8, // 0 = login, 1 = register, 2 = change password, 3 = code
    pub active_field: u8, // 0 = email, 1 = password, 2 = username, 3 = new_password, 4 = code
    pub email: String,
    pub password: String,
    pub username: String,
    pub new_password: String,
    pub code: String,
    pub status: Option<String>,
}

#[derive(Default, Clone)]
struct VirtualKbState {
    open: bool,
    shift: bool,
    symbols: bool,
}

static NATIVE_GOOGLE_RESULT: std::sync::Mutex<Option<Result<String, String>>> = std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "C" fn Java_quad_1native_QuadNative_onGoogleSignInResult(
    env: *mut macroquad::miniquad::native::android::ndk_sys::JNIEnv,
    _: macroquad::miniquad::native::android::ndk_sys::jobject,
    id_token: macroquad::miniquad::native::android::ndk_sys::jobject,
    error: macroquad::miniquad::native::android::ndk_sys::jobject,
) {
    let res = if !id_token.is_null() {
        let tok = macroquad::miniquad::native::android::ndk_utils::get_utf_str!(env, id_token);
        Ok(tok)
    } else if !error.is_null() {
        let err = macroquad::miniquad::native::android::ndk_utils::get_utf_str!(env, error);
        Err(err)
    } else {
        Err("Google Sign-In cancelled".to_string())
    };
    if let Ok(mut guard) = NATIVE_GOOGLE_RESULT.lock() {
        *guard = Some(res);
    }
}

fn start_native_google_sign_in() -> bool {
    #[cfg(target_os = "android")]
    {
        unsafe {
            let env = macroquad::miniquad::native::android::attach_jni_env();
            let activity = macroquad::miniquad::native::android::ACTIVITY;
            if !env.is_null() && !activity.is_null() {
                macroquad::miniquad::native::android::ndk_utils::call_void_method!(
                    env,
                    activity,
                    "startGoogleSignIn",
                    "()V"
                );
                if (**env).ExceptionCheck.unwrap()(env) != 0 {
                    (**env).ExceptionClear.unwrap()(env);
                    return false;
                }
                return true;
            }
        }
        false
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

const PLAYER_COLORS: [u32; 5] = [0xd94f4f, 0x4a6fa5, 0xc9a227, 0x8e5bb5, 0x2a9d8f];
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

fn window_conf() -> Conf {
    Conf {
        window_title: "Pixel Village".to_owned(),
        window_width: 1280,
        window_height: 720,
        fullscreen: false,
        window_resizable: true,
        high_dpi: true,
        ..Default::default()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Ph {
    Start,
    Move,
    End,
}

fn pointers() -> Vec<(u64, Ph, Vec2)> {
    let mut v = Vec::new();
    for t in touches() {
        let ph = match t.phase {
            TouchPhase::Started => Ph::Start,
            TouchPhase::Ended | TouchPhase::Cancelled => Ph::End,
            _ => Ph::Move,
        };
        v.push((t.id, ph, t.position));
    }
    let (mx, my) = mouse_position();
    let mp = vec2(mx, my);
    if is_mouse_button_pressed(MouseButton::Left) {
        v.push((u64::MAX, Ph::Start, mp));
    } else if is_mouse_button_released(MouseButton::Left) {
        v.push((u64::MAX, Ph::End, mp));
    } else if is_mouse_button_down(MouseButton::Left) {
        v.push((u64::MAX, Ph::Move, mp));
    }
    v
}

struct Other {
    st: PlayerState,
    dx: f32,
    dy: f32,
}

struct FloatingText {
    text: String,
    x: f32,
    y: f32,
    t: f64,
    color: Color,
}

fn fmt_hp(v: f32) -> String {
    let clamped = v.max(0.0);
    if (clamped - clamped.round()).abs() < 0.05 {
        format!("{:.0}", clamped.round())
    } else {
        format!("{:.1}", clamped)
    }
}

fn spawn_hit_feedback(
    outcome: HitOutcome,
    floating_texts: &mut Vec<FloatingText>,
    now: f64,
    texts: &Texts,
) {
    match outcome {
        HitOutcome::HitNode { destroyed, item, count, x, y, .. } => {
            if destroyed && count > 0 {
                let item_name = texts.item_names[item as usize];
                floating_texts.push(FloatingText {
                    text: format!("+{} {}", count, item_name),
                    x,
                    y: y - 0.2,
                    t: now,
                    color: Color::from_rgba(100, 255, 120, 255),
                });
            }
        }
        HitOutcome::HitMob { dmg, killed, x, y, .. } => {
            floating_texts.push(FloatingText {
                text: format!("-{}", fmt_hp(dmg)),
                x,
                y: y - 0.55,
                t: now,
                color: if killed {
                    Color::from_rgba(255, 200, 70, 255)
                } else {
                    Color::from_rgba(255, 85, 85, 255)
                },
            });
        }
        HitOutcome::Butchered { x, y, .. } => {
            floating_texts.push(FloatingText {
                text: texts.corpse_butchered.to_string(),
                x,
                y: y - 0.5,
                t: now,
                color: Color::from_rgba(255, 200, 100, 255),
            });
        }
        _ => {}
    }
}

fn cost_text(r: &Recipe, texts: &Texts) -> String {
    r.cost.iter().map(|(it, n)| format!("{} ×{}", texts.item_names[*it as usize], n)).collect::<Vec<_>>().join(", ")
}

/// Відкрити URL у системному браузері (Windows, macOS, Linux, Android)
fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "android")]
    {
        unsafe {
            let env = macroquad::miniquad::native::android::attach_jni_env();
            let activity = macroquad::miniquad::native::android::ACTIVITY;
            if !env.is_null() && !activity.is_null() {
                if let Ok(c_url) = std::ffi::CString::new(url) {
                    let jurl = (**env).NewStringUTF.unwrap()(env, c_url.as_ptr());
                    let uri_cls = (**env).FindClass.unwrap()(env, b"android/net/Uri\0".as_ptr() as _);
                    let parse_mid = (**env).GetStaticMethodID.unwrap()(
                        env,
                        uri_cls,
                        b"parse\0".as_ptr() as _,
                        b"(Ljava/lang/String;)Landroid/net/Uri;\0".as_ptr() as _,
                    );
                    let uri_obj = (**env).CallStaticObjectMethod.unwrap()(env, uri_cls, parse_mid, jurl);
                    let action_str = (**env).NewStringUTF.unwrap()(env, b"android.intent.action.VIEW\0".as_ptr() as _);
                    let intent = macroquad::miniquad::native::android::ndk_utils::new_object!(
                        env,
                        "android/content/Intent",
                        "(Ljava/lang/String;Landroid/net/Uri;)V",
                        action_str,
                        uri_obj
                    );
                    macroquad::miniquad::native::android::ndk_utils::call_void_method!(
                        env,
                        activity,
                        "startActivity",
                        "(Landroid/content/Intent;)V",
                        intent
                    );
                    if (**env).ExceptionCheck.unwrap()(env) != 0 {
                        (**env).ExceptionClear.unwrap()(env);
                    }
                    (**env).DeleteLocalRef.unwrap()(env, intent);
                    (**env).DeleteLocalRef.unwrap()(env, action_str);
                    (**env).DeleteLocalRef.unwrap()(env, uri_obj);
                    (**env).DeleteLocalRef.unwrap()(env, uri_cls);
                    (**env).DeleteLocalRef.unwrap()(env, jurl);
                }
            }
        }
    }
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn quad_main() {
    main();
}

#[macroquad::main(window_conf)]
async fn main() {
    // Видалити старі backup файли з попередніх оновлень
    updater::Updater::cleanup_old_version();

    simulate_mouse_with_touch(false);
    rand::srand(macroquad::miniquad::date::now() as u64);
    let font = load_ttf_font_from_bytes(include_bytes!("../assets/DejaVuSans.ttf")).expect("шрифт");

    // Завантажуємо налаштування
    let mut settings = load_settings();
    let saved = save::load();

    // Ініціалізуємо систему меню з версією
    let mut game_state = GameStateManager::new(saved.is_some(), CLIENT_VERSION);

    // Завантажуємо фонове зображення меню ПЕРЕД показом
    game_state.menu.load_background().await;

    // Перевірити оновлення одразу в фоні
    game_state.check_updates_once();

    // Чекаємо один кадр щоб текстура точно завантажилась
    next_frame().await;

    // Показуємо екран завантаження
    for i in 0..20 {
        let progress = (i as f32 / 20.0) * 0.3;
        let texts = get_texts(&settings.language);
        game_state.update_loading(progress, texts.loading_assets);
        game_state.update(&font, &mut settings, None, 0);
        next_frame().await;
    }

    // Ініціалізуємо аудіо систему
    let mut audio = AudioManager::new();
    audio.load_all().await;
    audio.update_settings(settings.music_enabled, settings.sounds_enabled, settings.music_volume, settings.sound_volume);

    // Ініціалізуємо Discord Rich Presence
    let mut discord_rpc = discord_rpc::DiscordRpc::new();

    for i in 20..40 {
        let progress = 0.3 + ((i - 20) as f32 / 20.0) * 0.4;
        let texts = get_texts(&settings.language);
        game_state.update_loading(progress, texts.loading_world);
        game_state.update(&font, &mut settings, None, 0);
        next_frame().await;
    }

    audio.update_settings(
        settings.music_enabled,
        settings.sounds_enabled,
        settings.music_volume,
        settings.sound_volume,
    );
    if settings.music_enabled {
        audio.set_music_mode(audio::MusicMode::Menu);
    }

    let env_name = std::env::var("PV_NAME").ok();
    let mut name = env_name
        .clone()
        .or_else(|| saved.as_ref().map(|s| s.name.clone()).filter(|n| !n.is_empty()))
        .unwrap_or_else(|| format!("Гравець{}", rand::gen_range(100, 999)));

    // Завершуємо завантаження
    for i in 40..50 {
        let progress = 0.7 + ((i - 40) as f32 / 10.0) * 0.3;
        let texts = get_texts(&settings.language);
        game_state.update_loading(progress, texts.connecting);
        game_state.update(&font, &mut settings, None, 0);
        next_frame().await;
    }

    let net = Net::start(settings.server_type.url().to_string(), name.clone());

    let mut g = Game::new();
    if let Some(s) = &saved {
        g.apply_save(s, get_time());
    }

    // Перевірка оновлень на екрані завантаження
    let mut check_frames = 0;
    loop {
        let texts = get_texts(&settings.language);
        let update_state = game_state.updater.get_state();
        match update_state {
            crate::updater::UpdateState::Checking => {
                check_frames += 1;
                game_state.update_loading(0.95, texts.checking_updates);
                game_state.menu.draw_loading(&font, texts);
                next_frame().await;
                if check_frames > 90 {
                    break;
                }
            }
            crate::updater::UpdateState::Available(_)
            | crate::updater::UpdateState::Downloading(_)
            | crate::updater::UpdateState::Installing
            | crate::updater::UpdateState::Failed(_) => {
                game_state.update_loading(1.0, texts.update_available);
                game_state.menu.draw_loading(&font, texts);
                game_state.draw_update_window(&font, texts);
                next_frame().await;
            }
            crate::updater::UpdateState::Idle => {
                break;
            }
        }
    }

    game_state.finish_loading();

    let autoplay = std::env::args().any(|a| a == "--autoplay")
        || std::env::var("PV_AUTOPLAY").map(|v| v == "1" || v.eq_ignore_ascii_case("true")).unwrap_or(false);
    let mut autoplay_wander_angle = 0.7f32;
    let mut autoplay_stuck_timer = 0.0f32;
    let mut autoplay_last_pos = vec2(g.x, g.y);
    let mut autoplay_craft_timer = 0.0f32;

    // Первый запуск: спрашиваем имя экранной клавиатурой.
    let mut name_edit: Option<String> = if !autoplay && env_name.is_none() && saved.as_ref().is_none_or(|s| s.name.is_empty()) { Some(name.clone()) } else { None };
    let mut kb_lang = 0usize;
    let mut save_t = 0.0f32;
    prevent_quit();
    let minimap = build_minimap(&g.map);
    let mut ui = Ui::new();
    let my_color = hx(PLAYER_COLORS[(name.chars().count() * 7 + name.len()) % 5]);

    let mut my_id: Option<u32> = None;
    let mut connected = false;
    let mut version_mismatch: Option<String> = None;
    let mut others: HashMap<u32, Other> = HashMap::new();
    let mut online = 0usize;
    let mut market: Vec<Offer> = vec![];
    let mut posted: HashMap<u32, (u8, u32)> = HashMap::new();
    let mut board_score: Vec<(String, u32)> = vec![];
    let mut board_fish: Vec<(String, f32, u32)> = vec![];
    let mut chat_log: Vec<(String, String, String, f64)> = vec![];
    let mut chat_open = false;
    let mut chat_input = String::new();
    let mut daily_state = shared::DailyState::default();
    let mut send_t = 0.0f32;
    let mut stats_t = 0.0f32;
    let mut last_sent = (0.0f32, 0.0f32, 0u8, false, false, false, 0u8);
    let mut joy_id: Option<u64> = None;
    let mut origin = Vec2::ZERO;
    let mut cur = Vec2::ZERO;
    let mut act_id: Option<u64> = None;
    let mut scroll_id: Option<(u64, f32)> = None;
    let mut floating_texts: Vec<FloatingText> = Vec::new();
    let mut acc_ui = AccountUiState::default();
    if let Some(creds) = save::load_account_creds() {
        acc_ui.email = creds.email;
        acc_ui.password = creds.password;
        acc_ui.username = creds.username;
    }
    if autoplay {
        if let (Ok(em), Ok(pw)) = (std::env::var("PV_AUTOPLAY_EMAIL"), std::env::var("PV_AUTOPLAY_PASSWORD")) {
            if !em.trim().is_empty() && !pw.trim().is_empty() {
                acc_ui.email = em.trim().to_string();
                acc_ui.password = pw.trim().to_string();
            }
        }
    }
    let mut main_menu_account_open = false;
    let mut vkb = VirtualKbState::default();
    let mut step_timer = 0.0f32;

    loop {
        let dt = get_frame_time().min(0.05);
        let now = get_time();

        // Перевірка закриття вікна (працює завжди, незалежно від стану гри)
        if is_quit_requested() {
            if acc_ui.active.is_some() {
                net.send(ClientMsg::SaveAccount {
                    gold: g.gold,
                    score: g.score(),
                    fish: g.caught,
                    big_fish: g.biggest,
                    inventory: g.inv.to_vec(),
                    tools: g.tools.to_vec(),
                    houses: g.houses,
                    x: g.x,
                    y: g.y,
                });
            }
            save::store(&snapshot(&g, now, &name, &posted));
            break;
        }

        let is_mobile = settings.is_mobile();
        let texts = get_texts(&settings.language);
        let (sw, sh) = (screen_width(), screen_height());
        let base = sw.min(sh);
        let ts = (base / 11.0).floor().max(24.0);
        let u = ts / 16.0;
        let k = ts / 48.0;
        let (cx, cy) = (sw / 2.0, sh / 2.0);
        let fs = (base * 0.03).max(14.0);
        let pad = fs * 0.5;
        let ring_r = base * 0.09;
        let mut out: Vec<ClientMsg> = vec![];
        let mut cmds: Vec<Cmd> = vec![];

        if autoplay && !game_state.in_game && game_state.menu.state == MenuState::MainMenu && game_state.menu.notice.is_none() {
            let has_creds = !acc_ui.email.is_empty() && !acc_ui.password.is_empty();
            if acc_ui.active.is_some() || (!has_creds && now > 2.5) {
                game_state.in_game = true;
                game_state.menu.state = MenuState::InGame;
                ui.menu = false;
                main_menu_account_open = false;
                name_edit = None;
            }
        }

        // Опитування результату нативного Google Sign-In на Android
        if let Ok(mut guard) = NATIVE_GOOGLE_RESULT.lock() {
            if let Some(res) = guard.take() {
                match res {
                    Ok(id_token) => {
                        acc_ui.status = Some("Авторизація Google...".to_string());
                        net.send(ClientMsg::GoogleIdTokenLogin {
                            id_token,
                            device_info: Some(DeviceInfo::detect()),
                        });
                    }
                    Err(err) => {
                        acc_ui.status = Some(format!("Помилка: {}", err));
                    }
                }
            }
        }

        // ---------- мережа (пакети обробляються завжди, зокрема для входу в головному меню) ----------
        while let Ok(ev) = net.in_rx.try_recv() {
            match ev {
                NetEvent::Connected => {
                    connected = true;
                    if !acc_ui.email.is_empty() && !acc_ui.password.is_empty() {
                        net.send(ClientMsg::Login {
                            email: acc_ui.email.clone(),
                            password: acc_ui.password.clone(),
                            device_info: Some(DeviceInfo::detect()),
                        });
                    }
                }
                NetEvent::Disconnected => {
                    if connected {
                        // TODO #2: Market items should be server-authoritative, don't refund on disconnect
                        for (_, (item, qty)) in posted.drain() {
                            if let Some(slot) = g.inv.get_mut(item as usize) {
                                *slot += qty;
                            }
                        }
                    }
                    connected = false;
                    my_id = None;
                    others.clear();
                    market.clear();
                    online = 0;
                }
                NetEvent::Msg(m) => match m {
                    ServerMsg::Welcome { id, version } => {
                        my_id = Some(id);
                        if version != CLIENT_VERSION {
                            version_mismatch = Some(version);
                        }
                    }
                    ServerMsg::Snapshot { players } => {
                        online = players.len();
                        // Update Discord RPC with online count
                        discord_rpc.update(
                            &format!("Online: {}", online),
                            "Playing Pixel Village",
                            Some(online)
                        );
                        let mut seen = Vec::new();
                        for p in players {
                            if Some(p.id) == my_id {
                                continue;
                            }
                            seen.push(p.id);
                            match others.get_mut(&p.id) {
                                Some(o) => o.st = p,
                                None => {
                                    others.insert(p.id, Other { dx: p.x, dy: p.y, st: p });
                                }
                            }
                        }
                        others.retain(|id, _| seen.contains(id));
                    }
                    ServerMsg::Dead { idx, left } => g.map.set_dead_cell(idx, now + left as f64),
                    ServerMsg::World { dead } => {
                        if dead.is_empty() {
                            for n in &mut g.map.nodes {
                                n.dead_until = 0.0;
                                n.hp = Map::max_hp(n.kind);
                            }
                        } else {
                            for (idx, left) in dead {
                                g.map.set_dead_cell(idx, now + left as f64);
                            }
                        }
                    }
                    ServerMsg::Market { offers } => market = offers,
                    ServerMsg::Board { score, fishers } => {
                        board_score = score;
                        board_fish = fishers;
                    }
                    ServerMsg::Posted { offer } => {
                        posted.insert(offer.id, (offer.item, offer.qty));
                        g.say(texts.offer_posted, now);
                    }
                    ServerMsg::Sold { id, gold } => {
                        posted.remove(&id);
                        // TODO #29: Gold should be server-authoritative
                        g.gold += gold;
                        g.say(&format!("{} +{gold} {}", texts.offer_sold, texts.gold_label), now);
                        audio.play("coin");
                    }
                    ServerMsg::Withdrawn { offer } => {
                        posted.remove(&offer.id);
                        g.inv[(offer.item as usize).min(NI - 1)] += offer.qty;
                        g.say(texts.offer_withdrawn, now);
                    }
                    ServerMsg::Bought { offer } => {
                        // TODO #29: Gold should be server-authoritative
                        g.gold = g.gold.saturating_sub(offer.price);
                        g.inv[(offer.item as usize).min(NI - 1)] += offer.qty;
                        g.say(&format!("{}: {} ×{}", texts.bought, texts.item_names[(offer.item as usize).min(NI - 1)], offer.qty), now);
                    }
                    ServerMsg::Err { text } => {
                        let is_disconnect_err = text.contains("Технічні роботи")
                            || text.contains("технічні роботи")
                            || text.starts_with("Ви заблоковані")
                            || text.starts_with("Вас було відключено")
                            || text.starts_with("Вас відключено");
                        let translated = translate_messages::translate_message(&text, texts).to_string();
                        if is_disconnect_err {
                            game_state.menu.notice = Some(translated);
                            game_state.in_game = false;
                            game_state.menu.state = MenuState::MainMenu;
                            connected = false;
                            my_id = None;
                            others.clear();
                            market.clear();
                            online = 0;
                        } else {
                            g.say(&translated, now);
                        }
                    }
                    ServerMsg::Chat { sender, role, text } => {
                        chat_log.push((sender, role, text, now));
                        if chat_log.len() > 30 {
                            let excess = chat_log.len() - 30;
                            chat_log.drain(0..excess);
                        }
                    }
                    ServerMsg::Whisper { from, to, text } => {
                        chat_log.push((format!("{} → {}", from, to), "whisper".to_string(), text, now));
                        if chat_log.len() > 30 {
                            let excess = chat_log.len() - 30;
                            chat_log.drain(0..excess);
                        }
                    }
                    ServerMsg::DailyState { state } => daily_state = state,
                    ServerMsg::RewardGold { gold, reason } => {
                        g.gold += gold;
                        g.say(&reason, now);
                        audio.play("coin");
                    }
                    ServerMsg::WorldEvent { kind, title, secs_left } => {
                        if kind.is_empty() {
                            g.active_event = None;
                        } else {
                            g.active_event = Some((kind, title, now + secs_left as f64));
                            audio.play("coin");
                        }
                    }
                    ServerMsg::AuthSuccess { account } => {
                        let is_first = acc_ui.active.is_none();
                        acc_ui.active = Some(account.clone());
                        acc_ui.username = account.username.clone();
                        acc_ui.status = Some(format!("Успішний вхід як {}", account.username));
                        name = account.username.clone();
                        g.gold = account.gold;
                        g.caught = account.fish;
                        g.biggest = account.big_fish;
                        g.houses = account.houses;
                        for (i, v) in account.inventory.iter().enumerate().take(NI) {
                            g.inv[i] = *v;
                        }
                        for (i, v) in account.tools.iter().enumerate().take(NT) {
                            g.tools[i] = *v;
                        }
                        if is_first && account.x > 0.0 && account.y > 0.0 {
                            g.x = account.x;
                            g.y = account.y;
                        }
                        save::store_account_creds(&save::AccountCredentials {
                            email: account.email.clone(),
                            password: acc_ui.password.clone(),
                            username: account.username.clone(),
                        });
                        save::store(&snapshot(&g, now, &name, &posted));
                        g.say(&format!("Вхід: {}", account.username), now);
                    }
                    ServerMsg::AuthFailed { reason } => {
                        acc_ui.status = Some(format!("Помилка: {}", reason));
                        g.say(&format!("Помилка акаунту: {}", reason), now);
                    }
                    ServerMsg::PasswordChanged => {
                        acc_ui.status = Some("Пароль успішно змінено!".to_string());
                        // Update saved credentials with the new password
                        if acc_ui.active.is_some() && !acc_ui.new_password.is_empty() {
                            acc_ui.password = acc_ui.new_password.clone();
                            save::store_account_creds(&save::AccountCredentials {
                                email: acc_ui.email.clone(),
                                password: acc_ui.password.clone(),
                                username: acc_ui.username.clone(),
                            });
                        }
                        acc_ui.new_password.clear();
                        acc_ui.mode = 0;
                        g.say("Пароль успішно змінено!", now);
                    }
                },
            }
        }

        // Перевірка стану меню (Головне меню / Налаштування перед стартом гри)
        if !game_state.in_game {
            let account_user = acc_ui.active.as_ref().map(|a| a.username.as_str());
            let action = game_state.update(&font, &mut settings, account_user, g.gold);
            audio.update_settings(
                settings.music_enabled,
                settings.sounds_enabled,
                settings.music_volume,
                settings.sound_volume,
            );
            audio.set_music_mode(audio::MusicMode::Menu);
            if let Some(act) = action {
                audio.play("click");
                match act {
                    MenuAction::Play | MenuAction::Continue | MenuAction::NewGame => {
                        game_state.menu.notice = None;
                        if acc_ui.active.is_some() {
                            game_state.in_game = true;
                            game_state.menu.state = MenuState::InGame;
                            ui.menu = false;
                            main_menu_account_open = false;
                        } else {
                            main_menu_account_open = true;
                            acc_ui.status = Some(texts.account_login_prompt.to_string());
                        }
                    }
                    MenuAction::OpenAccount => {
                        main_menu_account_open = true;
                    }
                    MenuAction::LogoutAccount => {
                        acc_ui.active = None;
                        acc_ui.password.clear();
                        acc_ui.new_password.clear();
                        acc_ui.mode = 0;
                        save::clear_account_creds();
                        acc_ui.status = Some(texts.not_logged_in.to_string());
                    }
                    MenuAction::OpenWebsite => {
                        open_url("https://pixel-village.online");
                    }
                    MenuAction::Quit => {
                        if acc_ui.active.is_some() {
                            net.send(ClientMsg::SaveAccount {
                                gold: g.gold,
                                score: g.score(),
                                fish: g.caught,
                                big_fish: g.biggest,
                                inventory: g.inv.to_vec(),
                                tools: g.tools.to_vec(),
                                houses: g.houses,
                                x: g.x,
                                y: g.y,
                            });
                        }
                        save::store(&snapshot(&g, now, &name, &posted));
                        break;
                    }
                    _ => {}
                }
            }

            if game_state.should_quit {
                if acc_ui.active.is_some() {
                    net.send(ClientMsg::SaveAccount {
                        gold: g.gold,
                        score: g.score(),
                        fish: g.caught,
                        big_fish: g.biggest,
                        inventory: g.inv.to_vec(),
                        tools: g.tools.to_vec(),
                        houses: g.houses,
                        x: g.x,
                        y: g.y,
                    });
                }
                save::store(&snapshot(&g, now, &name, &posted));
                break;
            }

            if main_menu_account_open {
                // Затемнений фон для модального вікна акаунту
                draw_rectangle(0.0, 0.0, sw, sh, ha(0x000000, 0.78));

                // Обробка кліків по кнопках форми акаунту
                for (_id, ph, pos) in pointers() {
                    if ph == Ph::Start {
                        if let Some(c) = ui.hit(pos) {
                            cmds.push(c);
                        }
                    }
                }

                // Введення тексту в поля акаунту
                handle_account_typing(&mut acc_ui, &mut cmds);

                // Виконання команд акаунту
                for c in cmds.drain(..) {
                    match c {
                        Cmd::KbChar(ch) => {
                            let actual = if vkb.shift && ch.is_ascii_alphabetic() {
                                ch.to_ascii_uppercase()
                            } else {
                                ch
                            };
                            apply_vkb_char_to_account(&mut acc_ui, actual);
                        }
                        Cmd::KbBackspace => apply_vkb_backspace_to_account(&mut acc_ui),
                        Cmd::KbShift => vkb.shift = !vkb.shift,
                        Cmd::KbSymbols => vkb.symbols = !vkb.symbols,
                        Cmd::KbDone => {
                            vkb.open = false;
                            macroquad::miniquad::window::show_keyboard(false);
                        }
                        Cmd::KbPaste => apply_vkb_paste_to_account(&mut acc_ui),
                        other => {
                            if is_mobile {
                                match other {
                                    Cmd::AccountField(_) => vkb.open = true,
                                    Cmd::AccountSubmit | Cmd::AccountCodeSubmit | Cmd::AccountGoogleLogin => {
                                        vkb.open = false;
                                    }
                                    _ => {}
                                }
                            }
                            if let Some(start_game) = handle_account_cmd(other, &mut acc_ui, &net, &mut g, now) {
                                vkb.open = false;
                                macroquad::miniquad::window::show_keyboard(false);
                                if start_game {
                                    if acc_ui.active.is_some() {
                                        game_state.in_game = true;
                                        game_state.menu.state = MenuState::InGame;
                                        ui.menu = false;
                                        main_menu_account_open = false;
                                    }
                                } else {
                                    main_menu_account_open = false;
                                }
                            }
                        }
                    }
                }

                // Малювання модальної картки акаунту
                ui.begin();
                let modal_closed = draw_account_card(
                    &mut ui,
                    &font,
                    &acc_ui,
                    g.gold,
                    g.score(),
                    g.caught,
                    g.biggest,
                    g.houses,
                    Rect::new(0.0, 0.0, sw, sh),
                    fs,
                    pad,
                    now,
                    true,
                );
                if is_mobile && vkb.open && acc_ui.active.is_none() {
                    let (lbl, val, mask) = account_field_preview(&acc_ui);
                    draw_virtual_keyboard(&mut ui, &font, &vkb, lbl, val, mask, sw, sh, fs, now);
                } else if is_mobile && vkb.open && acc_ui.mode == 2 {
                    let (lbl, val, mask) = account_field_preview(&acc_ui);
                    draw_virtual_keyboard(&mut ui, &font, &vkb, lbl, val, mask, sw, sh, fs, now);
                }
                ui.finish();
                if modal_closed || is_key_pressed(KeyCode::Escape) {
                    main_menu_account_open = false;
                    vkb.open = false;
                    macroquad::miniquad::window::show_keyboard(false);
                }
            }

            next_frame().await;
            continue;
        }

        // ---------- ввод ----------
        for (id, ph, pos) in pointers() {
            match ph {
                Ph::Start => {
                    if let Some(c) = ui.hit(pos) {
                        if c == Cmd::Act {
                            act_id = Some(id);
                            if is_mobile {
                                let outcome = g.act_target(now, &mut out, texts, None);
                                spawn_hit_feedback(outcome, &mut floating_texts, now, texts);
                                if outcome != HitOutcome::None {
                                    if outcome == HitOutcome::PickupDrop {
                                        audio.play("pickup");
                                    } else {
                                        audio.play("hit");
                                    }
                                }
                            }
                        } else {
                            audio.play("click");
                            cmds.push(c);
                        }
                    } else if ui.menu {
                        if ui.panel.contains(pos) {
                            scroll_id = Some((id, pos.y));
                        }
                    } else if is_mobile && joy_id.is_none() && name_edit.is_none() && pos.x < sw * 0.45 {
                        // Джойстик для пересування на лівій стороні мобільного екрану
                        joy_id = Some(id);
                        origin = pos;
                        cur = pos;
                    } else if !ui.menu && name_edit.is_none() {
                        let wx = g.x + (pos.x - cx) / ts;
                        let wy = g.y + (pos.y - cy) / ts;
                        g.face_to(wx, wy);

                        // Удар по ресурсу або тварині
                        if let Some(target) = g.find_nearby_target(now, Some((wx, wy))) {
                            if target.dist_sq <= 3.8 {
                                let outcome = g.act_target(now, &mut out, texts, Some((target.x, target.y)));
                                spawn_hit_feedback(outcome, &mut floating_texts, now, texts);
                                if outcome != HitOutcome::None {
                                    if outcome == HitOutcome::PickupDrop {
                                        audio.play("pickup");
                                    } else {
                                        audio.play("hit");
                                    }
                                }
                            }
                        }
                    }
                }
                Ph::Move => {
                    if joy_id == Some(id) {
                        cur = pos;
                    }
                    if let Some((sid, ly)) = scroll_id {
                        if sid == id {
                            ui.scroll_target -= pos.y - ly;
                            ui.scroll = ui.scroll_target;
                            scroll_id = Some((sid, pos.y));
                        }
                    }
                }
                Ph::End => {
                    if joy_id == Some(id) {
                        joy_id = None;
                    }
                    if act_id == Some(id) {
                        act_id = None;
                    }
                    if matches!(scroll_id, Some((sid, _)) if sid == id) {
                        scroll_id = None;
                    }
                }
            }
        }
        if ui.menu {
            let raw_wy = mouse_wheel().1;
            if raw_wy.abs() > 0.01 {
                // На Windows miniquad передає WHEEL_DELTA (±120) за один клік коліщатка
                let normalized = if raw_wy.abs() >= 24.0 {
                    raw_wy / 120.0
                } else {
                    raw_wy.clamp(-3.0, 3.0)
                };
                ui.scroll_target -= normalized * 52.0;
            }
            ui.scroll += (ui.scroll_target - ui.scroll) * (dt * 10.0).min(1.0);
            if (ui.scroll_target - ui.scroll).abs() < 0.2 {
                ui.scroll = ui.scroll_target;
            }
        }
        let typing = (ui.menu && ui.tab == 5) || name_edit.is_some() || chat_open;
        if ui.menu && ui.tab == 5 {
            if acc_ui.active.is_none() {
                // Автоматично обираємо коректне активне поле для поточного режиму
                match acc_ui.mode {
                    0 => if acc_ui.active_field != 0 && acc_ui.active_field != 1 { acc_ui.active_field = 0; },
                    1 => if acc_ui.active_field != 0 && acc_ui.active_field != 1 && acc_ui.active_field != 2 { acc_ui.active_field = 2; },
                    3 => acc_ui.active_field = 4,
                    _ => {}
                }
                let ctrl_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
                if ctrl_down && is_key_pressed(KeyCode::V) {
                    if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                        let clean = text.trim();
                        match acc_ui.active_field {
                            0 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.email.chars().count() < 64 {
                                        acc_ui.email.push(c);
                                    }
                                }
                            }
                            1 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.password.chars().count() < 32 {
                                        acc_ui.password.push(c);
                                    }
                                }
                            }
                            2 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.username.chars().count() < 20 {
                                        acc_ui.username.push(c);
                                    }
                                }
                            }
                            3 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.new_password.chars().count() < 32 {
                                        acc_ui.new_password.push(c);
                                    }
                                }
                            }
                            4 => {
                                acc_ui.code.clear();
                                for c in clean.chars() {
                                    if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                                        for uc in c.to_uppercase() {
                                            acc_ui.code.push(uc);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                while let Some(c) = get_char_pressed() {
                    if !c.is_control() && !ctrl_down {
                        match acc_ui.active_field {
                            0 => if acc_ui.email.chars().count() < 64 { acc_ui.email.push(c); },
                            1 => if acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); },
                            2 => if acc_ui.username.chars().count() < 20 { acc_ui.username.push(c); },
                            4 => if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                                for uc in c.to_uppercase() {
                                    acc_ui.code.push(uc);
                                }
                            },
                            _ => {}
                        }
                    }
                }
                if is_key_pressed(KeyCode::Backspace) {
                    match acc_ui.active_field {
                        0 => { acc_ui.email.pop(); },
                        1 => { acc_ui.password.pop(); },
                        2 => { acc_ui.username.pop(); },
                        4 => { acc_ui.code.pop(); },
                        _ => {}
                    }
                }
                if is_key_pressed(KeyCode::Tab) {
                    if acc_ui.mode == 0 {
                        acc_ui.active_field = if acc_ui.active_field == 0 { 1 } else { 0 };
                    } else if acc_ui.mode == 1 {
                        acc_ui.active_field = match acc_ui.active_field {
                            2 => 0,
                            0 => 1,
                            _ => 2,
                        };
                    } else if acc_ui.mode == 3 {
                        acc_ui.active_field = 4;
                    }
                }
                if is_key_pressed(KeyCode::Enter) {
                    if acc_ui.mode == 3 {
                        cmds.push(Cmd::AccountCodeSubmit);
                    } else {
                        cmds.push(Cmd::AccountSubmit);
                    }
                }
            } else if acc_ui.mode == 2 {
                // Change password mode: 1 = old password, 3 = new password
                if acc_ui.active_field != 1 && acc_ui.active_field != 3 {
                    acc_ui.active_field = 1;
                }
                let ctrl_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
                if ctrl_down && is_key_pressed(KeyCode::V) {
                    if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                        let clean = text.trim();
                        match acc_ui.active_field {
                            0 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.email.chars().count() < 64 {
                                        acc_ui.email.push(c);
                                    }
                                }
                            }
                            1 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.password.chars().count() < 32 {
                                        acc_ui.password.push(c);
                                    }
                                }
                            }
                            2 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.username.chars().count() < 20 {
                                        acc_ui.username.push(c);
                                    }
                                }
                            }
                            3 => {
                                for c in clean.chars() {
                                    if !c.is_control() && acc_ui.new_password.chars().count() < 32 {
                                        acc_ui.new_password.push(c);
                                    }
                                }
                            }
                            4 => {
                                acc_ui.code.clear();
                                for c in clean.chars() {
                                    if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                                        for uc in c.to_uppercase() {
                                            acc_ui.code.push(uc);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                while let Some(c) = get_char_pressed() {
                    if !c.is_control() && !ctrl_down {
                        match acc_ui.active_field {
                            1 => if acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); },
                            3 => if acc_ui.new_password.chars().count() < 32 { acc_ui.new_password.push(c); },
                            _ => {}
                        }
                    }
                }
                if is_key_pressed(KeyCode::Backspace) {
                    match acc_ui.active_field {
                        1 => { acc_ui.password.pop(); },
                        3 => { acc_ui.new_password.pop(); },
                        _ => {}
                    }
                }
                if is_key_pressed(KeyCode::Tab) {
                    acc_ui.active_field = if acc_ui.active_field == 1 { 3 } else { 1 };
                }
                if is_key_pressed(KeyCode::Enter) {
                    cmds.push(Cmd::AccountChangePassword);
                }
            }
        } else if let Some(buf) = name_edit.as_mut() {
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && buf.chars().count() < 16 {
                    buf.push(c);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                buf.pop();
            }
            if is_key_pressed(KeyCode::Enter) {
                cmds.push(Cmd::NameOk);
            }
        } else if chat_open {
            let ctrl_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            if ctrl_down && is_key_pressed(KeyCode::V) {
                if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                    for c in text.trim().chars() {
                        if !c.is_control() && chat_input.chars().count() < 160 {
                            chat_input.push(c);
                        }
                    }
                }
            }
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && !ctrl_down && chat_input.chars().count() < 160 {
                    chat_input.push(c);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                chat_input.pop();
            }
            if is_key_pressed(KeyCode::Escape) {
                chat_open = false;
                chat_input.clear();
            }
            if is_key_pressed(KeyCode::Enter) {
                cmds.push(Cmd::ChatSend);
            }
        } else {
            while get_char_pressed().is_some() {}
            if !ui.menu && is_key_pressed(KeyCode::Enter) {
                cmds.push(Cmd::ChatToggle);
            }
        }
        for (key, c) in [
            (KeyCode::F, Cmd::Eat),
            (KeyCode::R, Cmd::Drink),
            (KeyCode::G, Cmd::Dig),
            (KeyCode::T, Cmd::Tame),
            (KeyCode::B, Cmd::Boat),
            (KeyCode::Y, Cmd::Bridge),
            (KeyCode::Key1, Cmd::Quick(0)),
            (KeyCode::Key2, Cmd::Quick(1)),
            (KeyCode::Key3, Cmd::Quick(2)),
            (KeyCode::Key4, Cmd::Quick(3)),
            (KeyCode::Key5, Cmd::Quick(4)),
        ] {
            if !typing && is_key_pressed(key) {
                cmds.push(c);
            }
        }
        // Обробка зміни клавіші в режимі ребінду
        if let Some(action) = ui.rebinding {
            if let Some(key) = get_last_key_pressed() {
                if key == KeyCode::Escape {
                    ui.rebinding = None;
                } else {
                    let k_name = key_name(key);
                    settings.keybindings.set_key_for_action(action, k_name.to_string());
                    save_settings(&settings);
                    ui.rebinding = None;
                    audio.play("craft");
                }
            }
        }

        if !typing && settings.keybindings.is_inventory_pressed() {
            cmds.push(Cmd::Inventory);
        }
        if !typing && settings.keybindings.is_craft_pressed() {
            cmds.push(Cmd::CraftMenu);
        }
        if !typing && settings.keybindings.is_eat_pressed() {
            cmds.push(Cmd::Eat);
        }
        if !typing && settings.keybindings.is_drink_pressed() {
            cmds.push(Cmd::Drink);
        }
        if !typing && settings.keybindings.is_dig_pressed() {
            cmds.push(Cmd::Dig);
        }
        if !typing && settings.keybindings.is_menu_pressed() {
            cmds.push(if ui.menu { Cmd::Close } else { Cmd::Menu });
        }
        if !typing && is_key_pressed(KeyCode::Escape) {
            cmds.push(if ui.menu { Cmd::Close } else { Cmd::Settings });
        }
        // ---------- ввод ----------
        let typing = name_edit.is_some() || (ui.menu && ui.rebinding.is_none()) || chat_open;
        for c in cmds {
            match c {
                Cmd::Eat => g.eat(now, texts),
                Cmd::Drink => g.drink(now, texts),
                Cmd::Dig => g.dig(now, texts),
                Cmd::Tame => g.tame(now, texts),
                Cmd::Boat => g.boat_toggle(now, texts),
                // TODO #30: Bridges/fires/furnaces should sync via server
                Cmd::Bridge => g.bridge(now, texts),
                Cmd::Menu => {
                    ui.menu = !ui.menu;
                    ui.reset_scroll();
                }
                Cmd::Inventory => {
                    if ui.menu && ui.tab == 0 {
                        ui.menu = false;
                    } else {
                        ui.menu = true;
                        ui.tab = 0; // Відкрити вкладку "Інвентар"
                        ui.reset_scroll();
                    }
                }
                Cmd::CraftMenu => {
                    if ui.menu && ui.tab == 1 {
                        ui.menu = false;
                    } else {
                        ui.menu = true;
                        ui.tab = 1; // Відкрити вкладку "Крафт"
                        ui.reset_scroll();
                    }
                }
                Cmd::Settings => {
                    ui.menu = true;
                    ui.tab = 4; // Відкрити вкладку "Налаштування"
                    ui.settings_subtab = 0;
                    ui.rebinding = None;
                    ui.reset_scroll();
                }
                Cmd::SettingsSubtab(s) => {
                    ui.settings_subtab = s;
                    ui.rebinding = None;
                }
                Cmd::Rebind(action) => {
                    if ui.rebinding == Some(action) {
                        ui.rebinding = None;
                    } else {
                        ui.rebinding = Some(action);
                    }
                }
                Cmd::ResetKeybinds => {
                    settings.keybindings = Default::default();
                    save_settings(&settings);
                    ui.rebinding = None;
                    audio.play("craft");
                }
                Cmd::Close => {
                    ui.menu = false;
                    ui.rebinding = None;
                }
                Cmd::Quit => {
                    // Зберігаємо гру та повертаємося в головне меню
                    if acc_ui.active.is_some() {
                        net.send(ClientMsg::SaveAccount {
                            gold: g.gold,
                            score: g.score(),
                            fish: g.caught,
                            big_fish: g.biggest,
                            inventory: g.inv.to_vec(),
                            tools: g.tools.to_vec(),
                            houses: g.houses,
                            x: g.x,
                            y: g.y,
                        });
                    }
                    save::store(&snapshot(&g, now, &name, &posted));
                    save_settings(&settings);
                    game_state.show_menu();
                    ui.menu = false;
                }
                Cmd::ChangeLanguage => {
                    settings.language = settings.language.next();
                    save_settings(&settings);
                }
                Cmd::ToggleMusic => {
                    settings.music_enabled = !settings.music_enabled;
                    audio.update_settings(settings.music_enabled, settings.sounds_enabled, settings.music_volume, settings.sound_volume);
                    save_settings(&settings);
                }
                Cmd::ToggleSound => {
                    settings.sounds_enabled = !settings.sounds_enabled;
                    audio.update_settings(settings.music_enabled, settings.sounds_enabled, settings.music_volume, settings.sound_volume);
                    save_settings(&settings);
                }
                Cmd::MusicVolume(v) => {
                    settings.music_volume = (settings.music_volume + v).clamp(0.0, 1.0);
                    audio.update_settings(settings.music_enabled, settings.sounds_enabled, settings.music_volume, settings.sound_volume);
                    save_settings(&settings);
                }
                Cmd::SoundVolume(v) => {
                    settings.sound_volume = (settings.sound_volume + v).clamp(0.0, 1.0);
                    audio.update_settings(settings.music_enabled, settings.sounds_enabled, settings.music_volume, settings.sound_volume);
                    save_settings(&settings);
                }
                Cmd::Tab(t) => {
                    ui.tab = t;
                    ui.reset_scroll();
                }
                Cmd::Craft(i) => {
                    g.craft(i, now, texts);
                    out.push(ClientMsg::QuestProgress { kind: 2, amount: 1 });
                }
                Cmd::UpgradeTown => {
                    if g.upgrade_town(now) {
                        save::store(&snapshot(&g, now, &name, &posted));
                    }
                }
                Cmd::Quick(j) => {
                    if let Some(&i) = g.quick_list(now).get(j) {
                        g.craft(i, now, texts);
                        out.push(ClientMsg::QuestProgress { kind: 2, amount: 1 });
                    }
                }
                Cmd::MktItem(d) => ui.mk_item = ((ui.mk_item as i32 + d).rem_euclid(NI as i32)) as usize,
                Cmd::MktQty(d) => ui.mk_qty = ((ui.mk_qty as i32 + d).clamp(1, 99)) as u32,
                Cmd::MktPrice(d) => {
                    let step = (ui.mk_price / 10).max(1) as i32;
                    ui.mk_price = ((ui.mk_price as i32 + d * step).clamp(1, 9999)) as u32;
                }
                Cmd::MktPost => {
                    if !connected || my_id.is_none() {
                        g.say(texts.market_online_only, now);
                    } else if g.inv[ui.mk_item] < ui.mk_qty {
                        g.say(texts.not_enough_items, now);
                    } else {
                        // TODO #27: Track in-flight posts, refund on ServerMsg::Err
                        g.inv[ui.mk_item] -= ui.mk_qty;
                        out.push(ClientMsg::Post { item: ui.mk_item as u8, qty: ui.mk_qty, price: ui.mk_price });
                        out.push(ClientMsg::QuestProgress { kind: 2, amount: 1 });
                    }
                }
                Cmd::MktBuy(id) => {
                    if let Some(o) = market.iter().find(|o| o.id == id) {
                        if g.gold < o.price {
                            g.say(texts.not_enough_gold, now);
                        } else {
                            out.push(ClientMsg::Buy { id });
                        }
                    }
                }
                Cmd::MktWithdraw(id) => out.push(ClientMsg::Withdraw { id }),
                Cmd::NameOpen => {
                    name_edit = Some(name.clone());
                    ui.menu = false;
                }
                Cmd::Key(ch) => {
                    if let Some(b) = name_edit.as_mut() {
                        if b.chars().count() < 16 {
                            b.push(if b.is_empty() { ch.to_uppercase().next().unwrap_or(ch) } else { ch });
                        }
                    }
                }
                Cmd::Space => {
                    if let Some(b) = name_edit.as_mut() {
                        if !b.is_empty() && !b.ends_with(' ') && b.chars().count() < 16 {
                            b.push(' ');
                        }
                    }
                }
                Cmd::Back => {
                    if let Some(b) = name_edit.as_mut() {
                        b.pop();
                    }
                }
                Cmd::Lang => kb_lang = (kb_lang + 1) % 3,
                Cmd::NameOk => {
                    if let Some(b) = name_edit.take() {
                        let n = b.trim().to_string();
                        if n.is_empty() {
                            name_edit = Some(b);
                        } else {
                            name = n.clone();
                            net.send(ClientMsg::Join {
                                name: n,
                                device_info: Some(DeviceInfo::detect()),
                            });
                            save::store(&snapshot(&g, now, &name, &posted));
                        }
                    }
                }
                Cmd::Act => {}
                Cmd::AccountField(f) => {
                    acc_ui.active_field = f;
                    if is_mobile {
                        vkb.open = true;
                    }
                    macroquad::miniquad::window::show_keyboard(true);
                }
                Cmd::AccountSwitchModeTab(m) => {
                    acc_ui.mode = m;
                    acc_ui.active_field = match m {
                        0 => 0,
                        1 => 2,
                        3 => 4,
                        _ => 0,
                    };
                    acc_ui.status = None;
                }
                Cmd::AccountGoogleLogin => {
                    if start_native_google_sign_in() {
                        acc_ui.status = Some("Google Sign-In...".to_string());
                    } else {
                        open_url("https://pixel-village.online/cabinet");
                        acc_ui.mode = 3;
                        acc_ui.active_field = 4;
                        acc_ui.status = Some("Відкрито кабінет у браузері. Увійдіть через Google та введіть 6-значний код:".to_string());
                    }
                }
                Cmd::AccountCodeSubmit => {
                    let clean_code = acc_ui.code.trim();
                    if clean_code.is_empty() {
                        acc_ui.status = Some("Помилка: Введіть 6-значний код з кабінету".to_string());
                    } else {
                        acc_ui.status = Some("Перевірка коду...".to_string());
                        net.send(ClientMsg::CodeLogin {
                            code: clean_code.to_string(),
                            device_info: Some(DeviceInfo::detect()),
                        });
                    }
                }
                Cmd::AccountPasteCode => {
                    if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                        let clean = text.trim();
                        acc_ui.code.clear();
                        for c in clean.chars() {
                            if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                                for uc in c.to_uppercase() {
                                    acc_ui.code.push(uc);
                                }
                            }
                        }
                        if acc_ui.code.is_empty() {
                            acc_ui.status = Some("Буфер обміну порожній або не містить коду".to_string());
                        } else {
                            acc_ui.status = Some(format!("Вставлено код: {}", acc_ui.code));
                        }
                    } else {
                        acc_ui.status = Some("Не вдалося отримати текст з буфера".to_string());
                    }
                }
                Cmd::AccountSubmit => {
                    if acc_ui.mode == 0 {
                        // Login
                        if acc_ui.email.trim().is_empty() || acc_ui.password.is_empty() {
                            acc_ui.status = Some("Помилка: Заповніть пошту та пароль".to_string());
                        } else {
                            acc_ui.status = Some("Авторизація...".to_string());
                            net.send(ClientMsg::Login {
                                email: acc_ui.email.trim().to_string(),
                                password: acc_ui.password.clone(),
                                device_info: Some(DeviceInfo::detect()),
                            });
                        }
                    } else {
                        // Register
                        if acc_ui.email.trim().is_empty() || acc_ui.password.is_empty() || acc_ui.username.trim().is_empty() {
                            acc_ui.status = Some("Помилка: Заповніть всі поля".to_string());
                        } else if acc_ui.password.len() < 6 {
                            acc_ui.status = Some("Помилка: Пароль має містити щонайменше 6 символів".to_string());
                        } else {
                            acc_ui.status = Some("Реєстрація акаунту...".to_string());
                            net.send(ClientMsg::Register {
                                email: acc_ui.email.trim().to_string(),
                                username: acc_ui.username.trim().to_string(),
                                password: acc_ui.password.clone(),
                                device_info: Some(DeviceInfo::detect()),
                            });
                        }
                    }
                }
                Cmd::AccountLogout => {
                    acc_ui.active = None;
                    acc_ui.password.clear();
                    acc_ui.new_password.clear();
                    acc_ui.mode = 0;
                    save::clear_account_creds();
                    acc_ui.status = Some("Ви вийшли з акаунту".to_string());
                    g.say("Ви вийшли з акаунту", now);
                }
                Cmd::ReportSelect(pid) => {
                    if let Some(peer) = others.get(&pid) {
                        ui.report_target = Some((pid, peer.st.name.clone()));
                    }
                }
                Cmd::ReportSend(idx) => {
                    if idx == 255 {
                        ui.report_target = None;
                    } else if let Some((_, target_name)) = ui.report_target.take() {
                        let reasons = [
                            "Чіти / Порушення правил",
                            "Спам / Образи",
                            "Гріферство / Перешкода грі",
                            "Інше порушення",
                        ];
                        let reason = reasons.get(idx as usize).copied().unwrap_or("Порушення правил");
                        net.send(ClientMsg::Report {
                            target: target_name,
                            reason: reason.to_string(),
                        });
                    }
                }
                Cmd::AccountChangePassword => {
                    if acc_ui.mode == 2 {
                        if acc_ui.password.is_empty() || acc_ui.new_password.is_empty() {
                            acc_ui.status = Some("Помилка: Заповніть старий і новий пароль".to_string());
                        } else if acc_ui.new_password.len() < 6 {
                            acc_ui.status = Some("Помилка: Новий пароль має містити щонайменше 6 символів".to_string());
                        } else {
                            acc_ui.status = Some("Зміна пароля...".to_string());
                            net.send(ClientMsg::ChangePassword {
                                old_password: acc_ui.password.clone(),
                                new_password: acc_ui.new_password.clone(),
                            });
                        }
                    } else {
                        acc_ui.mode = 2;
                        acc_ui.active_field = 1;
                        acc_ui.new_password.clear();
                        acc_ui.status = None;
                    }
                }
                Cmd::AccountSaveCloud => {
                    if acc_ui.active.is_some() {
                        net.send(ClientMsg::SaveAccount {
                            gold: g.gold,
                            score: g.score(),
                            fish: g.caught,
                            big_fish: g.biggest,
                            inventory: g.inv.to_vec(),
                            tools: g.tools.to_vec(),
                            houses: g.houses,
                            x: g.x,
                            y: g.y,
                        });
                        acc_ui.status = Some("Прогрес надіслано в хмару!".to_string());
                        g.say("Прогрес збережено в хмару!", now);
                    }
                }
                Cmd::AccountStartGame | Cmd::AccountCloseModal => {
                    // Ці команди обробляються тільки в головному меню
                }
                Cmd::ChatToggle => {
                    chat_open = !chat_open;
                    if is_mobile {
                        vkb.open = chat_open;
                    }
                    macroquad::miniquad::window::show_keyboard(chat_open);
                    if !chat_open {
                        chat_input.clear();
                    }
                }
                Cmd::ChatSend => {
                    let t = chat_input.trim().to_string();
                    if !t.is_empty() {
                        out.push(ClientMsg::Chat { text: t });
                    }
                    chat_input.clear();
                    chat_open = false;
                    vkb.open = false;
                    macroquad::miniquad::window::show_keyboard(false);
                }
                Cmd::ClaimDaily => out.push(ClientMsg::ClaimDaily),
                Cmd::ClaimQuest(idx) => out.push(ClientMsg::ClaimQuest { idx }),
                Cmd::KbChar(ch) => {
                    let actual = if vkb.shift && ch.is_ascii_alphabetic() {
                        ch.to_ascii_uppercase()
                    } else {
                        ch
                    };
                    if chat_open {
                        if chat_input.chars().count() < 120 {
                            chat_input.push(actual);
                        }
                    } else if ui.menu && ui.tab == 5 {
                        apply_vkb_char_to_account(&mut acc_ui, actual);
                    }
                }
                Cmd::KbBackspace => {
                    if chat_open {
                        chat_input.pop();
                    } else if ui.menu && ui.tab == 5 {
                        apply_vkb_backspace_to_account(&mut acc_ui);
                    }
                }
                Cmd::KbShift => vkb.shift = !vkb.shift,
                Cmd::KbSymbols => vkb.symbols = !vkb.symbols,
                Cmd::KbDone => {
                    vkb.open = false;
                    macroquad::miniquad::window::show_keyboard(false);
                }
                Cmd::KbPaste => {
                    if chat_open {
                        if let Some(txt) = macroquad::miniquad::window::clipboard_get() {
                            for c in txt.trim().chars() {
                                if !c.is_control() && chat_input.chars().count() < 120 {
                                    chat_input.push(c);
                                }
                            }
                        }
                    } else if ui.menu && ui.tab == 5 {
                        apply_vkb_paste_to_account(&mut acc_ui);
                    }
                }
            }
        }

        let mut dir = Vec2::ZERO;
        if typing {
            // пока вводим имя або відкрите меню, персонаж стоїть
        } else {
            if is_key_down(KeyCode::Left) || settings.keybindings.is_left_down() {
                dir.x -= 1.0;
            }
            if is_key_down(KeyCode::Right) || settings.keybindings.is_right_down() {
                dir.x += 1.0;
            }
            if is_key_down(KeyCode::Up) || settings.keybindings.is_up_down() {
                dir.y -= 1.0;
            }
            if is_key_down(KeyCode::Down) || settings.keybindings.is_down_down() {
                dir.y += 1.0;
            }
        }
        if dir != Vec2::ZERO {
            dir = dir.normalize();
        } else if is_mobile && joy_id.is_some() {
            let v = (cur - origin) / ring_r;
            if v.length() > 0.2 {
                dir = v.clamp_length_max(1.0);
            }
        }
        let (mx, my) = mouse_position();
        let in_minimap_area = mx >= sw - base * 0.2 - pad - 10.0 && my <= pad + base * 0.2 + fs * 6.0;
        let mouse_act = !is_mobile && !ui.menu && name_edit.is_none() && !in_minimap_area && is_mouse_button_down(MouseButton::Left);
        let mut hold = !typing && (settings.keybindings.is_action_down() || is_key_down(KeyCode::Space) || mouse_act || act_id.is_some());
        if typing {
            dir = Vec2::ZERO;
        } else if autoplay {
            if g.hunger < 45.0 {
                g.eat(now, texts);
            }
            if g.thirst < 45.0 {
                g.drink(now, texts);
            }
            autoplay_craft_timer += dt;
            if autoplay_craft_timer > 6.0 {
                autoplay_craft_timer = 0.0;
                for ri in [0usize, 1, 2, 3, 4, 8, 9] {
                    if let Some(r) = RECIPES.get(ri) {
                        if g.can_craft(r, now) {
                            g.craft(ri, now, texts);
                            break;
                        }
                    }
                }
            }

            let cur_pos = vec2(g.x, g.y);
            if cur_pos.distance(autoplay_last_pos) < 0.08 * dt * 20.0 {
                autoplay_stuck_timer += dt;
                if autoplay_stuck_timer > 1.8 {
                    autoplay_wander_angle += 2.1;
                    autoplay_stuck_timer = 0.0;
                }
            } else {
                autoplay_stuck_timer = 0.0;
            }
            autoplay_last_pos = cur_pos;

            let mut target: Option<(Vec2, f32)> = None;
            if let Some(m) = g.mobs.iter().filter(|m| m.hp > 0.0).min_by(|a, b| {
                cur_pos.distance(vec2(a.x, a.y)).partial_cmp(&cur_pos.distance(vec2(b.x, b.y))).unwrap_or(std::cmp::Ordering::Equal)
            }) {
                let d = cur_pos.distance(vec2(m.x, m.y));
                if d < 5.0 {
                    target = Some((vec2(m.x, m.y), d));
                }
            }
            if target.is_none() {
                let mut best_d = 35.0f32;
                for n in &g.map.nodes {
                    if n.hp == 0 || n.dead_until > now {
                        continue;
                    }
                    if !matches!(n.kind, Kind::Tree | Kind::Rock | Kind::Bush | Kind::FeOre | Kind::CuOre | Kind::Coal) {
                        continue;
                    }
                    let np = vec2(n.x as f32 + 0.5, n.y as f32 + 0.5);
                    let d = cur_pos.distance(np);
                    if d < best_d {
                        best_d = d;
                        target = Some((np, d));
                    }
                }
            }
            if let Some((tp, dist)) = target {
                let v = tp - cur_pos;
                if dist > 1.15 {
                    dir = v.normalize_or_zero();
                }
                if dist < 1.65 {
                    hold = true;
                }
            } else {
                dir = vec2(autoplay_wander_angle.cos(), autoplay_wander_angle.sin());
            }
        }

        // ---------- логика ----------
        let hp_before = g.hp;
        let caught_before = g.caught;
        let dead_before = out.iter().filter(|m| matches!(m, ClientMsg::Dead { .. })).count();
        g.tick(dt, now, &Input { dir, hold }, &mut out, texts);
        if g.caught > caught_before {
            out.push(ClientMsg::QuestProgress { kind: 1, amount: g.caught - caught_before });
        }
        let dead_after = out.iter().filter(|m| matches!(m, ClientMsg::Dead { .. })).count();
        if dead_after > dead_before {
            out.push(ClientMsg::QuestProgress { kind: 0, amount: (dead_after - dead_before) as u32 });
        }
        g.particles.update(dt);
        let (px, py) = (g.x, g.y);

        // Адаптивна музика: тема дня/ночі на поверхні та окрема тема в шахті
        let is_blood_moon = g.active_event.as_ref().map(|e| e.0 == "blood_moon").unwrap_or(false);
        let desired_music = if g.in_mine {
            audio::MusicMode::Mine
        } else if is_blood_moon || g.night() > 0.35 {
            audio::MusicMode::Night
        } else {
            audio::MusicMode::Day
        };
        audio.set_music_mode(desired_music);

        // Звуки, синхронізовані з реальними діями гравця
        for sfx in g.pending_sounds.drain(..) {
            audio.play(sfx);
        }

        // Звук смерті
        if hp_before > 0.0 && g.hp > 0.0 && g.hp < hp_before && g.death_drop.is_some() {
            audio.play("death");
        }

        // Звук кроків (перший крок миттєво, далі кожні 0.28с)
        if g.moving {
            step_timer += dt;
            if step_timer >= 0.28 {
                step_timer = 0.0;
                audio.play("step");
            }
        } else {
            step_timer = 0.28;
        }

        // ---------- сеть: отправка ----------
        send_t += dt;
        stats_t += dt;
        save_t += dt;
        if save_t > 8.0 {
            save_t = 0.0;
            save::store(&snapshot(&g, now, &name, &posted));
            if acc_ui.active.is_some() {
                net.send(ClientMsg::SaveAccount {
                    gold: g.gold,
                    score: g.score(),
                    fish: g.caught,
                    big_fish: g.biggest,
                    inventory: g.inv.to_vec(),
                    tools: g.tools.to_vec(),
                    houses: g.houses,
                    x: g.x,
                    y: g.y,
                });
            }
        }
        let held = g.held();
        let cs = (px, py, g.face, g.moving, g.in_boat, g.tool(Tl::Coat), held);
        if send_t > 0.066 && (cs != last_sent || send_t > 1.0) {
            out.push(ClientMsg::Move { x: px, y: py, face: g.face, moving: g.moving, boat: g.in_boat, coat: g.tool(Tl::Coat), held });
            last_sent = cs;
            send_t = 0.0;
        }
        if stats_t > 5.0 {
            stats_t = 0.0;
            // TODO #28: Stats should be computed server-side
            out.push(ClientMsg::Stats { score: g.score(), big: g.biggest, fish: g.caught });
        }
        for m in out {
            net.send(m);
        }
        for o in others.values_mut() {
            let kk = (dt * 12.0).min(1.0);
            o.dx += (o.st.x - o.dx) * kk;
            o.dy += (o.st.y - o.dy) * kk;
        }

        // ---------- рисование мира ----------
        clear_background(hx(if g.in_mine { 0x101218 } else { 0x2b3a2b }));
        let x0 = (px - cx / ts).floor() as i32 - 1;
        let x1 = (px + cx / ts).ceil() as i32 + 1;
        let y0 = (py - cy / ts).floor() as i32 - 1;
        let y1 = (py + cy / ts).ceil() as i32 + 1;
        let scr = |tx: i32, ty: i32| (((tx as f32 - px) * ts + cx).floor(), ((ty as f32 - py) * ts + cy).floor());
        let wp = |x: f32, y: f32| (cx + (x - px) * ts, cy + (y - py) * ts);
        if g.in_mine {
            for ty in y0..=y1 {
                for tx in x0..=x1 {
                    let (sx, sy) = scr(tx, ty);
                    if tx < 0 || ty < 0 || tx >= MINE_W as i32 || ty >= MINE_W as i32 {
                        draw_rectangle(sx, sy, ts + 1.0, ts + 1.0, hx(0x101218));
                    } else {
                        draw_mine_tile(&g.mine, tx, ty, sx, sy, ts, u, now);
                    }
                }
            }
            for &(ftx, fty) in &g.mine.torches {
                let (sx, sy) = wp(ftx, fty);
                draw_mine_torch(sx, sy, u, now);
            }
        } else {
            for ty in y0..=y1 {
                for tx in x0..=x1 {
                    let (sx, sy) = scr(tx, ty);
                    if tx < 0 || ty < 0 || tx >= W as i32 || ty >= W as i32 {
                        draw_rectangle(sx, sy, ts + 1.0, ts + 1.0, hx(0x2b3a2b));
                    } else {
                        draw_tile(&g.map, tx, ty, sx, sy, ts, u, now, g.bridges.contains(&(tx, ty)));
                    }
                }
            }
            for &(mx, my) in &MINE_ENTRANCES {
                if mx >= x0 && mx <= x1 && my >= y0 && my <= y1 {
                    let (sx, sy) = scr(mx, my);
                    draw_mine_entrance(sx, sy, u, now);
                }
            }
            for i in 0..g.houses.min(24) as i32 {
                let (sx, sy) = scr(58 + i % 12, 60 - i / 12);
                draw_house(sx, sy, u);
            }
            for f in &g.furn {
                let (sx, sy) = wp(f.0, f.1);
                draw_furnace(sx, sy, u, now);
            }
            for f in &g.fires {
                let (sx, sy) = wp(f.0, f.1);
                draw_fire(sx, sy, u, now);
            }
        }
        let me_row = py.floor() as i32;
        let mut labels: Vec<(String, f32, f32, Color)> = vec![];
        // Малюємо "могилу" з речами після смерті
        if let Some((dx, dy, _, _)) = g.death_drop {
            let (sx, sy) = wp(dx, dy);
            // Мерехтливий рюкзак з речами
            let pulse = ((now * 2.0).sin() * 0.3 + 0.7) as f32;
            draw_rectangle(sx - 6.0 * u, sy - 6.0 * u, 12.0 * u, 12.0 * u, Color::new(0.6, 0.4, 0.2, pulse));
            draw_rectangle_lines(sx - 6.0 * u, sy - 6.0 * u, 12.0 * u, 12.0 * u, 1.5, Color::new(1.0, 0.8, 0.3, pulse));
            labels.push((texts.pick_up_items.into(), sx, sy - 10.0 * u, WHITE));
        }
        let swing = g.fx.as_ref().and_then(|f| {
            let p = ((now - f.t) / 0.26) as f32;
            (f.tool > 0 && (0.0..1.0).contains(&p)).then_some((f.tool, p))
        });
        let mut mob_bars: Vec<(f32, f32, f32, f32, u8)> = Vec::new();
        for pass in 0..2 {
            for ty in y0..=y1 {
                if (pass == 0) != (ty <= me_row) {
                    continue;
                }
                for tx in x0..=x1 {
                    let node_opt = if g.in_mine { g.mine.node_at(tx, ty) } else { g.map.node_at(tx, ty) };
                    if let Some(n) = node_opt {
                        let (sx, sy) = scr(tx, ty);
                        draw_node(n, sx, sy, u, now);
                    }
                }
            }
            if pass == 0 {
                if !g.in_mine {
                    for &(hx, hy) in &g.house_pos {
                        let (sx, sy) = wp(hx, hy);
                        draw_house(sx, sy, u);
                    }
                    for v in &g.villagers {
                        let (sx, sy) = wp(v.x, v.y);
                        draw_villager(v, sx, sy, u, now);
                    }
                    for m in &g.mobs {
                        let (sx, sy) = wp(m.x, m.y);
                        draw_mob(m, sx, sy, u, now);
                        let max_hp = m.max_hp();
                        let tier = if m.kind == game::MobKind::Boss { 2 } else if m.is_alpha { 1 } else { 0 };
                        let show_hp = m.dead == 0.0
                            && (tier > 0
                                || m.hp < max_hp
                                || now - m.flash < 3.5
                                || (m.x - g.x).hypot(m.y - g.y) < 3.5);
                        if show_hp {
                            mob_bars.push((sx, sy, m.hp, max_hp, tier));
                        }
                        if m.kind == game::MobKind::Pet && m.dead == 0.0 {
                            let y_off = if show_hp { 17.5 * u } else { 11.0 * u };
                            labels.push((texts.pet_friend.into(), sx, sy - y_off, WHITE));
                        }
                    }
                    for o in others.values() {
                        let (ox, oy) = wp(o.dx, o.dy);
                        let lk = Look {
                            body: hx(PLAYER_COLORS[(o.st.color as usize) % 5]),
                            face: o.st.face,
                        moving: o.st.moving,
                        coat: o.st.coat,
                        held: o.st.held,
                        boat: o.st.boat,
                        swing: None,
                    };
                    let (lx, ly) = person(ox, oy, k, now, &lk);
                    let display_name = format!("{}{}", shared::role_tag(&o.st.role), o.st.name);
                    labels.push((display_name, lx, ly, hx(shared::role_color_hex(&o.st.role))));
                    }
                }
                let lk = Look { body: my_color, face: g.face, moving: g.moving, coat: g.tool(Tl::Coat), held, boat: g.in_boat, swing };
                let (lx, ly) = person(cx, cy, k, now, &lk);
                let my_role = acc_ui.active.as_ref().map(|a| a.role.as_str()).unwrap_or("player");
                let my_display = format!("{}{}", shared::role_tag(my_role), name);
                labels.push((my_display, lx, ly, hx(shared::role_color_hex(my_role))));
            }
        }
        if let Some(f) = &g.fx {
            let (sx, sy) = wp(f.x, f.y);
            draw_fx_particles(f, sx, sy, u, now);
        }

        // Малюємо частинки з правильною конвертацією координат
        g.particles.draw(|wx, wy| wp(wx, wy), u);

        // Індикатори HP над мобами
        for (sx, sy, hp, max_hp, tier) in mob_bars {
            let bw = (if tier == 2 { 22.0 } else { 14.0 } * u).max(34.0);
            let bh = (2.2 * u).max(5.0);
            let bx = sx - bw * 0.5;
            let by = sy - if tier == 2 { 17.5 } else { 11.5 } * u;
            let frac = (hp / max_hp.max(0.01)).clamp(0.0, 1.0);
            let fill_col = if tier == 2 {
                Color::from_rgba(249, 115, 22, 255)
            } else if frac > 0.6 {
                Color::from_rgba(74, 222, 128, 255)
            } else if frac > 0.3 {
                Color::from_rgba(250, 204, 21, 255)
            } else {
                Color::from_rgba(248, 113, 113, 255)
            };
            draw_rectangle(bx - 1.0, by - 1.0, bw + 2.0, bh + 2.0, ha(0x090d14, 0.85));
            draw_rectangle(bx, by, bw, bh, ha(0x1e293b, 0.9));
            if frac > 0.0 {
                draw_rectangle(bx, by, bw * frac, bh, fill_col);
            }
            let hp_lbl = if tier == 2 {
                format!("[BOSS] {}/{}", fmt_hp(hp), fmt_hp(max_hp))
            } else if tier == 1 {
                format!("[ALPHA] {}/{}", fmt_hp(hp), fmt_hp(max_hp))
            } else {
                format!("{}/{}", fmt_hp(hp), fmt_hp(max_hp))
            };
            let hp_fs = (fs * 0.62).max(11.0);
            let lbl_col = if tier == 2 {
                Color::from_rgba(255, 140, 60, 255)
            } else if tier == 1 {
                Color::from_rgba(255, 215, 70, 255)
            } else {
                WHITE
            };
            text_c(&font, &hp_lbl, sx + 1.0, by - 2.0, hp_fs, ha(0x000000, 0.8));
            text_c(&font, &hp_lbl, sx, by - 3.0, hp_fs, lbl_col);
        }

        // Малювання плаваючих текстів (отримані ресурси та урон)
        floating_texts.retain(|ft| (now - ft.t) < 1.3);
        for ft in &floating_texts {
            let age = (now - ft.t) as f32;
            let alpha = (1.0 - age / 1.3).clamp(0.0, 1.0);
            let lift = age * 0.8;
            let (sx, sy) = wp(ft.x, ft.y - lift);
            let text_size = fs * 0.85;
            let mut col = ft.color;
            col.a = alpha;
            let shadow = Color::new(0.0, 0.0, 0.0, alpha * 0.75);
            text_c(&font, &ft.text, sx + 1.0, sy + 1.0, text_size, shadow);
            text_c(&font, &ft.text, sx, sy, text_size, col);
        }

        // Підсвітка та міцність об'єкта біля гравця
        if let Some(target) = g.find_nearby_target(now, None) {
            let (sx, sy) = wp(target.x, target.y);
            let base_r = 16.0 * u;
            draw_circle_lines(sx, sy, base_r, 1.5, ha(0x38bdf8, 0.55));

            if is_mobile {
                match target.kind {
                    TargetKind::Node(kind, _, hp, max_hp) => {
                        let pips_str = (0..max_hp).map(|i| if i < hp { "●" } else { "○" }).collect::<Vec<_>>().join(" ");
                        let node_name = match kind {
                            Kind::Tree => texts.target_tree,
                            Kind::Rock => texts.target_rock,
                            Kind::Bush => texts.target_bush,
                            Kind::BerryBush => texts.target_berry,
                            Kind::CuOre => texts.target_cu,
                            Kind::FeOre => texts.target_fe,
                            Kind::AuOre => texts.target_au,
                            _ => texts.target_resource,
                        };
                        let badge = format!("{} [{}]", node_name, pips_str);
                        let bw = text_w(&font, &badge, fs * 0.75) + 12.0;
                        draw_rectangle(sx - bw / 2.0, sy - base_r - fs * 0.85, bw, fs * 1.1, ha(0x0a0f18, 0.85));
                        text_c(&font, &badge, sx, sy - base_r - fs * 0.1, fs * 0.75, WHITE);
                    }
                    TargetKind::Mob(kind, _, hp, dead) => {
                        let mob_name = match kind {
                            MobKind::Wolf => texts.target_wolf,
                            MobKind::Bear => texts.target_bear,
                            MobKind::Deer => texts.target_deer,
                            MobKind::Fox => texts.target_fox,
                            MobKind::Rabbit => texts.target_rabbit,
                            MobKind::Pet => texts.target_pet,
                            MobKind::Boss => "Древній Хранитель",
                        };
                        let badge = if dead { format!("{} {}", texts.target_carcass, mob_name) } else { format!("{} (HP: {:.0})", mob_name, hp.max(0.0)) };
                        let bw = text_w(&font, &badge, fs * 0.75) + 12.0;
                        draw_rectangle(sx - bw / 2.0, sy - base_r - fs * 0.85, bw, fs * 1.1, ha(0x0a0f18, 0.85));
                        text_c(&font, &badge, sx, sy - base_r - fs * 0.1, fs * 0.75, WHITE);
                    }
                    _ => {}
                }
            }
        }

        // удочка, леска, поплавок
        if g.fish.ph > 0 {
            let (bx, by) = wp(g.fish.wx, g.fish.wy);
            let dip = if g.fish.ph == 2 { ((now * 16.0).sin().abs() * 5.0) as f32 * k } else { (now * 12.0).sin() as f32 * 1.5 * k };
            let hx0 = cx + (if g.face == 2 { -14.0 } else if g.face == 3 { 14.0 } else { 12.0 }) * k;
            let hy0 = cy - 4.0 * k;
            let (tipx, tipy) = (hx0 + (bx - hx0) * 0.25, hy0 - 34.0 * k);
            draw_line(hx0, hy0 + 4.0 * k, tipx, tipy, 2.5 * k, hx(0x6b4a2b));
            let sag = if g.fish.ph == 3 { 0.0 } else { 30.0 * k };
            let (mx, my) = ((tipx + bx) / 2.0, tipy.min(by) + sag);
            let mut prev = (tipx, tipy);
            for i in 1..=12 {
                let t = i as f32 / 12.0;
                let p = ((1.0 - t).powi(2) * tipx + 2.0 * (1.0 - t) * t * mx + t * t * bx, (1.0 - t).powi(2) * tipy + 2.0 * (1.0 - t) * t * my + t * t * (by + dip));
                draw_line(prev.0, prev.1, p.0, p.1, 1.0_f32.max(k), ha(0xffffff, 0.85));
                prev = p;
            }
            draw_circle(bx, by + dip, 4.0 * k, WHITE);
            draw_circle(bx, by + dip - 2.0 * k, 3.0 * k, hx(0xee3333));
            if g.fish.ph == 2 {
                draw_circle_lines(bx, by, (12.0 + ((now * 12.0) % 8.0) as f32) * k, 2.0, WHITE);
            }
        }
        // TODO #77: Redundant second foreground-node rendering loop for pass==1 removed (already drawn in pass 1 above)
        // ночь, свет костров, дождь (или атмосфера шахти)
        if g.in_mine {
            draw_rectangle(0.0, 0.0, sw, sh, ha(0x060810, 0.32));
            draw_circle(cx, cy, 42.0 * u, ha(0xffb74d, 0.12));
        } else {
            let blood_moon = g.is_event("blood_moon", now);
            let al = g.night();
            if blood_moon {
                draw_rectangle(0.0, 0.0, sw, sh, ha(0x3a0710, 0.42));
            } else if al > 0.0 {
                draw_rectangle(0.0, 0.0, sw, sh, ha(0x0a0f28, al.min(0.65)));
            }
            if al > 0.1 || blood_moon {
                for f in &g.fires {
                    let (fx, fy) = wp(f.0, f.1);
                    for (r, a) in [(44.0, 0.10), (30.0, 0.12), (16.0, 0.16)] {
                        draw_circle(fx, fy, r * u, ha(0xffaa46, a));
                    }
                }
            }
            if g.is_event("meteor_shower", now) {
                for mi in 0..8 {
                    let phase = ((now * 0.9 + mi as f64 * 0.37) % 1.0) as f32;
                    let sx_m = ((mi as f32 * 0.19 + 0.1) * sw + phase * 180.0) % sw;
                    let sy_m = phase * sh * 0.85;
                    draw_line(sx_m, sy_m, sx_m - 26.0, sy_m - 18.0, 2.2, ha(0xfef08a, 0.85));
                    draw_circle(sx_m, sy_m, 3.2, ha(0x38bdf8, 0.9));
                }
            }
            if g.rain() {
                for _ in 0..60 {
                    let (rx, ry) = (rand::gen_range(0.0, sw), rand::gen_range(0.0, sh));
                    draw_line(rx, ry, rx - 2.0, ry + 9.0 * u, 1.5, ha(0xbed2ff, 0.55));
                }
            }
        }
        if g.near_mine_portal().is_some() {
            let hint = if g.in_mine { "[Пробіл / Клік] ⬆️ Вийти на поверхню" } else { "[Пробіл / Клік] ⛏️ Увійти в шахту" };
            let hw = text_w(&font, hint, fs * 0.9) + fs * 1.4;
            draw_rectangle(cx - hw / 2.0, cy - fs * 4.5, hw, fs * 1.7, ha(0x0b0f17, 0.88));
            draw_rectangle_lines(cx - hw / 2.0, cy - fs * 4.5, hw, fs * 1.7, 1.5, hx(0xfbbf24));
            text_c(&font, hint, cx, cy - fs * 3.3, fs * 0.9, hx(0xfef08a));
        }
        for (s, x, y, col) in &labels {
            label_col(&font, s, *x, *y, ts * 0.3, *col);
        }

        // ---------- интерфейс ----------
        ui.begin();
        if let Some((ev_kind, ev_title, ev_end)) = &g.active_event {
            if *ev_end > now {
                let left = (*ev_end - now).ceil() as u32;
                let banner = format!("{}  [{:02}:{:02}]", ev_title, left / 60, left % 60);
                let bw_ev = text_w(&font, &banner, fs * 0.88) + fs * 1.8;
                let bx_ev = (sw - bw_ev) / 2.0;
                let by_ev = fs * 0.55;
                let col_border = if ev_kind == "blood_moon" { 0xef4444 } else if ev_kind == "fishing_fest" { 0x38bdf8 } else { 0xfbbf24 };
                draw_rectangle(bx_ev, by_ev, bw_ev, fs * 1.75, ha(0x0b0f17, 0.86));
                draw_rectangle_lines(bx_ev, by_ev, bw_ev, fs * 1.75, 1.5, hx(col_border));
                text_c(&font, &banner, sw / 2.0, by_ev + fs * 1.15, fs * 0.88, hx(0xfef08a));
            }
        }
        let pad = fs * 0.5;
        // полоски состояния
        let (bw, bh) = (fs * 8.5, fs * 1.25);
        for (i, (v, c, l)) in [
            (g.hunger, 0xe0933a, texts.hunger),
            (g.thirst, 0x4aa3df, texts.thirst),
            (g.energy, 0xd9c23f, texts.energy),
            (g.hp, 0xd9534f, texts.health)
        ].iter().enumerate() {
            bar(&font, pad, pad + i as f32 * (bh + 4.0), bw, bh, *v, *c, l, fs);
        }
        let mut ly = pad + 4.0 * (bh + 4.0) + fs * 0.9;
        let (status, scol) = if connected { (texts.online, 0x6fbf73) } else { ("❌", 0xd9534f) };
        draw_circle(pad + fs * 0.4, ly - fs * 0.3, fs * 0.28, hx(scol));
        text(&font, &format!("{}: {} ({})", texts.online, online.max(usize::from(connected)), status), pad + fs * 1.0, ly, fs * 0.9, WHITE);
        for o in others.values().take(5) {
            ly += fs * 1.1;
            let tag = shared::role_tag(&o.st.role);
            let col = hx(shared::role_color_hex(&o.st.role));
            text(&font, &format!("• {}{}", tag, o.st.name), pad + fs * 0.6, ly, fs * 0.85, Color::new(col.r, col.g, col.b, 0.95));
        }
        // мини-карта + очки
        let ms = base * 0.2;
        let (mx0, my0) = (sw - ms - pad, pad);
        draw_rectangle(mx0 - 3.0, my0 - 3.0, ms + 6.0, ms + 6.0, hx(0x4a3220));
        draw_texture_ex(&minimap, mx0, my0, WHITE, DrawTextureParams { dest_size: Some(vec2(ms, ms)), ..Default::default() });
        let mp = |x: f32, y: f32| (mx0 + x / W as f32 * ms, my0 + y / W as f32 * ms);
        for f in &g.fires {
            let (a, b) = mp(f.0, f.1);
            draw_rectangle(a - 1.5, b - 1.5, 3.0, 3.0, hx(0xff9020));
        }
        for o in others.values() {
            let (a, b) = mp(o.dx, o.dy);
            draw_rectangle(a - 2.0, b - 2.0, 4.0, 4.0, hx(PLAYER_COLORS[(o.st.color as usize) % 5]));
        }
        let (map_px, map_py) = if g.in_mine { g.surface_pos } else { (px, py) };
        let (a, b) = mp(map_px, map_py);
        draw_rectangle(a - 3.5, b - 3.5, 7.0, 7.0, BLACK);
        draw_rectangle(a - 2.5, b - 2.5, 5.0, 5.0, my_color);

        // Кнопка відключення від сервера (під міні-картою)
        let disconnect_btn_width = ms;
        let disconnect_btn_height = fs * 1.8;
        let disconnect_btn_x = mx0;
        let disconnect_btn_y = my0 + ms + fs * 3.5;

        let (mx, my) = mouse_position();
        let disconnect_hovered = connected && mx >= disconnect_btn_x && mx <= disconnect_btn_x + disconnect_btn_width
            && my >= disconnect_btn_y && my <= disconnect_btn_y + disconnect_btn_height;

        if connected {
            let disconnect_bg = if disconnect_hovered {
                ha(0xd94f4f, 0.85)
            } else {
                ha(0x8a3a3a, 0.7)
            };

            draw_rectangle(disconnect_btn_x, disconnect_btn_y, disconnect_btn_width, disconnect_btn_height, disconnect_bg);
            draw_rectangle_lines(disconnect_btn_x, disconnect_btn_y, disconnect_btn_width, disconnect_btn_height, 2.0, hx(0xff6060));

            let disconnect_text = texts.disconnect;
            let mut disc_fs = fs * 0.75;
            let mut disconnect_text_w = text_w(&font, disconnect_text, disc_fs);
            let max_disc_w = disconnect_btn_width - 8.0;
            if disconnect_text_w > max_disc_w && disconnect_text_w > 0.0 {
                disc_fs *= max_disc_w / disconnect_text_w;
                disconnect_text_w = text_w(&font, disconnect_text, disc_fs);
            }
            text(&font, disconnect_text, disconnect_btn_x + (disconnect_btn_width - disconnect_text_w) / 2.0,
                disconnect_btn_y + disconnect_btn_height * 0.68, disc_fs, WHITE);

            let disconnect_clicked = (disconnect_hovered && is_mouse_button_pressed(MouseButton::Left))
                || touches().iter().any(|t| (t.phase == TouchPhase::Started || t.phase == TouchPhase::Ended)
                    && t.position.x >= disconnect_btn_x && t.position.x <= disconnect_btn_x + disconnect_btn_width
                    && t.position.y >= disconnect_btn_y && t.position.y <= disconnect_btn_y + disconnect_btn_height);

            if disconnect_clicked {
                // Зберігаємо та повертаємося в головне меню
                if acc_ui.active.is_some() {
                    net.send(ClientMsg::SaveAccount {
                        gold: g.gold,
                        score: g.score(),
                        fish: g.caught,
                        big_fish: g.biggest,
                        inventory: g.inv.to_vec(),
                        tools: g.tools.to_vec(),
                        houses: g.houses,
                        x: g.x,
                        y: g.y,
                    });
                }
                save::store(&snapshot(&g, now, &name, &posted));
                game_state.show_menu();
                ui.menu = false;
            }
        }

        for (i, s) in [format!("{} {}", texts.gold, g.gold), format!("{} {}", texts.score, g.score())].iter().enumerate() {
            let w = text_w(&font, s, fs * 0.9);
            draw_rectangle(sw - pad - w - 6.0, my0 + ms + fs * (0.5 + i as f32 * 1.25), w + 12.0, fs * 1.15, ha(0x000000, 0.55));
            text(&font, s, sw - pad - w, my0 + ms + fs * (1.35 + i as f32 * 1.25), fs * 0.9, WHITE);
        }

        // сообщение
        if now < g.msg_until {
            let w = text_w(&font, &g.msg, fs * 1.1) + fs * 2.0;
            let msg_x = cx - w / 2.0;
            let msg_y = pad + fs * 5.2;
            // Тінь
            draw_rectangle(msg_x + 2.0, msg_y + 2.0, w, fs * 1.9, ha(0x000000, 0.5));
            // Фон з заокругленням
            draw_rectangle(msg_x, msg_y, w, fs * 1.9, ha(0x1a1c18, 0.85));
            // Верхня кольорова лінія
            draw_rectangle(msg_x, msg_y, w, 3.0, ha(0x58b85f, 0.8));
            // Рамка
            draw_rectangle_lines(msg_x, msg_y, w, fs * 1.9, 1.0, ha(0xffffff, 0.2));
            label(&font, &g.msg, cx, pad + fs * 6.5, fs * 1.1);
        }

        // Попередження про оновлення від сервера
        if version_mismatch.is_some() {
            // Запустити перевірку оновлень один раз
            game_state.check_updates_once();
            version_mismatch = None; // не показувати більше
        }
        // шкала вываживания
        if g.fish.ph == 3 {
            let (mw, mh) = (base * 0.6, fs * 1.0);
            let (mx, my) = (cx - mw / 2.0, sh - base * 0.30);
            draw_rectangle(mx - 8.0, my - fs * 2.0, mw + 16.0, mh * 2.0 + fs * 2.4, ha(0x000000, 0.65));
            draw_rectangle(mx, my, mw, mh, hx(0x5a2a2a));
            draw_rectangle(mx + mw * 0.3, my, mw * 0.45, mh, hx(0x3c8a3c));
            draw_rectangle(mx + mw * (g.fish.tn / 100.0).clamp(0.0, 1.0) - 3.0, my - 5.0, 6.0, mh + 10.0, WHITE);
            draw_rectangle(mx, my + mh + 8.0, mw, mh * 0.6, hx(0x333333));
            draw_rectangle(mx, my + mh + 8.0, mw * (g.fish.p / 100.0).clamp(0.0, 1.0), mh * 0.6, hx(0x4aa3df));
            text_c(&font, texts.fish_minigame_hint, cx, my - fs * 0.5, fs * 0.9, WHITE);
        }

        if let Some(buf) = &name_edit {
            draw_name_modal(&mut ui, &font, buf, kb_lang, sw, sh, fs, now, texts);
        } else if !ui.menu {
            if is_mobile {
                // Мобільна кругла кнопка дії
                let ab = base * 0.22;
                let ar = Rect::new(sw - ab - pad, sh - ab - pad - fs * 0.5, ab, ab);
                draw_circle(ar.x + ab / 2.0 + 2.0, ar.y + ab / 2.0 + 2.0, ab / 2.0, ha(0x000000, 0.4));
                draw_circle(ar.x + ab / 2.0, ar.y + ab / 2.0, ab / 2.0, ha(if hold { 0x2f7d36 } else { 0x58b85f }, 0.9));
                draw_circle(ar.x + ab / 2.0 - ab * 0.08, ar.y + ab / 2.0 - ab * 0.08, ab * 0.35, ha(0xffffff, 0.12));
                draw_circle_lines(ar.x + ab / 2.0, ar.y + ab / 2.0, ab / 2.0, 2.5, ha(0x1f5a25, 0.9));
                draw_circle_lines(ar.x + ab / 2.0, ar.y + ab / 2.0, ab / 2.0 - 2.0, 1.0, ha(0xffffff, 0.2));
                text_c(&font, texts.action, ar.x + ab / 2.0, ar.y + ab / 2.0 + fs * 0.35, fs * 1.0, WHITE);
                ui.btns_push_circle(ar, Cmd::Act);

                // Компактні плаваючі мобільні пігулки дій (сітка 2x4 над кнопкою дії, щоб не налізати на мінікарту)
                let pill_w = (ab * 0.68).max(fs * 5.2);
                let pill_h = fs * 1.85;
                let pill_gap = 4.0;
                let mobile_pills = [
                    (texts.chat_label, Cmd::ChatToggle, 0x3b6998),
                    (texts.inventory, Cmd::Inventory, 0x7c4f24),
                    (texts.craft, Cmd::CraftMenu, 0x2e6b3e),
                    (texts.eat, Cmd::Eat, 0x6b5a3a),
                    (texts.drink, Cmd::Drink, 0x3a5a6b),
                    (texts.dig, Cmd::Dig, 0x5a5040),
                    (texts.menu, Cmd::Menu, 0x4a6fa5),
                ];
                for (i, (label, cmd, col)) in mobile_pills.iter().enumerate() {
                    let row = i / 2;
                    let col_idx = i % 2; // 0 = права колонка, 1 = ліва колонка
                    let bx = sw - pad - pill_w - col_idx as f32 * (pill_w + pill_gap);
                    let by = ar.y - (row as f32 + 1.0) * (pill_h + pill_gap);
                    let r = Rect::new(bx, by, pill_w, pill_h);
                    ui.button(&font, r, label, *cmd, true, *col, fs * 0.74);
                }
            } else {
                // ПК, Linux, macOS: чистий екран без зайвих наекранних кнопок дій!
                // Стильна смуга гарячих клавіш по центру внизу екрану:
                let hint_str = format!("{}  •  [Enter] 💬", texts.controls_desktop_hint);
                let hint_fs = fs * 0.8;
                let bar_w = text_w(&font, &hint_str, hint_fs) + fs * 2.2;
                let bar_h = fs * 1.7;
                let bar_x = (sw - bar_w) / 2.0;
                let bar_y = sh - pad - bar_h;
                draw_rectangle(bar_x, bar_y, bar_w, bar_h, ha(0x0d111a, 0.85));
                draw_rectangle_lines(bar_x, bar_y, bar_w, bar_h, 1.2, ha(0x38bdf8, 0.45));
                text_c(&font, &hint_str, sw / 2.0, bar_y + bar_h * 0.65, hint_fs, Color::from_rgba(226, 232, 240, 240));
            }

            // Ігровий чат (зліва знизу)
            let chat_fs = (fs * 0.85).max(13.0);
            let line_h = chat_fs * 1.45;
            let chat_x = pad;
            let chat_base_y = if is_mobile { sh - base * 0.25 } else { sh - pad - fs * 2.5 };
            let visible_msgs: Vec<_> = chat_log
                .iter()
                .rev()
                .filter(|(_, _, _, ts)| chat_open || now - *ts < 14.0)
                .take(6)
                .collect();
            let mut cy_msg = chat_base_y - if chat_open { line_h * 1.6 } else { 0.0 };
            for (sender, role, msg_text, _) in visible_msgs {
                cy_msg -= line_h;
                let tag = if role == "whisper" { texts.whisper_tag } else { shared::role_tag(role) };
                let prefix = if tag.is_empty() { String::new() } else { tag.to_string() };
                let sender_part = if role == "whisper" { format!("{} ", sender) } else { format!("{}: ", sender) };
                let total_w = text_w(&font, &prefix, chat_fs) + text_w(&font, &sender_part, chat_fs) + text_w(&font, msg_text, chat_fs) + pad * 1.4;
                draw_rectangle(chat_x, cy_msg, total_w.min(sw * 0.65), line_h - 2.0, ha(0x0b0f17, 0.72));
                let mut tx_x = chat_x + pad * 0.6;
                let tx_y = cy_msg + chat_fs * 1.05;
                if !prefix.is_empty() {
                    let rc = if role == "whisper" { hx(0xe879f9) } else { hx(shared::role_color_hex(role)) };
                    text(&font, &prefix, tx_x, tx_y, chat_fs, rc);
                    tx_x += text_w(&font, &prefix, chat_fs);
                }
                let sc = if role == "whisper" { hx(0xf0abfc) } else { hx(0xfbbf24) };
                text(&font, &sender_part, tx_x, tx_y, chat_fs, sc);
                tx_x += text_w(&font, &sender_part, chat_fs);
                text(&font, msg_text, tx_x, tx_y, chat_fs, Color::from_rgba(241, 245, 249, 245));
            }
            if chat_open {
                let box_w = (sw * 0.48).max(260.0).min(sw - pad * 2.0);
                let box_h = line_h * 1.35;
                let box_y = chat_base_y - box_h;
                draw_rectangle(chat_x, box_y, box_w, box_h, ha(0x0f172a, 0.92));
                draw_rectangle_lines(chat_x, box_y, box_w, box_h, 1.5, ha(0x38bdf8, 0.85));
                let cursor = if (now * 2.0) as u64 % 2 == 0 { "_" } else { "" };
                let shown: String = if chat_input.is_empty() {
                    format!("> {}...", texts.chat_placeholder)
                } else {
                    format!("> {}{}", chat_input, cursor)
                };
                let col = if chat_input.is_empty() { ha(0x94a3b8, 0.8) } else { WHITE };
                text(&font, &shown, chat_x + pad * 0.7, box_y + box_h * 0.68, chat_fs, col);
                let btn_w = chat_fs * 4.5;
                ui.button(&font, Rect::new(chat_x + box_w + 6.0, box_y, btn_w, box_h), "OK", Cmd::ChatSend, true, 0x2f7d36, chat_fs * 0.9);
                ui.button(&font, Rect::new(chat_x + box_w + 12.0 + btn_w, box_y, box_h, box_h), "✕", Cmd::ChatToggle, true, 0x8a3b2e, chat_fs * 0.9);
            }
        } else {
            draw_menu(&mut ui, &font, &g, now, sw, sh, fs, &market, &posted, my_id, &board_score, &board_fish, &settings, texts, &acc_ui, &others, &daily_state);
        }
        // джойстик (лише для мобільних)
        if is_mobile && joy_id.is_some() && !ui.menu {
            draw_circle_lines(origin.x, origin.y, ring_r, 3.0, ha(0xffffff, 0.55));
            let v = (cur - origin).clamp_length_max(ring_r);
            draw_circle(origin.x + v.x, origin.y + v.y, ring_r * 0.42, ha(0xffffff, 0.35));
        }
        if is_mobile && vkb.open {
            if chat_open && !ui.menu {
                draw_virtual_keyboard(&mut ui, &font, &vkb, texts.chat_label, &chat_input, false, sw, sh, fs, now);
            } else if ui.menu && ui.tab == 5 && (acc_ui.active.is_none() || acc_ui.mode == 2) {
                let (lbl, val, mask) = account_field_preview(&acc_ui);
                draw_virtual_keyboard(&mut ui, &font, &vkb, lbl, val, mask, sw, sh, fs, now);
            }
        }
        ui.finish();

        // Debug Info панель (F3 для показу/приховування)
        if is_key_pressed(KeyCode::F3) {
            settings.show_debug = !settings.show_debug;
            save_settings(&settings);
        }

        if settings.show_debug {
            let debug_fs = fs * 0.7;
            let debug_x = pad;
            let debug_y = pad + fs * 2.0;
            let fps = get_fps();
            let debug_lines = vec![
                format!("FPS: {}", fps),
                format!("{}: {}", texts.debug_players_online, online),
                format!("{}: ({:.1}, {:.1})", texts.debug_position, g.x, g.y),
                format!("{}: {:.0}%", texts.debug_time_of_day, g.night() * 100.0),
                format!("{}: {}", texts.debug_version, CLIENT_VERSION),
                if connected { texts.debug_connected.to_string() } else { texts.debug_disconnected.to_string() },
            ];

            // Напівпрозорий фон
            let box_w = 280.0;
            let box_h = debug_lines.len() as f32 * debug_fs * 1.5 + pad;
            draw_rectangle(debug_x, debug_y - pad, box_w, box_h, ha(0x000000, 0.7));
            draw_rectangle_lines(debug_x, debug_y - pad, box_w, box_h, 2.0, ha(0x4a6fa5, 0.8));

            // Виводимо debug інформацію
            for (i, line) in debug_lines.iter().enumerate() {
                let y = debug_y + i as f32 * debug_fs * 1.5;
                text(&font, line, debug_x + pad * 0.5, y + debug_fs, debug_fs, ha(0xffffff, 0.9));
            }
        }

        next_frame().await;
    }
}

/// Обробка введення тексту в поля акаунту (Email, Пароль, Нікнейм, Код)
fn handle_account_typing(acc_ui: &mut AccountUiState, cmds: &mut Vec<Cmd>) {
    if acc_ui.active.is_some() {
        // Авторизований — тільки зміна пароля (mode == 2)
        if acc_ui.mode == 2 {
            if acc_ui.active_field != 1 && acc_ui.active_field != 3 {
                acc_ui.active_field = 1;
            }
            let ctrl_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            if ctrl_down && is_key_pressed(KeyCode::V) {
                if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                    let clean = text.trim();
                    match acc_ui.active_field {
                        1 => { for c in clean.chars() { if !c.is_control() && acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); } } }
                        3 => { for c in clean.chars() { if !c.is_control() && acc_ui.new_password.chars().count() < 32 { acc_ui.new_password.push(c); } } }
                        _ => {}
                    }
                }
            }
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && !ctrl_down {
                    match acc_ui.active_field {
                        1 => if acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); },
                        3 => if acc_ui.new_password.chars().count() < 32 { acc_ui.new_password.push(c); },
                        _ => {}
                    }
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                match acc_ui.active_field {
                    1 => { acc_ui.password.pop(); },
                    3 => { acc_ui.new_password.pop(); },
                    _ => {}
                }
            }
            if is_key_pressed(KeyCode::Tab) {
                acc_ui.active_field = if acc_ui.active_field == 1 { 3 } else { 1 };
            }
            if is_key_pressed(KeyCode::Enter) {
                cmds.push(Cmd::AccountChangePassword);
            }
        }
        return;
    }

    // НЕ авторизований — поля входу / реєстрації / коду
    match acc_ui.mode {
        0 => if acc_ui.active_field != 0 && acc_ui.active_field != 1 { acc_ui.active_field = 0; },
        1 => if acc_ui.active_field != 0 && acc_ui.active_field != 1 && acc_ui.active_field != 2 { acc_ui.active_field = 2; },
        3 => acc_ui.active_field = 4,
        _ => {}
    }
    let ctrl_down = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
    if ctrl_down && is_key_pressed(KeyCode::V) {
        if let Some(text) = macroquad::miniquad::window::clipboard_get() {
            let clean = text.trim();
            match acc_ui.active_field {
                0 => { for c in clean.chars() { if !c.is_control() && acc_ui.email.chars().count() < 64 { acc_ui.email.push(c); } } }
                1 => { for c in clean.chars() { if !c.is_control() && acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); } } }
                2 => { for c in clean.chars() { if !c.is_control() && acc_ui.username.chars().count() < 20 { acc_ui.username.push(c); } } }
                3 => { for c in clean.chars() { if !c.is_control() && acc_ui.new_password.chars().count() < 32 { acc_ui.new_password.push(c); } } }
                4 => {
                    acc_ui.code.clear();
                    for c in clean.chars() {
                        if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                            for uc in c.to_uppercase() { acc_ui.code.push(uc); }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    while let Some(c) = get_char_pressed() {
        if !c.is_control() && !ctrl_down {
            match acc_ui.active_field {
                0 => if acc_ui.email.chars().count() < 64 { acc_ui.email.push(c); },
                1 => if acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); },
                2 => if acc_ui.username.chars().count() < 20 { acc_ui.username.push(c); },
                4 => if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                    for uc in c.to_uppercase() { acc_ui.code.push(uc); }
                },
                _ => {}
            }
        }
    }
    if is_key_pressed(KeyCode::Backspace) {
        match acc_ui.active_field {
            0 => { acc_ui.email.pop(); },
            1 => { acc_ui.password.pop(); },
            2 => { acc_ui.username.pop(); },
            4 => { acc_ui.code.pop(); },
            _ => {}
        }
    }
    if is_key_pressed(KeyCode::Tab) {
        match acc_ui.mode {
            0 => acc_ui.active_field = if acc_ui.active_field == 0 { 1 } else { 0 },
            1 => acc_ui.active_field = match acc_ui.active_field { 2 => 0, 0 => 1, _ => 2 },
            3 => acc_ui.active_field = 4,
            _ => {}
        }
    }
    if is_key_pressed(KeyCode::Enter) {
        if acc_ui.mode == 3 {
            cmds.push(Cmd::AccountCodeSubmit);
        } else {
            cmds.push(Cmd::AccountSubmit);
        }
    }
}

/// Обробити одну Cmd акаунту. Повертає Some(true) = «старт гри», Some(false) = «закрити модал», None = нічого.
fn handle_account_cmd(c: Cmd, acc_ui: &mut AccountUiState, net: &Net, g: &mut Game, now: f64) -> Option<bool> {
    match c {
        Cmd::AccountField(f) => {
            acc_ui.active_field = f;
            macroquad::miniquad::window::show_keyboard(true);
            None
        }
        Cmd::AccountSwitchModeTab(m) => {
            acc_ui.mode = m;
            acc_ui.active_field = match m { 0 => 0, 1 => 2, 3 => 4, _ => 0 };
            acc_ui.status = None;
            None
        }
        Cmd::AccountGoogleLogin => {
            if start_native_google_sign_in() {
                acc_ui.status = Some("Google Sign-In...".to_string());
            } else {
                open_url("https://pixel-village.online/cabinet");
                acc_ui.mode = 3;
                acc_ui.active_field = 4;
                acc_ui.status = Some("Відкрито кабінет у браузері. Увійдіть через Google та введіть 6-значний код:".to_string());
            }
            None
        }
        Cmd::AccountCodeSubmit => {
            let clean_code = acc_ui.code.trim().to_string();
            if clean_code.is_empty() {
                acc_ui.status = Some("Помилка: Введіть 6-значний код з кабінету".to_string());
            } else {
                acc_ui.status = Some("Перевірка коду...".to_string());
                net.send(ClientMsg::CodeLogin {
                    code: clean_code,
                    device_info: Some(DeviceInfo::detect()),
                });
            }
            None
        }
        Cmd::AccountPasteCode => {
            if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                let clean = text.trim();
                acc_ui.code.clear();
                for c in clean.chars() {
                    if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
                        for uc in c.to_uppercase() { acc_ui.code.push(uc); }
                    }
                }
                if acc_ui.code.is_empty() {
                    acc_ui.status = Some("Буфер обміну порожній або не містить коду".to_string());
                } else {
                    acc_ui.status = Some(format!("Вставлено код: {}", acc_ui.code));
                }
            } else {
                acc_ui.status = Some("Не вдалося отримати текст з буфера".to_string());
            }
            None
        }
        Cmd::AccountSubmit => {
            if acc_ui.mode == 0 {
                if acc_ui.email.trim().is_empty() || acc_ui.password.is_empty() {
                    acc_ui.status = Some("Помилка: Заповніть пошту та пароль".to_string());
                } else {
                    acc_ui.status = Some("Авторизація...".to_string());
                    net.send(ClientMsg::Login {
                        email: acc_ui.email.trim().to_string(),
                        password: acc_ui.password.clone(),
                        device_info: Some(DeviceInfo::detect()),
                    });
                }
            } else {
                if acc_ui.email.trim().is_empty() || acc_ui.password.is_empty() || acc_ui.username.trim().is_empty() {
                    acc_ui.status = Some("Помилка: Заповніть всі поля".to_string());
                } else if acc_ui.password.len() < 6 {
                    acc_ui.status = Some("Помилка: Пароль має містити щонайменше 6 символів".to_string());
                } else {
                    acc_ui.status = Some("Реєстрація акаунту...".to_string());
                    net.send(ClientMsg::Register {
                        email: acc_ui.email.trim().to_string(),
                        username: acc_ui.username.trim().to_string(),
                        password: acc_ui.password.clone(),
                        device_info: Some(DeviceInfo::detect()),
                    });
                }
            }
            None
        }
        Cmd::AccountLogout => {
            acc_ui.active = None;
            acc_ui.password.clear();
            acc_ui.new_password.clear();
            acc_ui.mode = 0;
            save::clear_account_creds();
            acc_ui.status = Some("Ви вийшли з акаунту".to_string());
            g.say("Ви вийшли з акаунту", now);
            None
        }
        Cmd::AccountChangePassword => {
            if acc_ui.mode == 2 {
                if acc_ui.password.is_empty() || acc_ui.new_password.is_empty() {
                    acc_ui.status = Some("Помилка: Заповніть старий і новий пароль".to_string());
                } else if acc_ui.new_password.len() < 6 {
                    acc_ui.status = Some("Помилка: Новий пароль має містити щонайменше 6 символів".to_string());
                } else {
                    acc_ui.status = Some("Зміна пароля...".to_string());
                    net.send(ClientMsg::ChangePassword {
                        old_password: acc_ui.password.clone(),
                        new_password: acc_ui.new_password.clone(),
                    });
                }
            } else {
                acc_ui.mode = 2;
                acc_ui.active_field = 1;
                acc_ui.new_password.clear();
                acc_ui.status = None;
            }
            None
        }
        Cmd::AccountSaveCloud => {
            if acc_ui.active.is_some() {
                net.send(ClientMsg::SaveAccount {
                    gold: g.gold,
                    score: g.score(),
                    fish: g.caught,
                    big_fish: g.biggest,
                    inventory: g.inv.to_vec(),
                    tools: g.tools.to_vec(),
                    houses: g.houses,
                    x: g.x,
                    y: g.y,
                });
                acc_ui.status = Some("Прогрес надіслано в хмару!".to_string());
                g.say("Прогрес збережено в хмару!", now);
            }
            None
        }
        Cmd::AccountStartGame => {
            if acc_ui.active.is_some() {
                Some(true)
            } else {
                acc_ui.status = Some("⚠️ Спочатку увійдіть в акаунт!".to_string());
                None
            }
        }
        Cmd::AccountCloseModal => Some(false),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_account_card(
    ui: &mut Ui,
    font: &Font,
    acc_ui: &AccountUiState,
    gold: u32,
    score: u32,
    fish: u32,
    big_fish: f32,
    houses: u32,
    body: Rect,
    fs: f32,
    pad: f32,
    now: f64,
    show_close: bool,
) -> bool {
    let mut close_clicked = false;
    let mut y = body.y + pad;
    if let Some(acc) = &acc_ui.active {
        // Гравець авторизований
        let card_w = (body.w - pad * 2.0).min(fs * 28.0);
        let card_x = body.x + (body.w - card_w) / 2.0;
        let card_h = (body.h - pad * 2.0).min(fs * 23.0);
        draw_rectangle(card_x, y, card_w, card_h, ha(0x181a17, 0.95));
        draw_rectangle_lines(card_x, y, card_w, card_h, 2.0, hx(0x3e5235));

        // Шапка акаунту
        draw_rectangle(card_x, y, card_w, fs * 2.6, ha(0x233120, 0.9));
        text(font, "ОБЛІКОВИЙ ЗАПИС ГРАВЦЯ", card_x + pad, y + fs * 1.7, fs * 1.1, hx(0x73d16b));
        if show_close {
            let close_w = fs * 2.2;
            let close_rect = Rect::new(card_x + card_w - close_w - pad * 0.5, y + pad * 0.4, close_w, fs * 1.8);
            let (mx, my) = mouse_position();
            let hovered = mx >= close_rect.x && mx <= close_rect.x + close_rect.w && my >= close_rect.y && my <= close_rect.y + close_rect.h;
            draw_rectangle(close_rect.x, close_rect.y, close_rect.w, close_rect.h, ha(if hovered { 0xd94f4f } else { 0x3e2525 }, 0.85));
            text(font, "✕", close_rect.x + close_w * 0.32, close_rect.y + fs * 1.3, fs * 0.9, WHITE);
            if (hovered && is_mouse_button_pressed(MouseButton::Left))
                || touches().iter().any(|t| (t.phase == TouchPhase::Started || t.phase == TouchPhase::Ended)
                    && t.position.x >= close_rect.x && t.position.x <= close_rect.x + close_rect.w
                    && t.position.y >= close_rect.y && t.position.y <= close_rect.y + close_rect.h) {
                close_clicked = true;
            }
        }
        y += fs * 3.4;

        text(font, &format!("Нікнейм: {}", acc.username), card_x + pad, y, fs * 1.05, WHITE);
        y += fs * 1.6;
        text(font, &format!("Електронна пошта: {}", acc.email), card_x + pad, y, fs * 0.9, hx(0xa1b2c4));
        y += fs * 1.8;

        // Статус синхронізації
        draw_rectangle(card_x + pad, y, card_w - pad * 2.0, fs * 2.0, ha(0x122416, 0.85));
        draw_rectangle_lines(card_x + pad, y, card_w - pad * 2.0, fs * 2.0, 1.0, hx(0x27ae60));
        text(font, "Синхронізація активна (хмарний сервер)", card_x + pad * 1.5, y + fs * 1.35, fs * 0.8, hx(0x2ecc71));
        y += fs * 2.8;

        // Статистика
        text(font, "Збережений хмарний прогрес:", card_x + pad, y, fs * 0.95, hx(0xf1c40f));
        y += fs * 1.5;
        text(font, &format!("Золото: {}   |   Очки: {}", gold, score), card_x + pad * 1.5, y, fs * 0.85, WHITE);
        y += fs * 1.4;
        text(font, &format!("Риба: {} (макс. {:.2} кг)   |   Будинки: {}", fish, big_fish, houses), card_x + pad * 1.5, y, fs * 0.85, WHITE);
        y += fs * 2.2;

        if let Some(msg) = &acc_ui.status {
            text(font, msg, card_x + pad, y, fs * 0.85, hx(0x5dade2));
            y += fs * 1.8;
        }

        // Кнопки дій
        let btn_w = (card_w - pad * 4.0) / 3.0;
        let btn_h = fs * 2.2;
        ui.button(font, Rect::new(card_x + pad, y, btn_w, btn_h), "У хмару", Cmd::AccountSaveCloud, true, 0x27ae60, fs * 0.85);
        let cp_label = if acc_ui.mode == 2 { "Скасувати" } else { "Зміна пароля" };
        ui.button(font, Rect::new(card_x + pad * 2.0 + btn_w, y, btn_w, btn_h), cp_label, Cmd::AccountChangePassword, true, 0x2980b9, fs * 0.85);
        ui.button(font, Rect::new(card_x + pad * 3.0 + btn_w * 2.0, y, btn_w, btn_h), "Вийти", Cmd::AccountLogout, true, 0xc0392b, fs * 0.85);

        if acc_ui.mode == 2 {
            y += btn_h + pad * 1.2;
            let field_w = card_w - pad * 2.0;
            let field_h = fs * 2.0;

            // Старий пароль
            let old_active = acc_ui.active_field == 1;
            let cur_old = if old_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
            let old_rect = Rect::new(card_x + pad, y, field_w, field_h);
            ui.hit_area(old_rect, Cmd::AccountField(1));
            draw_rectangle(old_rect.x, old_rect.y, old_rect.w, old_rect.h, hx(if old_active { 0x18281d } else { 0x121411 }));
            draw_rectangle_lines(old_rect.x, old_rect.y, old_rect.w, old_rect.h, if old_active { 2.0 } else { 1.5 }, hx(if old_active { 0x2ecc71 } else { 0x3e4a39 }));
            if acc_ui.password.is_empty() && !old_active {
                text(font, "Поточний пароль...", old_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
            } else {
                let old_masked = "*".repeat(acc_ui.password.len());
                text(font, &format!("{}{cur_old}", old_masked), old_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, WHITE);
            }
            y += field_h + pad * 0.8;

            // Новий пароль
            let new_active = acc_ui.active_field == 3;
            let cur_new = if new_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
            let new_rect = Rect::new(card_x + pad, y, field_w, field_h);
            ui.hit_area(new_rect, Cmd::AccountField(3));
            draw_rectangle(new_rect.x, new_rect.y, new_rect.w, new_rect.h, hx(if new_active { 0x18281d } else { 0x121411 }));
            draw_rectangle_lines(new_rect.x, new_rect.y, new_rect.w, new_rect.h, if new_active { 2.0 } else { 1.5 }, hx(if new_active { 0x2ecc71 } else { 0x3e4a39 }));
            if acc_ui.new_password.is_empty() && !new_active {
                text(font, "Новий пароль (мін. 6 симв.)...", new_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
            } else {
                let new_masked = "*".repeat(acc_ui.new_password.len());
                text(font, &format!("{}{cur_new}", new_masked), new_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, WHITE);
            }
            y += field_h + pad * 0.8;

            ui.button(font, Rect::new(card_x + pad, y, field_w, fs * 2.2), "Зберегти новий пароль", Cmd::AccountChangePassword, true, 0x27ae60, fs * 0.9);
        }
    } else {
        // Гравець НЕ авторизований: Форма Входу / Реєстрації / Коду з сайту
        let card_w = (body.w - pad * 2.0).min(fs * 28.0);
        let card_x = body.x + (body.w - card_w) / 2.0;
        let card_h = (body.h - pad * 2.0).min(fs * 28.0);
        draw_rectangle(card_x, y, card_w, card_h, ha(0x181a17, 0.95));
        draw_rectangle_lines(card_x, y, card_w, card_h, 2.0, hx(0x4a3a28));

        if show_close {
            let close_w = fs * 2.2;
            let close_rect = Rect::new(card_x + card_w - close_w - pad * 0.5, y + pad * 0.4, close_w, fs * 1.8);
            let (mx, my) = mouse_position();
            let hovered = mx >= close_rect.x && mx <= close_rect.x + close_rect.w && my >= close_rect.y && my <= close_rect.y + close_rect.h;
            draw_rectangle(close_rect.x, close_rect.y, close_rect.w, close_rect.h, ha(if hovered { 0xd94f4f } else { 0x3e2525 }, 0.85));
            text(font, "✕", close_rect.x + close_w * 0.32, close_rect.y + fs * 1.3, fs * 0.9, WHITE);
            if (hovered && is_mouse_button_pressed(MouseButton::Left))
                || touches().iter().any(|t| (t.phase == TouchPhase::Started || t.phase == TouchPhase::Ended)
                    && t.position.x >= close_rect.x && t.position.x <= close_rect.x + close_rect.w
                    && t.position.y >= close_rect.y && t.position.y <= close_rect.y + close_rect.h) {
                close_clicked = true;
            }
        }

        let field_w = card_w - pad * 2.0;

        // 1. Верхня кнопка швидкого відкриття кабінету / Google в браузері
        ui.button(font, Rect::new(card_x + pad, y + pad, field_w, fs * 2.1), "Увійти через Google (через браузер)", Cmd::AccountGoogleLogin, true, 0x2563eb, fs * 0.85);
        y += pad + fs * 2.1 + pad * 0.6;

        // 2. Три акуратні вкладки: [ Вхід (Email) ] [ Реєстрація ] [ Код з сайту ]
        let tab_gap = pad * 0.5;
        let tab_w = (field_w - tab_gap * 2.0) / 3.0;
        let tab_h = fs * 2.0;
        ui.button(font, Rect::new(card_x + pad, y, tab_w, tab_h), "Вхід (Email)", Cmd::AccountSwitchModeTab(0), true, if acc_ui.mode == 0 { 0x27ae60 } else { 0x2c3328 }, fs * 0.78);
        ui.button(font, Rect::new(card_x + pad + tab_w + tab_gap, y, tab_w, tab_h), "Реєстрація", Cmd::AccountSwitchModeTab(1), true, if acc_ui.mode == 1 { 0x27ae60 } else { 0x2c3328 }, fs * 0.78);
        ui.button(font, Rect::new(card_x + pad + (tab_w + tab_gap) * 2.0, y, tab_w, tab_h), "Код з сайту", Cmd::AccountSwitchModeTab(3), true, if acc_ui.mode == 3 { 0x27ae60 } else { 0x2c3328 }, fs * 0.78);
        y += tab_h + pad * 0.8;

        let field_h = fs * 2.0;

        if acc_ui.mode == 3 {
            // === ВКЛАДКА: ВХІД ЗА КОДОМ З САЙТУ ===
            text(font, "Введіть 6-значний код з особистого кабінету:", card_x + pad, y + fs * 0.7, fs * 0.75, ha(0xffffff, 0.85));
            y += fs * 1.0;

            let code_active = acc_ui.active_field == 4;
            let cur4 = if code_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
            
            let paste_btn_w = fs * 7.5;
            let code_field_w = field_w - paste_btn_w - pad * 0.5;
            let code_rect = Rect::new(card_x + pad, y, code_field_w, field_h);
            ui.hit_area(code_rect, Cmd::AccountField(4));
            draw_rectangle(code_rect.x, code_rect.y, code_rect.w, code_rect.h, hx(if code_active { 0x18281d } else { 0x121411 }));
            draw_rectangle_lines(code_rect.x, code_rect.y, code_rect.w, code_rect.h, if code_active { 2.0 } else { 1.5 }, hx(if code_active { 0x2ecc71 } else { 0x3e4a39 }));
            if acc_ui.code.is_empty() && !code_active {
                text(font, "Код...", code_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
            } else {
                text(font, &format!("{}{cur4}", acc_ui.code), code_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.95, if code_active { hx(0x73d16b) } else { WHITE });
            }

            let paste_rect = Rect::new(card_x + pad + code_field_w + pad * 0.5, y, paste_btn_w, field_h);
            ui.button(font, paste_rect, "Вставити", Cmd::AccountPasteCode, true, 0x2563eb, fs * 0.85);
            y += field_h + pad * 0.8;

            ui.button(font, Rect::new(card_x + pad, y, field_w, fs * 2.2), "Увійти за кодом", Cmd::AccountCodeSubmit, true, 0x27ae60, fs * 0.9);
            y += fs * 2.2 + pad * 0.8;

        } else {
            // === ВКЛАДКА: ВХІД / РЕЄСТРАЦІЯ ЗА EMAIL ===
            if acc_ui.mode == 1 {
                text(font, "Ігровий нікнейм:", card_x + pad, y + fs * 0.7, fs * 0.75, ha(0xffffff, 0.8));
                y += fs * 0.9;
                let user_active = acc_ui.active_field == 2;
                let cur2 = if user_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
                let user_rect = Rect::new(card_x + pad, y, field_w, field_h);
                ui.hit_area(user_rect, Cmd::AccountField(2));
                draw_rectangle(user_rect.x, user_rect.y, user_rect.w, user_rect.h, hx(if user_active { 0x18281d } else { 0x121411 }));
                draw_rectangle_lines(user_rect.x, user_rect.y, user_rect.w, user_rect.h, if user_active { 2.0 } else { 1.5 }, hx(if user_active { 0x2ecc71 } else { 0x3e4a39 }));
                if acc_ui.username.is_empty() && !user_active {
                    text(font, "Нікнейм (2-20 символів)...", user_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
                } else {
                    text(font, &format!("{}{cur2}", acc_ui.username), user_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, WHITE);
                }
                y += field_h + pad * 0.6;
            }

            // Електронна пошта
            text(font, "Електронна пошта:", card_x + pad, y + fs * 0.7, fs * 0.75, ha(0xffffff, 0.8));
            y += fs * 0.9;
            let email_active = acc_ui.active_field == 0;
            let cur0 = if email_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
            let email_rect = Rect::new(card_x + pad, y, field_w, field_h);
            ui.hit_area(email_rect, Cmd::AccountField(0));
            draw_rectangle(email_rect.x, email_rect.y, email_rect.w, email_rect.h, hx(if email_active { 0x18281d } else { 0x121411 }));
            draw_rectangle_lines(email_rect.x, email_rect.y, email_rect.w, email_rect.h, if email_active { 2.0 } else { 1.5 }, hx(if email_active { 0x2ecc71 } else { 0x3e4a39 }));
            if acc_ui.email.is_empty() && !email_active {
                text(font, "name@example.com", email_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
            } else {
                text(font, &format!("{}{cur0}", acc_ui.email), email_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, WHITE);
            }
            y += field_h + pad * 0.6;

            // Пароль
            text(font, "Пароль:", card_x + pad, y + fs * 0.7, fs * 0.75, ha(0xffffff, 0.8));
            y += fs * 0.9;
            let pass_active = acc_ui.active_field == 1;
            let cur1 = if pass_active && (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
            let pass_rect = Rect::new(card_x + pad, y, field_w, field_h);
            ui.hit_area(pass_rect, Cmd::AccountField(1));
            draw_rectangle(pass_rect.x, pass_rect.y, pass_rect.w, pass_rect.h, hx(if pass_active { 0x18281d } else { 0x121411 }));
            draw_rectangle_lines(pass_rect.x, pass_rect.y, pass_rect.w, pass_rect.h, if pass_active { 2.0 } else { 1.5 }, hx(if pass_active { 0x2ecc71 } else { 0x3e4a39 }));
            if acc_ui.password.is_empty() && !pass_active {
                text(font, "Мінімум 6 символів...", pass_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, ha(0xffffff, 0.4));
            } else {
                let masked = "*".repeat(acc_ui.password.len());
                text(font, &format!("{}{cur1}", masked), pass_rect.x + pad * 1.2, y + fs * 1.35, fs * 0.85, WHITE);
            }
            y += field_h + pad * 0.8;

            // Кнопка відправки форми
            let submit_label = if acc_ui.mode == 0 { "Увійти в гру" } else { "Створити акаунт і грати" };
            ui.button(font, Rect::new(card_x + pad, y, field_w, fs * 2.2), submit_label, Cmd::AccountSubmit, true, 0x27ae60, fs * 0.9);
            y += fs * 2.2 + pad * 0.8;
        }

        // Статус / Повідомлення про помилку (з чітким відступом, жодних накладань!)
        if let Some(msg) = &acc_ui.status {
            let col = if msg.starts_with("Помилка") { 0xe74c3c } else { 0x2ecc71 };
            text(font, msg, card_x + pad, y + fs * 0.7, fs * 0.8, hx(col));
            y += fs * 1.5;
        }

        // Підказка внизу (без зламаних емодзі)
        text(font, "Збереження золота, предметів та будинку на сервері.", card_x + pad, y + fs * 0.7, fs * 0.7, ha(0xffffff, 0.5));
        y += fs * 0.9;
        text(font, "Грайте з будь-якого пристрою під своїм акаунтом!", card_x + pad, y + fs * 0.7, fs * 0.7, ha(0xffffff, 0.4));
    }
    close_clicked
}

#[allow(clippy::too_many_arguments)]
fn draw_menu(
    ui: &mut Ui,
    font: &Font,
    g: &Game,
    now: f64,
    sw: f32,
    sh: f32,
    fs: f32,
    market: &[Offer],
    posted: &HashMap<u32, (u8, u32)>,
    my_id: Option<u32>,
    board_score: &[(String, u32)],
    board_fish: &[(String, f32, u32)],
    settings: &Settings,
    texts: &Texts,
    acc_ui: &AccountUiState,
    others: &HashMap<u32, Other>,
    daily_state: &shared::DailyState,
) {
    let pad = fs * 0.6;
    let p = Rect::new(sw * 0.03, sh * 0.03, sw * 0.94, sh * 0.94);
    ui.panel = p;
    // Затемнення фону за панеллю
    draw_rectangle(0.0, 0.0, sw, sh, ha(0x000000, 0.4));
    // Тінь панелі
    draw_rectangle(p.x + 4.0, p.y + 4.0, p.w, p.h, ha(0x000000, 0.5));
    // Фон панелі з градієнтом
    draw_rectangle(p.x, p.y, p.w, p.h, ha(0x1a1c18, 0.97));
    // Верхня світла смуга
    draw_rectangle(p.x, p.y, p.w, 4.0, ha(0x8b7a55, 0.6));
    // Рамка
    draw_rectangle_lines(p.x, p.y, p.w, p.h, 3.0, hx(0x8b7a55));
    draw_rectangle_lines(p.x + 2.0, p.y + 2.0, p.w - 4.0, p.h - 4.0, 1.0, ha(0xffffff, 0.08));
    // вкладки (6 вкладок: Інвентар, Крафт, Ринок, Таблиця, Налаштування, Акаунт)
    let account_label = match settings.language {
        Language::Ukrainian => "Акаунт",
        Language::English => "Account",
        Language::Polish => "Konto",
        Language::German => "Konto",
        Language::Spanish => "Cuenta",
        Language::French => "Compte",
        Language::Portuguese => "Conta",
        Language::Italian => "Account",
        Language::Turkish => "Hesap",
        Language::Dutch => "Account",
        Language::Czech => "Účet",
        Language::Russian => "Аккаунт",
    };
    let tabs = [texts.inventory, texts.craft, texts.market, texts.leaderboard, texts.settings, account_label];
    let tw = (p.w - pad * 3.0 - fs * 6.5 - 24.0) / 6.0;
    for (i, t) in tabs.iter().enumerate() {
        let r = Rect::new(p.x + pad + i as f32 * (tw + 4.0), p.y + pad, tw, fs * 2.4);
        ui.button(font, r, t, Cmd::Tab(i as u8), true, if ui.tab == i as u8 { 0x2f7d36 } else { 0x4a4f44 }, fs);
    }
    ui.button(font, Rect::new(p.x + p.w - pad - fs * 6.5, p.y + pad, fs * 6.5, fs * 2.4), texts.close, Cmd::Close, true, 0x8a3b2e, fs);
    let body = Rect::new(p.x + pad, p.y + pad * 2.0 + fs * 2.4, p.w - pad * 2.0, (p.h - pad * 4.0 - fs * 4.4).max(fs * 6.0));
    let rh = fs * 3.2;
    match ui.tab {
        0 => {
            // === ПІКСЕЛЬНИЙ ІНВЕНТАР ===
            let tools_w = (body.w * 0.36).max(fs * 13.0).min(body.w * 0.45);
            let inv_w = body.w - tools_w - pad;

            // Ліва панель - Рюкзак
            let inv_panel = Rect::new(body.x, body.y, inv_w, body.h);
            draw_rectangle(inv_panel.x, inv_panel.y, inv_panel.w, inv_panel.h, ha(0x1e1b18, 0.9));
            draw_rectangle_lines(inv_panel.x, inv_panel.y, inv_panel.w, inv_panel.h, 2.0, hx(0x4a3a28));

            // Заголовок рюкзака
            draw_rectangle(inv_panel.x, inv_panel.y, inv_panel.w, fs * 2.2, ha(0x2d241c, 0.95));
            draw_rectangle(inv_panel.x, inv_panel.y + fs * 2.2 - 2.0, inv_panel.w, 2.0, hx(0x6b533b));
            text(font, &format!("🎒 {}", texts.inventory), inv_panel.x + pad, inv_panel.y + fs * 1.5, fs * 1.05, hx(0xf5d996));

            // Сітка слотів предметів
            let slot_cols = ((inv_panel.w - pad * 2.0) / (fs * 7.5)).floor().max(2.0) as usize;
            let slot_w = (inv_panel.w - pad * 2.0 - (slot_cols - 1) as f32 * pad) / slot_cols as f32;
            let slot_h = fs * 3.2;

            let mut active_items: Vec<(usize, u32)> = Vec::new();
            for (i, &count) in g.inv.iter().enumerate() {
                if count > 0 {
                    active_items.push((i, count));
                }
            }

            let grid_y = inv_panel.y + fs * 2.6;
            let grid_h = inv_panel.h - fs * 2.8;
            let total_rows = (active_items.len() + slot_cols - 1) / slot_cols;
            let content_h = total_rows as f32 * (slot_h + pad);
            let max_scroll = (content_h - grid_h).max(0.0);
            ui.scroll_target = ui.scroll_target.clamp(0.0, max_scroll);
            ui.scroll = ui.scroll.clamp(0.0, max_scroll);

            if active_items.is_empty() {
                text_c(font, texts.empty_inv_label, inv_panel.x + inv_panel.w / 2.0, inv_panel.y + inv_panel.h / 2.0, fs * 1.0, ha(0xffffff, 0.5));
            } else {
                for (idx, &(i, count)) in active_items.iter().enumerate() {
                    let col = idx % slot_cols;
                    let row = idx / slot_cols;
                    let sx = inv_panel.x + pad + col as f32 * (slot_w + pad);
                    let sy = grid_y + row as f32 * (slot_h + pad) - ui.scroll;

                    if sy + slot_h < grid_y || sy > grid_y + grid_h {
                        continue;
                    }

                    // Піксельний слот 3D-рамка
                    draw_rectangle(sx, sy, slot_w, slot_h, ha(0x141210, 0.95));
                    draw_line(sx, sy, sx + slot_w, sy, 2.0, ha(0x0a0807, 0.9));
                    draw_line(sx, sy, sx, sy + slot_h, 2.0, ha(0x0a0807, 0.9));
                    draw_line(sx, sy + slot_h, sx + slot_w, sy + slot_h, 2.0, ha(0x383025, 0.8));
                    draw_line(sx + slot_w, sy, sx + slot_w, sy + slot_h, 2.0, ha(0x383025, 0.8));

                    // Кольорова іконка предмета
                    let icon_size = fs * 1.8;
                    let icon_x = sx + pad * 0.7;
                    let icon_y = sy + (slot_h - icon_size) / 2.0;
                    draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(IT_COLOR[i]));
                    draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                    draw_rectangle(icon_x + 1.0, icon_y + 1.0, icon_size * 0.4, icon_size * 0.4, ha(0xffffff, 0.25));

                    // Назва предмета
                    let name_x = icon_x + icon_size + pad * 0.6;
                    let it_name = texts.item_names[i];
                    text(font, it_name, name_x, sy + fs * 1.3, fs * 0.85, WHITE);

                    // Кількість (значок у кутку)
                    let count_str = format!("×{}", count);
                    let count_w = text_w(font, &count_str, fs * 0.8);
                    let badge_x = sx + slot_w - count_w - pad * 0.8;
                    let badge_y = sy + slot_h - fs * 0.5;
                    draw_rectangle(badge_x - 3.0, badge_y - fs * 0.75, count_w + 6.0, fs * 0.95, ha(0x000000, 0.75));
                    text(font, &count_str, badge_x, badge_y, fs * 0.8, hx(0xf5d996));
                }
            }

            // Права панель - Інструменти та Статистика
            let tools_panel = Rect::new(body.x + inv_w + pad, body.y, tools_w, body.h);
            draw_rectangle(tools_panel.x, tools_panel.y, tools_panel.w, tools_panel.h, ha(0x1a1c18, 0.9));
            draw_rectangle_lines(tools_panel.x, tools_panel.y, tools_panel.w, tools_panel.h, 2.0, hx(0x4a3a28));

            // Заголовок інструментів
            draw_rectangle(tools_panel.x, tools_panel.y, tools_panel.w, fs * 2.2, ha(0x242820, 0.95));
            draw_rectangle(tools_panel.x, tools_panel.y + fs * 2.2 - 2.0, tools_panel.w, 2.0, hx(0x4a6040));
            text(font, &format!("🛠️ {}", texts.tools_label), tools_panel.x + pad, tools_panel.y + fs * 1.5, fs * 1.05, hx(0x96d9f5));

            // Список інструментів
            let mut ty = tools_panel.y + fs * 2.8;
            let mut tool_count = 0;
            for (t, &dur) in g.tools.iter().enumerate() {
                if dur > 0 {
                    tool_count += 1;
                    let max_dur = TL_DUR[t];
                    let card_h = fs * 2.4;

                    draw_rectangle(tools_panel.x + pad, ty, tools_panel.w - pad * 2.0, card_h, ha(0x222620, 0.85));
                    draw_rectangle_lines(tools_panel.x + pad, ty, tools_panel.w - pad * 2.0, card_h, 1.0, ha(0xffffff, 0.15));

                    // Назва інструмента
                    text(font, texts.tool_names[t], tools_panel.x + pad * 1.6, ty + fs * 1.1, fs * 0.88, WHITE);

                    // Смужка міцності
                    let bar_w = tools_panel.w - pad * 3.2;
                    let bar_h = fs * 0.55;
                    let bar_y = ty + fs * 1.45;
                    let ratio = (dur as f32 / max_dur as f32).clamp(0.0, 1.0);

                    draw_rectangle(tools_panel.x + pad * 1.6, bar_y, bar_w, bar_h, ha(0x000000, 0.6));
                    let dur_col = if ratio > 0.5 { 0x58b85f } else if ratio > 0.25 { 0xd9c23f } else { 0xd9534f };
                    draw_rectangle(tools_panel.x + pad * 1.6, bar_y, bar_w * ratio, bar_h, hx(dur_col));
                    draw_rectangle_lines(tools_panel.x + pad * 1.6, bar_y, bar_w, bar_h, 1.0, ha(0xffffff, 0.2));

                    let dur_text = format!("{}: {}/{}", texts.durability_label, dur, max_dur);
                    let dtw = text_w(font, &dur_text, fs * 0.7);
                    text(font, &dur_text, tools_panel.x + tools_panel.w - pad * 1.6 - dtw, ty + fs * 1.1, fs * 0.75, hx(0xd0d0d0));

                    ty += card_h + pad * 0.6;
                }
            }

            if tool_count == 0 {
                text(font, "—", tools_panel.x + pad * 2.0, ty + fs * 1.0, fs * 0.9, ha(0xffffff, 0.4));
            }

            // Статистика гравця, професії та рівень поселення внизу правої панелі
            let stat_h = fs * 11.2;
            let stat_y = tools_panel.y + tools_panel.h - stat_h - pad * 0.5;
            draw_rectangle(tools_panel.x + pad, stat_y, tools_panel.w - pad * 2.0, stat_h, ha(0x141613, 0.92));
            draw_rectangle_lines(tools_panel.x + pad, stat_y, tools_panel.w - pad * 2.0, stat_h, 1.5, hx(0x4a3a28));

            let sx0 = tools_panel.x + pad * 1.6;
            text(font, &format!("{}: {}  |  {}: {}", texts.gold_label, g.gold, texts.score, g.score()), sx0, stat_y + fs * 1.25, fs * 0.82, hx(0xe0c060));
            let pet_status = if g.has_pet { texts.yes } else { texts.no };
            text(font, &format!("{}: {}  |  {}: {}", texts.houses_label, g.houses, texts.tame_wolf, pet_status), sx0, stat_y + fs * 2.55, fs * 0.8, hx(0x9bd0ff));
            text(font, &format!("Досягнення: {}/12", g.achievements_count()), sx0, stat_y + fs * 3.85, fs * 0.82, hx(0x58b85f));
            text(
                font,
                &format!("Навички: Зб {} | Гр {} | Бій {} | Риб {}", g.skill_level(0), g.skill_level(1), g.skill_level(2), g.skill_level(3)),
                sx0,
                stat_y + fs * 5.15,
                fs * 0.76,
                hx(0xd8b4fe),
            );
            text(font, &format!("Поселення: {} ({}/10)", g.town_title(), g.town_level), sx0, stat_y + fs * 6.55, fs * 0.85, hx(0xf5d996));
            if let Some((g_cost, items)) = g.next_town_cost() {
                let req_str = items
                    .iter()
                    .map(|&(it, q)| format!("{} x{}", texts.item_names[it as usize], q))
                    .collect::<Vec<_>>()
                    .join(", ");
                text(font, &format!("Потрібно: {} зол., {}", g_cost, req_str), sx0, stat_y + fs * 7.8, fs * 0.72, ha(0xffffff, 0.75));
                let can_up = g.can_upgrade_town();
                let up_rect = Rect::new(sx0, stat_y + fs * 8.4, tools_panel.w - pad * 3.2, fs * 2.2);
                ui.button(font, up_rect, "Покращити поселення", Cmd::UpgradeTown, can_up, 0x2f7d36, fs * 0.85);
            } else {
                text(font, "Максимальний рівень поселення!", sx0, stat_y + fs * 8.2, fs * 0.82, hx(0x4ade80));
            }
        }
        1 => {
            // === КРАФТ / ВЕРСТАТ ===
            let ql = g.quick_list(now);
            let mut order: Vec<usize> = ql.clone();
            for i in 0..RECIPES.len() {
                if !order.contains(&i) {
                    order.push(i);
                }
            }
            let content = order.len() as f32 * rh;
            let max_scroll = (content - body.h).max(0.0);
            ui.scroll_target = ui.scroll_target.clamp(0.0, max_scroll);
            ui.scroll = ui.scroll.clamp(0.0, max_scroll);

            let sb_w = if max_scroll > 0.0 { 10.0 } else { 0.0 };
            let list_rect = Rect::new(body.x, body.y, body.w - sb_w, body.h);
            let dpi = macroquad::miniquad::window::dpi_scale();
            unsafe {
                get_internal_gl().quad_gl.scissor(Some((
                    (list_rect.x * dpi).round() as i32,
                    (list_rect.y * dpi).round() as i32,
                    (list_rect.w * dpi).round().max(1.0) as i32,
                    (list_rect.h * dpi).round().max(1.0) as i32,
                )));
            }

            for (row, &ri) in order.iter().enumerate() {
                let y = list_rect.y + row as f32 * rh - ui.scroll;
                if y + rh <= list_rect.y || y >= list_rect.y + list_rect.h {
                    continue;
                }
                let r = &RECIPES[ri];
                let can = g.can_craft(r, now);
                // Фон рядка з чергуванням кольорів та піксельною рамкою
                let row_bg = if can {
                    ha(if row % 2 == 0 { 0x243e26 } else { 0x1f3621 }, 0.92)
                } else {
                    ha(if row % 2 == 0 { 0x232521 } else { 0x1c1e1a }, 0.88)
                };
                draw_rectangle(list_rect.x, y, list_rect.w, rh - 4.0, row_bg);
                draw_rectangle_lines(list_rect.x, y, list_rect.w, rh - 4.0, 1.0, ha(0xffffff, if can { 0.15 } else { 0.05 }));

                // Ліва кольорова смужка
                let status_color = if can { 0x58b85f } else { 0x4a4f44 };
                draw_rectangle(list_rect.x, y, 4.0, rh - 4.0, hx(status_color));

                // Іконка результату крафту
                let icon_size = fs * 1.8;
                let icon_x = list_rect.x + pad + 4.0;
                let icon_y = y + (rh - 4.0 - icon_size) / 2.0;
                match r.out {
                    Out::Item(it, _) => {
                        draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(IT_COLOR[it as usize]));
                        draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                        draw_rectangle(icon_x + 1.0, icon_y + 1.0, icon_size * 0.35, icon_size * 0.35, ha(0xffffff, 0.25));
                    }
                    Out::Tool(_) => {
                        draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(0x4a6fa5));
                        draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                        text(font, "⚔", icon_x + icon_size * 0.2, icon_y + icon_size * 0.75, fs * 0.9, WHITE);
                    }
                    Out::Fire => {
                        draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(0xd9823a));
                        draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                        text(font, "🔥", icon_x + icon_size * 0.15, icon_y + icon_size * 0.75, fs * 0.9, WHITE);
                    }
                    Out::Furnace => {
                        draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(0x7a5a3a));
                        draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                        text(font, "🧱", icon_x + icon_size * 0.15, icon_y + icon_size * 0.75, fs * 0.9, WHITE);
                    }
                    Out::House => {
                        draw_rectangle(icon_x, icon_y, icon_size, icon_size, hx(0x8a5a2e));
                        draw_rectangle_lines(icon_x, icon_y, icon_size, icon_size, 1.5, ha(0x000000, 0.6));
                        text(font, "🏠", icon_x + icon_size * 0.15, icon_y + icon_size * 0.75, fs * 0.9, WHITE);
                    }
                }

                // Назва рецепта
                let text_start_x = icon_x + icon_size + pad * 0.8;
                text(font, texts.recipe_names[ri], text_start_x, y + fs * 1.2, fs * 1.05, if can { WHITE } else { ha(0xffffff, 0.5) });

                // Вартість та умови
                let mut extra = cost_text(r, texts);
                if r.fire {
                    extra.push_str(&format!(" · {}", texts.at_campfire));
                }
                if r.furnace {
                    extra.push_str(&format!(" · {}", texts.at_furnace));
                }
                if matches!(r.out, Out::Tool(t) if g.tool(t)) {
                    extra = texts.already_have.into();
                }
                text(font, &extra, text_start_x, y + fs * 2.45, fs * 0.82, ha(0xffffff, if can { 0.85 } else { 0.45 }));

                // Кнопка створити (клікабельна тільки в межах видимого списку)
                let btn_w = fs * 7.0;
                let btn_h = rh - 12.0;
                let btn_rect = Rect::new(list_rect.x + list_rect.w - btn_w - pad * 0.5, y + 4.0, btn_w, btn_h);
                if btn_rect.y >= list_rect.y - 2.0 && btn_rect.y + btn_rect.h <= list_rect.y + list_rect.h + 2.0 {
                    ui.button(font, btn_rect, texts.make, Cmd::Craft(ri), can, 0x2f7d36, fs);
                } else {
                    // Малюємо візуально під обрізкою, без реєстрації кліку за межами списку
                    let col = if can { hx(0x2f7d36) } else { ha(0x444444, 0.7) };
                    draw_rectangle(btn_rect.x, btn_rect.y, btn_rect.w, btn_rect.h, col);
                    text_c(font, texts.make, btn_rect.x + btn_rect.w * 0.5, btn_rect.y + btn_rect.h * 0.65, fs, WHITE);
                }
            }

            unsafe {
                get_internal_gl().quad_gl.scissor(None);
            }

            if max_scroll > 0.0 {
                let track_x = body.x + body.w - 6.0;
                draw_rectangle(track_x, body.y, 5.0, body.h, ha(0xffffff, 0.08));
                let thumb_h = (body.h * (body.h / content)).clamp(24.0, body.h);
                let thumb_y = body.y + (ui.scroll / max_scroll) * (body.h - thumb_h);
                draw_rectangle(track_x, thumb_y, 5.0, thumb_h, ha(0x58b85f, 0.85));
            }
        }
        2 => {
            // форма виставлення на продаж
            let y = body.y;
            let bh = fs * 2.3;
            let sq = fs * 2.3;
            text(font, &format!("{}:", texts.sell_item), body.x, y + fs * 1.0, fs * 0.9, ha(0xffffff, 0.85));
            let y2 = y + fs * 1.5;
            ui.button(font, Rect::new(body.x, y2, sq, bh), "<", Cmd::MktItem(-1), true, 0x4a4f44, fs);
            text_c(font, texts.item_names[ui.mk_item], body.x + sq + fs * 4.5, y2 + bh * 0.65, fs, WHITE);
            ui.button(font, Rect::new(body.x + sq + fs * 9.0, y2, sq, bh), ">", Cmd::MktItem(1), true, 0x4a4f44, fs);
            let y3 = y2 + bh + 6.0;
            text(font, texts.quantity, body.x, y3 + bh * 0.65, fs * 0.9, WHITE);
            ui.button(font, Rect::new(body.x + fs * 4.0, y3, sq, bh), "-", Cmd::MktQty(-1), true, 0x4a4f44, fs);
            text_c(font, &format!("{}", ui.mk_qty), body.x + fs * 4.0 + sq + fs * 1.5, y3 + bh * 0.65, fs, WHITE);
            ui.button(font, Rect::new(body.x + fs * 4.0 + sq + fs * 3.0, y3, sq, bh), "+", Cmd::MktQty(1), true, 0x4a4f44, fs);
            let y4 = y3 + bh + 6.0;
            text(font, texts.price, body.x, y4 + bh * 0.65, fs * 0.9, WHITE);
            ui.button(font, Rect::new(body.x + fs * 4.0, y4, sq, bh), "-", Cmd::MktPrice(-1), true, 0x4a4f44, fs);
            text_c(font, &format!("{}", ui.mk_price), body.x + fs * 4.0 + sq + fs * 1.5, y4 + bh * 0.65, fs, WHITE);
            ui.button(font, Rect::new(body.x + fs * 4.0 + sq + fs * 3.0, y4, sq, bh), "+", Cmd::MktPrice(1), true, 0x4a4f44, fs);
            let can_post = g.inv[ui.mk_item] >= ui.mk_qty;
            ui.button(font, Rect::new(body.x + fs * 12.0, y3, fs * 8.0, bh * 2.0 + 6.0), texts.post_offer, Cmd::MktPost, can_post, 0x2f7d36, fs);
            text(font, &format!("{}: {}   {}: {}", texts.gold_label, g.gold, texts.you_have, g.inv[ui.mk_item]), body.x + fs * 22.0, y2 + bh * 0.65, fs * 0.9, hx(0xe0c060));
            // список предложений (прокручивается)
            let top = y4 + bh + fs * 1.2;
            text(font, &format!("{}:", texts.player_offers), body.x, top - fs * 0.3, fs * 0.9, ha(0xffffff, 0.85));
            let list = Rect::new(body.x, top, body.w, body.y + body.h - top);
            let rh2 = fs * 2.6;
            let content = market.len() as f32 * rh2;
            let max_scroll = (content - list.h).max(0.0);
            ui.scroll_target = ui.scroll_target.clamp(0.0, max_scroll);
            ui.scroll = ui.scroll.clamp(0.0, max_scroll);
            if market.is_empty() {
                text(font, texts.market_empty, list.x, list.y + fs * 1.2, fs * 0.9, ha(0xffffff, 0.6));
            }
            for (row, o) in market.iter().enumerate() {
                let yy = list.y + row as f32 * rh2 - ui.scroll;
                if yy < list.y || yy + rh2 > list.y + list.h {
                    continue;
                }
                let mine = Some(o.seller) == my_id
                    || posted.contains_key(&o.id)
                    || acc_ui.active.as_ref().map(|a| a.username.as_str()) == Some(o.seller_name.as_str());
                draw_rectangle(list.x, yy, list.w, rh2 - 4.0, ha(0x2a2d27, 0.9));
                text(font, &format!("{}: {} ×{} {} {} {}", o.seller_name, texts.item_names[(o.item as usize).min(NI - 1)], o.qty, texts.for_gold, o.price, texts.gold_label), list.x + pad, yy + rh2 * 0.62, fs * 0.9, WHITE);
                let can = mine || g.gold >= o.price;
                ui.button(font, Rect::new(list.x + list.w - fs * 6.4, yy + 3.0, fs * 6.0, rh2 - 10.0), if mine { texts.withdraw } else { texts.buy }, if mine { Cmd::MktWithdraw(o.id) } else { Cmd::MktBuy(o.id) }, can, if mine { 0x8a3b2e } else { 0x2f7d36 }, fs * 0.9);
            }
        }
        3 => {
            let left_w = body.w * 0.48;
            let right_x = body.x + left_w + pad;
            let right_w = body.w - left_w - pad;

            let mut y = body.y + fs;
            text(font, texts.best_score, body.x, y, fs * 1.1, hx(0xe0c060));
            for (i, (n, s)) in board_score.iter().enumerate() {
                y += fs * 1.4;
                text(font, &format!("{}. {} — {}", i + 1, n, s), body.x + pad, y, fs, WHITE);
            }
            y += fs * 2.2;
            text(font, texts.best_fishers, body.x, y, fs * 1.1, hx(0x6aa0d0));
            for (i, (n, big, cnt)) in board_fish.iter().enumerate() {
                y += fs * 1.4;
                text(font, &format!("{}. {} — {:.2} {} ({} {})", i + 1, n, big, texts.kg_unit, cnt, texts.pcs_unit), body.x + pad, y, fs, WHITE);
            }
            if board_score.is_empty() {
                text(font, texts.leaderboard_pending, body.x, y + fs * 2.0, fs * 0.9, ha(0xffffff, 0.6));
            }

            // Щоденний бонус та квести під таблицею лідерів
            let qy = (y + fs * 3.4).max(body.y + body.h * 0.48);
            if qy + fs * 6.0 < body.y + body.h {
                let q_box = Rect::new(body.x, qy, left_w, body.y + body.h - qy);
                draw_rectangle(q_box.x, q_box.y, q_box.w, q_box.h, ha(0x141715, 0.85));
                draw_rectangle_lines(q_box.x, q_box.y, q_box.w, q_box.h, 1.5, hx(0x4a4f44));
                let mut cy_q = q_box.y + fs * 1.3;
                text(font, texts.daily_quests_title, q_box.x + pad, cy_q, fs * 1.0, hx(0x38bdf8));
                if acc_ui.active.is_none() {
                    text(font, texts.login_for_bonuses, q_box.x + pad, cy_q + fs * 1.6, fs * 0.85, ha(0xffffff, 0.6));
                } else {
                    let can_daily = !daily_state.claimed_today;
                    let daily_lbl = if can_daily {
                        format!("{} (+{} 🪙)", texts.claim_btn, 15 + ((daily_state.streak % 7) + 1) * 5)
                    } else {
                        format!("{} ({} {})", texts.claimed_label, texts.day_label, daily_state.streak.max(1))
                    };
                    ui.button(
                        font,
                        Rect::new(q_box.x + q_box.w - pad - fs * 9.5, cy_q - fs * 1.1, fs * 9.5, fs * 1.6),
                        &daily_lbl,
                        Cmd::ClaimDaily,
                        can_daily,
                        if can_daily { 0x2f7d36 } else { 0x334155 },
                        fs * 0.78,
                    );
                    let q_names = [texts.quest_gather, texts.quest_fish, texts.quest_craft_market];
                    let q_rewards = [25, 35, 40];
                    for qi in 0..3 {
                        cy_q += fs * 1.9;
                        if cy_q > q_box.y + q_box.h - pad {
                            break;
                        }
                        let prog = daily_state.quest_progress[qi];
                        let targ = daily_state.quest_targets[qi].max(1);
                        let claimed = daily_state.quest_claimed[qi];
                        let ready = !claimed && prog >= targ;
                        text(font, &format!("{}: {}/{}", q_names[qi], prog, targ), q_box.x + pad, cy_q, fs * 0.84, WHITE);
                        let btn_txt = if claimed { "✓" } else { &format!("+{} 🪙", q_rewards[qi]) };
                        ui.button(
                            font,
                            Rect::new(q_box.x + q_box.w - pad - fs * 5.5, cy_q - fs * 1.05, fs * 5.5, fs * 1.45),
                            btn_txt,
                            Cmd::ClaimQuest(qi as u8),
                            ready,
                            if ready { 0x0ea5e9 } else { 0x334155 },
                            fs * 0.78,
                        );
                    }
                }
            }

            // Права колонка: Гравці онлайн & Репорт порушника
            draw_rectangle(right_x, body.y, right_w, body.h, ha(0x141715, 0.85));
            draw_rectangle_lines(right_x, body.y, right_w, body.h, 1.5, hx(0x4a4f44));
            let mut ry = body.y + fs * 1.3;
            let online_title = match settings.language {
                Language::Ukrainian => "Гравці онлайн (Скарга)",
                Language::English => "Online Players (Report)",
                Language::Polish => "Gracze online (Zgłoś)",
                Language::German => "Spieler online (Melden)",
                Language::Spanish => "Jugadores en línea (Reportar)",
                Language::French => "Joueurs en ligne (Signaler)",
                Language::Portuguese => "Jogadores online (Denunciar)",
                Language::Italian => "Giocatori online (Segnala)",
                Language::Turkish => "Çevrimiçi Oyuncular (Şikayet)",
                Language::Dutch => "Spelers online (Melden)",
                Language::Czech => "Hráči online (Nahlásit)",
                Language::Russian => "Игроки онлайн (Жалоба)",
            };
            text(font, online_title, right_x + pad, ry, fs * 1.05, hx(0xf59e0b));

            if let Some((_tid, target_name)) = &ui.report_target {
                ry += fs * 1.8;
                let prompt = match settings.language {
                    Language::Ukrainian => format!("Скарга на: {}", target_name),
                    Language::English => format!("Report player: {}", target_name),
                    Language::Polish => format!("Zgłoś gracza: {}", target_name),
                    Language::German => format!("Spieler melden: {}", target_name),
                    Language::Spanish => format!("Reportar a: {}", target_name),
                    Language::French => format!("Signaler : {}", target_name),
                    Language::Portuguese => format!("Denunciar: {}", target_name),
                    Language::Italian => format!("Segnala: {}", target_name),
                    Language::Turkish => format!("Şikayet et: {}", target_name),
                    Language::Dutch => format!("Meld speler: {}", target_name),
                    Language::Czech => format!("Nahlásit hráče: {}", target_name),
                    Language::Russian => format!("Жалоба на: {}", target_name),
                };
                text(font, &prompt, right_x + pad, ry, fs * 0.95, WHITE);
                let reasons: [&str; 4] = match settings.language {
                    Language::Ukrainian => [
                        "1. Чіти / Порушення правил",
                        "2. Спам / Образи",
                        "3. Гріферство / Перешкода",
                        "4. Інше порушення",
                    ],
                    Language::English => [
                        "1. Cheats / Exploits",
                        "2. Spam / Harassment",
                        "3. Griefing / Blocking",
                        "4. Other violation",
                    ],
                    Language::Polish => [
                        "1. Cheaty / Błędy",
                        "2. Spam / Obrażanie",
                        "3. Griefing / Blokowanie",
                        "4. Inne naruszenie",
                    ],
                    Language::German => [
                        "1. Cheats / Exploits",
                        "2. Spam / Beleidigung",
                        "3. Griefing / Blockieren",
                        "4. Sonstiger Verstoß",
                    ],
                    Language::Spanish => [
                        "1. Trampas / Exploits",
                        "2. Spam / Acoso",
                        "3. Griefing / Bloqueo",
                        "4. Otra infracción",
                    ],
                    Language::French => [
                        "1. Triche / Exploits",
                        "2. Spam / Harcèlement",
                        "3. Griefing / Blocage",
                        "4. Autre infraction",
                    ],
                    Language::Portuguese => [
                        "1. Trapaças / Exploits",
                        "2. Spam / Assédio",
                        "3. Griefing / Bloqueio",
                        "4. Outra violação",
                    ],
                    Language::Italian => [
                        "1. Cheats / Exploit",
                        "2. Spam / Molestie",
                        "3. Griefing / Blocco",
                        "4. Altra violazione",
                    ],
                    Language::Turkish => [
                        "1. Hile / İstismar",
                        "2. Spam / Hakaret",
                        "3. Griefing / Engelleme",
                        "4. Diğer ihlal",
                    ],
                    Language::Dutch => [
                        "1. Cheats / Exploits",
                        "2. Spam / Pesterij",
                        "3. Griefing / Blokkeren",
                        "4. Overige overtreding",
                    ],
                    Language::Czech => [
                        "1. Cheaty / Zneužití",
                        "2. Spam / Obtěžování",
                        "3. Griefing / Blokování",
                        "4. Jiné porušení",
                    ],
                    Language::Russian => [
                        "1. Читы / Нарушение правил",
                        "2. Спам / Оскорбления",
                        "3. Гриферство / Помеха",
                        "4. Другое нарушение",
                    ],
                };
                for (idx, rlabel) in reasons.iter().enumerate() {
                    ry += fs * 2.3;
                    ui.button(
                        font,
                        Rect::new(right_x + pad, ry - fs * 1.5, right_w - pad * 2.0, fs * 1.9),
                        rlabel,
                        Cmd::ReportSend(idx as u8),
                        true,
                        0x8a3b2e,
                        fs * 0.85,
                    );
                }
                ry += fs * 2.5;
                let cancel_lbl = texts.cancel;
                ui.button(
                    font,
                    Rect::new(right_x + pad, ry - fs * 1.5, right_w - pad * 2.0, fs * 1.9),
                    cancel_lbl,
                    Cmd::ReportSend(255),
                    true,
                    0x334155,
                    fs * 0.85,
                );
            } else if others.is_empty() {
                ry += fs * 1.8;
                let empty_lbl = match settings.language {
                    Language::Ukrainian => "Інших гравців зараз немає",
                    Language::English => "No other players online",
                    Language::Polish => "Brak innych graczy online",
                    Language::German => "Keine anderen Spieler online",
                    Language::Spanish => "No hay otros jugadores en línea",
                    Language::French => "Aucun autre joueur en ligne",
                    Language::Portuguese => "Nenhum outro jogador online",
                    Language::Italian => "Nessun altro giocatore online",
                    Language::Turkish => "Çevrimiçi başka oyuncu yok",
                    Language::Dutch => "Geen andere spelers online",
                    Language::Czech => "Žádní další hráči online",
                    Language::Russian => "Других игроков сейчас нет",
                };
                text(font, empty_lbl, right_x + pad, ry, fs * 0.9, ha(0xffffff, 0.55));
            } else {
                let mut sorted_peers: Vec<&Other> = others.values().collect();
                sorted_peers.sort_by(|a, b| a.st.name.cmp(&b.st.name));
                let report_btn_lbl = match settings.language {
                    Language::Ukrainian => "⚠ Скарга",
                    Language::English => "⚠ Report",
                    Language::Polish => "⚠ Zgłoś",
                    Language::German => "⚠ Melden",
                    Language::Spanish => "⚠ Reportar",
                    Language::French => "⚠ Signaler",
                    Language::Portuguese => "⚠ Denunciar",
                    Language::Italian => "⚠ Segnala",
                    Language::Turkish => "⚠ Şikayet",
                    Language::Dutch => "⚠ Melden",
                    Language::Czech => "⚠ Nahlásit",
                    Language::Russian => "⚠ Жалоба",
                };
                for peer in sorted_peers.into_iter().take(10) {
                    ry += fs * 2.2;
                    if ry > body.y + body.h - fs * 0.8 {
                        break;
                    }
                    let tag = shared::role_tag(&peer.st.role);
                    let col = hx(shared::role_color_hex(&peer.st.role));
                    text(font, &format!("{}{}", tag, peer.st.name), right_x + pad, ry, fs * 0.92, col);
                    let bw = fs * 6.2;
                    ui.button(
                        font,
                        Rect::new(right_x + right_w - pad - bw, ry - fs * 1.35, bw, fs * 1.8),
                        report_btn_lbl,
                        Cmd::ReportSelect(peer.st.id),
                        true,
                        0x8a3b2e,
                        fs * 0.78,
                    );
                }
            }
        }
        4 => {
            // === СУЧАСНІ НАЛАШТУВАННЯ (MODERN SETTINGS) ===
            let subtab_h = fs * 2.2;
            let subtabs = [
                ("🌐", texts.general_tab),
                ("🎵", texts.audio_tab),
                ("⌨️", texts.controls_tab),
            ];
            let subtab_w = (body.w - pad * 2.0 - 16.0) / 3.0;
            for (i, (icon, label)) in subtabs.iter().enumerate() {
                let rx = body.x + pad + i as f32 * (subtab_w + 8.0);
                let r = Rect::new(rx, body.y + pad, subtab_w, subtab_h);
                let active = ui.settings_subtab == i as u8;
                ui.button(font, r, &format!("{} {}", icon, label), Cmd::SettingsSubtab(i as u8), true, if active { 0x0284c7 } else { 0x1e293b }, fs * 0.9);
            }

            let sbody_y = body.y + pad + subtab_h + fs * 0.8;

            match ui.settings_subtab {
                0 => {
                    // === ЗАГАЛЬНІ: МОВА ТА СЕРВЕРНІ ДІЇ ===
                    let bh = fs * 2.8;
                    let bw = body.w.min(fs * 22.0);
                    text(font, texts.language, body.x + pad, sbody_y + fs * 0.9, fs * 1.1, WHITE);
                    ui.button(font, Rect::new(body.x + pad, sbody_y + fs * 1.5, bw, bh), settings.language.name(), Cmd::ChangeLanguage, true, 0x0284c7, fs);

                    let y_actions = sbody_y + fs * 5.2;
                    text(font, texts.actions, body.x + pad, y_actions, fs * 1.05, Color::from_rgba(148, 163, 184, 255));
                    let items: [(&str, Cmd); 4] = [
                        (texts.build_bridge, Cmd::Bridge),
                        (texts.boat_toggle, Cmd::Boat),
                        (texts.tame_wolf, Cmd::Tame),
                        (texts.change_name, Cmd::NameOpen),
                    ];
                    for (i, (l, c)) in items.iter().enumerate() {
                        ui.button(
                            font,
                            Rect::new(body.x + pad, y_actions + fs * 0.8 + i as f32 * (bh + 8.0), bw, bh),
                            l,
                            *c,
                            true,
                            0x334155,
                            fs,
                        );
                    }
                }
                1 => {
                    // === ЗВУК ТА МУЗИКА ===
                    let bh = fs * 2.6;
                    let bw = body.w.min(fs * 22.0);

                    // Музика
                    text(font, &format!("🎵 {}", texts.music), body.x + pad, sbody_y + fs * 0.9, fs * 1.1, WHITE);
                    let toggle_w = fs * 8.0;
                    ui.button(
                        font,
                        Rect::new(body.x + pad, sbody_y + fs * 1.4, toggle_w, bh * 0.9),
                        if settings.music_enabled { texts.yes } else { texts.no },
                        Cmd::ToggleMusic,
                        true,
                        if settings.music_enabled { 0x10b981 } else { 0x64748b },
                        fs,
                    );

                    if settings.music_enabled {
                        let slider_y = sbody_y + fs * 1.4 + bh * 0.9 + fs * 0.8;
                        let slider_w = bw * 0.7;
                        draw_rectangle(body.x + pad, slider_y, slider_w, fs * 1.5, ha(0x0f172a, 0.9));
                        draw_rectangle(body.x + pad, slider_y, slider_w * settings.music_volume, fs * 1.5, hx(0x0ea5e9));
                        draw_rectangle_lines(body.x + pad, slider_y, slider_w, fs * 1.5, 1.5, hx(0x38bdf8));
                        text(font, &format!("{}: {}%", texts.volume, (settings.music_volume * 100.0) as i32), body.x + pad * 1.5, slider_y + fs * 1.1, fs * 0.85, WHITE);

                        let btn_size = fs * 2.0;
                        ui.button(font, Rect::new(body.x + pad + slider_w + fs, slider_y, btn_size, fs * 1.5), "-", Cmd::MusicVolume(-0.1), true, 0x334155, fs);
                        ui.button(font, Rect::new(body.x + pad + slider_w + fs + btn_size + fs * 0.5, slider_y, btn_size, fs * 1.5), "+", Cmd::MusicVolume(0.1), true, 0x334155, fs);
                    }

                    // Звуки
                    let y_sound = if settings.music_enabled { sbody_y + fs * 8.0 } else { sbody_y + fs * 5.0 };
                    text(font, &format!("🔊 {}", texts.sounds), body.x + pad, y_sound, fs * 1.1, WHITE);
                    ui.button(
                        font,
                        Rect::new(body.x + pad, y_sound + fs * 0.5, toggle_w, bh * 0.9),
                        if settings.sounds_enabled { texts.yes } else { texts.no },
                        Cmd::ToggleSound,
                        true,
                        if settings.sounds_enabled { 0x10b981 } else { 0x64748b },
                        fs,
                    );

                    if settings.sounds_enabled {
                        let slider_y = y_sound + fs * 0.5 + bh * 0.9 + fs * 0.8;
                        let slider_w = bw * 0.7;
                        draw_rectangle(body.x + pad, slider_y, slider_w, fs * 1.5, ha(0x0f172a, 0.9));
                        draw_rectangle(body.x + pad, slider_y, slider_w * settings.sound_volume, fs * 1.5, hx(0x0ea5e9));
                        draw_rectangle_lines(body.x + pad, slider_y, slider_w, fs * 1.5, 1.5, hx(0x38bdf8));
                        text(font, &format!("{}: {}%", texts.volume, (settings.sound_volume * 100.0) as i32), body.x + pad * 1.5, slider_y + fs * 1.1, fs * 0.85, WHITE);

                        let btn_size = fs * 2.0;
                        ui.button(font, Rect::new(body.x + pad + slider_w + fs, slider_y, btn_size, fs * 1.5), "-", Cmd::SoundVolume(-0.1), true, 0x334155, fs);
                        ui.button(font, Rect::new(body.x + pad + slider_w + fs + btn_size + fs * 0.5, slider_y, btn_size, fs * 1.5), "+", Cmd::SoundVolume(0.1), true, 0x334155, fs);
                    }
                }
                _ => {
                    // === КЕРУВАННЯ ТА БІНДИ ===
                    text(font, texts.rebind_hint, body.x + pad, sbody_y + fs * 0.6, fs * 0.85, Color::from_rgba(148, 163, 184, 255));

                    let actions = RebindAction::ALL;
                    let cols = 2;
                    let item_w = (body.w - pad * 3.0) / cols as f32;
                    let item_h = fs * 2.4;
                    let start_y = sbody_y + fs * 1.2;

                    for (idx, &action) in actions.iter().enumerate() {
                        let col = idx % cols;
                        let row = idx / cols;
                        let bx = body.x + pad + col as f32 * (item_w + pad);
                        let by = start_y + row as f32 * (item_h + 6.0);

                        let is_rebinding_this = ui.rebinding == Some(action);
                        let current_key = settings.keybindings.get_key_for_action(action);

                        let action_name = match action {
                            RebindAction::Inventory => texts.inventory,
                            RebindAction::Craft => texts.craft,
                            RebindAction::Action => texts.action,
                            RebindAction::Eat => texts.eat,
                            RebindAction::Drink => texts.drink,
                            RebindAction::Dig => texts.dig,
                            RebindAction::Menu => texts.menu,
                            RebindAction::MoveUp => texts.move_up,
                            RebindAction::MoveDown => texts.move_down,
                            RebindAction::MoveLeft => texts.move_left,
                            RebindAction::MoveRight => texts.move_right,
                        };

                        let btn_label = if is_rebinding_this {
                            format!("{} {} [ ... ]", action.icon(), action_name)
                        } else {
                            format!("{} {} [ {} ]", action.icon(), action_name, current_key)
                        };

                        let col_hex = if is_rebinding_this { 0x0284c7 } else { 0x1e293b };
                        ui.button(font, Rect::new(bx, by, item_w, item_h), &btn_label, Cmd::Rebind(action), true, col_hex, fs * 0.85);
                    }

                    // Кнопка скидання біндів
                    let reset_btn_w = fs * 11.0;
                    let reset_btn_h = fs * 2.0;
                    let reset_y = start_y + (actions.len() as f32 / cols as f32).ceil() * (item_h + 6.0) + fs * 0.4;
                    ui.button(font, Rect::new(body.x + (body.w - reset_btn_w) / 2.0, reset_y, reset_btn_w, reset_btn_h), &format!("🔄 {}", texts.reset_defaults), Cmd::ResetKeybinds, true, 0x475569, fs * 0.85);
                }
            }
        }
        5 => {
            // === ВКЛАДКА АКАУНТУ (ACCOUNT TAB) ===
            draw_account_card(ui, font, acc_ui, g.gold, g.score(), g.caught, g.biggest, g.houses, body, fs, pad, now, false);
        }
        _ => {}
    }

    // Кнопка "Вийти з гри" внизу меню
    let exit_btn_width = fs * 10.0;
    let exit_btn_height = fs * 2.0;
    let exit_btn_x = p.x + (p.w - exit_btn_width) / 2.0;
    let exit_btn_y = p.y + p.h - exit_btn_height - pad;

    ui.button(
        font,
        Rect::new(exit_btn_x, exit_btn_y, exit_btn_width, exit_btn_height),
        texts.quit,
        Cmd::Quit,
        true,
        0xd94f4f,
        fs,
    );
}

fn snapshot(g: &Game, now: f64, name: &str, posted: &HashMap<u32, (u8, u32)>) -> save::Save {
    let p: Vec<(u8, u32)> = posted.values().copied().collect();
    g.to_save(now, name, &p)
}

#[allow(clippy::too_many_arguments)]
fn draw_name_modal(ui: &mut Ui, font: &Font, buf: &str, lang: usize, sw: f32, sh: f32, fs: f32, now: f64, texts: &Texts) {
    const UA: [&str; 4] = ["1234567890", "йцукенгшщзхї", "фівапролджєґ", "ячсмитьбю'-"];
    const RU: [&str; 4] = ["1234567890", "йцукенгшщзхъ", "фывапролджэё", "ячсмитьбю.-"];
    const EN: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl_", "zxcvbnm.-"];
    let rows: &[&str; 4] = match lang {
        0 => &UA,
        1 => &RU,
        _ => &EN,
    };
    draw_rectangle(0.0, 0.0, sw, sh, ha(0x000000, 0.8));
    let p = Rect::new(sw * 0.03, sh * 0.03, sw * 0.94, sh * 0.94);
    draw_rectangle(p.x, p.y, p.w, p.h, ha(0x1d1f1b, 0.97));
    draw_rectangle_lines(p.x, p.y, p.w, p.h, 3.0, hx(0x6b5a3a));
    text_c(font, texts.what_is_your_name, sw / 2.0, p.y + fs * 2.0, fs * 1.4, WHITE);
    text_c(font, texts.name_modal_desc, sw / 2.0, p.y + fs * 3.4, fs * 0.8, ha(0xffffff, 0.7));
    let f = Rect::new(p.x + fs * 2.0, p.y + fs * 4.2, p.w - fs * 4.0, fs * 2.8);
    draw_rectangle(f.x, f.y, f.w, f.h, ha(0x000000, 0.6));
    draw_rectangle_lines(f.x, f.y, f.w, f.h, 2.0, hx(0x58b85f));
    let cursor = if (now * 2.0) as i64 % 2 == 0 { "|" } else { " " };
    text_c(font, &format!("{buf}{cursor}"), sw / 2.0, f.y + f.h * 0.68, fs * 1.4, WHITE);
    let kw = ((p.w - fs * 2.0) / 12.5).min(fs * 3.4);
    let kh = fs * 2.7;
    let top = f.y + f.h + fs * 1.2;
    for (ri, row) in rows.iter().enumerate() {
        let chars: Vec<char> = row.chars().collect();
        let total = chars.len() as f32 * (kw + 4.0);
        for (ci, ch) in chars.iter().enumerate() {
            let r = Rect::new(sw / 2.0 - total / 2.0 + ci as f32 * (kw + 4.0), top + ri as f32 * (kh + 5.0), kw, kh);
            let up = if buf.is_empty() { ch.to_uppercase().next().unwrap_or(*ch) } else { *ch };
            ui.button(font, r, &up.to_string(), Cmd::Key(*ch), true, 0x3d4238, fs * 1.2);
        }
    }
    let y = top + 4.0 * (kh + 5.0) + fs * 0.4;
    let (lw, bw, ow) = (fs * 5.0, fs * 5.5, fs * 7.0);
    let sp = p.w - fs * 2.0 - lw - bw - ow - 24.0;
    let x0 = p.x + fs;
    ui.button(font, Rect::new(x0, y, lw, kh), ["UA", "RU", "EN"][lang], Cmd::Lang, true, 0x4a6fa5, fs);
    ui.button(font, Rect::new(x0 + lw + 8.0, y, sp, kh), texts.space, Cmd::Space, true, 0x3d4238, fs);
    ui.button(font, Rect::new(x0 + lw + sp + 16.0, y, bw, kh), texts.delete_key, Cmd::Back, true, 0x8a3b2e, fs);
    ui.button(font, Rect::new(x0 + lw + sp + bw + 24.0, y, ow, kh), texts.done, Cmd::NameOk, !buf.trim().is_empty(), 0x2f7d36, fs);
}

fn apply_vkb_char_to_account(acc_ui: &mut AccountUiState, c: char) {
    if c.is_control() {
        return;
    }
    match acc_ui.active_field {
        0 => if acc_ui.email.chars().count() < 64 { acc_ui.email.push(c); },
        1 => if acc_ui.password.chars().count() < 32 { acc_ui.password.push(c); },
        2 => if acc_ui.username.chars().count() < 20 { acc_ui.username.push(c); },
        3 => if acc_ui.new_password.chars().count() < 32 { acc_ui.new_password.push(c); },
        4 => if acc_ui.code.chars().count() < 8 && (c.is_ascii_digit() || c.is_alphabetic()) {
            for uc in c.to_uppercase() { acc_ui.code.push(uc); }
        },
        _ => {}
    }
}

fn apply_vkb_backspace_to_account(acc_ui: &mut AccountUiState) {
    match acc_ui.active_field {
        0 => { acc_ui.email.pop(); }
        1 => { acc_ui.password.pop(); }
        2 => { acc_ui.username.pop(); }
        3 => { acc_ui.new_password.pop(); }
        4 => { acc_ui.code.pop(); }
        _ => {}
    }
}

fn apply_vkb_paste_to_account(acc_ui: &mut AccountUiState) {
    if let Some(text) = macroquad::miniquad::window::clipboard_get() {
        let clean = text.trim();
        if acc_ui.active_field == 4 {
            acc_ui.code.clear();
        }
        for c in clean.chars() {
            apply_vkb_char_to_account(acc_ui, c);
        }
    }
}

fn account_field_preview(acc_ui: &AccountUiState) -> (&'static str, &str, bool) {
    match acc_ui.active_field {
        0 => ("Email", &acc_ui.email, false),
        1 => ("Password", &acc_ui.password, true),
        2 => ("Nickname", &acc_ui.username, false),
        3 => ("New Password", &acc_ui.new_password, true),
        4 => ("Code", &acc_ui.code, false),
        _ => ("Email", &acc_ui.email, false),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_virtual_keyboard(
    ui: &mut Ui,
    font: &Font,
    vkb: &VirtualKbState,
    label: &str,
    value: &str,
    mask: bool,
    sw: f32,
    sh: f32,
    fs: f32,
    now: f64,
) {
    let kb_h = (sh * 0.48).clamp(185.0, 270.0);
    let top_y = sh - kb_h;
    draw_rectangle(0.0, top_y, sw, kb_h, ha(0x0b1220, 0.96));
    draw_rectangle_lines(0.0, top_y, sw, kb_h, 2.0, hx(0x38bdf8));

    let pad = 6.0;
    let bar_h = fs * 1.9;
    let bar_y = top_y + pad;
    let btn_paste_w = fs * 5.4;
    let btn_done_w = fs * 5.2;
    let prev_w = (sw - pad * 4.0 - btn_paste_w - btn_done_w).max(80.0);

    draw_rectangle(pad, bar_y, prev_w, bar_h, hx(0x162032));
    draw_rectangle_lines(pad, bar_y, prev_w, bar_h, 1.5, hx(0x2ecc71));
    let shown_val = if mask { "*".repeat(value.chars().count()) } else { value.to_string() };
    let cursor = if (now * 2.5) as i64 % 2 == 0 { "|" } else { "" };
    let line = format!("{}: {}{}", label, shown_val, cursor);
    text(font, &line, pad + 8.0, bar_y + bar_h * 0.68, fs * 0.85, WHITE);

    ui.button(font, Rect::new(pad * 2.0 + prev_w, bar_y, btn_paste_w, bar_h), "Paste", Cmd::KbPaste, true, 0x2563eb, fs * 0.78);
    ui.button(font, Rect::new(pad * 3.0 + prev_w + btn_paste_w, bar_y, btn_done_w, bar_h), "Done", Cmd::KbDone, true, 0x27ae60, fs * 0.8);

    let keys_top = bar_y + bar_h + pad;
    let rows_area_h = kb_h - (keys_top - top_y) - pad;
    let row_gap = 4.0;
    let row_h = ((rows_area_h - row_gap * 4.0) / 5.0).max(24.0);

    let r0: [&str; 10] = if vkb.symbols {
        ["!", "@", "#", "$", "%", "^", "&", "*", "(", ")"]
    } else {
        ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
    };
    let r1: [&str; 10] = if vkb.symbols {
        ["-", "_", "=", "+", "[", "]", "{", "}", "/", "\\"]
    } else {
        ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"]
    };
    let r2: [&str; 10] = if vkb.symbols {
        [":", ";", "\"", "'", "<", ">", ",", ".", "?", "~"]
    } else {
        ["a", "s", "d", "f", "g", "h", "j", "k", "l", "@"]
    };
    let r3_mid: [&str; 9] = if vkb.symbols {
        ["|", "`", "z", "x", "c", "v", "b", "n", "m"]
    } else {
        ["z", "x", "c", "v", "b", "n", "m", ".", "_"]
    };

    let mut draw_row = |y: f32, keys: &[&str]| {
        let gap = 4.0;
        let kw = (sw - pad * 2.0 - gap * (keys.len() as f32 - 1.0)) / keys.len() as f32;
        for (i, k) in keys.iter().enumerate() {
            let ch = k.chars().next().unwrap_or(' ');
            let disp = if vkb.shift && ch.is_ascii_alphabetic() {
                ch.to_ascii_uppercase().to_string()
            } else {
                (*k).to_string()
            };
            let x = pad + i as f32 * (kw + gap);
            ui.button(font, Rect::new(x, y, kw, row_h), &disp, Cmd::KbChar(ch), true, 0x1e293b, fs * 0.9);
        }
    };

    draw_row(keys_top, &r0);
    draw_row(keys_top + (row_h + row_gap), &r1);
    draw_row(keys_top + (row_h + row_gap) * 2.0, &r2);

    // Ряд 4: Shift + 9 клавіш + Backspace
    let y3 = keys_top + (row_h + row_gap) * 3.0;
    let gap = 4.0;
    let side_w = (sw - pad * 2.0) * 0.13;
    let mid_w = (sw - pad * 2.0 - side_w * 2.0 - gap * 10.0) / 9.0;
    ui.button(font, Rect::new(pad, y3, side_w, row_h), if vkb.shift { "ABC" } else { "abc" }, Cmd::KbShift, true, if vkb.shift { 0x0284c7 } else { 0x334155 }, fs * 0.78);
    for (i, k) in r3_mid.iter().enumerate() {
        let ch = k.chars().next().unwrap_or(' ');
        let disp = if vkb.shift && ch.is_ascii_alphabetic() {
            ch.to_ascii_uppercase().to_string()
        } else {
            (*k).to_string()
        };
        let x = pad + side_w + gap + i as f32 * (mid_w + gap);
        ui.button(font, Rect::new(x, y3, mid_w, row_h), &disp, Cmd::KbChar(ch), true, 0x1e293b, fs * 0.9);
    }
    ui.button(font, Rect::new(sw - pad - side_w, y3, side_w, row_h), "<-", Cmd::KbBackspace, true, 0x7f1d1d, fs * 0.85);

    // Ряд 5: !@# | - | Space | . | @ | OK
    let y4 = keys_top + (row_h + row_gap) * 4.0;
    let sym_w = (sw - pad * 2.0) * 0.14;
    let small_w = (sw - pad * 2.0) * 0.10;
    let ok_w = (sw - pad * 2.0) * 0.16;
    let space_w = sw - pad * 2.0 - sym_w - small_w * 3.0 - ok_w - gap * 5.0;
    let mut x = pad;
    ui.button(font, Rect::new(x, y4, sym_w, row_h), if vkb.symbols { "ABC" } else { "!@#" }, Cmd::KbSymbols, true, 0x334155, fs * 0.8);
    x += sym_w + gap;
    ui.button(font, Rect::new(x, y4, small_w, row_h), "-", Cmd::KbChar('-'), true, 0x1e293b, fs * 0.9);
    x += small_w + gap;
    ui.button(font, Rect::new(x, y4, space_w, row_h), "Space", Cmd::KbChar(' '), true, 0x1e293b, fs * 0.82);
    x += space_w + gap;
    ui.button(font, Rect::new(x, y4, small_w, row_h), ".", Cmd::KbChar('.'), true, 0x1e293b, fs * 0.9);
    x += small_w + gap;
    ui.button(font, Rect::new(x, y4, small_w, row_h), "@", Cmd::KbChar('@'), true, 0x1e293b, fs * 0.9);
    x += small_w + gap;
    ui.button(font, Rect::new(x, y4, ok_w, row_h), "OK", Cmd::KbDone, true, 0x2f7d36, fs * 0.85);
}
