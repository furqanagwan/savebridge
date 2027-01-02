"""BioShock 2 Remastered with Minerva's Den, now called Legacy Edition (Steam app 409720,
Xbox package 79ACB67D.5993561b-0f7f-4f86-a385-0bfdcfe22a01).

Every save stands on its own. <name> is when it was made, <M>_<D>_<YYYY>_<h>_<m>_<s>,
or AutoSave, QuickSave or DLCAutoSave.

    Steam  Documents/BioshockHD/Bioshock2/SaveGames/<name>.bsb, which holds
               text <name>, text label, data DLContentInfo.pkg,
               number of files (1), text "mainSave.bsg", data mainSave.bsg
    Xbox   three containers, each with the one blob data:
               BIO2_SaveGames/<name>.bsh                 the label in ASCII, no NUL
               BIO2_SaveGames/<name>/DLContentInfo.pkg   which DLC the save needs
               BIO2_SaveGames/<name>/mainSave.bsg        the level with everything in it

The label is "<map> - <M>/<D>/<YYYY> <h>:<mm>:<ss>". Numbers in a .bsb are Unreal's compact
indices. A text is the number of its characters, NUL included, and then UTF-16; data is the
number of bytes and then the bytes. The two files are the same on both stores.

They are Unreal Engine 2 packages:

    u32 0x9E2A83C1, u16 version 143, u16 licensee 59, u32 flags, u32 number and u32 offset
    of the names, the exports and the imports, 16 bytes GUID, u32 1, u32 exports, u32 names
    mainSave.bsg has flag 0x20000 and is compressed from here on:
    u32 number of blocks, u32 offset of each block
    a block: u32 packed size, u32 size (32768, the last one less), zlib stream

Offsets in the head of a compressed package are those in the unpacked one.

Scripts that were running are in the objects they belong to. Each call is its place in the
code before, u32 1, the function, its object, u32 size of its variables, the variables. With
64 bit that size is another for some functions, and the game crashes if it isn't right.

No account ID anywhere. mainSave.bsg has the name of the PC it was made on, as the text
property ComputerName of LevelInfo. Shared saves don't, and are not compressed. The Xbox
container Bio2UserSettings.xb1 has the player's settings, so it is left alone.
"""

from __future__ import annotations

import datetime as dt
import os
import re
import struct
import zlib
from dataclasses import replace
from itertools import accumulate
from pathlib import Path

from ..platforms import Account, XboxAccount, documents_dir
from .base import Game, ReadResult, Save, SaveError, check_unpacked, reading
from .bioshock_2_calls import CALLS

LABEL, DLC, MAIN = PARTS = ('label.bsh', 'DLContentInfo.pkg', 'mainSave.bsg')   # of a save
XBOX_FOLDER = 'BIO2_SaveGames'
XBOX_ENDINGS = {'.bsh': LABEL, '/DLContentInfo.pkg': DLC, '/mainSave.bsg': MAIN}
XBOX_NAME = r'([^/]+)(%s)' % '|'.join(map(re.escape, XBOX_ENDINGS))   # after the folder

NAME = re.compile(r'\d+_\d+_\d{4}_\d+_\d+_\d+')
LABEL_TEXT = re.compile(rb'([\w-]+) - (\d+)/(\d+)/(\d{4}) (\d+):(\d+):(\d+)')
LEVELS = {
    'Prelude-2': 'Adonis Luxury Resort', 'WelcomeBack': 'The Atlantic Express', 'Education': 'Ryan Amusements',
    'Ghetto': "Pauper's Drop", 'Redlight': 'Siren Alley', 'Gallery': 'Dionysus Park',
    'Abyss': 'Fontaine Futuristics', 'Eden': 'Outer Persephone', 'Gulag': 'Inner Persephone',
    'Minerva_A': "Minerva's Den", 'Minerva_B': "Minerva's Den: Operations",
    'Minerva_C': "Minerva's Den: The Thinker",
}

MAGIC = struct.pack('<I2H', 0x9E2A83C1, 143, 59)
FLAGS, HEAD = 8, 64        # where a package has its flags, and the size of its head
COMPRESSED = 0x20000
BLOCK = 32768
TEXT = 13                  # the type of a text property
SIZES = (1, 2, 4, 12, 16)  # of a property, by its code; codes 5 to 7: see the next 1, 2 or 4 bytes
DAMAGED = 'BioShock 2 save is damaged or incomplete'


# ---- what Unreal writes ------------------------------------------------------------

def compact(n: int) -> bytes:
    """A number as a compact index: 6 bits and then 7 per byte, each with a bit for "more"."""
    out, n = [n & 0x3F | (0x40 if n > 0x3F else 0)], n >> 6
    while n:
        out.append(n & 0x7F | (0x80 if n > 0x7F else 0))
        n >>= 7
    return bytes(out)


