## v2.0.0
This version fixes the problems found in a check of the whole macro, and adds the Christmas event, Fischl and the ??? potions. Most of it was tried in the running game, but one thing at a time and not for hours. Watch the macro for a while before you leave it alone

- **Fixed the macro deleting or equipping auras when the Aura Storage is full.** The game then asks **Equip** or **Delete** for an aura you roll, and the macro took that for a conversation and clicked one of the buttons. It now never touches that question. It posts a screenshot of it to the webhook and carries on with its tasks
  - The game rolls nothing more until you answer, so the macro also warns you in the log and on the webhook when the storage is 95% full, and again when it's full
  - On the Auras page, storage upgrades have a new option, **except when the storage is full**: they may then spend the Coins you always want to keep. It's off by default
- **Fixed the macro doing nothing when Roblox isn't in the game.** It now relaunches Roblox after 5 minutes on the home page, in an error window or stuck while joining, and when pressing Start on the title screen doesn't help
  - Fixed a lost connection never starting a relaunch, and the macro playing on in the disconnected game
  - Fixed a relaunch cutting off a rejoin that was only slow
  - Fixed a relaunch counting as done before the new Roblox had joined
  - Fixed failed relaunches being repeated without a pause. The macro waits 30 seconds at first and up to 15 minutes later. You can change the first wait on the Relaunch page
  - Fixed nothing happening when you start the macro while Roblox is disconnected or has been on the title screen for a while
- **Fixed tasks failing or clicking around while the game rejoins.** They now wait until you're back in the game. A task that was running when the game rejoined starts over, except for items and codes that may be used up already
  - After the game's own rejoin, the macro walks back to its fishing spot or Limbo instead of carrying on at the spawn
- **Fixed merchants being missed for hours while the chat is closed.** The macro could leave the chat closed after a stopped task, and then never saw a merchant or Eden. It now opens the chat again, and warns you when it has been closed for 10 minutes
- **Fixed ticked merchant items not being bought.** One misread letter in an item's name or price was enough to skip it, and every rune was affected. The macro now reads them in several ways before it gives up
  - Fixed old chat lines being reported as a new merchant. Repeats are now ignored for 15 minutes instead of 10
  - Fixed a merchant not being visited when the source you didn't choose (hosts trick or chat) noticed it first
  - Fixed visits ending at a conversation page with only one button
  - Fixed the macro not noticing the game's "no merchant spawned" popup and waiting half a minute for an answer
  - Fixed **Purchase** being clicked for items you don't have enough Coins for
- **Added a buying order for merchants.** On the Merchants page, drag the dots to put what matters most first. When a merchant has several ticked items, the macro buys them from top to bottom, as long as you can pay for them. Until you change it, the most expensive ones come first
- **Added buying from Fischl.** The macro walks to her once a day, turns over her cards and buys the items you ticked on the Merchants page. You choose for each item whether to pay with Coins, with Points, or with whichever is the better deal, and how much of both to keep
  - Fixed Fischl's conversation staying open after a stray click or key press and blocking every task after it
  - Added the places for talking to NPCs and for your Coins to the 1920x1080 fullscreen preset
- **Added support for the Christmas 2026 event.** The macro walks to the Christmas Roulette every two hours, or as often as you like, and spins it until your Snowflakes are used up. You can set a limit if you're saving them. It's on the new Christmas page and off by default
  - Added the nine new auras and their rarities
  - It's always Snowy during the event when no other biome is on, so you get a message after every biome. If that's too many, untick Snowy on the Biomes page
- **Added support for the ??? potions.** You can now choose the blue one (2x luck for a week) and the gold one (2x luck for 24 hours) on the Items page. **Keep active** uses the next one when the last one is over. The white one doesn't work anymore, so the macro never uses it
  - **The macro isn't always accurate and may use one of your ??? potions by accident.** It now reads the description of every item before it uses it, and stops if it's a ??? potion that you didn't choose
- **Fixed potions being reported as crafted when the cauldron wasn't open.** After a walk that missed Stella, the macro clicked through all cycles anyway. It now looks for the cauldron's title before every potion, and walks there again if it isn't open
  - Crafting that was interrupted now goes on at the same cycle instead of starting over
  - Fixed every biome change interrupting crafting and other long tasks when **Turn Auto Roll OFF during** had a biome ticked
- **Fixed caught fish being counted as fish that got away.** In bright biomes like Heaven and Snowy, this happened with up to 4 of 10 catches
  - Fixed the macro seeing a Fish button in the snow right after a catch, which made it walk to the fishing spot again
  - The macro saves a screenshot when the walk to Captain Flarg misses him. It still walks there again, up to three times
- **Fixed quests that the macro never recognized.** The daily quest "Use 10 Lucky Potion" is now done, and the Quest Board's "Finding a person" and "A symbol of luck #2" are recognized
  - "Finding a person" has its own row on the Quests page. Any visit to Jester finishes it, so it's only accepted when the macro visits Jester
  - Fixed similar quests like Delivery I and II being mixed up, and claims that worked being reported as failed
- **Fixed tasks leaving windows open when they're stopped or interrupted.** This affected the inventory, the quest menu, the season pass, a Memory Match game and Roblox's own menu, and made the next task fail
  - A merchant no longer interrupts the macro while it uses an item, and no longer finds the inventory in its way
  - A stopped Memory Match is now finished at the next start, instead of staying on the screen for 12 hours
  - Tasks you start with **Run now** or `/run` go on after a merchant interrupts them, instead of being lost
- **Fixed webhook messages being lost during an internet outage.** The macro now tries for 10 minutes to send a message
- **Fixed your webhook address and private server link ending up in the log.** Anybody who has the webhook address can post to your channel. If you've shared a log with an error about the webhook in it, make a new webhook
- **Fixed damaged settings and stats being replaced by empty ones.** If a file can't be read, for example after a power cut, it's now kept under another name and the Status page tells you
- **Fixed the logs folder growing without end.** The macro now keeps the newest 200 screenshots of problems and the newest 20 recordings of lost fish. **The first start of this version deletes the older ones.** You can change both numbers on the General page afterwards, and to keep a single file, move it to another folder first
- **Fixed walks starting from a different spot every time.** The game puts you on a random spot of the spawn pad after a reset, and a walk carried that difference to its end. The macro now steps to the middle of the pad before every walk and every recording
  - If one of your own walks now misses more often than before, record it again. A new recording also starts in the middle of the pad
- **Added walks to the Grail of Resonance, the Quest Board and Stella's cauldron.** You don't have to record them anymore. A walk you've recorded yourself stays in use. To switch to the new one, press **Delete** next to yours on the Paths page
  - The walk to the Grail takes about two and a half minutes. It was only tried with VIP. Without it, the character doesn't jump as far
  - Windy, Snowy and Rainy often last only two minutes. When the biome ends on the way, the macro now stops the walk instead of finishing it for nothing
- **The macro can now check on the way where your character is.** It stops at some places of a walk, steps exactly onto them, and repeats a jump that failed. If it gets lost, it starts again
  - Fixed the walk to Captain Flarg missing him on about one of four walks, and the walk to the fishing spot getting stuck at a ledge now and then. Both check the way now, and so does the one to the Grail. Tried in the game with VIP: the first two arrived 11 of 11 times, the one to the Grail 8 of 8 times
  - For your own walks, tick **Record from above** on the Paths page, record them again and stand still for a second here and there, above all before and after a jump
