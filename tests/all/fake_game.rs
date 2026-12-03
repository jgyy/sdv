//! A tiny stand-in for Stardew Valley that speaks the bridge's protocol: a farmhouse, a farm with soil, a pond and a
//! shipping bin, a town and Pierre's shop. Parsnips grow in four watered days. Enough to drive the bot through whole
//! days: a new farm, the plot, tilling, planting, watering, buying seeds, shipping, bed.

use std::collections::{HashMap, HashSet};

use sdvbot::base::JsonExt;
use sdvbot::client::{Action, Game, GameUnavailable};
use serde_json::{json, Value};

pub type Pos = (i64, i64);

/// A location of the fake game.
pub struct Place {
    pub rows: Vec<Vec<char>>,
    /// walk-on exits: tile -> (location, tile)
    pub warps: HashMap<Pos, (String, Pos)>,
    /// used with the action button: tile -> (location, tile)
    pub doors: HashMap<Pos, (String, Pos)>,
    pub actions: Vec<(Pos, String)>,
    pub spots: Vec<(String, Pos)>,
}

impl Place {
    fn new(w: usize, h: usize) -> Place {
        let mut rows = vec![vec!['.'; w]; h];
        for (y, row) in rows.iter_mut().enumerate() {
            for (x, c) in row.iter_mut().enumerate() {
                if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                    *c = '#';
                }
            }
        }
        Place { rows, warps: HashMap::new(), doors: HashMap::new(), actions: Vec::new(), spots: Vec::new() }
    }

    fn set(&mut self, (x, y): Pos, c: char) {
        self.rows[y as usize][x as usize] = c;
    }

    pub fn at(&self, (x, y): Pos) -> char {
        self.rows.get(y as usize).and_then(|r| r.get(x as usize)).copied().unwrap_or('#')
    }

    fn passable(&self, p: Pos) -> bool {
        matches!(self.at(p), '.' | ',' | '=') || self.warps.contains_key(&p)
    }
}

/// A cutscene. Skipped, it fades out for a few frames before it goes, as the game's do; a second skip clears the
/// fade and starts it over, as the game's own `Event.skipEvent` does (the bridge now ignores a second skip, but the
/// bot must not lean on that).
#[derive(Clone, Debug)]
pub struct Cutscene {
    pub id: String,
    pub skippable: bool,
    /// frames left of the fade-out, once skipped
    pub fade: Option<i64>,
}

/// Frames a skipped cutscene takes to fade out.
pub const CUTSCENE_FADE_FRAMES: i64 = 6;

#[derive(Clone, Debug)]
pub struct Crop {
    pub days: i64,
    pub dead: bool,
}

pub struct FakeGame {
    pub places: HashMap<String, Place>,
    pub ready: bool,
    pub saves: Vec<String>,
    pub tick: i64,
    /// the frame counter stops (a hung game)
    pub frozen: bool,
    pub loc: String,
    pub pos: Pos,
    pub time: i64,
    pub day: i64,
    pub days_played: i64,
    pub money: i64,
    pub stamina: f64,
    pub water: i64,
    pub inventory: Vec<Option<Value>>,
    pub dirt: HashMap<Pos, (bool, Option<Crop>)>,
    pub stones: HashSet<Pos>,
    pub menu: Option<Value>,
    pub bin: Vec<(String, i64, i64)>,
    pub shipped: HashSet<String>,
    pub passed_out: i64,
    pub slept: i64,
    pub actions: Vec<String>,
    pub refused: Vec<String>,
    /// the player is frozen mid-swing (another mod fought over it) until the bridge's `unstick`
    pub stuck: bool,
    /// a cutscene is playing: the clock stands still and the player cannot act
    pub event: Option<Cutscene>,
}

pub const PARSNIP_SEEDS: &str = "(O)472";
pub const PARSNIP: &str = "(O)24";

fn tool(slot: i64, id: &str, name: &str, kind: &str) -> Option<Value> {
    Some(json!({"slot": slot, "id": id, "name": name, "type": "tool", "tool": kind, "stack": 1, "level": 0}))
}

fn object(id: &str, name: &str, stack: i64, category: i64, price: i64, edibility: i64) -> Value {
    json!({"id": id, "name": name, "type": "object", "stack": stack, "category": category, "price": price, "edibility": edibility})
}

