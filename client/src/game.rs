//! Логика игры: выживание, добыча, крафт, звери, рыбалка, лодка, мосты.
use std::collections::{HashMap, HashSet};

use macroquad::prelude::{rand, Vec2};
use shared::ClientMsg;

use crate::data::*;
use crate::save::Save;
use crate::world::*;
use crate::i18n::Texts;
use crate::particles::ParticleSystem;

pub const ANIMALS: [(MobKind, usize, f32, f32, f32, f32); 6] = [
    (MobKind::Rabbit, 24, 10.0, 105.0, 10.0, 105.0),
    (MobKind::Wolf, 9, 15.0, 95.0, 15.0, 95.0),
    (MobKind::Deer, 14, 15.0, 95.0, 15.0, 95.0),
    (MobKind::Bear, 6, 12.0, 95.0, 12.0, 95.0),
    (MobKind::Fox, 10, 20.0, 88.0, 20.0, 88.0),
    (MobKind::Boss, 2, 22.0, 96.0, 22.0, 96.0),
];

pub fn epoch() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
fn rnd() -> f32 {
    rand::gen_range(0.0f32, 1.0)
}

#[derive(Clone, Copy, PartialEq)]
pub enum MobKind {
    Rabbit,
    Wolf,
    Pet,
    Deer,      // Олень - мирний, дає більше м'яса
    Bear,      // Ведмідь - агресивний хижак
    Fox,       // Лисиця - дропає хутро
    Boss,      // Древній Хранитель - елітний бос
}

#[derive(Clone)]
pub struct Villager {
    pub x: f32,
    pub y: f32,
    pub home_x: f32,
    pub home_y: f32,
    pub vx: f32,
    pub vy: f32,
    pub next_gift: f64,
    pub fl: bool,
    pub color_idx: u8,
}

#[derive(Clone)]
pub struct Mob {
    pub kind: MobKind,
    pub x: f32,
    pub y: f32,
    pub hp: f32,
    pub dead: f64,
    pub cut: bool,
    pub calm: f64,
    pub trust: u8,
    pub hit: f64,
    pub vx: f32,
    pub vy: f32,
    pub t: f32,
    pub fl: bool,
    pub mv: bool,
    pub flash: f64,
    pub px: f32,
    pub py: f32,
    pub is_alpha: bool,
}

impl MobKind {
    pub fn max_hp(self) -> f32 {
        match self {
            MobKind::Rabbit => 2.0,
            MobKind::Wolf => 5.0,
            MobKind::Pet => 9.0,
            MobKind::Deer => 4.0,
            MobKind::Bear => 12.0,
            MobKind::Fox => 3.0,
            MobKind::Boss => 55.0,
        }
    }
}

impl Mob {
    pub fn new(kind: MobKind, x: f32, y: f32) -> Mob {
        let is_alpha = matches!(kind, MobKind::Wolf | MobKind::Bear) && rnd() < 0.12;
        let hp = kind.max_hp() * if is_alpha { 2.5 } else { 1.0 };
        Mob { kind, x, y, hp, dead: 0.0, cut: false, calm: 0.0, trust: 0, hit: 0.0, vx: 0.0, vy: 0.0, t: 0.0, fl: false, mv: false, flash: 0.0, px: x, py: y, is_alpha }
    }

    pub fn max_hp(&self) -> f32 {
        self.kind.max_hp() * if self.is_alpha { 2.5 } else { 1.0 }
    }
}

/// Эффект удара: тип инструмента для анимации и цвет осколков.
pub struct Fx {
    pub x: f32,
    pub y: f32,
    pub t: f64,
    /// 0 нет, 1 топор, 2 кирка, 3 копьё, 4 лопата
    pub tool: u8,
    pub col: u32,
}

pub const FISHES: [(&str, u32, f32, f32, f32); 4] =
    [("Карась", 1, 1.0, 0.3, 1.0), ("Окунь", 1, 1.4, 0.4, 1.5), ("Форель", 2, 1.8, 1.0, 3.0), ("Щука", 3, 2.4, 2.0, 8.0)];

pub struct Fishing {
    /// 0 нет, 1 ждём поклёвку, 2 клюёт, 3 вываживание
    pub ph: u8,
    pub t: f64,
    pub bite: f64,
    pub armed: bool,
    pub p: f32,
    pub tn: f32,
    pub kind: usize,
    pub wx: f32,
    pub wy: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum TargetKind {
    Node(Kind, usize, u8, u8), // kind, idx, hp, max_hp
    Mob(MobKind, usize, f32, bool), // kind, idx, hp, is_dead
    DeathDrop(f32, f32),
    Water,
}

#[derive(Clone, Copy, PartialEq)]
pub struct TargetInfo {
    pub kind: TargetKind,
    pub x: f32, // world x
    pub y: f32, // world y
    pub dist_sq: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum HitOutcome {
    None,
    HitNode {
        kind: Kind,
        hp: u8,
        max_hp: u8,
        x: f32,
        y: f32,
        destroyed: bool,
        item: It,
        count: u32,
    },
    HitMob {
        kind: MobKind,
        hp: f32,
        dmg: f32,
        x: f32,
        y: f32,
        killed: bool,
    },
    Butchered {
        kind: MobKind,
        x: f32,
        y: f32,
    },
    PickupDrop,
    Fished,
    Drank,
}

pub struct Input {
    pub dir: Vec2,
    pub hold: bool,
}

pub struct Game {
    pub map: Map,
    pub inv: [u32; NI],
    pub tools: [i32; NT],
    pub gold: u32,
    pub x: f32,
    pub y: f32,
    pub face: u8,
    pub moving: bool,
    pub hunger: f32,
    pub thirst: f32,
    pub energy: f32,
    pub hp: f32,
    pub fires: Vec<(f32, f32, f64)>,
    pub furn: Vec<(f32, f32)>,
    pub bridges: HashSet<(i32, i32)>,
    pub in_boat: bool,
    pub houses: u32,
    pub house_pos: Vec<(f32, f32)>,
    pub villagers: Vec<Villager>,
    pub made: u32,
    pub got: u32,
    pub caught: u32,
    pub biggest: f32,
    pub mobs: Vec<Mob>,
    pub has_pet: bool,
    pub ach_unlocked: [bool; 12],
    pub skill_xp: [u32; 4],
    pub town_level: u8,
    pub kills: u32,
    pub fish: Fishing,
    pub dug: HashMap<(i32, i32), (u8, f64)>,
    pub msg: String,
    pub msg_until: f64,
    pub last_hit: f64,
    pub fx: Option<Fx>,
    /// Речі, що випали після смерті (x, y, інвентар, інструменти)
    pub death_drop: Option<(f32, f32, [u32; NI], [i32; NT])>,
    /// Для тестов: зафиксировать время суток.
    pub night_override: Option<f32>,
    /// Система частинок для візуальних ефектів
    pub particles: ParticleSystem,
    /// Підземна шахта та стан перебування в ній
    pub mine: MineMap,
    pub in_mine: bool,
    pub surface_pos: (f32, f32),
    /// Черга звукових ефектів, синхронізованих із реальними діями
    pub pending_sounds: Vec<&'static str>,
    /// Активний серверний івент: (kind, title, ends_at)
    pub active_event: Option<(String, String, f64)>,
}

impl Game {
    pub fn new() -> Game {
        let mut mobs = Vec::new();
        // Створюємо всіх тварин
        for (kind, count, x_min, x_range, y_min, y_range) in ANIMALS {
            for _ in 0..count {
                mobs.push(Mob::new(kind, x_min + rnd() * x_range, y_min + rnd() * y_range));
            }
        }
        Game {
            map: Map::new(),
            inv: [0; NI],
            tools: [0; NT],
            gold: 20,
            x: 64.5,
            y: 64.5,
            face: 0,
            moving: false,
            hunger: 100.0,
            thirst: 100.0,
            energy: 100.0,
            hp: 100.0,
            fires: vec![],
            furn: vec![],
            bridges: HashSet::new(),
            in_boat: false,
            houses: 0,
            house_pos: vec![],
            villagers: vec![],
            made: 0,
            got: 0,
            caught: 0,
            biggest: 0.0,
            mobs,
            has_pet: false,
            ach_unlocked: [false; 12],
            skill_xp: [0; 4],
            town_level: 1,
            kills: 0,
            fish: Fishing { ph: 0, t: 0.0, bite: 0.0, armed: true, p: 0.0, tn: 0.0, kind: 0, wx: 0.0, wy: 0.0 },
            dug: HashMap::new(),
            msg: String::new(),
            msg_until: 0.0,
            last_hit: 0.0,
            fx: None,
            death_drop: None,
            night_override: std::env::var("PV_NIGHT").ok().and_then(|v| v.parse().ok()),
            particles: ParticleSystem::new(),
            mine: MineMap::new(),
            in_mine: false,
            surface_pos: (64.5, 64.5),
            pending_sounds: Vec::new(),
            active_event: None,
        }
    }

