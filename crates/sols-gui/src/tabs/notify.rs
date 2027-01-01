use egui::Ui;
use sols_core::automation::TaskKind;
use sols_core::config::{MerchantSource, PayWith};
use sols_core::data::{auras, biomes, fischl as fischl_shop, merchants};
use sols_core::engine::SharedState;
use sols_core::platform::keys::KeyCombo;
use sols_core::util::fmt_rarity;

use crate::app::App;
use crate::tutorial::{self, Spot};
use crate::widgets::{
    DRAG_HANDLE_WIDTH, biome_checklist, cell, csv_editor, drag_list, help, ping_editor, section_title,
};

/// The slash commands on the Discord bot page, in the order the bot registers them.
const BOT_COMMANDS: &[(&str, &str)] = &[
    ("/status", "What the macro is doing, optionally with a screenshot"),
    ("/start  /pause  /stop", "Same as the Start, Pause and Stop buttons"),
    ("/run", "Any Run now action. The reply updates when it finishes"),
    ("/use-item", "Use an item from the inventory"),
    ("/redeem", "Redeem codes. The reply says what the game answered"),
    ("/aura-storage", "A screenshot of your Aura Storage: the Regular or Special tab, optionally with a search"),
    ("/inventory", "A screenshot of your item inventory, optionally with a search"),
    ("/stats", "Session or lifetime stats"),
    ("/screenshot", "A screenshot of the Roblox window"),
    ("/logs", "The latest lines of the Logs page"),
    ("/settings view", "The settings of one page"),
    ("/settings set", "Change one setting (saved right away), except the bot's own settings and calibration"),
];

pub fn webhook(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.webhook;
    let top = tutorial::top(ui);
    section_title(ui, "Discord webhooks");
    help(ui, "Every message is sent to each webhook, so you can post to several channels or servers.");
    let mut remove = None;
    for (i, url) in c.urls.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("#{}", i + 1));
            ui.add(
                egui::TextEdit::singleline(url)
                    .desired_width(ui.available_width() - 80.0)
                    .hint_text("https://discord.com/api/webhooks/..."),
            );
            if ui.button("Remove").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        c.urls.remove(i);
    }
    if c.urls.is_empty() {
        ui.weak("No webhooks yet.");
    }
    ui.horizontal(|ui| {
        if ui.button("Add webhook").clicked() {
            c.urls.push(String::new());
        }
        if ui.button("Send test message").clicked() {
            app.engine.test_webhook();
        }
        help(ui, "The test goes to every saved webhook: press Save settings first.");
    });
    tutorial::mark(ui, Spot::Webhooks, top);
    ui.add_space(6.0);
    let top = tutorial::top(ui);
    ui.checkbox(&mut c.status_messages, "Status messages (start/stop, disconnects, relaunches, task results)");
    ui.checkbox(&mut c.screenshot_rare_biomes, "Attach a screenshot when a rare biome starts");
    ui.horizontal(|ui| {
        ui.label("Session stats summary every");
        ui.add(egui::DragValue::new(&mut c.stats_every_min).range(0..=1440));
        ui.label("minutes (0 = off)");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.daily_summary, "Daily summary at");
        ui.add(egui::TextEdit::singleline(&mut c.daily_summary_time).desired_width(50.0).hint_text("09:00"));
        ui.weak("on this PC's clock, 24-hour");
    });
    help(
        ui,
        "What happened since the last summary: biomes, rolls from the rarest down, merchants, what was bought, used and \
         crafted, disconnects. If the macro is closed at that time, it's posted when you open it again.",
    );
    tutorial::mark(ui, Spot::WebhookOptions, top);
}

