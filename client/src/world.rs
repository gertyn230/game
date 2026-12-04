//! Карта мира: вода, река, пляжи, биомы, ресурсы и подземные шахты.
use macroquad::time::get_time;

pub const W: usize = 128;
pub const MINE_W: usize = 36;
pub const RESPAWN_SECS: f64 = 480.0;
pub const MINE_ENTRANCES: [(i32, i32); 3] = [(72, 58), (24, 92), (104, 88)];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Tree,
    Rock,
    Bush,
    Stick,
    Pebble,
    Fiber,
    Coal,
    CuOre,
    FeOre,
    BerryBush,  // Ягідний кущ
    Mushroom,   // Гриби
    Herb,       // Лікарські трави
    AgOre,      // Срібна руда
    AuOre,      // Золота руда
}

impl Kind {
    // TODO #87: Node::blocks() should check hp > 0 and dead_until <= now
    pub fn blocks(self) -> bool {
        matches!(self, Kind::Tree | Kind::Rock | Kind::Coal | Kind::CuOre | Kind::FeOre | Kind::AgOre | Kind::AuOre)
    }
    pub fn is_ore(self) -> bool {
        matches!(self, Kind::Coal | Kind::CuOre | Kind::FeOre | Kind::AgOre | Kind::AuOre)
    }
}

pub struct Node {
    pub x: i32,
    pub y: i32,
    pub kind: Kind,
    pub hp: u8,
    pub dead_until: f64,
}

pub const GRASS: u8 = 0;
pub const WATER: u8 = 1;
pub const SAND: u8 = 2;
pub const FORD: u8 = 3;

pub const MINE_FLOOR: u8 = 0;
pub const MINE_WALL: u8 = 1;

pub struct Map {
    pub terr: Vec<u8>,
    pub nodes: Vec<Node>,
    idx: Vec<i32>,
}

