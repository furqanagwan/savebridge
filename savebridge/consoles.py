"""PlayStation saves: reading decrypted exports, and putting saves back into one.

On the console every save is encrypted for its owner. A save tool on the console opens
it and closes it again; savebridge only sees what is inside. The tools lay out their
exports differently, but each save in them is a folder with the game's files and the
console's own description of the save:

    <save>/sce_sys/param.sfo    PS4 and PS5
    <save>/PARAM.SFO            PS3 (next to PARAM.PFD, the files' keys and hashes)

    Garlic SaveMgr, PS5     <title>_<user>_saves_dec.zip, PS5/SAVEDATA/GARLIC/<user>/<title>/sdimg_<save>
    Flan Saves, PS5         PS5/FLAN-SAVES/<title>_<save>_<date>/decrypted
    Apollo Save Tool, PS4   PS4/APOLLO/<user>_<title>_<save>, PS4/EXPORT/<title>-<save>_<date>.zip

param.sfo ("\\0PSF") names the game (TITLE_ID, like CUSA01234 on PS4 and PPSA01234 on
PS5), the save (SAVEDATA_DIRECTORY) and its owner (ACCOUNT_ID, which is never shown or
shared). Garlic adds a chives.json with the same names: all there is when an older
version left param.sfo empty. It can also hold the save's key, so it is never shown
either. sdimg_sce_bu_<save> is the console's own backup of a save.

The way back always goes into a copy of the player's own export: only the game's files
change in it, and the save tool encrypts the result for the console again.

Xbox consoles need nothing here: games that share cloud saves with their PC version
sync them into the PC save folder (see research.md).
"""

from __future__ import annotations

import json
import re
import struct
import zipfile
from collections.abc import Callable
from dataclasses import dataclass, field
from functools import partial
from pathlib import Path

from .games import GAMES, Game, ReadResult, Save, SaveError

NAMES = {'ps3': 'PlayStation 3', 'ps4': 'PlayStation 4', 'ps5': 'PlayStation 5'}
TITLE_ID = re.compile(r'[A-Z]{4}\d{5}')
# A save tool's own files: in the save folder, or next to it.
SIDECAR = re.compile(r'chives\.(json|dat)|ps5(image|key|param|param_size)', re.I)
# Everything in a save folder that isn't the game's.
SYSTEM = re.compile(rf'sce_sys/.*|param\.(sfo|pfd)|(icon0|pic1)\.png|{SIDECAR.pattern}', re.I)
BLOCK = 64 * 1024                   # the size of a PS5 save is counted in these
MAX_FILE = 64 * 1024 * 1024

Read = Callable[..., bytes]         # reads a file, or only its first bytes


class SfoError(Exception):
    pass


def parse_sfo(data: bytes) -> dict[str, object]:
    """PARAM.SFO entries: key -> str, int or bytes."""
    if len(data) < 20 or data[:4] != b'\x00PSF':
        raise SfoError('not a PARAM.SFO file')
    _, keys_at, data_at, count = struct.unpack_from('<IIII', data, 4)
    out: dict[str, object] = {}
    for i in range(count):
        key_off, fmt, length, _max, value_off = struct.unpack_from('<HHIII', data, 20 + 16 * i)
        end = data.index(b'\0', keys_at + key_off)
        key = data[keys_at + key_off:end].decode('latin-1')
        raw = data[data_at + value_off:data_at + value_off + length]
        if fmt == 0x0404 or key.endswith('_BLOCKS'):
            out[key] = int.from_bytes(raw[:8], 'little')
        elif fmt == 0x0204:
            out[key] = raw.split(b'\0')[0].decode('utf-8', 'replace')
        else:
            out[key] = raw
    return out


