use egui::Ui;
use sols_core::automation::TaskKind;
use sols_core::config::MerchantSource;
use sols_core::data::{auras, biomes, merchants};
use sols_core::engine::SharedState;

use crate::app::App;
use crate::widgets::{biome_checklist, csv_editor, help, ping_editor, section_title};

pub fn webhook(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.webhook;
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
    ui.add_space(6.0);
    ui.checkbox(&mut c.status_messages, "Status messages (start/stop, disconnects, relaunches, task results)");
    ui.checkbox(&mut c.screenshot_rare_biomes, "Attach a screenshot when a rare biome starts");
    ui.horizontal(|ui| {
        ui.label("Session stats summary every");
        ui.add(egui::DragValue::new(&mut c.stats_every_min).range(0..=1440));
        ui.label("minutes (0 = off)");
    });
}

pub fn bot(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let c = &mut app.draft.bot;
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

    section_title(ui, "Who can use it");
    help(
        ui,
        "The bot's owner (the account that created it in the Developer Portal) can always use the commands. \
         Everyone else is refused unless listed here.",
    );
    egui::Grid::new("bot_access").num_columns(2).show(ui, |ui| {
        ui.label("Users");
        csv_editor(ui, &mut c.allowed_users, "Discord user IDs, comma-separated", 380.0);
        ui.end_row();
        ui.label("Roles");
        csv_editor(ui, &mut c.allowed_roles, "Discord role IDs, comma-separated", 380.0);
        ui.end_row();
    });
    help(
        ui,
        "To copy an ID, turn on Developer Mode in Discord (Settings > Advanced), then right-click a user or role \
         and pick Copy ID.",
    );
    ui.checkbox(&mut c.private_replies, "Private replies (only the person who used a command sees the reply)");

    section_title(ui, "Commands");
    egui::Grid::new("bot_commands").num_columns(2).striped(true).show(ui, |ui| {
        for (cmd, what) in [
            ("/status", "What the macro is doing, optionally with a screenshot"),
            ("/start  /pause  /stop", "Same as the Start, Pause and Stop buttons"),
            ("/run", "Any Run now action. The reply updates when it finishes"),
            ("/use-item", "Use an item from the inventory"),
            ("/stats", "Session or lifetime stats"),
            ("/screenshot", "A screenshot of the Roblox window"),
            ("/logs", "The latest lines of the Logs page"),
            ("/settings view", "The settings of one page"),
            ("/settings set", "Change one setting (saved right away), except the bot's own settings and calibration"),
        ] {
            ui.monospace(cmd);
            ui.label(what);
            ui.end_row();
        }
    });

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
    section_title(ui, "Biome notifications");
    ui.checkbox(&mut c.enabled, "Send biome notifications");
    ui.checkbox(&mut c.include_link, "Include the private server link");
    ui.checkbox(
        &mut c.announce_present_at_join,
        "Also announce the biome that is already active when joining a server",
    );
    ui.add_space(6.0);
    ui.strong("Rare biomes (always notified)");
    ui.checkbox(&mut c.rare_ping_everyone, "Ping @everyone for rare biomes");
    biome_checklist(ui, &mut c.rare_biomes);
    help(ui, "Default rare list: Glitched, Dreamspace, Cyberspace, Singularity, The Radiant Forest.");
    ui.add_space(6.0);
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
}

pub fn merchants(app: &mut App, ui: &mut Ui, st: &SharedState) {
    let c = &mut app.draft.merchants;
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
        ui.add(egui::DragValue::new(&mut c.dedupe_s).range(10..=3600));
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

    auto_buy(app, ui);
    let c = &mut app.draft.merchants;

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

/// Merchants page: automatic purchasing (teleport to a merchant that arrived and buy).
fn auto_buy(app: &mut App, ui: &mut Ui) {
    let ab = &mut app.draft.merchants.auto_buy;
    section_title(ui, "Automatic purchasing");
    ui.checkbox(&mut ab.enabled, "Visit merchants when they arrive and buy the items ticked below");
    help(
        ui,
        "Needs a Merchant Teleporter (the game's Robux shop) and merchant detection (Detect from, above; it runs          even with notifications off). When a merchant arrives, the macro resets, uses the teleporter, talks to the          merchant and buys in the shop. Each item's name, price and stock are read before buying: an item whose          price doesn't match this list is skipped, and the log says why. One visit per arrival. Without a          teleporter, or when no merchant is there (a false detection), the macro carries on. The Merchants group          on the Calibration page has to be set (the 1920x1080 windowed preset has it).",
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
        let ticked = rules.values().filter(|r| r.buy).count();
        let currency =
            m.shop.first().map_or("", |i| if i.currency == merchants::Currency::Points { "points" } else { "coins" });
        egui::CollapsingHeader::new(format!("{} (sells for {currency}): {ticked} ticked", m.name))
            .id_salt(("auto_buy", m.name))
            .show(ui, |ui| {
                egui::Grid::new(("auto_buy_items", m.name)).num_columns(4).striped(true).show(ui, |ui| {
                    ui.weak("Buy");
                    ui.weak("How many (0 = all)");
                    ui.weak("Price each");
                    ui.weak("Most in stock");
                    ui.end_row();
                    for item in m.shop {
                        let r = rules.entry(item.name.to_string()).or_default();
                        ui.checkbox(&mut r.buy, item.name);
                        ui.add(egui::DragValue::new(&mut r.amount).range(0..=999));
                        ui.label(item.currency.amount(item.price));
                        ui.label(item.max_stock.to_string());
                        ui.end_row();
                    }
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
                        "Before buying from the Jester, give him these for Dark Points. Keep: how many to hold on to                          (e.g. Void Coins for the Oblivion Potion, Eternal Flames for crafting).",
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

pub fn auras(app: &mut App, ui: &mut Ui) {
    let c = &mut app.draft.auras;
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
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(format!("Aura database: {} auras", auras::db().len()));
        if ui.button("Update from the wiki").clicked() {
            app.engine.update_auras();
        }
    });
}
