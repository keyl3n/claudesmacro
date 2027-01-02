use egui::Ui;
use sols_core::automation::{TaskKind, quest_board, redeem};
use sols_core::config::{
    AutoAddState, BiomeItems, CraftJob, IdleActivity, IntervalItemRule, ItemUse, WorkshopJob, WorkshopTab,
};
use sols_core::data::anniversary::Anniversary;
use sols_core::data::biomes;
use sols_core::data::daily_quests::{self, DailyAction};
use sols_core::data::fishing_shop::{self, KINDS_OF_FISH};
use sols_core::data::quests::{self, QuestAction};
use sols_core::data::recipes::STELLA_CRAFTABLES;
use sols_core::data::workshop;
use sols_core::engine::SharedState;
use sols_core::roblox::links;

use crate::app::App;
use crate::tutorial::{self, Spot};
use crate::widgets::{biome_checklist, csv_editor, drag_list, help, item_field, ping_editor, section_title};

pub fn general(app: &mut App, ui: &mut Ui) {
    let g = &mut app.draft.general;
    let top = tutorial::top(ui);
    section_title(ui, "Private server");
    ui.add(
        egui::TextEdit::singleline(&mut g.private_server_link)
            .desired_width(f32::INFINITY)
            .hint_text("https://www.roblox.com/share?code=...&type=Server or ...?privateServerLinkCode=..."),
    );
    match links::parse_link(&g.private_server_link) {
        Some(l) => help(
            ui,
            &format!("Recognized {:?} link (place {}). Used for relaunching and in webhooks.", l.kind, l.place_id),
        ),
        None if g.private_server_link.trim().is_empty() => {
            help(ui, "Needed for auto-relaunch and for join links in webhooks.")
        }
        None => help(ui, "Not recognized as a private server link."),
    }
    ui.checkbox(
        &mut g.launch_roblox_on_start,
        "Launch Roblox into the private server when the macro starts and Roblox is closed",
    );
    tutorial::mark(ui, Spot::ServerLink, top);

    let top = tutorial::top(ui);
    section_title(ui, "Idle activity");
    ui.horizontal(|ui| {
        ui.radio_value(&mut g.idle_activity, IdleActivity::None, "Stay put (anti-AFK)");
        ui.radio_value(&mut g.idle_activity, IdleActivity::Fishing, "Fishing");
        ui.radio_value(&mut g.idle_activity, IdleActivity::Limbo, "Limbo");
    });
    help(ui, "What the macro does between tasks. Fishing and Limbo are configured on their own pages.");
    tutorial::mark(ui, Spot::Idle, top);

    let top = tutorial::top(ui);
    section_title(ui, "Behaviour");
    ui.checkbox(&mut g.vip, "I own VIP (walk speed for recorded paths)");
    ui.checkbox(&mut g.unequip_before_paths, "Unequip my aura before walking any path");
    ui.horizontal(|ui| {
        ui.checkbox(&mut g.pause_while_user_active, "Wait until I stop using the mouse/keyboard for");
        ui.add(egui::DragValue::new(&mut g.user_idle_secs).range(0.5..=30.0).speed(0.1));
        ui.label("s before clicking");
    });
    ui.horizontal(|ui| {
        ui.label("Extra delay after each click");
        ui.add(egui::DragValue::new(&mut g.click_delay_ms).range(0..=2000));
        ui.label("ms");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut g.anti_afk.enabled, "Anti-AFK: press");
        ui.add(egui::TextEdit::singleline(&mut g.anti_afk.key).desired_width(60.0));
        ui.label("every");
        ui.add(egui::DragValue::new(&mut g.anti_afk.interval_s).range(30..=1100));
        ui.label("s when nothing else ran");
    });
    tutorial::mark(ui, Spot::Behaviour, top);

    let top = tutorial::top(ui);
    section_title(ui, "Hotkeys");
    let h = &mut app.draft.hotkeys;
    egui::Grid::new("hotkeys").num_columns(2).show(ui, |ui| {
        for (label, v) in [
            ("Start / resume", &mut h.start),
            ("Pause / resume", &mut h.pause),
            ("Stop", &mut h.stop),
            ("Calibration pick", &mut h.pick),
            ("Stop path recording", &mut h.record_stop),
        ] {
            ui.label(label);
            ui.add(egui::TextEdit::singleline(v).desired_width(60.0));
            ui.end_row();
        }
    });
    help(ui, "Use keys the game does not need (F1-F12).");
    tutorial::mark(ui, Spot::Hotkeys, top);

    section_title(ui, "Updates");
    ui.checkbox(&mut app.draft.general.check_updates, "Check for updates on startup");
    help(
        ui,
        "Asks GitHub for a newer version and shows what's new. Nothing is installed unless you say so. You can also \
         check at any time from the menu in the top left corner.",
    );

    section_title(ui, "Data");
    ui.horizontal(|ui| {
        let dir = sols_core::util::data_dir();
        ui.label(dir.display().to_string());
        if ui.button("Open folder").clicked() {
            sols_core::platform::open_folder(&dir);
        }
    });
    let g = &mut app.draft.general;
    ui.horizontal(|ui| {
        ui.label("Keep the newest");
        ui.add(egui::DragValue::new(&mut g.keep_screenshots).range(0..=10_000));
        ui.label("screenshots of problems and");
        ui.add(egui::DragValue::new(&mut g.keep_reels).range(0..=1_000));
        ui.label("recordings of lost fish");
    });
    help(
        ui,
        "They're in the logs folder, and older ones are deleted once a day. 0 keeps all of them. To keep a single one, \
         move it to another folder.",
    );
}