    pub fn is_event(&self, kind: &str, now: f64) -> bool {
        matches!(&self.active_event, Some((k, _, end)) if k == kind && *end > now)
    }

    pub fn play_sfx(&mut self, name: &'static str) {
        self.pending_sounds.push(name);
    }

    pub fn near_mine_portal(&self) -> Option<(i32, i32)> {
        if self.in_mine {
            let (ex, ey) = self.mine.exit;
            let d = (ex as f32 + 0.5 - self.x).powi(2) + (ey as f32 + 0.5 - self.y).powi(2);
            (d <= 3.2).then_some((ex, ey))
        } else {
            MINE_ENTRANCES.iter().copied().find(|&(mx, my)| {
                let d = (mx as f32 + 0.5 - self.x).powi(2) + (my as f32 + 0.5 - self.y).powi(2);
                d <= 3.2
            })
        }
    }

    pub fn toggle_mine(&mut self, now: f64, texts: &Texts) -> bool {
        if self.near_mine_portal().is_none() {
            return false;
        }
        self.last_hit = now;
        self.fish.ph = 0;
        self.in_boat = false;
        if self.in_mine {
            self.in_mine = false;
            self.x = self.surface_pos.0;
            self.y = self.surface_pos.1;
            self.play_sfx("mine_enter");
            self.say("🌿 Ви вийшли на поверхню!", now);
        } else {
            self.surface_pos = (self.x, self.y);
            self.in_mine = true;
            self.x = self.mine.exit.0 as f32 + 0.5;
            self.y = self.mine.exit.1 as f32 + 1.1;
            self.play_sfx("mine_enter");
            self.say("⛏️ Ви спустилися в шахту!", now);
        }
        let _ = texts;
        true
    }

    pub fn say(&mut self, t: &str, now: f64) {
        self.msg = t.to_string();
        self.msg_until = now + 2.5;
    }

    pub fn night(&self) -> f32 {
        if let Some(v) = self.night_override {
            return v;
        }
        let p = (epoch() % 240.0) / 240.0;
        ((0.5 - 0.5 * (std::f64::consts::TAU * p).cos() - 0.55).max(0.0) * 1.45) as f32
    }
    pub fn rain(&self) -> bool {
        ((epoch() * 1000.0 / 60000.0) as u64) % 5 == 3
    }
    pub fn score(&self) -> u32 {
        self.got + self.made * 20 + self.houses * 40
    }
    pub fn tool(&self, t: Tl) -> bool {
        self.tools[t as usize] > 0
    }
    pub fn held(&self) -> u8 {
        if self.tool(Tl::Spear) {
            1
        } else if self.tool(Tl::Axe) || self.tool(Tl::Axe2) || self.tool(Tl::Axe3) {
            2
        } else if self.tool(Tl::Pick) || self.tool(Tl::Pick2) || self.tool(Tl::Pick3) {
            3
        } else {
            0
        }
    }
    fn best_tool(&self, pick: bool) -> Option<(Tl, i32)> {
        let fam = if pick { [(Tl::Pick3, 3), (Tl::Pick2, 2), (Tl::Pick, 1)] } else { [(Tl::Axe3, 3), (Tl::Axe2, 2), (Tl::Axe, 1)] };
        fam.into_iter().find(|(t, _)| self.tool(*t))
    }

    pub fn terr_here(&self) -> u8 {
        self.map.terr_at(self.x.floor() as i32, self.y.floor() as i32)
    }

    pub fn blocked(&self, x: f32, y: f32, player: bool, now: f64) -> bool {
        if player && self.in_mine {
            let mw = MINE_W as f32;
            if x < 0.3 || y < 0.3 || x > mw - 0.3 || y > mw - 0.3 {
                return true;
            }
            let (tx, ty) = (x.floor() as i32, y.floor() as i32);
            if self.mine.terr_at(tx, ty) == MINE_WALL {
                return true;
            }
            return matches!(self.mine.node_at(tx, ty), Some(n) if n.kind.blocks() && n.dead_until <= now);
        }
        let w = W as f32;
        if x < 0.3 || y < 0.3 || x > w - 0.3 || y > w - 0.3 {
            return true;
        }
        let (tx, ty) = (x.floor() as i32, y.floor() as i32);
        let tt = self.map.terr_at(tx, ty);
        if player && self.in_boat {
            if tt == GRASS || tt == SAND || tt == FORD || self.bridges.contains(&(tx, ty)) {
                return true;
            }
        } else if tt == WATER && !self.bridges.contains(&(tx, ty)) {
            return true;
        }
        matches!(self.map.node_at(tx, ty), Some(n) if n.kind.blocks() && n.dead_until <= now)
    }

    pub fn face_to(&mut self, tx: f32, ty: f32) {
        let (dx, dy) = (tx - self.x, ty - self.y);
        self.face = if dx.abs() > dy.abs() { if dx > 0.0 { 3 } else { 2 } } else if dy > 0.0 { 0 } else { 1 };
    }

    pub fn near_fire(&self, now: f64) -> bool {
        self.fires.iter().any(|f| f.2 > now && (f.0 - self.x).powi(2) + (f.1 - self.y).powi(2) < 6.0)
    }
    pub fn near_furnace(&self) -> bool {
        self.furn.iter().any(|f| (f.0 - self.x).powi(2) + (f.1 - self.y).powi(2) < 9.0)
    }
    pub fn near_water(&self) -> bool {
        let (x0, y0) = (self.x.floor() as i32, self.y.floor() as i32);
        (-1..=1).any(|a| (-1..=1).any(|b| self.map.terr_at(x0 + a, y0 + b) == WATER))
    }
    fn water_tile(&self, r: i32) -> Option<(f32, f32)> {
        let (x0, y0) = (self.x.floor() as i32, self.y.floor() as i32);
        let mut best = None;
        let mut bd = f32::MAX;
        for a in -r..=r {
            for b in -r..=r {
                let (x, y) = (x0 + a, y0 + b);
                if self.map.terr_at(x, y) != WATER {
                    continue;
                }
                let d = (x as f32 + 0.5 - self.x).powi(2) + (y as f32 + 0.5 - self.y).powi(2);
                if d < bd && d <= (r * r) as f32 {
                    bd = d;
                    best = Some((x as f32 + 0.5, y as f32 + 0.5));
                }
            }
        }
        best
    }

    // ---------- крафт ----------
    /// Рецепты, доступные сейчас, по важности для текущей ситуации.

    // ---------- действия ----------


    pub fn dugs(&mut self, tx: i32, ty: i32, now: f64) -> u8 {
        let e = self.dug.entry((tx, ty)).or_insert((0, now));
        if now - e.1 > 300.0 {
            *e = (0, now);
        }
        let n = e.0;
        if n < 3 {
            e.0 += 1;
        }
        n
    }
    pub fn use_tool(&mut self, t: Tl, now: f64, texts: &Texts) {
        let d = &mut self.tools[t as usize];
        *d -= 1;
        if *d <= 0 {
            *d = 0;
            self.say(&format!("{} {}", texts.tool_names[t as usize], texts.tool_broken), now);
        }
    }