impl FakeGame {
    pub fn new() -> FakeGame {
        let mut places = HashMap::new();
        let mut house = Place::new(12, 10);
        house.set((3, 9), '.');
        house.warps.insert((3, 9), ("Farm".to_string(), (10, 7)));
        house.spots.push(("bed".to_string(), (9, 4)));
        places.insert("FarmHouse".to_string(), house);

        let mut farm = Place::new(30, 20);
        for y in 2..6 {
            for x in 8..13 {
                farm.set((x, y), '#');
            }
        }
        farm.doors.insert((10, 5), ("FarmHouse".to_string(), (3, 8)));
        farm.set((14, 5), 'O');
        farm.spots.push(("bin".to_string(), (14, 5)));
        farm.set((6, 5), 'O');
        farm.spots.push(("mailbox".to_string(), (6, 5)));
        for y in 9..17 {
            for x in 3..21 {
                farm.set((x, y), ',');
            }
        }
        for y in 12..16 {
            for x in 23..27 {
                farm.set((x, y), '~');
            }
        }
        farm.set((29, 10), '.');
        farm.warps.insert((29, 10), ("Town".to_string(), (1, 5)));
        places.insert("Farm".to_string(), farm);

        let mut town = Place::new(20, 10);
        town.set((0, 5), '.');
        town.warps.insert((0, 5), ("Farm".to_string(), (28, 10)));
        for x in 8..13 {
            town.set((x, 2), '#');
        }
        town.doors.insert((10, 2), ("SeedShop".to_string(), (5, 8)));
        places.insert("Town".to_string(), town);

        let mut shop = Place::new(12, 10);
        shop.set((5, 3), 'O');
        shop.actions.push(((5, 3), "Buy General".to_string()));
        shop.set((5, 9), '.');
        shop.warps.insert((5, 9), ("Town".to_string(), (10, 3)));
        places.insert("SeedShop".to_string(), shop);

        let mut stones = HashSet::new();
        stones.insert((5, 10));
        stones.insert((6, 11));
        FakeGame {
            places,
            ready: false,
            saves: Vec::new(),
            tick: 0,
            frozen: false,
            loc: String::new(),
            pos: (0, 0),
            time: 600,
            day: 1,
            days_played: 1,
            money: 500,
            stamina: 270.0,
            water: 40,
            inventory: Vec::new(),
            dirt: HashMap::new(),
            stones,
            menu: None,
            bin: Vec::new(),
            shipped: HashSet::new(),
            passed_out: 0,
            slept: 0,
            actions: Vec::new(),
            refused: Vec::new(),
            stuck: false,
            event: None,
        }
    }

    /// Start a cutscene where the player is.
    pub fn cutscene(&mut self, id: &str, skippable: bool) {
        self.event = Some(Cutscene { id: id.to_string(), skippable, fade: None });
    }

    /// One frame of the game: a skipped cutscene fades out a little further, and goes once the screen is black.
    fn frame(&mut self) {
        if self.frozen {
            return;
        }
        self.tick += 1;
        if let Some(event) = self.event.as_mut() {
            if let Some(fade) = event.fade {
                event.fade = Some(fade - 1);
                if fade <= 1 {
                    self.event = None;
                }
            }
        }
    }

    fn start(&mut self) {
        self.ready = true;
        self.saves = vec!["Rusty_1".to_string()];
        self.loc = "FarmHouse".to_string();
        self.pos = (9, 4);
        self.inventory = vec![
            tool(0, "(T)Hoe", "Hoe", "Hoe"),
            Some(json!({"slot": 1, "id": "(T)WateringCan", "name": "Watering Can", "type": "tool", "tool": "WateringCan", "stack": 1, "level": 0})),
            tool(2, "(T)Pickaxe", "Pickaxe", "Pickaxe"),
            tool(3, "(T)Axe", "Axe", "Axe"),
            Some(json!({"slot": 4, "id": "(W)47", "name": "Scythe", "type": "weapon", "tool": "MeleeWeapon", "stack": 1})),
            Some(object(PARSNIP_SEEDS, "Parsnip Seeds", 15, -74, 10, -300)),
        ];
        self.inventory[5].as_mut().unwrap()["slot"] = json!(5);
        self.inventory.resize(12, None);
    }

