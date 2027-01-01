"""The interface every supported game implements.

A game plugin answers these questions:

1. Where does each build keep saves, and how do its files map to logical
   saves (and back)?                                   save_dir() / read_files() / write_files()
2. If the Xbox build uses Xbox cloud saves (WGS), how do containers map to
   logical saves?                                      xbox_key() / xbox_container() /
                                                       decode_xbox() / encode_xbox()
   If one save spans several containers                xbox_key() / decode_xbox_all() /
                                                       encode_xbox_all() / join_xbox()
3. Given an arbitrary file (someone else's save), what is it?   identify()
4. Optionally: how to combine an incoming save with the one already there
   (prepare), move a save to another slot (remap), and rewrite an account ID
   stored inside a save (rebind).
5. Optionally: how a PlayStation keeps it.             decode_console() / encode_console()

A logical save (``Save``) holds platform-neutral bytes: whatever per-platform
wrapping a game applies (checksums, headers, encryption) is removed on read and
re-applied on write. That is what lets one account's save be written into
another platform or another account.
"""

from __future__ import annotations

import datetime as dt
import errno
import struct
import zipfile
import zlib
from abc import ABC, abstractmethod
from contextlib import contextmanager
from dataclasses import dataclass, field, replace
from pathlib import Path

from ..platforms import Account


class SaveError(Exception):
    pass


@contextmanager
def reading(what: str = ''):
    """Around a plugin that reads a file: what a damaged one makes it run into becomes a SaveError."""
    try:
        yield
    except (struct.error, LookupError, ValueError, TypeError, ArithmeticError) as e:
        raise SaveError(f"{what}damaged, or a kind of save Savebridge doesn't know") from e


def is_zip(path: Path) -> bool:
    """Whether it is a ZIP, also if its end is missing because the download stopped."""
    try:
        with path.open('rb') as f:
            return f.read(4) == b'PK\3\4' or zipfile.is_zipfile(path)
    except OSError:   # a folder, or a file that can't be opened: whoever reads it says why
        return False


@contextmanager
def open_zip(path: Path):
    """The ZIP at ``path``. One that is damaged or has a password gives a SaveError."""
    try:
        with zipfile.ZipFile(path) as z:
            yield z
    except (zipfile.BadZipFile, zlib.error, struct.error, EOFError, ValueError, OSError) as e:
        if getattr(e, 'errno', errno.EINVAL) != errno.EINVAL:   # EINVAL: a position that can't be
            raise
        raise SaveError(f'{path.name} is damaged or not complete. If you downloaded it, try that again.') from e
    except RuntimeError as e:
        raise SaveError(f'{path.name} has to be unzipped first ({e})') from e


MAX_UNPACKED = 64 * 1024 * 1024   # no save is as big, but a small crafted file could fill the memory


def check_unpacked(size: int) -> None:
    if size > MAX_UNPACKED:
        raise SaveError('this file unpacks to far more than a save has')


def inflate(stream: bytes) -> bytes:
    """What is in a zlib stream."""
    z = zlib.decompressobj()
    try:
        data = z.decompress(stream, MAX_UNPACKED + 1)
    except zlib.error as e:
        raise SaveError(f'damaged ({e})') from None
    check_unpacked(len(data))
    if not z.eof:
        raise SaveError('damaged (incomplete)')
    return data


@dataclass
class Save:
    key: str                  # logical save id, e.g. 'slot1', 'autosave', 'profile'
    parts: dict[str, bytes]   # part name -> platform-neutral bytes (most games: one part)
    source: str = ''          # where it was read from, for display
    created: dt.datetime | None = None  # used to pick the newest copy
    bind: object = None       # set by rebind(): what writing needs for the target account
                              # (e.g. the key an encrypted save is re-encrypted with)

    def with_key(self, key: str) -> 'Save':
        return replace(self, key=key)


@dataclass
class ReadResult:
    saves: dict[str, Save] = field(default_factory=dict)
    warnings: list[str] = field(default_factory=list)
    _ranks: dict = field(default_factory=dict, repr=False)

    def offer(self, save: Save, rank) -> None:
        """Keep the highest-ranked copy of each key."""
        if save.key not in self._ranks or rank > self._ranks[save.key]:
            self._ranks[save.key] = rank
            self.saves[save.key] = save


