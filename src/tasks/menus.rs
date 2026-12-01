//! Menus and cutscenes no task claimed: click through dialogue, close letters (taking what they hold), pick a profession
//! at a level-up, take everything from a chest or a treasure, confirm the end-of-day summary, skip what can be skipped.

use serde_json::json;

use crate::base::JsonExt;
use crate::tasks::Step;
use crate::world::{Menu, World};

/// Professions in the order the bot prefers them (the game's numbers): money and crops first, then what makes mining,
/// fishing and combat quicker. Of the two offered, the earlier in this list is taken.
pub const PROFESSIONS: [i64; 30] = [
    1, 4, 5, 0, 2, 3, // Tiller, Artisan, Agriculturist, Rancher, Coopmaster, Shepherd
    6, 8, 9, 7, 10, 11, // Fisher, Angler, Pirate, Trapper, Mariner, Luremaster
    13, 16, 14, 12, 15, 17, // Gatherer, Botanist, Lumberjack, Forester, Tapper, Tracker
    18, 20, 23, 19, 21, 22, // Miner, Blacksmith, Gemologist, Geologist, Prospector, Excavator
    24, 26, 29, 25, 27, 28, // Fighter, Brute, Desperado, Scout, Defender, Acrobat
];

/// The profession to take of those offered.
pub fn choose_profession(offered: &[i64]) -> Option<i64> {
    PROFESSIONS.iter().copied().find(|p| offered.contains(p)).or_else(|| offered.first().copied())
}

/// Answers given without asking: (the game's question key, answer key). The bot only climbs the Mines' ladder up
/// (ExitMine) or steps to a shaft when it means to.
/// (The desert's bus is only ever asked to go home.)
/// (Nor is the island's dock asked anything but to sail home.)
/// (The shaft's answers are keyed "Jump" and "Do": asked for a "Yes", the bot fell back on the last answer, "Do
/// nothing", pressed the shaft again, and was asked again without end.)
pub const ANSWERS: [(&str, &str); 7] = [("Sleep", "Yes"), ("Shaft", "Jump"), ("ExitMine", "Leave"), ("Eat", "No"), ("Minecart", "Cancel"), ("DesertBus", "Yes"), ("LeaveIsland", "Yes")];

/// The answer to a question: a known one, else the most harmless (No, Leave, Cancel), else the last.
pub fn answer(menu: &Menu) -> Option<String> {
    let question = menu.raw["question"].s();
    // the desert's bus home ("back to Pelican Town?"): whoever asks it wants to go
    if (question.starts_with("DesertBus") || menu.text.contains("Pelican Town")) && !question.starts_with("Bus") {
        if let Some(r) = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("Yes")) {
            return Some(r.key.clone());
        }
    }
    // a child, asked for at bedtime once the nursery is built: yes (two of them are an achievement, and "No" is the
    // harmless answer to everything else)
    let text = menu.text.to_lowercase();
    if text.contains("baby") || text.contains("adopt") || text.contains("child") {
        if let Some(r) = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case("Yes")) {
            return Some(r.key.clone());
        }
    }
    for (asked, key) in ANSWERS {
        if question == asked || (question.is_empty() && menu.text.contains(asked)) {
            if let Some(r) = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case(key) || r.key.starts_with(key)) {
                return Some(r.key.clone());
            }
        }
    }
    for safe in ["No", "Leave", "(Leave)", "Cancel", "Do Nothing", "Nothing"] {
        if let Some(r) = menu.responses.iter().find(|r| r.key.eq_ignore_ascii_case(safe)) {
            return Some(r.key.clone());
        }
    }
    menu.responses.last().map(|r| r.key.clone())
}