- **Fixed fish being left over after a sale.** **Sell All** only sells one kind of fish. The macro clicked it 15 times at most, and there are 56 kinds. It now clicks it up to 56 times per visit and stops when nothing is left. You can change the number on the Fishing page
  - Removed the **Use Sell All** checkbox, which never did anything. The macro always uses Sell All
- **Added more to the tutorial about calibration and walks.** Both now have their own chapter that explains how they work, what you need, how to record a walk, and what to do when the macro clicks next to a button or walks to the wrong place
  - The preset for a 1920x1080 window now also has the places for the Quest Board, the cauldron, the season pass and Auto Roll, so you don't have to pick them anymore
  - Messages about a missing place now call it by the name it has on the Calibration page
- Fixed a biome that's already on when you press Start or Resume being ignored. The macro now uses its items, posts rare ones and leaves Limbo, once per biome
- Fixed the click positions being wrong on a new install when Roblox's window was still small. The macro now waits until the window is maximized. If your positions are already affected, the Status page says so and has a button to fix them
- Fixed clips of rare rolls being saved too late while fishing or walking, and the first of two rare rolls getting no clip
  - The Auras page now warns you when Roblox uses the clip hotkey itself. F9, for example, also opens Roblox's console. Alt+F10 works
- Fixed Limbo mode believing it's in Limbo when the Portable Crack wasn't used, and opening the inventory every few seconds when you don't have one
- Fixed the macro walking to the Grail of Resonance again and again when the recorded path doesn't end there anymore. After two misses it stops and tells you to record `grail` again
- Fixed "Calamity of the Crimson Moon" not being found at Jake's Workshop
- Fixed 12 Halloween 2026 auras having no rarity
- Fixed the macro staying dead after a crash in one of its parts. That part now starts again, and the log and the webhook say so
- Fixed the Stop, Pause and Start hotkeys reacting late while the macro reads the chat
- Fixed the macro clicking Roblox's microphone button when the cutscene of a rare roll started while it had the chat closed for a moment. That could switch your microphone on
- Fixed recorded paths and lifetime stats being deleted without a question
- Fixed nothing pointing out that the macro doesn't use your unsaved settings yet, when you start it with the hotkey or Discord
- Fixed event auras, like Gifted from the Christmas event, staying equipped during walks. They're only in the Special tab of the Aura Storage, and the macro didn't look there
- Fixed a warning about the equipped aura at every visit to the Quest Board. If a path works without an aura, press **Works without an aura** on the Paths page
- Fixed path names like `a:b` being accepted, although the recording couldn't be found again
- Fixed removing the hosts block deleting other programs' entries when the file was edited by hand
- Fixed wrong characters being typed on Windows with keyboard layouts that need AltGr for some of them
- Fixed the macro staying blind on Wayland after the desktop ended the screen sharing. It now asks for the screen again by itself. Tried on sway without the game
- Fixed the GNOME extension not starting on GNOME versions that came out after the macro
- Fixed the macOS version depending on a screen capture function that Apple is removing

## v1.4.0
- **Added Wayland support on Linux.** The macro no longer needs an X11 session. It works on KDE Plasma, GNOME, Hyprland and sway. On smaller desktops like labwc, Wayfire, river and niri, Roblox has to be in fullscreen (F11). Nothing changes on Windows, macOS and X11
  - Wayland doesn't let programs see the screen or use the mouse and keyboard by themselves. The Status page lists what the macro still needs, with a button for each: **Allow keyboard and mouse**, **Choose the screen**, and on GNOME **Install the extension**
  - **Allow keyboard and mouse** asks for your password once. After that, any program you run can read your keyboard and send input, not only the macro. The README says how to undo it
  - When your desktop asks what to share, choose the whole screen Roblox is on. The macro can only see and use that screen
  - **This is new and barely tried in the game.** On KDE Plasma, walking worked but clicks did nothing. That should be fixed, but the fix was only tested without the game. Check every calibration group with **Test**, and watch the macro for a while before you leave it alone
- **Fixed Roblox staying on its home screen after a relaunch on Linux.** Sober needs another kind of private server link than Roblox on Windows, so it started but never joined your server. This also affected X11. Not yet confirmed in the game
  - If Sober hasn't joined 45 seconds after it started, the macro closes it and tries another form of the link. It remembers the one that worked until you close the macro
  - Fixed Sober closing by itself while joining, or because the old one was still shutting down
- When clicking the Fish button does nothing, the macro now saves a screenshot in `data/logs`, which helps when you report the problem

## v1.3.0
- **Added Memory Match.** The macro walks to the stand every 12 hours, plays, and remembers every card it has seen, so it finds most of the pairs. It's on the new Memory Match page and off by default. Each step was tried in the game by hand, but the macro hasn't played a whole game by itself yet, so watch the first one
  - You can tick rewards to skip. The list shows their pictures after your first game, because the game only shows all cards at the end
  - The result is posted to the webhook, with a picture of the board
- **Added Jake's Workshop.** On the Crafting page, choose gear, auras or items, and the macro adds your materials at Jake's and crafts them. It needs the `jake` path. Finding and selecting recipes was tried in the game. Adding materials and crafting wasn't, because that uses them up
  - Add Everything puts in every material you have for the recipe, auras too, and you can't take them back
  - A recipe that is crafted is switched off by itself
- **Added an Eden detector.** While your character is in Limbo, the macro reads the chat and posts to the webhook when Eden appears. Eden is so rare that this couldn't be tried in the game, so the message is recognized by how the wiki describes it
  - If you want, the macro also walks to Eden and picks the contract. The walk was tried in the game. When the character falls off on the way, it starts over. Talking to Eden wasn't tried
- **Added a schedule.** On the new Schedule page you can use an item or run a task at a set time, on chosen days or once, for example potions for the admin event on Saturdays
- **Added redeeming codes.** Type one or more codes on the Items page, or use `/redeem` with the Discord bot. You get the game's answer for each code. Tried in the game with a code that was already used
- **Added clips of rare rolls.** On the Auras page, choose a rarity and your recorder's hotkey (Medal, NVIDIA ShadowPlay, Xbox Game Bar), and the macro presses it after a rare roll. Press **Press it now** to check that your recorder reacts
- **Added a daily summary.** The macro can post once a day what happened: biomes, the rarest rolls, merchants, what was bought, used and crafted, and disconnects. Turn it on on the Webhook page
- **Added offering items at the Grail of Resonance** when their biome starts, on the Items page. It needs the `grail` path. Not yet tried in the game
  - If you recorded the `grail` path a while ago, check it with **Play** on the Paths page. A recording from November didn't reach the Grail anymore
- Fixed the Grail's Resonance quests needing a button that the game doesn't have anymore
- Fixed Limbo mode staying on the island after a task that walks somewhere, like the quest board. It now goes back to Limbo
- **Run now**, the schedule and the Discord bot's `/run` now offer the same actions

## v1.2.3
- **Fixed `/inventory` and `/aura-storage` interrupting crafting.** The macro tried to open the inventory while the cauldron was still open, which can't work, and then went back to fishing. The screenshot now waits until the running task is done, whether that's crafting, the quest board or something else, and only interrupts fishing. Not yet tried in the game
  - The bot's reply says which task it's waiting for
  - Discord only lets the bot update a reply for 15 minutes. If the wait is longer than that, the screenshot goes to your webhook instead, unless **Private replies** is on
- **Fixed the cauldron being left open when something more important interrupts crafting**, like a merchant or the items for a biome. It covered the inventory and the other menus. The macro now closes it first. Not yet tried in the game
  - Interrupted crafting starts again right after the interruption, instead of after some fishing
  - Fixed everything being crafted a second time when a merchant arrived just as crafting finished