pub fn items(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.items;
    let top = tutorial::top(ui);
    section_title(ui, "Use items when a biome starts");
    help(
        ui,
        "Add a biome, then choose the items to use when it starts (Edit items). In Limbo mode they're used right \
         after leaving Limbo.",
    );
    let mut remove = None;
    if c.biome_items.is_empty() {
        ui.weak("No biomes added yet.");
    } else {
        egui::Grid::new("biome_items").num_columns(4).striped(true).show(ui, |ui| {
            ui.weak("On");
            ui.weak("Biome");
            ui.weak("Items, in order");
            ui.weak("");
            ui.end_row();
            for (i, s) in c.biome_items.iter_mut().enumerate() {
                ui.checkbox(&mut s.enabled, "");
                ui.label(&s.biome);
                let used: Vec<String> = s
                    .items
                    .iter()
                    .filter(|it| it.enabled && !it.item.trim().is_empty())
                    .map(|it| format!("{}x {}", it.amount, it.item.trim()))
                    .collect();
                if used.is_empty() {
                    ui.weak("no items yet");
                } else {
                    let text = used.join(", ");
                    ui.scope(|ui| {
                        ui.set_max_width(420.0);
                        ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text);
                    });
                }
                ui.horizontal(|ui| {
                    if ui.small_button("Edit items").clicked() {
                        app.biome_window = Some(s.biome.clone());
                        app.biome_window_in = app.here;
                    }
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
                ui.end_row();
            }
        });
    }
    if let Some(i) = remove {
        let gone = c.biome_items.remove(i);
        if app.biome_window.as_deref() == Some(gone.biome.as_str()) {
            app.biome_window = None;
        }
    }
    // Each biome once: the list only offers biomes that aren't added yet.
    let free: Vec<&str> = biomes::all_names()
        .into_iter()
        .filter(|n| !c.biome_items.iter().any(|s| biomes::same_biome(&s.biome, n)))
        .collect();
    if !free.contains(&app.new_biome.as_str()) {
        app.new_biome = free.first().map(|s| s.to_string()).unwrap_or_default();
    }
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!free.is_empty(), |ui| {
            egui::ComboBox::from_id_salt("new_biome_items").width(150.0).selected_text(app.new_biome.as_str()).show_ui(
                ui,
                |ui| {
                    for name in &free {
                        ui.selectable_value(&mut app.new_biome, name.to_string(), *name);
                    }
                },
            );
            if ui.button("Add biome").clicked() && !app.new_biome.is_empty() {
                c.biome_items.push(BiomeItems {
                    biome: app.new_biome.clone(),
                    items: vec![ItemUse::default()],
                    ..BiomeItems::default()
                });
                app.biome_window = Some(app.new_biome.clone());
                app.biome_window_in = app.here;
            }
        });
        if free.is_empty() {
            ui.weak("Every biome is in the list.");
        }
    });
    tutorial::mark(ui, Spot::BiomeItems, top);

    let top = tutorial::top(ui);
    section_title(ui, "Use items on an interval");
    help(ui, "Drag the dots on the left to change the order.");
    let mut remove = None;
    if c.interval_rules.is_empty() {
        ui.weak("No interval items yet.");
    }
    drag_list(ui, "interval_items", &mut c.interval_rules, |ui, i, r| {
        ui.checkbox(&mut r.enabled, "");
        item_field(ui, &mut r.item, 180.0);
        ui.label("x");
        ui.add(egui::DragValue::new(&mut r.amount).range(1..=10000));
        ui.label("every");
        ui.add(egui::DragValue::new(&mut r.every_min).range(0.5..=1440.0).speed(0.5));
        ui.label("min, only in");
        csv_editor(ui, ("interval_biomes", i), &mut r.only_in_biomes, "any biome", 140.0);
        if ui.small_button("Remove").clicked() {
            remove = Some(i);
        }
    });
    if let Some(i) = remove {
        c.interval_rules.remove(i);
    }
    ui.horizontal(|ui| {
        if ui.button("Add interval rule").clicked() {
            c.interval_rules.push(IntervalItemRule::default());
        }
        if ui.button("Add Strange Controller (21 min)").clicked() {
            c.interval_rules.push(IntervalItemRule {
                item: "Strange Controller".into(),
                every_min: 21.0,
                ..Default::default()
            });
        }
        if ui.button("Add Biome Randomizer (36 min)").clicked() {
            c.interval_rules.push(IntervalItemRule {
                item: "Biome Randomizer".into(),
                every_min: 36.0,
                ..Default::default()
            });
        }
    });
    ui.add_space(6.0);
    ui.checkbox(&mut c.verify_with_ocr, "Check the first inventory slot with OCR before pressing Use");
    tutorial::mark(ui, Spot::TimedItems, top);

    let top = tutorial::top(ui);
    anniversary(app, ui);
    tutorial::mark(ui, Spot::Anniversary, top);

    let top = tutorial::top(ui);
    section_title(ui, "Test");
    ui.horizontal(|ui| {
        item_field(ui, &mut app.test_item, 200.0);
        ui.add(egui::DragValue::new(&mut app.test_amount).range(1..=1000));
        if ui.button("Use now").clicked() {
            app.engine.run_now(TaskKind::UseItem { item: app.test_item.clone(), amount: app.test_amount });
        }
    });
    tutorial::mark(ui, Spot::TestItem, top);

    let top = tutorial::top(ui);
    grail(app, ui);
    tutorial::mark(ui, Spot::Grail, top);
    let top = tutorial::top(ui);
    codes(app, ui);
    tutorial::mark(ui, Spot::Codes, top);
}

