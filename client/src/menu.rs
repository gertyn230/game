//! Головне меню гри з екраном завантаження

use macroquad::prelude::*;
use crate::i18n::Texts;
use crate::settings::Settings;
use crate::settings_menu::SettingsMenu;

#[derive(Clone, Copy, PartialEq)]
pub enum MenuState {
    Loading,
    MainMenu,
    Settings,
    InGame,
}

#[derive(Clone, Copy, PartialEq)]
pub enum MenuAction {
    Play,
    Continue,
    NewGame,
    OpenSettings,
    CloseSettings,
    OpenAccount,
    OpenWebsite,
    LogoutAccount,
    Quit,
    Back,
    Close,
    Disconnect,
}

pub struct Menu {
    pub state: MenuState,
    pub loading_progress: f32,
    pub loading_message: String,
    pub selected_button: usize,
    pub has_save: bool,
    particles: Vec<Particle>,
    clouds: Vec<Cloud>,
    stars: Vec<Star>,
    background: Option<Texture2D>,
    // Меню налаштувань
    pub settings_menu: SettingsMenu,
    pub notice: Option<String>,
}

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    alpha: f32,
    life: f32,
}

struct Cloud {
    x: f32,
    y: f32,
    speed: f32,
    scale: f32,
}

struct Star {
    x: f32,
    y: f32,
    brightness: f32,
    twinkle_speed: f32,
}

impl Menu {
    pub fn new() -> Self {
        let mut particles = Vec::new();
        for _ in 0..30 {
            particles.push(Particle {
                x: rand::gen_range(0.0, 1920.0),
                y: rand::gen_range(0.0, 1080.0),
                vx: rand::gen_range(-10.0, 10.0),
                vy: rand::gen_range(-30.0, -10.0),
                size: rand::gen_range(1.0, 3.0),
                alpha: rand::gen_range(0.3, 0.7),
                life: 1.0,
            });
        }

        let mut clouds = Vec::new();
        for i in 0..5 {
            clouds.push(Cloud {
                x: rand::gen_range(0.0, 1920.0),
                y: 100.0 + i as f32 * 80.0,
                speed: rand::gen_range(5.0, 15.0),
                scale: rand::gen_range(0.8, 1.5),
            });
        }

        let mut stars = Vec::new();
        for _ in 0..100 {
            stars.push(Star {
                x: rand::gen_range(0.0, 1920.0),
                y: rand::gen_range(0.0, 600.0),
                brightness: rand::gen_range(0.3, 1.0),
                twinkle_speed: rand::gen_range(1.0, 3.0),
            });
        }

        Menu {
            state: MenuState::Loading,
            loading_progress: 0.0,
            loading_message: String::from(""),
            selected_button: 0,
            has_save: false,
            particles,
            clouds,
            stars,
            background: None,
            settings_menu: SettingsMenu::new(),
            notice: None,
        }
    }