@dataclass
class ConsoleSave:
    """One save on a console: a folder with whatever the game keeps in it."""
    platform: str               # 'ps3', 'ps4' or 'ps5'
    title_id: str
    name: str                   # on the console, e.g. 'ff7remake003'
    title: str = ''             # the game, as the console shows it
    subtitle: str = ''
    account: bytes = b''        # keeps two people's saves apart; never shown
    place: str = ''             # its folder in the export
    room: int | None = None     # how many bytes the console gave it, if that is known
    files: dict[str, Read] = field(default_factory=dict)    # the game's own, by path in the save folder
    system: dict[str, Read] = field(default_factory=dict)   # all others, by path in the export
    notes: list[str] = field(default_factory=list)          # what to know about the saves that go into it

    @property
    def platform_name(self) -> str:
        return NAMES[self.platform]

    def label(self) -> str:
        sub = f' ({self.subtitle})' if self.subtitle else ''
        return f'{self.platform_name} save of {self.title or "a game"}{sub}, {self.title_id}'

    def read(self, name: str, limit: int = -1) -> bytes:
        return self.files[name](limit)

    @staticmethod
    def takes(data: bytes) -> int:
        """The bytes a file takes up on the console."""
        return -(-len(data) // BLOCK) * BLOCK

    def free(self) -> int | None:
        """How many bytes are left in it, if that is known."""
        used = sum(self.takes(read()) for name, read in self.system.items() if name.startswith(self.place + '/'))
        used += sum(self.takes(read()) for read in self.files.values())
        # Garlic makes up a size when it doesn't know the real one, and that can be less than what's there.
        return self.room - used if self.room and self.room >= used else None


# ---- finding them ------------------------------------------------------------

def _load(path: Path, limit: int = -1) -> bytes:
    if limit < 0 and path.stat().st_size > MAX_FILE:
        raise SaveError(f'{path.name} is too large for a save')
    with open(path, 'rb') as f:
        return f.read(limit)


def _unzip(path: Path, info: zipfile.ZipInfo, limit: int = -1) -> bytes:
    if limit < 0 and info.file_size > MAX_FILE:
        raise SaveError(f'{info.filename} is too large for a save')
    with zipfile.ZipFile(path) as z, z.open(info) as f:
        return f.read(limit)


def _listing(path: Path) -> dict[str, Read]:
    """Every file in a folder or ZIP: its path in there, and how to read it."""
    if path.is_dir():
        return {f.relative_to(path).as_posix(): partial(_load, f) for f in sorted(path.rglob('*')) if f.is_file()}
    if not zipfile.is_zipfile(path):
        return {path.name: partial(_load, path)} if path.is_file() else {}
    out = {}
    with zipfile.ZipFile(path) as z:
        for info in z.infolist():
            parts = [p for p in info.filename.replace('\\', '/').split('/') if p not in ('', '.')]
            # The names become paths on the way back, so they may not lead out of the folder.
            if not info.is_dir() and '..' not in parts and not any(':' in p for p in parts):
                out['/'.join(parts)] = partial(_unzip, path, info)  # added twice: the last one counts
    return out


def _root(name: str) -> str | None:
    """The save folder that a param.sfo is about, like 'sdimg_slot1/' ('' for the top)."""
    for sfo in ('sce_sys/param.sfo', 'param.sfo'):
        if name.lower() == sfo or name.lower().endswith('/' + sfo):
            return name[:-len(sfo)]
    return None


def _parent(root: str) -> str:
    above = root[:-1].rpartition('/')[0]
    return above + '/' if above else ''


def _describe(own: dict[str, Read]) -> dict[str, object]:
    """What param.sfo says about a save, or else chives.json."""
    named = {name.lower(): read for name, read in own.items()}
    try:
        info = parse_sfo((named.get('sce_sys/param.sfo') or named['param.sfo'])())
        if info.get('TITLE_ID') or info.get('SAVEDATA_DIRECTORY'):
            return info
    except (SfoError, OSError, struct.error, ValueError):
        pass
    try:
        chives = json.loads(named['chives.json']())
        return {'TITLE_ID': chives['title_id'], 'SAVEDATA_DIRECTORY': chives['save_directory'],
                'SAVEDATA_BLOCKS': chives['sfo']['savedata_blocks'], 'SYSTEM_BLOCKS': chives['sfo']['system_blocks']}
    except (OSError, ValueError, KeyError, TypeError):
        return {}


def _save(files: dict[str, Read], root: str, sidecars: dict[str, Read], top: str) -> ConsoleSave | None:
    own = {name[len(root):]: read for name, read in files.items() if name.startswith(root)}
    info = _describe({name.rpartition('/')[2]: read for name, read in sidecars.items()} | own)
    place = root[:-1] or top
    directory = str(info.get('SAVEDATA_DIRECTORY') or place.rpartition('/')[2])
    title_id = str(info.get('TITLE_ID') or directory)[:9]
    account = info.get('ACCOUNT_ID') or b''
    name = directory.removeprefix('sdimg_')
    if not TITLE_ID.fullmatch(title_id) or name.startswith('sce_bu_') or '/sdimg_sce_bu_' in '/' + root:
        return None
    if title_id.startswith('PPSA'):
        platform = 'ps5'
    else:
        platform = 'ps4' if any(n.lower() == 'sce_sys/param.sfo' for n in own) else 'ps3'
    system = {f'{place}/{n}': read for n, read in own.items() if SYSTEM.fullmatch(n)}
    save = ConsoleSave(
        platform, title_id, name, title=str(info.get('MAINTITLE') or info.get('TITLE') or ''),
        subtitle=str(info.get('SUBTITLE') or info.get('SUB_TITLE') or ''),
        account=(account if isinstance(account, bytes) else str(account).encode()).strip(b'\0'), place=place,
        files={n: read for n, read in own.items() if not SYSTEM.fullmatch(n)}, system=sidecars | system)
    if platform == 'ps5':
        save.room = (int(info.get('SAVEDATA_BLOCKS') or 0) + int(info.get('SYSTEM_BLOCKS') or 0)) * BLOCK or None
    return save


def find(paths: list[Path]) -> list[ConsoleSave]:
    """The decrypted PlayStation saves in these folders and ZIPs."""
    found = []
    for path in paths:
        files = _listing(path)
        roots = sorted({root for name in files if (root := _root(name)) is not None})
        for root in roots:
            above = _parent(root)
            alone = root and [_parent(r) for r in roots if r].count(above) == 1
            sidecars = {name: read for name, read in files.items()
                        if alone and name.startswith(above) and SIDECAR.fullmatch(name[len(above):])}
            # The top of an export has no name of its own: call it after the folder or ZIP.
            save = _save(files, root, sidecars, (path.name if path.is_dir() else path.stem) or 'save')
            if save:
                found.append(save)
    return found


def encrypted(paths: list[Path]) -> bool:
    """Whether these hold saves as the console stores them, which only the console can open."""
    for path in paths:
        for read in _listing(path).values():
            try:
                head = read(16)
            except (OSError, zipfile.BadZipFile, NotImplementedError, RuntimeError):
                continue
            if head[:8] == b'pfsSKKey' or head[8:] == (20130315).to_bytes(8, 'little'):
                return True
    return False


# ---- as saves of a game ------------------------------------------------------

def _decode(game: Game, console: ConsoleSave) -> list[Save]:
    try:
        return game.decode_console(console)
    except (struct.error, LookupError, ValueError, OverflowError):
        raise SaveError(f'{console.name}: damaged, or a kind of save savebridge doesn\'t know') from None


def _of(game: Game, found: list[ConsoleSave]) -> list[ConsoleSave]:
    """The saves of ``game`` in an export, all from one version and one player."""
    has = '\n  '.join(sorted({c.label() for c in found}))
    if not game.playstation:
        raise SaveError(f'savebridge can\'t convert PlayStation saves of {game.name} yet: it needs a real one to '
                        f'learn the layout from. Open an issue to help add it. This export has:\n  {has}')
    mine = [c for c in found if c.title_id in game.playstation]
    if not mine:
        # Perhaps from a region that savebridge doesn't know. Then the files have to say what they are.
        known = {title_id for g in GAMES.values() for title_id in g.playstation}
        for console in found:
            try:
                if console.title_id not in known and _decode(game, console):
                    mine.append(console)
            except SaveError:
                pass
    if not mine:
        raise SaveError(f'no {game.name} saves in this export. It has:\n  {has}')
    names = [c.name for c in mine]
    accounts = {c.account for c in mine} - {b''}
    if len({c.title_id for c in mine}) > 1 or len(accounts) > 1 or len(set(names)) < len(names):
        places = '\n  '.join(sorted(f'{c.place}: {c.label()}' for c in mine))
        raise SaveError(f'this export has several sets of {game.name} saves. Choose the folder of one:\n  {places}')
    return mine


def _read(game: Game, consoles: list[ConsoleSave]) -> tuple[ReadResult, dict[str, ConsoleSave]]:
    """The saves, and the console save that each is in."""
    r, homes = ReadResult(), {}
    for console in consoles:
        try:
            for save in _decode(game, console):
                r.saves[save.key] = save
                homes[save.key] = console
        except SaveError as e:
            r.warnings.append(str(e))
    return r, homes


def untested(game: Game, direction: str) -> list[str]:
    """A warning, until someone has seen a save of this game load after it crossed over."""
    if direction in game.verified:
        return []
    return [f'Not tried in the game yet: nobody has confirmed that {game.name} loads a save that crossed over '
            f'between PlayStation and PC. Please report whether yours does.']


def platforms_of(game: Game) -> list[str]:
    """The PlayStations whose saves of ``game`` can be converted: 'ps4', 'ps5'."""
    return sorted({'ps5' if title_id.startswith('PPSA') else 'ps4' for title_id in game.playstation})


def scan(game: Game, found: list[ConsoleSave]) -> ReadResult:
    """The saves of ``game`` in an export, in their platform-neutral form."""
    mine = _of(game, found)
    r, _ = _read(game, mine)
    if r.saves:
        r.warnings += untested(game, f'{mine[0].platform}-to-pc')
    return r


class Export:
    """A player's own export of a game, for saves to go into."""

    def __init__(self, game: Game, path: Path):
        found = find([path])
        if not found:
            raise SaveError(ENCRYPTED if encrypted([path]) else
                            'no PlayStation save found there. Choose a decrypted export from the save tool on your '
                            'console: a folder or ZIP that has a sce_sys/param.sfo for each save.')
        self.game = game
        self.path = path
        self.consoles = _of(game, found)
        self.current, self.homes = _read(game, self.consoles)

    @property
    def platform(self) -> str:
        return self.consoles[0].platform

    def __str__(self) -> str:
        return NAMES[self.platform]

    def read(self) -> ReadResult:
        return self.current

    def home(self, save: Save) -> ConsoleSave:
        """The console save that ``save`` goes into. The console has to have made it."""
        if save.key in self.homes:
            return self.homes[save.key]
        if self.game.console_shared and self.homes:
            return next(iter(self.homes.values()))
        have = ', '.join(sorted(self.homes, key=self.game.key_order)) or 'nothing'
        raise SaveError(f'your {self} export has no {save.key} (it has: {have}). savebridge can only fill a save that '
                        f'the console made, so save there once and export it again, or use a slot map to put this '
                        f'save into one that is there.')

    def prepare(self, saves: list[Save]) -> tuple[list[Save], list[str]]:
        """What will actually be written, and what the player should know about it."""
        game, notes = self.game, []
        saves = game.prepare([game.for_console(s, self.home(s)) for s in saves], self.current.saves)
        for home in self.consoles:
            notes += home.notes
        newest = max(map(game.made_with, self.current.saves.values()), default=())
        newer = [s.key for s in saves if newest and game.made_with(s) > newest]
        if newer:
            notes.append(f'{", ".join(newer)}: made with a newer version of the game than any save in your export. '
                         f'Update the game on the console first, or it may refuse to load it.')
        return saves, notes + untested(game, f'pc-to-{self.platform}')

    def changes(self, saves: list[Save]) -> dict[str, dict[str, bytes | None]]:
        """The files that change in each console save. ``None`` means that a file goes."""
        out: dict[str, dict[str, bytes | None]] = {}
        for save in saves:
            home = self.home(save)
            out.setdefault(home.place, {}).update(self.game.encode_console(save, home))
        for home in self.consoles:
            left = home.free() if home.place in out else None
            for name, data in out.get(home.place, {}).items():
                if left is not None:
                    left -= home.takes(data or b'') - home.takes(home.read(name) if name in home.files else b'')
            if left is not None and left < 0:
                raise SaveError(f'{home.name} has {home.room / 2**20:.1f} MB on your {self}, and this needs '
                                f'{-left / 2**20:.1f} MB more')
        return out

    def write(self, saves: list[Save], out: Path) -> None:
        """Puts copies of the console saves that change in ``out``, a new folder."""
        changes = self.changes(saves)
        if out.exists() and (not out.is_dir() or any(out.iterdir())):
            raise SaveError('there is already something in that folder; choose a new one')
        if self.path.is_dir() and out.resolve().is_relative_to(self.path.resolve()):
            raise SaveError('choose a folder outside your export, which stays as it is')
        for home in self.consoles:
            if home.place not in changes:
                continue
            changed = changes[home.place]
            copies = home.system | {f'{home.place}/{n}': read for n, read in home.files.items() if n not in changed}
            for name, read in copies.items():
                _put(out / name, read())
            for name, data in changed.items():
                if data is not None:
                    _put(out / home.place / name, data)
        after = _read(self.game, _of(self.game, find([out])))[0].saves
        for save in saves:
            if save.key not in after or after[save.key].parts != save.parts:
                raise SaveError(f'verification failed for {save.key}; don\'t use the files that were written')


def beside(path: Path) -> Path:
    """A new folder next to an export, for the copy with other saves in it."""
    name = f'{path.name if path.is_dir() else path.stem} with PC saves'
    tries = (path.with_name(f'{name} {n}' if n > 1 else name) for n in range(1, 1000))
    return next(folder for folder in tries if not folder.exists())


ENCRYPTED = ('these PlayStation saves are still encrypted, and only the console can open them. Export them '
             'decrypted with a save tool on the console, then try again.')


def _put(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