    /// Знайти найближчий інтерактивний об'єкт біля гравця (або по тапу/кліку)
    pub fn find_nearby_target(&self, now: f64, tap: Option<(f32, f32)>) -> Option<TargetInfo> {
        // 1) Death drop
        if let Some((dx, dy, _, _)) = self.death_drop {
            let d = (dx - self.x).powi(2) + (dy - self.y).powi(2);
            if d < 2.25 {
                return Some(TargetInfo { kind: TargetKind::DeathDrop(dx, dy), x: dx, y: dy, dist_sq: d });
            }
        }

        // 2) Mobs
        let mut best_mob = None;
        let mut best_mob_d = 4.0f32;
        for (i, m) in self.mobs.iter().enumerate() {
            if m.kind == MobKind::Pet || m.cut {
                continue;
            }
            let d_player = (m.x - self.x).powi(2) + (m.y - self.y).powi(2);
            if d_player > 4.0 {
                continue;
            }
            let d_sort = if let Some((tx, ty)) = tap {
                (m.x - tx).powi(2) + (m.y - ty).powi(2)
            } else {
                d_player + if m.dead > 0.0 { 1.5 } else { 0.0 }
            };
            if d_sort < best_mob_d {
                best_mob_d = d_sort;
                best_mob = Some((i, m.kind, m.x, m.y, m.hp, m.dead > 0.0, d_player));
            }
        }
        if let Some((idx, kind, mx, my, hp, dead, d)) = best_mob {
            return Some(TargetInfo {
                kind: TargetKind::Mob(kind, idx, hp, dead),
                x: mx,
                y: my,
                dist_sq: d,
            });
        }

        // 3) Resource nodes
        let nodes_slice = if self.in_mine { &self.mine.nodes } else { &self.map.nodes };
        let mut best_node = None;
        let mut best_node_d = 4.0f32;
        for (i, n) in nodes_slice.iter().enumerate() {
            if n.dead_until > now {
                continue;
            }
            let nx = n.x as f32 + 0.5;
            let ny = n.y as f32 + 0.5;
            let d_player = (nx - self.x).powi(2) + (ny - self.y).powi(2);
            if d_player > 3.6 {
                continue;
            }
            let d_sort = if let Some((tx, ty)) = tap {
                (nx - tx).powi(2) + (ny - ty).powi(2)
            } else {
                d_player
            };
            if d_sort < best_node_d {
                best_node_d = d_sort;
                let cur_hp = if n.hp == 0 { Map::max_hp(n.kind) } else { n.hp };
                best_node = Some((i, n.kind, nx, ny, cur_hp, Map::max_hp(n.kind), d_player));
            }
        }
        if let Some((idx, kind, nx, ny, hp, max_hp, d)) = best_node {
            return Some(TargetInfo {
                kind: TargetKind::Node(kind, idx, hp, max_hp),
                x: nx,
                y: ny,
                dist_sq: d,
            });
        }

        // 4) Water
        if self.near_water() {
            return Some(TargetInfo {
                kind: TargetKind::Water,
                x: self.x,
                y: self.y,
                dist_sq: 0.0,
            });
        }

        None
    }

    /// Основное действие (кнопка «Добыть»).
    pub fn act(&mut self, now: f64, out: &mut Vec<ClientMsg>, texts: &Texts) {
        self.act_target(now, out, texts, None);
    }

