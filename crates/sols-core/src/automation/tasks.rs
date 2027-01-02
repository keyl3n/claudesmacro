//! Task kinds, priorities and dispatch.

use crossbeam_channel::Sender;

use crate::config::{PathStart, path_start};
use crate::events::SessionState;

use super::ctx::{Abort, Ctx, Step, fail};
use super::{
    auto_roll, chat, crafting, dailies, dialogue, eden, fischl, fishing, fishing_shop, items, limbo, memory_match,
    merchant, paths, quest_board, redeem, relaunch, roulette, storage_upgrade, storage_view, ui, workshop,
};

#[derive(Clone, Debug, PartialEq)]
pub enum TaskKind {
    Relaunch {
        reason: String,
    },
    /// Client alive but sitting in the main menu.
    PressStart,
    LimboExit {
        biome: String,
    },
    LimboEnter,
    BiomeItems {
        biome: String,
    },
    /// An interval item rule, named by [`crate::config::ItemsConfig::interval_ref`].
    IntervalItem {
        item: String,
        nth: usize,
    },
    UnequipAura,
    /// Teleport to a merchant that just arrived and buy / exchange (see `automation::merchant`).
    /// `merchant` is empty for a manual run (whoever is there); `arrived_at` is unix seconds.
    MerchantVisit {
        merchant: String,
        arrived_at: i64,
    },
    Dailies,
    SeasonPass,
    /// Claim and close the Daily Rewards window if it is open (after the daily reset).
    DailyReward,
    QuestBoard,
    /// Walk to Captain Flarg and buy what's on today's list (see `automation::fishing_shop`).
    FishingShop,
    /// Walk to Fischl and buy what's on the list (see `automation::fischl`).
    Fischl,
    /// Buy Aura Storage upgrades with Coins (see `automation::storage_upgrade`).
    StorageUpgrade,
    Resonance {
        biome: String,
    },
    /// Hand in an accepted "Delivery I-V" quest at its NPC.
    Delivery {
        quest: String,
    },
    /// Craft every enabled job now (Run now / Discord `/run`).
    Crafting,
    /// Craft the scheduled jobs that are due, as (potion, nth) from
    /// [`crate::config::CraftingConfig::job_ref`]; jobs that come due while this waits in the
    /// queue are added to it, so they share one trip to the cauldron.
    CraftDue {
        jobs: Vec<(String, usize)>,
    },
    /// Add materials to every enabled recipe at Jake's Workshop now.
    Workshop,
    /// The recipes that are due, as (recipe, nth) from [`crate::config::WorkshopConfig::job_ref`]. They share
    /// one trip like [`TaskKind::CraftDue`].
    WorkshopDue {
        jobs: Vec<(String, usize)>,
    },
    /// Play the Memory Match stand (see `automation::memory_match`).
    MemoryMatch,
    /// Spin the Christmas Roulette (see `automation::roulette`).
    Roulette,
    /// Walk to Eden in The Limbo. `appeared_at` is unix seconds, 0 when started by hand (then only the walk).
    Eden {
        appeared_at: i64,
    },
    /// Type codes into the game's Redeem Code window.
    RedeemCodes {
        codes: Vec<String>,
    },
    /// Work on one daily quest (use potions, craft, fish); `quest` is its OCR'd text.
    DailyQuest {
        quest: String,
    },
    AutoRollCheck,
    /// A biome started in which Auto Roll has to be off. The same as the check, but it can't wait.
    AutoRollOff {
        biome: String,
    },
    AntiAfk,
    UseItem {
        item: String,
        amount: u32,
    },
    /// Screenshot of the Aura Storage (Discord `/aura-storage`): Regular or Special tab, after
    /// typing `search` (`exact`: only that whole name), scrolled to the top.
    AuraStorageShot {
        special: bool,
        search: String,
        exact: bool,
    },
    /// Screenshot of the item inventory (Discord `/inventory`), like [`TaskKind::AuraStorageShot`].
    InventoryShot {
        search: String,
        exact: bool,
    },
    PlayPath {
        name: String,
    },
    RecordPath {
        name: String,
        /// Camera turn after the alignment (see `ui::turn_camera`); saved into the path file.
        camera_turn_px: i32,
        /// See [`paths::record`].
        from_above: bool,
        start: PathStart,
    },
    /// Camera alignment + turn without recording, to check which way a recording would face.
    TestCamera {
        turn_px: i32,
    },
    TestPoint {
        key: String,
    },
    OcrTest {
        key: String,
    },
    ResetCharacter,
    /// Click the Quest Board's close button (manual unstick / calibration check).
    CloseQuestBoard,
}