/// The step for whatever menu or cutscene is up.
pub fn handle(world: &World) -> Step {
    if let Some(event) = &world.event {
        if world.menu.is_none() {
            // a skipped cutscene fades out for a second or so before it goes: skipping it again (or clicking) every
            // look would start the fade over and hold it on screen for good
            if event.ending {
                return Step::Wait(0.5);
            }
            return if event.skippable { Step::act("skip_event", json!({})) } else { Step::act("menu_click", json!({})) };
        }
    }
    let Some(menu) = &world.menu else { return Step::Wait(0.1) };
    match menu.kind.as_str() {
        // the fishing minigame: closing it would leave the rod hanging in the water for good
        "BobberBar" => match &world.fishing.bar {
            Some(bar) => Step::act("fish_hold", json!({"hold": bar.fish < bar.bar + bar.height / 2.0})),
            None => Step::Wait(0.1),
        },
        "DialogueBox" => match answer(menu) {
            Some(key) if !menu.responses.is_empty() => Step::act("answer", json!({ "key": key })),
            _ => Step::act("menu_click", json!({})),
        },
        "LevelUpMenu" => {
            let offered: Vec<i64> = menu.raw["professions"].list().iter().map(|p| p.int()).collect();
            match choose_profession(&offered) {
                Some(p) if !offered.is_empty() => Step::act("level_up", json!({ "profession": p })),
                _ => Step::act("menu_ok", json!({})),
            }
        }
        "ShippingMenu" => Step::act("menu_ok", json!({})),
        // a newborn animal's name
        "NamingMenu" => Step::act("menu_ok", json!({})),
        "SaveGameMenu" => Step::Wait(0.5),
        "ItemGrabMenu" if menu.raw["items"].list().iter().any(|i| !i.is_null()) && world.free_slots() > 0 => Step::act("grab_all", json!({})),
        "LetterViewerMenu" | "ItemGrabMenu" => Step::act("menu_close", json!({})),
        // a menu the bot does not use (or one a task left open): close it
        _ => Step::act("menu_close", json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(v: serde_json::Value) -> World {
        World::parse(&json!({ "ready": true, "menu": v, "inventory": [null] , "player": {"backpack": 1}}))
    }

    #[test]
    fn a_child_is_said_yes_to() {
        let asked = menu(json!({"type": "DialogueBox", "text": "Emily: Honey, would you like to have a baby?", "responses": [{"key": "Yes"}, {"key": "Not"}]}));
        assert_eq!(handle(&asked), Step::act("answer", json!({"key": "Yes"})));
        let other = menu(json!({"type": "DialogueBox", "text": "Eat the Salad?", "question": "Eat", "responses": [{"key": "Yes"}, {"key": "No"}]}));
        assert_eq!(handle(&other), Step::act("answer", json!({"key": "No"})));
    }

    #[test]
    fn professions() {
        assert_eq!(choose_profession(&[0, 1]), Some(1));
        assert_eq!(choose_profession(&[4, 5]), Some(4));
        assert_eq!(choose_profession(&[22, 23]), Some(23));
        assert_eq!(choose_profession(&[]), None);
    }

    #[test]
    fn answers() {
        let sleep = menu(json!({"type": "DialogueBox", "question": "Sleep", "responses": [{"key": "Yes"}, {"key": "No"}]}));
        assert_eq!(handle(&sleep), Step::act("answer", json!({"key": "Yes"})));
        let unknown = menu(json!({"type": "DialogueBox", "question": "Odd", "responses": [{"key": "Buy"}, {"key": "Leave"}]}));
        assert_eq!(handle(&unknown), Step::act("answer", json!({"key": "Leave"})));
        let talk = menu(json!({"type": "DialogueBox", "text": "Hi!"}));
        assert_eq!(handle(&talk), Step::act("menu_click", json!({})));
    }

    #[test]
    fn other_menus() {
        assert_eq!(handle(&menu(json!({"type": "LevelUpMenu", "professions": [6, 7]}))), Step::act("level_up", json!({"profession": 6})));
        assert_eq!(handle(&menu(json!({"type": "ShippingMenu"}))), Step::act("menu_ok", json!({})));
        assert_eq!(handle(&menu(json!({"type": "NamingMenu"}))), Step::act("menu_ok", json!({})));
        assert_eq!(handle(&menu(json!({"type": "ItemGrabMenu", "items": [{"id": "(O)24"}]}))), Step::act("grab_all", json!({})));
        assert_eq!(handle(&menu(json!({"type": "ItemGrabMenu", "items": []}))), Step::act("menu_close", json!({})));
        assert_eq!(handle(&menu(json!({"type": "GameMenu"}))), Step::act("menu_close", json!({})));
        let skippable = World::parse(&json!({"ready": true, "event": {"id": "1", "skippable": true}}));
        assert_eq!(handle(&skippable), Step::act("skip_event", json!({})));
        let unskippable = World::parse(&json!({"ready": true, "event": {"id": "1", "skippable": false}}));
        assert_eq!(handle(&unskippable), Step::act("menu_click", json!({})));
    }

    #[test]
    fn the_fishing_minigame_is_never_closed() {
        // closing it left the rod "reeling" for good: not one fish was ever landed
        let w = World::parse(&json!({"ready": true, "menu": {"type": "BobberBar"}, "fishing": {"phase": "minigame", "bar": {"fish": 100.0, "bar": 300.0, "height": 96.0}}}));
        assert_eq!(handle(&w), Step::act("fish_hold", json!({"hold": true})));
        let unread = World::parse(&json!({"ready": true, "menu": {"type": "BobberBar"}}));
        assert!(matches!(handle(&unread), Step::Wait(_)));
    }

    #[test]
    fn a_cutscene_fading_out_is_left_alone() {
        // skipped (or finished) and fading to black: skipping again would start the fade over, for good
        for skippable in [true, false] {
            let ending = World::parse(&json!({"ready": true, "event": {"id": "739330", "skippable": skippable, "ending": true}}));
            assert!(matches!(handle(&ending), Step::Wait(_)), "skippable: {skippable}");
        }
    }
}