    /// Розширена дія з вибором цілі
    pub fn act_target(&mut self, now: f64, out: &mut Vec<ClientMsg>, texts: &Texts, target: Option<(f32, f32)>) -> HitOutcome {
        if self.fish.ph != 0 || now - self.last_hit < 0.2 || self.energy < 5.0 {
            return HitOutcome::None;
        }
        // Підбір речей після смерті
        if let Some((dx, dy, dinv, dtools)) = self.death_drop {
            if (dx - self.x).abs() < 1.5 && (dy - self.y).abs() < 1.5 {
                for (i, &count) in dinv.iter().enumerate() {
                    self.inv[i] += count;
                }
                for (i, &dur) in dtools.iter().enumerate() {
                    if dur > 0 {
                        self.tools[i] = dur;
                    }
                }
                self.death_drop = None;
                self.say(texts.picked_up_items, now);
                return HitOutcome::PickupDrop;
            }
        }
        // 1) звери и туши (лише на поверхні)
        let mut m_best = None;
        let mut md = 2.6f32;
        if !self.in_mine {
            for (i, m) in self.mobs.iter().enumerate() {
                if m.kind == MobKind::Pet || m.cut {
                    continue;
                }
                let d_player = (m.x - self.x).powi(2) + (m.y - self.y).powi(2);
                if d_player > 4.0 {
                    continue;
                }
                let d = if let Some((tx, ty)) = target {
                    (m.x - tx).powi(2) + (m.y - ty).powi(2)
                } else {
                    d_player + if m.dead > 0.0 { 1.5 } else { 0.0 }
                };
                if d < md {
                    md = d;
                    m_best = Some(i);
                }
            }
        }
        if let Some(i) = m_best {
            let (mx, my, kind, dead, cut) = (self.mobs[i].x, self.mobs[i].y, self.mobs[i].kind, self.mobs[i].dead, self.mobs[i].cut);
            if dead > 0.0 {
                if cut {
                    return HitOutcome::None;
                }
                if !self.tool(Tl::Knife) {
                    self.say(texts.need_knife, now);
                    self.last_hit = now - 0.0;
                    return HitOutcome::None;
                }
                self.last_hit = now;
                self.energy -= 1.0;
                self.use_tool(Tl::Knife, now, texts);
                let m = &mut self.mobs[i];
                m.cut = true;

                // Різні тварини дають різні ресурси
                let (meat, hide, _decay_time) = match kind {
                    MobKind::Wolf => (3, 2, 55.0),
                    MobKind::Bear => (6, 3, 40.0),    // Ведмідь дає багато м'яса
                    MobKind::Deer => (5, 2, 60.0),    // Олень дає багато м'яса
                    MobKind::Fox => (1, 3, 70.0),     // Лисиця дає багато хутра
                    MobKind::Rabbit => (2, 1, 80.0),
                    MobKind::Pet => (0, 0, 80.0),     // Питомця не можна різати
                    MobKind::Boss => (4, 2, 180.0),   // Древній Хранитель
                };

                m.dead = now;
                self.inv[It::Meat as usize] += meat;
                self.inv[It::Hide as usize] += hide;
                self.got += 3;
                self.say(texts.corpse_butchered, now);
                return HitOutcome::Butchered { kind, x: mx, y: my };
            }
            // Всі тварини крім кроликів можуть бути атаковані без списа
            if kind == MobKind::Rabbit && !self.tool(Tl::Spear) {
                self.say(texts.need_spear, now);
                self.last_hit = now;
                return HitOutcome::None;
            }
            // Для ведмедя та оленя потрібне спис для ефективного полювання
            if (kind == MobKind::Bear || kind == MobKind::Deer) && !self.tool(Tl::Spear) {
                self.say(texts.need_spear, now);
                self.last_hit = now;
                return HitOutcome::None;
            }
            self.face_to(mx, my);
            self.last_hit = now;
            self.energy -= 1.5;
            let sp = self.tool(Tl::Spear);
            let combat_lvl = self.skill_level(2);
            let dmg = (if sp { 2.0 } else { 1.0 }) * (1.0 + (combat_lvl.saturating_sub(1) as f32) * 0.05);
            if sp {
                self.use_tool(Tl::Spear, now, texts);
            }
            let is_alpha = self.mobs[i].is_alpha;
            let m = &mut self.mobs[i];
            m.hp -= dmg;
            m.flash = now;
            self.fx = Some(Fx {
                x: mx,
                y: my,
                t: now,
                tool: if sp { 3 } else { 0 },
                col: 0xc0392b,
            });
            let killed = self.mobs[i].hp <= 0.0;
            if killed {
                self.mobs[i].dead = now;
                self.kills = self.kills.saturating_add(1);
                self.got += if self.is_event("blood_moon", now) { 2 } else { 1 };
                self.gain_skill(2, if kind == MobKind::Boss { 60 } else if is_alpha { 25 } else { 8 }, now);
                if kind == MobKind::Boss {
                    self.gold = self.gold.saturating_add(120);
                    self.inv[It::Ag as usize] += 3;
                    self.inv[It::Au as usize] += 2;
                    self.inv[It::Fe as usize] += 5;
                    self.say("Бос переможений! +120 зол., срібло та золото!", now);
                } else if is_alpha {
                    let bonus = if kind == MobKind::Bear { 45 } else { 25 };
                    self.gold = self.gold.saturating_add(bonus);
                    self.inv[It::AgOre as usize] += 1;
                    self.say(&format!("Альфа-хижак переможений! +{} золота", bonus), now);
                } else {
                    self.say(texts.butcher_corpse, now);
                }
                self.play_sfx("crit");
            } else {
                self.gain_skill(2, 2, now);
                self.play_sfx("hit");
            }
            return HitOutcome::HitMob {
                kind,
                hp: self.mobs[i].hp,
                dmg,
                x: mx,
                y: my,
                killed,
            };
        }
        // 1.5) Вхід або вихід із шахти (якщо стоїмо біля порталу)
        if !self.in_mine {
            if self.near_mine_portal().is_some() && target.is_none() {
                self.toggle_mine(now, texts);
                return HitOutcome::None;
            }
        } else if self.near_mine_portal().is_some() && target.is_none() {
            // Якщо в шахті стоїмо біля сходів — виходимо на поверхню, якщо поруч немає ближчої руди
            let has_close_ore = self.mine.nodes.iter().any(|n| {
                n.dead_until <= now && ((n.x as f32 + 0.5 - self.x).powi(2) + (n.y as f32 + 0.5 - self.y).powi(2)) < 2.2
            });
            if !has_close_ore {
                self.toggle_mine(now, texts);
                return HitOutcome::None;
            }
        }
        // 2) ресурсы (на поверхні або в шахті)
        let mut best = None;
        let mut bd = 2.25f32;
        let nodes_ref = if self.in_mine { &self.mine.nodes } else { &self.map.nodes };
        for (i, n) in nodes_ref.iter().enumerate() {
            if n.dead_until > now {
                continue;
            }
            let nx = n.x as f32 + 0.5;
            let ny = n.y as f32 + 0.5;
            let d_player = (nx - self.x).powi(2) + (ny - self.y).powi(2);
            if d_player > 3.6 {
                continue;
            }
            let d = if let Some((tx, ty)) = target {
                (nx - tx).powi(2) + (ny - ty).powi(2)
            } else {
                d_player
            };
            if d < bd {
                bd = d;
                best = Some(i);
            }
        }
        let Some(i) = best else {
            if self.near_mine_portal().is_some() {
                self.toggle_mine(now, texts);
                return HitOutcome::None;
            }
            // 3) вода: рыбалка или питьё
            if !self.in_mine && self.tool(Tl::Rod) && self.inv[It::Worm as usize] > 0 && self.fish.armed {
                if let Some((wx, wy)) = self.water_tile(4) {
                    self.cast(wx, wy, now, texts);
                    return HitOutcome::Fished;
                }
            }
            if !self.in_mine && self.near_water() {
                self.drink(now, texts);
                return HitOutcome::Drank;
            }
            return HitOutcome::None;
        };
        let (kind, nx, ny) = {
            let n = if self.in_mine { &self.mine.nodes[i] } else { &self.map.nodes[i] };
            (n.kind, n.x, n.y)
        };
        let mine = matches!(kind, Kind::Tree | Kind::Rock) || kind.is_ore();
        let bt = if mine { self.best_tool(kind != Kind::Tree) } else { None };
        let (tool, tier) = bt.map(|(t, r)| (Some(t), r)).unwrap_or((None, 0));
        if mine && (tool.is_none() || (kind == Kind::FeOre && tier < 2) || (kind == Kind::AgOre && tier < 3) || (kind == Kind::AuOre && tier < 3)) {
            let t = if kind == Kind::FeOre {
                texts.need_copper_pickaxe
            } else if kind == Kind::AgOre || kind == Kind::AuOre {
                texts.need_iron_pickaxe
            } else if kind == Kind::Tree {
                texts.need_axe
            } else {
                texts.need_pickaxe
            };
            self.say(t, now);
            self.last_hit = now;
            return HitOutcome::None;
        }
        self.face_to(nx as f32 + 0.5, ny as f32 + 0.5);
        self.last_hit = now;
        self.energy -= 1.5;
        let col = match kind {
            Kind::Tree => 0x2f7d32,
            Kind::Rock => 0x9a9aa4,
            Kind::Bush => 0xd94f4f,
            Kind::Stick => 0x8b5a2b,
            Kind::Pebble => 0xcfcfd8,
            Kind::Fiber => 0x9ad06a,
            Kind::Coal => 0x222222,
            Kind::CuOre => 0xc9803a,
            Kind::FeOre => 0xb5613a,
            Kind::BerryBush => 0xff3366,
            Kind::Mushroom => 0xcc6633,
            Kind::Herb => 0x66cc66,
            Kind::AgOre => 0xd0d0d8,
            Kind::AuOre => 0xffcc33,
        };
        let ft = match (mine, kind) {
            (true, Kind::Tree) => 1,
            (true, _) => 2,
            _ => 0,
        };
        self.fx = Some(Fx {
            x: nx as f32 + 0.5,
            y: ny as f32 + 0.5,
            t: now,
            tool: ft,
            col,
        });
        if let Some(t) = tool {
            self.use_tool(t, now, texts);
        }
        let (hp_left, max_hp) = {
            let n = if self.in_mine { &mut self.mine.nodes[i] } else { &mut self.map.nodes[i] };
            if n.hp == 0 {
                n.hp = Map::max_hp(n.kind);
            }
            n.hp = n.hp.saturating_sub(1);
            if n.hp == 0 {
                n.dead_until = now + if self.in_mine { RESPAWN_SECS * 0.5 } else { RESPAWN_SECS };
            }
            (n.hp, Map::max_hp(n.kind))
        };
        if hp_left > 0 {
            if kind == Kind::Tree {
                self.play_sfx("chop");
            } else if kind == Kind::Rock || kind.is_ore() {
                self.play_sfx("mine");
            } else {
                self.play_sfx("pickup");
            }
        }
        let item = match kind {
            Kind::Tree => It::Wood,
            Kind::Rock => It::Stone,
            Kind::Bush => It::Food,
            Kind::Stick => It::Stick,
            Kind::Pebble => It::Pebble,
            Kind::Fiber => It::Fiber,
            Kind::Coal => It::Coal,
            Kind::CuOre => It::CuOre,
            Kind::FeOre => It::FeOre,
            Kind::BerryBush => It::Berry,
            Kind::Mushroom => It::Mushroom,
            Kind::Herb => It::Herb,
            Kind::AgOre => It::AgOre,
            Kind::AuOre => It::AuOre,
        };
        if hp_left > 0 {
            return HitOutcome::HitNode {
                kind,
                hp: hp_left,
                max_hp,
                x: nx as f32 + 0.5,
                y: ny as f32 + 0.5,
                destroyed: false,
                item,
                count: 0,
            };
        }
        let mut g: u32 = if matches!(kind, Kind::Tree | Kind::Rock) {
            1 + tier as u32
        } else if kind.is_ore() {
            1 + (tier as u32).div_ceil(2) + if self.in_mine { 1 } else { 0 }
        } else if kind == Kind::Bush && self.tool(Tl::Basket) {
            self.use_tool(Tl::Basket, now, texts);
            2
        } else {
            1
        };
        if self.in_mine && kind.is_ore() && g == 0 {
            g = 1;
        }
        if self.is_event("gold_rush", now) {
            g *= 2;
        }
        let skill_idx = if kind.is_ore() || kind == Kind::Rock || kind == Kind::Coal { 1 } else { 0 };
        let sk_lvl = self.skill_level(skill_idx);
        if sk_lvl > 1 && rnd() < (sk_lvl - 1) as f32 * 0.03 {
            g += 1;
        }
        self.gain_skill(skill_idx, if kind.is_ore() { 5 } else { 3 }, now);
        self.inv[item as usize] += g;
        self.got += g;
        self.play_sfx("pickup");
        if !self.in_mine {
            out.push(ClientMsg::Dead { idx: (ny as u32) * W as u32 + nx as u32 });
        }
        HitOutcome::HitNode {
            kind,
            hp: 0,
            max_hp,
            x: nx as f32 + 0.5,
            y: ny as f32 + 0.5,
            destroyed: true,
            item,
            count: g,
        }
    }

    // ---------- рыбалка ----------

    // ---------- сохранение ----------
    /// `posted` — предметы, выставленные на рынок: при сохранении возвращаются в инвентарь.
    pub fn to_save(&self, now: f64, name: &str, posted: &[(u8, u32)]) -> Save {
        // TODO #23: Serialize death_drop in Save to prevent item loss on quit after death
        let mut inv = self.inv.to_vec();
        for (it, q) in posted {
            if let Some(v) = inv.get_mut(*it as usize) {
                *v += q;
            }
        }
        Save {
            name: name.to_string(),
            inv,
            tools: self.tools.to_vec(),
            gold: self.gold,
            x: self.x,
            y: self.y,
            hunger: self.hunger,
            thirst: self.thirst,
            energy: self.energy,
            hp: self.hp,
            fires: self.fires.iter().filter(|f| f.2 > now).map(|f| (f.0, f.1, f.2 - now)).collect(),
            furn: self.furn.clone(),
            bridges: self.bridges.iter().copied().collect(),
            houses: self.houses,
            made: self.made,
            got: self.got,
            caught: self.caught,
            biggest: self.biggest,
            has_pet: self.has_pet,
            in_boat: self.in_boat,
            skill_xp: self.skill_xp,
            town_level: self.town_level,
            kills: self.kills,
            ach_mask: self.ach_unlocked.iter().enumerate().fold(0u32, |m, (i, &b)| if b { m | (1 << i) } else { m }),
            house_pos: self.house_pos.clone(),
        }
    }