    fn place(&self) -> &Place {
        &self.places[&self.loc]
    }

    /// The tile's character, with what grows and lies on the farm drawn in.
    fn tile(&self, loc: &str, p: Pos) -> char {
        if loc == "Farm" {
            if self.stones.contains(&p) {
                return 'S';
            }
            if self.dirt.contains_key(&p) {
                return '=';
            }
        }
        self.places[loc].at(p)
    }

    fn passable(&self, loc: &str, p: Pos) -> bool {
        let place = &self.places[loc];
        matches!(self.tile(loc, p), '.' | ',' | '=') || place.warps.contains_key(&p)
    }

    fn next_to(&self, p: Pos) -> bool {
        (self.pos.0 - p.0).abs() + (self.pos.1 - p.1).abs() == 1
    }

    fn pass_minutes(&mut self, m: i64) {
        let mut minutes = (self.time / 100) * 60 + self.time % 100 + m;
        minutes = minutes.min(26 * 60);
        self.time = (minutes / 60) * 100 + minutes % 60;
        if self.time >= 2600 {
            self.passed_out += 1;
            self.new_day();
        }
    }

    pub fn new_day(&mut self) {
        for (watered, crop) in self.dirt.values_mut() {
            if let Some(c) = crop.as_mut() {
                if *watered {
                    c.days += 1;
                }
            }
            *watered = false;
        }
        for (id, n, price) in self.bin.drain(..) {
            self.money += n * price;
            self.shipped.insert(id);
        }
        self.day += 1;
        self.days_played += 1;
        self.time = 600;
        self.stamina = 270.0;
        self.loc = "FarmHouse".to_string();
        self.pos = (9, 4);
    }

    fn item_slot(&self, id: &str) -> Option<usize> {
        self.inventory.iter().position(|i| i.as_ref().is_some_and(|i| i["id"].s() == id))
    }

    fn add_item(&mut self, v: Value) {
        if let Some(i) = self.item_slot(v["id"].s()) {
            let item = self.inventory[i].as_mut().unwrap();
            item["stack"] = json!(item["stack"].int() + v["stack"].int());
            return;
        }
        if let Some(i) = self.inventory.iter().position(|i| i.is_none()) {
            let mut v = v;
            v["slot"] = json!(i);
            self.inventory[i] = Some(v);
        }
    }

    fn take_one(&mut self, slot: usize) {
        if let Some(item) = self.inventory[slot].as_mut() {
            let n = item["stack"].int() - 1;
            if n <= 0 {
                self.inventory[slot] = None;
            } else {
                item["stack"] = json!(n);
            }
        }
    }

    fn map_json(&self, loc: &str) -> Value {
        let place = &self.places[loc];
        let h = place.rows.len() as i64;
        let w = place.rows[0].len() as i64;
        let rows: Vec<String> = (0..h).map(|y| (0..w).map(|x| self.tile(loc, (x, y))).collect()).collect();
        let dig: Vec<String> = (0..h).map(|y| (0..w).map(|x| if matches!(place.at((x, y)), ',' | '=') { '1' } else { '0' }).collect()).collect();
        let warps: Vec<Value> = place.warps.iter().map(|((x, y), (to, (tx, ty)))| json!({"x": x, "y": y, "to": to, "tx": tx, "ty": ty})).collect();
        let doors: Vec<Value> = place.doors.iter().map(|((x, y), (to, (tx, ty)))| json!({"x": x, "y": y, "to": to, "tx": tx, "ty": ty, "door": true})).collect();
        let actions: Vec<Value> = place.actions.iter().map(|((x, y), a)| json!({"x": x, "y": y, "action": a})).collect();
        let spots: serde_json::Map<String, Value> = place.spots.iter().map(|(n, (x, y))| (n.clone(), json!({"x": x, "y": y}))).collect();
        json!({"name": loc, "w": w, "tiles": rows, "dig": dig, "warps": warps, "doors": doors, "actions": actions, "spots": spots})
    }

