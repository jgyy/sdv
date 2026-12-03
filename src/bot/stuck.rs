//! Getting unstuck: a dialogue box still opening, a menu that will not go away, a walk up against something, a farmer
//! frozen in a swing, a game that has stopped changing, and (the rule the bot is held to) a farmer who has not moved
//! for more than a second.

use serde_json::json;

use super::*;

/// The bot's own seconds a standstill lasts at least before it counts, whatever the wall clock says: at a slow game
/// speed a second of real time is a moment of the game's, and a pause of a few of the game's seconds is no standstill.
/// (Five of the bot's seconds are some seven of the game's minutes: the user's rule is never more than ten on one
/// tile doing nothing.)
const STILL_GAME: f64 = 5.0;
/// Standstills written down for a task that stands by on purpose, before the log is left alone.
const STILL_LINES: i64 = 3;
/// Questions an errand asks again and again on purpose (by the words they hold).
const ON_PURPOSE: [&str; 1] = ["Qi Coins"];
/// A minecart's question.
const CART_QUESTION: &str = "Choose destination";
/// Times the same dialogue may come up under one errand in a day before the errand counts as going round in circles.
const SAME_BOX_TODAY: u32 = 2;

impl Bot {
    /// The rule: a farmer free to act who has stood on one tile for more than a second with nothing done is stuck.
    /// The errand in hand is given up (the next one is begun from here); one that stands by on purpose (a line in
    /// the water, a bus waited for) is only written down, to be planned better.
    pub(super) fn standstill(&mut self, world: &World) -> Option<Step> {
        // (the user's rule: never ten of the game's minutes on one tile with nothing done; said, to be planned out)
        if let Some((loc, at, minutes)) = self.stalls.lingering(world) {
            let task = self.current.as_ref().map_or_else(String::new, |t| t.name());
            let waits = self.current.as_ref().is_some_and(|t| t.stands_by());
            log_warning!(LOG, "idle: {minutes} game minutes on one tile at {loc} {at:?} during \"{task}\" (stands by: {waits}; block {:?})", self.block.as_ref().map(|b| &b.0));
        }
        let (real, game) = self.stalls.standing(base::monotonic(), self.now(), world, STILL_GAME)?;
        let (p, at) = (&world.player, world.player.pos());
        let waiting: Vec<String> = self.queue.iter().take(4).map(|t| t.name().chars().take(24).collect()).collect();
        match self.current.as_ref().map(|t| (t.name(), t.stands_by())) {
            Some((name, false)) => {
                log_warning!(LOG, "stuck: {real:.1}s ({game:.0}s of the game's) without moving at {} {at:?} during \"{name}\": giving it up (waiting: {waiting:?})", p.location);
                self.stalls.stood(true);
                if let Some(task) = self.current.take() {
                    self.last_achieved = task.achieved();
                }
                Some(Step::Act(Action::bare("unstick")))
            }
            other => {
                let name = other.map_or_else(String::new, |(name, _)| name);
                if self.stalls.stood(false) <= STILL_LINES {
                    log_warning!(
                        LOG,
                        "stuck: {real:.1}s ({game:.0}s of the game's) without moving at {} {at:?} during \"{name}\" (stands by; evening {}, block {:?}, waiting: {waiting:?})",
                        p.location,
                        self.daylog.evening,
                        self.block.as_ref().map(|b| &b.0)
                    );
                }
                None
            }
        }
    }

