# Savebridge

Move your game saves between **Steam** and **Xbox PC** (Game Pass / Microsoft
Store), in either direction. It can also add saves you downloaded, and convert
some **PlayStation** saves. For Windows 10 and 11.

## Get started

1. Download the ZIP from the [latest release](../../releases/latest).
2. Unzip it and start `Savebridge.exe`. There is nothing to install.
   The app isn't signed, so Windows may warn you: choose **More info**, then **Run anyway**.
3. Start the game once on the store you want to copy to, then close it.
4. Pick the game in Savebridge and press the green button. You see what will
   change before anything is written.

After copying to Xbox, start the game online so the save uploads. If Xbox asks
which save to keep, choose the one on this PC.

**Your old saves are safe:** Savebridge backs up everything before changing it.
Undo a copy under **Backups**.

## Games

✅ means a save copied from Steam loaded in the Xbox version. Copying from Xbox
to Steam works for all of them, but is only tested with made-up saves.

| Game | Steam → Xbox | PlayStation (experimental) |
|---|---|---|
| Beast of Reincarnation | ✅ | |
| BioShock 2: Legacy Edition (Remastered) | not tried in the game yet | |
| BioShock Infinite | ✅ | |
| Call of Duty: Black Ops II (campaign) | ✅ | |
| Call of Duty: Ghosts (campaign) | ⚠️ loads, but mission select doesn't come along | |
| CONTROL Resonant | ✅ | PS5 |
| Crimson Desert | ✅ | PS5 |
| Cuphead | ✅ | |
| Darksiders Genesis | ✅ | |
| Destroy All Humans! (2020) | ✅ | |
| Dispatch | ✅ | |
| FINAL FANTASY VII REBIRTH | ✅ | PS5 |
| FINAL FANTASY VII REMAKE INTERGRADE | ✅ | PS4, PS5 |
| Halo: Campaign Evolved | ✅ [needs an extra tool](research.md#halo-campaign-evolved-steam--xbox-verified-in-game) | |
| Kingdom Come: Deliverance II | ✅ | PS5 |
| KINGDOM HEARTS HD 1.5+2.5 ReMIX | ✅ | PS4, PS5 |
| KINGDOM HEARTS III + Re Mind | ✅ | PS4, PS5 |
| METAL GEAR SOLID Δ: SNAKE EATER | ✅ | |
| MOUSE: P.I. For Hire | ✅ | |
| Onimusha: Way of the Sword | ✅ | |
| Samson: A Tyndalston Story | ✅ | |
| SILENT HILL 2 (2024) | ✅ | |
| The Blood of Dawnwalker | ✅ | |
| The Witcher 3: Wild Hunt (next-gen) | ✅ | PS4, PS5 |

Missing a game? [Ask for it](../../issues/new/choose).

## PlayStation

PlayStation saves are locked to the console. Savebridge can only convert saves
that were already **decrypted**, for example with Garlic SaveMgr, Flan Saves or
Apollo on a jailbroken console. No converted save has been tried in a game yet,
so [tell us](../../issues/new/choose) how it goes.

- **To PC:** use **Import a save** on the game's page and pick the exported folder or ZIP.
- **To PlayStation:** choose **Copy to PlayStation** in the game's menu and pick
  an export from your console. You get a new folder to import with the same tool.

## Achievements

Copied saves don't block achievements, but usually you only unlock what you do
after loading the save. [More about this](research.md#8-achievements-title-managed-and-event-based).

## More

- [Community saves](saves/README.md): use saves of other players, or share yours.
  Each one is scanned for malware.
- [How saves work](research.md): the formats, game by game.
- **Command line** (Python 3.10 or newer): `python -m savebridge -h`
- **Tests**: `python -m unittest discover -s tests -t .`, and `cargo test` in `app`
- **Build the app**: `app\package.ps1` (needs Rust and Visual Studio's C++ tools)

Savebridge is an unofficial fan project, not affiliated with Microsoft, Valve,
Sony or any game publisher. Use it at your own risk, and not to cheat online.
[MIT license](LICENSE), [third-party notices](THIRD_PARTY_NOTICES.md).