impl TaskKind {
    pub fn priority(&self) -> u8 {
        match self {
            TaskKind::Relaunch { .. } => 100,
            TaskKind::PressStart => 95,
            TaskKind::LimboExit { .. } | TaskKind::LimboEnter => 90,
            // It's there for 30 minutes, once in a very long time.
            TaskKind::Eden { .. } => 85,
            TaskKind::BiomeItems { .. } => 80,
            TaskKind::Resonance { .. } => 75,
            // The merchant leaves 3 minutes after it arrives.
            TaskKind::MerchantVisit { .. } => 72,
            TaskKind::UnequipAura => 70,
            // The window covers the middle of the screen, so it goes before other UI work.
            TaskKind::DailyReward => 65,
            TaskKind::IntervalItem { .. } => 60,
            TaskKind::AutoRollCheck | TaskKind::AutoRollOff { .. } => 55,
            TaskKind::RecordPath { .. }
            | TaskKind::PlayPath { .. }
            | TaskKind::TestCamera { .. }
            | TaskKind::TestPoint { .. }
            | TaskKind::OcrTest { .. }
            | TaskKind::UseItem { .. }
            | TaskKind::RedeemCodes { .. }
            | TaskKind::AuraStorageShot { .. }
            | TaskKind::InventoryShot { .. }
            | TaskKind::ResetCharacter
            | TaskKind::CloseQuestBoard => 50,
            TaskKind::Dailies
            | TaskKind::SeasonPass
            | TaskKind::QuestBoard
            | TaskKind::FishingShop
            | TaskKind::Fischl
            | TaskKind::StorageUpgrade
            | TaskKind::Delivery { .. }
            | TaskKind::DailyQuest { .. }
            | TaskKind::MemoryMatch
            | TaskKind::Roulette
            | TaskKind::Crafting
            | TaskKind::CraftDue { .. }
            | TaskKind::Workshop
            | TaskKind::WorkshopDue { .. } => 40,
            TaskKind::AntiAfk => 20,
        }
    }

    /// What this task counts as while it waits for a running one: a preemptible task yields when this is
    /// above its own priority. The storage screenshots are first in line once the running task is done, but
    /// only fishing and anti-AFK stop for them: crafting cut off for a picture would walk back to the cauldron.
    /// The same goes for the regular look at Auto Roll.
    pub fn cut_in_priority(&self) -> u8 {
        match self {
            TaskKind::AuraStorageShot { .. } | TaskKind::InventoryShot { .. } | TaskKind::AutoRollCheck => {
                TaskKind::Crafting.priority()
            }
            _ => self.priority(),
        }
    }

    /// Whether this task, while it runs, gives way to `other` (see `Ctx::checkpoint`).
    pub fn yields_to(&self, other: &TaskKind) -> bool {
        self.preemptible() && other.cut_in_priority() > self.priority()
    }

    /// May yield to a higher-priority task at a checkpoint.
    pub fn preemptible(&self) -> bool {
        matches!(
            self,
            TaskKind::Dailies
                | TaskKind::SeasonPass
                | TaskKind::QuestBoard
                | TaskKind::FishingShop
                | TaskKind::Fischl
                | TaskKind::StorageUpgrade
                | TaskKind::Delivery { .. }
                | TaskKind::DailyQuest { .. }
                | TaskKind::MemoryMatch
                | TaskKind::Roulette
                | TaskKind::Crafting
                | TaskKind::CraftDue { .. }
                | TaskKind::Workshop
                | TaskKind::WorkshopDue { .. }
                | TaskKind::IntervalItem { .. }
                | TaskKind::AntiAfk
        )
    }