    /// The user's rule (2026-12-02): the same dialogue more than twice means the farmer is going round in circles.
    /// Each box that comes up (not a cutscene's lines) is counted for the errand in hand; the third time the same one
    /// comes up today under the same errand, the errand is dropped (and the box closed), and it is written down.
    pub(super) fn repeated_box(&mut self, world: &World) -> Option<Step> {
        let text = world.menu.as_ref().filter(|m| m.kind == "DialogueBox" && world.event.is_none() && !m.text.is_empty()).map(|m| m.text.clone());
        if text == self.last_box {
            return None;
        }
        self.last_box = text.clone();
        let text = text?;
        // (a question asked again on purpose is no loop: the casino's counter sells its coins a hundred at a time, and
        // the rarecrow's ten thousand dropped the whole day in the desert at the third asking)
        if ON_PURPOSE.iter().any(|q| text.contains(q)) {
            return None;
        }
        // (nor a minecart's "Choose destination:" while a way through it is being taken: every ride asks it, and the
        // third ride of a day dropped the SquidFest's errand on its way back for the prizes, the book among them)
        if text.contains(CART_QUESTION) && self.maps.cart.is_some() {
            return None;
        }
        if self.boxes.0 != world.clock.days_played {
            self.boxes = (world.clock.days_played, std::collections::HashMap::new());
        }
        let task = self.current.as_ref().map(|t| t.name()).unwrap_or_default();
        let n = self.boxes.1.entry((task.clone(), text.clone())).or_insert(0);
        *n += 1;
        if *n <= SAME_BOX_TODAY {
            return None;
        }
        log_warning!(LOG, "loop: the same dialogue {} times today during \"{task}\" at {} {:?}: {:?}", n, world.player.location, world.player.pos(), text.chars().take(100).collect::<String>());
        // (what was taken up on the way goes, the errand stays: a word with Robin at her building site brought
        // "Under construction." three times, and the whole morning's chores were dropped for it)
        if self.current.as_mut().is_some_and(|t| t.drop_aside()) {
            log_warning!(LOG, "dropping what \"{task}\" took up on the way: the same dialogue keeps coming back");
        } else if self.current.as_mut().is_some_and(|t| t.skip_one()) {
            // (a round of visits keeps its other villagers: one locked door dropped a round of fifteen)
            log_warning!(LOG, "\"{task}\" passes over what it was at: the same dialogue keeps coming back");
        } else if let Some(t) = self.current.take() {
            self.last_achieved = t.achieved();
            log_warning!(LOG, "dropping \"{}\": the same dialogue keeps coming back", t.name());
        }
        Some(Step::act("menu_close", json!({})))
    }

    /// Is a dialogue box still opening? (Only so long: a locked door's notice can say it is for ever, and clicks.)
    pub(super) fn still_opening(&mut self, world: &World) -> bool {
        if !world.menu.as_ref().is_some_and(|m| m.opening) {
            self.opening_looks = 0;
            return false;
        }
        self.opening_looks += 1;
        self.opening_looks <= OPENING_LOOKS
    }

