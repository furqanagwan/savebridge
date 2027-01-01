# Community saves

Saves that players shared, ready to load on Steam or Xbox PC with Savebridge.
Each one says who made it, on which platform and version of the game, and where
it was seen to load.

## Using a save

In the app, open the game, choose **Community saves** and pick one. You see what
will change before anything is written, and your own saves are backed up first.

On the command line:

```powershell
python -m savebridge community list witcher3
python -m savebridge community get witcher3/steam/<save>
python -m savebridge import witcher3 "<the folder it printed>" --to xbox
```

## Sharing a save

**1. Package it.** In a folder of your choice, run this with your own saves
(`--from steam` or `--from xbox`), or give the save files instead:

```powershell
python -m savebridge submit witcher3 --from steam --only ManualSave_... `
    --title "NG+ ready, all armour sets" --author yourname --platform steam `
    --game-version 4.04 --tested-on steam `
    --description "Main story and both expansions done; ready for New Game+."
```

This checks the save and puts it into `saves\witcher3\steam\<save>`. No Python?
The app brings its own: use `converter\python.exe` in its folder.

**2. Upload it.** [Fork this repository](../../../fork).
In your fork, open `saves`, choose **Add file**, **Upload files**, and drag the
folder of the game (here `witcher3`) onto the page. After that, choose
**Contribute**, **Open pull request**. For more than 100 files, or one over
25 MB, use Git instead.

**3. Wait for the check.** If it's your first save here, a person has to start the
check. A comment then tells you within minutes whether the save passed, and a
person adds it.

Write a useful description: what is finished, what is left to do, and which
achievements the save can still give. Story achievements only unlock for what is
played after the save.

## Rules

- Share only saves you made, or may share.
- No saves that unlock paid content, and none for online or competitive modes.
- One playthrough at a time; several slots of it are fine. 50 MB at most.
- Say where you saw it load (`--tested-on`).

## Malware

A shared save is rejected if anything in it can be malware. Its pull request is
closed, and it never gets here. Three things are checked:

- **It is a save.** Savebridge has to be able to load it as a save of its game.
  Programs, scripts, archives and documents are refused, and so is a save with a
  program hidden inside, or a small file that would unpack to gigabytes.
- **It doesn't trick the game.** Some games can be made to start a program by
  what a save says. Saves with the known ways to do that are refused.
- **An antivirus finds nothing.** Microsoft Defender scans every upload, and the
  whole library again every week with its latest signatures.

Savebridge repeats this on your PC, with your own antivirus, before it writes
any save that you import, wherever it comes from.

No scan finds everything, least of all in the saves of games that compress them.
If a save looks suspicious, please
[report it](../../../issues/new/choose).

## Privacy

Saves can hold account IDs or names. Savebridge looks for your SteamID, Xbox user
ID, Windows user name and the name of your PC, and for any email address or user
folder, and refuses to package the save if it finds one. Uploads are checked again
for anything that looks like that. BioShock 2 puts the name of the PC into every
save; there, Savebridge removes it instead. Some games compress their saves, which
hides such things, so share only what you are comfortable with. The author name you
give is published with the save.

## Versions

A game usually loads saves from an older version, but not from a newer one. Pick
a save from your version or an older one.

## For tools and AI

All saves have the same layout, with plain files and JSON that describes them:
see [FORMAT.md](FORMAT.md).