/// Items page: the potions that are all named "???".
fn anniversary(app: &mut App, ui: &mut Ui) {
    section_title(ui, "??? potions");
    ui.colored_label(
        ui.visuals().warn_fg_color,
        "The macro isn't always accurate and may use one of your ??? potions by accident. It checks the description of \
         every item before it presses Use, but a misread text or a wrong click is still possible.",
    );
    egui::Grid::new("anniversary_potions").num_columns(3).striped(true).show(ui, |ui| {
        for (potion, effect) in [
            (Anniversary::Third, "x2 total luck for 24 hours"),
            (Anniversary::First, "x2 final luck for a week, but not during some events"),
        ] {
            ui.label(potion.name());
            ui.weak(effect);
            let rules = &mut app.draft.items.interval_rules;
            let listed = rules.iter().any(|r| Anniversary::from_name(&r.item) == Some(potion));
            let add = ui.add_enabled(!listed, egui::Button::new("Keep active").small());
            if add.on_hover_text("Adds a timer that uses the next one when the last one is over").clicked() {
                rules.push(IntervalItemRule { item: potion.name().into(), ..Default::default() });
            }
            ui.end_row();
        }
    });
    help(
        ui,
        "You can also choose them by these names like any other item, for example to use one when a rare biome starts. \
         Only one of them works at a time, so the macro doesn't use another one until the last one it used is over. \
         The white one (2nd Anniversary) doesn't do anything anymore and is never used.",
    );
}

/// Items page: offering biome items at the Grail of Resonance.
fn grail(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.grail;
    section_title(ui, "Grail of Resonance");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Offer an item when its biome starts, at most every");
        ui.add(egui::DragValue::new(&mut c.every_min).range(0..=1440));
        ui.label("min");
        if ui.button("Offer now").on_hover_text("Offers the item of the biome that is active now").clicked() {
            app.engine.run_now(TaskKind::Resonance { biome: String::new() });
        }
    });
    egui::Grid::new("grail_items").num_columns(2).striped(true).show(ui, |ui| {
        for &(biome, item) in quests::GRAIL_ITEMS {
            let mut on = c.biomes.iter().any(|b| biomes::same_biome(b, biome));
            if ui.checkbox(&mut on, item).changed() {
                c.biomes.retain(|b| !biomes::same_biome(b, biome));
                if on {
                    c.biomes.push(biome.to_string());
                }
            }
            ui.weak(format!("during {biome}"));
            ui.end_row();
        }
    });
    help(
        ui,
        "Walks to the Grail with the 'grail' path and offers one. It uses the item up. The walk takes about two and a \
         half minutes; press Play on the Paths page once and check that it ends at the Grail. Windy, Snowy and Rainy \
         are often over before the character is there. The macro then stops the walk and keeps the item.",
    );
}

/// Items page: the box for codes.
fn codes(app: &mut App, ui: &mut Ui) {
    section_title(ui, "Redeem codes");
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.codes).desired_width(300.0).hint_text("One code, or several"));
        let codes = redeem::parse_codes(&app.codes);
        if ui.add_enabled(!codes.is_empty(), egui::Button::new("Redeem")).clicked() {
            app.engine.run_now(TaskKind::RedeemCodes { codes });
        }
    });
    help(
        ui,
        "Types them into the game's own Redeem Code window (Menu > Settings > Miscellaneous). What the game answers is \
         shown at the bottom of this window and in the log.",
    );
}

