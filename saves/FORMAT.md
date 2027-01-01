# The format of shared saves

For converters, scripts and AI tools. To use or share a save, see the
[README](README.md).

## Where things are

```
saves/
    index.json          every save: id, game, title, platform, version, where it was tested
    games.json          every game: its ids in the stores, how it keeps its saves, and the
                        code that converts them
    save.schema.json    JSON Schema of save.json
    <game>/<platform>/<name>/
        save.json                       what the save is, and its files
        files/<save>/<part>.<type>      the files
```

`<game>/<platform>/<name>` is the id of a shared save. `<game>` is an `id` from
games.json, and `<platform>` is where the save was made: `steam`, `xbox-pc`,
`xbox-series`, `ps3`, `ps4` or `ps5`.

To read all this without a clone, put
`https://raw.githubusercontent.com/<owner>/savebridge/main/saves/` in front of the
path, with the owner from the address of this page. The three JSON files at the
top are generated, so don't edit them.

## save.json

```json
{
  "$schema": "../../../save.schema.json",
  "format": "savebridge-save",
  "version": 2,
  "game": "dawnwalker",
  "title": "Before the last night",
  "description": "All side quests done.",
  "author": "yourname",
  "platform": "steam",
  "game_version": "1.2.0",
  "tested": [
    {"platform": "xbox-pc", "by": "yourname", "date": "2026-12-30"}
  ],
  "created": "2027-01-01",
  "saves": [
    {
      "key": "ManualSave3",
      "summary": "day 13, 19.4 h, Manual",
      "files": [
        {
          "part": "Data",
          "path": "files/ManualSave3/Data.bin",
          "size": 122,
          "sha256": "d492390a892bba7d4cc3bcc4d7e9e6a0da78d71383a19ce2aefdf59d24d351c6"
        },
        {
          "part": "Meta",
          "path": "files/ManualSave3/Meta.json",
          "size": 231,
          "sha256": "c609a801ae243154398f8bdc056a46124a5ea2fa5c5018ef46c86de406dd3dd7"
        }
      ]
    }
  ]
}
```

- **key** says which save of the game it is, such as a slot, an autosave or the
  profile. A shared save can hold several.
- **part** says which file of that save it is. Most games have one, called `Data`.
- **summary** is what Savebridge reads from the save.
- **tested** lists where the save was seen to load.

The schema has every field and its limits. There are no others: a change to the
fields raises `version`.

## The files

The files have no encryption, account or checksum that belongs to one platform.
So the same save looks the same whether it comes from Steam, Xbox or PlayStation,
and two saves can be compared byte by byte. What the game itself compresses
mostly stays compressed.

For each game, games.json says in `format` how the files are named on each
platform and what is different there, and in `code` which module converts them.
`loaded_in_game` lists the conversions that were seen to load in the game; the
others are only tested with made-up saves.

A type is `json`, `png` or `jpg` if the content is that, and otherwise `bin`.
`path` always follows from key, part and content, so a file has one right name:

1. Characters other than `A-Z a-z 0-9 . _ -` become one `_`. The name is cut after
   40 characters and loses `.` and `_` at both ends. If nothing is left, it is `save`.
2. Names that Windows keeps for devices, such as `aux`, get a `_` in front.
3. If the folder already has that name, apart from capitals, `-2` is added, then `-3`.

## Reading a save

```python
import hashlib, json, pathlib

folder = pathlib.Path('saves/dawnwalker/steam/before-the-last-night-yourname')
manifest = json.loads((folder / 'save.json').read_text(encoding='utf-8'))
for save in manifest['saves']:
    for file in save['files']:
        data = (folder / file['path']).read_bytes()
        assert hashlib.sha256(data).hexdigest() == file['sha256']
        print(save['key'], file['part'], len(data), 'bytes')
```

## Converting a save

Savebridge needs Python 3.10 or newer and nothing else:

```python
from pathlib import Path
from savebridge import package
from savebridge.games import get_game

game = get_game('dawnwalker')
shared = Path('saves/dawnwalker/steam/before-the-last-night-yourname')
manifest, found = package.saves_of(game, shared)              # checks everything first
for save in game.prepare(list(found.saves.values()), {}):     # {}: there are no saves to merge with
    game.write_files('steam', Path('for-steam'), save)        # the files as on Steam
    containers = game.encode_xbox_all(save, [])               # and as in the Xbox app:
    for container, blobs in containers.items():               # containers with named blobs
        print(container, {blob: len(data) for blob, data in blobs.items()})
```

A few games lock their saves to an account. They need
`save = game.rebind(save, account)` before this.

To put a save into an installed game, use
`python -m savebridge import <game> <folder> --to steam` or `--to xbox`. It makes a
backup, merges what has to be merged and checks the result. To support another
game or platform, start with [base.py](../savebridge/games/base.py), which every
game builds on, and [research.md](../research.md).

## Checking a save

```
python -m savebridge community check <id> --library <folder that has the saves> --json
```

It ends with 0 if all is well, 1 if something has to change, and 3 if something
can be malware. This is also what checks every pull request.