def text(s: str) -> bytes:
    data = (s + '\0').encode('utf-16-le')
    return compact(len(data) // 2) + data


class Reader:
    def __init__(self, data: bytes, at: int = 0):
        self.data, self.at = data, at

    def take(self, size: int) -> bytes:
        self.at += size
        if self.at > len(self.data):
            raise SaveError(DAMAGED)
        return self.data[self.at - size:self.at]

    def number(self) -> int:
        """A compact index. None of those read here is negative (bit 7 of the first byte)."""
        byte = self.take(1)[0]
        n, more = byte & 0x3F, byte & 0x40
        for shift in (6, 13, 20, 27):
            if more:
                byte = self.take(1)[0]
                n, more = n | (byte & 0x7F) << shift, byte & 0x80
        return n

    def text(self) -> str:
        return self.take(2 * self.number()).decode('utf-16-le', 'replace').removesuffix('\0')


# ---- packages ----------------------------------------------------------------------

def _flags(package: bytes) -> int:
    if len(package) < HEAD or not package.startswith(MAGIC):
        raise SaveError('not a save of BioShock 2: Legacy Edition (Remastered)')
    return int.from_bytes(package[FLAGS:FLAGS + 4], 'little')


def _head(package: bytes, flags: int) -> bytes:
    return package[:FLAGS] + struct.pack('<I', flags) + package[FLAGS + 4:HEAD]


def _blocks(package: bytes) -> list[tuple[bytes, int]]:
    """The zlib streams of a package and how much is in each. Empty if it isn't compressed."""
    if not _flags(package) & COMPRESSED:
        return []
    out = []
    try:
        count, = struct.unpack_from('<I', package, HEAD)
        starts = struct.unpack_from(f'<{count}I', package, HEAD + 4)
        if starts[:1] != (HEAD + 4 + 4 * count,):
            raise SaveError(DAMAGED)
        check_unpacked(count * BLOCK)
        for start, end in zip(starts, (*starts[1:], len(package))):
            packed, size = struct.unpack_from('<2I', package, start)
            if start + 8 + packed != end or size > BLOCK:
                raise SaveError(DAMAGED)
            out.append((package[start + 8:end], size))
    except struct.error:
        raise SaveError(DAMAGED) from None
    return out


def unpack(package: bytes) -> bytes:
    """A package without compression. This checks all of it, because zlib has checksums."""
    blocks = _blocks(package)
    if not blocks:
        return package
    out = [_head(package, _flags(package) & ~COMPRESSED)]
    for stream, size in blocks:
        z = zlib.decompressobj()
        try:
            out.append(z.decompress(stream, size + 1))
        except zlib.error:
            raise SaveError(DAMAGED) from None
        if len(out[-1]) != size or not z.eof or z.unused_data:
            raise SaveError(DAMAGED)
    return b''.join(out)


def pack(package: bytes) -> bytes:
    """A package compressed like the game does it."""
    flags = _flags(package)
    if flags & COMPRESSED:
        return package
    blocks = [package[i:i + BLOCK] for i in range(HEAD, len(package), BLOCK)]
    streams = [zlib.compress(b, 6) for b in blocks]
    starts = accumulate((8 + len(s) for s in streams[:-1]), initial=HEAD + 4 + 4 * len(streams))
    return b''.join([_head(package, flags | COMPRESSED), struct.pack(f'<{1 + len(streams)}I', len(streams), *starts),
                     *(struct.pack('<2I', len(s), len(b)) + s for s, b in zip(streams, blocks))])


def _letters(package: bytes, at: int) -> slice | None:
    """Where a text property has its letters, if one has its type and size at ``at``."""
    r = Reader(package, at)
    try:
        kind, = r.take(1)
        if kind & 0x8F != TEXT:
            return None
        code = kind >> 4
        size = SIZES[code] if code < 5 else int.from_bytes(r.take(1 << code - 5), 'little')
        end = r.at + size
        length = r.number()
    except SaveError:
        return None
    nul = r.at + 2 * length - 2
    return slice(r.at, nul) if length and nul + 2 == end and package[nul:end] == b'\0\0' else None


def without_computer_name(package: bytes) -> bytes:
    """An unpacked package with an X for every letter of the name of the PC it was made on."""
    if 'computername'.encode('utf-16-le') not in package.lower():
        return package
    count, at = struct.unpack_from('<2I', package, FLAGS + 4)
    names, numbers = Reader(package, at), []
    for n in range(count):
        if names.text().lower() == 'computername':
            numbers.append(n)
        names.take(8)
    out, found = bytearray(package), False
    for n in numbers:
        start = compact(n) + bytes(4)   # of a property: the number of its name, and four zeros
        for m in re.finditer(b'(?=%s)' % re.escape(start), package):
            letters = _letters(package, m.start() + len(start))
            if letters:
                out[letters], found = b'X\0' * ((letters.stop - letters.start) // 2), True
    if not found:
        raise SaveError("can't be shared: it has the name of the PC it was made on, in a place that "
                        "Savebridge doesn't know")
    return bytes(out)


def _running(package: bytes) -> list[tuple[int, int, int]]:
    """Where an unpacked package has the size of a call's variables: (position, size now, with 64 bit)."""
    count, at, _, _, imports, imports_at = struct.unpack_from('<6I', package, FLAGS + 4)
    r, names = Reader(package, at), []
    for _ in range(count):
        names.append(r.text().lower())
        r.take(8)
    r.at, found = imports_at, []
    for _ in range(imports):   # package and name of its class, what it is in, its name
        r.number(), r.take(4)
        kind = r.number()
        owner, = struct.unpack('<4xi', r.take(8))
        found.append((names[kind], owner, names[r.number()]))
        r.take(4)
    sizes = {}
    for n, (kind, owner, name) in enumerate(found):
        if kind != 'function':
            continue
        path = [name]
        while owner < 0 and len(path) < 9:
            _, owner, name = found[-owner - 1]
            path.insert(0, name)
        if '.'.join(path) in CALLS:
            reference = bytearray(compact(n + 1))
            reference[0] |= 0x80   # negative: an import
            sizes[bytes(reference)] = CALLS['.'.join(path)]
    if not sizes:
        return []
    out = []
    call = re.compile(rb'(?s)\x01\0\0\0(?=(%s)(?:[\0-\x3f]|[\x40-\x7f][\x80-\xff]{0,3}[\0-\x7f])(....))'
                      % b'|'.join(map(re.escape, sizes)))
    for m in call.finditer(package):
        old, new = sizes[m[1]]
        if int.from_bytes(m[2], 'little') == old:
            out.append((m.start(2), old, new))
    return out


def for_64_bit(package: bytes) -> bytes:
    """A mainSave.bsg that the 64-bit game can load. Nothing changes if it already can."""
    plain = unpack(package)
    with reading('mainSave.bsg is '):
        found = _running(plain)
    if not found:
        return package
    out = bytearray(plain)
    for at, _, size in found:
        struct.pack_into('<I', out, at, size)
    return pack(bytes(out))


# ---- saves -------------------------------------------------------------------------

def from_steam(data: bytes) -> tuple[str, dict[str, bytes]]:
    """The name in a .bsb file, and the parts of the save."""
    r = Reader(data)
    name, label, dlc = r.text(), r.text(), r.take(r.number())
    if r.number() != 1 or r.text() != MAIN:
        raise SaveError(DAMAGED)
    main = r.take(r.number())
    if r.at != len(data):
        raise SaveError(DAMAGED)
    return name, {LABEL: label.encode('ascii', 'replace'), DLC: dlc, MAIN: main}


def to_steam(name: str, parts: dict[str, bytes]) -> bytes:
    dlc, main = parts[DLC], parts[MAIN]
    return b''.join([text(name), text(parts[LABEL].decode('ascii')), compact(len(dlc)), dlc,
                     compact(1), text(MAIN), compact(len(main)), main])


def split_label(label: bytes) -> tuple[str, dt.datetime]:
    """(map, when the save was made)."""
    m = LABEL_TEXT.fullmatch(label)
    if not m:
        raise SaveError(DAMAGED)
    month, day, year, *clock = map(int, m.groups()[1:])
    try:
        return m[1].decode(), dt.datetime(year, month, day, *clock)
    except ValueError:
        raise SaveError(DAMAGED) from None


def ordinary(save: Save) -> Save:
    """``save`` with the name of an ordinary save, so that an AutoSave can't replace another."""
    if NAME.fullmatch(save.key):
        return save
    t = split_label(save.parts[LABEL])[1]
    return save.with_key(f'{t.month}_{t.day}_{t.year}_{t.hour}_{t.minute}_{t.second}')


def join(pieces: list[Save]) -> tuple[list[Save], list[str]]:
    """Whole saves from their parts, which the Xbox version keeps apart, and what is wrong with others."""
    found: dict[tuple[str, str], dict[str, bytes]] = {}
    for p in pieces:
        found.setdefault((p.source, p.key), {}).update(p.parts)
    saves, warnings = [], []
    for (source, key), parts in found.items():
        missing = [part for part in PARTS if part not in parts]
        try:
            if missing:
                raise SaveError(f'{" and ".join(missing)} missing')
            _blocks(parts[DLC])
            _blocks(parts[MAIN])
            saves.append(Save(key, {part: parts[part] for part in PARTS}, source, split_label(parts[LABEL])[1]))
        except SaveError as e:
            warnings.append(f'{key}: {e}')
    return saves, warnings


class BioShock2(Game):
    id = 'bioshock-2'
    name = 'BioShock 2: Legacy Edition'
    note = 'Formerly called Remastered. Imported saves are added next to yours, autosaves as ordinary saves.'
    steam_app_id = 409720
    steam_per_account = False
    xbox_package_prefix = '79ACB67D.5993561b-0f7f-4f86-a385-0bfdcfe22a01_'
    store_id = 'BP8T903FZL2X'
    process_prefixes = ('bioshock2',)
    verified = ('steam-to-xbox',)

    def key_order(self, key: str) -> tuple:
        if not NAME.fullmatch(key):
            return (), key
        month, day, year, *clock = map(int, key.split('_'))
        return (year, month, day, *clock), key

    def describe(self, save: Save) -> str:
        level, when = split_label(save.parts[LABEL])
        return f'{LEVELS.get(level, level)}, {when:%Y-%m-%d %H:%M}'

    # ---- Steam ----------------------------------------------------------------

    def save_dir(self, platform: str, account: Account) -> Path:
        return documents_dir() / 'BioshockHD' / 'Bioshock2' / 'SaveGames'

    def read_files(self, platform: str, root: Path) -> ReadResult:
        pieces, damaged = [], []
        for f in sorted(root.glob('*.bsb')):
            try:
                pieces.append(Save(f.stem, from_steam(f.read_bytes())[1], str(f)))
            except SaveError as e:
                damaged.append(f'{f.name}: {e}')
        saves, warnings = join(pieces)
        return ReadResult({s.key: s for s in saves}, damaged + warnings)

    def write_files(self, platform: str, root: Path, save: Save) -> None:
        root.mkdir(parents=True, exist_ok=True)
        p = root / f'{save.key}.bsb'
        tmp = p.with_name(p.name + '.savebridge-tmp')
        tmp.write_bytes(to_steam(save.key, save.parts))
        os.replace(tmp, p)

    # ---- Xbox -----------------------------------------------------------------

    def xbox_key(self, container: str) -> str | None:
        m = re.fullmatch(f'{XBOX_FOLDER}/{XBOX_NAME}', container)
        return m[1] if m else None

    def decode_xbox_all(self, container: str, blobs: dict[str, bytes]) -> list[Save]:
        m = re.fullmatch(f'{XBOX_FOLDER}/{XBOX_NAME}', container)
        if not m:
            return []
        if 'data' not in blobs:
            raise SaveError('no data blob')
        return [Save(m[1], {XBOX_ENDINGS[m[2]]: blobs['data']}, f'{XBOX_FOLDER}/{m[1]}')]

    def join_xbox(self, found: list[tuple[Save, int]]) -> ReadResult:
        saves, warnings = join([s for s, _ in found])
        return ReadResult({s.key: s for s in saves}, warnings)

    def encode_xbox_all(self, save: Save, existing: list[str]) -> dict[str, dict[str, bytes]]:
        return {f'{XBOX_FOLDER}/{save.key}{ending}': {'data': save.parts[part]}
                for ending, part in XBOX_ENDINGS.items()}

    # ---- importing ------------------------------------------------------------

    def identify(self, data: bytes, name: str, strict: bool = True) -> Save | None:
        path = name.replace('\\', '/')
        m = re.fullmatch(f'(.*/)?{XBOX_NAME}/data', path)
        if m:
            save = Save(m[2], {XBOX_ENDINGS[m[3]]: data}, m[1] or '')
        elif path.lower().endswith('.bsb'):
            key, parts = from_steam(data)
            save = Save(key, parts, name)
        else:
            return None
        if strict and MAIN in save.parts:
            unpack(save.parts[MAIN])
        return save

    def import_root(self, folder: str) -> str:
        return ''   # every save stands on its own, so they can come from many folders

    def collect(self, found: list[Save]) -> ReadResult:
        saves, warnings = join(found)
        r = ReadResult(warnings=warnings)
        for s in map(ordinary, saves):
            if s.key in r.saves and r.saves[s.key].parts != s.parts:
                r.warnings.append(f'{s.key} is there twice, and the two are different. Only the first is used.')
            r.offer(s, 0)
        return r

    def prepare(self, saves: list[Save], existing: dict[str, Save]) -> list[Save]:
        return [replace(ordinary(s), parts=s.parts | {MAIN: pack(s.parts[MAIN])}) for s in saves]

    def rebind(self, save: Save, target: Account) -> Save:
        if not isinstance(target, XboxAccount):
            return save
        return replace(save, parts=save.parts | {MAIN: for_64_bit(save.parts[MAIN])})

    def for_sharing(self, save: Save) -> Save:
        save = ordinary(save)
        return replace(save, parts=save.parts | {MAIN: without_computer_name(unpack(save.parts[MAIN]))})