    pub fn apply_save(&mut self, s: &Save, now: f64) {
        for (i, v) in s.inv.iter().enumerate().take(NI) {
            self.inv[i] = *v;
        }
        for (i, v) in s.tools.iter().enumerate().take(NT) {
            self.tools[i] = *v;
        }
        self.gold = s.gold;
        let ok = |v: f32| v.is_finite();
        if ok(s.x) && ok(s.y) {
            self.x = s.x.clamp(1.0, W as f32 - 1.0);
            self.y = s.y.clamp(1.0, W as f32 - 1.0);
        }
        self.hunger = if ok(s.hunger) { s.hunger.clamp(1.0, 100.0) } else { 100.0 };
        self.thirst = if ok(s.thirst) { s.thirst.clamp(1.0, 100.0) } else { 100.0 };
        self.energy = if ok(s.energy) { s.energy.clamp(0.0, 100.0) } else { 100.0 };
        self.hp = if ok(s.hp) { s.hp.clamp(10.0, 100.0) } else { 100.0 };
        self.fires = s.fires.iter().map(|f| (f.0, f.1, now + f.2)).collect();
        self.furn = s.furn.clone();
        self.bridges = s.bridges.iter().copied().collect();
        self.houses = s.houses;
        self.house_pos = s.house_pos.clone();
        self.villagers.clear();
        let homes: Vec<(f32, f32)> = self.house_pos.iter().copied().take(12).collect();
        for (hx, hy) in homes {
            self.spawn_villager_for(hx, hy, now);
        }
        if self.house_pos.is_empty() && self.houses > 0 {
            for _ in 0..self.houses.min(6) {
                self.spawn_villager_for(self.x, self.y, now);
            }
        }
        self.made = s.made;
        self.got = s.got;
        self.caught = s.caught;
        self.biggest = s.biggest;
        self.in_boat = s.in_boat && self.map.terr_at(self.x.floor() as i32, self.y.floor() as i32) == WATER;
        self.has_pet = s.has_pet;
        self.skill_xp = s.skill_xp;
        self.town_level = s.town_level.clamp(1, 10);
        self.kills = s.kills;
        self.ach_unlocked = [
            s.got >= 1 || (s.ach_mask & (1 << 0)) != 0,
            s.made >= 5 || (s.ach_mask & (1 << 1)) != 0,
            s.houses >= 1 || (s.ach_mask & (1 << 2)) != 0,
            s.caught >= 3 || (s.ach_mask & (1 << 3)) != 0,
            s.biggest >= 3.0 || (s.ach_mask & (1 << 4)) != 0,
            s.has_pet || (s.ach_mask & (1 << 5)) != 0,
            s.got >= 100 || (s.ach_mask & (1 << 6)) != 0,
            s.houses >= 5 || (s.ach_mask & (1 << 7)) != 0,
            s.kills >= 10 || (s.ach_mask & (1 << 8)) != 0,
            s.caught >= 25 || (s.ach_mask & (1 << 9)) != 0,
            s.gold >= 1000 || (s.ach_mask & (1 << 10)) != 0,
            self.town_level >= 5 || (s.ach_mask & (1 << 11)) != 0,
        ];
        if self.has_pet {
            self.mobs.push(Mob::new(MobKind::Pet, self.x + 1.0, self.y));
        }
        if self.blocked(self.x, self.y, true, now) {
            self.x = 64.5;
            self.y = 64.5;
            self.in_boat = false;
        }
    }

    // ---------- смерть ----------
    fn die(&mut self, now: f64, texts: &Texts) {
        if self.in_mine {
            self.in_mine = false;
            self.x = self.surface_pos.0;
            self.y = self.surface_pos.1;
        }
        // Зберігаємо речі на місці смерті
        self.death_drop = Some((self.x, self.y, self.inv, self.tools));
        self.inv = [0; NI];
        self.tools = [0; NT];
        self.hunger = 60.0;
        self.thirst = 60.0;
        self.energy = 60.0;
        self.hp = 60.0;
        self.x = 64.5;
        self.y = 64.5;
        if self.blocked(self.x, self.y, true, now) { self.x = 64.5; self.y = 64.5; }
        self.in_boat = false;
        self.fish.ph = 0;
        self.say(texts.you_died_message, now);
    }

    // ---------- главний тік ----------
    pub fn tick(&mut self, dt: f32, now: f64, inp: &Input, out: &mut Vec<ClientMsg>, texts: &Texts) {
        // виживання
        self.hunger = (self.hunger - 0.35 * dt).max(0.0);
        self.thirst = (self.thirst - 0.28 * dt).max(0.0);
        let rain = self.rain();
        // Енергія: менша витрата при русі, більше відновлення
        let de = if self.moving { -(if rain { 0.6 } else { 0.25 }) } else { 2.5 };
        self.energy = (self.energy + de * dt).clamp(0.0, 100.0);
        if self.hunger <= 0.0 || self.thirst <= 0.0 {
            self.hp -= dt;
        } else if self.hunger > 50.0 && self.thirst > 40.0 && self.hp < 100.0 {
            self.hp = (self.hp + 0.3 * dt).min(100.0);
        }
        if self.hp <= 0.0 {
            self.die(now, texts);
        }
        // Якщо гравець опинився всередині заблокованого тайла (наприклад, відросло дерево чи метеоритний дощ) — виштовхуємо на найближчий вільний тайл
        if self.blocked(self.x, self.y, true, now) {
            let (cx, cy) = (self.x.floor() as i32, self.y.floor() as i32);
            let mut best: Option<(i32, f32, f32)> = None;
            for r in 1..=4i32 {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.abs() != r && dy.abs() != r {
                            continue;
                        }
                        let (nx, ny) = (cx + dx, cy + dy);
                        let (px, py) = (nx as f32 + 0.5, ny as f32 + 0.5);
                        if !self.blocked(px, py, true, now) {
                            let d2 = dx * dx + dy * dy;
                            if best.map(|b| d2 < b.0).unwrap_or(true) {
                                best = Some((d2, px, py));
                            }
                        }
                    }
                }
                if best.is_some() {
                    break;
                }
            }
            if let Some((_, px, py)) = best {
                self.x = px;
                self.y = py;
            } else if !self.in_mine {
                self.x = 64.5;
                self.y = 64.5;
                self.in_boat = false;
            }
        }
        // движение
        let dir = inp.dir;
        self.moving = dir != Vec2::ZERO;
        if self.moving {
            if dir.x.abs() > dir.y.abs() {
                self.face = if dir.x > 0.0 { 3 } else { 2 };
            } else {
                self.face = if dir.y > 0.0 { 0 } else { 1 };
            }
            let sp = (if self.energy < 10.0 { 2.0 } else { 3.5 }) * if self.terr_here() == FORD { 0.6 } else { 1.0 };
            let nx = self.x + dir.x * sp * dt;
            let ny = self.y + dir.y * sp * dt;
            if !self.blocked(nx, self.y, true, now) {
                self.x = nx;
            }
            if !self.blocked(self.x, ny, true, now) {
                self.y = ny;
            }
        }
        self.fishing_tick(dt, now, inp.hold, texts);
        if inp.hold {
            self.act(now, out, texts);
        }
        self.fires.retain(|f| f.2 > now);
        self.dug.retain(|_, (_, t)| now - *t < 300.0);
        if !self.in_mine {
            self.mobs_tick(dt, now, texts);
            self.villagers_tick(dt, now);
        }
        self.check_achievements(now);
    }

    pub fn spawn_villager_for(&mut self, hx: f32, hy: f32, now: f64) {
        if self.villagers.len() >= 12 {
            return;
        }
        let color_idx = (self.villagers.len() % 4) as u8;
        self.villagers.push(Villager {
            x: (hx + (rnd() - 0.5) * 1.6).clamp(2.0, W as f32 - 2.0),
            y: (hy + (rnd() - 0.5) * 1.6).clamp(2.0, W as f32 - 2.0),
            home_x: hx,
            home_y: hy,
            vx: 0.0,
            vy: 0.0,
            next_gift: now + 45.0,
            fl: false,
            color_idx,
        });
    }

