//! The actions a user can start by hand: the Run now buttons, the Discord bot's `/run` and the tasks
//! on the Schedule page.

use super::TaskKind;

/// (id, name). The ids are saved in the config (scheduled tasks), so they can't change.
pub const RUN_ACTIONS: &[(&str, &str)] = &[
    ("dailies", "Claim daily quests"),
    ("season_pass", "Claim season pass"),
    ("daily_reward", "Claim daily login reward"),
    ("quest_board", "Quest board"),
    ("close_quest_board", "Close quest board"),
    ("memory_match", "Play Memory Match"),
    ("roulette", "Spin the Christmas Roulette"),
    ("crafting", "Craft at Stella"),
    ("workshop", "Craft at Jake's Workshop"),
    ("unequip_aura", "Unequip aura"),
    ("auto_roll", "Auto Roll check"),
    ("merchant", "Visit merchant"),
    ("fishing_shop", "Buy from Captain Flarg"),
    ("fischl", "Buy from Fischl"),
    ("storage_upgrade", "Buy storage upgrades"),
    ("grail", "Offer at the Grail"),
    ("reset_character", "Reset character"),
    ("enter_limbo", "Enter Limbo"),
    ("eden", "Walk to Eden"),
    ("relaunch", "Relaunch Roblox"),
];

/// The task behind an id. `from` says who asked for it, for the log ("the GUI", "Discord").
pub fn run_action(id: &str, from: &str) -> Option<TaskKind> {
    Some(match id {
        "dailies" => TaskKind::Dailies,
        "season_pass" => TaskKind::SeasonPass,
        "daily_reward" => TaskKind::DailyReward,
        "quest_board" => TaskKind::QuestBoard,
        "close_quest_board" => TaskKind::CloseQuestBoard,
        "memory_match" => TaskKind::MemoryMatch,
        "roulette" => TaskKind::Roulette,
        "crafting" => TaskKind::Crafting,
        "workshop" => TaskKind::Workshop,
        "unequip_aura" => TaskKind::UnequipAura,
        "auto_roll" => TaskKind::AutoRollCheck,
        "merchant" => TaskKind::MerchantVisit { merchant: String::new(), arrived_at: 0 },
        "fishing_shop" => TaskKind::FishingShop,
        "fischl" => TaskKind::Fischl,
        "storage_upgrade" => TaskKind::StorageUpgrade,
        "grail" => TaskKind::Resonance { biome: String::new() },
        "reset_character" => TaskKind::ResetCharacter,
        "enter_limbo" => TaskKind::LimboEnter,
        "eden" => TaskKind::Eden { appeared_at: 0 },
        "relaunch" => TaskKind::Relaunch { reason: format!("requested from {from}") },
        _ => return None,
    })
}

/// The name of an action, e.g. "Craft at Stella".
pub fn action_name(id: &str) -> Option<&'static str> {
    RUN_ACTIONS.iter().find(|(k, _)| *k == id).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_task() {
        for (id, _) in RUN_ACTIONS {
            assert!(run_action(id, "a test").is_some(), "{id}");
        }
        assert_eq!(run_action("dance", "a test"), None);
    }
}