    pub fn label(&self) -> String {
        match self {
            TaskKind::Relaunch { reason } => format!("Relaunch ({reason})"),
            TaskKind::PressStart => "Press Start".into(),
            TaskKind::LimboExit { biome } => format!("Leave Limbo ({biome})"),
            TaskKind::LimboEnter => "Enter Limbo".into(),
            TaskKind::BiomeItems { biome } => format!("Use items for {biome}"),
            TaskKind::IntervalItem { item, .. } => format!("Use {item} (interval)"),
            TaskKind::UnequipAura => "Unequip aura".into(),
            TaskKind::MerchantVisit { merchant, .. } if merchant.is_empty() => "Visit merchant".into(),
            TaskKind::MerchantVisit { merchant, .. } => format!("Visit merchant ({merchant})"),
            TaskKind::Dailies => "Claim daily quests".into(),
            TaskKind::SeasonPass => "Claim season pass".into(),
            TaskKind::DailyReward => "Claim daily login reward".into(),
            TaskKind::QuestBoard => "Quest board".into(),
            TaskKind::FishingShop => "Buy from Captain Flarg".into(),
            TaskKind::Fischl => "Buy from Fischl".into(),
            TaskKind::StorageUpgrade => "Buy storage upgrades".into(),
            TaskKind::Resonance { biome } if biome.is_empty() => "Offer at the Grail".into(),
            TaskKind::Resonance { biome } => format!("Offer at the Grail ({biome})"),
            TaskKind::MemoryMatch => "Memory Match".into(),
            TaskKind::Roulette => "Christmas Roulette".into(),
            TaskKind::Eden { .. } => "Walk to Eden".into(),
            TaskKind::RedeemCodes { codes } => format!("Redeem {}", codes.join(", ")),
            TaskKind::Workshop => "Jake's Workshop".into(),
            TaskKind::WorkshopDue { jobs } => {
                format!("Jake's Workshop ({})", jobs.iter().map(|(r, _)| r.as_str()).collect::<Vec<_>>().join(", "))
            }
            TaskKind::Delivery { quest } => format!("Hand in {quest}"),
            TaskKind::Crafting => "Stella crafting".into(),
            TaskKind::CraftDue { jobs } => {
                format!("Stella crafting ({})", jobs.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join(", "))
            }
            TaskKind::DailyQuest { quest } => format!("Daily quest: {quest}"),
            TaskKind::AutoRollCheck => "Auto Roll check".into(),
            TaskKind::AutoRollOff { biome } => format!("Auto Roll off ({biome})"),
            TaskKind::AntiAfk => "Anti-AFK".into(),
            TaskKind::UseItem { item, amount } => format!("Use {amount}x {item}"),
            TaskKind::AuraStorageShot { special, search, exact } => {
                let tab = if *special { "Special" } else { "Regular" };
                format!("Aura Storage screenshot ({tab}{})", search_label(search, *exact))
            }
            TaskKind::InventoryShot { search, exact } => {
                format!("Inventory screenshot (Items{})", search_label(search, *exact))
            }
            TaskKind::PlayPath { name } => format!("Play path {name}"),
            TaskKind::RecordPath { name, .. } => format!("Record path {name}"),
            TaskKind::TestCamera { turn_px } => format!("Test camera ({turn_px} px turn)"),
            TaskKind::TestPoint { key } => format!("Test point {key}"),
            TaskKind::OcrTest { key } => format!("OCR test {key}"),
            TaskKind::ResetCharacter => "Reset character".into(),
            TaskKind::CloseQuestBoard => "Close quest board".into(),
        }
    }

    /// Gets Roblox (back) into the game, so it can't wait for that.
    pub fn enters_game(&self) -> bool {
        matches!(self, TaskKind::Relaunch { .. } | TaskKind::PressStart)
    }

    /// Goes back into the queue when it was cut off: by another task, a relaunch, or the game joining a server again.
    /// The scheduler brings the interval tasks back itself (see `Scheduler::retry_soon`). Tasks that use an item or a
    /// code aren't in the list, because it may be used already.
    pub fn again_when_cut_off(&self) -> bool {
        matches!(
            self,
            TaskKind::UnequipAura
                | TaskKind::AutoRollOff { .. }
                | TaskKind::MerchantVisit { .. }
                | TaskKind::Resonance { .. }
                | TaskKind::Delivery { .. }
                | TaskKind::DailyQuest { .. }
                | TaskKind::Crafting
                | TaskKind::Workshop
        )
    }