pub fn bot(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let c = &mut app.draft.bot;
    let top = tutorial::top(ui);
    section_title(ui, "Discord bot (remote control)");
    help(
        ui,
        "Control the macro from Discord with slash commands. The bot runs inside ClaudesMacro, so it is online \
         only while the macro is open. Its replies look like the webhook messages.",
    );
    ui.checkbox(&mut c.enabled, "Enable the Discord bot");
    ui.label("Bot token");
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut c.token)
                .password(!app.show_token)
                .desired_width(420.0)
                .hint_text("Developer Portal > your app > Bot > Reset Token"),
        );
        if ui.button(if app.show_token { "Hide" } else { "Show" }).clicked() {
            app.show_token = !app.show_token;
        }
    });
    ui.label(format!("Status: {}", st.bot.label()));
    if let Some(url) = st.bot.invite_url() {
        ui.horizontal(|ui| {
            if ui.button("Copy invite link").clicked() {
                ui.ctx().copy_text(url);
            }
            help(ui, "Open it in your browser to add the bot to a server you manage.");
        });
    }
    help(ui, "The switch and the token take effect when you press Save settings.");
    tutorial::mark(ui, Spot::BotLogin, top);

    let top = tutorial::top(ui);
    section_title(ui, "Who can use it");
    help(
        ui,
        "The bot's owner (the account that created it in the Developer Portal) can always use the commands. \
         Everyone else is refused unless listed here.",
    );
    egui::Grid::new("bot_access").num_columns(2).show(ui, |ui| {
        ui.label("Users");
        csv_editor(ui, "bot_users", &mut c.allowed_users, "Discord user IDs, comma-separated", 380.0);
        ui.end_row();
        ui.label("Roles");
        csv_editor(ui, "bot_roles", &mut c.allowed_roles, "Discord role IDs, comma-separated", 380.0);
        ui.end_row();
    });
    help(
        ui,
        "To copy an ID, turn on Developer Mode in Discord (Settings > Advanced), then right-click a user or role \
         and pick Copy ID.",
    );
    ui.checkbox(&mut c.private_replies, "Private replies (only the person who used a command sees the reply)");
    tutorial::mark(ui, Spot::BotAccess, top);

    let top = tutorial::top(ui);
    section_title(ui, "Commands");
    egui::Grid::new("bot_commands").num_columns(2).striped(true).show(ui, |ui| {
        for &(cmd, what) in BOT_COMMANDS {
            ui.monospace(cmd);
            ui.label(what);
            ui.end_row();
        }
    });
    tutorial::mark(ui, Spot::BotCommands, top);

    section_title(ui, "Setup");
    for step in [
        "1. Go to discord.com/developers/applications and create a New Application.",
        "2. Open Bot, press Reset Token and paste the token above. No privileged intents are needed.",
        "3. Tick Enable the Discord bot, press Save settings and wait for Status: Online.",
        "4. Press Copy invite link, open it in your browser and add the bot to your server.",
        "5. Type / in that server, or in a DM with the bot, to see the commands.",
    ] {
        ui.label(step);
    }
    help(
        ui,
        "Keep the token secret: anyone who has it can log in as your bot. It is saved in data\\config.json, like the \
         webhook URL. If it leaks, reset it in the Developer Portal.",
    );
}

pub fn biomes(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.biomes;
    let top = tutorial::top(ui);
    section_title(ui, "Biome notifications");
    ui.checkbox(&mut c.enabled, "Send biome notifications");
    ui.checkbox(&mut c.include_link, "Include the private server link");
    ui.checkbox(
        &mut c.announce_present_at_join,
        "Also announce the biome that is already active when joining a server or starting the macro",
    );
    ui.add_space(6.0);
    ui.strong("Rare biomes (always notified)");
    ui.checkbox(&mut c.rare_ping_everyone, "Ping @everyone for rare biomes");
    biome_checklist(ui, &mut c.rare_biomes);
    help(ui, "Default rare list: Glitched, Dreamspace, Cyberspace, Singularity, The Radiant Forest.");
    tutorial::mark(ui, Spot::RareBiomes, top);
    ui.add_space(6.0);
    let top = tutorial::top(ui);
    ui.strong("Per-biome settings");
    egui::Grid::new("biome_rules").num_columns(4).striped(true).show(ui, |ui| {
        ui.weak("Biome");
        ui.weak("Start");
        ui.weak("End");
        ui.weak("Ping");
        ui.end_row();
        for b in biomes::BIOMES {
            let rare = c.rare_biomes.iter().any(|r| biomes::same_biome(r, b.name));
            let rule = c.per_biome.entry(b.name.to_string()).or_default();
            ui.label(if rare { format!("{} (rare)", b.name) } else { b.name.to_string() });
            if rare {
                ui.weak("always");
            } else {
                ui.checkbox(&mut rule.notify_start, "");
            }
            ui.checkbox(&mut rule.notify_end, "");
            ui.horizontal(|ui| {
                if rare && c.rare_ping_everyone {
                    ui.weak("@everyone");
                } else {
                    ping_editor(ui, ("biome_ping", b.name), &mut rule.ping);
                }
            });
            ui.end_row();
        }
    });
    tutorial::mark(ui, Spot::BiomeRules, top);
}