/// The "<biome>: items" window opened from the Items page. It stays open on every page of the window
/// it was opened in.
pub fn biome_items_window(app: &mut App, ctx: &egui::Context) {
    if app.biome_window_in != app.here {
        return;
    }
    let Some(name) = app.biome_window.clone() else { return };
    let Some(set) = app.draft.items.biome_items.iter_mut().find(|s| s.biome == name) else {
        // Removed, or the settings were reverted.
        app.biome_window = None;
        return;
    };
    let mut open = true;
    let mut done = false;
    egui::Window::new(format!("{name}: items"))
        .id(egui::Id::unique("biome_items_window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().center() - egui::vec2(260.0, 160.0))
        .show(ctx, |ui| {
            ui.checkbox(&mut set.enabled, format!("Use these items when {name} starts"));
            help(ui, "Used from top to bottom. Drag the dots on the left to change the order.");
            ui.add_space(4.0);
            let mut remove = None;
            if set.items.is_empty() {
                ui.weak("No items yet.");
            }
            drag_list(ui, ("biome_items", &name), &mut set.items, |ui, i, it| {
                ui.checkbox(&mut it.enabled, "");
                item_field(ui, &mut it.item, 220.0);
                ui.label("x");
                ui.add(egui::DragValue::new(&mut it.amount).range(1..=10000));
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            if let Some(i) = remove {
                set.items.remove(i);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Add item").clicked() {
                    set.items.push(ItemUse::default());
                }
                if ui.button("Done").clicked() {
                    done = true;
                }
            });
            help(ui, "Changes are saved with Save settings, like the rest of the page.");
        });
    if !open || done {
        app.biome_window = None;
    }
}

pub fn limbo(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.limbo;
    let top = tutorial::top(ui);
    section_title(ui, "Limbo mode");
    help(
        ui,
        "Select Limbo as the idle activity on the General page. The macro enters Limbo with the Portable Crack, \
         leaves by resetting the character when one of the biomes below starts, and goes back after it ends.",
    );
    ui.strong("Leave Limbo for these biomes");
    biome_checklist(ui, &mut c.exit_biomes);
    ui.checkbox(&mut c.run_biome_items_on_exit, "Use that biome's item rules after leaving");
    ui.horizontal(|ui| {
        ui.label("Re-enter Limbo");
        ui.add(egui::DragValue::new(&mut c.reenter_delay_s).range(0..=600));
        ui.label("s after the biome ends");
    });
    if ui.button("Enter Limbo now").clicked() {
        app.engine.run_now(TaskKind::LimboEnter);
    }
    tutorial::mark(ui, Spot::Limbo, top);
    let top = tutorial::top(ui);
    eden(app, ui);
    tutorial::mark(ui, Spot::Eden, top);
}

/// Limbo page: Eden.
fn eden(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.limbo.eden;
    section_title(ui, "Eden");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Post to the webhook when Eden appears");
        ping_editor(ui, "eden_ping", &mut c.ping);
        ui.checkbox(&mut c.screenshot, "with a picture of the chat");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.sign_contract, "Walk to Eden and pick the contract");
        if ui.button("Walk to Eden").on_hover_text("Only the walk, to see where it ends").clicked() {
            app.engine.run_now(TaskKind::Eden { appeared_at: 0 });
        }
    });
    help(
        ui,
        "Only players in Limbo get the chat message about Eden, so this works while the macro waits there. The chat has \
         to be open. Eden is very rare and stays for 30 minutes.",
    );
    help(
        ui,
        "The contract uses up rare items, so only tick it if you want that. When the character falls off on the way, the \
         macro starts over. It has never met Eden yet: it posts what Eden offered and what it picked, \
         with a screenshot, so check on it when you get the message.",
    );
}