    /// Whether an NPC conversation or a fishing result window left open would be in this task's way.
    fn needs_clear_screen(&self) -> bool {
        !matches!(
            self,
            TaskKind::Relaunch { .. }
                | TaskKind::PressStart
                | TaskKind::CloseQuestBoard
                | TaskKind::TestPoint { .. }
                | TaskKind::OcrTest { .. }
        )
    }

    /// Whether the task presses E, or types next to an NPC, so it may end in a conversation.
    fn may_start_dialogue(&self) -> bool {
        matches!(
            self,
            TaskKind::MerchantVisit { .. }
                | TaskKind::QuestBoard
                | TaskKind::FishingShop
                | TaskKind::Fischl
                | TaskKind::Resonance { .. }
                | TaskKind::Delivery { .. }
                | TaskKind::DailyQuest { .. }
                | TaskKind::MemoryMatch
                | TaskKind::Roulette
                | TaskKind::Eden { .. }
                | TaskKind::Crafting
                | TaskKind::CraftDue { .. }
                | TaskKind::Workshop
                | TaskKind::WorkshopDue { .. }
                | TaskKind::PlayPath { .. }
        )
    }

    /// Whether the character ends up somewhere else afterwards.
    pub fn moves_character(&self) -> bool {
        matches!(
            self,
            TaskKind::Relaunch { .. }
                | TaskKind::LimboExit { .. }
                | TaskKind::LimboEnter
                | TaskKind::QuestBoard
                | TaskKind::FishingShop
                | TaskKind::Fischl
                | TaskKind::Resonance { .. }
                | TaskKind::Delivery { .. }
                | TaskKind::DailyQuest { .. }
                | TaskKind::MerchantVisit { .. }
                | TaskKind::MemoryMatch
                | TaskKind::Roulette
                | TaskKind::Eden { .. }
                | TaskKind::Crafting
                | TaskKind::CraftDue { .. }
                | TaskKind::Workshop
                | TaskKind::WorkshopDue { .. }
                | TaskKind::PlayPath { .. }
                | TaskKind::RecordPath { .. }
                | TaskKind::TestCamera { .. }
                | TaskKind::ResetCharacter
        )
    }
}

/// `, search "lucky potion", exact` for a label; nothing without a search.
fn search_label(search: &str, exact: bool) -> String {
    let search = search.trim();
    match (search.is_empty(), exact) {
        (true, _) => String::new(),
        (false, false) => format!(", search \"{search}\""),
        (false, true) => format!(", search \"{search}\", exact"),
    }
}

/// Progress of a task queued with a reply channel (the Discord bot's `/run`). When the channel
/// closes without `Started`, the task was dropped (the same task was already queued).
#[derive(Clone, Debug, PartialEq)]
pub enum TaskUpdate {
    Started,
    /// Another task cut in. `Started` follows again when it goes on.
    Paused,
    /// The picture the task took (Aura Storage / inventory screenshots), sent just before `Finished`.
    Screenshot(Vec<u8>),
    /// What came of it in words (redeemed codes), sent just before `Finished`.
    Answer(String),
    Finished(Result<(), Abort>),
}

/// A queued task (ordered by priority, then FIFO).
#[derive(Debug)]
pub struct QueuedTask {
    pub kind: TaskKind,
    pub manual: bool,
    pub seq: u64,
    pub reply: Option<Sender<TaskUpdate>>,
    /// Started by hand and cut off by another task: the epoch in which that was. It doesn't go on after a Stop.
    pub paused_in: Option<u64>,
}

impl QueuedTask {
    /// Whether it can run now. While Roblox isn't in the game (`playing`), tasks keep their place in the queue;
    /// those started by hand still run, and say what's wrong.
    pub fn can_run(&self, playing: bool) -> bool {
        playing || self.manual || self.kind.enters_game()
    }

    pub fn prio(&self) -> u8 {
        self.kind.priority()
    }
}