pub fn merchants(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let c = &mut app.draft.merchants;
    let top = tutorial::top(ui);
    section_title(ui, "Merchant notifications");
    ui.checkbox(&mut c.enabled, "Send merchant notifications");
    ui.horizontal(|ui| {
        ui.label("Detect from:");
        ui.radio_value(&mut c.source, MerchantSource::Logs, "Roblox logs (hosts trick)");
        ui.radio_value(&mut c.source, MerchantSource::ChatOcr, "Chat OCR");
        ui.radio_value(&mut c.source, MerchantSource::Both, "Both");
    });
    ui.checkbox(&mut c.include_link, "Include the private server link");
    ui.horizontal(|ui| {
        ui.label("Ignore repeats of the same merchant for");
        ui.add(egui::DragValue::new(&mut c.repeat_after_s).range(10..=3600));
        ui.label("s");
    });
    egui::Grid::new("merchant_rules").num_columns(4).striped(true).show(ui, |ui| {
        ui.weak("Merchant");
        ui.weak("Notify");
        ui.weak("Screenshot");
        ui.weak("Ping");
        ui.end_row();
        for m in merchants::MERCHANTS {
            let rule = c.rules.entry(m.name.to_string()).or_default();
            ui.label(m.name);
            ui.checkbox(&mut rule.notify, "");
            ui.checkbox(&mut rule.screenshot, "");
            ui.horizontal(|ui| ping_editor(ui, ("merchant_ping", m.name), &mut rule.ping));
            ui.end_row();
        }
    });
    tutorial::mark(ui, Spot::MerchantAlerts, top);

    let top = tutorial::top(ui);
    auto_buy(app, ui);
    tutorial::mark(ui, Spot::AutoBuy, top);

    let top = tutorial::top(ui);
    fischl(app, ui);
    tutorial::mark(ui, Spot::Fischl, top);
    let c = &mut app.draft.merchants;

    let top = tutorial::top(ui);
    section_title(ui, "Log detection (hosts-file trick)");
    help(
        ui,
        "Roblox no longer logs chat, so log detection blocks assetdelivery.roblox.com: when a merchant spawns, \
         its animation fails to download and Roblox logs the asset id. Steps: 1) close Roblox, 2) clear the asset \
         cache, 3) optionally start Roblox once and wait for the Play button so normal assets get cached, then close it, \
         4) apply the hosts block (administrator prompt). Remove the block to undo. Note: the block affects every \
         Roblox game on this PC.",
    );
    let hs = st.hosts;
    ui.label(format!(
        "Hosts block: {}",
        if hs.ours {
            "applied (by ClaudesMacro)"
        } else if hs.other {
            "present (added by something else)"
        } else {
            "not applied"
        }
    ));
    ui.horizontal(|ui| {
        if ui.button("Clear Roblox asset cache").clicked() {
            app.engine.clear_rbx_storage();
        }
        if ui.button("Apply hosts block (admin)").clicked() {
            app.engine.hosts_block(true);
        }
        if ui.button("Remove hosts block (admin)").clicked() {
            app.engine.hosts_block(false);
        }
        if ui.button("Refresh").clicked() {
            app.engine.refresh_hosts_status();
        }
    });
    tutorial::mark(ui, Spot::HostsTrick, top);
    ui.add_space(4.0);
    ui.strong("Asset id -> merchant");
    let mut remove: Option<String> = None;
    egui::Grid::new("asset_ids").num_columns(3).show(ui, |ui| {
        for (id, name) in c.asset_ids.iter_mut() {
            ui.monospace(id);
            ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
            if ui.small_button("Remove").clicked() {
                remove = Some(id.clone());
            }
            ui.end_row();
        }
    });
    if let Some(id) = remove {
        c.asset_ids.remove(&id);
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.new_asset_id).desired_width(150.0).hint_text("asset id"));
        ui.add(egui::TextEdit::singleline(&mut app.new_asset_merchant).desired_width(120.0).hint_text("merchant"));
        if ui.button("Add").clicked()
            && app.new_asset_id.trim().chars().all(|ch| ch.is_ascii_digit())
            && !app.new_asset_id.trim().is_empty()
        {
            c.asset_ids.insert(app.new_asset_id.trim().to_string(), app.new_asset_merchant.trim().to_string());
            app.new_asset_id.clear();
        }
    });
    if !st.unmatched_assets.is_empty() {
        ui.collapsing(format!("Unmatched failed assets ({})", st.unmatched_assets.len()), |ui| {
            help(ui, "Assets that failed to load but are not mapped to a merchant. Useful to confirm the trick works.");
            for line in &st.unmatched_assets {
                ui.monospace(line);
            }
        });
    }

    section_title(ui, "Chat OCR detection");
    help(
        ui,
        "Reads the chat box (calibrate 'chat_box_ocr_pos') while Roblox is in the foreground. Keep the chat open.",
    );
    ui.horizontal(|ui| {
        ui.label("Check every");
        ui.add(egui::DragValue::new(&mut c.ocr_interval_s).range(3..=120));
        ui.label("s; match threshold");
        ui.add(egui::Slider::new(&mut c.ocr_threshold, 0.5..=1.0));
    });
}