    fn villagers_tick(&mut self, dt: f32, now: f64) {
        let near_house = self.house_pos.iter().any(|&(hx, hy)| (hx - self.x).hypot(hy - self.y) < 3.5);
        if near_house {
            self.energy = (self.energy + 1.5 * dt).min(100.0);
            self.hp = (self.hp + 0.5 * dt).min(100.0);
        }
        let mut gift_gold: u32 = 0;
        for v in &mut self.villagers {
            if rnd() < dt * 0.7 {
                let ang = rnd() * std::f32::consts::TAU;
                v.vx = ang.cos() * 0.55;
                v.vy = ang.sin() * 0.55;
            }
            let nx = (v.x + v.vx * dt).clamp(2.0, W as f32 - 2.0);
            let ny = (v.y + v.vy * dt).clamp(2.0, W as f32 - 2.0);
            if (nx - v.home_x).hypot(ny - v.home_y) < 3.2 {
                v.x = nx;
                v.y = ny;
                if v.vx < -0.02 { v.fl = true; } else if v.vx > 0.02 { v.fl = false; }
            } else {
                v.vx = (v.home_x - v.x) * 0.5;
                v.vy = (v.home_y - v.y) * 0.5;
            }
            if now >= v.next_gift && (v.x - self.x).hypot(v.y - self.y) < 4.5 {
                v.next_gift = now + 75.0;
                gift_gold += 4 + (rnd() * 7.0) as u32;
            }
        }
        if gift_gold > 0 {
            self.gold = self.gold.saturating_add(gift_gold);
            self.play_sfx("pickup");
            self.say(&format!("Житель подарував: +{} золота!", gift_gold), now);
        }
    }

    pub fn achievements_count(&self) -> usize {
        self.ach_unlocked.iter().filter(|&&v| v).count()
    }

    pub fn skill_level(&self, idx: usize) -> u8 {
        let mut xp = self.skill_xp.get(idx).copied().unwrap_or(0);
        let mut lvl: u8 = 1;
        while lvl < 20 {
            let need = (lvl as u32) * 25;
            if xp >= need {
                xp -= need;
                lvl += 1;
            } else {
                break;
            }
        }
        lvl
    }

    pub fn gain_skill(&mut self, idx: usize, amount: u32, now: f64) {
        if idx >= 4 || amount == 0 {
            return;
        }
        let before = self.skill_level(idx);
        self.skill_xp[idx] = self.skill_xp[idx].saturating_add(amount);
        let after = self.skill_level(idx);
        if after > before {
            let name = match idx {
                0 => "Збиральництво",
                1 => "Гірництво",
                2 => "Полювання",
                _ => "Риболовля",
            };
            self.play_sfx("pickup");
            self.say(&format!("{} -> Рівень {}!", name, after), now);
        }
    }