pub struct MineMap {
    pub terr: Vec<u8>,
    pub nodes: Vec<Node>,
    idx: Vec<i32>,
    pub torches: Vec<(f32, f32)>,
    pub exit: (i32, i32),
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

fn river_center(y: f32) -> f32 {
    30.0 + 14.0 * (y * 0.11).sin() + 5.0 * (y * 0.30).sin()
}

fn raw_water(x: i32, y: i32) -> bool {
    if x < 0 || y < 0 || x >= W as i32 || y >= W as i32 {
        return false;
    }
    let (xf, yf) = (x as f32, y as f32);
    // Широка річка через усю карту 128x128 та велике озеро
    (xf + 0.5 - river_center(yf)).abs() < 2.2
        || (xf - 96.0).powi(2) + (yf - 34.0).powi(2) < 42.0
        || (xf - 42.0).powi(2) + (yf - 98.0).powi(2) < 28.0
}

/// 0 луга, 1 лес, 2 каменистое плато, 3 болото, 4 пустеля
pub fn biome(x: i32, y: i32) -> u8 {
    let (xf, yf) = (x as f32, y as f32);
    let n = (xf * 0.14 + 1.0).sin() + (yf * 0.13).cos() + ((xf + yf) * 0.08).sin();
    let n2 = (xf * 0.10).cos() + (yf * 0.11).sin() + ((xf - yf) * 0.09).cos();

    if n > 1.45 {
        4  // Пустеля
    } else if n > 0.95 {
        2  // Каменисте плато
    } else if n < -1.45 && n2 < 0.0 {
        3  // Болото
    } else if n < -0.95 {
        1  // Ліс
    } else {
        0  // Луга
    }
}

fn near_mine_entrance(x: i32, y: i32) -> bool {
    MINE_ENTRANCES.iter().any(|&(mx, my)| (x - mx).abs() <= 2 && (y - my).abs() <= 2)
}

impl Map {
    pub fn new() -> Map {
        let mut terr = vec![GRASS; W * W];
        for y in 0..W as i32 {
            for x in 0..W as i32 {
                let v = if near_mine_entrance(x, y) {
                    GRASS
                } else if raw_water(x, y) {
                    if y % 12 < 2 && (x as f32 + 0.5 - river_center(y as f32)).abs() < 2.2 {
                        FORD
                    } else {
                        WATER
                    }
                } else {
                    let mut near = false;
                    for a in -1..=1 {
                        for b in -1..=1 {
                            if raw_water(x + a, y + b) && !near_mine_entrance(x + a, y + b) {
                                near = true;
                            }
                        }
                    }
                    if near {
                        SAND
                    } else {
                        GRASS
                    }
                };
                terr[y as usize * W + x as usize] = v;
            }
        }

        let mut rng = Rng(0x9E37_79B9);
        let mut nodes = Vec::new();
        let mut idx = vec![-1i32; W * W];
        for y in 0..W as i32 {
            for x in 0..W as i32 {
                let t = terr[y as usize * W + x as usize];
                if t == WATER || t == FORD || ((x - 64).abs() < 3 && (y - 64).abs() < 3) || near_mine_entrance(x, y) {
                    continue;
                }
                let r = rng.next();
                let kind = match biome(x, y) {
                    1 => match r {
                        r if r < 0.20 => Some(Kind::Tree),
                        r if r < 0.24 => Some(Kind::Bush),
                        r if r < 0.28 => Some(Kind::Stick),
                        r if r < 0.31 => Some(Kind::Fiber),
                        r if r < 0.35 => Some(Kind::BerryBush),
                        r if r < 0.37 => Some(Kind::Mushroom),
                        r if r < 0.39 => Some(Kind::Herb),
                        _ => None,
                    },
                    2 => match r {
                        r if r < 0.18 => Some(Kind::Rock),
                        r if r < 0.22 => Some(Kind::Pebble),
                        r if r < 0.24 => Some(Kind::Stick),
                        r if r < 0.26 => Some(Kind::Herb),
                        _ => None,
                    },
                    3 => match r {
                        r if r < 0.10 => Some(Kind::Tree),
                        r if r < 0.15 => Some(Kind::Stick),
                        r if r < 0.20 => Some(Kind::Fiber),
                        r if r < 0.30 => Some(Kind::Mushroom),
                        r if r < 0.38 => Some(Kind::Herb),
                        r if r < 0.40 => Some(Kind::BerryBush),
                        _ => None,
                    },
                    4 => match r {
                        r if r < 0.12 => Some(Kind::Rock),
                        r if r < 0.16 => Some(Kind::Pebble),
                        r if r < 0.18 => Some(Kind::Stick),
                        r if r < 0.20 => Some(Kind::Herb),
                        _ => None,
                    },
                    _ => match r {
                        r if r < 0.08 => Some(Kind::Tree),
                        r if r < 0.12 => Some(Kind::Rock),
                        r if r < 0.16 => Some(Kind::Bush),
                        r if r < 0.20 => Some(Kind::Stick),
                        r if r < 0.24 => Some(Kind::Pebble),
                        r if r < 0.28 => Some(Kind::Fiber),
                        r if r < 0.31 => Some(Kind::BerryBush),
                        r if r < 0.33 => Some(Kind::Mushroom),
                        r if r < 0.35 => Some(Kind::Herb),
                        _ => None,
                    },
                };
                if let Some(kind) = kind {
                    idx[y as usize * W + x as usize] = nodes.len() as i32;
                    nodes.push(Node { x, y, kind, hp: Map::max_hp(kind), dead_until: 0.0 });
                }
            }
        }
        // Руди на поверхні
        let mut rng = Rng(0x1357_9BDF);
        for y in 0..W as i32 {
            for x in 0..W as i32 {
                let i = y as usize * W + x as usize;
                if idx[i] >= 0 || terr[i] != GRASS || ((x - 64).abs() < 3 && (y - 64).abs() < 3) || near_mine_entrance(x, y) {
                    continue;
                }
                let (r, u) = (rng.next(), rng.next());
                let q = match biome(x, y) {
                    2 => 0.16,
                    4 => 0.12,
                    0 => 0.03,
                    _ => 0.01,
                };
                if r < q {
                    let kind = if u < 0.4 {
                        Kind::Coal
                    } else if u < 0.65 {
                        Kind::CuOre
                    } else if u < 0.85 {
                        Kind::FeOre
                    } else if u < 0.95 {
                        Kind::AgOre
                    } else {
                        Kind::AuOre
                    };
                    idx[i] = nodes.len() as i32;
                    nodes.push(Node { x, y, kind, hp: 4, dead_until: 0.0 });
                }
            }
        }
        Map { terr, nodes, idx }
    }

    pub fn set_dead_cell(&mut self, cell: u32, until: f64) {
        if (cell as usize) < W * W {
            let i = self.idx[cell as usize];
            if i >= 0 {
                let n = &mut self.nodes[i as usize];
                if until <= 0.0 {
                    n.dead_until = 0.0;
                    n.hp = Map::max_hp(n.kind);
                } else {
                    n.dead_until = get_time() + until;
                    n.hp = 0;
                }
            }
        }
    }

    pub fn check_respawns(&mut self, now: f64) {
        for n in &mut self.nodes {
            if n.dead_until <= now && n.hp == 0 {
                n.hp = Map::max_hp(n.kind);
            }
        }
    }

    pub fn max_hp(kind: Kind) -> u8 {
        match kind {
            Kind::Tree | Kind::Rock => 3,
            Kind::Coal | Kind::CuOre | Kind::FeOre | Kind::AgOre | Kind::AuOre => 4,
            Kind::BerryBush => 2,
            _ => 1,
        }
    }

    pub fn terr_at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= W as i32 || y >= W as i32 {
            WATER
        } else {
            self.terr[y as usize * W + x as usize]
        }
    }

    pub fn node_at(&self, x: i32, y: i32) -> Option<&Node> {
        if x < 0 || y < 0 || x >= W as i32 || y >= W as i32 {
            return None;
        }
        let i = self.idx[y as usize * W + x as usize];
        if i < 0 {
            None
        } else {
            Some(&self.nodes[i as usize])
        }
    }