    /// A menu that outlasts everything done about it (a click it does not take) would hang the bot for good.
    pub(super) fn stale_menu(&mut self, world: &World) -> Option<Step> {
        let Some(menu) = world.menu.as_ref().filter(|m| m.kind != "BobberBar") else {
            self.menu_since = None;
            return None;
        };
        let now = self.now();
        // a notice with nothing to choose should go at a click or two: some stay for good (a bedroom door's) and only
        // closing them works. (Cutscenes' lines are left to be clicked through.)
        let notice = menu.kind == "DialogueBox" && menu.responses.is_empty() && world.event.is_none();
        // a bedroom notice is closed at once: its walk steps onto the door again at every turn
        let bedroom = menu.kind == "DialogueBox" && menu.text.contains("not good enough friends");
        // (the arcade cabinet's question is the arcade errand's to answer as it opens: closed under it, a second game
        // began, and the order to leave the first was lost. Only if it stays a long while is it closed)
        let cabinet = menu.text.contains("Prairie King") && self.current.as_ref().is_some_and(|t| t.name() == "play the Prairie King");
        let patience = if bedroom {
            0.0
        } else if notice {
            NOTICE_PATIENCE
        } else if cabinet {
            MENU_PATIENCE * 8.0
        } else {
            MENU_PATIENCE
        };
        let key = format!("{} {}", menu.kind, menu.text);
        match &self.menu_since {
            Some((seen, since)) if *seen == key => {
                if now - since < patience {
                    return None;
                }
            }
            _ => {
                self.menu_since = Some((key, now));
                return None;
            }
        }
        self.menu_since = None;
        let choices: Vec<&str> = menu.responses.iter().map(|r| r.key.as_str()).collect();
        log_warning!(LOG, "the {} has not gone away: closing it (text {:?}, choices {:?}, {})", menu.kind, menu.text, choices, menu.raw);
        // a bedroom the villager has not let the farmer into (the notice comes back at every try): the room is left
        // for the day, and its villagers wait for another one
        if bedroom {
            let here = world.player.location.clone();
            let at = world.player.pos();
            // the private door beside the farmer is the one the walk went through: walks keep out of it for the day
            if let Ok(grid) = self.maps.grid(&mut *self.game.borrow_mut(), &here) {
                for (x, y, action) in grid.actions.iter() {
                    if action.starts_with("Door ") && (x - at.0).abs() <= 1 && (y - at.1).abs() <= 1 {
                        self.maps.avoid_tile(&here, (*x, *y));
                    }
                }
            }
            self.maps.bar(&here);
        }
        // an errand that keeps bringing the same box back is going round in circles
        let under = format!("{} {} {}", menu.kind, menu.text, self.current.as_ref().map(|t| t.name()).unwrap_or_default());
        let times = match &self.closed {
            Some((seen, times)) if *seen == under => times + 1,
            _ => 1,
        };
        self.closed = Some((under, times));
        if times >= SAME_BOX_LIMIT {
            self.closed = None;
            if self.current.as_mut().is_some_and(|t| t.drop_aside()) {
                log_warning!(LOG, "dropping what was taken up on the way: the same box keeps coming back");
            } else if let Some(task) = self.current.take() {
                log_warning!(LOG, "dropping \"{}\": the same box keeps coming back", task.name());
            }
        }
        Some(Step::act("menu_close", json!({})))
    }

    /// A walk that stays on one tile is up against something: end it (the task sends another, round the tile ahead).
    pub(super) fn jammed_walk(&mut self, world: &World) -> Option<Step> {
        if !world.player.walking || !world.player.can_move {
            self.walk_at = None;
            return None;
        }
        let (now, pos) = (self.now(), world.player.pos());
        match self.walk_at {
            Some((at, since)) if at == pos => {
                // (a backstop for walks no GoTo watches: a GoTo's own check comes first, and goes round what is in the way)
                if now - since < WALK_PATIENCE * 3.0 {
                    return None;
                }
            }
            _ => {
                self.walk_at = Some((pos, now));
                return None;
            }
        }
        self.walk_at = None;
        // (with what stands about: a jam with a monster at the farmer's elbow is a fight, one with nothing near is the map's)
        let near: Vec<String> =
            world.here.monsters.iter().filter(|m| distance(pos, (m.x, m.y)) <= 3).map(|m| format!("{} {:?} {}hp{}", m.name, (m.x, m.y), m.health, if m.downed { " down" } else { "" })).collect();
        let things: Vec<String> = world.here.objects.iter().filter(|o| distance(pos, (o.x, o.y)) <= 1).map(|o| format!("{} {:?}", o.name, (o.x, o.y))).collect();
        // (a truffle a pig dug up since the map was read, an egg laid in a doorway: what lies in the way and can be
        // picked up is picked up, and the map read again. Ended and begun again, the walk ran into it five times a day)
        if let Some(o) = world.here.objects.iter().find(|o| o.kind == "forage" && distance(pos, (o.x, o.y)) <= 1).filter(|_| world.free_slots() > 0) {
            log_info!(LOG, "walk jammed at {} {:?}: picking up the {} lying in the way at {:?}", world.player.location, pos, o.name, (o.x, o.y));
            self.maps.touch(&world.player.location);
            return Some(Step::act("interact", json!({"x": o.x, "y": o.y})));
        }
        log_info!(LOG, "walk jammed at {} {:?}: ending it (monsters near {near:?}, things beside {things:?}, facing {})", world.player.location, pos, world.player.facing);
        Some(Step::Act(Action::bare("unstick")))
    }