## v1.2.2
- **Fixed the macro failing to unequip your aura.** Since a game update in December, the Aura Storage opens without an aura selected. The macro thought it hadn't opened, so it walked with the aura still equipped. It now searches for the equipped aura by its name, and goes through the copies if you have more than one. Tried in the game with 16 copies of Celestial
  - Fixed the list in the Aura Storage being scrolled down by accident. The macro zooms the camera out with the mouse wheel, and sometimes did that while the storage was open. It now closes the storage first, and scrolls the list to the top before it picks an aura
  - Fixed the Aura Storage being closed again when it was slow to open
- **Fixed the trip to Captain Flarg's shop buying nothing while you still had fish to sell.** The trip after the daily reset only bought, so with few Fish Points it left with nothing. It now sells your fish first, if selling is turned on, and then buys. Tried in the game
  - The sale ends as soon as your points stop going up, instead of always clicking through every round
  - Fixed a trip that was cut off by a rejoin counting as one of the day's four trips
- **Fixed sales being skipped when the walk to Captain Flarg got stuck.** The sale after a number of catches didn't notice when the shop never opened. It now resets and walks there again, up to three times, like the trip to his shop already did. Not yet tried in the game for this sale
- Fixed the macro starting a conversation by accident when it reset the character next to an NPC. It clicked the middle of the screen, where the NPC's **Talk** button is

## v1.2.1
- **Fixed new items missing from the item suggestions.** 55 were added from the wiki, so they now show up when you type an item's name on the Items page or in the Discord bot's `/use-item` and `/inventory`. The names come from the wiki and weren't all checked in the game, so if the macro can't find one, compare it with the name in your inventory
  - Ado event: Miracle Rose, Ado's Concert Box, Ado's Fan Point, and both Concert Tickets
  - Halloween 2026: Hallow Point, Conductor Pumpkin, Soul-Scooping Shovel, Baton of Ruin, and the three Pumpkin Potion Chests
  - The nine drives for the Biome Selector
  - Fortune Spoid I, II and III, Red Moon Potion I and II, Raid Potion, Huge Fortune Potion I, Sizemin and Sizemax Potion, Video Event Potion Chest, Gear Basing, and Fish?
  - The Easter 2026 eggs, and five items from the 2025 Halloween and Christmas events
- Fixed `/aura-storage` and `/inventory` missing from the list of commands on the Discord bot page

## v1.2.0
- **Fixed the macro saying it bought things from Captain Flarg that it hadn't.** It could report thousands of potions, for example 4,602 Haste Potion III, without buying one. It misread your Fish Points after a click that did nothing, and took that as proof. Tried in the game with one Warp Potion and 285 Haste Potion III
  - A purchase now only counts when the buy button took the click and your points went down by exactly the total
  - It reads the numbers in the shop by the shapes of their digits, which is much more reliable than before
  - If it can't tell whether something was bought, it says so in the log with a screenshot, instead of counting it as bought
  - Sold-out items are recognized by the red "[ Sold Out ]" on them
  - Purchases that v1.1.0 counted by mistake stay on the Stats page, because the macro can't tell them from real ones
- **Added rejoining when Captain Flarg's buy button stops working.** The game has a bug: after one click on something you can't afford, also by hand, his buy button ignores every click until you rejoin. The macro now notices that, says so in the log and the webhook, and buys nothing from him until Roblox has joined a server again
  - Turn on **Rejoin when his buy button stops working** on the Fishing page, and it relaunches Roblox into your private server and buys the rest, at most twice a day. It's off by default and needs your private server link. Not yet tried in the game
  - The macro checks your points twice before it clicks, so it doesn't set off the bug itself
- **Added automatic Aura Storage upgrades.** On the Auras page, turn on **Buy Aura Storage upgrades every** and choose how often. It reads the price and your Coins on the screen and never clicks an upgrade you can't afford. It's off by default. Not yet tried in the game, so watch the first one
  - You can set how many Coins you need to have, how many it always keeps, the most one upgrade may cost, and how many it buys at a time
  - If a click doesn't buy anything, it saves a screenshot in `data/logs` and doesn't click again until you rejoin
  - **Run now** and the Discord bot's `/run` try it right away. What was bought is posted to the webhook (can be turned off) and counted on the Stats page
  - It needs the new Storage Upgrade button and Coins places in the Auras calibration group. The 1920x1080 windowed preset has them. With another preset, pick them yourself
- **Fixed clicks landing a little off after a relaunch.** Roblox can come back in fullscreen although your calibration was made in a maximized window, or the other way round. The macro now presses F11 to switch it back. It can't do that on macOS, or when F11 is one of the macro's hotkeys. Not yet tried in the game
- Fixed places that are new in a preset being added slightly off when Roblox was in fullscreen or still starting. They're now added once the window is the right size

## v1.1.0
- **Added automatic purchasing from Captain Flarg.** On the Fishing page, tick what to buy with your Fish Points and how many per day. The macro goes to his shop after the daily reset, and also buys when it's there to sell fish. Tried in the game with one Lucky Potion. Not yet tried there: several at once, the items further down the list, and sold-out ones
  - Potion of Bound, Warp Potion and Heavenly Potion have a daily stock, so they're bought first. If your points don't reach for one, the macro buys nothing else until they do
  - The other items have no limit. More than 1,000 of one is split into several purchases
  - It reads the name, the price and the total before it buys, and checks afterwards that your points went down. An item whose price doesn't match the list is skipped
  - **Buy now** on the Fishing page, **Run now** and the Discord bot's `/run` go there right away
  - What was bought is posted to the webhook (can be turned off) and counted on the Stats page
  - It needs the new Shop and Confirm Purchase places in the Fishing calibration group. The 1920x1080 windowed preset has them. With another preset, pick them yourself
- **Fixed Limbo being listed as a biome.** It's a separate dimension, so it's gone from every list of biomes: Biomes, item rules, Auto Roll, and the biomes that end Limbo mode. Limbo mode itself works as before
  - An interval item that was set to only run in Limbo is turned off. It never ran, and without a biome it would run in all of them
- Fixed the Fishing Shop being left open when another task took over in the middle of selling fish

## v1.0.2
- **Fixed the fish caught / Fishing Failed window being left open.** When another task came up during a cast, the window could stay open in front of it, for example in the picture from the Discord bot's `/inventory`
  - Fixed tasks starting in the moment between the end of the reel and the window opening. They now wait until it has opened (about a second), and it's closed first
  - Fixed the line staying in the water when a task started while waiting for a bite. A fish could bite during the task, and the window opened on top of it. The macro now reels the line in first
  - Almost every task now closes a leftover window before it starts, also when you run it while the macro is stopped. Before, only merchant visits and fishing itself did

## v1.0.1
- **Fixed fishing pathing not walking to the water.** A map change made the beach bigger, so the default walk ended too far from the ocean. The new spot is the notch in the shore to the left of the beach, past the small tree. If you recorded your own fishing paths, they're still used; delete them on the Paths page to get the new defaults
  - **Spawn to the water** (`fishing_spot`) is a new, shorter walk. It goes straight there instead of past Captain Flarg, where the character sometimes got stuck on a ledge
  - **Captain Flarg to the water** (`fishing_return`) ends at the same new spot
  - Tested in the game with VIP and no aura equipped. Not tested without VIP