pub fn fishing(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.fishing;
    let top = tutorial::top(ui);
    section_title(ui, "Fishing");
    help(
        ui,
        "Select Fishing as the idle activity on the General page. Calibrate the Fishing points first, and record or \
         check the fishing paths: the 'fishing_spot' walk has to end where the Fishing dialog with its Fish button \
         shows up. The macro checks for that dialog before every cast and says so in the log when it's missing.",
    );
    ui.checkbox(&mut c.walk_to_spot, "Walk to the spot with the 'fishing_spot' path (otherwise fish where I stand)");
    ui.checkbox(&mut c.sell_enabled, "Sell fish at Captain Flarg");
    ui.horizontal(|ui| {
        ui.label("Sell after");
        ui.add(egui::DragValue::new(&mut c.casts_before_sell).range(1..=500));
        ui.label("catches");
    });
    ui.horizontal(|ui| {
        ui.label("Select the first fish and click Sell All up to");
        ui.add(egui::DragValue::new(&mut c.sell_all_rounds).range(1..=500));
        ui.label("times per visit");
    });
    help(
        ui,
        &format!(
            "Sell All sells every fish of one kind, and there are {KINDS_OF_FISH} kinds. The macro stops earlier when \
             your Fish Points don't go up anymore."
        ),
    );
    egui::Grid::new("fishing_timing").num_columns(2).show(ui, |ui| {
        ui.label("Time between reel clicks (ms)")
            .on_hover_text("Shortest gap between two clicks. The macro also waits until the screen shows a click lifting the tip before it clicks again.");
        ui.add(egui::DragValue::new(&mut c.reel_click_gap_ms).range(20..=500));
        ui.end_row();
        ui.label("Stop reeling after (s)")
            .on_hover_text("Safety limit; reeling normally stops when the minigame closes.");
        ui.add(egui::DragValue::new(&mut c.reel_max_s).range(5.0..=60.0).speed(0.1));
        ui.end_row();
        ui.label("Recast if no bite after (s)");
        ui.add(egui::DragValue::new(&mut c.bite_timeout_s).range(5..=300));
        ui.end_row();
        ui.label("Walk back to the spot if no bite after (s)");
        ui.add(egui::DragValue::new(&mut c.pathing_failsafe_s).range(10..=600));
        ui.end_row();
    });
    tutorial::mark(ui, Spot::Fishing, top);
    let top = tutorial::top(ui);
    buy_from_flarg(app, ui);
    tutorial::mark(ui, Spot::FishingShop, top);
}

/// Fishing page: what to buy with Fish Points every day.
fn buy_from_flarg(app: &mut App, ui: &mut Ui) {
    let has_link = !app.draft.general.private_server_link.trim().is_empty();
    let c = &mut app.draft.fishing.auto_buy;
    section_title(ui, "Buy from Captain Flarg");
    ui.checkbox(&mut c.enabled, "Buy the items ticked below every day");
    help(
        ui,
        "Walks to Captain Flarg after the daily reset, 00:00 UTC (7 pm EST, 8 pm EDT), and about 5 minutes after the \
         macro starts if something is still missing that day. If it sells fish for you (see above), it sells what you \
         caught so far first, so those points can be spent too. Also buys right after every other sale. Items with a \
         daily stock come first: if your Fish Points don't reach for one, the macro saves up and buys nothing else \
         until then. Each item's name, price and total are read before buying, and an item whose price doesn't match this \
         list is skipped. It works with any idle activity. Uses the 'fishing_sell' path and the Shop and Confirm \
         Purchase entries in the Fishing calibration group (the 1920x1080 windowed preset has them).",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.webhook_summary, "Post what was bought to the webhook");
        ui.checkbox(&mut c.screenshot, "with a screenshot of the shop");
    });
    ui.checkbox(&mut c.rejoin_when_stuck, "Rejoin when his buy button stops working");
    if c.rejoin_when_stuck && !has_link {
        ui.colored_label(ui.visuals().warn_fg_color, "This needs your private server link (General page).");
    }
    help(
        ui,
        "The game has a bug: after one click on something you can't afford, also by hand, his buy button ignores every \
         click until you rejoin. With this on, the macro then relaunches Roblox into your private server and buys the \
         rest, at most twice a day. Otherwise it buys nothing from him until Roblox has joined a server again.",
    );
    ui.horizontal(|ui| {
        if ui.button("Buy now").clicked() {
            app.engine.run_now(TaskKind::FishingShop);
        }
        ui.weak("buys what's still missing today (uses the saved settings)");
    });
    egui::Grid::new("fishing_shop_items").num_columns(4).striped(true).show(ui, |ui| {
        ui.weak("Buy");
        ui.weak("How many per day");
        ui.weak("Price each");
        ui.weak("Daily stock");
        ui.end_row();
        for item in fishing_shop::ITEMS {
            let r = c.items.entry(item.name.to_string()).or_default();
            ui.checkbox(&mut r.buy, item.name);
            ui.add(egui::DragValue::new(&mut r.per_day).range(1..=item.max_per_day()));
            ui.label(fishing_shop::points(item.price));
            match item.daily_stock {
                Some(n) => ui.label(n.to_string()),
                None => ui.weak("no limit"),
            };
            ui.end_row();
        }
    });
}