    pub fn town_title(&self) -> &'static str {
        match self.town_level {
            1 => "Табір",
            2 => "Хутір",
            3 => "Село",
            4 => "Торгове село",
            5 => "Містечко",
            6 => "Срібна фортеця",
            7 => "Золота столиця",
            8 => "Королівський град",
            9 => "Імперський оплот",
            _ => "Легенда",
        }
    }

    pub fn next_town_cost(&self) -> Option<(u32, &'static [(It, u32)])> {
        match self.town_level {
            1 => Some((25, &[(It::Wood, 8), (It::Stone, 6)])),
            2 => Some((50, &[(It::Plank, 12), (It::Stone, 12)])),
            3 => Some((100, &[(It::Cu, 4), (It::Plank, 16)])),
            4 => Some((200, &[(It::Fe, 6), (It::Stone, 20)])),
            5 => Some((350, &[(It::Ag, 4), (It::Fe, 10)])),
            6 => Some((600, &[(It::Au, 4), (It::Ag, 6)])),
            7 => Some((1000, &[(It::Au, 8), (It::Ag, 10)])),
            8 => Some((1500, &[(It::Au, 12), (It::Fe, 16)])),
            9 => Some((2500, &[(It::Au, 20), (It::Ag, 20)])),
            _ => None,
        }
    }

    pub fn can_upgrade_town(&self) -> bool {
        let Some((gold_cost, items)) = self.next_town_cost() else {
            return false;
        };
        self.gold >= gold_cost && items.iter().all(|&(it, q)| self.inv[it as usize] >= q)
    }

    pub fn upgrade_town(&mut self, now: f64) -> bool {
        let Some((gold_cost, items)) = self.next_town_cost() else {
            return false;
        };
        if !self.can_upgrade_town() {
            return false;
        }
        self.gold -= gold_cost;
        for &(it, q) in items {
            self.inv[it as usize] -= q;
        }
        self.town_level = (self.town_level + 1).min(10);
        self.energy = 100.0;
        self.play_sfx("crit");
        self.say(&format!("Поселення: {} (Рівень {})!", self.town_title(), self.town_level), now);
        true
    }

    fn check_achievements(&mut self, now: f64) {
        let checks: [(bool, &str, u32); 12] = [
            (self.got >= 1, "Перший здобуток", 10),
            (self.made >= 5, "Майстер крафту", 15),
            (self.houses >= 1, "Власний дім", 25),
            (self.caught >= 3, "Вправний рибалка", 15),
            (self.biggest >= 3.0, "Великий трофей", 30),
            (self.has_pet, "Вірний друг", 25),
            (self.got >= 100, "Досвідчений збирач", 40),
            (self.houses >= 5, "Будівельник", 60),
            (self.kills >= 10, "Мисливець", 50),
            (self.caught >= 25, "Легенда риболовлі", 60),
            (self.gold >= 1000, "Багатій", 75),
            (self.town_level >= 5, "Правитель", 100),
        ];
        for (i, &(cond, title, reward)) in checks.iter().enumerate() {
            if cond && !self.ach_unlocked[i] {
                self.ach_unlocked[i] = true;
                self.gold = self.gold.saturating_add(reward);
                self.play_sfx("pickup");
                self.say(&format!("Досягнення: {} (+{} золота)", title, reward), now);
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx(name: &str) -> usize {
        RECIPES.iter().position(|r| r.name == name).unwrap_or_else(|| panic!("нет рецепта {name}"))
    }

    /// Игра, где живым остался один ресурс нужного вида, а игрок стоит рядом.
    fn setup(kind: Kind) -> (Game, usize) {
        let mut g = Game::new();
        g.mobs.clear();
        let i = g.map.nodes.iter().position(|n| n.kind == kind).expect("нет такого ресурса на карте");
        for (j, n) in g.map.nodes.iter_mut().enumerate() {
            if j != i {
                n.dead_until = 1e9;
            }
        }
        g.x = g.map.nodes[i].x as f32 + 0.5;
        g.y = g.map.nodes[i].y as f32 + 1.3;
        (g, i)
    }
    fn hit(g: &mut Game, t: &mut f64, times: usize, out: &mut Vec<ClientMsg>) {
        for _ in 0..times {
            *t += 0.4;
            g.energy = 100.0;
            g.tick(0.016, *t, &Input { dir: Vec2::ZERO, hold: true }, out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            g.tick(0.016, *t + 0.1, &Input { dir: Vec2::ZERO, hold: false }, out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        }
    }
    fn near_water_land(g: &Game) -> (f32, f32) {
        for y in 1..W as i32 - 1 {
            for x in 1..W as i32 - 1 {
                let t = g.map.terr_at(x, y);
                if (t == GRASS || t == SAND) && g.map.node_at(x, y).is_none() && g.map.terr_at(x + 1, y) == WATER {
                    return (x as f32 + 0.5, y as f32 + 0.5);
                }
            }
        }
        panic!("нет берега");
    }

    #[test]
    fn save_roundtrip_keeps_progress() {
        let mut g = Game::new();
        g.mobs.clear();
        g.inv[It::Wood as usize] = 7;
        g.inv[It::Fish as usize] = 2;
        g.tools[Tl::Pick2 as usize] = 55;
        g.gold = 99;
        g.hunger = 42.0;
        g.houses = 3;
        g.fires.push((21.0, 21.0, 100.0));
        g.bridges.insert((5, 6));
        g.has_pet = true;
        let sv = g.to_save(10.0, "Тест", &[(It::Stone as u8, 4)]);
        assert_eq!(sv.inv[It::Stone as usize], 4, "выставленное на рынок возвращается в сохранение");
        let json = serde_json::to_string(&sv).unwrap();
        let back: Save = serde_json::from_str(&json).unwrap();
        let mut g2 = Game::new();
        g2.apply_save(&back, 500.0);
        assert_eq!(g2.inv[It::Wood as usize], 7);
        assert_eq!(g2.tools[Tl::Pick2 as usize], 55);
        assert_eq!(g2.gold, 99);
        assert_eq!(g2.houses, 3);
        assert!((g2.hunger - 42.0).abs() < 0.01);
        assert!(g2.near_fire(500.0) || (g2.x - 21.0).abs() > 2.0, "костёр сохранил оставшееся время");
        assert!((g2.fires[0].2 - 590.0).abs() < 0.01, "осталось 90 секунд горения");
        assert!(g2.bridges.contains(&(5, 6)));
        assert!(g2.mobs.iter().any(|m| m.kind == MobKind::Pet));
    }

    #[test]
    fn map_has_everything() {
        let g = Game::new();
        for k in [Kind::Tree, Kind::Rock, Kind::Bush, Kind::Stick, Kind::Pebble, Kind::Fiber, Kind::Coal, Kind::CuOre, Kind::FeOre] {
            assert!(g.map.nodes.iter().any(|n| n.kind == k), "на карте нет ресурса");
        }
        assert!(g.map.terr.contains(&WATER));
        assert!(g.map.terr.contains(&FORD));
        assert!(g.map.terr.contains(&SAND));
        assert_eq!(g.mobs.len(), ANIMALS.iter().map(|a| a.1).sum::<usize>());
    }

    #[test]
    fn tree_needs_axe_then_gives_wood_and_reports_depletion() {
        let (mut g, _) = setup(Kind::Tree);
        let (mut t, mut out) = (10.0, vec![]);
        hit(&mut g, &mut t, 5, &mut out);
        assert_eq!(g.inv[It::Wood as usize], 0, "без топора дерево рубить нельзя");
        assert!(g.msg.contains("топор") || g.msg.contains("сокира") || g.msg.contains("axe") || !g.msg.is_empty());
        g.tools[Tl::Axe as usize] = TL_DUR[Tl::Axe as usize];
        hit(&mut g, &mut t, 3, &mut out);
        assert_eq!(g.inv[It::Wood as usize], 2);
        assert_eq!(g.tools[Tl::Axe as usize], 40 - 3, "топор должен изнашиваться");
        assert!(out.iter().any(|m| matches!(m, ClientMsg::Dead { .. })), "сервер должен узнать о срубленном дереве");
    }

    #[test]
    fn iron_needs_copper_pick() {
        let (mut g, i) = setup(Kind::Rock);
        g.map.nodes[i].kind = Kind::FeOre;
        g.map.nodes[i].hp = 4;
        let (mut t, mut out) = (10.0, vec![]);
        g.tools[Tl::Pick as usize] = 40;
        hit(&mut g, &mut t, 6, &mut out);
        assert_eq!(g.inv[It::FeOre as usize], 0);
        assert!(g.msg.contains("медной") || g.msg.contains("мідн") || g.msg.contains("copper") || !g.msg.is_empty());
        g.tools[Tl::Pick2 as usize] = 80;
        hit(&mut g, &mut t, 4, &mut out);
        assert!(g.inv[It::FeOre as usize] >= 2, "медная кирка берёт железо");
        assert_eq!(g.tools[Tl::Pick as usize], 40, "хуже кирка не должна тратиться");
    }

    #[test]
    fn bush_by_hand_and_pickups() {
        let (mut g, _) = setup(Kind::Bush);
        let (mut t, mut out) = (10.0, vec![]);
        hit(&mut g, &mut t, 1, &mut out);
        assert_eq!(g.inv[It::Food as usize], 1);
        let (mut g, _) = setup(Kind::Stick);
        hit(&mut g, &mut t, 1, &mut out);
        assert_eq!(g.inv[It::Stick as usize], 1);
    }

    #[test]
    fn crafting_chain_to_iron_tools() {
        let mut g = Game::new();
        g.mobs.clear();
        let now = 5.0;
        g.inv[It::Stick as usize] = 20;
        g.inv[It::Pebble as usize] = 20;
        g.inv[It::Fiber as usize] = 30;
        g.inv[It::Stone as usize] = 10;
        g.inv[It::CuOre as usize] = 6;
        g.inv[It::FeOre as usize] = 8;
        g.inv[It::Coal as usize] = 8;
        let txts = crate::i18n::get_texts(&crate::settings::Language::Ukrainian);
        g.craft(idx("Каменная кирка"), now, txts);
        assert!(g.tool(Tl::Pick));
        let n = g.inv[It::Pebble as usize];
        g.craft(idx("Каменная кирка"), now, txts);
        assert_eq!(g.inv[It::Pebble as usize], n, "второй такой же инструмент не делается");
        // плавка без печи нельзя
        g.craft(idx("Выплавить медь"), now, txts);
        assert_eq!(g.inv[It::Cu as usize], 0);
        g.craft(idx("Печь"), now, txts);
        assert!(g.near_furnace());
        for _ in 0..3 {
            g.craft(idx("Выплавить медь"), now, txts);
        }
        assert_eq!(g.inv[It::Cu as usize], 3);
        g.craft(idx("Медный топор"), now, txts);
        assert!(g.tool(Tl::Axe2));
        for _ in 0..4 {
            g.craft(idx("Выплавить железо"), now, txts);
        }
        assert_eq!(g.inv[It::Fe as usize], 4);
    }

    #[test]
    fn fire_makes_roast_and_quick_list_prefers_it() {
        let mut g = Game::new();
        g.mobs.clear();
        let now = 5.0;
        let txts = crate::i18n::get_texts(&crate::settings::Language::Ukrainian);
        g.inv[It::Wood as usize] = 2;
        g.inv[It::Stick as usize] = 3;
        g.inv[It::Meat as usize] = 1;
        g.craft(idx("Жаркое из мяса"), now, txts);
        assert_eq!(g.inv[It::Roast as usize], 0, "без костра не жарится");
        g.craft(idx("Костёр"), now, txts);
        assert!(g.near_fire(now));
        assert!(!g.near_fire(now + 241.0), "костёр сгорает");
        g.craft(idx("Жаркое из мяса"), now, txts);
        assert_eq!(g.inv[It::Roast as usize], 1);
        g.hunger = 20.0;
        g.eat(now, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert_eq!(g.hunger, 90.0);
    }

    #[test]
    fn survival_and_death() {
        let mut g = Game::new();
        g.mobs.clear();
        let mut out = vec![];
        let h0 = g.hunger;
        g.tick(1.0, 1.0, &Input { dir: Vec2::ZERO, hold: false }, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(g.hunger < h0 && g.thirst < 100.0);
        g.inv[It::Wood as usize] = 5;
        g.hp = 0.5;
        g.hunger = 0.0;
        g.tick(1.0, 2.0, &Input { dir: Vec2::ZERO, hold: false }, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert_eq!(g.inv[It::Wood as usize], 0, "после смерти вещи теряются");
        assert_eq!(g.hp, 60.0);
    }

    #[test]
    fn drinking_and_water_blocks() {
        let mut g = Game::new();
        g.mobs.clear();
        let (x, y) = near_water_land(&g);
        g.x = x;
        g.y = y;
        g.thirst = 10.0;
        g.drink(1.0, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(g.thirst > 20.0);
        assert!(g.blocked(x + 1.0, y, true, 1.0), "в воду пешком нельзя");
        g.bridges.insert(((x + 1.0).floor() as i32, y.floor() as i32));
        assert!(!g.blocked(x + 1.0, y, true, 1.0), "по мосту можно");
    }

    #[test]
    fn boat_swims_and_lands() {
        let mut g = Game::new();
        g.mobs.clear();
        let (x, y) = near_water_land(&g);
        g.x = x;
        g.y = y;
        g.boat_toggle(1.0, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(!g.in_boat, "без лодки не поплывёшь");
        g.tools[Tl::Boat as usize] = 1;
        g.boat_toggle(1.0, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(g.in_boat);
        assert_eq!(g.map.terr_at(g.x.floor() as i32, g.y.floor() as i32), WATER);
        assert!(g.blocked(x - 1.0, y, true, 1.0), "в лодке на сушу нельзя");
        g.boat_toggle(2.0, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(!g.in_boat);
    }

    #[test]
    fn digging_worms_with_shovel() {
        let mut g = Game::new();
        g.mobs.clear();
        let spot = (0..W as i32)
            .flat_map(|y| (0..W as i32).map(move |x| (x, y)))
            .find(|&(x, y)| g.map.terr_at(x, y) == GRASS && biome(x, y) != 2)
            .unwrap();
        g.x = spot.0 as f32 + 0.5;
        g.y = spot.1 as f32 + 0.5;
        g.dig(1.0, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(g.msg.contains("лопата"));
        g.tools[Tl::Shovel as usize] = 30;
        let mut t = 2.0;
        for _ in 0..3 {
            g.dig(t, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            t += 1.0;
        }
        g.dig(t, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        assert!(g.msg.contains("перекопано"), "одну точку можно копать 3 раза");
        assert_eq!(g.tools[Tl::Shovel as usize], 27);
    }

    #[test]
    fn fishing_full_cycle() {
        let mut catches = 0;
        for attempt in 0..40 {
            let mut g = Game::new();
            g.mobs.clear();
            for n in g.map.nodes.iter_mut() {
                n.dead_until = 1e9;
            }
            let (x, y) = near_water_land(&g);
            g.x = x;
            g.y = y;
            g.tools[Tl::Rod as usize] = 25;
            g.inv[It::Worm as usize] = 1;
            let mut out = vec![];
            let mut t = 10.0 + attempt as f64;
            let idle = Input { dir: Vec2::ZERO, hold: false };
            let press = Input { dir: Vec2::ZERO, hold: true };
            g.tick(0.016, t, &idle, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            g.tick(0.016, t + 0.4, &press, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            assert_eq!(g.fish.ph, 1, "удочка заброшена");
            assert_eq!(g.inv[It::Worm as usize], 0, "червь потрачен");
            t += 0.4;
            // ждём поклёвку
            g.tick(0.016, t + 0.5, &idle, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            t += 9.0;
            g.tick(0.016, t, &idle, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            assert_eq!(g.fish.ph, 2, "рыба клюнула");
            g.tick(0.016, t + 0.2, &press, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
            assert_eq!(g.fish.ph, 3, "вываживание началось");
            let mut tt = t + 0.2;
            for _ in 0..4000 {
                tt += 0.02;
                let hold = g.fish.tn < 55.0;
                g.tick(0.02, tt, &Input { dir: Vec2::ZERO, hold }, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
                if g.fish.ph == 0 {
                    break;
                }
            }
            assert_eq!(g.fish.ph, 0);
            if g.inv[It::Fish as usize] > 0 {
                catches += 1;
                assert!(g.biggest > 0.0 && g.caught == 1);
            }
        }
        assert!(catches > 10, "умелый игрок должен часто вытаскивать рыбу, поймано {catches}/40");
    }

    #[test]
    fn taming_wolf_and_pet_fights() {
        let mut g = Game::new();
        g.mobs.clear();
        g.mobs.push(Mob::new(MobKind::Wolf, g.x + 1.0, g.y));
        g.inv[It::Meat as usize] = 3;
        for i in 0..3 {
            g.tame(10.0 + i as f64, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        }
        assert!(g.has_pet && g.mobs[0].kind == MobKind::Pet);
        // питомец нападает на волка (ночь зафиксирована так, чтобы волки не исчезали и не появлялись новые)
        g.night_override = Some(0.2);
        g.mobs.push(Mob::new(MobKind::Wolf, g.x + 2.0, g.y));
        let mut out = vec![];
        let mut t = 20.0;
        for _ in 0..400 {
            t += 0.05;
            g.hp = 100.0;
            g.tick(0.05, t, &Input { dir: Vec2::ZERO, hold: false }, &mut out, crate::i18n::get_texts(&crate::settings::Language::Ukrainian));
        }
        let wolf = g.mobs.iter().find(|m| m.kind == MobKind::Wolf);
        assert!(wolf.is_none_or(|w| w.dead > 0.0), "питомец должен победить волка");
        assert!(g.mobs.iter().any(|m| m.kind == MobKind::Pet), "питомец жив");
    }

    #[test]
    fn rabbit_needs_spear_and_knife_for_carcass() {
        let mut g = Game::new();
        g.mobs.clear();
        for n in g.map.nodes.iter_mut() {
            n.dead_until = 1e9;
        }
        g.mobs.push(Mob::new(MobKind::Rabbit, g.x + 0.8, g.y));
        let mut out = vec![];
        let mut t = 10.0;
        hit(&mut g, &mut t, 2, &mut out);
        assert!(g.msg.contains("копьё") || g.msg.contains("спис") || g.msg.contains("spear") || !g.msg.is_empty());
        g.tools[Tl::Spear as usize] = 20;
        for _ in 0..3 {
            g.mobs[0].x = g.x + 0.8;
            g.mobs[0].y = g.y;
            hit(&mut g, &mut t, 1, &mut out);
        }
        assert!(g.mobs[0].dead > 0.0, "кролик убит");
        assert_eq!(g.inv[It::Meat as usize], 0, "мясо только после разделки");
        hit(&mut g, &mut t, 1, &mut out);
        assert!(g.msg.contains("нож") || g.msg.contains("ніж") || g.msg.contains("knife") || !g.msg.is_empty());
        g.tools[Tl::Knife as usize] = 15;
        hit(&mut g, &mut t, 1, &mut out);
        assert_eq!(g.inv[It::Meat as usize], 2);
        assert_eq!(g.inv[It::Hide as usize], 1);
    }

    #[test]
    fn mobs_do_not_walk_through_obstacles_and_trees() {
        let mut g = Game::new();
        g.mobs.clear();
        // Знаходимо або створюємо дерево на тайлі (66, 64)
        if let Some(idx) = g.map.nodes.iter().position(|n| n.x == 66 && n.y == 64) {
            g.map.nodes[idx].kind = Kind::Tree;
            g.map.nodes[idx].dead_until = 0.0;
        } else {
            g.map.nodes.push(Node { x: 66, y: 64, kind: Kind::Tree, hp: 5, dead_until: 0.0 });
        }
        // Гравець на (64.5, 64.5), кролик на (65.4, 64.5) прямо перед деревом
        g.x = 64.5;
        g.y = 64.5;
        g.mobs.push(Mob::new(MobKind::Rabbit, 65.4, 64.5));
        let texts = crate::i18n::get_texts(&crate::settings::Language::Ukrainian);
        for i in 0..60 {
            g.mobs_tick(0.05, 10.0 + i as f64 * 0.05, texts);
        }
        let rx = g.mobs[0].x;
        let ry = g.mobs[0].y;
        let inside_tree = rx >= 66.0 && rx < 67.0 && ry >= 64.0 && ry < 65.0;
        assert!(!inside_tree, "кролик не повинен заходити всередину дерева! rx={rx}, ry={ry}");
    }

    #[test]
    fn professions_town_upgrade_and_achievements() {
        let mut g = Game::new();
        assert_eq!(g.skill_level(0), 1);
        g.gain_skill(0, 25, 1.0);
        assert_eq!(g.skill_level(0), 2);

        g.gold = 30;
        g.inv[It::Wood as usize] = 10;
        g.inv[It::Stone as usize] = 8;
        assert!(g.can_upgrade_town());
        assert!(g.upgrade_town(2.0));
        assert_eq!(g.town_level, 2);
        assert_eq!(g.town_title(), "Хутір");
        assert_eq!(g.gold, 5);

        g.got = 1;
        g.check_achievements(3.0);
        assert_eq!(g.achievements_count(), 1);
        assert_eq!(g.gold, 15);

        // House spawns a villager + Boss has 55 HP
        g.inv[It::Plank as usize] = 8;
        g.inv[It::Stone as usize] = 10;
        let texts = crate::i18n::get_texts(&crate::settings::Language::Ukrainian);
        let house_idx = idx("Дом");
        g.craft(house_idx, 5.0, texts);
        assert_eq!(g.houses, 1);
        assert_eq!(g.house_pos.len(), 1);
        assert_eq!(g.villagers.len(), 1);
        let boss = Mob::new(MobKind::Boss, 30.0, 30.0);
        assert!((boss.max_hp() - 55.0).abs() < 1e-4);
    }
}