- **Fixed NPC conversations being left open.** A conversation with Captain Flarg, Mari, the Jester or anyone else could stay on the screen after the macro was done with it. It stays there even after a character reset, and gets in the way of the next tasks
  - The macro now leaves any open conversation before almost every task, and again after the tasks that talk to someone. Before, it only checked around merchant visits and while fishing
  - Fixed it not noticing a conversation while the NPC was still talking and there were no options yet
  - Fixed it giving up right after pressing E, when it mistook the text box sliding in for an option button. This made some merchant visits and Delivery quests fail too ("dialogue options never showed up")
  - Fixed it clicking the middle of the options instead of **Leave** on some backgrounds, where it saw them as one wide button
- **Fixed the walk from Captain Flarg to the fishing spot starting at spawn.** **Play** and **Record** for **Captain Flarg -> fishing spot** on the Paths page reset the character first, so the walk started at spawn. They now start where you stand, so play **Spawn -> Captain Flarg** first. Selling fish while fishing already did this right

## v1.0.0
- **There's a tutorial.** It goes through every main feature in short steps and shows how to set each one up. Each step opens the right page, outlines the part it's about, and lists what you've already set up and what's still missing. You can change settings while you read, skip chapters, and stop at any time
  - On the first startup, the macro asks if you want to take it. If you've used the macro before, it doesn't ask, but you can start it from the new menu
- **There's a menu in the top left corner** (the button with three lines) with the tutorial and things you need often:
  - **Start**, **Pause**, **Stop** and **Exit**. Exit does the same as closing the window, so it asks about unsaved changes first
  - **Run now**, with the same actions as the Status page
  - **Test webhooks**, **Reconnect to Discord** and **Download aura data**. Reconnecting logs the Discord bot out and back in, and the bar at the bottom says how it went. It also tries again after Discord refused the bot's token, which until now took a restart or turning the bot off and on
  - **Check for updates** (below)
- **The macro can update itself.** **Check for updates** in the new menu looks for a newer release on GitHub. If there is one, it shows your version, the new version, what's new in every version since yours, and a link to the release. **Download and install** does the rest: the macro restarts as the new version, and your settings, paths and stats stay as they are
  - It also checks on every startup, and only says something when there is an update. Turn that off with **Check for updates on startup** on the General page or in the prompt
  - The download is compared with the size and checksum GitHub lists before anything is replaced. If the update fails, or the new version doesn't start, you keep the version you have
  - With unsaved changes, it asks about them before the restart. If you cancel, the new version starts the next time you open the macro, or with **Restart to update** in the menu
  - The program keeps its file name and place, so shortcuts still work. Pre-releases are only offered if you're already using one
  - On macOS, you may have to allow the three permissions again after an update. Nobody has tried updating on a Mac yet
- **Pages open in tabs.** Right-click a page on the left and pick **Open in new tab** (middle click and Ctrl+click work too), or use the + button next to the tabs. A normal click changes the current tab, so without extra tabs it works as before. Drag tabs to change their order
  - **Tabs can have their own window.** Drag a tab out of the window, or right-click it and pick **Open in new window**, for example to keep the Logs page on another screen. Drop a tab on another ClaudesMacro window to move it there. These windows have tabs and the Save settings bar too
  - The same page can be open more than once, and all copies stay the same, even before you save. Moving or closing a tab or an extra window never throws away changes
  - The macro always starts with one Status tab. On Linux with Wayland, a tab can't be dropped on another window, but **Move to main window** in its right-click menu works
- **The built-in aura list is up to date with the wiki** (537 auras). 21 are new: Entropy, the Halloween 2026 auras and the Ado collaboration auras, among others. Attorney and Verdict now have their rarities, which the wiki writes as "1/270,000" instead of "1 in 270,000"
- **The latest auras are downloaded on the first startup.** When the macro has never saved aura data, it gets the wiki's list in the background without showing anything. Without internet it keeps the built-in list and tries again on the next start. Since nobody reviews this download, it only adds auras and updates rarities. It never removes an aura or a known rarity (the wiki blanks them when an event ends). **Update from the wiki** still shows you everything first
- If you already updated from the wiki, your saved list is kept, and auras that are new in the built-in list are added to it
- **Closing the app shows that it's disconnecting from Discord.** With the Discord bot connected, the window used to freeze for a moment while the bot went offline. Now a popup with a spinner says so, and the window closes as soon as the bot has disconnected. If Discord doesn't answer, it closes after 3 seconds (it could take 6 before)
- **What the macro is doing moved to the top row**, after the Roblox status, and the tabs have the row below it. If the text doesn't fit, point at it to read all of it
- Closing a minimized window from the taskbar asks about unsaved changes too. It used to close without asking, and the changes were lost
- The page list on the left scrolls when the window is too small for it. It was cut off below Paths
- **You can type a comma in comma-separated lists.** The boxes for allowed Discord users and roles, quest tiers and the biomes of an interval item removed a comma as soon as you typed it, so a second entry only worked when pasted
- ★, ★★ and ★★★ are separate auras again. The macro treated all three as ★★★ (1 in 10,000)

## v0.8.6
- **Unequipping and Aura Storage screenshots no longer scroll the aura list down.** Before opening the Aura Storage or the inventory, the macro zooms the camera out with the mouse wheel. It did that in the middle of the screen, so when the Aura Storage was already open, or opened late, the wheel scrolled its list down instead. Searching doesn't scroll the list back up, so the first slot and the screenshot were wrong until you scrolled up by hand. The wheel now turns over the game world at the right edge of the screen, away from both windows. Not yet tried in the game

## v0.8.5
- **Using a Godly Potion works.** The macro searched the inventory for "Godly Potion (Zeus)" (or Poseidon / Hades), which lists nothing. It now searches "Godly Potion" and picks the potion by the color of its name, so their order doesn't matter: yellow for Zeus, cyan for Poseidon, red for Hades. If the one you asked for isn't there, nothing is used. The `/inventory` command finds them too. Checked against a screenshot, not yet tried in the game

## v0.8.4
- **Crafting a Godly Potion works.** The macro searched the cauldron for "Godly Potion (Zeus)" (or Poseidon / Hades), which matches nothing, because the game lists all three simply as "Godly Potion" and only the description tells them apart. It now searches "Godly Potion" and clicks the 1st (Zeus, Lord of the Sky), 2nd (Poseidon, Lord of the Sea) or 3rd (Hades, Lord of the Hell) result. The 2nd and 3rd slots are found by a fixed spacing below your calibrated "First potion slot", estimated from a screenshot and not yet tried in the game

## v0.8.3
- **A Jester visit still reaches the shop when the Item Exchanger goes wrong.** On both Jester visits since v0.8.1, the macro clicked Exchange, didn't recognize the window that opened, and gave up with "Jester's shop didn't open". The Exchanger most likely did open: the macro only looks for its title where Mari's shop has one, and the Exchanger's layout is still a guess. The window it couldn't see stayed open and swallowed E and every click after it
  - A merchant window is now also recognized by its main button ("Purchase for ..." or "Exchange") and the Exchanger's "Points in Total" line when its title can't be read. A window recognized this way is also closed after the visit
  - After the Exchanger, the macro checks that the Jester really answered E before opening the shop. If E goes unanswered twice, it clicks the window's X in case a window is still in the way, then tries again
- **A merchant window that doesn't open is saved as a screenshot.** When the shop or the Item Exchanger isn't recognized after picking its option, the macro saves `merchant-<time>-no-shop.png` or `merchant-<time>-no-exchanger.png` in the logs folder and writes what it read on screen to the log. The Exchanger has still never been recognized in the game, so this screenshot is what its calibration needs