    /// Завантажує фонове зображення для меню
    pub async fn load_background(&mut self) {
        // Вбудована заставка - працює на всіх платформах без папки assets!
        const BACKGROUND_PNG: &[u8] = include_bytes!("../assets/menu_background.png");

        match image::load_from_memory(BACKGROUND_PNG) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let width = rgba.width() as u16;
                let height = rgba.height() as u16;
                let bytes = rgba.into_raw();

                let texture = Texture2D::from_rgba8(width, height, &bytes);
                self.background = Some(texture);
                println!("✅ Background loaded from embedded data!");
            }
            Err(e) => {
                println!("❌ Failed to load embedded background: {:?}", e);
            }
        }
    }

    pub fn update_loading(&mut self, progress: f32, message: &str) {
        self.loading_progress = progress.clamp(0.0, 1.0);
        self.loading_message = message.to_string();
    }

    pub fn update_particles(&mut self, dt: f32, sw: f32, sh: f32) {
        if sw <= 0.0 || sh <= 0.0 {
            return;
        }

        // Оновлення частинок
        for p in &mut self.particles {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.life -= dt * 0.2;

            // Респавн частинок
            if p.life <= 0.0 || p.y < -10.0 || p.x < -10.0 || p.x > sw + 10.0 {
                p.x = rand::gen_range(0.0, sw);
                p.y = sh + 10.0;
                p.vx = rand::gen_range(-20.0, 20.0);
                p.vy = rand::gen_range(-60.0, -20.0);
                p.size = rand::gen_range(2.0, 6.0);
                p.alpha = rand::gen_range(0.2, 0.6);
                p.life = 1.0;
            }
        }
    }

    fn draw_particles(&self) {
        for p in &self.particles {
            let alpha = (p.alpha * p.life * 255.0) as u8;
            draw_circle(p.x, p.y, p.size, Color::from_rgba(236, 232, 220, alpha));
        }
    }

    fn draw_pixel_background(&mut self, sw: f32, sh: f32) {
        let time = get_time() as f32;

        // Небо з градієнтом (день/ніч)
        let is_day = (time / 30.0) % 2.0 < 1.0;
        let sky_top = if is_day {
            Color::from_rgba(135, 206, 235, 255) // Блакитне небо
        } else {
            Color::from_rgba(25, 25, 50, 255) // Нічне небо
        };
        let sky_bottom = if is_day {
            Color::from_rgba(200, 220, 240, 255)
        } else {
            Color::from_rgba(40, 40, 70, 255)
        };

        // Градієнт неба
        for i in 0..100 {
            let y = (i as f32 / 100.0) * sh * 0.7;
            let t = i as f32 / 100.0;
            let color = Color::new(
                sky_top.r * (1.0 - t) + sky_bottom.r * t,
                sky_top.g * (1.0 - t) + sky_bottom.g * t,
                sky_top.b * (1.0 - t) + sky_bottom.b * t,
                1.0,
            );
            draw_rectangle(0.0, y, sw, sh * 0.7 / 100.0, color);
        }

        // Зірки вночі
        if !is_day {
            for star in &self.stars {
                let twinkle = ((time * star.twinkle_speed).sin() * 0.3 + 0.7) * star.brightness;
                let alpha = (twinkle * 255.0) as u8;
                draw_rectangle(star.x, star.y, 2.0, 2.0, Color::from_rgba(255, 255, 200, alpha));
            }
        }

        // Сонце/Місяць
        let celestial_y = sh * 0.15;
        if is_day {
            // Сонце
            draw_circle(sw * 0.85, celestial_y, 40.0, Color::from_rgba(255, 220, 100, 255));
            draw_circle(sw * 0.85, celestial_y, 35.0, Color::from_rgba(255, 240, 150, 255));
        } else {
            // Місяць
            draw_circle(sw * 0.85, celestial_y, 35.0, Color::from_rgba(240, 240, 255, 255));
            draw_circle(sw * 0.85 - 10.0, celestial_y - 5.0, 30.0, sky_top);
        }

        // Оновлення та малювання хмар
        for cloud in &mut self.clouds {
            cloud.x += cloud.speed * 0.016;
            if cloud.x > sw + 200.0 {
                cloud.x = -200.0;
            }

            // Піксельна хмара
            let cx = cloud.x;
            let cy = cloud.y;
            let s = cloud.scale * 8.0;
            let cloud_color = if is_day {
                Color::from_rgba(255, 255, 255, 200)
            } else {
                Color::from_rgba(80, 80, 100, 150)
            };

            // Хмара з піксельними блоками
            draw_rectangle(cx + s * 2.0, cy, s * 4.0, s, cloud_color);
            draw_rectangle(cx + s, cy + s, s * 6.0, s, cloud_color);
            draw_rectangle(cx, cy + s * 2.0, s * 8.0, s, cloud_color);
            draw_rectangle(cx + s, cy + s * 3.0, s * 6.0, s, cloud_color);
        }

        // Далекі гори (задній план)
        let mountain_color_far = if is_day {
            Color::from_rgba(120, 140, 160, 255)
        } else {
            Color::from_rgba(40, 45, 60, 255)
        };
        for i in 0..10 {
            let x = i as f32 * (sw / 10.0);
            let peak_height = 150.0 + ((i as f32 * 0.7).sin() * 80.0);
            let base_y = sh * 0.5;

            // Трикутник гори
            for y in 0..peak_height as i32 {
                let width = (peak_height - y as f32) * 2.0;
                draw_rectangle(x + sw / 20.0 - width / 2.0, base_y - y as f32, width, 1.0, mountain_color_far);
            }
        }

        // Середні гори
        let mountain_color_mid = if is_day {
            Color::from_rgba(80, 120, 100, 255)
        } else {
            Color::from_rgba(30, 40, 45, 255)
        };
        for i in 0..8 {
            let x = i as f32 * (sw / 8.0) + 50.0;
            let peak_height = 200.0 + ((i as f32 * 1.2).sin() * 100.0);
            let base_y = sh * 0.6;

            for y in 0..peak_height as i32 {
                let width = (peak_height - y as f32) * 1.8;
                draw_rectangle(x - width / 2.0, base_y - y as f32, width, 1.0, mountain_color_mid);
            }
        }

        // Передні гори
        let mountain_color_front = if is_day {
            Color::from_rgba(60, 100, 80, 255)
        } else {
            Color::from_rgba(25, 35, 40, 255)
        };
        for i in 0..6 {
            let x = i as f32 * (sw / 6.0);
            let peak_height = 250.0 + ((i as f32 * 0.5).sin() * 120.0);
            let base_y = sh * 0.7;

            for y in 0..peak_height as i32 {
                let width = (peak_height - y as f32) * 1.5;
                draw_rectangle(x + sw / 12.0 - width / 2.0, base_y - y as f32, width, 1.0, mountain_color_front);
            }
        }

        // Земля/трава
        let ground_color = if is_day {
            Color::from_rgba(90, 140, 90, 255)
        } else {
            Color::from_rgba(40, 50, 40, 255)
        };
        draw_rectangle(0.0, sh * 0.7, sw, sh * 0.3, ground_color);

        // Піксельні дерева
        let tree_color = if is_day {
            Color::from_rgba(50, 80, 50, 255)
        } else {
            Color::from_rgba(30, 40, 30, 255)
        };
        let trunk_color = if is_day {
            Color::from_rgba(100, 70, 50, 255)
        } else {
            Color::from_rgba(60, 50, 40, 255)
        };

        for i in 0..15 {
            let tx = i as f32 * (sw / 15.0) + (time * 0.01).sin() * 5.0;
            let ty = sh * 0.7 - 10.0;
            let tree_size = 12.0 + (i as f32 * 0.5).sin() * 6.0;

            // Стовбур
            draw_rectangle(tx - tree_size * 0.2, ty - tree_size, tree_size * 0.4, tree_size, trunk_color);

            // Крона (піксельна)
            draw_rectangle(tx - tree_size * 0.8, ty - tree_size * 2.0, tree_size * 1.6, tree_size * 0.3, tree_color);
            draw_rectangle(tx - tree_size * 0.6, ty - tree_size * 2.3, tree_size * 1.2, tree_size * 0.3, tree_color);
            draw_rectangle(tx - tree_size * 0.4, ty - tree_size * 2.6, tree_size * 0.8, tree_size * 0.3, tree_color);
            draw_rectangle(tx - tree_size * 0.2, ty - tree_size * 2.9, tree_size * 0.4, tree_size * 0.3, tree_color);
        }

        // Трава (піксельна)
        for i in 0..200 {
            let gx = (i as f32 * sw / 200.0 + time * 2.0).rem_euclid(sw);
            let gh = 5.0 + ((i as f32 * 0.3 + time).sin() * 3.0);
            draw_rectangle(gx, sh * 0.7 - gh, 2.0, gh, if is_day {
                Color::from_rgba(100, 180, 100, 200)
            } else {
                Color::from_rgba(50, 70, 50, 150)
            });
        }
    }

    pub fn finish_loading(&mut self) {
        self.state = MenuState::MainMenu;
    }

    pub fn draw_loading(&mut self, font: &Font, _texts: &Texts) {
        let (sw, sh) = (screen_width(), screen_height());
        let fs = (sw.min(sh) * 0.036).clamp(14.0, 26.0);
        let t = get_time();

        // Глибокий нічний фон лісу
        clear_background(Color::from_rgba(12, 18, 24, 255));

        // М'який градієнт неба (горизонтальні піксельні смуги)
        for i in 0..8 {
            let y0 = (i as f32 / 8.0) * sh;
            let h = sh / 8.0 + 1.0;
            let lift = (i as f32 * 2.5) as u8;
            draw_rectangle(0.0, y0, sw, h, Color::from_rgba(12 + lift / 2, 18 + lift, 26 + lift, 255));
        }

        // Зірки та світлячки
        for i in 0..24 {
            let fx = (((i * 197 + 31) % 1000) as f32 / 1000.0) * sw;
            let fy = (((i * 313 + 73) % 720) as f32 / 1000.0) * sh + (t as f32 * 0.7 + i as f32).sin() * 4.0;
            let pulse = (0.25 + 0.55 * ((t * 1.4 + i as f64 * 0.8).sin() * 0.5 + 0.5)) as f32;
            let col = if i % 3 == 0 {
                Color::from_rgba(56, 189, 248, (pulse * 170.0) as u8)
            } else {
                Color::from_rgba(110, 231, 183, (pulse * 150.0) as u8)
            };
            let sz = if i % 4 == 0 { 3.0 } else { 2.0 };
            draw_rectangle(fx, fy, sz, sz, col);
        }

        // Силует піксельних пагорбів унизу
        let hill_cols = [
            Color::from_rgba(18, 32, 30, 255),
            Color::from_rgba(24, 46, 38, 255),
        ];
        for (layer, col) in hill_cols.iter().enumerate() {
            let base_y = sh * (0.80 + layer as f32 * 0.08);
            let step = (sw / 18.0).max(24.0);
            for j in 0..20 {
                let x = j as f32 * step;
                let offset = ((j * 7 + layer * 5) % 4) as f32 * (sh * 0.025);
                draw_rectangle(x, base_y - offset, step + 1.0, sh - (base_y - offset), *col);
            }
        }

        // Центральна картка завантаження
        let card_w = (sw * 0.62).clamp(300.0, 560.0);
        let card_h = (fs * 11.5).clamp(210.0, 320.0);
        let card_x = (sw - card_w) / 2.0;
        let card_y = (sh - card_h) / 2.0;

        // Тінь + рамка картки
        draw_rectangle(card_x + 5.0, card_y + 6.0, card_w, card_h, Color::from_rgba(0, 0, 0, 120));
        draw_rectangle(card_x, card_y, card_w, card_h, Color::from_rgba(17, 25, 34, 235));
        draw_rectangle_lines(card_x, card_y, card_w, card_h, 2.0, Color::from_rgba(56, 189, 248, 110));
        draw_rectangle(card_x + 2.0, card_y + 2.0, card_w - 4.0, 3.0, Color::from_rgba(52, 211, 153, 180));

        // Назва гри з піксельною тінню
        let title = "PIXEL VILLAGE";
        let title_fs = (fs * 2.05).clamp(26.0, 54.0) as u16;
        let title_m = measure_text(title, Some(font), title_fs, 1.0);
        let title_x = sw / 2.0 - title_m.width / 2.0;
        let title_y = card_y + card_h * 0.30;
        draw_text_ex(
            title,
            title_x + 3.0,
            title_y + 3.0,
            TextParams { font: Some(font), font_size: title_fs, color: Color::from_rgba(0, 0, 0, 180), ..Default::default() },
        );
        draw_text_ex(
            title,
            title_x,
            title_y,
            TextParams { font: Some(font), font_size: title_fs, color: Color::from_rgba(248, 250, 252, 255), ..Default::default() },
        );

        // Бейдж версії
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let ver_fs = (fs * 0.78).max(12.0) as u16;
        let ver_m = measure_text(&version, Some(font), ver_fs, 1.0);
        let pill_w = ver_m.width + 20.0;
        let pill_h = ver_fs as f32 * 1.55;
        let pill_x = sw / 2.0 - pill_w / 2.0;
        let pill_y = title_y + fs * 0.65;
        draw_rectangle(pill_x, pill_y, pill_w, pill_h, Color::from_rgba(30, 58, 58, 220));
        draw_rectangle_lines(pill_x, pill_y, pill_w, pill_h, 1.0, Color::from_rgba(52, 211, 153, 140));
        draw_text_ex(
            &version,
            sw / 2.0 - ver_m.width / 2.0,
            pill_y + pill_h * 0.72,
            TextParams { font: Some(font), font_size: ver_fs, color: Color::from_rgba(110, 231, 183, 255), ..Default::default() },
        );

        // Прогрес-бар
        let bar_w = card_w - 64.0;
        let bar_h = 16.0;
        let bar_x = card_x + 32.0;
        let bar_y = card_y + card_h * 0.68;
        let pct = self.loading_progress.clamp(0.0, 1.0);

        draw_rectangle(bar_x, bar_y, bar_w, bar_h, Color::from_rgba(28, 38, 48, 255));
        let fill_w = (bar_w - 4.0) * pct;
        if fill_w > 1.0 {
            draw_rectangle(bar_x + 2.0, bar_y + 2.0, fill_w, bar_h - 4.0, Color::from_rgba(16, 185, 129, 255));
            draw_rectangle(bar_x + 2.0, bar_y + 2.0, fill_w, 4.0, Color::from_rgba(110, 231, 183, 220));
        }
        draw_rectangle_lines(bar_x, bar_y, bar_w, bar_h, 1.5, Color::from_rgba(71, 85, 105, 220));

        // Підпис статусу (ліворуч) та відсоток (праворуч) над баром
        let info_fs = (fs * 0.82).max(13.0) as u16;
        let dots = ".".repeat((t * 2.0) as usize % 4);
        let msg = format!("{}{}", self.loading_message.trim_end_matches('.'), dots);
        draw_text_ex(
            &msg,
            bar_x,
            bar_y - 10.0,
            TextParams { font: Some(font), font_size: info_fs, color: Color::from_rgba(203, 213, 225, 235), ..Default::default() },
        );
        let percent_text = format!("{}%", (pct * 100.0) as u32);
        let pct_m = measure_text(&percent_text, Some(font), info_fs, 1.0);
        draw_text_ex(
            &percent_text,
            bar_x + bar_w - pct_m.width,
            bar_y - 10.0,
            TextParams { font: Some(font), font_size: info_fs, color: Color::from_rgba(56, 189, 248, 255), ..Default::default() },
        );
    }

    pub fn draw_main_menu(&mut self, font: &Font, texts: &Texts, account_user: Option<&str>, account_gold: u32) -> Option<MenuAction> {
        let (sw, sh) = (screen_width(), screen_height());
        let fs = (sw.min(sh) * 0.04).max(16.0);

        // Малюємо фон (або згенеровану заставку, або піксельний фон)
        if let Some(bg) = &self.background {
            draw_texture_ex(
                bg,
                0.0,
                0.0,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(sw, sh)),
                    ..Default::default()
                },
            );
        } else {
            // Якщо заставка не завантажилась, малюємо піксельний фон
            self.draw_pixel_background(sw, sh);
        }

        let mut action = None;

        // Верхній бейдж статусу акаунта (в правому верхньому кутку, щоб не закривати логотип)
        let top_bar_y = 16.0;
        let badge_h = 36.0;
        let badge_w = 260.0f32.min(sw * 0.45);
        let badge_x = sw - badge_w - 20.0;

        if let Some(user) = account_user {
            let hovered = is_button_hovered(badge_x, top_bar_y, badge_w, badge_h);
            let clicked = is_button_clicked(badge_x, top_bar_y, badge_w, badge_h);
            let bg_col = if hovered { Color::from_rgba(28, 48, 28, 240) } else { Color::from_rgba(18, 30, 18, 220) };
            draw_rectangle(badge_x, top_bar_y, badge_w, badge_h, bg_col);
            draw_rectangle_lines(badge_x, top_bar_y, badge_w, badge_h, 2.0, Color::from_rgba(46, 204, 113, if hovered { 255 } else { 180 }));

            // Зелена піксельна цятка статусу (без емодзі)
            draw_circle(badge_x + 16.0, top_bar_y + badge_h / 2.0, 4.5, Color::from_rgba(46, 204, 113, 255));

            let label = format!("{} | {} G", user, account_gold);
            let font_sz = 15u16;
            let text_m = measure_text(&label, Some(font), font_sz, 1.0);
            draw_text_ex(&label, badge_x + 28.0, top_bar_y + badge_h / 2.0 + text_m.height * 0.35, TextParams {
                font: Some(font),
                font_size: font_sz,
                color: if hovered { Color::from_rgba(255, 255, 200, 255) } else { Color::from_rgba(235, 255, 235, 255) },
                ..Default::default()
            });

            if clicked {
                action = Some(MenuAction::OpenAccount);
            }
        } else {
            let hovered = is_button_hovered(badge_x, top_bar_y, badge_w, badge_h);
            let clicked = is_button_clicked(badge_x, top_bar_y, badge_w, badge_h);
            let bg_col = if hovered { Color::from_rgba(55, 45, 25, 245) } else { Color::from_rgba(28, 22, 16, 220) };
            draw_rectangle(badge_x, top_bar_y, badge_w, badge_h, bg_col);
            draw_rectangle_lines(badge_x, top_bar_y, badge_w, badge_h, 2.0, if hovered { Color::from_rgba(241, 196, 15, 255) } else { Color::from_rgba(160, 120, 50, 180) });

            // Світла цятка статусу (без емодзі)
            draw_circle(badge_x + 16.0, top_bar_y + badge_h / 2.0, 4.0, Color::from_rgba(200, 200, 200, 200));

            let label = format!("[ {} ]", texts.not_logged_in);
            let font_sz = 14u16;
            let text_m = measure_text(&label, Some(font), font_sz, 1.0);
            draw_text_ex(&label, badge_x + 28.0, top_bar_y + badge_h / 2.0 + text_m.height * 0.35, TextParams {
                font: Some(font),
                font_size: font_sz,
                color: if hovered { Color::from_rgba(255, 235, 160, 255) } else { Color::from_rgba(210, 210, 210, 255) },
                ..Default::default()
            });

            if clicked {
                action = Some(MenuAction::OpenAccount);
            }
        }

        // Кнопки меню - акуратний дерев'яний стиль, оптимальні розміри
        let button_width = (sw * 0.40).clamp(320.0, 440.0);
        let button_height = (sh * 0.07).clamp(46.0, 56.0);
        let button_spacing = (sh * 0.016).clamp(10.0, 15.0);

        let buttons = vec![
            (if self.has_save { texts.continue_game } else { texts.play }, MenuAction::Play),
            (texts.btn_account, MenuAction::OpenAccount),
            (texts.settings, MenuAction::OpenSettings),
            (texts.btn_website, MenuAction::OpenWebsite),
            (texts.quit, MenuAction::Quit),
        ];

        let total_btns_h = buttons.len() as f32 * (button_height + button_spacing) - button_spacing;
        // Розміщуємо кнопки в середньо-нижній частині екрана ПІД логотипом "Pixel Village"
        let start_y = (sh * 0.43).max(235.0).min(sh - total_btns_h - 30.0);

        for (i, (label, btn_action)) in buttons.iter().enumerate() {
            let y = start_y + i as f32 * (button_height + button_spacing);
            let x = (sw - button_width) / 2.0;

            let hovered = is_button_hovered(x, y, button_width, button_height);
            let clicked = is_button_clicked(x, y, button_width, button_height);

            // М'яка піксельна тінь кнопки
            draw_rectangle(x + 4.0, y + 4.0, button_width, button_height, Color::from_rgba(15, 15, 20, 160));

            // Дерев'яна планка з насиченим теплим кольором
            let btn_color = if hovered {
                Color::from_rgba(175, 110, 52, 255) // Тепле золотисте дерево при наведенні
            } else {
                Color::from_rgba(142, 85, 38, 255) // Насичений благородний дуб
            };
            draw_rectangle(x, y, button_width, button_height, btn_color);

            // Верхній відблиск дошки (3D фаска)
            draw_line(x + 2.0, y + 2.0, x + button_width - 2.0, y + 2.0, 2.0,
                if hovered { Color::from_rgba(240, 180, 110, 220) } else { Color::from_rgba(200, 140, 80, 180) });

            // Нижнє затемнення дошки (3D фаска)
            draw_line(x + 2.0, y + button_height - 2.0, x + button_width - 2.0, y + button_height - 2.0, 2.0,
                Color::from_rgba(70, 35, 15, 220));

            // Внутрішня декоративна рамка
            draw_rectangle_lines(x + 3.0, y + 3.0, button_width - 6.0, button_height - 6.0, 1.5,
                if hovered { Color::from_rgba(255, 220, 150, 140) } else { Color::from_rgba(190, 120, 60, 100) });

            // Зовнішня темна рамка
            draw_rectangle_lines(x, y, button_width, button_height, 2.5,
                Color::from_rgba(65, 32, 12, 255));

            // Декоративні заклепки/цвяхи по кутах (3x3 з відблиском)
            let nail_size = 3.0;
            for (nx, ny) in [
                (x + 7.0, y + 7.0),
                (x + button_width - 10.0, y + 7.0),
                (x + 7.0, y + button_height - 10.0),
                (x + button_width - 10.0, y + button_height - 10.0),
            ] {
                draw_rectangle(nx + 1.0, ny + 1.0, nail_size, nail_size, Color::from_rgba(40, 20, 10, 200));
                draw_rectangle(nx, ny, nail_size, nail_size, Color::from_rgba(235, 205, 135, 255));
            }

            // Динамічний підбір розміру шрифту (текст гарантовано не вилазить за межі дошки)
            let mut font_size = ((button_height * 0.44).clamp(18.0, 24.0)) as u16;
            let max_text_w = button_width - 48.0;
            while font_size > 14 {
                let m = measure_text(label, Some(font), font_size, 1.0);
                if m.width <= max_text_w {
                    break;
                }
                font_size -= 1;
            }

            let text_color = if hovered {
                Color::from_rgba(255, 255, 200, 255) // Сяючий золотистий
            } else {
                Color::from_rgba(255, 245, 225, 255) // М'який теплий крем
            };

            let text_measure = measure_text(label, Some(font), font_size, 1.0);
            let text_x = x + (button_width - text_measure.width) / 2.0;
            let text_y = y + button_height / 2.0 + text_measure.height * 0.35;

            // Тінь тексту
            draw_text_ex(
                label,
                text_x + 1.5,
                text_y + 1.5,
                TextParams {
                    font: Some(font),
                    font_size,
                    color: Color::from_rgba(20, 10, 5, 220),
                    ..Default::default()
                },
            );

            // Основний текст
            draw_text_ex(
                label,
                text_x,
                text_y,
                TextParams {
                    font: Some(font),
                    font_size,
                    color: text_color,
                    ..Default::default()
                },
            );

            if clicked {
                action = Some(*btn_action);
            }
        }

        if let Some(ref notice) = self.notice {
            let bw = (sw * 0.82).min(680.0);
            let bx = (sw - bw) * 0.5;
            let by = 18.0;
            let mut nfs = (fs * 0.68).clamp(13.0, 20.0) as u16;
            let mut nm = measure_text(notice, Some(font), nfs, 1.0);
            while nm.width > bw - 28.0 && nfs > 11 {
                nfs -= 1;
                nm = measure_text(notice, Some(font), nfs, 1.0);
            }
            let bh = nm.height + 20.0;
            draw_rectangle(bx, by, bw, bh, Color::from_rgba(127, 29, 29, 225));
            draw_rectangle_lines(bx, by, bw, bh, 2.0, Color::from_rgba(248, 113, 113, 255));
            draw_text_ex(
                notice,
                bx + (bw - nm.width) * 0.5,
                by + bh * 0.5 + nm.height * 0.34,
                TextParams {
                    font: Some(font),
                    font_size: nfs,
                    color: Color::from_rgba(254, 226, 226, 255),
                    ..Default::default()
                },
            );
        }

        // Версія гри в правому нижньому куті
        let version = env!("CARGO_PKG_VERSION");
        let version_text = format!("v{}", version);
        let version_fs = (fs * 0.7).max(12.0);
        let version_measure = measure_text(&version_text, Some(font), version_fs as u16, 1.0);
        let version_x = sw - version_measure.width - 20.0;
        let version_y = sh - 20.0;

        // Тінь версії
        draw_text_ex(
            &version_text,
            version_x + 1.0,
            version_y + 1.0,
            TextParams {
                font: Some(font),
                font_size: version_fs as u16,
                color: Color::from_rgba(0, 0, 0, 100),
                ..Default::default()
            },
        );

        // Текст версії
        draw_text_ex(
            &version_text,
            version_x,
            version_y,
            TextParams {
                font: Some(font),
                font_size: version_fs as u16,
                color: Color::from_rgba(200, 200, 200, 180),
                ..Default::default()
            },
        );

        action
    }

    pub fn draw_settings_menu(&mut self, font: &Font, texts: &Texts, settings: &mut Settings) -> Option<MenuAction> {
        let (sw, sh) = (screen_width(), screen_height());
        if let Some(bg) = &self.background {
            draw_texture_ex(
                bg,
                0.0,
                0.0,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(sw, sh)),
                    ..Default::default()
                },
            );
        } else {
            self.draw_pixel_background(sw, sh);
        }

        let (should_close, should_disconnect) = self.settings_menu.draw(font, texts, settings);

        if should_disconnect {
            return Some(MenuAction::Disconnect);
        }

        if should_close {
            return Some(MenuAction::CloseSettings);
        }

        None
    }
}

// Допоміжні функції

fn is_button_hovered(x: f32, y: f32, w: f32, h: f32) -> bool {
    let (mx, my) = mouse_position();
    let mouse_hover = mx >= x && mx <= x + w && my >= y && my <= y + h;
    let touch_hover = touches().iter().any(|t| t.position.x >= x && t.position.x <= x + w && t.position.y >= y && t.position.y <= y + h);
    mouse_hover || touch_hover
}

fn is_button_clicked(x: f32, y: f32, w: f32, h: f32) -> bool {
    let (mx, my) = mouse_position();
    let mouse_clicked = is_mouse_button_pressed(MouseButton::Left) && mx >= x && mx <= x + w && my >= y && my <= y + h;
    let touch_clicked = touches().iter().any(|t| {
        (t.phase == TouchPhase::Started || t.phase == TouchPhase::Ended) &&
        t.position.x >= x && t.position.x <= x + w && t.position.y >= y && t.position.y <= y + h
    });
    mouse_clicked || touch_clicked
}