    fn snapshot(&self) -> Value {
        if !self.ready {
            return json!({"tick": self.tick, "ready": false, "title": true, "saves": self.saves, "menu": {"type": "TitleMenu"}});
        }
        let dirt: Vec<Value> = if self.loc == "Farm" {
            self.dirt
                .iter()
                .map(|((x, y), (watered, crop))| {
                    let crop = crop
                        .as_ref()
                        .map(|c| json!({"seed": "472", "harvest": "24", "phase": c.days.min(4), "phases": 4, "ready": c.days >= 4, "dead": c.dead, "regrow": -1, "days_left": (4 - c.days).max(0)}));
                    json!({"x": x, "y": y, "watered": watered, "crop": crop})
                })
                .collect()
        } else {
            Vec::new()
        };
        let objects: Vec<Value> = if self.loc == "Farm" { self.stones.iter().map(|(x, y)| json!({"x": x, "y": y, "id": "(O)450", "name": "Stone", "kind": "stone"})).collect() } else { Vec::new() };
        let mut inventory = self.inventory.clone();
        if let Some(Some(can)) = inventory.get_mut(1) {
            can["water"] = json!(self.water);
            can["water_max"] = json!(40);
        }
        json!({
            "tick": self.tick,
            "ready": true,
            "title": false,
            "game_id": "1",
            "time": {"time": self.time, "day": (self.day - 1) % 28 + 1, "season": "spring", "year": 1, "weather": "sun", "tomorrow": "sun", "days_played": self.days_played},
            "player": {"name": "Rusty", "location": self.loc, "x": self.pos.0, "y": self.pos.1, "stamina": self.stamina, "max_stamina": 270, "health": 100, "max_health": 100,
                       "money": self.money, "can_move": !self.stuck, "using_tool": self.stuck, "walking": false, "backpack": 12, "skills": {}, "flags": []},
            "inventory": inventory,
            "menu": self.menu,
            "event": self.event.as_ref().map(|e| json!({"id": e.id, "skippable": e.skippable, "festival": false, "ending": e.fade.is_some()})),
            "fishing": {"phase": ""},
            "here": {"name": self.loc, "outdoors": self.loc != "FarmHouse" && self.loc != "SeedShop", "farm": self.loc == "Farm",
                     "objects": objects, "dirt": dirt, "bin": if self.loc == "Farm" { json!([14, 5]) } else { Value::Null }}
        })
    }

    fn data_json(name: &str) -> Value {
        match name {
            "objects" => json!({"value": {
                "472": {"name": "Parsnip Seeds", "category": -74, "price": 10, "type": "Seeds"},
                "24": {"name": "Parsnip", "category": -75, "price": 35, "edibility": 10, "type": "Basic"}
            }}),
            "crops" => json!({"value": {"472": {"harvest": "24", "seasons": ["spring"], "phases": [1, 1, 1, 1], "regrow": -1, "shops": {"SeedShop": 20}}}}),
            _ => json!({"value": {}}),
        }
    }

    fn progress_json(&self) -> Value {
        let (done, missing): (Vec<&str>, Vec<&str>) = ["24"].iter().partition(|id| self.shipped.contains(&format!("(O){id}")));
        json!({"percent": done.len() as f64 * 0.001, "shipped": {"done": done, "missing": missing}, "fish": {"done": [], "missing": []},
               "cooking": {"done": [], "missing": [], "known": []}, "crafting": {"done": [], "missing": [], "known": []},
               "friends": [], "stardrops": {}, "monsters": [], "cc": {}, "museum": {"done": [], "missing": []}, "flags": []})
    }

    fn graph_json(&self) -> Value {
        let mut locations = serde_json::Map::new();
        for (name, place) in &self.places {
            let mut exits: Vec<Value> = place.warps.iter().map(|((x, y), (to, (tx, ty)))| json!({"x": x, "y": y, "to": to, "tx": tx, "ty": ty})).collect();
            exits.extend(place.doors.iter().map(|((x, y), (to, (tx, ty)))| json!({"x": x, "y": y, "to": to, "tx": tx, "ty": ty, "door": true})));
            locations.insert(name.clone(), json!(exits));
        }
        json!({ "locations": locations })
    }