## v0.8.2
- **Relaunching on Windows opens the right Roblox.** The macro opened the private server link through Windows, which sent it to the Microsoft Store Roblox when that was installed. Now it starts the program your browser uses for Roblox links: Bloxstrap or Fishstrap if one is set up, otherwise the Roblox client from roblox.com. It never uses the Store app. The log says which program it used

## v0.8.1
- **Merchant visits work with the Jester, and Mari no longer gets "Who are you?".** Two bugs, both found on the screenshots the macro saved after failed visits:
  - **The Jester's name wasn't read.** The text reader misses "Jester" at the size it used. The macro pressed E a dozen times, then gave up with "Nobody answered E" while the Jester's dialogue sat open. The name is now read at several sizes. Every saved Jester screenshot now reads as Jester
  - **The option buttons ran together over bright ground.** On sand, snow or a light floor, the macro saw one wide button instead of Open / Who are you? / Leave and clicked its middle, which is "Who are you?". Buttons are now found by their thin side outlines, which keep one color from top to bottom whatever is behind them. On every merchant and fishing screenshot saved since November 7, each dialogue splits into its 3 or 4 buttons (or Lime's single "..."), and none is found where no dialogue is open
  - Open is picked even when its label is misread ("Ooen", "noen"), because it's always the first option. The Jester's Exchange is always the second. A label that reads like "Who are you?" or Leave is never clicked to open a shop
- **A conversation is never left open.** It swallowed E and every click, which broke the tasks after it. The macro now picks Leave when a merchant visit ends any way but Stop: bought, nothing bought, the shop didn't open, or nobody answered. It also closes a leftover conversation or shop window before teleporting
- **Fishing gets past a merchant standing at the water.** When a merchant's conversation covers the fishing dialog, fishing leaves it and looks again instead of stopping with "not at the water"
- The Jester's **Item Exchanger** has still never opened in the game, so its calibration is still a guess. If exchanging fails, the macro says so in the log and goes on to buy from the shop

## v0.8.0
- **Screenshot your Aura Storage or item inventory from Discord.** Two new bot commands open the window, scroll its list to the top, and reply with a screenshot. Afterwards the macro clears the search box and closes the window. They run even while the macro is stopped, like `/use-item`
  - `/aura-storage`: pick the **Regular** (default) or **Special** tab. The storage is switched back to Regular afterwards, because aura unequipping expects it there
  - `/inventory`: the **Items** tab
  - Both take an optional **search**, typed into the window's search box first (names are suggested as you type), and **exact**, which only shows that exact name: `lucky potion` finds Lucky Potion but not Lucky Potion XL. Without exact, the search is typed exactly as you wrote it, so you can also type your own pattern
  - The list is scrolled with the mouse wheel in short bursts until it stops moving. When the list hits the top, the last few wheel clicks zoom the camera in a little, so the camera is zoomed out first to make up for it
  - New calibration entries: the Aura Storage's **Regular tab** and **Special tab**, and for both windows the **tab names** (read to check that the window is open) and the **list** (watched while scrolling). The 1920x1080 windowed preset adds them on the next start. They're measured on screenshots, never tried in the game, so check them with **Test** if a screenshot comes out wrong. The fullscreen preset doesn't have them yet

## v0.7.1
- **The daily login reward is claimed automatically.** After the daily reset at 00:00 UTC (7 pm EST, 8 pm EDT), the game opens the **Daily Rewards** window over the middle of the screen. The macro now looks for it 20 seconds, 2 minutes and 5 minutes after the reset, and 20 seconds after the macro starts or rejoins a server. When the window is there, it clicks Claim and closes the window, then checks that it's gone
  - It's on by default: **Daily login reward** on the Quests page, with an optional webhook screenshot and **Run now**. It's also a **Run now** action on the Status page and in Discord `/run`
  - New entries in the **Season Pass** calibration group: the window's title (read to know it's open), its Claim button and its X. The 1920x1080 windowed preset adds them to your calibration on the next start. They're measured on a screenshot where the reward was already claimed, so check the Claim button with **Test** if a reward doesn't get claimed
  - The Stats page counts **Daily login rewards claimed**
- **The Discord bot goes offline as soon as you close the macro.** Closing the macro used to leave the bot looking online in Discord for about a minute. It now disconnects properly first, which can make closing take up to 3 seconds longer. Turning the bot off in its settings disconnects the same way. If the macro crashes or is ended from Task Manager, Discord still takes about a minute to notice

## v0.7.0
- **Linux and macOS builds.** The macro now also runs on Linux with the Sober client and on macOS with the Roblox client, with the same pages and settings. Every release has a download for each system: the `.exe`, a `.tar.gz` for Linux (x64) and a zipped `ClaudesMacro.app` for macOS (Apple Silicon and Intel). The README's new **macOS and Linux** section has the setup
  - **Linux**: needs an X11 session (Sober is an X11 window; in a Wayland session only part of the macro works, and the Status page says so) and Tesseract for the features that read text. Logs come from Sober's `sober_logs` folder, and relaunching opens your private server link through Sober
  - **macOS**: needs the Screen Recording, Accessibility and Input Monitoring permissions (the Status page lists the missing ones) and Tesseract. The app isn't signed by an Apple developer account, so the first start has to be allowed in System Settings. Settings are kept in `~/Library/Application Support/ClaudesMacro`
  - **These builds are new and barely tried.** Nobody has run the macOS build on a Mac yet. The Linux build was tested with a stand-in for Sober, not with the game. The calibration preset and the fishing paths were made on Windows, so check every calibration group with **Test** first
- Nothing changes on Windows
- **Relaunch** page: "Wait for RobloxPlayerBeta to start" is now "Wait for Roblox to start"

## v0.6.0
- **Biome items are set up per biome.** On the Items page, pick a biome and press **Add biome**: a window opens where you list the items to use when that biome starts, with how many of each. **Edit items** opens it again later. Items are used from top to bottom; drag the dots on the left of a row to change the order. A biome (or a single item) can be switched off without removing it. Each biome is in the list once, so the Add list only offers biomes that aren't there yet. Your existing biome rules are moved over on the first start, grouped by biome in the order they had
- **Interval items can be reordered** the same way, by dragging. Each rule keeps its timer when it moves
- **Each craft has its own interval.** The Crafting page has an **Every (min)** column instead of one "Craft every" setting (your crafts start with the interval you had). The checkbox is now **Craft on a schedule**. Crafts that are due at the same time are done in one trip to the cauldron, and a craft that comes due while another is waiting to start joins that trip. **Run now** still crafts every ticked job
- **Aura updates from the wiki are reviewed before they're saved.** **Update from the wiki** (Auras page) downloads the list and opens a window with the auras that would be added, removed or changed (rarity, native biome, spelling), with the old and new rarities. Untick anything you don't want and press **Apply**, or **Reject all** to keep the aura data as it is. A download that returned only part of the wiki can no longer wipe out auras without you seeing it
- On the Status page, the **Limbo** row is now called **Dimension** (it shows "in Limbo" or "on Sol's Island")

## v0.5.3
- **Merchant visits try harder to reach the merchant.** A visit could end right after the teleport because pressing E got no answer. The macro now closes the inventory a second time after the teleport (it can come back by itself), and tries E from four camera positions instead of two before giving up
- **Discord now says when a visit ends without a purchase**, and why: no Merchant Teleporter, no merchant on the island, nobody answered, or nothing bought. When nobody answers, the message includes a screenshot, and two screenshots are saved in `data/logs`

