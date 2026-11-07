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