    fn refuse(&mut self, why: &str) -> Value {
        self.refused.push(why.to_string());
        json!({"status": "error", "error": why})
    }

    fn walk_to(&mut self, path: Vec<Pos>) -> Value {
        for p in &path {
            if !self.passable(&self.loc.clone(), *p) {
                return self.refuse("blocked");
            }
        }
        if let Some(last) = path.last().copied() {
            self.pos = last;
            self.pass_minutes(path.len() as i64 / 4);
            if let Some((to, at)) = self.place().warps.get(&last).cloned() {
                self.loc = to;
                self.pos = at;
            }
        }
        json!({"status": "ok"})
    }

    fn act_inner(&mut self, a: &Action) -> Value {
        let p = &a.params;
        let at = (p["x"].int(), p["y"].int());
        let slot = p["slot"].int_or(-1);
        match a.name.as_str() {
            "configure" => json!({"status": "ok"}),
            "new_game" => {
                self.start();
                json!({"status": "ok"})
            }
            "load_save" => {
                self.start();
                json!({"status": "ok"})
            }
            _ if !self.ready => self.refuse("no save is loaded"),
            "unstick" if self.stuck => {
                self.stuck = false;
                json!({"status": "ok"})
            }
            "unstick" => self.refuse("the player is not stuck"),
            _ if self.stuck => self.refuse("the player is using a tool"),
            "skip_event" => match self.event.as_ref().map(|e| e.skippable) {
                None => self.refuse("no cutscene"),
                Some(false) => self.refuse("this cutscene cannot be skipped"),
                Some(true) => {
                    self.event.as_mut().unwrap().fade = Some(CUTSCENE_FADE_FRAMES);
                    json!({"status": "ok"})
                }
            },
            _ if self.event.is_some() && a.name != "menu_click" => self.refuse("a cutscene is playing"),
            "walk" => {
                let path: Vec<Pos> = p["path"].list().iter().map(|t| (t[0].int(), t[1].int())).collect();
                self.walk_to(path)
            }
            "walk_to" => self.walk_to(vec![at]),
            "warp" => match self.place().warps.get(&self.pos).cloned() {
                Some((to, tile)) => {
                    self.loc = to;
                    self.pos = tile;
                    json!({"status": "ok"})
                }
                None => self.refuse("no warp here"),
            },
            "interact" => {
                if !self.next_to(at) {
                    return self.refuse("out of reach");
                }
                if let Some((to, tile)) = self.place().doors.get(&at).cloned() {
                    self.loc = to;
                    self.pos = tile;
                    self.pass_minutes(1);
                    return json!({"status": "ok"});
                }
                if self.place().actions.iter().any(|(t, a)| *t == at && a.starts_with("Buy General")) {
                    self.menu = Some(json!({"type": "ShopMenu", "shop": "SeedShop", "stock": [{"id": PARSNIP_SEEDS, "name": "Parsnip Seeds", "price": 20, "stock": 2147483647}]}));
                    return json!({"status": "ok"});
                }
                let ready = self.loc == "Farm" && self.dirt.get(&at).is_some_and(|(_, c)| c.as_ref().is_some_and(|c| c.days >= 4 && !c.dead));
                if ready {
                    self.dirt.get_mut(&at).unwrap().1 = None;
                    self.add_item(object(PARSNIP, "Parsnip", 1, -75, 35, 10));
                    self.pass_minutes(1);
                }
                json!({"status": "ok", "did": ready})
            }
            "use_tool" => {
                if !self.next_to(at) {
                    return self.refuse("out of reach");
                }
                let kind = self.inventory.get(slot as usize).cloned().flatten().map(|i| i["tool"].text()).unwrap_or_default();
                self.stamina -= 2.0;
                self.pass_minutes(2);
                match kind.as_str() {
                    "Hoe" if self.loc == "Farm" && self.tile("Farm", at) == ',' => {
                        self.dirt.insert(at, (false, None));
                    }
                    "WateringCan" if self.places[&self.loc].at(at) == '~' => self.water = 40,
                    "WateringCan" if self.water > 0 => {
                        if let Some(d) = self.dirt.get_mut(&at) {
                            d.0 = true;
                            self.water -= 1;
                        }
                    }
                    "Pickaxe" => {
                        self.stones.remove(&at);
                    }
                    "MeleeWeapon" => {
                        if let Some(d) = self.dirt.get_mut(&at) {
                            if d.1.as_ref().is_some_and(|c| c.dead) {
                                d.1 = None;
                            }
                        }
                    }
                    _ => {}
                }
                json!({"status": "ok"})
            }
            "place" => {
                if !self.next_to(at) {
                    return self.refuse("out of reach");
                }
                let is_seed = self.inventory.get(slot as usize).cloned().flatten().is_some_and(|i| i["id"].s() == PARSNIP_SEEDS);
                match self.dirt.get_mut(&at) {
                    Some(d) if d.1.is_none() && is_seed => {
                        d.1 = Some(Crop { days: 0, dead: false });
                        self.take_one(slot as usize);
                        self.pass_minutes(1);
                        json!({"status": "ok"})
                    }
                    _ => self.refuse("cannot place that there"),
                }
            }
            "ship" => {
                if self.loc != "Farm" || (self.pos.0 - 14).abs() + (self.pos.1 - 5).abs() > 1 {
                    return self.refuse("too far from the bin");
                }
                let mut shipped = 0;
                for pair in p["items"].list() {
                    let (slot, n) = (pair[0].int() as usize, pair[1].int());
                    let Some(Some(item)) = self.inventory.get_mut(slot) else { continue };
                    let stack = item["stack"].int();
                    let n = n.min(stack);
                    self.bin.push((item["id"].text(), n, item["price"].int()));
                    if n >= stack {
                        self.inventory[slot] = None;
                    } else {
                        item["stack"] = json!(stack - n);
                    }
                    shipped += 1;
                }
                json!({"status": "ok", "shipped": shipped})
            }
            "buy" => {
                if self.menu.as_ref().is_none_or(|m| m["type"] != "ShopMenu") {
                    return self.refuse("no shop open");
                }
                let n = p["count"].int().min(self.money / 20);
                if n <= 0 {
                    return self.refuse("no money");
                }
                self.money -= n * 20;
                self.add_item(object(PARSNIP_SEEDS, "Parsnip Seeds", n, -74, 10, -300));
                json!({"status": "ok", "bought": n})
            }
            "menu_close" | "menu_ok" | "menu_click" | "answer" | "grab_all" => {
                self.menu = None;
                json!({"status": "ok"})
            }
            "sleep" => {
                if self.loc != "FarmHouse" {
                    return self.refuse("not at home");
                }
                self.slept += 1;
                self.new_day();
                json!({"status": "ok"})
            }
            "trash" => {
                for slot in p["slots"].list() {
                    if let Some(s) = self.inventory.get_mut(slot.int() as usize) {
                        *s = None;
                    }
                }
                json!({"status": "ok"})
            }
            "craft" | "face" | "select" | "eat" | "store" => json!({"status": "ok"}),
            other => self.refuse(&format!("the fake game has no {other}")),
        }
    }
}

impl Game for FakeGame {
    fn get(&mut self, path: &str) -> Result<Value, GameUnavailable> {
        self.frame();
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let arg = query.split_once('=').map(|(_, v)| v.replace("%20", " ")).unwrap_or_default();
        Ok(match route {
            "/" => json!({"ok": true, "tick": self.tick}),
            "/state" => {
                // the game's clock runs whether or not the player does anything (but not in a cutscene)
                if self.ready && self.event.is_none() {
                    self.pass_minutes(1);
                }
                self.snapshot()
            }
            "/map" => match self.places.contains_key(&arg) {
                true => self.map_json(&arg),
                false => json!({"status": "error", "error": "no such location"}),
            },
            "/graph" => self.graph_json(),
            "/npcs" => json!({"npcs": []}),
            "/chests" => json!({"chests": []}),
            "/progress" => self.progress_json(),
            "/data" => FakeGame::data_json(&arg),
            _ => json!({"status": "error", "error": "no such endpoint"}),
        })
    }

    fn act(&mut self, action: &Action) -> Result<Value, GameUnavailable> {
        self.frame();
        self.actions.push(action.to_string());
        let mut answer = self.act_inner(action);
        answer["tick"] = json!(self.tick);
        Ok(answer)
    }
}
