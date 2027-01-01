"""BioShock Infinite (Steam app 8870, Xbox package 79ACB67D.BioShockInfinite, the Legacy Edition).

    Steam  userdata/<account id>/8870/remote/SaveData/
               <Checkpoint>-<episode>_<M>_<D>_<YYYY>_<h>_<m>_<s>_<counter>.bkm or .sav
    Xbox   container <TTTTTTTT><CC>0<E><NN>000.bkm or .sav, blob data

.bkm files are the chapter-select bookmarks, .sav files the other checkpoints.
Xbox container names are base-32 numbers, least significant digit first: T is the
save time in seconds since 0001-01-01, C the checkpoint's number, E the episode
(0 main story, 1 Clash in the Clouds, 2 and 3 Burial at Sea) and N the save counter.

The save itself is the same on both stores apart from its head:

    Steam  MD5 of the rest, u32 0xC24860DB, ... u32 table offset (counts the MD5)
    Xbox                    u32 0xC24860DA, ... u32 table offset

Logical saves hold the Xbox bytes. Keys are Steam's file names without the
counter, which is only a sequence number and is picked again for each target.

No account ID anywhere. The profile (profile.bin, container ProfileData) holds
settings and unlocks for the whole account, so it is left alone.
"""

from __future__ import annotations

import datetime as dt
import hashlib
import os
import re
import struct
from pathlib import Path

from ..platforms import STEAM_ID64_BASE, Account, SteamAccount, steam_install
from .base import Game, ReadResult, Save, SaveError

STEAM_MAGIC, XBOX_MAGIC = 0xC24860DB, 0xC24860DA
MD5_SIZE = 16
TABLE_OFFSET = 16  # where the head keeps the offset of the name table
FOOTER = bytes.fromhex('b28125c1')

EPISODES = {0: 'main story', 1: 'Clash in the Clouds', 2: 'Burial at Sea 1', 3: 'Burial at Sea 2'}
CLASH = 1

# Checkpoint numbers: positions in the game's CheckpointDisplayInfo lists. Numbers
# not listed here have no confirmed Steam name (see research.md).
CHECKPOINTS: dict[int, dict[int, str]] = {
    0: dict(enumerate((
        'TWN', 'TC_PreLottery', 'TWN2', 'TWN3', 'LizT', 'BW', 'BW2', 'BW3', 'BW_InTheMuseum',
        'BW_HoH_SjCrate', 'BW_MuseumAmbush', 'SFink_Docks', 'SFink_RescueLiz', 'SFink_LizRescued',
        'Fink2', 'SFink_Hub01A', 'SFink_FinktonHub', 'SFink_GunShop', 'SFink_GoodClub', 'Fink3',
        'SFink_Lockup01', 'SFink_Lockup02', 'SFink_ToFactory', 'SFink_ToFactoryZep', 'Fink4',
        'Emp', 'EMP_Funicular', 'EMP2', 'EMP_Cemetery', 'DCom', 'DCOM_FirstFloor', 'DCOM_Warden',
        'DCOM_Operating', 'CHU', 'CHU_Hangar', 'CHU_Interior', 'CHU_Top', 'LutT_Start',
        'S_Light_P'))) | {41: 'Fink', 116: 'LutT_Surface'},
    1: {1: 'DLCA_Save'},
    2: {1: 'S_RAP_P', 2: 'RAP_BookersOffice', 7: 'DEPT_MAIN_Arrived', 10: 'DEPT_MAIN_Atrium',
        18: 'DEPT_MAIN_ReachedTheTram', 19: 'DEPT_STOREA_Arrived'},
    3: {3: 'Rap_ToyStore', 29: 'Col_Start', 46: 'Rap_ReturnToRapture', 54: 'Par_Start',
        56: 'Clinic_Fontaines', 57: 'Clinic_Suchongs', 58: 'Clinic_FontaineOfficeReturn',
        59: 'Clinic_SuchongsLabs'},
}
NUMBERS = {(ep, name.lower()): n for ep, names in CHECKPOINTS.items() for n, name in names.items()}
UNNAMED = re.compile(r'checkpoint(\d+)')  # an Xbox checkpoint with no confirmed Steam name

STAMP = r'(\w+)-([0-3])_(\d+)_(\d+)_(\d{4})_(\d+)_(\d+)_(\d+)'
STEAM_NAME = re.compile(STAMP + r'_(\d+)\.(bkm|sav)')
KEY = re.compile(STAMP + r'\.(bkm|sav)')
XBOX_NAME = re.compile(r'([0-9A-V]{8})([0-9A-V]{2})0([0-3])([0-9A-V]{2})000\.(bkm|sav)')

DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUV'
EPOCH = dt.datetime(1, 1, 1)


def base32(n: int, width: int) -> str:
    out = ''
    for _ in range(width):
        n, d = divmod(n, 32)
        out += DIGITS[d]
    if n:
        raise SaveError('number too large for an Xbox save name')
    return out


def unbase32(s: str) -> int:
    return sum(DIGITS.index(c) * 32 ** i for i, c in enumerate(s))


def check(body: bytes) -> bytes:
    """``body`` (a save in the Xbox layout) if its head, table offset and footer hold up."""
    if len(body) < 24 or struct.unpack_from('<I', body)[0] != XBOX_MAGIC:
        raise SaveError('not a BioShock Infinite save')
    table = struct.unpack_from('<I', body, TABLE_OFFSET)[0]
    if not TABLE_OFFSET + 4 <= table < len(body) or body[-4:] != FOOTER:
        raise SaveError('BioShock Infinite save is damaged or incomplete')
    return body


def _rehead(body: bytes, magic: int, shift: int) -> bytes:
    out = bytearray(body)
    struct.pack_into('<I', out, 0, magic)
    table = struct.unpack_from('<I', body, TABLE_OFFSET)[0] + shift
    if table < 0:
        raise SaveError('BioShock Infinite save is damaged or incomplete')
    struct.pack_into('<I', out, TABLE_OFFSET, table)
    return bytes(out)


def from_steam(data: bytes) -> bytes:
    body = data[MD5_SIZE:]
    if len(body) < 24 or struct.unpack_from('<I', body)[0] != STEAM_MAGIC:
        raise SaveError('not a BioShock Infinite Steam save')
    if hashlib.md5(body).digest() != data[:MD5_SIZE]:
        raise SaveError('BioShock Infinite save is damaged (its checksum is wrong)')
    return check(_rehead(body, XBOX_MAGIC, -MD5_SIZE))


def to_steam(body: bytes) -> bytes:
    out = _rehead(check(body), STEAM_MAGIC, MD5_SIZE)
    return hashlib.md5(out).digest() + out


def make_key(name: str, episode: int, when: dt.datetime, ext: str) -> str:
    return (f'{name}-{episode}_{when.month}_{when.day}_{when.year}_'
            f'{when.hour}_{when.minute}_{when.second}.{ext}')


def split_key(key: str) -> tuple[str, int, dt.datetime, str]:
    """(checkpoint, episode, save time, extension)."""
    m = KEY.fullmatch(key)
    if not m:
        raise SaveError(f'not a BioShock Infinite save: {key}')
    name, episode, month, day, year, *clock, ext = m.groups()
    try:
        return name, int(episode), dt.datetime(int(year), int(month), int(day), *map(int, clock)), ext
    except ValueError:
        raise SaveError(f'bad date in save name: {key}') from None


def steam_key(filename: str) -> str | None:
    """Logical key of a Steam file name, with the checkpoint's usual capitals."""
    m = STEAM_NAME.fullmatch(filename)
    if not m:
        return None
    name, episode, month, day, year, *clock, _, ext = m.groups()
    n = NUMBERS.get((int(episode), name.lower()))
    if n is not None:
        name = CHECKPOINTS[int(episode)][n]
    return f'{name}-{episode}_{"_".join(str(int(v)) for v in (month, day, year, *clock))}.{ext}'


def pick_counter(used: dict[str, int], key: str) -> int:
    """Counter for a new save. ``used`` maps the target's keys to their counters.

    A checkpoint's .bkm and .sav share one. New saves get the lowest free number,
    so the player's own latest save stays the latest.
    """
    stem = key.rpartition('.')[0]
    for other, n in used.items():
        if other.rpartition('.')[0] == stem:
            return n
    taken = set(used.values())
    return next(n for n in range(1, len(taken) + 2) if n not in taken)


