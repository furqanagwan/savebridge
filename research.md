# How Xbox PC saves work: research notes

What converting 24 games between Steam and the Xbox PC app has shown about
how Xbox PC (Game Pass / Microsoft Store) games store saves, how that differs
from Steam, and what it takes to move a save across. The first half covers
general findings; the second half is a per-game reference.

Contents

1. [Where Xbox PC saves live](#1-where-xbox-pc-saves-live)
2. [The WGS format](#2-the-wgs-format)
3. [Cloud sync: rules learned the hard way](#3-cloud-sync-rules-learned-the-hard-way)
4. [How games map files to containers](#4-how-games-map-files-to-containers)
5. [How Steam and Xbox save bytes differ](#5-how-steam-and-xbox-save-bytes-differ)
6. [Account binding](#6-account-binding)
7. [Progress kept outside the save](#7-progress-kept-outside-the-save)
8. [Achievements: title-managed and event-based](#8-achievements-title-managed-and-event-based)
9. [Reading Xbox profile, games and achievements](#9-reading-xbox-profile-games-and-achievements)
10. [Capcom RE Engine (DSSS) encryption](#10-capcom-re-engine-dsss-encryption)
11. [Other practical findings](#11-other-practical-findings)
12. [Per-game reference](#12-per-game-reference)
13. [Hard cases](#13-hard-cases)

---

## 1. Where Xbox PC saves live

Almost every Xbox PC game saves through the GDK's **XGameSave** API, which
Windows stores in the game's package folder:

```
%LOCALAPPDATA%\Packages\<package family name>\SystemAppData\wgs\<XUID>_<SCID>\
    containers.index
    <folder GUID>\container.<N>
    <folder GUID>\<blob GUID>
```

- `<XUID>` is the Xbox user ID as 16 hex digits and `<SCID>` the title's
  service configuration ID. One folder per Xbox profile that has played. An
  account can have **more than one** folder for a game (an old, empty cloud ID
  next to the live one); pick the one whose index lists the game's containers.
- The folder only appears after the game has been started once on that
  profile, so every Xbox write needs "launch the game once" first.

Variations seen:

| Where | Games | Notes |
|---|---|---|
| `wgs` containers only | most | the standard case |
| `wgs` **plus** `SystemAppData\xgs\<XUID>_<id>\<container>\<blob>` | Black Ops II, FF7 Rebirth, BioShock 2 and Infinite | "XGameSaveFiles": plain-file copies the game reads first. Both copies must be written, or the game loads the stale one. |
| `wgs` **plus** a copy in the install folder | CoD: Ghosts (`<drive>:\XboxGames\<game>\Content\players2\<decimal XUID>\`) | the game keeps its own mirror and prefers it |
| plain files, no `wgs` | Destroy All Humans! (2020) | the Xbox build writes the same per-PC folder as Steam, so no cloud sync |

### Finding where games are installed

- **Steam**: `steamapps\libraryfolders.vdf` lists every library;
  `steamapps\appmanifest_<app id>.acf` in one of them names the game's
  `installdir` under `steamapps\common`.
- **Xbox (GDK games)**: each drive with Xbox games has a hidden `.GamingRoot`
  file: `RGBX`, a u32, then the games folder as UTF-16 (`XboxGames` by
  default). Every game there has a readable `Content\appxmanifest.xml` whose
  `<Identity Name="...">` is the package name, while the executables beside it
  stay locked. These games are **not** listed in the per-user AppModel package
  registry (`HKCU\Software\Classes\Local Settings\...\AppModel\Repository\Packages`,
  `PackageRootFolder`), which only covers ordinary Store apps.
- The `Packages\<package family name>` folder (and its saves) stays behind when a
  game is uninstalled, so "has Xbox saves" and "is installed" are separate facts.
- `<drive>:\XboxGames\GameSave\` also exists, with `wgs` and a `pgs` folder of
  per-user sync manifests (`u_<XUID>_<title id>\<version>.json`: chunk GUIDs,
  sizes, upload progress). None of the supported games uses it.

## 2. The WGS format

**`containers.index`** (version 14): a header (version, entry count, a
FILETIME of the last change, flags) and one entry per container:

| Field | Meaning |
|---|---|
| name | UTF-16, followed by a display name: the same again, or empty in games with an `xgs` copy |
| ETag | the cloud's version tag; empty for a container never uploaded |
| container number `N` | which `container.N` manifest is current (bumped on every write) |
| state | 1 synced, 2 modified locally, 3 deleted, 5 created locally |
| folder GUID | the directory holding the manifest and blobs |
| FILETIME | last write |
| reserved | 0 for what was written on this PC. Seen as 1 for containers that Windows had downloaded from the cloud; it became 0 when Windows changed one |
| size | total bytes of the container's blobs |

The header flags include a **FullyUploaded** bit (bit 1).

**`container.N`** (the manifest) lists the container's blobs: a small header,
then one 160-byte entry per blob:

```
128 bytes  blob name, UTF-16, NUL padded
 16 bytes  cloud GUID  - the blob's identity in the cloud copy
 16 bytes  disk GUID   - the file name of the blob in the folder
```

A blob's bytes are the file named after its disk GUID. Blob names are the
game's own (e.g. `Data`, `lobby`, `SaveData001Slot`).

## 3. Cloud sync: rules learned the hard way

The Xbox app uploads changes while a game is running, based on the index
state and the manifest GUIDs. Writing them wrong does not corrupt anything
locally, but the app gets stuck on "Synchronizing" forever.

- **A new blob gets cloud GUID = all zeros.** The service assigns one on upload.
- **A replaced blob keeps its previous cloud GUID.** Only the disk GUID (and file) changes.
- **Never set cloud GUID = disk GUID.** Doing that stalled sync indefinitely
  (METAL GEAR SOLID Δ). Rewriting the manifests with the rules above fixed it immediately.
- **Never invent an ETag.** Keep the existing one; leave it empty for new containers.
- Mark new containers **5 (created)** and changed ones **2 (modified)**, move
  the index FILETIME forward, and clear **FullyUploaded**.
- Write a new `container.N+1` and blob files, then switch the index, then
  delete the superseded files. Never edit a live blob in place.
- **The upload happens only while the game runs.** Launch online, wait at the
  menu, quit from the menu. If the game's process hangs on exit (seen with
  Onimusha), the upload waits until the process is ended in Task Manager.
- If the Xbox app reports a conflict, keep the copy on this PC.
- **The newest save can be missing in `wgs`.** In games with an `xgs` copy, the
  game writes only there, and Windows takes the changes into `wgs` after the game
  has ended. For one session of BioShock 2, that took 55 minutes. Savebridge
  therefore reads both, and when it writes, it also takes what is newer in `xgs`
  into `wgs`. Its entries are the same as those Windows made for that session,
  field by field.

Restoring a backup follows the same rules: Savebridge writes the backed-up
saves back as new versions instead of unzipping old files over new ones, which
would bring back stale ETags.

## 4. How games map files to containers

| Pattern | Games |
|---|---|
| One container per save file, one blob `Data` (the Unreal Engine default) | Samson, Dispatch, Beast of Reincarnation, SILENT HILL 2, FF7 Remake / Rebirth, METAL GEAR SOLID Δ (container names add a random suffix) |
| One container per save, several blobs (one per file) | Crimson Desert (`slot<N>`: `lobby`, `save`), CONTROL (`slot-<N>`: one blob per save-point part), The Blood of Dawnwalker (`Data`, `Meta`, `SaveIcon`) |
| Several containers per save, one blob `data` each | BioShock 2 (`BIO2_SaveGames/<name>.bsh` and two in `BIO2_SaveGames/<name>/`) |
| One container, every file a blob | Cuphead (`GameSaveContainer`), MOUSE: P.I. For Hire (`MouseContainer`), Black Ops II (`players`), Ghosts (`Gamerprofile_gdk`) |
| Container named after the Steam sub-folder | Kingdom Come: Deliverance II (`saves/playline<N>`, one blob per `.whs`) |
| Container and blob both named after the file | Capcom RE Engine (`data001Slot.bin` → container and blob `SaveData001Slot`) |

When several saves share a container, writing one must keep the other blobs
(Cuphead's settings and controller map, MOUSE's profile).

## 5. How Steam and Xbox save bytes differ

| Difference | Games |
|---|---|
| **None**: identical bytes | most |
| Steam packs the files of a save into one | BioShock 2 (section 12) |
| Compression | FF7 Remake (Xbox: `bilz` header + zlib; Steam: raw), FF7 Rebirth (Xbox: bare zlib) |
| MD5 in front (Steam only), format marker | BioShock Infinite (section 12) |
| Checksum trailer version | METAL GEAR SOLID Δ (CityHash64 trailer, obfuscated differently: Steam v2, Xbox v1) |
| Encrypted per account | Capcom RE Engine (DSSS, section 10), KINGDOM HEARTS III on Steam |
| Different encryption key | Resonance: A Plague Tale Legacy (section 13) |

Encryption that is **not** tied to the account copies byte for byte:
Crimson Desert's ChaCha20 + HMAC key is a constant mixed with the header version.

## 6. Account binding

| Binding | Games | Effect |
|---|---|---|
| None | most | copy as is |
| Owner recorded, not enforced | Black Ops II (`savegame.foo` stores a SteamID or XUID at offset 64) | loads on another account unchanged (verified) |
| Encryption keyed to the account | Capcom RE Engine | must be decrypted with the writer's ID and re-encrypted with the reader's |

## 7. Progress kept outside the save

A downloaded "100% save" often lacks state that the game keeps elsewhere:

| Game | Where | What |
|---|---|---|
| CoD: Ghosts | profile `settings_s.zip.iw6`, field `0x29` | mission select unlocks (a 50-digit string, one digit per level) |
| Destroy All Humans! | `SaveOptions.sav` | unlocked skins (`m_profileUnlockTags`) |
| SILENT HILL 2 | `UcaSave` | achievement progress counters |
| MOUSE: P.I. For Hire | `profile.rsf` | Continue pointer, achievement counters, collection progress |
| CONTROL | `preferences` | Continue pointer |

Savebridge merges these so the target keeps its own settings and counters and
takes only what the imported save needs (the Continue pointer, unlock tags).

## 8. Achievements: title-managed and event-based

Converting a save never blocks achievements: no save format seen carries an
"achievements disabled" flag. What decides whether an imported save unlocks
anything is **how the game awards achievements**, which Xbox exposes per
achievement. [Xbox Achievement Unlocker](https://github.com/Fumo-Unlockers/Xbox-Achievement-Unlocker)
documents the two kinds:

- **Title-managed** (most modern games): the game itself tells Xbox Live
  "achievement X unlocked" when its own logic decides so. Many games re-check
  their conditions when a save loads or a chapter ends, so a converted save can
  unlock story or collection achievements soon after it's loaded.
- **Event-based** (older Xbox Live, e.g. Halo MCC, Forza Horizon 3, Gears 4):
  the game only sends *events* ("mission completed", "car added"), and Xbox
  Live's servers count them into stats and unlock the achievement when a stat
  crosses a threshold. Progress lives on the server, not in the save, so loading
  a finished save doesn't replay the events: those achievements unlock only by
  doing the thing again.

The achievements API shows which kind a game uses: an achievement's
`progression.requirements[0].id` is the zero GUID
(`00000000-0000-0000-0000-000000000000`) for title-managed achievements and a
stat ID for event-based ones.

In practice, with an imported save: story, chapter and ending achievements
unlock only for what is played **after** the save point, and counters (kills,
collectibles) may or may not pop, depending on whether the game re-checks and
on whether the counter lives in the save, a separate file or on the server.

## 9. Reading Xbox profile, games and achievements

The app reads the signed-in user's own Xbox data, read-only, with the normal
Microsoft sign-in (the "OAuth login" route of Xbox Achievement Unlocker,
as XboxAuthNet does it):

1. Microsoft account OAuth in a browser window (client ID of the Xbox app,
   `000000004424da1f`, scope `service::user.auth.xboxlive.com::MBI_SSL`).
2. A device token, then **SISU** authorization for the relying party
   `http://xboxlive.com`, which returns the XSTS token and the user's XUID and
   user hash.
3. Requests carry `Authorization: XBL3.0 x=<userhash>;<token>`:

| Data | Endpoint |
|---|---|
| Gamertag, gamerscore, picture | `profile.xboxlive.com/users/me/profile/settings?settings=Gamertag,Gamerscore,GameDisplayPicRaw` |
| Played titles with achievement totals | `titlehub.xboxlive.com/users/xuid(<xuid>)/titles/titleHistory/decoration/Achievement,detail,scid` |
| Achievements of one title | `achievements.xboxlive.com/users/xuid(<xuid>)/achievements?titleId=<id>&maxItems=1000` |

XAU's default route instead reads the token out of the running Xbox app's
memory; Savebridge doesn't do that. It also never writes achievements.

## 10. Capcom RE Engine (DSSS) encryption

Onimusha: Way of the Sword, and other recent Capcom games (Resident Evil
Requiem, Monster Hunter Wilds, Dragon's Dogma 2, PRAGMATA...), wrap every save
in a `DSSS` file that only the writing account can open. The format and
algorithm come from [MandarinJuice](https://github.com/mi5hmash/MandarinJuice);
savebridge's Python port (`savebridge/dsss.py`) was checked against it byte
for byte in both directions.

```
header   'DSSS', u32 2, u32 flavor (0x10 plain, 0x18 deflate inside), u32 0
slices   528-byte slice header + 1..8 x 16 KiB of data, repeated
footer   128 random bytes, u64 plaintext length, u32 Murmur3-32 of the file
```

- A per-game 64-bit **seed** and the owner's **account ID** run a SplitMix64
  stream. It picks the slice sizes, generates each slice's AES-128 key and OFB
  IV, and XOR-masks the slice headers.
- Each slice header holds the AES key again as four products
  `personal_seed x key_part`, where `personal_seed = (G^(id mod Q) mod P)^20 mod P`
  (ElGamal-style, with fixed 256-bit `P`, `Q`, `G`), plus a CityHash64 of the
  first slice's plaintext and a length check.
- The account ID is a Steam-style 32-bit number, turned into 64 bits by one of
  four per-game "variants" (Onimusha: variant 1, `0xFFFFFFFF00000000 | ~id`).
- On **Steam** it is the SteamID's account number. On **Xbox** it is a
  different per-account number Capcom assigns. It is not the XUID or any
  obvious hash of it (360 hash/encoding combinations of the XUID were tried).

Recovering an unknown ID: the first 64 bytes of every slice header are a fixed
value, so the masked copy in the file reveals the first 8 bytes of the ID's
SplitMix64 stream. Testing one ID costs 24 SplitMix64 steps; all 2^32 take
about 6 seconds on a desktop CPU in native code (`native/dsss_find.c`), and
would take days in pure Python. Savebridge therefore:

1. tries IDs it already knows (the Steam folder the file came from, Steam
   accounts on this PC, IDs found before, kept locally in
   `%LOCALAPPDATA%\savebridge\dsss-ids.json`);
2. otherwise searches all 2^32 with the native helper;
3. for an Xbox target, recovers the account's ID from **its own existing save**
   of the game, which is why the Xbox version must have saved once.

Converting a downloaded Steam save to Xbox: find the uploader's ID, decrypt,
find the Xbox account's ID, encrypt, sign. The result loaded in game and
uploaded to the cloud.

REFramework (praydog) was checked for anything useful: it is a runtime mod
framework with engine type dumps, and contains nothing about save files or
DSSS encryption.

## 11. Other practical findings

- **Store executables can't be read.** `C:\Program Files\WindowsApps` and
  `<drive>:\XboxGames\<game>\Content` deny reads to normal users, so an Xbox
  build can't be disassembled offline (this is what blocks Resonance).
- **Long paths.** `wgs` paths under a long user or package name pass 260
  characters; every file operation uses `\\?\` paths, and backups are zip
  files (copying trees failed on long paths).
- **High-DPI.** Older Xbox PC ports (Black Ops II) aren't DPI-aware and top out
  at 1280x720 on a 4K screen at 300% scaling. Setting "Override high DPI scaling:
  Application" (`~ HIGHDPIAWARE` in
  `HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers`)
  for the game's executables makes native resolution available.
- **Downloads bundle several save sets.** Importing refuses a folder that
  mixes save sets, since mixing their files corrupts saves.
- **Unreal GVAS**: UE5 headers add a second package version when the save-game
  version is 3 or more, and from UE 5.4 each property tag also carries a
  type-parameter count and a flags byte.

### Console saves

- **Xbox consoles** keep saves in the same Xbox cloud store as the Xbox PC
  app. A game whose console and PC versions share a service configuration ID
  (Play Anywhere and many GDK titles) shows console progress in the PC `wgs`
  folder once the PC version has synced, so no console format is involved.
- **PlayStation 3**: a save folder holds `PARAM.SFO` (metadata), `PARAM.PFD`
  (per-file keys and hashes) and the game's files, encrypted with AES using a
  per-game secure file ID. Decrypting needs that ID (the Apollo tools keep a
  database of them); the open-source implementations are GPL, so Savebridge
  would need its own from the format documentation.
- **PlayStation 4 / 5**: saves are mounted from encrypted images whose keys
  never leave the console. Only exports already decrypted on a jailbroken
  console (Apollo) or by Save Wizard are usable on a PC: a folder with
  `sce_sys/param.sfo` beside the game's files. Writing back to a console needs
  the same tools.
- `PARAM.SFO` (`\0PSF`, a key table and a data table) is common to all three.
  `TITLE_ID` names the game (`BLES/BLUS…` PS3, `CUSA…` PS4, `PPSA…` PS5);
  `ACCOUNT_ID` (PS4/PS5) and `PARAMS` (PS3) identify the owner, so they are
  never copied into a community package.
- Console and PC versions of the same game often differ in their save
  layout, so each one is mapped per game (`decode_console`, `encode_console`).

**Tools and their exports** (`savebridge/consoles.py` reads all of these):

| Tool | Export | Way back |
|---|---|---|
| [Garlic SaveMgr](https://github.com/earthonion/garlic-savemgr) (jailbroken PS5) | `sdimg_<save>_dec.zip`, `<TITLE>_<user>_saves_dec.zip`, or USB `PS5/SAVEDATA/GARLIC/<user>/<TITLE>/sdimg_<save>/` | mount the save in Browse and drag the files in |
| [Flan Saves](https://github.com/0xFlan/flan-saves) (jailbroken PS5) | USB `PS5/FLAN-SAVES/<TITLE>_<save>_<date>/decrypted` | Import on its web page, folder or ZIP |
| Apollo (jailbroken PS4) | `PS4/APOLLO/<user>_<title>_<save>/`, `PS4/EXPORT/*.zip` | copy back to `PS4/APOLLO/` and re-sign |

Exporting to PlayStation fills saves the console already made, in a copy of the
export. A console save has limited room, `SAVEDATA_BLOCKS` in `param.sfo`.

**Layouts.** All come from other people's documentation of real console saves.
None has been confirmed in game by Savebridge yet.

| Game | On PlayStation | Source |
|---|---|---|
| FF VII Remake, Rebirth | the raw Steam save, file name without `.sav` | [PS5SaveGame-Toolkit](https://github.com/JKamsker/PS5SaveGame-Toolkit), [ff7remake-ledger](https://github.com/vietchinh/ff7remake-ledger) |
| Kingdom Come: Deliverance II | the PC `.whs` without the MD5 at its end | [SaveSmith](https://github.com/Patronini/SaveSmith) |
| The Witcher 3 | all saves in one console save: `Manual.a.b.c.sav` as on Xbox, plus `.req` with the install chunks | PS5SaveGame-Toolkit, [w3save](https://github.com/cahian/w3save) |
| KINGDOM HEARTS III | the bare `S@vE` data, as on Xbox | [kh3-save-editor](https://github.com/thirteenth-order/kh3-save-editor) |
| KINGDOM HEARTS 1.5+2.5 | the plain archive with 0x58-byte entries | [KingdomSaveEditor](https://github.com/Xeeynamo/KingdomSaveEditor) |
| Crimson Desert | `lobby.save` and `save.save`, same bytes | [pywel-codex](https://github.com/Nicknrss/pywel-codex) |
| CONTROL Resonant | one console save per Xbox container, same files | SaveHub |

## 12. Per-game reference

### METAL GEAR SOLID Δ: SNAKE EATER

Both builds write identical Unreal Engine GVAS data with an 18-byte trailer:

```
u64 magic    0xD42AEE521DA13C62
u64 check    CityHash64(all preceding bytes), obfuscated
u8  0
u8  version  Steam = 2, Xbox = 1
```

Version 1 stores `hash ^ magic ^ 0x100`. Version 2 stores
`ror15(ror15(hash ^ 0x09EBF7FD217247F5) ^ magic ^ 0x200) ^ 0x875CB4716484CC12`.
No account ID is stored in the save.

| | Steam | Xbox |
|---|---|---|
| Location | `%LOCALAPPDATA%\MGSDelta\Saved\SaveGames\<SteamID64>\` | `wgs` |
| Slot N | `SaveGamesN_0.sav` / `_1.sav` (alternating copies; newest `CreatedTime` wins) | container `SaveGames<NN><24 random hex>`, blob `Data` |
| Autosave | `SaveGamesAutoSave_0/1.sav` | `SaveGamesAutoSave` |
| Profile | `UserProfile_0/1.sav` | `UserProfile` |
| Settings | `UserSettings_0/1.sav` | `UserSettings` |

`LocalUserSettings` (graphics, per machine) is left alone.

### Destroy All Humans! (2020)

Steam and Xbox run the same build (Unreal Engine 4.22.3) and write plain GVAS
files with identical headers, no checksum and no account ID, to the same
per-PC folder. The Xbox build does not use Xbox cloud saves.

| File in `%LOCALAPPDATA%\DH\Saved\SaveGames\` | Class | Contents |
|---|---|---|
| `DevAutoSave_<N>.sav` | `BFGCore.BFGSaveGame` | progress |
| `SaveOptions.sav` | `BFGCore.BFGSaveOptions` | settings, key bindings, unlocked skins, last used save |

Importing the options merges them: your settings stay, unlocked skins
(`m_profileUnlockTags`) are combined, and "last used save" points at the newest
imported save. Destroy All Humans! 2 – Reprobed saves use the same classes on a
newer engine and hang the 2020 game, so they are refused (engine version and
world names).

### Darksiders Genesis

Same pattern as Destroy All Humans!: one Unreal Engine 4.22 build, plain GVAS
files (class `DarksidersGenesis.MayhemSaveGame`) with no checksum and no
account ID, in one per-PC folder that both stores use. The Xbox build does not
use Xbox cloud saves.

| File in `%LOCALAPPDATA%\THQ Nordic\Darksiders Genesis\Saved\SaveGames\user\` | Contents |
|---|---|
| `SaveSlot_<N>.sav` | profile N+1 on the title screen (N = 0, 1, 2) |
| `SaveSlot_<N>.sav.bak` | the game's previous copy of that profile |

A save doesn't record its slot, so it can go into any profile. Savebridge
writes the `.bak` with the same bytes so the game can't fall back to an older
save. Each save lists the achievements it has awarded (`AwardedAchievements`);
the list is kept as it is, and achievements still unlocked on Xbox after
importing a Steam save that already listed them.

### CONTROL Resonant

Every file is a Remedy RMDB blob with the same bytes on both stores:
`'RMDB'`, `u32 2`, `u32 2`, `u32 crc32(bytes 16..end)`, payload. A slot is a set
of save points (`auto-N`, `key-<id>`, `return`), each split into `-header`
(Unix time at offset 20 plus the area path), `-player`, `-persi-global` and
`-bundle-container`.

| | Steam | Xbox |
|---|---|---|
| Location | `Steam\userdata\<account id>\3669870\remote\` | container per slot, one blob per file |
| Slot 0 | `slot-0_<point>-<part>` | container `slot-0`, blobs `<point>-<part>` |
| Preferences | `preferences_data` (settings), `preferences_savegame` (Continue pointer) | container `preferences`, blobs `data`, `savegame` |
| Achievements | (Steam's own) | container `achievements`, left alone |

A slot is replaced as a whole. A Play Anywhere title: Xbox writes sync to
consoles on the same account.

### Samson: A Tyndalston Story

Unreal Engine 5.7, identical GVAS files, no checksum, no account ID.
`SaveGame.sav`, `SaveGame_Checkpoint_StartOfDay.sav` and `SaveGameManifest.sav`
travel together; `SharedGameSettings.sav` and `EnhancedInputUserSettings.sav`
are settings. One save slot.

### The Blood of Dawnwalker

Each save is three files, same bytes on both stores: `<Name>.sav` (Rebel
Wolves' chunked `DSAV` game state, blob `Data`), `<Name>.meta` (JSON for the
load menu, blob `Meta`) and `<Name>.png` (blob `SaveIcon`). The `.sav` doesn't
record its slot, so moving a save rewrites only the meta's
`SaveName`/`Type`/`TypeString`. The Xbox-only `RebelSettings` is left alone.

### Call of Duty: Black Ops II (campaign)

| | Steam | Xbox |
|---|---|---|
| Location | `<Steam library>\steamapps\common\Call of Duty Black Ops II\players\` | container `players`, one blob per file, plus the `xgs` copy |
| Progress | `savegame.svg` (level name at offset 32), `savegame.foo` | same |
| Settings | `bindings_sp.bdg`, `user_sp.cgp`, `user_common.cgp` | same |

`savegame.foo` records its owner at offset 64 behind an unidentified 4-byte
checksum; the game still loads it on another account. Multiplayer and zombies
keep progress on Activision's servers, not in local files.

### Call of Duty: Ghosts (campaign)

| | Steam | Xbox |
|---|---|---|
| Location | `<Steam library>\steamapps\common\Call of Duty Ghosts\players2\` | container `Gamerprofile_gdk`, plus the install-folder mirror |
| Continue point | `savegame.svg` (IW6, version `0x47`) | same, plus `save\internal/snd_restart.svg` (removed when the save is replaced) |
| Profile | `settings_s.zip.iw6` | same |

The profile is a `SEMV` file: 12-byte header, then 43 fields of `id, type,
value` (type 1 bool, 2 byte, 4 int32, 6 string), no checksum. Field `0x29` is
one digit per campaign level; non-zero unlocks the mission in mission select
(verified). Field `0x2a` is another per-mission string, not the Rorke Files;
where the Rorke Files are recorded is still unknown.

### Kingdom Come: Deliverance II

Steam: `%USERPROFILE%\Saved Games\kingdomcome2\saves\playline<N>\*.whs` (per
PC). Xbox: container `saves/playline<N>`, one blob per file. A `.whs` is
`0xFFFFFFFF`, a length, an XML `<C_SaveGameDescription>` (id, type, time,
level, build, DLCs and mods), then compressed data. No account ID and no
playline number inside. Downloads can hold hundreds of saves, more than the
cloud quota comfortably takes, hence `--files newest`.

### Crimson Desert

Steam: `%LOCALAPPDATA%\Pearl Abyss\CD\save\<SteamID64>\slot<N>\lobby.save`,
`save.save`; Xbox: container `slot<N>`, blobs `lobby`, `save`. Both files are
`SAVE` v2: a 0x80-byte header (flags, sizes, ChaCha20 nonce, HMAC-SHA256) and an
LZ4-compressed, ChaCha20-encrypted body. The key is a constant mixed with the
header version ([pycrimson](https://github.com/LukeFZ/pycrimson)), so files copy
byte for byte. Slots 0-2 are manual, 100 and up automatic.

### SILENT HILL 2 (2024)

One `.sav` per container. `SaveGameData_<N>` uses a `VASb` wrapper (header
length, `0xDEAD`, the `SHSaveGame` class, a save-point GUID and the map name,
then a zlib-compressed UE 5.1 GVAS body). New Game+ and ending setup live in
each save; `PersistentData` records the last slot; `UcaSave` holds achievement
progress.

### FINAL FANTASY VII REMAKE INTERGRADE and REBIRTH

| | Steam | Xbox |
|---|---|---|
| Location | `Documents\My Games\FINAL FANTASY VII REMAKE\Steam\<SteamID64>\` | container per save, blob `Data` |
| Saves | `ff7remake<NNN>.sav`, `ff7remakeplus<NNN>.sav` (INTERmission), `ff7remakecommon.sav` | same names |
| Format | raw save (9,434,752 bytes per slot) | `bilz`, u32 compressed size, u32 raw size, 8 zero bytes, zlib stream |

REBIRTH uses the same raw format and naming (`ff7rebirth<NNN>`), but its Xbox
blob is a bare zlib stream with no `bilz` header, and it also reads the `xgs` copy.

### Dispatch

One UE 4.27 `.sav` per container. `SaveSlot<N>` (+ `_BACKUP`) is the save and
`Index` (+ `_BACKUP`) records each slot's latest scene, so they travel together.

### Beast of Reincarnation

One UE 5.4 `.sav` per container, each an `AibouSaveDataContainer` (a GVAS shell
around a compressed payload). `borSaveDataNormal_<N>` and
`borSaveDataNormal_AutoSave_<N>` are saves; `borSaveDataMeta` (+ backups) is one
index for all of them, so slots always travel with the index.

### Cuphead

Steam: `%APPDATA%\Cuphead\cuphead_player_data_v1_slot_<N>.sav` (per PC); Xbox:
container `GameSaveContainer`, blobs without `.sav`, next to
`cuphead_settings_data_v1` and a Rewired controller map (`r2|…`). Plain JSON, no
slot number inside.

### MOUSE: P.I. For Hire

Unity. Steam: `%USERPROFILE%\AppData\LocalLow\Fumi Games\MOUSE\Save\` and
`\Local\`; Xbox: container `MouseContainer`, all files flat. Game saves
(`save<N>.rsf`, `checkpoint<N>.rsf`, `auto.rsf`) are replaced as a set;
`profile.rsf` is merged (only the Continue pointer changes).

### Onimusha: Way of the Sword

Steam: `Steam\userdata\<account id>\2638890\remote\win64_save\data<X>.bin`;
Xbox: container and blob `SaveData<X>` (e.g. `SaveData001Slot`). DSSS
encrypted (section 10), seed `0xA235A0818E21A7A6`, ID variant 1.

### KINGDOM HEARTS -HD 1.5+2.5 ReMIX-

Each game keeps every save in one archive of PS2-style entries (64-byte name
such as `BISLPS-25198-01` or `BISLPM-66675FM-SYS`, created/modified Unix times,
length; 0x158 bytes each) followed by fixed-size slots:

| Game | Entries | Slot | Steam / Epic file | Xbox container (one blob, same name) |
|---|---|---|---|---|
| KH Final Mix | 200 | 0x16C40 | `KHFM_WW.png` | `KH1SaveData/SAVE0.DAT` |
| Re:Chain of Memories | 100 | 0x3A30 | `KHReCoM_WW.png` | `ReCOMSaveData/SAVE0.DAT` |
| KH II Final Mix | 100 | 0x10FC0 | `KHIIFM_WW.png` | `KH2SaveData/SAVE0.DAT` |

- **Steam / Epic**: a real PNG whose `sqEX` chunk holds 16 constant bytes, then
  the entry table with its first 0xF0 bytes XORed with a 16-byte key stored in
  entry 0's zero padding at 0xE0, then the slots. The Steam build also XORs
  entry 0's first 18 name bytes and its dates (0x40-0x4C) with a second fixed
  key and leaves its length 0; the slot data itself is untouched.
- **Xbox**: the plain archive (16 bytes longer, no constant header) behind the
  MD5 of everything after the first 16 bytes. KH Final Mix's archive is
  zlib-compressed (u32 compressed size at 16, the stream at 32) and the blob is
  padded to 16 MiB.
- The launcher keeps its own save (`MareSaveData/SAVE0.DAT`, Steam
  `KH1.5+2.5_system_WW.png`) and `config1525.dat`; Savebridge leaves both alone.

Re-encoding the Xbox version's own saves reproduces the Re:CoM and KH II blobs
byte for byte (KH Final Mix after recompression: the same archive). Steam
layout as read by [Xeeynamo/KingdomSaveEditor](https://github.com/Xeeynamo/KingdomSaveEditor);
the Steam entry-0 key was worked out from the files.

### KINGDOM HEARTS III + Re Mind

| | Steam / Epic | Xbox |
|---|---|---|
| Location | `Documents\My Games\KINGDOM HEARTS III\Steam\<SteamID64>\SaveGames\kh3sv2\data\` (Epic: `Documents\KINGDOM HEARTS III\Epic Games Store\1638\...`) | container `kh3sv2/data`: blobs `slot<N>.bin`, `system.bin`, a 1-byte `_ph_` placeholder; `kh3setting/data` holds `GameSettings.dat` |
| Files | `KHIII_slot<N>.bin`, `KHIII_system.bin` | `slot<N>.bin`, `system.bin` |

The save is an `S@vE` structure (u32 file size at 4, version 5.2 at 8, CRC-32
at `0x0C` over the file-size bytes from `0x10`; slot file size `0x94F4D8`).
Xbox and PlayStation store it bare, `0x10` + file size bytes (9,762,024 for a
slot). Steam and Epic zero-pad it to 16 bytes, encrypt it with **AES-256-ECB**,
and append `0x08` and the MD5 of the first file size + 16 bytes (9,762,049
bytes for a slot). ECB is obvious from the file: most of a slot is zeros, so
one ciphertext block repeats about 590,000 times.

The key is 32 characters taken from a fixed 90-character table, indexed by a
fixed 32-byte mask XORed with the owner's account ID as text: the SteamID64 on
Steam (the folder name, not the 32-bit account ID) and the constant `1638` on
every Epic install. A Steam save is therefore bound to its account; Savebridge
reads the owner from the folder name, also tries the Epic constant and the
Steam accounts on the PC, and re-encrypts for the receiving account. Format and
key derivation as documented by
[thirteenth-order/kh3-save-editor](https://github.com/thirteenth-order/kh3-save-editor);
re-encrypting a decrypted Epic save reproduces it byte for byte.

`system.bin` is game-wide data and settings, not an index of the slots, so
slots import on their own and system data only with `--all`. Slots don't
record their number, so `--slot-map` moves them freely.

### The Witcher 3: Wild Hunt (next-gen)

| | Steam | Xbox |
|---|---|---|
| Location | `Documents\The Witcher 3\gamesaves\<Name>.sav` + `.png` (per PC) | container `<Name>`, blobs `sav`, `scr`, `meta`, `con` |
| Names | `ManualSave_`/`QuickSave_`/`AutoSave_`/`CheckPoint_` + three hex numbers | same |
| Other | — | containers `input` and `settings`, left alone |

The `.sav` is the same on both stores: `SNFHFZLC`, a chunk count, the data
offset (`0xC0C`), a table of (compressed size, decompressed size, end offset),
then LZ4 blocks of up to 1 MiB. Steam fills in every end offset; the Xbox build
leaves the **last** one 0. A multi-chunk save with all end offsets zeroed is
reported as damaged, because the loader finds each chunk from the previous
chunk's end. Inside is the `SAV3` body: save version (66), game version (29),
then `BS`/`VL` variable records whose names (1-based indices) live in a `MANU`
string table near the end.

Xbox adds two blobs:

- `meta`: NUL-terminated JSON with the initial and current build IDs,
  `gameVersion`, `saveVersion` and mods. Savebridge copies it from one of the
  account's own saves (so it names the installed build) and sets the versions
  from the save's `SAV3` header.
- `con`: the install chunks the save needs, `content0\0content1\0…`: the
  `contentN` entries set to 1 in the save's `ContentTaintedFlags`. A prologue
  save needs `content0`–`content2`; a late-game save with both expansions
  needs `content0`–`content12`.

No account ID. Re-encoding the account's own Xbox saves reproduces all four
blobs byte for byte.

### BioShock 2: Legacy Edition (Remastered)

| | Steam | Xbox |
|---|---|---|
| Location | `Documents\BioshockHD\Bioshock2\SaveGames\`, per PC | `wgs` plus an `xgs` copy |
| Save | `<name>.bsb` | containers `BIO2_SaveGames/<name>.bsh`, `BIO2_SaveGames/<name>/DLContentInfo.pkg` and `BIO2_SaveGames/<name>/mainSave.bsg`, each with one blob `data` |
| Not part of a save | `Ach.cache` (counters for achievements) | container `Bio2UserSettings.xb1` (settings) |

Both stores also have Minerva's Den, which uses the same kind of save. `<name>` is
the time of the save (`1_2_2020_3_4_5`: January 2, 3:04:05), or `AutoSave`,
`QuickSave` or `DLCAutoSave`. A `.bsb` is the files of one save in a row:

```
text   <name>
text   label: "Ghetto - 1/2/2020 3:04:05"   (on Xbox the .bsh file, as plain ASCII)
data   DLContentInfo.pkg
index  number of files that follow: 1
text   "mainSave.bsg"
data   mainSave.bsg
```

An `index` is Unreal's compact index: the first byte has a sign (bit 7), "more"
(bit 6) and 6 bits of the number, every other byte "more" (bit 7) and 7 bits. A
`text` is an index with the number of characters including the NUL, and then
UTF-16. `data` is an index with the size, and then the bytes.

The files themselves are the same on both stores: Unreal Engine 2 packages,
version 143, licensee 59. `mainSave.bsg` is the whole level, 5 to 10 MB, packed into
zlib blocks of 32 KB (level 6). Saves from Steam in 2021 and from Xbox in 2026 had
512 kinds of objects in common, and none of them had a property of another type.

- **No account ID**, and every save stands on its own. So saves are added next to
  the player's, and automatic ones get a name with their time like any other save.
- **The name of the PC is in every save**, in `LevelInfo.ComputerName`, with only
  its letters and digits. A search doesn't find it, because it is packed.
  Savebridge unpacks saves that are shared and replaces it.
- The Legacy Edition has new things to collect (`NarrativeCollectible...`) that
  older saves don't know. They may be missing in levels that such a save has
  already visited.

- **Scripts that were running are in the save**, and Steam saves from 2021 come from a
  32-bit game while the Xbox version is 64-bit. A call is stored in its object as: its
  place in the code (index), u32 1, the function (index, negative: an import), the
  object it runs on (index), u32 size of its variables, the variables. An object takes
  4 bytes more with 64 bit, a text too, without padding: `Script.executeActions` has 16
  instead of 12. With the wrong size the game crashes while loading. Automatic saves
  from the start of a level have no running scripts, so they load as they are.
  Savebridge corrects the sizes when it writes into the Xbox version. Whether the
  Legacy Edition on Steam is 64-bit too isn't known, so saves for Steam stay as they are.

Verified in the game on Xbox with four saves from Steam, of the main game and of
Minerva's Den. Two of them had running scripts and crashed it before.

### BioShock Infinite

| | Steam | Xbox (Legacy Edition) |
|---|---|---|
| Location | `Steam\userdata\<account id>\8870\remote\SaveData\` | `wgs` plus an `xgs` copy |
| Save | `<Checkpoint>-<episode>_<M>_<D>_<YYYY>_<h>_<m>_<s>_<counter>.bkm` / `.sav` | container `<T×8><C×2>0<E><N×2>000.bkm` / `.sav`, blob `data` |
| Profile | `remote\profile.bin` (starts with the SHA-1 of the rest) | container `ProfileData`, blob `data` |

`.bkm` files are chapter-select bookmarks, `.sav` files the other checkpoints.
Xbox names are base-32 numbers (`0-9A-V`), least significant digit first:
T is the save time in seconds since 0001-01-01, C the checkpoint number, E the
episode (0 main story, 1 Clash in the Clouds, 2 and 3 Burial at Sea), N the save
counter. `IN4JSAR1700220000.bkm` is Burial at Sea 1, checkpoint 7, 2020-02-03 04:05:06.

The save differs only in its head:

```
Steam  16 bytes  MD5 of everything after it
both   u32       Steam 0xC24860DB, Xbox 0xC24860DA
       u32       save version (0x68 in 2023, 0x6A in the Legacy Edition)
       u32 u32   0xA13580C2, 1
       u32       offset of the name table; Steam counts its 16 MD5 bytes
       ...
       u32       footer 0xC12581B2
```

Stripping the MD5 without lowering the table offset by 16 leaves a broken save.
No account ID.

**Checkpoint numbers** are positions in the game's `CheckpointDisplayInfo` lists
(`Localization\INT\Arc_XGameInfo.INT`, `DLCB_CheckpointInfo.INT`,
`DLCC_CheckpointInfo.INT`). Those lists hold titles, not Steam's checkpoint names:

- Main story: matched by comparing the name tables of the same checkpoint's
  saves from both stores.
- Burial at Sea 1: 1, 2 and 7, and Burial at Sea 2: 3, 54 and 57, confirmed with
  real Xbox saves. The rest follow from the titles and the order of the
  checkpoint sections in `DLCB__XGame.ini` and `DLCC__XGame.ini`.
- Other numbers appear as `checkpoint<N>` and are not written to Steam.

Findings from testing in game (Steam → Xbox):

- Saves from 2023 (version 0x68) load; the game then saves in version 0x6A.
- Imported saves appear next to the player's own and sync to the cloud.
- Clash in the Clouds seems to keep one save: starting it dropped the older one.
  Savebridge imports a Clash save only when it is picked with `--only`.
- One of eleven imported saves (`Clinic_SuchongsLabs`, a `.sav`) was gone after
  a play session. The cause isn't known.
- Loading imported late-game saves did not unlock achievements for the parts
  that were skipped.

## 13. Hard cases

### Halo: Campaign Evolved (Steam → Xbox verified in game)

Steam app [2806050](https://store.steampowered.com/app/2806050/Halo_Campaign_Evolved/).
Installed Xbox `MicrosoftGame.config` identifies package
`Microsoft.198377053870B_8wekyb3d8bbwe`, title `7C27BAE7`, executable
`HaloCampaignEvolved.exe`. Live WGS contains `CoreSave_0`, `CoreSave_1`,
and `Progress`, each with a single `Data` blob. No xgs mirror was present.
The armory DLC package is not the save package.

`Progress.sav` is GVAS (`BlamProgressLocalPlayerSaveGame`) with mission
completion/insertion-point tags, skulls and terminals. Checkpoints contain:

- `HALOCEVO`, u32 version 0, u32 uncompressed size;
- u64 `222222229E2A83C1`, u64 chunk size 131072, byte compressor 2;
- u64 total compressed size, u64 total raw size;
- one `(u64 compressed, u64 raw)` pair per chunk, followed by Oodle Kraken streams.

Decompressed checkpoints are GVAS `BlamSaveSlotSaveGame`, containing metadata
and binary Blam game state. Slot 0 references the main campaign; slot 1 the
additional Operation: METEORITE campaign. They are not interchangeable slots.
`PerPlayerXuidMapping` is a UE5 UInt64 property, but its value does not equal
the local XUID. All four inspected solo checkpoints contain seven copies of
their profile's same opaque value: one metadata value and six inside the
game state. The converter learns the destination value from existing
checkpoints and replaces all seven copies, refusing conflicting mappings or
other copy counts. This is an observed layout, not a general co-op parser.

The downloaded Steam sample is CU2. Xbox checkpoints are CU2/CU3; Xbox
progress is CU4. Engine 5.5.4/package versions agree; custom-version counts
differ. Headers and versions are preserved, with no guessed build migration.
Imported CU2 saves load in the Xbox PC build of October 2026. Xbox → Steam has
not been tried in the game.

**To use it**, build the decoder once with `native\build_ooz.ps1` from this
repository (Visual Studio's C++ tools and Git required), then set the environment
variable `SAVEBRIDGE_OOZ` to the `ooz.exe` it makes. It is GPL, so it isn't part
of Savebridge's releases. The Xbox version must have saved once, and checkpoints
have to be imported together with `Progress.sav`.

Decompression uses the separately built GPL ooz CLI, pinned by
`native/build_ooz.ps1`; encoding uses valid raw Oodle blocks (`CC 06`) with
rebuilt archive sizes. Rebinding now preserves compressed bytes for unchanged
chunks and writes raw blocks only for changed chunks, including IDs that cross
chunk boundaries. A bounded chunk cache avoids repeating native decompression
within a CLI operation. The compact output has automated and independent
decoder validation; its in-game load still needs a separate confirmation.
No proprietary Oodle DLL is redistributed. The
Steam SaveGames destination is provisional: nobody has confirmed yet whether it
has a folder per account. Importing downloads and the Xbox WGS mapping were
checked against real saves.

Real save files stay outside version control. Tests use synthetic GVAS,
raw Oodle blocks and WGS stores, and cover both directions.

### Resonance: A Plague Tale Legacy: blocked

Every file (`slot00`, `slot01`, `settings`, `inputprofile`) is encrypted in
full on both stores.

| | Steam | Xbox |
|---|---|---|
| Storage | `Steam\userdata\<account>\2713000\remote\` | container per file, blob `data` |
| Cipher | AES-128-CBC, zero IV, PKCS#7; key = first 16 bytes of SHA-1(`asobo` + 24 × `3` + `asobo`) | 16-byte blocks, **unknown key** |

- The Xbox key is not the Steam key, nor any of about 4,600 variations tried
  (the XUID in several encodings, platform names, other fillers in the template,
  SHA-1/MD5/SHA-256) against a known plaintext (`inputprofile` must start `<?xml`).
- The Xbox executable can't be read (section 11).
- The only known method, [documented here](https://github.com/berkay496/ResonanceAPlagueTaleLegacySteamToGamePassSaveConvert),
  is live memory injection: break in the running game's save routine with a
  debugger and swap in the decrypted Steam save. It depends on the exact build
  and needs administrator rights, so Savebridge doesn't automate it.

What would unblock it: the Xbox key or its derivation.