impl PartialEq for QueuedTask {
    fn eq(&self, other: &Self) -> bool {
        self.seq == other.seq
    }
}
impl Eq for QueuedTask {}
impl PartialOrd for QueuedTask {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for QueuedTask {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.prio().cmp(&other.prio()).then(other.seq.cmp(&self.seq))
    }
}

/// Execute a task, with no NPC conversation or fishing result window open before it (and the chat open again if
/// the macro had closed it), and no conversation left open after it.
pub fn run(ctx: &mut Ctx, kind: &TaskKind) -> Step {
    if kind.needs_clear_screen() && ctx.session() == SessionState::InGame {
        allow_failure(dialogue::sweep(ctx))?;
        allow_failure(fishing::clear_screen(ctx))?;
        allow_failure(ui::close_left_menu(ctx))?;
        allow_failure(roulette::close_leftover(ctx))?;
        allow_failure(fischl::close_leftover(ctx))?;
        allow_failure(chat::restore(ctx))?;
    }
    let result = run_kind(ctx, kind);
    if kind.may_start_dialogue() && matches!(result, Ok(()) | Err(Abort::Failed(_))) {
        allow_failure(ctx.critical(|ctx| dialogue::sweep_if_opens(ctx, 1500)))?;
    }
    result
}

/// Something left open that can't be closed is no reason to fail the task (Stop still is).
fn allow_failure<T>(closed: Step<T>) -> Step {
    match closed {
        Err(Abort::Failed(_)) => Ok(()),
        other => other.map(|_| ()),
    }
}