/// The columns of a merchant's item list: width and title.
const MERCHANT_COLUMNS: [(f32, &str); 4] =
    [(190.0, "Buy"), (120.0, "How many (0 = all)"), (110.0, "Price each"), (90.0, "Most in stock")];

/// Merchants page: automatic purchasing (teleport to a merchant that arrived and buy).
fn auto_buy(app: &mut App, ui: &mut Ui) {
    let ab = &mut app.draft.merchants.auto_buy;
    section_title(ui, "Automatic purchasing");
    ui.checkbox(&mut ab.enabled, "Visit merchants when they arrive and buy the items ticked below");
    help(
        ui,
        "Needs a Merchant Teleporter (the game's Robux shop) and merchant detection (Detect from, above; it runs \
         even with notifications off). When a merchant arrives, the macro resets, uses the teleporter, talks to \
         the merchant and buys in the shop. Each item's name, price and stock are read before buying: an item \
         whose price doesn't match this list is skipped, and the log says why. One visit per arrival. Without a \
         teleporter, or when no merchant is there (a false detection), the macro carries on. The Merchants group \
         on the Calibration page has to be set (the 1920x1080 windowed preset has it).",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut ab.webhook_summary, "Post what was bought to the webhook");
        ui.checkbox(&mut ab.screenshot, "with a screenshot of the shop");
    });
    ui.horizontal(|ui| {
        if ui.button("Run now").clicked() {
            app.engine.run_now(TaskKind::MerchantVisit { merchant: String::new(), arrived_at: 0 });
        }
        ui.weak("teleports to whichever merchant is on the island and buys from it (uses the saved settings)");
    });
    for m in merchants::MERCHANTS {
        let rules = ab.items.entry(m.name.to_string()).or_default();
        let order = ab.order.entry(m.name.to_string()).or_default();
        let ticked = rules.values().filter(|r| r.buy).count();
        let currency =
            m.shop.first().map_or("", |i| if i.currency == merchants::Currency::Points { "points" } else { "coins" });
        egui::CollapsingHeader::new(format!("{} (sells for {currency}): {ticked} ticked", m.name))
            .id_salt(("auto_buy", m.name))
            .show(ui, |ui| {
                help(
                    ui,
                    "Ticked items are bought from top to bottom, as long as you can pay for them. Drag the dots to \
                     change the order.",
                );
                ui.horizontal(|ui| {
                    ui.add_space(DRAG_HANDLE_WIDTH + ui.spacing().item_spacing.x);
                    for (width, title) in MERCHANT_COLUMNS {
                        cell(ui, width, |ui| ui.weak(title));
                    }
                });
                drag_list(ui, ("auto_buy_items", m.name), order, |ui, _, name| {
                    let Some(item) = merchants::shop_item(m.name, name) else { return };
                    let r = rules.entry(item.name.to_string()).or_default();
                    let [(buy, _), (amount, _), (price, _), (stock, _)] = MERCHANT_COLUMNS;
                    cell(ui, buy, |ui| ui.checkbox(&mut r.buy, item.name));
                    cell(ui, amount, |ui| ui.add(egui::DragValue::new(&mut r.amount).range(0..=999)));
                    cell(ui, price, |ui| ui.label(item.currency.amount(item.price)));
                    cell(ui, stock, |ui| ui.label(item.max_stock.to_string()));
                });
                if m.name == "Rin" {
                    help(ui, "Most talismans can only be bought after finishing Rin's trials.");
                }
            });
        if m.name == "Jester" {
            let ticked = ab.jester_exchange.values().filter(|r| r.exchange).count();
            egui::CollapsingHeader::new(format!("Jester's Item Exchanger: {ticked} ticked"))
                .id_salt("auto_exchange")
                .show(ui, |ui| {
                    help(
                        ui,
                        "Before buying from the Jester, give him these for Dark Points. Keep: how many to hold on to \
                         (e.g. Void Coins for the Oblivion Potion, Eternal Flames for crafting).",
                    );
                    egui::Grid::new("auto_exchange_items").num_columns(3).striped(true).show(ui, |ui| {
                        ui.weak("Exchange");
                        ui.weak("Keep");
                        ui.weak("Points each");
                        ui.end_row();
                        for item in merchants::JESTER_EXCHANGE {
                            let r = ab.jester_exchange.entry(item.name.to_string()).or_default();
                            ui.checkbox(&mut r.exchange, item.name);
                            ui.add(egui::DragValue::new(&mut r.keep).range(0..=100_000));
                            ui.label(item.points.to_string());
                            ui.end_row();
                        }
                    });
                });
        }
    }
}

