//! What the tutorial says: chapters of steps. Each step opens a page and outlines parts of it.
//!
//! `**Bold**` text is the exact wording of a button or setting (a test checks that the pages still
//! use it). `{start}`, `{pause}`, `{stop}`, `{pick}` and `{record_stop}` become the user's hotkeys.

use super::checks::{self, Checks};
use super::{Block::*, Chapter, Spot, Step};
use crate::app::Section;

const NO_CHECKS: Checks = |_, _| Vec::new();

pub const CHAPTERS: &[Chapter] = &[
    Chapter {
        title: "The basics",
        steps: &[
            Step {
                title: "Welcome",
                section: Section::Status,
                spots: &[Spot::Pages],
                body: &[
                    Text(
                        "ClaudesMacro plays Sol's RNG for you while you're away. It posts biomes, merchants and auras \
                         to Discord, fishes, uses items, does quests, crafts potions, and gets you back in when Roblox \
                         disconnects.",
                    ),
                    Text(
                        "This tutorial goes through every main feature and how to set it up. You don't need all of \
                         them. Skip the chapters you don't care about.",
                    ),
                    Text(
                        "The pages are listed on the left. Each step opens the right page for you, and a white \
                         outline shows the part it talks about. You can change the settings right there while you \
                         read.",
                    ),
                    Tip("You can close the tutorial at any time. The menu in the top left corner starts it again."),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Start, pause and stop",
                section: Section::Status,
                spots: &[Spot::TopBar],
                body: &[
                    Text("These buttons control the macro. Each one also has a key that works while you're in Roblox:"),
                    Bullet("**Start** ({start}) runs the macro."),
                    Bullet("**Pause** ({pause}) holds it. Press it again to carry on."),
                    Bullet("**Stop** ({stop}) ends it, whatever it's doing."),
                    Text(
                        "Next to them you can see the current biome, whether Roblox is connected, and what the macro is \
                         doing right now. If that text is cut off, point at it to read all of it.",
                    ),
                    Tip(
                        "The macro uses your mouse and keyboard. If you touch them, it waits until you've stopped for \
                         a few seconds before it clicks.",
                    ),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Tabs and windows",
                section: Section::Status,
                spots: &[Spot::Tabs],
                body: &[
                    Text(
                        "You can keep several pages open at once. Each one has a tab here. Right-click a page on the \
                         left and pick **Open in new tab**, or use the + button next to the tabs.",
                    ),
                    Bullet(
                        "Drag a tab out of the window to give it a window of its own, for example on another screen.",
                    ),
                    Bullet("**Open in new window** in a tab's right-click menu does the same."),
                    Bullet("Drop a tab on another ClaudesMacro window to move it there."),
                    Text(
                        "The same page can be open more than once. Every copy shows the same settings, even before you \
                         save them. Closing a tab or an extra window doesn't undo your changes.",
                    ),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Saving your settings",
                section: Section::Status,
                spots: &[Spot::SaveBar],
                body: &[
                    Text(
                        "Changes only count after you press **Save settings** at the bottom. It saves every page at once.",
                    ),
                    Bullet("**Revert** throws your unsaved changes away."),
                    Bullet("**Show changes** lists what you changed, old value next to new value."),
                    Text("Messages from the macro also show up in this bar, such as the result of a test."),
                    Tip("When you have unsaved changes, this panel shows a save button too."),
                ],
                checks: NO_CHECKS,
            },
        ],
    },
    Chapter {
        title: "First setup",
        steps: &[
            Step {
                title: "Get Roblox ready",
                section: Section::Status,
                spots: &[Spot::StatusTable],
                body: &[
                    Numbered("Open Sol's RNG in your private server."),
                    Numbered("Maximize the Roblox window. Don't use fullscreen."),
                    Text(
                        "It works best on a 1920x1080 screen with display scaling at 100%. The macro clicks at fixed \
                         places in the window, and its ready-made places were measured at that size. On another screen \
                         you have to check them and fix the ones that are off. The Calibration chapter shows how.",
                    ),
                    Text("This table shows what the macro sees. OCR means reading text from the screen."),
                ],
                checks: checks::roblox,
            },
            Step {
                title: "Your private server link",
                section: Section::General,
                spots: &[Spot::ServerLink],
                body: &[
                    Text(
                        "With this link the macro can get back into your server, and your Discord messages get a join \
                          link.",
                    ),
                    Numbered("On roblox.com, open the Sol's RNG page and go to Servers."),
                    Numbered("Find your private server, open its settings and copy the private server link."),
                    Numbered("Paste it here. The line below tells you if it was recognized."),
                    Tip("Anyone with this link can join your server. If you don't want it in your Discord messages, \
                         turn off **Include the private server link** on the Biomes and Merchants pages."),
                ],
                checks: checks::server_link,
            },
            Step {
                title: "How the macro behaves",
                section: Section::General,
                spots: &[Spot::Behaviour, Spot::Hotkeys],
                body: &[
                    Text("The defaults are fine for most people. Two are worth a look:"),
                    Bullet(
                        "**I own VIP**: turn it off if you don't have VIP. VIP characters walk faster, so the macro \
                         needs to know to walk the right distance.",
                    ),
                    Bullet("**Anti-AFK**: presses a key now and then, so Roblox doesn't kick you for being idle."),
                    Text("Further down you can change the hotkeys, if another program already uses one of them."),
                ],
                checks: NO_CHECKS,
            },
        ],
    },
    Chapter {
        title: "Discord messages",
        steps: &[
            Step {
                title: "Connect a webhook",
                section: Section::Webhook,
                spots: &[Spot::Webhooks],
                body: &[
                    Text("A webhook is a link that lets the macro post in one of your Discord channels."),
                    Numbered("In Discord, open the settings of a channel in your server."),
                    Numbered("Go to Integrations, then Webhooks, and make a new webhook."),
                    Numbered("Copy its webhook URL."),
                    Numbered("Press **Add webhook** here and paste the URL."),
                    Numbered(
                        "Press **Save settings**, then **Send test message**. A message should appear in the channel.",
                    ),
                    Tip("Keep the URL to yourself. Anyone who has it can post in that channel."),
                ],
                checks: checks::webhook,
            },
            Step {
                title: "What else gets posted",
                section: Section::Webhook,
                spots: &[Spot::WebhookOptions],
                body: &[
                    Bullet(
                        "**Status messages** tell you when the macro starts, stops, disconnects or finishes a task.",
                    ),
                    Bullet("A screenshot can be added when a rare biome starts."),
                    Bullet("**Session stats summary** posts your totals every so many minutes. 0 turns it off."),
                    Bullet("**Daily summary at** posts what happened that day, once a day."),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Biome alerts",
                section: Section::Biomes,
                spots: &[Spot::RareBiomes, Spot::BiomeRules],
                body: &[
                    Text(
                        "The macro reads biomes from Roblox's log file, so this works even when Roblox is behind other \
                         windows.",
                    ),
                    Bullet("Rare biomes are always posted, and ping @everyone unless you turn that off."),
                    Bullet(
                        "For every other biome, choose in the table whether to post when it starts, when it ends, and \
                         who to ping.",
                    ),
                    Tip("To ping a role or a person you need their Discord ID. Turn on Developer Mode in Discord's \
                         Advanced settings, then right-click them and copy the ID."),
                ],
                checks: checks::biome_alerts,
            },
            Step {
                title: "Merchant alerts",
                section: Section::Merchants,
                spots: &[Spot::MerchantAlerts],
                body: &[
                    Text(
                        "The macro can tell you when Mari, the Jester or Rin arrives. It can notice them in two ways:",
                    ),
                    Bullet(
                        "**Chat OCR** reads the chat on your screen. It's the easiest to set up: keep the chat open \
                         and Roblox in front.",
                    ),
                    Bullet(
                        "**Roblox logs (hosts trick)** also works when Roblox is in the background, but needs the \
                         setup in the next step.",
                    ),
                    Text("Pick one, or Both. In the table, choose which merchants to post and who to ping."),
                ],
                checks: checks::merchant_alerts,
            },
            Step {
                title: "Setting up the hosts trick",
                section: Section::Merchants,
                spots: &[Spot::HostsTrick],
                body: &[
                    Text("Only needed if you picked Roblox logs or Both. Otherwise go to the next step."),
                    Text(
                        "It blocks the server that Roblox downloads animations from. When a merchant appears, its \
                         animation fails to load, and that failure shows up in Roblox's log.",
                    ),
                    Numbered("Close Roblox."),
                    Numbered("Press **Clear Roblox asset cache**."),
                    Numbered("Start Roblox once, wait for the Play button, and close it again."),
                    Numbered("Press **Apply hosts block (admin)** and allow it."),
                    Tip(
                        "The block affects every Roblox game on this PC, so other games may miss animations, sounds or \
                         pictures. **Remove hosts block (admin)** undoes it.",
                    ),
                ],
                checks: checks::hosts,
            },
            Step {
                title: "Aura alerts",
                section: Section::Auras,
                spots: &[Spot::AuraAlerts, Spot::AuraData],
                body: &[
                    Text(
                        "The macro notices a roll when the game equips the new aura by itself. So in the game's \
                         settings, set Auto Equip Rarity low enough that the auras you care about get equipped.",
                    ),
                    Bullet("**Notify auras rarer than**: auras more common than this aren't posted."),
                    Bullet("**Ping for auras rarer than**: from here on you also get pinged."),
                    Text(
                        "After a game update, press **Update from the wiki** to get new auras. You see every change \
                         before it's saved.",
                    ),
                ],
                checks: checks::aura_alerts,
            },
            Step {
                title: "Clip rare rolls",
                section: Section::Auras,
                spots: &[Spot::Clips],
                body: &[
                    Text(
                        "If you use a recorder that can save the last seconds, like Medal or NVIDIA ShadowPlay, the \
                         macro can press its hotkey when you roll something rare.",
                    ),
                    Numbered("Tick **Save a clip of auras rarer than 1 in** and choose the rarity."),
                    Numbered("Write the recorder's hotkey, the same as in the recorder's settings."),
                    Numbered("Save, press **Press it now**, and check that the recorder saved a clip."),
                ],
                checks: checks::clips,
            },
            Step {
                title: "Control it from Discord",
                section: Section::Bot,
                spots: &[Spot::BotLogin],
                body: &[
                    Text(
                        "Optional: a Discord bot that lets you check on the macro and control it from your phone. It \
                         runs inside the macro, so it's only online while the macro is open.",
                    ),
                    Numbered("Go to discord.com/developers/applications and make a new application."),
                    Numbered("Open Bot, press Reset Token and paste the token here."),
                    Numbered("Tick **Enable the Discord bot** and press **Save settings**."),
                    Numbered("Wait until the status says Online."),
                    Numbered("Press **Copy invite link**, open it in your browser and add the bot to your server."),
                    Tip("Keep the token secret. Anyone who has it can log in as your bot."),
                ],
                checks: checks::bot,
            },
            Step {
                title: "Bot commands",
                section: Section::Bot,
                spots: &[Spot::BotAccess, Spot::BotCommands],
                body: &[
                    Text("Type / in your server to see the commands. Good ones to start with:"),
                    Bullet("**/status** shows what the macro is doing."),
                    Bullet("**/screenshot** shows your Roblox window."),
                    Bullet("**/run** does one task right away, like claiming quests."),
                    Text("Only you can use them. To let friends in, add their user ID, or the ID of a role they have."),
                ],
                checks: NO_CHECKS,
            },
        ],
    },
    Chapter {
        title: "Calibration",
        steps: &[
            Step {
                title: "Where the buttons are",
                section: Section::Calibration,
                spots: &[Spot::Preset],
                body: &[
                    Text(
                        "Everything up to now only reads. From here on the macro also clicks, so it has to know where \
                         the game's buttons and texts are. That list of places is called the calibration.",
                    ),
                    Text(
                        "You don't have to make it yourself. The macro has ready-made places, called a preset, and \
                         fills them in as soon as Roblox's window is maximized. They fit on a 1920x1080 screen with \
                         display scaling at 100%. On any other screen they're a start, and you have to check them.",
                    ),
                    Text("You can fill them in again, for example after you got a new screen:"),
                    Numbered("Open Sol's RNG and maximize its window."),
                    Numbered(
                        "Choose the Windowed preset here and press **Apply preset to the Roblox window**. This also \
                         replaces the places you set yourself.",
                    ),
                    Tip(
                        "Keep the window maximized while the macro runs. In a window of another size, the buttons are \
                         somewhere else. There's a preset for fullscreen too, but many places are missing in it.",
                    ),
                ],
                checks: checks::preset,
            },
            Step {
                title: "Check the places",
                section: Section::Calibration,
                spots: &[Spot::Positions],
                body: &[
                    Text(
                        "Every group here belongs to a feature, and the numbers behind its name say how many of its \
                         places are set. You only need the groups for what you want to use.",
                    ),
                    Numbered(
                        "Open a group, and in Roblox open the window it's about. For Inventory that's your inventory.",
                    ),
                    Numbered(
                        "Press **Test** next to a place and watch the mouse. It goes to the place without clicking. It \
                         should stop on the button.",
                    ),
                    Numbered(
                        "Some places are areas, like a text or a list. There the mouse goes around the edge, and what \
                         the name says should be inside.",
                    ),
                    Numbered(
                        "If the name says OCR, the macro reads that text. Press **OCR**, and what it reads appears at \
                         the bottom of this window. A wrong letter or two is fine.",
                    ),
                    Tip("Do General and Inventory first. If they're right on a 1920x1080 screen, the others almost \
                         always are too."),
                ],
                checks: checks::positions,
            },
            Step {
                title: "Fix a place",
                section: Section::Calibration,
                spots: &[Spot::Positions],
                body: &[
                    Text("When the mouse misses the button, or a place isn't set, show the macro where it is:"),
                    Numbered("In Roblox, open the window with the button, so that you can see it."),
                    Numbered("Press **Pick** next to the place here."),
                    Numbered("Point at the middle of the button in Roblox. Don't click it, press {pick}."),
                    Numbered(
                        "For an area, point at its top left corner and press {pick}. Then point at its bottom right \
                         corner and press {pick} again.",
                    ),
                    Numbered("Press **Test** to check it."),
                    Text(
                        "Make an area a bit larger than the text in it, because other names can be longer. But keep \
                         other texts and buttons out of it.",
                    ),
                    Text(
                        "Come back here when the macro clicks next to a button, or when the log says that a window \
                         isn't open and you can see that it is. An update of the game can move things. The log calls \
                         the places by the same names as this page.",
                    ),
                    Tip("Places are saved right away. You don't have to press **Save settings**."),
                ],
                checks: NO_CHECKS,
            },
        ],
    },
    Chapter {
        title: "Walks",
        steps: &[
            Step {
                title: "How the macro walks",
                section: Section::General,
                spots: &[Spot::Behaviour],
                body: &[
                    Text(
                        "To fish, craft or visit the Quest Board, your character has to get there. For that the macro \
                         has walks: recordings of the keys someone pressed on the way. It presses the same keys again, \
                         each at the same moment and for just as long.",
                    ),
                    Text(
                        "It can't see where it's going while it walks, so everything has to be as it was during the \
                         recording. That's why it does this before every walk:",
                    ),
                    Bullet("It takes off your aura, because some auras change how fast you walk."),
                    Bullet("It resets your character, so that you start at the spawn."),
                    Bullet("It turns the camera to the same angle, because W goes where the camera looks."),
                    Bullet(
                        "It steps to the middle of the spawn pad, because the game puts you on a different spot of it \
                         every time.",
                    ),
                    Text(
                        "Longer walks also have places on the way where the macro stops and looks where it is. It steps \
                         exactly onto that place, and it repeats a jump that failed.",
                    ),
                    Text("Two settings here are important for walks:"),
                    Bullet(
                        "**I own VIP** has to be right, because VIP characters walk faster. Without VIP, the macro holds \
                         the keys longer on walks that were recorded with it.",
                    ),
                    Bullet("**Unequip my aura before walking any path** should stay on."),
                ],
                checks: checks::walking,
            },
            Step {
                title: "Which walks you need",
                section: Section::Paths,
                spots: &[Spot::PathTable],
                body: &[
                    Text("Every row is a walk, and its status says if the macro has it:"),
                    Bullet(
                        "**default**: it comes with the macro. These are the walks for fishing, and the ones to the \
                         Quest Board, Stella's cauldron, the Grail, Memory Match, the Christmas Roulette, Fischl and \
                         Eden.",
                    ),
                    Bullet(
                        "**missing**: you have to record it if you want to use the feature. Jake has a feature of his \
                         own, and Lime, Stella and the obby are only for quests.",
                    ),
                    Bullet("**recorded**: you've done that already."),
                    Text("Try a default walk before you rely on it:"),
                    Numbered("Open Roblox and press **Play** next to the walk."),
                    Numbered("Keep your hands off the mouse and the keyboard, and watch."),
                    Numbered(
                        "At the end, the game should show what you can do there, like Talk, Craft Potion or the Fish \
                         button.",
                    ),
                    Text(
                        "It doesn't have to arrive every time. The macro notices a miss and tries again, right away or at \
                         the next visit. If a walk misses often, record your own. The next step shows how.",
                    ),
                ],
                checks: checks::needed_walks,
            },
            Step {
                title: "Record a walk",
                section: Section::Paths,
                spots: &[Spot::PathTable],
                body: &[
                    Numbered(
                        "Walk the way yourself first. Look for a simple one: few turns, few jumps, and not along edges \
                         you can fall off.",
                    ),
                    Numbered(
                        "Look for corners on the way. Run into one and hold the keys a moment longer than you need to: \
                         your character then stands on exactly the same spot every time, and small differences from \
                         before are gone.",
                    ),
                    Numbered(
                        "Press **Record** next to the walk, go to Roblox and don't touch anything. The macro takes off \
                         your aura, resets your character, and turns and zooms the camera first.",
                    ),
                    Numbered(
                        "When the top of this window says RECORDING, walk. Can't see it, because you only have one \
                         screen? Then start two seconds after the camera has stopped moving.",
                    ),
                    Numbered(
                        "Use only W, A, S, D, Space and Shift. Don't turn the camera and don't zoom, because the mouse \
                         isn't recorded.",
                    ),
                    Numbered(
                        "For a long walk or one with jumps, tick **Record from above** first. Stand still for a second now \
                         and then, above all before and after a jump. The macro remembers what it looks like there and \
                         checks its position at these places whenever it walks.",
                    ),
                    Numbered(
                        "Stop where the game shows the button for that place, like See Quests or Craft Potion. Don't press \
                         it. The macro does that itself.",
                    ),
                    Numbered("Press {record_stop}. The walk is saved right away."),
                    Text(
                        "The Quest Board only opens when the camera faces the other way. That's what **Camera turn (px)** \
                         is for: about 360 is half a turn. It's already set for the Quest Board. For other walks set it \
                         before you record, and look at it with **Test**.",
                    ),
                    Tip(
                        "Use walls. If you keep walking against a wall or into a corner for a second, small differences \
                         on the way there don't matter anymore.",
                    ),
                ],
                checks: checks::paths,
            },
            Step {
                title: "Check and fix a walk",
                section: Section::Paths,
                spots: &[Spot::SavedPaths, Spot::PathTable],
                body: &[
                    Text("Press **Play** two or three times after you recorded a walk. If it doesn't arrive:"),
                    Bullet(
                        "It ends somewhere else every time: there's a jump or a narrow spot on the way that only works \
                         sometimes. Record it again with **Record from above** and stand still for a second before and \
                         after that spot, or go around it.",
                    ),
                    Bullet(
                        "It's always a little too short or too far: check **I own VIP** on the General page, then record \
                         it again.",
                    ),
                    Bullet(
                        "It used to arrive: look at its line under **Saved paths**. If that names an aura, you recorded \
                         the walk with it on, but the macro walks without one. Or an update changed the island. Record it \
                         again in both cases.",
                    ),
                    Text(
                        "To get a default walk back, press **Delete** next to your recording. The macro then uses its own \
                         again.",
                    ),
                    Text(
                        "You can also take over walks from EndSol or Noteab: write where the file is and press **Import**.",
                    ),
                ],
                checks: checks::paths,
            },
        ],
    },
    Chapter {
        title: "While nothing else is going on",
        steps: &[
            Step {
                title: "Choose an idle activity",
                section: Section::General,
                spots: &[Spot::Idle],
                body: &[
                    Text("This is what the macro does between tasks:"),
                    Bullet("**Stay put (anti-AFK)**: your character stands still and keeps rolling."),
                    Bullet("**Fishing**: catches and sells fish."),
                    Bullet("**Limbo**: waits in Limbo and comes out for the biomes you choose."),
                    Text(
                        "The next steps explain fishing, spending Fish Points, and Limbo. Not using them? Press **Skip chapter**.",
                    ),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Fishing",
                section: Section::Fishing,
                spots: &[Spot::Fishing],
                body: &[
                    Text(
                        "The macro walks to the water, casts, plays the reel minigame, and sells the fish at Captain \
                         Flarg after a number of catches.",
                    ),
                    Numbered("On the General page, pick Fishing as the idle activity."),
                    Numbered("Check that the Fishing places are set (see the list below)."),
                    Numbered("Save, press {start} in the game, and watch the first walk and catch."),
                    Text(
                        "The walk has to end where the Fish button shows up. If the macro often says that \
                         the Fishing dialog isn't there, record your own walk. The Walks chapter shows how.",
                    ),
                ],
                checks: checks::fishing,
            },
            Step {
                title: "Spend your Fish Points",
                section: Section::Fishing,
                spots: &[Spot::FishingShop],
                body: &[
                    Text(
                        "Captain Flarg sells potions and other items for the Fish Points you get for your fish. The \
                         macro can buy from him every day.",
                    ),
                    Numbered("Tick **Buy the items ticked below every day**."),
                    Numbered("Tick what to buy and set how many per day."),
                    Numbered("Save, then try it with **Buy now** while Roblox is open. This spends your points."),
                    Text(
                        "The last three items have a daily stock. They're bought first, and the macro saves your \
                         points for them.",
                    ),
                    Tip("Never click his buy button yourself when you can't afford something: a bug in the game then \
                         stops it from working until you rejoin. **Rejoin when his buy button stops working** lets the \
                         macro do that for you."),
                ],
                checks: checks::fishing_shop,
            },
            Step {
                title: "Limbo",
                section: Section::Limbo,
                spots: &[Spot::Limbo],
                body: &[
                    Text(
                        "Your character waits in Limbo. When one of the ticked biomes starts, the macro goes back to \
                         the island, uses your items for that biome, and returns to Limbo after it ends.",
                    ),
                    Numbered("You need a Portable Crack in your inventory."),
                    Numbered("On the General page, pick Limbo as the idle activity."),
                    Numbered("Tick the biomes to come out for."),
                    Numbered("Try it with **Enter Limbo now** while Roblox is open."),
                ],
                checks: checks::limbo,
            },
            Step {
                title: "Eden",
                section: Section::Limbo,
                spots: &[Spot::Eden],
                body: &[
                    Text(
                        "Eden is very rare and only appears in Limbo. While your character waits there, the macro reads \
                         the chat and tells you when Eden is there.",
                    ),
                    Numbered("Tick **Post to the webhook when Eden appears** and choose who gets pinged."),
                    Numbered("Keep the game's chat open."),
                    Text(
                        "**Walk to Eden and pick the contract** also does that part for you. The contract uses up rare \
                         items. The walk goes over narrow ground, so try **Walk to Eden** a few times first.",
                    ),
                ],
                checks: checks::eden,
            },
        ],
    },
    Chapter {
        title: "Items and merchants",
        steps: &[
            Step {
                title: "Use items in a biome",
                section: Section::Items,
                spots: &[Spot::BiomeItems],
                body: &[
                    Text(
                        "The macro can use items by itself the moment a biome starts, like luck potions in a rare one.",
                    ),
                    Numbered("Pick a biome and press **Add biome**."),
                    Numbered(
                        "In the window that opens, type an item name and how many to use. Suggestions show up as \
                              you type.",
                    ),
                    Numbered(
                        "Add more items if you like. They're used from top to bottom, and you can drag the dots to \
                              change the order.",
                    ),
                ],
                checks: checks::biome_items,
            },
            Step {
                title: "Use items on a timer",
                section: Section::Items,
                spots: &[Spot::TimedItems, Spot::TestItem],
                body: &[
                    Text(
                        "These items are used again and again, every so many minutes. There are ready-made buttons for \
                         the Strange Controller and the Biome Randomizer.",
                    ),
                    Text("To use an item only in certain biomes, write them in the last box, separated by commas."),
                    Text(
                        "Try it out at the bottom of the page: choose an item and press **Use now** while Roblox is \
                          open.",
                    ),
                ],
                checks: checks::timed_items,
            },
            Step {
                title: "??? potions",
                section: Section::Items,
                spots: &[Spot::Anniversary],
                body: &[
                    Text(
                        "The winter events give out potions that are all named ???. The blue one doubles your luck for a \
                         week and the gold one for 24 hours. The white one doesn't work anymore.",
                    ),
                    Text(
                        "**Keep active** puts one on a timer. The macro uses the next one only after the last one is \
                         over.",
                    ),
                    Tip(
                        "The macro isn't always accurate. If you have ??? potions, it may use one by accident, even if \
                         you never told it to. It checks what it has selected before it uses an item, but that can go \
                         wrong.",
                    ),
                ],
                checks: checks::anniversary,
            },
            Step {
                title: "Buy from merchants",
                section: Section::Merchants,
                spots: &[Spot::AutoBuy],
                body: &[
                    Text(
                        "When a merchant arrives, the macro can teleport to them and buy what you ticked. It checks \
                         every item's name and price first, and skips an item if something doesn't match.",
                    ),
                    Numbered("You need a Merchant Teleporter from the game's Robux shop."),
                    Numbered("Merchant alerts have to work, because that's how the macro knows someone arrived."),
                    Numbered(
                        "Turn it on, open each merchant's list and tick what to buy. 0 means as many as there \
                              are.",
                    ),
                    Text("Items at the top of a list are bought first. Drag the dots to change the order."),
                    Text(
                        "The Jester can also take biome items in exchange for points. Choose which, and how many to \
                          keep.",
                    ),
                ],
                checks: checks::auto_buy,
            },
            Step {
                title: "Buy from Fischl",
                section: Section::Merchants,
                spots: &[Spot::Fischl],
                body: &[
                    Text(
                        "Fischl sits at her campfire all the time and has new items every day. The macro can walk to \
                         her, turn over the cards on all her pages and buy what you ticked.",
                    ),
                    Numbered("Tick **Go to Fischl every day and buy the items ticked below**."),
                    Numbered("Open her list and tick what you want. She only has a few of these on any day."),
                    Numbered(
                        "Choose what to pay with. Everything costs Coins or Points, and **Coins per Point** in the list \
                         shows what a Point is worth for that item.",
                    ),
                    Numbered(
                        "Not sure? Leave it on **The better deal** and set **A Point is worth** to how many Coins you \
                         would give for a Point.",
                    ),
                    Numbered("Save, then try it with **Run now**. This spends your Coins and Points."),
                    Tip("**Always keep** makes sure that it never spends your last Coins or Points."),
                ],
                checks: checks::buy_from_fischl,
            },
            Step {
                title: "Buy storage upgrades",
                section: Section::Auras,
                spots: &[Spot::StorageUpgrades],
                body: &[
                    Text(
                        "The macro can spend your Coins on more space in the Aura Storage. Every upgrade adds a slot \
                         and costs more than the last.",
                    ),
                    Text(
                        "Don't let the storage get full: the game then asks whether to equip or delete the next aura, and \
                         rolls nothing until you answer. The macro never answers that. It warns you before it happens.",
                    ),
                    Numbered("Tick **Buy Aura Storage upgrades every** and choose how often."),
                    Numbered(
                        "Set your limits. With **Always keep this many Coins**, for example, it never spends your last \
                         Coins. It buys only when every condition is met.",
                    ),
                    Numbered(
                        "Tick **except when the storage is full** if it may also spend the Coins you keep once there's no \
                         space left.",
                    ),
                    Numbered("Save, then try it with **Run now** while Roblox is open. This spends your Coins."),
                ],
                checks: checks::storage_upgrades,
            },
            Step {
                title: "Grail of Resonance",
                section: Section::Items,
                spots: &[Spot::Grail],
                body: &[
                    Text(
                        "Some biomes have an item you can offer at the Grail while they're active. The macro can walk \
                         there and offer it when the biome starts.",
                    ),
                    Numbered(
                        "On the Paths page, press **Play** next to the walk to the Grail and watch if it arrives. It takes \
                         about two and a half minutes.",
                    ),
                    Numbered("Tick the items it may offer. Each offering uses one up."),
                    Numbered("Try it with **Offer now** during one of those biomes."),
                ],
                checks: checks::grail,
            },
            Step {
                title: "Redeem codes",
                section: Section::Items,
                spots: &[Spot::Codes],
                body: &[
                    Text(
                        "Write one or more codes here and press **Redeem**. The macro types them into the game and tells \
                         you what the game answered.",
                    ),
                    Text("With the Discord bot, /redeem does the same from your phone."),
                ],
                checks: checks::codes,
            },
            Step {
                title: "Do things at a set time",
                section: Section::Schedule,
                spots: &[Spot::Schedule],
                body: &[
                    Text(
                        "The macro can use an item or run a task at a time you choose, for example potions for the \
                         event on Saturdays.",
                    ),
                    Numbered("Press **Add action** and choose what to do."),
                    Numbered("Tick the days, or **Only once** for a single date."),
                    Numbered("Write the time. The line below shows when it runs next."),
                    Numbered("Tick **Run the actions below at their times** and save."),
                ],
                checks: checks::schedule,
            },
        ],
    },
    Chapter {
        title: "Quests and crafting",
        steps: &[
            Step {
                title: "Daily quests",
                section: Section::Quests,
                spots: &[Spot::Dailies],
                body: &[
                    Text("The macro can claim your daily quests, and do some of them for you."),
                    Bullet("Tick **Claim daily quests every** to turn it on."),
                    Bullet(
                        "**Do the quests too** uses potions, crafts or fishes when a quest asks for it. The obby \
                         needs a walk that you have to record. The Walks chapter shows how.",
                    ),
                    Bullet("In the table, choose for each kind of quest: do it, reroll it, or skip it."),
                    Text("Only free rerolls are used. The macro never spends Robux."),
                ],
                checks: checks::dailies,
            },
            Step {
                title: "Season pass and login reward",
                section: Section::Quests,
                spots: &[Spot::SeasonPass, Spot::LoginReward],
                body: &[
                    Bullet("**Season pass**: opens the pass and presses Claim All every so many minutes."),
                    Bullet(
                        "**Daily login reward**: claims and closes the window the game opens once a day. It's on from \
                         the start.",
                    ),
                ],
                checks: checks::season_pass,
            },
            Step {
                title: "Quest Board",
                section: Section::Quests,
                spots: &[Spot::QuestBoard],
                body: &[
                    Text("The macro walks to the board, claims finished quests and accepts new ones you want."),
                    Numbered(
                        "On the Paths page, press **Play** in the Quest Board's row. Your character should end up at the \
                         board.",
                    ),
                    Numbered(
                        "When you're there, open the board and check the places in the Quest Board group on the \
                         Calibration page.",
                    ),
                    Numbered("Choose which quests to accept and which to dismiss."),
                    Numbered("Tick **Visit the quest board every**, save, and try **Run now**."),
                    Text("If the board ever stays open, press **Close board**."),
                ],
                checks: checks::quest_board,
            },
            Step {
                title: "Auto Roll guard",
                section: Section::Quests,
                spots: &[Spot::AutoRoll],
                body: &[
                    Text("Checks now and then that Auto Roll is still on, and turns it back on if it isn't."),
                    Text("You can also have it turned off during certain biomes, by ticking them."),
                    Text(
                        "If it says that Auto Roll is off when it's on, check its two places on the Calibration page. \
                         They're in the General group.",
                    ),
                ],
                checks: checks::auto_roll,
            },
            Step {
                title: "Crafting at Stella's cauldron",
                section: Section::Crafting,
                spots: &[Spot::Crafting],
                body: &[
                    Text("The macro walks to the cauldron and crafts the potions on your list."),
                    Numbered(
                        "On the Paths page, press **Play** in the row of Stella's cauldron. Your character should end up \
                         at the cauldron.",
                    ),
                    Numbered(
                        "When you're there, press F to open the cauldron and check the places in the Crafting group on \
                         the Calibration page.",
                    ),
                    Numbered(
                        "Press **Add craft**, choose a potion, how often to craft it, and how many rounds each \
                              time.",
                    ),
                    Numbered("Tick **Craft on a schedule**, save, and try **Run now**."),
                ],
                checks: checks::crafting,
            },
            Step {
                title: "Jake's Workshop",
                section: Section::Crafting,
                spots: &[Spot::Workshop],
                body: &[
                    Text("The macro can also add materials to gear, auras and items at Jake's Workshop."),
                    Numbered("Record the walk to Jake on the Paths page. It has to end right next to him."),
                    Numbered("Press **Add recipe**, choose the tab and what to make."),
                    Numbered("Tick **Press Craft** if it should also be crafted once everything is in."),
                    Numbered("Tick **Add materials on a schedule** and save."),
                    Tip("Adding uses up everything you have for a recipe, auras too, and you can't take it back."),
                ],
                checks: checks::workshop,
            },
            Step {
                title: "Memory Match",
                section: Section::MemoryMatch,
                spots: &[Spot::MemoryMatch],
                body: &[
                    Text(
                        "Every 12 hours you can play Memory Match at its stand. The macro remembers every card it has \
                         seen, so it finds most of the pairs.",
                    ),
                    Numbered("Tick **Play whenever it's open (every 12 hours)** and save."),
                    Numbered("Try it with **Run now** while Roblox is open. This plays a real game."),
                    Text("After the first game, you can tick rewards you don't want under **Rewards to skip**."),
                ],
                checks: checks::memory_match,
            },
            Step {
                title: "Christmas event",
                section: Section::Christmas,
                spots: &[Spot::Christmas],
                body: &[
                    Text(
                        "While the Christmas event is on, you get Snowflakes by just being in the game when it snows. \
                         The macro can spend them at the wheel, 500 for each spin.",
                    ),
                    Numbered(
                        "Tick **Spin the wheel every** and choose how often. Every 2 hours is enough for about three \
                              spins.",
                    ),
                    Numbered("Saving your Snowflakes? Tick **At most** and choose how many spins are fine per visit."),
                    Numbered("Save, and try it with **Run now** while Roblox is open. This spends Snowflakes."),
                ],
                checks: checks::christmas,
            },
        ],
    },
    Chapter {
        title: "Running it",
        steps: &[
            Step {
                title: "Getting back in by itself",
                section: Section::Relaunch,
                spots: &[Spot::Relaunch],
                body: &[
                    Text(
                        "When Roblox closes or loses its connection, the macro opens your private server again, presses \
                         Start, and carries on.",
                    ),
                    Text(
                        "It's on from the start, but it needs your private server link. The waiting times are fine as \
                          they are.",
                    ),
                    Text("**Relaunch now** tries it out. It closes Roblox first."),
                ],
                checks: checks::relaunch,
            },
            Step {
                title: "Try things one at a time",
                section: Section::Status,
                spots: &[Spot::RunNow],
                body: &[
                    Text(
                        "Before you leave the macro alone, try each feature you set up. These buttons run one thing \
                         right away, even while the macro is stopped.",
                    ),
                    Numbered("Open Roblox and get into the game."),
                    Numbered("Press a button here, then keep your hands off the mouse and watch."),
                    Numbered("If it clicks in the wrong spot, fix that place on the Calibration page."),
                    Numbered("If it walks to the wrong place, play that walk on the Paths page and record it again."),
                    Tip("{stop} stops it at any moment. The same buttons are in the menu, under Run now."),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "Start it",
                section: Section::Status,
                spots: &[Spot::TopBar],
                body: &[
                    Numbered("Save your settings."),
                    Numbered("Have Roblox open, or let the macro open it."),
                    Numbered("Press **Start** or {start}."),
                    Text(
                        "The macro does the most urgent thing first: getting back into the game, then biomes and \
                         merchants, then timed items, then quests and crafting. In between it does your idle activity.",
                    ),
                    Tip("Keep the PC awake. Turn off sleep in your system's power settings."),
                ],
                checks: checks::ready,
            },
            Step {
                title: "When something goes wrong",
                section: Section::Logs,
                spots: &[Spot::Logs],
                body: &[
                    Text(
                        "The Logs page lists everything the macro does, and says why something was skipped or failed. \
                         Look here first.",
                    ),
                    Bullet("Type in the filter box to search, for example fishing."),
                    Bullet("**Copy** copies the log, so you can send it to someone who helps you."),
                    Text(
                        "For some problems the macro also saves a screenshot, in the logs folder of its data folder. \
                         The General page has a button that opens the data folder, and you can choose there how many \
                         screenshots to keep.",
                    ),
                ],
                checks: NO_CHECKS,
            },
            Step {
                title: "You're done",
                section: Section::Status,
                spots: &[Spot::Menu],
                body: &[
                    Text("That's everything. The menu in the top left corner has the things you'll need often:"),
                    Bullet("**Tutorial** starts this again. You can jump to any chapter from the list at the top."),
                    Bullet("**Start**, **Pause** and **Stop**, like the buttons next to it."),
                    Bullet("**Run now** does one task right away."),
                    Bullet("**Test webhooks**, **Reconnect to Discord** and **Download aura data**."),
                    Bullet(
                        "**Check for updates** shows what's new and installs it for you. The macro also checks on \
                         every startup, unless you turn that off on the General page.",
                    ),
                    Bullet("**Exit** closes the macro. It asks first if you have unsaved changes."),
                    Text("Have fun, and good luck with your rolls!"),
                ],
                checks: checks::ready,
            },
        ],
    },
];
