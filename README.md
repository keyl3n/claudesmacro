# ClaudesMacro

A single-account macro for the Roblox game **Sol's RNG**, written in Rust: `sols-core` (all logic) and
`sols-gui` (a plain dark egui window, `ClaudesMacro.exe`).

It runs on **Windows** (the Roblox client), **Linux** (the [Sober](https://sober.vinegarhq.org) client) and
**macOS** (the Roblox client). Windows is the system it was built and tested on; see
[macOS and Linux](#macos-and-linux) for what the other two need and what hasn't been tried on them yet.

## Features

- **Biome logs to Discord**: colors and icons from timeless-rng, an optional private server link, `@everyone`
  for rare biomes (Glitched, Dreamspace, Cyberspace, Singularity, The Radiant Forest by default), and a role,
  user or `@everyone` ping per biome.
- **Merchant logs**: from the Roblox log through the hosts-file trick, and/or OCR of the chat box. Mari, Jester
  and Rin are covered, each with its own ping.
- **Automatic merchant purchasing**: when a merchant arrives, uses your Merchant Teleporter and buys the items you
  ticked (Mari, Jester, Rin), after exchanging biome items at the Jester if you want. Every item's name, price and
  stock are checked on screen before and after buying.
- **Aura roll detection**: detected from the game's auto-equip in the Roblox log. Rarities come from the wiki
  (downloaded on the first startup, and with **Update from the wiki** after that), and a ping threshold can be set.
- **Clips of rare rolls**: presses your recorder's hotkey (Medal, NVIDIA ShadowPlay...) after a roll above the rarity
  you choose.
- **Daily summary**: one webhook message a day with the biomes, the rarest rolls, merchants, purchases, crafts and
  disconnects.
- **Auto-fishing** with selling at Captain Flarg. Before each cast it checks that the Fishing dialog is on
  screen, then plays the reel minigame by keeping the bar's tip on the moving target zone.
- **Buying from Captain Flarg**: spends your Fish Points on the items you ticked, up to a number per day for each.
  Every item's name, price and total are checked on screen before buying, and your points after it.
- **Storage upgrades**: buys Aura Storage upgrades with your Coins every N minutes, within the limits you set (how
  many Coins to have, how many to keep, and the most one may cost).
- **Limbo mode**: idles in Limbo via the Portable Crack, resets to Sol's Island when a chosen biome starts, and
  goes back afterwards.
- **Eden detector**: while the character is in Limbo, reads the chat and posts to the webhook when Eden appears. It can
  also walk there and pick the contract.
- **Item rules**: per biome, a list of items and amounts to use (in an order you drag into place) when it
  starts; or items every N minutes (with optional biome limits).
- **Buying from Fischl**: walks to her once a day and buys the items you ticked, for Coins or Points, whichever is the
  better deal to you.
- **??? potions**: uses the blue (1st Anniversary) and gold (3rd Anniversary) ones, one after the other, and never the
  white one, which doesn't work anymore.
- **Aura unequip** before every walk.
- **Daily quests**, the **Season Pass** "Claim All", the **daily login reward** (claimed and closed when the
  Daily Rewards window opens after the daily reset), and **Stella's cauldron** crafting (each potion on its own
  interval).
- **Jake's Workshop**: adds materials to the gear, auras and items you choose and crafts them, each on its own interval.
- **Memory Match**: plays the stand every 12 hours and remembers every card. You can skip rewards you don't want.
- **Christmas Roulette**: during the Christmas event, spends your Snowflakes at the wheel every N minutes.
- **Grail of Resonance**: offers an item when its biome starts.
- **Codes**: redeems codes you type on the Items page or send to the Discord bot.
- **Schedule**: uses an item or runs a task at a set time, on chosen days or once.
- **Quest Board**: walks there, reads each quest by OCR, then claims finished ones, accepts wanted ones and
  dismisses blacklisted ones.
- **Auto-relaunch** into the private server when Roblox closes, a disconnect isn't recovered, or Roblox stays
  outside the game for 5 minutes. It presses Start on the title screen for you. On Windows it opens the link with the program your browser
  uses for Roblox (Bloxstrap, Fishstrap or the Roblox client from roblox.com), never the Microsoft Store app. If
  Roblox comes back in fullscreen but your calibration is windowed (or the other way round), it presses F11.
- **Auto Roll guard**, **anti-AFK**, **stats** (session and lifetime), and a **log replay** tool.
- **Discord bot remote control** (optional): slash commands to check the status and stats, start / pause / stop,
  run any Run now action, use items, take screenshots, read the log and change settings.
- **Tutorial**: goes through every main feature on the real settings pages and shows what's already set up. The
  macro offers it on the first startup, and the menu in the top left corner starts it at any time. That menu also
  has Start, Pause, Stop and Exit, the Run now actions, a webhook test, reconnecting the Discord bot, downloading
  aura data, and the update check.
- **Updates**: on every startup (can be turned off) and from the menu, the macro looks for a newer release on GitHub,
  shows what's new since your version, and downloads and installs it if you want. Settings, paths and stats are kept.
- **Tabs and windows**: every page can be open in its own tab, and a tab can be dragged out into its own window. The
  same page shows the same settings everywhere, also before they're saved.

## Build

```
cargo build --release
```

The program is `target\release\ClaudesMacro.exe` (`target/release/ClaudesMacro` on Linux and macOS). Settings,
stats, recorded paths and logs are stored in a `data` folder next to it. On Windows you need Windows 10/11 with the
English OCR language (installed by default on English Windows).

To publish a release, add a `## vX.Y.Z` section to `changelogs.md`, set the same version in `Cargo.toml` and push to
`main`. The update check shows the entries that start in **bold** as that version's highlights.

Each release has a build for every system: the `.exe` for Windows, a `.tar.gz` for Linux (x64) and a zipped
`ClaudesMacro.app` for macOS (Apple Silicon and Intel).

## macOS and Linux

The same macro, with the same pages and settings. What differs is how it reaches the game.

**Linux (Sober)**

- Extract the `.tar.gz` and run `ClaudesMacro/ClaudesMacro`. Extracting a newer version over the old folder keeps
  your `data`.
- **It works on X11 and Wayland.** On X11 there is nothing to set up. Wayland doesn't let programs see the screen or
  use the keyboard and mouse by themselves, so there the Status page lists what the macro still needs, with a button
  for each:
  - **Allow keyboard and mouse** asks for your password once and adds a udev rule. The rule doesn't cover only the
    macro: any program you run can then read your keyboard and send input, as on X11. To take it back, delete
    `/etc/udev/rules.d/70-claudesmacro-input.rules` and restart.
  - **Choose the screen**: your desktop asks which screen to share. Choose the whole screen Roblox is on, and let it
    remember the choice, so it doesn't ask at every start. The macro can only see and use that screen.
  - **Install the extension** (only on GNOME, 45 or newer): GNOME doesn't tell programs where windows are. The extension
    tells the macro about the Roblox window and no other. Log out and back in after installing it.
- On Wayland it supports KDE Plasma, GNOME, Hyprland and sway. Smaller desktops such as labwc, Wayfire, river and niri
  don't tell where a window is, so there Roblox has to be in fullscreen (F11).
- **OCR needs Tesseract** with English: `sudo apt install tesseract-ocr` (Debian/Ubuntu), `sudo dnf install
  tesseract` (Fedora), `sudo pacman -S tesseract tesseract-data-eng` (Arch). Without it, the features that read
  text (quest board, merchants, Auto Roll, chat OCR) are off and the Status page says why.
- Logs are read from `~/.var/app/org.vinegarhq.Sober/data/sober/sober_logs`. Relaunching starts Sober with the private
  server link itself (through `systemd-run` where there is one). When Sober opens its home screen instead of joining,
  the macro closes it and tries the link's other forms.
- The hotkeys don't block the key: an F1 press also reaches the focused window.

**macOS**

- Unzip, move `ClaudesMacro.app` to Applications and open it. The app isn't signed by an Apple developer account, so
  macOS refuses the first start: right-click the app and choose **Open**, or allow it under **System Settings >
  Privacy & Security** ("Open Anyway").
- macOS asks for three permissions under **System Settings > Privacy & Security**: **Screen Recording** (reading the
  game's screen), **Accessibility** (clicking and pressing keys) and **Input Monitoring** (hotkeys and path
  recording). Restart the macro after granting them. The Status page lists the ones that are missing.
- **OCR needs Tesseract**: `brew install tesseract`.
- Settings and logs are in `~/Library/Application Support/ClaudesMacro` (the path is on the General page).
- F1-F12 are media keys on a Mac keyboard unless you hold **Fn** or turn on "Use F1, F2, etc. keys as standard
  function keys" in the Keyboard settings. You can also pick other hotkeys on the General page.
- Roblox's window can't be maximized from outside, so maximize it or make it fullscreen yourself.

**Not tried yet on either system**

- Nobody has run the macOS build on a Mac: it compiles and passes its tests, nothing more. The Linux build was
  tested with a stand-in for Sober (finding the window, reading the screen, clicking, typing, hotkeys, reading the
  log), not with the game itself. On Wayland that was done on KDE Plasma 6.8, GNOME 51, Hyprland 0.57, sway 1.12 and
  labwc 0.20, without a real monitor, mouse or keyboard. Wayfire, river and niri are untested.
- Updating from inside the macro was tested on Windows and Linux with test releases. On a Mac it's untested, and
  macOS may ask for the three permissions again after an update.
- The calibration preset was measured on the Windows client at 1920x1080. Check every group with **Test** and re-pick
  what's off. The fishing paths were recorded on Windows too.
- Tesseract reads Roblox's font less reliably than Windows OCR does (it can read "Mari" as "Mori", or "II" as "I").
  The macro's matching allows for misread letters, and a merchant item is only bought when its price matches.
- The hosts trick for merchant detection: the hosts file and the cache are handled, but whether Sober and the Mac
  client log the failed download the way the Windows client does is unknown. Chat OCR doesn't depend on it.

## First-time setup

The tutorial walks you through all of this inside the macro (menu in the top left corner > **Tutorial**). In short:

1. **Start Roblox** in your private server, windowed and maximized (your setup: 1920x1080 at 100% scale), then
   start ClaudesMacro. The default click positions (the 1920x1080 windowed preset) are applied to the Roblox
   window automatically once it's maximized. This works on either monitor. On a monitor of another size, check
   them on the Calibration page.
2. **General** page: paste your **private server link** (a share link or a `privateServerLinkCode` link) and
   pick the **idle activity**: stay put, Fishing, or Limbo.
3. **Webhook** page: paste the webhook URL (**Add webhook** adds more; every message goes to each of them),
   press **Save settings**, then **Send test message**.
4. **Biomes / Merchants / Auras** pages: choose what gets posted and who gets pinged.
5. **In-game settings**:
   - Set *Auto Equip Rarity* low enough that the auras you want reported get equipped. Aura detection reads the
     equip from the log.
   - For fishing, the `fishing_spot` walk has to end where the game shows the Fishing dialog (with its Fish
     button). If it doesn't, the log says so and saves a screenshot in `data/logs`.
6. **Calibration** page: press **Test** on the groups you'll use. It moves the cursor to each point (and traces
   each region). If a point is off, press **Pick**, hover the spot in Roblox, and press **F6**. For a region,
   press F6 on its top-left corner, then on its bottom-right corner. Regions have an **OCR** button that shows what
   the macro reads there. The 1920x1080 windowed preset has every place that a feature needs. The fullscreen preset
   doesn't: there you have to pick the ones for merchants, the Fishing Shop's Buy tab, the Quest Board, crafting, the
   season pass and login reward, and a few in Auras and Quests.
7. **Paths** page: press **Play** on the walks you'll use and watch where they end. Record `jake` for Jake's Workshop; the
   quest helpers use it too, and also `lime` and `stella`. Walk simple ways, without turning the camera: only the keys are
   recorded.
   - When you press Record, the macro first resets your character, aligns the camera and steps to the middle of the
     spawn pad (the same prelude it uses before every walk). When the status shows **RECORDING**, walk the route and
     press **F8** to finish.
     Only `fishing_return` (Captain Flarg to the fishing spot) starts where you stand: play `fishing_sell` first. And
     `eden` starts where you arrive in Limbo, so the macro enters Limbo for it.
   - For long walks and walks with jumps, tick **Record from above**. The camera then looks straight down, and the macro
     remembers each place where you stand still for a second. Do that above all before and after a jump. Whenever it walks,
     it stops at these places, corrects its position and repeats a jump that failed. It starts again if it got lost. This
     doesn't work inside caves or buildings, where the ceiling is in the way. At the end, tilt the camera back if you want to
     see the button of the place.
   - The paths for fishing, `quest_board`, `stella_cauldron`, `grail`, `memory_match`, `christmas_roulette`, `fischl` and
     `eden` ship with defaults made at VIP speed, which may not fit your server. Record one again if it often misses. For
     the fishing ones, the log then says that the Fishing dialog isn't on screen after the walk.

## Hotkeys

| Key | Action |
|-----|--------|
| F1 | Start / resume |
| F2 | Pause / resume (releases held keys) |
| F3 | Stop (also cancels a running "Run now" action) |
| F6 | Calibration pick |
| F8 | Stop a path recording |

You can change these on the General page.

## How it runs

- **Logs**: biome, aura, merchant and connection state come from the Roblox log (`%LOCALAPPDATA%\Roblox\logs`
  on Windows, `~/Library/Logs/Roblox` on macOS, Sober's `sober_logs` folder on Linux), so they work even when
  Roblox is in the background.
- **Task order**: one thread owns the mouse and keyboard and runs tasks by priority: relaunch > Limbo >
  Eden > biome items > the Grail > merchants > aura unequip > daily login reward > interval items > Auto Roll >
  codes > crafting / quest board / dailies / season pass / Memory Match / the Christmas Roulette / Jake's Workshop /
  buying from Captain Flarg / buying from Fischl / storage upgrades. When nothing is due, it runs the idle activity.
- **Waiting for you**: before clicking anything, the macro waits until you've stopped using the mouse and
  keyboard for a few seconds. You can turn this off on the General page.
- **Disconnects**: disconnect lines caused by teleports (reason 285) are ignored. For real drops, the client
  gets time to rejoin by itself before the macro relaunches it. It's also relaunched after 5 minutes on
  Roblox's home page, in an error window or while joining a server. On the title screen, the macro waits for the
  game's own auto-start (~20 s) before pressing Start.
- **Run now**: the Status page buttons run a single action even while the macro is stopped. Use them to test
  each feature.

## Merchant detection (hosts trick)

Roblox no longer writes chat to its log. Instead, ClaudesMacro can block `assetdelivery.roblox.com`: when a
merchant spawns, its animation fails to download, and Roblox logs the failure with the asset id. The ids are
`18247165978` (Mari), `18247420806` (Jester) and `97148159887178` (Rin).

On the Merchants page:

1. Close Roblox and press **Clear Roblox asset cache**.
2. Optional: start Roblox once, wait for the Play button so normal assets get cached, then close it.
3. Press **Apply hosts block** (the system asks for administrator permission). **Remove hosts block** undoes it.
   The block affects every Roblox game on this PC.

The **Unmatched failed assets** list shows other failed asset ids, which helps confirm the trick works.
Alternatively, select **Chat OCR**: it reads the chat box (keep the chat open) using each merchant's text color. If the
chat stays closed for 10 minutes, you get a warning in the log and on the webhook.

## Automatic merchant purchasing

On the Merchants page, turn on **Visit merchants when they arrive** and tick what to buy from each merchant. The
lists hold everything Mari, the Jester and Rin can stock, with the wiki's prices. **How many** is a number, or 0 for
as many as the shop sells (Set to Max). When a merchant has several ticked items, the macro buys them from the top of
the list to the bottom, as long as you can pay for them: drag the dots to put what matters most first. For the Jester
you can also tick biome items to give his **Item Exchanger** for Dark Points first, with how many to keep.

You need a **Merchant Teleporter** (the game's Robux shop) and merchant detection (Detect from, on the same page). When
a merchant arrives, the macro:

1. resets your character (this also leaves Limbo and reels in a fishing line), uses the Merchant Teleporter and
   presses E,
2. reads the name in the dialogue box, clicks through the dialogue and picks **Open** (or the Jester's **Exchange**),
3. clicks each item in the shop and reads its name. Then it goes through the ticked ones in your order, sets the amount
   to 1 and reads the price on the Purchase button. An item whose price doesn't match the list is never bought (that's
   how a misread "Lucky Potion" is told apart from "Lucky Potion L"), and the log says what it read,
4. sets the amount (never more than "Stock Left"), checks that the price follows, buys, and checks that the stock went
   down,
5. closes the shop, posts what it bought to the webhook, and goes back to its idle activity.

Each arrival gets one visit. Without a Merchant Teleporter, or when no merchant is there (a false detection, or it
already left), the macro carries on with its other tasks. Merchants leave after 3 minutes, so a visit that can't start
within 2.5 minutes of the arrival is skipped. **Run now** (Merchants or Status page, `/run` in Discord) visits whichever
merchant is on the island.

The windows are found through the **Merchants** calibration group, which the 1920x1080 windowed preset includes. The
Item Exchanger entries come from the wiki's screenshot of it: test them the first time the Jester comes.

## Buying from Captain Flarg

On the Fishing page, turn on **Buy the items ticked below every day**, tick what to buy with your Fish Points and set how
many per day. The list is the **Buy** tab of Captain Flarg's Fishing Shop. Potion of Bound (2), Warp Potion (1) and
Heavenly Potion (1) have a daily stock, which comes back at the daily reset (00:00 UTC). The others have no limit, and
the macro splits more than 1,000 into several purchases.

It works with any idle activity. The macro goes to the shop after the daily reset, and about 5 minutes after you start it
if something is still missing that day. With **Sell fish at Captain Flarg** on, it sells the fish you caught so far
first, so those points can be spent too. It also buys after every other sale. At the shop, it:

1. opens the **Buy** tab, clicks an item and reads its name,
2. presses **Purchase** and reads the price for one. If that doesn't match the list, it doesn't buy the item,
3. sets the amount (never more than the daily stock that's left or your points allow), checks the total, and buys,
4. checks that the button took the click and your Fish Points went down by exactly the total. Only then does it count
   as bought and get posted to the webhook.

Items with a daily stock come first, then the rest from cheap to expensive. When your points don't reach for the next
item, the macro stops buying there and carries on after it has sold fish, or the next day. What was bought today is kept in
`data/fishing_shop.json`, so a restart doesn't buy it again. Purchases you make yourself aren't counted. **Buy now** (or
**Run now** and `/run` in Discord) goes there right away, also while the macro is stopped.

The game has a bug here: after one click on a purchase you can't afford, also by hand, the shop's buy button ignores
every click until you rejoin. The macro notices that, says so in the log and the webhook, and doesn't buy anything until
Roblox has joined a server again. Turn on **Rejoin when his buy button stops working** to have it relaunch Roblox into
your private server right away (at most twice a day) and buy the rest. That needs the private server link on the General
page.

The walk is the `fishing_sell` path. The shop's places are in the **Fishing** calibration group, and only the 1920x1080
windowed preset includes them.

## Buying from Fischl

Fischl sits at her campfire all the time. Her Daily Shop gets new items every day at 00:00 UTC: six of them, one more with
VIP and two more with VIP+. On the Merchants page, turn on **Go to Fischl every day and buy the items ticked below** and
tick what you want. The list holds everything she can have, with the wiki's prices.

Each item can be paid for with Coins or with Points. You choose that per item:

| Pay with | What it does |
|----------|--------------|
| The better deal | Compares the two prices with **A Point is worth**: Points when the item's Coins per Point is higher than that, Coins when it's lower. If there isn't enough for the better one, it takes the other |
| Only Coins / Only Points | Never spends the other one |
| Coins, or else Points | Points only when there aren't enough Coins |
| Points, or else Coins | Coins only when there aren't enough Points |

For example, a Potion of Bound costs 75,000 Coins or 350 Points, so paying with Points saves you 214 Coins for each one. A
Mixed Potion is 750 Coins or a single Point. With **Always keep**, the macro never goes below the Coins and Points you set.

The macro goes there about 5 minutes after you start it and after the daily reset. At her campfire, it:

1. talks to her and picks **[Shop]**,
2. turns over the cards on every page and reads each item's name, amount and both prices. An item where they don't match
   the list is skipped, and the log says what it read,
3. goes through the ticked items she has in your order (drag the dots to change it), decides what to pay with, reads the
   card once more and clicks the price. She always sells the whole stack, without asking,
4. waits until the card says **Sold Out**. Only then does it count as bought and get posted to the webhook.

If there wasn't enough for something, the macro comes back after 6 hours, at most four times a day. What she had today is
kept in `data/fischl.json`. **Run now** (Merchants or Status page, `/run` in Discord) goes there right away.

The walk is the `fischl` path. It jumps up a few ledges on the way, so it needs VIP speed and no aura. The places are in the
**Fischl** calibration group, which the 1920x1080 presets include.

## Storage upgrades

On the Auras page, turn on **Buy Aura Storage upgrades every** and choose how often. Each time, the macro opens the Aura
Storage, reads the price on the **Storage Upgrade** button and your Coins in the bottom left corner, and buys the
upgrade if you can afford it and all of these conditions are met:

- **Only with at least this many Coins**: nothing is bought while you have fewer.
- **Always keep this many Coins**: an upgrade that would leave you with fewer isn't bought. With **except when the
  storage is full** ticked, these Coins can be spent when there's no free slot left.
- **Most Coins for one upgrade**: an upgrade that costs more isn't bought. Upgrades only get more expensive, so the macro
  stops for good at this price. 0 means any price.

**Most upgrades at a time** is how many it buys in a row, with the conditions checked before each one. An upgrade counts
as bought when your Coins went down by its price. If a click doesn't buy anything, the macro saves a screenshot in
`data/logs` and doesn't click the button again until you rejoin. **Run now** (or `/run` in Discord) tries it right away.

The button and your Coins are in the **Auras** calibration group, and only the 1920x1080 windowed preset includes them.

Whenever the macro has the Aura Storage open, it reads how full it is. It warns you in the log and on the webhook when
95% of it is used, and again when it's full, at most once a day each.

When the storage is full, the game asks **Equip** or **Delete** for an aura you roll, and rolls nothing more until you
answer. The macro never answers it. It posts a screenshot of the question to the webhook, and carries on with its tasks.

## Memory Match

On the Memory Match page, tick **Play whenever it's open (every 12 hours)**. The macro walks to the stand, reads the time
on its button if it isn't open yet, and otherwise plays. It turns cards it hasn't seen until it knows a pair, and
remembers every card by its picture and amount. The game gives 10 chances for 10 pairs, so it usually doesn't find all of
them. Each pair pays its reward right away. Other tasks wait until the game is over (up to two minutes).

At the end the game turns all cards around, and the macro keeps a picture of each reward in `data/memory_match`. Tick the
ones you don't want under **Rewards to skip**: they aren't paired on purpose, which leaves more chances for the others.

The walk is the `memory_match` path. The places are in the **Memory Match** calibration group, which the 1920x1080 presets
include.

## Christmas event

Snowflakes come in by themselves while it's snowing, and much faster in an Aurora, so the macro only has to spend them. On
the Christmas page, tick **Spin the wheel every** and choose how often. The macro walks to the Christmas Roulette (left of
the Memory Match stand) and spins it for 500 Snowflakes at a time. The game doesn't show how many Snowflakes you have
there, so without a limit it goes on until the wheel doesn't spin anymore. Tick **At most** if you save them for something
else. What was won goes to the log, the stats and the webhook.

The walk is the `christmas_roulette` path, and the places are in the **Christmas** calibration group, which the 1920x1080
presets include.

During the event, the island is snowy whenever there's no other biome. So the macro sees Snowy start after every other
biome: you get a message each time, and items set for Snowy are used each time. Untick Snowy on the Biomes page if that's
too much. Aurora works like any other biome.

## Jake's Workshop

On the Crafting page, press **Add recipe**, choose the tab (Gear, Aura or Item) and the recipe, and tick **Add materials on
a schedule**. The macro walks to Jake, searches for the recipe, checks that the right one is selected, and presses **Add
Everything**. With **Press Craft** it also crafts it once everything is in. A recipe that is crafted already is switched
off.

**Add Everything puts in every material you have for that recipe, auras included, and you can't take them back.** The names
of auras are drawn in fonts the macro can't read, so for the Aura tab it relies on the search showing only that one.

Record the `jake` path first; it has to end next to Jake. The places are in the **Jake's Workshop** calibration group, which
the 1920x1080 presets include.

## Eden

Eden appears in The Limbo very rarely, and only players who are there get the chat message. With **Post to the webhook when
Eden appears** (Limbo page) the macro reads the chat every 10 seconds while the character is in Limbo. Keep the chat open.

With **Walk to Eden and pick the contract** it also goes there with the `eden` path. The way leads over narrow ground: when
the character falls, the macro notices the screen going black and starts over, up to eight times. **Walk to Eden** tries only
the walk. Nobody has seen the macro meet Eden yet, so what it says to Eden is based on the wiki. It posts the options it saw
and what it picked.

## ??? potions

The winter events give out potions that are all named "???". Two of them still work:

| Name in the macro | Effect |
|---|---|
| ??? (1st Anniversary, blue) | x2 final luck for a week, but not during some events |
| ??? (3rd Anniversary, gold) | x2 total luck for 24 hours |

On the Items page, **Keep active** puts one on a timer, or you choose it by this name like any other item. Only one of them
works at a time, so the macro uses the next one only after the last one is over (`data/anniversary_potions.json`). It doesn't
know about potions you used yourself. **Use now** ignores this.

It finds the potion by the colour of its name, and then checks its description. The white one (2nd Anniversary) doesn't do
anything anymore and is never used.

**The macro isn't always accurate and may use one of your ??? potions by accident**, even if none of your rules name one. It
reads the description of every item before it presses Use and stops if it belongs to a ??? potion, but a misread text or a
wrong click is still possible. This check needs the **Item description** area on the Calibration page.

## Grail of Resonance

On the Items page, tick the items the macro may offer. When one of their biomes starts, it walks to the Grail with the
`grail` path and offers one item. If it can't read the Grail's prompt there, it says so in the log with a screenshot. After two
such walks in a row it stops going there by itself until you record the path again or an offer by hand works. **Offer now**
does it for the biome that is active.

The macro knows the way: up the mountain, over its ledges and up three ladders, in about two and a half minutes. It checks
its position after every jump and tries again if one failed. It was only tried with VIP; without it, the character doesn't
jump as far. If you've recorded `grail` yourself, yours is used. Press **Delete** next to it on the Paths page to get the
built-in walk.

Windy, Snowy and Rainy often last only two minutes, so they can be over before the character is there. The macro then stops
the walk and keeps the item.

## Schedule

On the Schedule page, press **Add action** and choose an item or a task, the days (or **Only once** with a date) and the time,
on your PC's clock or in UTC. The line below shows when it runs next. The macro has to be running; an action that comes due
while it's stopped still runs if it isn't later than the limit at the top of the page.

## Discord bot (remote control)

An optional bot, hosted by ClaudesMacro itself, that lets you control the macro with slash commands. It connects
out to Discord, so no ports need to be opened, and it's online only while the macro is open. Its replies are
embeds in the same style as the webhook messages.

Setup (**Discord bot** page):

1. Go to <https://discord.com/developers/applications>, create a **New Application**, open **Bot**, press
   **Reset Token** and paste the token into the macro. No privileged intents are needed.
2. Tick **Enable the Discord bot**, press **Save settings** and wait for **Status: Online**.
3. Press **Copy invite link**, open it in your browser and add the bot to your server. Then type `/`.

| Command | What it does |
|---------|--------------|
| `/status` | What the macro is doing: Roblox, biome, aura, task, accepted quests, recent events (optional screenshot) |
| `/start`, `/pause`, `/stop` | Same as the Start, Pause and Stop buttons |
| `/run` | Any Run now action. The reply goes Queued -> Running -> done / failed (optional screenshot at the end) |
| `/use-item` | Use an item from the inventory, with item name suggestions |
| `/redeem` | Redeem one or more codes. The reply says what the game answered to each |
| `/aura-storage` | A screenshot of your Aura Storage, scrolled to the top. Optional: the Regular or Special tab, a search, and **exact** |
| `/inventory` | A screenshot of your item inventory (Items tab), scrolled to the top. Optional: a search and **exact** |
| `/stats` | Session or lifetime stats |
| `/screenshot` | A screenshot of the Roblox window |
| `/logs` | The latest lines of the Logs page |
| `/settings view` | The settings of one page |
| `/settings set` | Change one setting, saved right away. Suggestions show while you type the setting and the value |

- **Who can use it**: the bot's owner (the account that created it) always can. Add other people by user ID or
  role ID on the Discord bot page; everyone else gets "Not allowed".
- **Private replies** makes the replies visible only to the person who used the command.
- The bot's own settings and calibration can only be changed in the macro's window. The webhook URL is never
  shown in Discord.
- `/inventory` and `/aura-storage` wait for a task that's already running, such as crafting, and only interrupt
  fishing. If that takes over 14 minutes, Discord doesn't let the bot update its reply anymore, so the screenshot goes
  to your webhook instead (not with **Private replies**).
- Closing the macro disconnects the bot, so it shows offline right away.
- Keep the token secret: anyone who has it can log in as your bot. If it leaks, reset it in the Developer Portal.

## Troubleshooting

- **Logs page**: everything the macro does. Daily log files are also kept in `data\logs`, with screenshots of problems
  and recordings of lost fish. The newest 200 and 20 of those stay (General page); to keep one, move it elsewhere.
- **Replay** (Logs page): runs any Roblox log through the detectors without sending webhooks.
- **Status page warnings**: hotkeys already used by another program, and FFlags that break automation (an FPS
  cap below 30, a render-resolution override, UI-scale overrides). Fishstrap's low-resource FFlag profile is one
  example; it is currently not applied.
- **Window title**: the macro finds Roblox by process and window class, so Fishstrap's custom title is fine.

## Sources

- FishSol v2.1: fishing, selling, the walk to Captain Flarg
- J.JARAM: merchant asset ids, the hosts trick, chat OCR colors, webhook rate limits
- EndSol and Noteab: calibration presets, quest board, crafting, reconnect, aura detection
- The Sol's RNG wiki: biomes, quests, auras, items, and what the merchants and Captain Flarg sell
- Noteab (and its forks): the merchant visit sequence (teleporter, E, dialogue, shop item buttons)
- `timeless-rng`: biome colors and icons