    pub fn node_idx_at(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= W as i32 || y >= W as i32 {
            return None;
        }
        let i = self.idx[y as usize * W + x as usize];
        (i >= 0).then_some(i as usize)
    }
}

impl MineMap {
    pub fn new() -> MineMap {
        let mut terr = vec![MINE_WALL; MINE_W * MINE_W];
        let exit = (18i32, 18i32);

        // Головна центральна зала + 4 хрестоподібні штреки + 4 багаті камери
        for y in 2..(MINE_W as i32 - 2) {
            for x in 2..(MINE_W as i32 - 2) {
                let in_center = (x - 18).abs() <= 4 && (y - 18).abs() <= 4;
                let in_corridor_h = (y - 18).abs() <= 1 && (4..=31).contains(&x);
                let in_corridor_v = (x - 18).abs() <= 1 && (4..=31).contains(&y);
                let in_nw = (4..=11).contains(&x) && (4..=11).contains(&y);
                let in_ne = (25..=31).contains(&x) && (4..=11).contains(&y);
                let in_sw = (4..=11).contains(&x) && (25..=31).contains(&y);
                let in_se = (25..=31).contains(&x) && (25..=31).contains(&y);
                let link_nw = (x - 18).abs() <= 1 && y <= 18 && (8..=18).contains(&y)
                    || (y - 8).abs() <= 1 && (10..=18).contains(&x);
                let link_ne = (y - 8).abs() <= 1 && (18..=26).contains(&x);
                let link_sw = (y - 28).abs() <= 1 && (10..=18).contains(&x);
                let link_se = (y - 28).abs() <= 1 && (18..=26).contains(&x);

                if in_center || in_corridor_h || in_corridor_v || in_nw || in_ne || in_sw || in_se || link_nw || link_ne || link_sw || link_se {
                    terr[y as usize * MINE_W + x as usize] = MINE_FLOOR;
                }
            }
        }

        let torches = vec![
            (16.5, 16.5), (20.5, 16.5), (16.5, 20.5), (20.5, 20.5),
            (8.5, 8.5), (27.5, 8.5), (8.5, 27.5), (27.5, 27.5),
            (18.5, 11.5), (18.5, 25.5), (11.5, 18.5), (25.5, 18.5),
        ];

        let mut rng = Rng(0x55AA_33CC);
        let mut nodes = Vec::new();
        let mut idx = vec![-1i32; MINE_W * MINE_W];
        for y in 3..(MINE_W as i32 - 3) {
            for x in 3..(MINE_W as i32 - 3) {
                let i = y as usize * MINE_W + x as usize;
                if terr[i] != MINE_FLOOR {
                    continue;
                }
                if (x - exit.0).abs() <= 2 && (y - exit.1).abs() <= 2 {
                    continue;
                }
                // Не ставити руду на центральні рейки штреку
                if (x == 18 || y == 18) && (x - 18).abs() <= 1 && (y - 18).abs() <= 1 {
                    continue;
                }
                let dist = ((x - 18).abs() + (y - 18).abs()) as f32;
                let r = rng.next();
                let u = rng.next();
                if r < 0.22 {
                    let kind = if dist > 16.0 {
                        // У глибоких залах більше золота і срібла!
                        if u < 0.22 { Kind::Coal }
                        else if u < 0.42 { Kind::CuOre }
                        else if u < 0.65 { Kind::FeOre }
                        else if u < 0.84 { Kind::AgOre }
                        else { Kind::AuOre }
                    } else if u < 0.30 {
                        Kind::Rock
                    } else if u < 0.55 {
                        Kind::Coal
                    } else if u < 0.78 {
                        Kind::CuOre
                    } else if u < 0.92 {
                        Kind::FeOre
                    } else {
                        Kind::AgOre
                    };
                    idx[i] = nodes.len() as i32;
                    nodes.push(Node { x, y, kind, hp: Map::max_hp(kind), dead_until: 0.0 });
                }
            }
        }

        MineMap { terr, nodes, idx, torches, exit }
    }

    pub fn terr_at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= MINE_W as i32 || y >= MINE_W as i32 {
            MINE_WALL
        } else {
            self.terr[y as usize * MINE_W + x as usize]
        }
    }

    pub fn node_at(&self, x: i32, y: i32) -> Option<&Node> {
        if x < 0 || y < 0 || x >= MINE_W as i32 || y >= MINE_W as i32 {
            return None;
        }
        let i = self.idx[y as usize * MINE_W + x as usize];
        if i < 0 {
            None
        } else {
            Some(&self.nodes[i as usize])
        }
    }

    pub fn node_idx_at(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= MINE_W as i32 || y >= MINE_W as i32 {
            return None;
        }
        let i = self.idx[y as usize * MINE_W + x as usize];
        (i >= 0).then_some(i as usize)
    }
}