/// The columns of Fischl's item list: width and title.
const FISCHL_COLUMNS: [(f32, &str); 6] = [
    (190.0, "Buy"),
    (170.0, "Pay with"),
    (115.0, "Price each"),
    (110.0, "or"),
    (110.0, "Coins per Point"),
    (90.0, "Most at once"),
];

/// Merchants page: buying from Fischl, who is always there and has new items every day.
fn fischl(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.fischl;
    section_title(ui, "Buying from Fischl");
    ui.checkbox(&mut c.enabled, "Go to Fischl every day and buy the items ticked below");
    help(
        ui,
        "Fischl always sits at her campfire, so this needs no teleporter. Every day at 00:00 UTC she gets six new items, \
         one more if you own VIP and two more for VIP+. The macro walks there, turns over the cards on all her pages and \
         buys what you ticked, always the whole stack. An item whose name and price don't match this list is skipped. \
         If there isn't enough for something, it comes back a few hours later, up to four times a day.",
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.webhook_summary, "Post what was bought to the webhook");
        ui.checkbox(&mut c.screenshot, "with a screenshot of her shop");
    });
    ui.horizontal(|ui| {
        if ui.button("Run now").clicked() {
            app.engine.run_now(TaskKind::Fischl);
        }
        ui.weak("walks to Fischl and buys what's ticked (uses the saved settings)");
    });
    ui.horizontal(|ui| {
        ui.label("Always keep");
        ui.add(egui::DragValue::new(&mut c.keep_coins).range(0..=u64::MAX).speed(1000).suffix(" Coins"));
        ui.label("and");
        ui.add(egui::DragValue::new(&mut c.keep_points).range(0..=u64::MAX).speed(10).suffix(" Points"));
    });
    ui.horizontal(|ui| {
        ui.label("A Point is worth");
        ui.add(egui::DragValue::new(&mut c.coins_per_point).range(0..=100_000).speed(5).suffix(" Coins"));
        ui.label("to me");
    });
    help(
        ui,
        "Every item can be paid for with Coins or with Points, and some are a much better deal in one of them. \
         \"The better deal\" compares the two with the value you set here: it takes Points when an item's Coins per \
         Point is higher than that, and Coins when it's lower. If there isn't enough for the better one, it takes the \
         other.",
    );
    let ticked = c.items.values().filter(|r| r.buy).count();
    egui::CollapsingHeader::new(format!("Fischl's items: {ticked} ticked")).id_salt("fischl").show(ui, |ui| {
        help(
            ui,
            "Ticked items are bought from top to bottom, as long as you can pay for them. Drag the dots to change the \
             order.",
        );
        ui.horizontal(|ui| {
            ui.label("Pay for everything with");
            egui::ComboBox::from_id_salt("fischl_pay_all").width(160.0).selected_text("choose...").show_ui(ui, |ui| {
                for pay in PayWith::ALL {
                    if ui.selectable_label(false, pay.label()).clicked() {
                        c.items.values_mut().for_each(|r| r.pay_with = pay);
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(DRAG_HANDLE_WIDTH + ui.spacing().item_spacing.x);
            for (width, title) in FISCHL_COLUMNS {
                cell(ui, width, |ui| ui.weak(title));
            }
        });
        let rules = &mut c.items;
        drag_list(ui, "fischl_items", &mut c.order, |ui, _, name| {
            let Some(item) = fischl_shop::lookup(name) else { return };
            let r = rules.entry(item.name.to_string()).or_default();
            let [(buy, _), (pay, _), (coins, _), (points, _), (per_point, _), (most, _)] = FISCHL_COLUMNS;
            cell(ui, buy, |ui| {
                let tick = ui.checkbox(&mut r.buy, item.name);
                if item.halloween {
                    tick.on_hover_text("She only has this during Halloween");
                }
            });
            cell(ui, pay, |ui| {
                egui::ComboBox::from_id_salt(("fischl_pay", item.name))
                    .width(pay - 10.0)
                    .selected_text(r.pay_with.label())
                    .show_ui(ui, |ui| {
                        for pay in PayWith::ALL {
                            ui.selectable_value(&mut r.pay_with, pay, pay.label());
                        }
                    });
            });
            cell(ui, coins, |ui| ui.label(merchants::Currency::Coins.amount(item.coins)));
            cell(ui, points, |ui| ui.label(merchants::Currency::Points.amount(item.points)));
            cell(ui, per_point, |ui| ui.label((item.coins / item.points).to_string()));
            cell(ui, most, |ui| ui.label(item.max_stack.to_string()));
        });
    });
}

pub fn auras(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.auras;
    let top = tutorial::top(ui);
    section_title(ui, "Aura roll detection");
    help(
        ui,
        "Rolls are detected when the game auto-equips a new aura (Roblox log). Set the in-game \"Auto Equip Rarity\" \
         low enough that the auras you care about get equipped. Changes right after joining or right after you touch \
         the mouse/keyboard are treated as manual equips.",
    );
    ui.checkbox(&mut c.enabled, "Send aura notifications");
    ui.horizontal(|ui| {
        ui.label("Notify auras rarer than 1 in");
        ui.add(egui::DragValue::new(&mut c.min_rarity_notify).range(0..=u64::MAX).speed(1000));
    });
    ui.horizontal(|ui| {
        ui.label("Ping for auras rarer than 1 in");
        ui.add(egui::DragValue::new(&mut c.min_rarity_ping).range(0..=u64::MAX).speed(100000));
        ping_editor(ui, "aura_ping", &mut c.ping);
    });
    ui.checkbox(&mut c.screenshot, "Attach a screenshot");
    ui.horizontal(|ui| {
        ui.label("Ignore equips within");
        ui.add(egui::DragValue::new(&mut c.ignore_after_user_input_s).range(0..=120));
        ui.label("s of your own input; ignore for");
        ui.add(egui::DragValue::new(&mut c.seed_window_s).range(0..=120));
        ui.label("s after joining");
    });
    tutorial::mark(ui, Spot::AuraAlerts, top);
    ui.add_space(6.0);
    let top = tutorial::top(ui);
    ui.horizontal(|ui| {
        ui.label(format!("Aura database: {} auras", auras::db().len()));
        let busy = app.aura_fetch.is_some();
        if ui
            .add_enabled(!busy, egui::Button::new(if busy { "Downloading..." } else { "Update from the wiki" }))
            .on_hover_text("Download the wiki's aura list and review what changes before anything is saved")
            .clicked()
        {
            app.download_auras();
        }
    });
    tutorial::mark(ui, Spot::AuraData, top);
    let top = tutorial::top(ui);
    clips(app, ui);
    tutorial::mark(ui, Spot::Clips, top);
    let top = tutorial::top(ui);
    storage_upgrades(app, ui);
    tutorial::mark(ui, Spot::StorageUpgrades, top);
}

/// Recorders with a hotkey that saves the last seconds, and that hotkey unless it was changed there.
const RECORDERS: &[(&str, &str)] = &[("Medal", "F8"), ("NVIDIA ShadowPlay", "Alt+F10"), ("Xbox Game Bar", "Win+Alt+G")];

/// Auras page: saving a clip of a rare roll.
fn clips(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.auras.clip;
    section_title(ui, "Clip rare rolls");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Save a clip of auras rarer than 1 in");
        ui.add(
            egui::DragValue::new(&mut c.min_rarity)
                .range(0..=u64::MAX)
                .speed(100000)
                .custom_formatter(|n, _| sols_core::util::group_thousands(n as u64))
                .custom_parser(|s| s.replace([',', ' '], "").parse().ok()),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Press");
        ui.add(egui::TextEdit::singleline(&mut c.hotkey).desired_width(90.0).hint_text("Alt+F10"));
        ui.label("this long after the roll:");
        ui.add(egui::DragValue::new(&mut c.delay_s).range(0..=300));
        ui.label("s");
        if ui.button("Press it now").on_hover_text("Uses the saved settings").clicked() {
            app.engine.test_clip();
        }
    });
    ui.horizontal(|ui| {
        ui.label("Default hotkey of");
        for (name, hotkey) in RECORDERS {
            if ui.small_button(*name).on_hover_text(*hotkey).clicked() {
                c.hotkey = hotkey.to_string();
            }
        }
    });
    let combo = KeyCombo::parse(&c.hotkey);
    if combo.as_ref().is_some_and(|k| app.draft.hotkeys.uses(k)) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "The macro uses this key itself. Choose another one here and in the recorder, or change it on the General page.",
        );
    } else if let Some(what) = combo.and_then(|k| k.in_roblox()) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("This key also {what}. Choose another one here and in the recorder, for example Alt+F10."),
        );
    }
    help(
        ui,
        "For recorders that keep the last seconds and save them when you press a hotkey. The recorder has to be running, \
         and its clip has to be longer than the wait. The key is pressed between the macro's own steps, so it can come a \
         moment later.",
    );
}