fn run_kind(ctx: &mut Ctx, kind: &TaskKind) -> Step {
    match kind {
        TaskKind::Relaunch { reason } => relaunch::relaunch(ctx, reason),
        TaskKind::PressStart => relaunch::press_start_in_place(ctx),
        TaskKind::LimboExit { biome } => limbo::exit(ctx, biome),
        TaskKind::LimboEnter => limbo::enter(ctx),
        TaskKind::BiomeItems { biome } => items::biome_items(ctx, biome),
        TaskKind::IntervalItem { item, nth } => items::interval_item(ctx, item, *nth),
        TaskKind::UnequipAura => ui::unequip_aura(ctx),
        TaskKind::MerchantVisit { merchant: m, arrived_at } => merchant::visit(ctx, m, *arrived_at),
        TaskKind::Dailies => dailies::claim_dailies(ctx),
        TaskKind::SeasonPass => dailies::claim_season_pass(ctx),
        TaskKind::DailyReward => dailies::claim_daily_reward(ctx),
        TaskKind::QuestBoard => quest_board::run(ctx),
        TaskKind::FishingShop => fishing_shop::visit(ctx),
        TaskKind::Fischl => fischl::visit(ctx),
        TaskKind::StorageUpgrade => storage_upgrade::visit(ctx),
        TaskKind::CloseQuestBoard => {
            ctx.require_in_game()?;
            ctx.focus()?;
            quest_board::close_board(ctx)
        }
        TaskKind::Resonance { biome } => quest_board::resonance(ctx, biome),
        TaskKind::Delivery { quest } => quest_board::delivery(ctx, quest),
        TaskKind::Crafting => crafting::run(ctx),
        TaskKind::CraftDue { jobs } => crafting::run_due(ctx, jobs),
        TaskKind::Workshop => workshop::run(ctx),
        TaskKind::WorkshopDue { jobs } => workshop::run_due(ctx, jobs),
        TaskKind::MemoryMatch => memory_match::play(ctx),
        TaskKind::Roulette => roulette::visit(ctx),
        TaskKind::Eden { appeared_at } => eden::visit(ctx, *appeared_at),
        TaskKind::RedeemCodes { codes } => redeem::run(ctx, codes),
        TaskKind::DailyQuest { quest } => dailies::work(ctx, quest),
        TaskKind::AutoRollCheck | TaskKind::AutoRollOff { .. } => auto_roll::check(ctx),
        TaskKind::AntiAfk => ui::anti_afk(ctx),
        TaskKind::UseItem { item, amount } => {
            ctx.require_in_game()?;
            if ui::use_item(ctx, item, *amount)? {
                Ok(())
            } else {
                fail(format!("{item} was not found in the inventory"))
            }
        }
        TaskKind::AuraStorageShot { special, search, exact } => {
            storage_view::aura_storage(ctx, *special, search, *exact)
        }
        TaskKind::InventoryShot { search, exact } => storage_view::inventory(ctx, search, *exact),
        TaskKind::PlayPath { name } => {
            ctx.require_in_game()?;
            paths::go_to_start(ctx, path_start(name))?;
            paths::play_named(ctx, name)
        }
        TaskKind::RecordPath { name, camera_turn_px, from_above, start } => {
            paths::record(ctx, name, *camera_turn_px, *from_above, *start)
        }
        TaskKind::TestCamera { turn_px } => {
            ctx.require_in_game()?;
            ui::prelude(ctx)?;
            ui::turn_camera(ctx, *turn_px)
        }
        TaskKind::TestPoint { key } => ui::test_point(ctx, key),
        TaskKind::OcrTest { key } => ui::ocr_test(ctx, key),
        TaskKind::ResetCharacter => ui::reset_character(ctx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The README says in which order tasks run.
    #[test]
    fn the_readme_has_the_right_task_order() {
        let readme = include_str!("../../../../README.md").replace("\r\n", "\n");
        let order = readme.split_once("**Task order**").unwrap().1.split_once("When nothing is due").unwrap().0;
        let biome = || "Starfall".to_string();
        let groups: [(&str, &[TaskKind]); 12] = [
            ("relaunch", &[TaskKind::Relaunch { reason: String::new() }]),
            ("Limbo", &[TaskKind::LimboEnter, TaskKind::LimboExit { biome: biome() }]),
            ("Eden", &[TaskKind::Eden { appeared_at: 0 }]),
            ("biome items", &[TaskKind::BiomeItems { biome: biome() }]),
            ("the Grail", &[TaskKind::Resonance { biome: biome() }]),
            ("merchants", &[TaskKind::MerchantVisit { merchant: "Mari".into(), arrived_at: 0 }]),
            ("aura unequip", &[TaskKind::UnequipAura]),
            ("daily login reward", &[TaskKind::DailyReward]),
            ("interval items", &[]),
            ("Auto Roll", &[TaskKind::AutoRollCheck]),
            ("codes", &[]),
            (
                "crafting",
                &[
                    TaskKind::Crafting,
                    TaskKind::QuestBoard,
                    TaskKind::MemoryMatch,
                    TaskKind::Roulette,
                    TaskKind::Fischl,
                    TaskKind::StorageUpgrade,
                ],
            ),
        ];
        let (mut at, mut above) = (0, u8::MAX);
        for (name, kinds) in groups {
            at += order[at..].find(name).unwrap_or_else(|| panic!("{name} isn't in its place in the README"));
            for kind in kinds {
                assert!(kind.priority() < above, "{name}");
            }
            above = kinds.iter().map(TaskKind::priority).min().unwrap_or(above);
        }
    }

    #[test]
    fn storage_screenshots_wait_for_the_running_task() {
        let inventory = TaskKind::InventoryShot { search: String::new(), exact: false };
        let auras = TaskKind::AuraStorageShot { special: false, search: String::new(), exact: false };
        let crafting = TaskKind::CraftDue { jobs: vec![("Rage Potion".into(), 0)] };
        for shot in [&inventory, &auras] {
            for running in [
                &crafting,
                &TaskKind::Crafting,
                &TaskKind::DailyQuest { quest: "Craft Haste Potion I".into() },
                &TaskKind::QuestBoard,
                &TaskKind::Dailies,
            ] {
                assert!(!running.yields_to(shot), "{} stopped for a screenshot", running.label());
                // It's still the next one in line.
                assert!(shot.priority() > running.priority());
            }
            assert!(TaskKind::AntiAfk.yields_to(shot));
        }
        // What can't wait still cuts in.
        assert!(crafting.yields_to(&TaskKind::MerchantVisit { merchant: "Mari".into(), arrived_at: 0 }));
        assert!(crafting.yields_to(&TaskKind::BiomeItems { biome: "Glitched".into() }));
        assert!(crafting.yields_to(&TaskKind::UseItem { item: "Lucky Potion".into(), amount: 1 }));
    }
}