class Game(ABC):
    id: str = ''
    name: str = ''
    steam_app_id: int | None = None
    xbox_package_prefix: str = ''       # e.g. 'KonamiDigitalEntertainmen.RG5_'
    store_id: str = ''                  # in the Microsoft Store, e.g. '9PJLN214RTKQ'
    process_prefixes: tuple[str, ...] = ()
    xbox_uses_wgs: bool = True          # False: the Xbox build writes plain files
    steam_per_account: bool = True      # False: one save folder per PC, not per SteamID
    # Directions confirmed to load in game ('steam-to-xbox', 'xbox-to-steam'). The
    # others are covered only by tests on synthetic saves.
    verified: tuple[str, ...] = ()
    note: str = ''                      # caveat shown next to the status

    def readonly(self) -> 'Game':
        """An adapter for diagnostics that never persists discovered account data."""
        return self

    # ---- which saves exist -------------------------------------------------

    def key_order(self, key: str) -> tuple:
        return (key,)

    def slot_key(self, n: int) -> str:
        """Logical key for slot number ``n`` (used by --slot-map)."""
        return f'slot{n}'

    def default_keys(self, keys: list[str]) -> list[str]:
        """Saves copied when the user doesn't pick any explicitly."""
        return keys

    def required_companions(self, keys: list[str]) -> list[str]:
        """Missing logical save keys needed alongside this selection."""
        return []

    def describe(self, save: Save) -> str:
        return save.created.strftime('%Y-%m-%d %H:%M') if save.created else 'present'

    def summary(self, save: Save) -> str:
        """describe(), or what is wrong with the save."""
        try:
            with reading():
                return self.describe(save)
        except SaveError as e:
            return str(e)

    # ---- plain save files (Steam, and Xbox when xbox_uses_wgs is False) -----

    @abstractmethod
    def save_dir(self, platform: str, account: Account) -> Path:
        """Folder holding ``account``'s saves on ``platform`` ('steam' or 'xbox')."""

    @abstractmethod
    def read_files(self, platform: str, root: Path) -> ReadResult: ...

    @abstractmethod
    def write_files(self, platform: str, root: Path, save: Save) -> None: ...

    # ---- Xbox cloud saves (only when xbox_uses_wgs) ------------------------

    def xbox_key(self, container: str) -> str | None:
        """Logical key for a container name, or None to ignore it."""
        raise NotImplementedError

    def xbox_container(self, key: str, existing: list[str]) -> str:
        """Container name to write ``key`` into (reuse one in ``existing`` if it fits)."""
        raise NotImplementedError

    def decode_xbox(self, container: str, blobs: dict[str, bytes]) -> Save:
        raise NotImplementedError

    def encode_xbox(self, save: Save) -> dict[str, bytes]:
        raise NotImplementedError

    # Several logical saves share one container: writing one keeps the others' blobs.
    xbox_keep_other_blobs: bool = False

    def xbox_stale_blobs(self, save: Save) -> tuple[str, ...]:
        """Blobs to delete from the container when ``save`` is written (e.g. its old checkpoint)."""
        return ()

    def xbox_mirror(self, account: Account, container: str) -> Path | None:
        """A folder where the game keeps its own copy of ``container``'s files, if any."""
        return None

    def xbox_mirror_dirs(self, account: Account) -> list[Path]:
        """All such folders, for backups."""
        return []

    def decode_xbox_all(self, container: str, blobs: dict[str, bytes]) -> list[Save]:
        """All logical saves in a container. Default: one, if xbox_key knows the container."""
        if self.xbox_key(container) is None:
            return []
        return [self.decode_xbox(container, blobs)]

    def encode_xbox_all(self, save: Save, existing: list[str]) -> dict[str, dict[str, bytes]]:
        """All containers of a save. Default: the one that xbox_container names."""
        return {self.xbox_container(save.key, existing): self.encode_xbox(save)}

    def join_xbox(self, found: list[tuple[Save, int]]) -> ReadResult:
        """The saves of a store from everything decode_xbox_all returned, with the time each
        container changed. Default: the newest copy of each key."""
        r = ReadResult()
        for s, changed in found:
            r.offer(s, (s.created or dt.datetime.min, changed))
        return r

    # ---- importing and combining ------------------------------------------

    @abstractmethod
    def identify(self, data: bytes, name: str, strict: bool = True) -> Save | None:
        """Recognise a single file from either platform, or return None."""

    def import_root(self, folder: str) -> str:
        """The folder that identifies one save set, for the mixed-sets check.
        Games whose save set spans sibling folders map them to their parent."""
        return folder

    def collect(self, found: list[Save]) -> ReadResult:
        """Combine identified files into saves. Default: keep the newest copy of each key.

        Games whose save spans several files return one part per file from
        identify() and override this to reassemble them.
        """
        r = ReadResult()
        for s in found:
            r.offer(s, (s.created or dt.datetime.min,))
        return r

    def prepare(self, saves: list[Save], existing: dict[str, Save]) -> list[Save]:
        """Final form of ``saves`` given what the target already holds. Default: as is."""
        return saves

    def pick_files(self, save: Save, spec: str) -> Save:
        """Keep only some of a save's files (--files). Games with many files per save override."""
        raise SaveError(f'{self.name} does not support --files')

    def for_sharing(self, save: Save) -> Save:
        """``save`` in the form that takes the least to read, without anything about the player or
        their PC. The library takes no other form, so this must not change it again. Default: as it is."""
        return save

    def remap(self, save: Save, new_key: str) -> Save:
        """Move a save to a different logical slot."""
        raise SaveError(f'{self.name} does not support moving saves between slots')

    # ---- PlayStation (decrypted exports, see savebridge/consoles.py) --------
    #
    # Only for games whose layout someone has documented from real console saves.
    # ``console`` is a consoles.ConsoleSave: one save folder of the console.

    playstation: tuple[str, ...] = ()   # its title IDs on PS4 (CUSA...) and PS5 (PPSA...)
    console_shared: bool = False        # one console save holds many, so new ones can join them

    def decode_console(self, console) -> list[Save]:
        """The logical saves in a console save. None if it holds something else, like settings."""
        raise NotImplementedError

    def for_console(self, save: Save, console) -> Save:
        """``save`` the way it can go into ``console``. Default: as it is.
        What the player should know about that goes into ``console.notes``."""
        return save

    def encode_console(self, save: Save, console) -> dict[str, bytes | None]:
        """The files of ``console`` that change when ``save`` goes into it (None: delete)."""
        raise NotImplementedError

    def made_with(self, save: Save) -> tuple[int, ...]:
        """The version of the game or its format that wrote ``save``, if it says so. Older
        versions don't load newer saves, and a console game can be behind the PC one."""
        return ()

    # ---- accounts -----------------------------------------------------------

    def rebind(self, save: Save, target: Account) -> Save:
        """Rewrite any account ID stored inside a save. Default: nothing to do."""
        return save