    /// A player frozen for too long with nothing on screen to explain it: free it. A tool swing ends in under a second
    /// and a cutscene or menu shows; a swing that never ends (another mod fighting over the player, a broken animation)
    /// leaves the player unable to act for good, and every task waits for it forever.
    pub(super) fn unstick(&mut self, world: &World) -> Option<Step> {
        let p = &world.player;
        let held = world.inventory.get(p.slot.max(0) as usize).and_then(|i| i.as_ref());
        // (a rod left "reeling" with no minigame on screen is stuck like anything else)
        let reeling = world.fishing.phase == "reeling";
        let fishing = !reeling && (!world.fishing.phase.is_empty() || held.is_some_and(|i| i.tool == Some(Tool::FishingRod)));
        // (nor at the arcade cabinet: its errand waits out the machine and its own questions, and freed there
        // every third of a second the farmer was never let reach the cabinet again)
        let arcade = world.minigame.is_some() || self.current.as_ref().is_some_and(|t| t.name() == "play the Prairie King" || t.name() == "leave the arcade cabinet");
        // (a walk asked for while the player cannot move is frozen too: it never begins, and nothing else frees it)
        if !(p.using_tool || !p.can_move) || (p.walking && p.can_move) || fishing || !world.ready || arcade {
            self.frozen_since = None;
            return None;
        }
        let now = self.now();
        let since = *self.frozen_since.get_or_insert(now);
        // a monster's hit can leave a swing unfinished, and monsters do not wait (but a meal takes a few seconds)
        // (and a stardrop far longer: the one in the chest on floor 100 was "freed" ten seconds into being eaten, and
        // its thirty-four points of energy for good never came)
        let patience = if p.eating {
            self.args.unstick_after.max(EATING_PATIENCE)
        } else if world.here.mine_level > 0 {
            self.args.unstick_after.min(MINE_PATIENCE)
        } else {
            self.args.unstick_after
        };
        if now - since < patience {
            return None;
        }
        self.frozen_since = None;
        log_warning!(LOG, "the player has been frozen for {:.0}s at {} {:?} (using a tool: {}, can move: {}); freeing it", now - since, p.location, p.pos(), p.using_tool, p.can_move);
        Some(Step::Act(crate::client::Action::bare("unstick")))
    }

    /// The watchdog: a frozen game, or a bot that gets nowhere.
    pub(super) fn watch(&mut self, world: &World) -> Result<(), BotError> {
        let now = self.now();
        let w = &mut self.watchdog;
        if world.tick != w.tick || w.tick_since == 0.0 {
            w.tick = world.tick;
            w.tick_since = now;
        } else if now - w.tick_since > self.args.freeze_timeout {
            return Err(BotError::Frozen(format!("frame {} for {:.0}s", world.tick, now - w.tick_since)));
        }
        let print = Watchdog::fingerprint(world);
        if print != w.print || w.print_since == 0.0 {
            w.print = print;
            w.print_since = now;
            return Ok(());
        }
        if now - w.print_since < self.args.stuck_timeout {
            return Ok(());
        }
        w.strikes += 1;
        w.print_since = now;
        let strikes = w.strikes;
        let doing = self.current.as_ref().map_or("nothing".to_string(), |t| t.name());
        match strikes {
            1 => {
                log_warning!(LOG, "nothing has changed for {:.0}s while doing \"{doing}\"; dropping it", self.args.stuck_timeout);
                self.current = None;
                Ok(())
            }
            2 => {
                log_warning!(LOG, "still stuck; calling it a day");
                self.queue.clear();
                self.current = None;
                self.begin_evening(world);
                Ok(())
            }
            _ => {
                self.watchdog.strikes = 0;
                Err(BotError::Stuck(format!("at {} {:?} doing \"{doing}\"", world.player.location, world.player.pos())))
            }
        }
    }
}