## v0.5.2
- **Fixed most caught fish counting as "the fish got away".** As the reel minigame closes, the game greys out the catch bar, and the macro read the grey bar as empty, so only about 1 catch in 5 was counted. A full bar that turns grey at the end now counts as a catch
- Everything that uses the count is corrected with it: **Fish caught** on the Stats page, the daily fishing quests, and **Sell after ... catches**, so the first sell trip will come much sooner than before. Catches missed by earlier versions aren't added to your total

## v0.5.1
- **Fixed crafting never pressing Craft.** The macro clicked the X on the Add Ingredients window between **Add Everything** and **Craft**. That closed the window with the Craft button on it, so the ingredients went in but nothing was crafted. It now clicks Add Everything, then Craft, and only then the X. Each cycle opens the window again with **Open Recipe**, so every cycle of a job gets crafted
- The calibration entry **Add confirmation close/cancel** is now called **Add Ingredients close (X)**. The **Recipe button** is now required for crafting, because Add Everything and Craft are on the window it opens

## v0.5.0
- **Automatic merchant purchasing.** On the Merchants page, turn on **Visit merchants when they arrive** and tick what to buy from Mari, the Jester and Rin (every item each of them can stock, with the wiki's prices). When a merchant is detected, the macro resets your character, uses your **Merchant Teleporter**, presses E, clicks through the dialogue, opens the shop and buys. Everything is checked on screen first:
  - The dialogue box has to name a merchant, and the shop window's title has to show, before anything is bought
  - Each of the shop's 5 items is clicked and its name read. With the amount at 1, the price on the Purchase button has to match the list for that item, so a misread name (like "Lucky Potion" for "Lucky Potion L") is never bought. The log says what was read when an item is skipped
  - **How many** per item: a number, or 0 for as many as the shop sells (Set to Max). It never asks for more than "Stock Left", and checks that the price follows the amount it typed
  - A purchase only counts when the stock went down afterwards. When it didn't (not enough coins or points), the log says so
  - **Jester's Item Exchanger**: tick biome items to give the Jester for Dark Points before buying from him, with how many to keep (e.g. Void Coins for the Oblivion Potion). The points per item and how many you have are checked the same way
  - One visit per arrival. With no Merchant Teleporter in the inventory, the game saying "There's no merchant spawned.", or nobody answering E (a false detection, or the merchant already left), the macro logs it and carries on with its other tasks. Merchants leave after 3 minutes, so a visit that can't start within 2.5 minutes of the arrival is skipped
  - What was bought and exchanged is posted to the webhook (optionally with a screenshot of the shop) and counted on the Stats page. Afterwards the macro goes back to its idle activity (back into Limbo, or walks back to the fishing spot)
  - **Run now** on the Merchants and Status pages (and `/run` in Discord) visits whichever merchant is on the island
  - New **Merchants** calibration group: the NPC name in the dialogue box, the shop's title, item name, Stock Left, amount box, Set to Max, Purchase button, row of item buttons and close button, plus the Item Exchanger's Set to Max and points. They're measured on Mari's dialogue and shop, and the 1920x1080 windowed preset adds them to your calibration on the next start. The Item Exchanger entries are placed from the wiki's screenshot of it, so check them with the Test buttons when the Jester comes
- **Fixed one merchant arrival being announced again every 10 minutes** with Chat OCR detection. The arrival line stays in the chat until newer messages push it out, so once **Ignore repeats** ran out, the same line counted as a new arrival (one Mari could be announced 4 or 5 times, ~10 minutes apart). The macro now counts each merchant's arrival lines in the chat and only reports a merchant when a new line shows up. Lines that are already in the chat when the macro starts or joins a server aren't reported
- Merchants are now detected when notifications or automatic purchasing are on (before, only with notifications on)

## v0.4.4
- **Fixed the same Quest Board quest being tracked several times.** When the board has fewer than 5 quests (for example right after the macro dismisses one), the right arrow loops back to the first quest, so the macro's 5-slot pass sees the same quest again. Since v0.4.2 each repeat was counted as another accepted quest, so one accepted "Delivery III" could show up as 4 (more than the game's limit of 3). An accepted quest already counted on a visit is now recognized as the same quest ("again (the board wrapped around) -> already counted" in the log), and the macro never starts tracking a 4th accepted quest. Copies saved by earlier versions are dropped on the next board visit
- Quests left on the board are no longer listed twice in the visit summary when the board loops around

## v0.4.3
- **The chat can stay open while the macro runs.** Walks no longer close the chat before starting. It's only closed for a moment where it covers something the macro has to click, then opened again. This also keeps chat-based merchant detection working, since it reads the chat
- **Fixed the Collections menu staying open when the chat was open.** Before every walk the macro opens and closes the Collections menu to reset the camera, but the chat window covers the Collections [Exit] button. The macro now closes the chat first, exits the Collections menu, tilts the camera, and then reopens the chat. Other tasks can't interrupt this step, so the chat isn't left closed (only Stop can leave it closed)
- **Fixed the aura unequip clicking the quick-chat button.** With the chat open, the quick-chat button sits right on the middle of the Aura Storage button. The macro now clicks the Aura Storage button's bottom-right corner, which is clear of quick chat whether the chat is open or not. If the storage still doesn't open, the macro closes the chat, clicks the calibrated point and reopens the chat ("The Aura Storage didn't open; trying again with the chat closed" in the log)
- Fixed a character reset typing into the chat. If the chat box had the keyboard (for example you clicked into it and walked away), Esc only released the chat box, and the reset's "r" and Enter were sent as a chat message instead of resetting. The macro now clicks the middle of the screen before resetting, which takes the keyboard away from the chat
- Checking whether the chat is open now also recognizes the "Friends" tab, and tries reading the tabs at a second size before deciding. Without text reading (OCR), the macro leaves the chat as it is