/// Auras page: buying Aura Storage upgrades with Coins.
fn storage_upgrades(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.storage_upgrade;
    section_title(ui, "Storage upgrades");
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.enabled, "Buy Aura Storage upgrades every");
        ui.add(egui::DragValue::new(&mut c.every_min).range(1.0..=1440.0));
        ui.label("min");
        if ui.button("Run now").on_hover_text("Uses the saved settings").clicked() {
            app.engine.run_now(TaskKind::StorageUpgrade);
        }
    });
    help(
        ui,
        "Opens the Aura Storage, reads the price on the Storage Upgrade button and your Coins, and buys the upgrade if \
         you can afford it and every condition below is met. You get a message when the storage is nearly full. Each upgrade costs more than the last. Uses the Storage \
         Upgrade button and Coins entries in the Auras calibration group (the 1920x1080 windowed preset has them).",
    );
    egui::Grid::new("storage_upgrade").num_columns(2).show(ui, |ui| {
        ui.label("Only with at least this many Coins");
        coins(ui, &mut c.min_coins);
        ui.end_row();
        ui.label("Always keep this many Coins");
        ui.horizontal(|ui| {
            coins(ui, &mut c.keep_coins);
            ui.checkbox(&mut c.spend_kept_when_full, "except when the storage is full");
        });
        ui.end_row();
        ui.label("Most Coins for one upgrade");
        ui.horizontal(|ui| {
            coins(ui, &mut c.max_price);
            ui.weak("0 = any price");
        });
        ui.end_row();
        ui.label("Most upgrades at a time");
        ui.add(egui::DragValue::new(&mut c.max_per_visit).range(1..=100));
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.webhook_summary, "Post what was bought to the webhook");
        ui.checkbox(&mut c.screenshot, "with a screenshot");
    });
}