pub fn quests(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let top = tutorial::top(ui);
    section_title(ui, "Daily quests");
    {
        let d = &mut app.draft.dailies;
        ui.horizontal(|ui| {
            ui.checkbox(&mut d.enabled, "Claim daily quests every");
            ui.add(egui::DragValue::new(&mut d.every_min).range(1.0..=1440.0));
            ui.label("min");
            ui.checkbox(&mut d.screenshot, "send a screenshot");
            if ui.button("Run now").clicked() {
                app.engine.run_now(TaskKind::Dailies);
            }
        });
        ui.checkbox(&mut d.do_quests, "Do the quests too (use potions, craft at Stella, catch fish)");
        ui.horizontal(|ui| {
            ui.label("Use at most");
            ui.add(egui::DragValue::new(&mut d.free_rerolls).range(0..=3));
            ui.label("rerolls per day");
            ui.weak("(only ones the game shows as available; never paid with Robux)");
        });
        help(
            ui,
            "Calibrate the 'Daily quest N text (OCR)' regions and the Reroll button + its text region (Quests \
             group). Do: passive quests (rolls, playtime, biomes, auras, collecting with auto-collect) finish \
             through normal play; Use / Craft / Catch / Obby quests get a helper task (Craft needs the \
             'stella_cauldron' path, Catch the 'fishing_spot' path unless fishing is the idle activity, Obby the \
             optional 'obby' path). Reroll: only with a free reroll; when the button says 'Buy Reroll' the quest is \
             left undone. The macro never pays Robux, and closes any purchase prompt before clicking anything \
             else. Skip: leaves it alone.",
        );
        egui::Grid::new("daily_types").num_columns(2).striped(true).show(ui, |ui| {
            ui.weak("Quest type");
            ui.weak("Action");
            ui.end_row();
            for t in daily_quests::DAILY_TYPES {
                ui.label(t.label);
                if t.id == "bonus" {
                    ui.weak("finishes on its own");
                } else {
                    let a = d.actions.entry(t.id.to_string()).or_insert(t.default_action);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(t.doable, |ui| ui.radio_value(a, DailyAction::Do, "Do"))
                            .response
                            .on_disabled_hover_text("The macro can't do this one");
                        ui.radio_value(a, DailyAction::Reroll, "Reroll");
                        ui.radio_value(a, DailyAction::Skip, "Skip");
                    });
                }
                ui.end_row();
            }
        });
        if !st.daily_quests.is_empty() {
            ui.label("Today's quests:");
            for q in &st.daily_quests {
                ui.label(format!("  {}: {}", q.text, q.plan));
            }
        }
    }
    tutorial::mark(ui, Spot::Dailies, top);
    let top = tutorial::top(ui);
    section_title(ui, "Season pass");
    {
        let s = &mut app.draft.season_pass;
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.enabled, "Claim All every");
            ui.add(egui::DragValue::new(&mut s.every_min).range(1.0..=1440.0));
            ui.label("min");
            ui.checkbox(&mut s.screenshot, "send a screenshot");
            if ui.button("Run now").clicked() {
                app.engine.run_now(TaskKind::SeasonPass);
            }
        });
        help(ui, "Uses the Season Pass entries on the Calibration page.");
    }
    tutorial::mark(ui, Spot::SeasonPass, top);
    let top = tutorial::top(ui);
    section_title(ui, "Daily login reward");
    {
        let d = &mut app.draft.daily_reward;
        ui.horizontal(|ui| {
            ui.checkbox(&mut d.enabled, "Claim and close the Daily Rewards window");
            ui.checkbox(&mut d.screenshot, "send a screenshot");
            if ui.button("Run now").clicked() {
                app.engine.run_now(TaskKind::DailyReward);
            }
        });
        help(
            ui,
            "The game opens the Daily Rewards window at the daily reset, 00:00 UTC (7 pm EST, 8 pm EDT). The \
             macro looks for it 20 s, 2 min and 5 min after the reset, and 20 s after it starts or rejoins, and \
             claims and closes it when it's there. Uses the three Daily Rewards entries in the Season Pass \
             calibration group.",
        );
    }
    tutorial::mark(ui, Spot::LoginReward, top);
    let top = tutorial::top(ui);
    section_title(ui, "Quest board");
    {
        let no_jester = quest_board::jester_blocker(&app.draft.merchants, &app.engine.config().calibration);
        let q = &mut app.draft.quest_board;
        ui.horizontal(|ui| {
            ui.checkbox(&mut q.enabled, "Visit the quest board every");
            ui.add(egui::DragValue::new(&mut q.every_min).range(5.0..=1440.0));
            ui.label("min");
            if ui.button("Run now").clicked() {
                app.engine.run_now(TaskKind::QuestBoard);
            }
            if ui
                .button("Close board")
                .on_hover_text("Click the Quest Board's close button (if it got stuck open)")
                .clicked()
            {
                app.engine.run_now(TaskKind::CloseQuestBoard);
            }
        });
        help(
            ui,
            "Needs the 'quest_board' path and the Quest Board calibration, including its Close button (the board is \
             closed after every visit, and before the next reset if a visit was stopped halfway). Accepted quests are completed by normal play \
             (hunts, breakthroughs, meditation), by fishing, or by the Grail/NPC helpers when their paths exist. \
             \"Finding a person\" is finished by the next visit to Jester, and dismissed if the macro doesn't visit him. \
             Of the others, only quest types set to Dismiss are dismissed. The game allows 3 quests at once, so once 3 are accepted \
             the rest stay on the board until a slot frees up. Quests that cannot be completed with your setup yet (or \
             whose tier is not allowed) are also left on the board for a later visit. Accepted quests that are still \
             not completed after 24 hours are dismissed.",
        );
        egui::Grid::new("quest_types").num_columns(3).striped(true).show(ui, |ui| {
            ui.weak("Quest type");
            ui.weak("Action");
            ui.weak("Allowed tiers (empty = all)");
            ui.end_row();
            for t in quests::QUEST_TYPES {
                ui.label(t.label);
                if t.id == "player_hunt" {
                    ui.weak("always dismissed");
                } else {
                    let a = q.actions.entry(t.id.to_string()).or_insert(t.default_action);
                    ui.horizontal(|ui| {
                        ui.radio_value(a, QuestAction::Accept, "Accept");
                        ui.radio_value(a, QuestAction::Dismiss, "Dismiss");
                    });
                }
                let tiers = q.allowed_tiers.entry(t.id.to_string()).or_default();
                csv_editor(ui, ("quest_tiers", t.id), tiers, "I, II, ...", 120.0);
                ui.end_row();
            }
        });
        if let Some(why) = no_jester
            && q.actions.get("find_jester") == Some(&QuestAction::Accept)
        {
            ui.weak(format!("\"Finding a person\" is dismissed for now: {why}."));
        }
        if !st.active_quests.is_empty() {
            ui.label(format!(
                "Accepted ({}/3): {}",
                st.active_quests.len(),
                st.active_quests.iter().map(|q| q.name.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    tutorial::mark(ui, Spot::QuestBoard, top);
    let top = tutorial::top(ui);
    section_title(ui, "Auto Roll guard");
    {
        let a = &mut app.draft.auto_roll;
        ui.horizontal(|ui| {
            ui.checkbox(&mut a.enabled, "Keep Auto Roll on; check every");
            ui.add(egui::DragValue::new(&mut a.check_every_min).range(1.0..=120.0));
            ui.label("min and after every rejoin");
            if ui.button("Run now").clicked() {
                app.engine.run_now(TaskKind::AutoRollCheck);
            }
        });
        ui.label("Turn Auto Roll OFF during:");
        biome_checklist(ui, &mut a.off_in_biomes);
    }
    tutorial::mark(ui, Spot::AutoRoll, top);
}

pub fn crafting(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.crafting;
    let top = tutorial::top(ui);
    section_title(ui, "Stella's cauldron");
    help(
        ui,
        "Record the walk to Stella's cauldron on the Paths page first. The places are in the Crafting group on the \
         Calibration page.",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Craft on a schedule");
        if ui.button("Run now").on_hover_text("Craft every ticked job now").clicked() {
            app.engine.run_now(TaskKind::Crafting);
        }
    });
    help(
        ui,
        "Each craft has its own interval. Crafts that are due at the same time are done in one trip to the \
         cauldron; the first trip is 4 minutes after the macro starts.",
    );
    ui.horizontal(|ui| {
        ui.label("Auto Add button:");
        ui.radio_value(&mut c.auto_state, AutoAddState::Off, "Off");
        ui.radio_value(&mut c.auto_state, AutoAddState::On, "On (auto add)");
        ui.radio_value(&mut c.auto_state, AutoAddState::OnCraft, "On + auto craft");
    });
    ui.horizontal(|ui| {
        ui.label("Wait after Add");
        ui.add(egui::DragValue::new(&mut c.add_wait_s).range(0.3..=10.0).speed(0.1));
        ui.label("s, after Craft");
        ui.add(egui::DragValue::new(&mut c.craft_wait_s).range(1.0..=30.0).speed(0.1));
        ui.label("s");
    });
    let mut remove = None;
    egui::Grid::new("craft_jobs").num_columns(5).striped(true).show(ui, |ui| {
        ui.weak("On");
        ui.weak("Potion / lantern");
        ui.weak("Add+Craft cycles");
        ui.weak("Every (min)");
        ui.weak("");
        ui.end_row();
        for (i, j) in c.jobs.iter_mut().enumerate() {
            ui.checkbox(&mut j.enabled, "");
            egui::ComboBox::from_id_salt(("craft", i)).width(200.0).selected_text(j.potion.as_str()).show_ui(
                ui,
                |ui| {
                    for p in STELLA_CRAFTABLES {
                        ui.selectable_value(&mut j.potion, p.to_string(), *p);
                    }
                },
            );
            ui.add(egui::DragValue::new(&mut j.cycles).range(1..=500));
            ui.add(egui::DragValue::new(&mut j.every_min).range(5.0..=1440.0));
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        c.jobs.remove(i);
    }
    if ui.button("Add craft").clicked() {
        c.jobs.push(CraftJob::default());
    }
    tutorial::mark(ui, Spot::Crafting, top);
    let top = tutorial::top(ui);
    jakes_workshop(app, ui);
    tutorial::mark(ui, Spot::Workshop, top);
}

/// Crafting page: gear, auras and items at Jake's Workshop.
fn jakes_workshop(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.workshop;
    section_title(ui, "Jake's Workshop");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Add materials on a schedule");
        if ui.button("Run now").on_hover_text("Work on every ticked recipe now").clicked() {
            app.engine.run_now(TaskKind::Workshop);
        }
    });
    ui.colored_label(
        ui.visuals().warn_fg_color,
        "Add Everything puts in every material you have for the recipe, auras included, and you can't take them back.",
    );
    help(
        ui,
        "Needs the 'jake' path, which has to end next to Jake. Recipes that are due at the same time share one trip. \
         Craft only works once everything is in. A recipe that is crafted is switched off here. The waits after Add \
         and Craft are the ones set for the cauldron above.",
    );
    let mut remove = None;
    egui::Grid::new("workshop_jobs").num_columns(6).striped(true).show(ui, |ui| {
        ui.weak("On");
        ui.weak("Tab");
        ui.weak("Recipe");
        ui.weak("Press Craft");
        ui.weak("Every (min)");
        ui.weak("");
        ui.end_row();
        for (i, j) in c.jobs.iter_mut().enumerate() {
            ui.checkbox(&mut j.enabled, "");
            let tab = j.tab;
            egui::ComboBox::from_id_salt(("workshop_tab", i)).width(60.0).selected_text(format!("{tab:?}")).show_ui(
                ui,
                |ui| {
                    for t in [WorkshopTab::Gear, WorkshopTab::Aura, WorkshopTab::Item] {
                        ui.selectable_value(&mut j.tab, t, format!("{t:?}"));
                    }
                },
            );
            if j.tab != tab {
                j.recipe.clear();
            }
            let shown = if j.recipe.is_empty() { "Choose a recipe" } else { j.recipe.as_str() };
            egui::ComboBox::from_id_salt(("workshop_recipe", i)).width(220.0).selected_text(shown).show_ui(ui, |ui| {
                for r in workshop::recipes(j.tab) {
                    ui.selectable_value(&mut j.recipe, r.to_string(), *r);
                }
            });
            ui.checkbox(&mut j.craft, "");
            ui.add(egui::DragValue::new(&mut j.every_min).range(5.0..=1440.0));
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        c.jobs.remove(i);
    }
    if ui.button("Add recipe").clicked() {
        c.jobs.push(WorkshopJob::default());
    }
}

pub fn relaunch(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let c = &mut app.draft.relaunch;
    let top = tutorial::top(ui);
    section_title(ui, "Auto-relaunch");
    help(
        ui,
        "Relaunches into the private server (General page) when Roblox closes, when a disconnect is not recovered in \
         time, or when Roblox stays outside the game or in the main menu. Teleport-related log lines (reason 285) are ignored.",
    );
    ui.checkbox(&mut c.enabled, "Relaunch Roblox automatically");
    egui::Grid::new("relaunch").num_columns(2).show(ui, |ui| {
        ui.label("Wait for the client to rejoin by itself (s)");
        ui.add(egui::DragValue::new(&mut c.recovery_window_s).range(30..=900));
        ui.end_row();
        ui.label("Press Start if stuck in the main menu for (s)");
        ui.add(egui::DragValue::new(&mut c.menu_stuck_s).range(25..=600));
        ui.end_row();
        ui.label("Wait for the game to auto-start (s)");
        ui.add(egui::DragValue::new(&mut c.start_wait_s).range(0..=120));
        ui.end_row();
        ui.label("Give up getting into the game after (s)");
        ui.add(egui::DragValue::new(&mut c.start_timeout_s).range(60..=900));
        ui.end_row();
        ui.label("Wait for Roblox to start (s)");
        ui.add(egui::DragValue::new(&mut c.process_timeout_s).range(20..=300));
        ui.end_row();
        ui.label("Wait before trying a failed relaunch again (s)");
        ui.add(egui::DragValue::new(&mut c.cooldown_s).range(10..=900))
            .on_hover_text("After each further failure in a row it waits longer, up to 15 minutes.");
        ui.end_row();
    });
    if ui.button("Relaunch now").clicked() {
        app.engine.run_now(TaskKind::Relaunch { reason: "requested from the GUI".into() });
    }
    tutorial::mark(ui, Spot::Relaunch, top);
    if !st.fflag_warnings.is_empty() {
        section_title(ui, "FFlag warnings");
        for w in &st.fflag_warnings {
            ui.label(w);
        }
    }
}