## v0.4.2
- **Fixed fishing casting and then never reeling.** The 1920x1080 windowed preset put the fishing points a few pixels away from where the game draws them. The bite pixel landed inside the hollow of the minigame's diamond icon, which never turns white, so the macro cast and then waited until it gave up (and the reel bar color sample was above the bar). Fishing is rebuilt from screenshots of the game, with checks that don't depend on hitting exact pixels:
  - Before casting, the macro checks that the Fishing dialog shows the **Fish** button, and after clicking it, that the button turned into **Exit**. It goes by the button's text and outline, which look the same whatever shows through the see-through dialog (a snowy island, night, Blood Rain). If the dialog isn't there (for example the walk didn't end at the water), the log says so and saves a screenshot in `data/logs`, instead of clicking at nothing
  - A bite is recognized by the minigame's diamond icon together with the reel bar. Both are searched for around the calibrated spot, so a calibration a few pixels off no longer breaks it
  - Reeling follows the bar: every frame the macro finds the bar (the box slides into place when it opens), the tip (the arrow above the bar) and the target zone. A click lifts the tip about 40 px and it sinks on its own, so the macro clicks whenever the tip drops into the lower part of the zone, and waits until the screen shows the lift before clicking again. In simulations built from recorded reels it keeps the tip on the zone about as well as reeling by hand. Reeling stops when the minigame closes
  - The reel box, its frame and the empty bar are see-through, so a bright aura effect behind them (like a glowing red cross) tints them. The macro finds the bar by its contrast with what's around it, so such effects don't stop it from reeling
  - After each reel the macro closes the result window ("Fishing Failed" or the catch) with its X. That window stays open until it's closed, even through a character reset, and hides the Fishing dialog, so one left open by an interrupted cast is also closed before walking to the water and whenever the Fishing dialog seems to be missing
  - A fish counts as caught when the progress bar under the reel bar is at its red line as the minigame ends. Each cast is logged with the result, the progress at the end and the best progress, how much of the time the tip stayed on the zone, and how many clicks there were and how many of them visibly lifted the tip
  - When a fish gets away, the macro saves that reel (at most one every 30 minutes) as screenshots plus what it read from each in `data/logs/fishing-reel-<time>`, so a problem can be looked at without recording the screen. If none of its clicks moved the bar, the log says to move **Mouse park point while reeling**, where the clicks go
- New Fishing settings: **Time between reel clicks** (the shortest gap between two clicks, default 70 ms) and **Stop reeling after** (a safety limit, default 20 s). They replace Advanced detection, Bar color tolerance, Reel time and Clicks per burst, which only worked with the old minigame
- Calibration: **Reel bar color sample** is gone (no longer needed), **Bite indicator pixel** is now **Reel icon** and **Reel bar region** is now **Reel bar**. Both 1920x1080 presets have corrected values for them. Calibrations made with the old preset keep working, so there's no need to calibrate again
- **Fixed the aura unequip before walks putting the aura back on.** The macro clicked the first aura in the Aura Storage and its Equip/Unequip button, then waited 4 seconds for Roblox's status to say no aura was equipped. That status updates much later, so the macro always tried a second time, and the second click on the same button equipped the aura again ("Aura still equipped after unequip; retrying once" / "Could not verify the aura was unequipped" in the log). Now the macro reads the button itself: it clicks only when it says **Unequip**, checks that it turned into **Equip**, and never clicks it while it says Equip. If the selected aura isn't the equipped one, it selects the first aura (the equipped one is listed first) and looks again; if that says Equip too, no aura is equipped. It also checks that the Aura Storage opened and closed. If the unequip fails before a walk, the log says why and the walk goes ahead
- **Fixed Quest Board quests staying tracked after they were claimed or dismissed.** The macro only stopped tracking a quest when it claimed or dismissed it itself, or once it was 24 hours old. A quest you claimed or dismissed by hand kept holding one of the 3 slots, and an accepted Delivery quest kept getting walks to its NPC (e.g. Jake for a Delivery V that was already handed in). Now, after a board visit where every slot was read, quests the board no longer shows as accepted stop being tracked, and the log names them. If a slot couldn't be read, only quests older than 24 hours are dropped, since the quest might be in that slot
- A board slot now only counts as an accepted quest when it shows a Claim button. Before, every slot whose name matched an accepted quest was treated as that quest, so when the board showed several quests with the same name (like three "Delivery III" next to the one you accepted), the others were all reported as "in progress" and never accepted, dismissed or left on purpose

## v0.4.1
- **Recorded walks are much more precise.** Keys were timestamped with the Windows system tick, which only moves every 15.6 ms, so every key in a recording could be up to 15.6 ms off. Recordings now keep each key to the microsecond. **Record your paths again** to get this: paths recorded before v0.4.1 keep their old, rounded timing
- Walks now press each key on time even while Roblox keeps the CPU busy. Playback could wake up late under load (in a test with every CPU core busy, keys were 27 ms late on average and up to 58 ms, a different amount for each key); it now runs at top priority and presses keys within a fraction of a millisecond of their recorded time. Keys that change at the same moment are pressed together
- The aura equipped while recording is now saved with the path. When a walk starts with a different aura equipped, the log warns, because auras that change walk speed make the walk end up somewhere else. The **Saved paths** list shows the aura each path was recorded with
- **Fixed daily quests and Delivery quests never being done if you calibrated before v0.4.0.** v0.4.0 added 7 entries to the 1920x1080 windowed preset (the 3 daily quest text regions, the daily Reroll button and its text, and the 2 NPC dialogue entries), but you only got them by applying the preset again, which replaces all your calibration. Without them the macro never read your daily quests and skipped every delivery. Now, the next time the macro sees the Roblox window, it adds the entries that are new in the preset you applied. It doesn't change anything already calibrated, logs which entries it added, and never adds back an entry you cleared on purpose
- Fixed daily quests with an "a" in their name not being recognized. The game's quest font draws "a" like "o", so "Craft Haste Potion I" was read as "Croft Hoste Potion I" and the macro decided it couldn't do it. Those letters are now put back ("Craft", "Haste", "Play", "Rainy", "Sand Storm"...)
- A finished daily quest is now recognized by its full progress bar, because the small "0/5" counter under it is often misread. A misread counter also no longer changes which quest the macro thinks it is, which could have made it do the same quest twice (e.g. use another 5 potions)
- When an accepted Delivery quest can't be handed in, the log now says why (the NPC's path isn't recorded, the NPC dialogue isn't calibrated, or the NPC is a merchant like Mari) instead of skipping it silently

## v0.4.0
- **Daily quests** are now done, not only claimed. Each run reads the 3 quests and handles each by its type, set on the **Quests** page with **Do**, **Reroll** or **Skip**:
  - **Do**: Roll N times, Play N minutes, Play in a biome, Roll a specific aura and Collect N potions (with auto-collect from VIP+ or the Item Collector) finish through normal play. **Use N Lucky/Speed Potions** uses them from your inventory. **Craft <potion>** walks to Stella's cauldron and crafts one. **Catch N fish** walks the `fishing_spot` path and fishes until N are caught (or leaves it to fishing when that is the idle activity). **Complete obby N times** plays the new optional `obby` path N times
  - **Reroll**: rerolls the quest only when the game shows a reroll as available ("Reroll Quest (1/1)"). When the button says **Buy Reroll** or the count is 0, the quest is left undone. **Use at most N rerolls per day** (default 3) lets you keep some for yourself
  - **Skip**: leaves the quest alone
- Defaults: Obby and specific-aura quests are set to Reroll, everything else to Do. Quests the macro can't read are left alone
- **The macro never pays Robux for a reroll.** It reads the reroll button before clicking and never clicks Buy Reroll. It also checks for Roblox's purchase prompt before every click in the quest window and right after every reroll. If one is open, it closes it with the X (never Buy). If the prompt can't be closed, the macro stops and sends a Discord alert, because the prompt's Buy button covers the quest rows
- Daily quest progress is saved per day in `data/dailies.json`, so nothing is done twice. The day changes at 00:00 UTC (9 am KST), when the game refreshes the quests. A helper that fails (e.g. no potions in the inventory) is tried again 2 hours later. Fish caught and obby runs are counted across runs, so an interrupted one picks up where it left off
- The **Quests** page lists today's quests and what the macro is doing about each
- New calibration entries in the **Quests** group: **Daily quest 1/2/3 text (OCR)**, **Daily quest Reroll button** and **Reroll button text (OCR)**. The 1920x1080 windowed preset includes them. If you already calibrated, set these 5 by hand, since applying the preset replaces all your calibration
- New optional path slot on the **Paths** page: `obby` (spawn -> through the obby to the finish)
- Accepted **Delivery** quests from the Quest Board are now handed in. After each Quest Board visit, the macro walks to the NPC (Lime, Stella or Jake), presses E and clicks through the dialogue until the options appear. It then picks the last option, however many there are, and repeats if more dialogue follows. Until now Delivery quests were accepted but never delivered, so they sat there until they expired after 24 hours
- The two **NPC dialogue option** points are replaced by **NPC dialogue box** (where "Click to skip" is) and **NPC dialogue option buttons (whole row)** (a box over the row of option buttons, not including Auto roll / Roll / Quick roll below). Both are in the 1920x1080 windowed preset
- **Stella's cauldron** now opens with one press of F, and the macro checks that it opened before clicking anything. If it didn't, it presses F one more time, then stops with a message to check where the `stella_cauldron` path ends. The check uses the **Auto Add button color** region; without it, the macro presses F once and carries on