/// An amount of Coins, shown and typed with or without commas.
fn coins(ui: &mut Ui, n: &mut u64) {
    ui.add(
        egui::DragValue::new(n)
            .range(0..=1_000_000_000u64)
            .speed(1000)
            .custom_formatter(|n, _| sols_core::util::group_thousands(n as u64))
            .custom_parser(|s| s.replace([',', ' '], "").parse().ok()),
    );
}

/// A wiki download waiting for the user to approve or reject its changes.
pub struct AuraReview {
    pub changes: Vec<auras::AuraChange>,
    /// Ticked = apply this change (same order as `changes`).
    pub accept: Vec<bool>,
}

impl AuraReview {
    pub fn new(changes: Vec<auras::AuraChange>) -> Self {
        let accept = vec![true; changes.len()];
        Self { changes, accept }
    }
}

/// "1 in 1,000" plus the native rarity and biome when the aura has one.
fn describe(e: &auras::AuraEntry) -> String {
    let mut parts = Vec::new();
    match e.rarity {
        Some(r) => parts.push(fmt_rarity(r)),
        None if e.native_rarity.is_none() => parts.push("no rarity".to_string()),
        None => {}
    }
    if let Some(n) = e.native_rarity {
        let biome = e.native_biome.as_deref().unwrap_or("its biome");
        parts.push(format!("{} in {biome}", fmt_rarity(n)));
    }
    parts.join(", ")
}