class BioShockInfinite(Game):
    id = 'bioshock-infinite'
    name = 'BioShock Infinite'
    verified = ('steam-to-xbox',)
    note = 'Imported saves are added next to yours; Clash in the Clouds only when picked'
    steam_app_id = 8870
    xbox_package_prefix = '79ACB67D.BioShockInfinite_'
    store_id = 'BTC8BR7V276X'
    # The Xbox build is XGame.exe; the full name keeps Windows' XGameHelper.exe out.
    process_prefixes = ('bioshockinfinite', 'xgame.exe')

    def key_order(self, key: str) -> tuple:
        _, episode, when, ext = split_key(key)
        return (episode, when, ext)

    def default_keys(self, keys: list[str]) -> list[str]:
        """All but Clash in the Clouds, which keeps a single save the import could
        displace, and Xbox checkpoints whose Steam name isn't known."""
        def wanted(key: str) -> bool:
            name, episode, _, _ = split_key(key)
            return episode != CLASH and not UNNAMED.fullmatch(name)
        return [k for k in keys if wanted(k)]

    def describe(self, save: Save) -> str:
        _, episode, when, ext = split_key(save.key)
        kind = 'chapter' if ext == 'bkm' else 'checkpoint'
        return f'{EPISODES[episode]}, {kind} save, {when:%Y-%m-%d %H:%M}'

    # ---- Steam ----------------------------------------------------------------

    def save_dir(self, platform: str, account: Account) -> Path:
        steam = steam_install() or Path(r'C:\Program Files (x86)\Steam')
        account_id = account.steamid64 - STEAM_ID64_BASE if isinstance(account, SteamAccount) else 0
        return steam / 'userdata' / str(account_id) / str(self.steam_app_id) / 'remote' / 'SaveData'

    @staticmethod
    def _steam_files(root: Path) -> dict[str, Path]:
        found = {}
        for f in sorted(root.glob('*')) if root.is_dir() else []:
            key = steam_key(f.name)
            if key:
                found[key] = f
        return found

    def read_files(self, platform: str, root: Path) -> ReadResult:
        r = ReadResult()
        for key, f in self._steam_files(root).items():
            try:
                r.saves[key] = Save(key, {'data': from_steam(f.read_bytes())}, str(root), split_key(key)[2])
            except SaveError as e:
                r.warnings.append(f'{f.name}: {e}')
        return r

    def write_files(self, platform: str, root: Path, save: Save) -> None:
        if UNNAMED.fullmatch(split_key(save.key)[0]):
            raise SaveError(f"{save.key}: this checkpoint's Steam name isn't known yet")
        files = self._steam_files(root)
        p = files.get(save.key)
        if p is None:
            used = {k: int(STEAM_NAME.fullmatch(f.name).group(9)) for k, f in files.items()}
            stem, _, ext = save.key.rpartition('.')
            p = root / f'{stem}_{pick_counter(used, save.key)}.{ext}'
        root.mkdir(parents=True, exist_ok=True)
        tmp = p.with_name(p.name + '.savebridge-tmp')
        tmp.write_bytes(to_steam(save.parts['data']))
        os.replace(tmp, p)

    # ---- Xbox -----------------------------------------------------------------

    def xbox_key(self, container: str) -> str | None:
        m = XBOX_NAME.fullmatch(container)
        if not m:
            return None
        episode, number = int(m.group(3)), unbase32(m.group(2))
        try:
            when = EPOCH + dt.timedelta(seconds=unbase32(m.group(1)))
        except OverflowError:
            return None
        name = CHECKPOINTS[episode].get(number, f'checkpoint{number}')
        return make_key(name, episode, when, m.group(5))

    def xbox_container(self, key: str, existing: list[str]) -> str:
        used = {}
        for container in existing:
            k = self.xbox_key(container)
            if k == key:
                return container
            if k:
                used[k] = unbase32(container[12:14])
        name, episode, when, ext = split_key(key)
        unnamed = UNNAMED.fullmatch(name)
        number = int(unnamed.group(1)) if unnamed else NUMBERS.get((episode, name.lower()))
        if number is None:
            raise SaveError(f"{key}: this checkpoint's Xbox number isn't known yet")
        seconds = int((when - EPOCH).total_seconds())
        return (f'{base32(seconds, 8)}{base32(number, 2)}0{episode}'
                f'{base32(pick_counter(used, key), 2)}000.{ext}')

    def decode_xbox(self, container: str, blobs: dict[str, bytes]) -> Save:
        if 'data' not in blobs:
            raise SaveError(f'{container}: no data blob')
        key = self.xbox_key(container)
        return Save(key, {'data': check(blobs['data'])}, container, split_key(key)[2])

    def encode_xbox(self, save: Save) -> dict[str, bytes]:
        return {'data': check(save.parts['data'])}

    # ---- importing ------------------------------------------------------------

    def identify(self, data: bytes, name: str, strict: bool = True) -> Save | None:
        folder, _, filename = name.replace('\\', '/').rpartition('/')
        key = steam_key(filename)
        if key:
            return Save(key, {'data': from_steam(data)}, folder, split_key(key)[2])
        container = folder.rpartition('/')[2] if filename == 'data' else filename
        key = self.xbox_key(container)
        if key is None:
            return None
        return Save(key, {'data': check(data)}, folder, split_key(key)[2])