## v0.3.1
- You can now set more than one webhook. On the **Webhook** page, **Add webhook** adds another URL and **Remove** deletes one. Every message (biomes, merchants, auras, status messages, stats) is sent to each webhook, so you can post to several channels or servers at once
- **Send test message** now tests every saved webhook and says which ones failed
- Your existing webhook URL is moved into the new list automatically the first time v0.3.1 loads your settings
- In Discord, `/settings set` changes the whole list (comma-separated URLs). The URLs stay masked in Discord and in **Show changes**
- The build workflow now publishes a release automatically when a push to `main` adds a new `## vX.Y.Z` section to this changelog (a version like `0.4.0-beta.1` becomes a pre-release). It stops with an error if that version doesn't match the one in `Cargo.toml`, and skips versions that are already released. Running it by hand with a version number still works as before

## v0.3.0
- Added an optional **Discord bot** for controlling the macro from Discord with slash commands (Notifications > **Discord bot**, off by default). The bot runs inside ClaudesMacro and connects out to Discord, so no ports need to be opened. Its replies are embeds in the same style as the webhook messages. Commands:
  - `/status`: what the macro is doing (Roblox state, biome, aura, current task, accepted quests, recent events), optionally with a screenshot
  - `/start`, `/pause` and `/stop`
  - `/run`: any of the **Run now** actions (daily quests, season pass, quest board, close quest board, crafting, unequip aura, Auto Roll check, reset character, enter Limbo, relaunch). The reply changes from Queued to Running to done or failed, with an optional screenshot at the end
  - `/use-item`: use an item, with item name suggestions
  - `/stats`: session or lifetime stats
  - `/screenshot` and `/logs`
  - `/settings view` shows one settings page. `/settings set` changes one setting and saves it right away, with suggestions for the setting and its value. The bot's own settings and calibration can only be changed in the macro's window
- Only the bot's owner and the users and roles listed on the **Discord bot** page can use the commands. Everyone else gets "Not allowed". **Private replies** makes the replies visible only to the person who used the command
- Settings changed from Discord show up in the window right away, and your unsaved edits are kept
- The bot token and the webhook URL are masked in **Show changes** and never shown in Discord
- Added a GitHub Actions workflow that runs the tests and builds the Windows exe on every push. Running it by hand with a version number (optionally as a pre-release) publishes a GitHub release with `ClaudesMacro-vX.Y.Z-win-x64.exe` attached
- Release notes are now taken from this changelog: a release uses the section for its version, and the workflow stops with an error if that section is missing
- Added Dependabot, which checks weekly for updates to the Rust crates and the GitHub Actions the workflow uses

## v0.2.1
- Fixed the Quest Board misreading some quest names (e.g. "Hell Breakthrough" read as "Hell Breol<through"). A misread name is now matched to the closest known quest name, and the log shows the correction (`OCR read 'Hell Breol<through' -> 'Hell Breakthrough'`). If a name still can't be read, the macro reads it again using only the white title text. Breakthrough quests now get their biome even when the name was misread, and quests saved under a misread name in `data/quests.json` are corrected when the macro starts
- Fixed the Quest Board trying over and over to claim accepted quests that weren't finished. A greyed-out **Claim Rewards** button is no longer treated as claimable. After clicking Claim, the macro checks that the quest actually left the slot before counting it as claimed. If it didn't, the quest stays tracked as in progress
- Quests that already show a Claim button but that the macro wasn't tracking (accepted by hand, or tracking was lost) are now tracked from that visit on, instead of the macro trying to accept them again

## v0.2.0
- Item searches now match the exact item name only (`^Item Name$`), so a similar item (e.g. "One-time Biome Randomizer" when using "Biome Randomizer") can no longer land in the first slot and get used by accident. The same applies to the potion search when crafting
- Fixed the Item column in **Use items when a biome starts** being too narrow (same fix for the interval rules)
- Fixed the Calibration sections collapsing when a pick finished
- Added a **Show changes** button next to Save settings / Revert. It lists every changed setting, grouped by page, with the saved value on the left and the unsaved one on the right, plus an **Open page** button for each group. A **Config file** tab at the top switches to a side-by-side diff of the config file instead
- Item name suggestions cleaned up using the wiki:
  - "Heavenly Potion I" and "Heavenly Potion II" are replaced by **Heavenly Potion**
  - Wiki group pages are split into the real items: Runes (Rune of Wind ... Rune of Everything), Candies, Boost Modules (Boost Module - V1 to V4), Potion Gift Boxes, Sea Pearls (Sea Pearl, Abyssal Sea Pearl), Talismans, Lanterns, Tickets, Fisherman Chests, Potion Ice Boxes and Summer Random Boxes
  - Removed entries that are not items: Quest Board, Lime (an NPC), Items (the wiki's index page) and Easter Eggs (map-spawned event eggs)
- Closing the window with unsaved changes now asks first: Save and exit, Exit without saving, Show changes or Cancel
- Paths can now have a **Camera turn** (Paths page) that spins the camera around your character after the usual camera alignment, saved into the recording and repeated when it plays. **Spawn -> Quest Board** defaults to a half turn (360 px), because the Quest Board can't be opened with the default camera. A **Test** button runs the alignment + turn without recording so you can check the direction
- Fixed the File column on the Paths page being too narrow
- Fixed recording or walking a path (e.g. Spawn -> Quest Board) with aura unequip on getting stuck in first person with the aura storage open. The macro no longer scrolls the mouse wheel inside the aura storage, and zooms out a little before opening it
- The Quest Board no longer dismisses quests you didn't set to **Dismiss**. Quests it can't do yet (paths/calibration missing, tier not in the allowed list, or a name it couldn't read) are now left on the board, and it takes the ones it can do. The rest get picked up on a later visit once they're doable. Player Hunt is still always dismissed
- The Quest Board now accepts at most 3 quests at once (the game's limit). Once 3 are accepted, the rest stay on the board until one is claimed or dismissed
- Accepted quests that still aren't completed 24 hours after the macro accepted them are dismissed on the next Quest Board visit. Accepted quests are saved to `data/quests.json`, so the 3-quest count and the 24h timer carry over when you restart the macro. The Status tab shows how long each accepted quest has left
- Fixed the Quest Board UI staying open after a visit, which also blocked resetting. The board's **Close button** (Calibration > Quest Board) is now required, and the macro closes the board after every visit, even one that failed or was cut short by a higher-priority task. It checks that the board actually closed and clicks again (up to 3 times) if it didn't. If a visit is stopped halfway, the next character reset closes the board first. A **Close board** button next to the Quest Board's Run now closes it by hand

## v0.1.2
- Added an **About** tab with credits and the version

## v0.1.1
- Removed the "The Truth" biome. It only exists in timeless-rng, not in Sol's RNG, so it no longer shows up in the biome lists or the per-biome notification settings
- Saved settings for biomes that were removed are now cleaned up automatically when the settings load