/// Collect a finished wiki download, and show the review window while one is waiting.
pub fn aura_update_window(app: &mut App, ctx: &egui::Context) {
    if let Some(rx) = &app.aura_fetch {
        match rx.try_recv() {
            Ok(Ok(changes)) => {
                app.aura_fetch = None;
                app.aura_review = Some(AuraReview::new(changes));
            }
            // The error is in the bottom bar (engine notice).
            Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => app.aura_fetch = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    if app.aura_window_in != app.here {
        return;
    }
    let Some(review) = &mut app.aura_review else { return };
    let mut open = true;
    let mut decision: Option<bool> = None;
    egui::Window::new("Aura data from the wiki")
        .id(egui::Id::unique("aura_update_window"))
        .open(&mut open)
        .collapsible(false)
        .default_size([560.0, 460.0])
        .default_pos(ctx.content_rect().center() - egui::vec2(280.0, 230.0))
        .show(ctx, |ui| {
            if review.changes.is_empty() {
                ui.label(format!(
                    "The wiki has the same auras and rarities as the macro ({} auras). Nothing to change.",
                    auras::db().len()
                ));
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
                    decision = Some(false);
                }
                return;
            }
            help(
                ui,
                "Ticked changes are saved when you press Apply. Unticked ones keep what the macro has now, and \
                 show up again on the next download. Closing this window rejects everything.",
            );
            ui.horizontal(|ui| {
                if ui.small_button("Tick all").clicked() {
                    review.accept.iter_mut().for_each(|a| *a = true);
                }
                if ui.small_button("Untick all").clicked() {
                    review.accept.iter_mut().for_each(|a| *a = false);
                }
            });
            ui.separator();
            let bottom = 40.0;
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(ui.available_height() - bottom).show(
                ui,
                |ui| {
                    for (kind, title) in [
                        (auras::ChangeKind::Added, "New auras"),
                        (auras::ChangeKind::Removed, "No longer on the wiki"),
                        (auras::ChangeKind::Changed, "Changed"),
                    ] {
                        let idx: Vec<usize> =
                            (0..review.changes.len()).filter(|&i| review.changes[i].kind() == kind).collect();
                        if idx.is_empty() {
                            continue;
                        }
                        let ticked = idx.iter().filter(|&&i| review.accept[i]).count();
                        egui::CollapsingHeader::new(format!("{title} ({ticked} of {} ticked)", idx.len()))
                            .id_salt(("aura_changes", title))
                            .default_open(true)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui.small_button("Tick these").clicked() {
                                        idx.iter().for_each(|&i| review.accept[i] = true);
                                    }
                                    if ui.small_button("Untick these").clicked() {
                                        idx.iter().for_each(|&i| review.accept[i] = false);
                                    }
                                });
                                for &i in &idx {
                                    let c = &review.changes[i];
                                    let text = match (&c.old, &c.new) {
                                        (None, Some((name, e))) => format!("{name}: {}", describe(e)),
                                        (Some((name, e)), None) => format!("{name}: {}", describe(e)),
                                        (Some((old_name, old)), Some((name, new))) => {
                                            let mut t = name.clone();
                                            if old_name != name {
                                                t.push_str(&format!(" (was \"{old_name}\")"));
                                            }
                                            if old != new {
                                                t.push_str(&format!(": {} -> {}", describe(old), describe(new)));
                                            }
                                            t
                                        }
                                        (None, None) => continue,
                                    };
                                    ui.checkbox(&mut review.accept[i], text);
                                }
                            });
                    }
                },
            );
            ui.separator();
            let n = review.accept.iter().filter(|a| **a).count();
            ui.horizontal(|ui| {
                if ui.add_enabled(n > 0, egui::Button::new(format!("Apply {n} ticked"))).clicked() {
                    decision = Some(true);
                }
                if ui.button("Reject all").clicked() {
                    decision = Some(false);
                }
            });
        });
    if decision == Some(true) {
        let accepted: Vec<_> =
            review.changes.iter().zip(&review.accept).filter(|(_, a)| **a).map(|(c, _)| c.clone()).collect();
        app.engine.apply_aura_changes(&accepted);
    } else if (decision == Some(false) || !open) && !review.changes.is_empty() {
        app.engine.shared().notice("Aura update rejected; the aura data was not changed.");
    }
    if decision.is_some() || !open {
        app.aura_review = None;
    }
}

#[cfg(test)]
mod tests {
    use super::BOT_COMMANDS;

    /// A command added to the bot has to be added to the page's list too.
    #[test]
    fn every_bot_command_is_listed() {
        let mut listed: Vec<&str> = BOT_COMMANDS
            .iter()
            .flat_map(|(cmds, _)| cmds.split_whitespace())
            .filter_map(|word| word.strip_prefix('/'))
            .collect();
        listed.dedup();
        assert_eq!(listed, sols_core::discord::bot::command_names());
    }
}
