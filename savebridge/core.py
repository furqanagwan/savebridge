"""Reading and writing a game's saves for a given account, on either platform."""

from __future__ import annotations

import datetime as dt
import os
import re
import tempfile
import zipfile
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from functools import partial
from pathlib import Path

from . import consoles, platforms
from .games import Game, ReadResult, Save, SaveError, reading
from .platforms import (Account, LocalAccount, SteamAccount, XboxAccount, active_steam_user,
                        backup, long_path, parse_steam_id, parse_xuid, running_processes,
                        steam_users, xbox_accounts)
from .wgs import WgsError, WgsStore, filetime

MAX_IMPORT_FILE = 64 * 1024 * 1024
TMP = '.savebridge-tmp'


def _read_files(files: list[Path]) -> dict[str, bytes]:
    return {p.name: p.read_bytes() for p in files}


def _changed(files: list[Path]) -> float:
    return max(p.stat().st_mtime for p in files)


@dataclass
class Target:
    """One account's save location for one game on one platform."""
    game: Game
    platform: str  # 'steam' or 'xbox'
    account: Account
    xgs: Path | None = None  # where the xgs copy is, if not next to the wgs folder

    @property
    def uses_wgs(self) -> bool:
        return self.platform == 'xbox' and self.game.xbox_uses_wgs

    @property
    def path(self) -> Path:
        if self.uses_wgs:
            return self.account.folder
        return self.game.save_dir(self.platform, self.account)

    @property
    def io_path(self) -> Path:
        return long_path(self.path)

    def __str__(self) -> str:
        return f'{self.platform.capitalize()}: {self.account}'

    # ---- read ---------------------------------------------------------------

    @property
    def xgs_path(self) -> Path | None:
        """The plain-file copy of the Xbox saves some games use (XGameSaveFiles), if any."""
        if not self.uses_wgs:
            return None
        p = self.xgs or self.io_path.parent.parent / 'xgs' / self.io_path.name
        return p if p.is_dir() else None

    def _xgs_files(self, live: Iterable[str]) -> dict[str, list[Path]]:
        """The xgs copy's files by container, which is the folder they are in."""
        root, known = self.xgs_path, {name.lower(): name for name in live}
        out: dict[str, list[Path]] = {}
        for p in sorted(root.rglob('*')) if root else []:
            if p.is_file() and p.parent != root and p.suffix != TMP:
                name = p.parent.relative_to(root).as_posix()
                out.setdefault(known.get(name.lower(), name), []).append(p)
        return out

    def containers(self) -> dict[str, tuple[int, Callable[[], dict[str, bytes]]]]:
        """The containers of an Xbox store: when each changed, and a function that reads its blobs,
        from the xgs copy the game uses when there is one."""
        store, root = WgsStore(self.io_path), self.xgs_path
        live = {e.name: e for e in store.live_entries()}
        plain = self._xgs_files(live)
        out = {}
        for name, e in live.items():
            if name in plain:
                out[name] = e.mtime, partial(_read_files, plain[name])
            elif not (root and (root / name).is_dir()):  # an empty folder: deleted in the game
                out[name] = e.mtime, partial(store.read_blobs, e)
        for name, files in plain.items():  # saved, but not in wgs yet
            out.setdefault(name, (filetime(_changed(files)), partial(_read_files, files)))
        return out

    def _unsynced(self, store: WgsStore) -> dict[str, dict[str, bytes]]:
        """Containers that the game saved only in the xgs copy. Windows takes them over into wgs
        after the game has ended, but that can take an hour."""
        live = {e.name: e for e in store.live_entries()}
        out = {}
        for name, files in self._xgs_files(live).items():
            e = live.get(name)
            if e and _changed(files) <= store.written(e):
                continue
            blobs = _read_files(files)
            if e is None or blobs != store.read_blobs(e):
                out[name] = blobs
        return out

    def read(self) -> ReadResult:
        if not self.uses_wgs:
            if not self.io_path.is_dir():
                return ReadResult()
            with reading():
                return self.game.read_files(self.platform, self.io_path)
        found, warnings = [], []
        for name, (changed, blobs) in self.containers().items():
            try:
                with reading():
                    found += [(s, changed) for s in self.game.decode_xbox_all(name, blobs())]
            except (SaveError, WgsError, OSError) as ex:
                warnings.append(f'{name}: {ex}')
        with reading():
            r = self.game.join_xbox(found)
        r.warnings[:0] = warnings
        return r

    # ---- write --------------------------------------------------------------

    def prepare(self, saves: list[Save]) -> list[Save]:
        """What will actually be written: merged with existing saves, rebound to this account."""
        try:
            existing = self.read().saves
        except (SaveError, WgsError, OSError):
            existing = {}
        saves = self.game.prepare(saves, existing)
        return [self.game.rebind(s, self.account) for s in saves]

    def write(self, saves: list[Save]) -> None:
        """Write already-prepared saves."""
        if not self.uses_wgs:
            for s in saves:
                self.game.write_files(self.platform, self.io_path, s)
            return
        store, there = WgsStore(self.io_path), self.containers()
        # What the game saved last must not get lost next to our newer changes.
        unsynced = self._unsynced(store)
        changes: dict[str, dict[str, bytes]] = {}
        for s in saves:
            for name, blobs in self.game.encode_xbox_all(s, [*there, *changes]).items():
                if name not in changes:
                    # Some games keep several logical saves in one container; keep the rest.
                    keep = self.game.xbox_keep_other_blobs and name in there
                    changes[name] = there[name][1]() if keep else {}
                changes[name].update(blobs)
                for stale in self.game.xbox_stale_blobs(s):
                    changes[name].pop(stale, None)
        store.write(unsynced | changes, display_names=not self.xgs_path)
        for name, blobs in changes.items():
            mirror = self.game.xbox_mirror(self.account, name)
            if mirror is None:
                continue
            # Some games also keep their own copy of the container's files on disk.
            mirror = long_path(mirror)
            for s in saves:
                for stale in self.game.xbox_stale_blobs(s):
                    (mirror / stale.replace('\\', '/')).unlink(missing_ok=True)
            for blob, data in blobs.items():
                p = mirror / blob.replace('\\', '/')
                p.parent.mkdir(parents=True, exist_ok=True)
                tmp = p.with_name(p.name + TMP)
                tmp.write_bytes(data)
                os.replace(tmp, p)
        if self.xgs_path:
            for name, blobs in changes.items():
                folder = self.xgs_path / name
                folder.mkdir(parents=True, exist_ok=True)
                for p in folder.iterdir():
                    if p.is_file() and p.name not in blobs:
                        p.unlink()
                for blob, data in blobs.items():
                    tmp = folder / f'{blob}{TMP}'
                    tmp.write_bytes(data)
                    os.replace(tmp, folder / blob)

    def verify(self, saves: list[Save]) -> None:
        after = self.read().saves
        for s in saves:
            if s.key not in after or after[s.key].parts != s.parts:
                raise SaveError(f'verification failed for {s.key}')


# ---- choosing accounts -------------------------------------------------------

def steam_candidates(game: Game) -> list[SteamAccount]:
    """Steam accounts signed in on this PC, plus any with saves on disk."""
    known = {a.steamid64: a for a in steam_users()}
    parent = game.save_dir('steam', SteamAccount(0)).parent
    if parent.is_dir():
        for d in parent.iterdir():
            if d.is_dir() and re.fullmatch(r'\d{17}', d.name):
                known.setdefault(int(d.name), SteamAccount(int(d.name)))
    return sorted(known.values(), key=lambda a: a.steamid64)


def resolve_steam(game: Game, wanted: str | None) -> Account:
    if not game.steam_per_account:
        return LocalAccount()
    cands = steam_candidates(game)
    if wanted:
        sid = parse_steam_id(wanted)
        return next((a for a in cands if a.steamid64 == sid), SteamAccount(sid))
    with_saves = [a for a in cands if game.save_dir('steam', a).is_dir()]
    active = active_steam_user()
    for pool in (cands, with_saves):
        hit = next((a for a in pool if a.steamid64 == active), None)
        if hit:
            return hit
    if len(with_saves) == 1:
        return with_saves[0]
    if len(cands) == 1:
        return cands[0]
    if not cands:
        raise SaveError('no Steam account found; pass --steam-account <SteamID64>')
    listing = '\n  '.join(str(a) for a in cands)
    raise SaveError(f'several Steam accounts found, pick one with --steam-account:\n  {listing}')


def resolve_xbox(game: Game, wanted: str | None) -> Account:
    if not game.xbox_uses_wgs:
        return LocalAccount()
    if not game.xbox_package_prefix:
        raise SaveError(f'{game.name} has no Xbox PC version in Savebridge')
    cands = xbox_accounts(game.xbox_package_prefix)
    if wanted:
        xuid = parse_xuid(wanted)
        hit = next((a for a in cands if a.xuid == xuid), None)
        if hit is None:
            raise SaveError(f'no Xbox save folder for XUID {xuid}. Launch the Xbox version '
                            f'once while signed in to that account, then try again.')
        return hit
    if not cands:
        raise SaveError(f'no Xbox save folder for {game.name}. Launch the Xbox version once '
                        f'while signed in, then try again.')
    if len({a.xuid for a in cands}) == 1 and len(cands) > 1:
        # One account with several save folders (e.g. an old, empty cloud-save ID):
        # use the one holding this game's saves, then the most recently written.
        def score(a):
            try:
                idx = WgsStore(long_path(a.folder)).index()
            except (WgsError, OSError):
                return (0, 0)
            known = sum(1 for e in idx.entries if game.xbox_key(e.name) is not None)
            return (known, idx.mtime)
        return max(cands, key=score)
    if len(cands) > 1:
        listing = '\n  '.join(str(a) for a in cands)
        raise SaveError(f'several Xbox accounts found, pick one with --xbox-account:\n  {listing}')
    return cands[0]


def resolve(game: Game, platform: str, steam: str | None, xbox: str | None) -> Target:
    if platform == 'steam':
        return Target(game, 'steam', resolve_steam(game, steam))
    return Target(game, 'xbox', resolve_xbox(game, xbox))


# ---- importing arbitrary files -----------------------------------------------

def _display(p) -> str:
    return str(p).removeprefix('\\\\?\\')


def _iter_wgs(store_dir: Path):
    """Blobs of an Xbox save folder, named <folder>/<container>/<blob>."""
    store = WgsStore(store_dir)
    for e in store.live_entries():
        try:
            blobs = store.read_blobs(e)
        except (WgsError, OSError):
            continue
        for blob, data in blobs.items():
            yield _display(store_dir), f'{_display(store_dir)}/{e.name}/{blob}', data


def _iter_files(paths: list[Path]):
    """(group, name, bytes) for every candidate file. A group is the folder a save set lives in."""
    for path in paths:
        if path.is_dir():
            if (path / 'containers.index').is_file():
                yield from _iter_wgs(path)
                continue
            for dirpath, dirnames, filenames in os.walk(path):
                d = Path(dirpath)
                if (d / 'containers.index').is_file():
                    dirnames.clear()
                    yield from _iter_wgs(d)
                    continue
                for f in sorted(filenames):
                    p = d / f
                    if p.stat().st_size <= MAX_IMPORT_FILE:
                        yield _display(d), _display(p), p.read_bytes()
        elif zipfile.is_zipfile(path):
            with zipfile.ZipFile(path) as z:
                for info in z.infolist():
                    if not info.is_dir() and info.file_size <= MAX_IMPORT_FILE:
                        parent = info.filename.rpartition('/')[0]
                        yield (f'{path.name}:{parent}', f'{path.name}/{info.filename}',
                               z.read(info))
        elif path.is_file():
            if path.stat().st_size <= MAX_IMPORT_FILE:
                yield _display(path.parent), _display(path), path.read_bytes()
        else:
            raise SaveError(f'not found: {_display(path)}')


def scan(game: Game, paths: list[Path], strict: bool = True) -> ReadResult:
    """Find saves for ``game`` among any files, folders or zips, from either platform.

    Refuses input holding saves from more than one folder: a download often
    bundles several save sets, and mixing their files would corrupt the save.
    """
    from . import package
    packages = [p for p in paths if p.exists() and package.is_package(p)]
    if packages:
        # A Savebridge package already holds the platform-neutral saves.
        if len(paths) > 1:
            raise SaveError('import one Savebridge package at a time')
        return package.saves_of(game, packages[0])[1]
    on_console = consoles.find(paths)
    if on_console:
        return consoles.scan(game, on_console)
    found, warnings, groups = [], [], {}
    for group, name, data in _iter_files(paths):
        try:
            with reading():
                s = game.identify(data, name, strict)
        except SaveError as e:
            warnings.append(f'{name}: {e}')
            continue
        if s is not None:
            found.append(s)
            groups.setdefault(game.import_root(group), []).append(s.key)
    if len(groups) > 1:
        listing = '\n  '.join(f'{g}  ({", ".join(sorted(set(k)))})' for g, k in sorted(groups.items()))
        raise SaveError(f'found saves in {len(groups)} different folders; import one at a time:'
                        f'\n  {listing}')
    with reading():
        r = game.collect(found)
    r.warnings[:0] = warnings
    if not r.saves and consoles.encrypted(paths):
        raise SaveError(consoles.ENCRYPTED)
    return r


# ---- safety ------------------------------------------------------------------

def ensure_game_closed(game: Game) -> None:
    running = sorted(p for p in running_processes()
                     if any(p.startswith(pre) for pre in game.process_prefixes))
    if running:
        raise SaveError(f'close {game.name} first (running: {", ".join(running)})')


def backup_target(t: Target) -> Path | None:
    who = getattr(t.account, 'steamid64', None) or getattr(t.account, 'xuid', None) or 'pc'
    extra = {'xgs': t.xgs_path} if t.xgs_path else {}
    if t.uses_wgs:
        for i, d in enumerate(t.game.xbox_mirror_dirs(t.account)):
            if long_path(d).is_dir():
                extra[f'mirror{i}'] = d
    return backup(t.path, t.game.id, f'{t.platform}-{who}', extra or None)


# ---- restoring backups -------------------------------------------------------

BACKUP_NAME = re.compile(r'(\d{8}-\d{6})(?:\.(\d+))?-(steam|xbox)-(\w+)\.zip')


@dataclass
class Backup:
    game_id: str
    path: Path
    when: dt.datetime
    platform: str
    who: str  # SteamID64, XUID, or 'pc'
    seq: int = 1  # several backups in the same second


def backups(game_id: str | None = None) -> list[Backup]:
    """Backups Savebridge made before each write, newest first."""
    root = long_path(platforms.BACKUP_ROOT)
    out = []
    for d in sorted(root.iterdir()) if root.is_dir() else []:
        if not d.is_dir() or (game_id and d.name != game_id):
            continue
        for f in d.iterdir():
            m = BACKUP_NAME.fullmatch(f.name)
            if m:
                when = dt.datetime.strptime(m.group(1), '%Y%m%d-%H%M%S')
                out.append(Backup(d.name, Path(_display(f)), when, m.group(3), m.group(4),
                                  int(m.group(2) or 1)))
    return sorted(out, key=lambda b: (b.when, b.seq), reverse=True)


def backup_owner(game: Game, b: Backup) -> Target:
    """Where a backup was taken from."""
    if b.who == 'pc':
        return Target(game, b.platform, LocalAccount())
    if b.platform == 'steam':
        return Target(game, 'steam', SteamAccount(int(b.who)))
    return Target(game, 'xbox', resolve_xbox(game, b.who))


def read_backup(game: Game, b: Backup) -> ReadResult:
    """The saves inside a backup, decoded like live ones."""
    owner = backup_owner(game, b)
    with tempfile.TemporaryDirectory(prefix='savebridge-restore-') as tmp:
        root = long_path(Path(tmp))
        with zipfile.ZipFile(long_path(b.path)) as z:
            z.extractall(root)
        if owner.uses_wgs:
            return Target(game, 'xbox', XboxAccount(owner.account.xuid, Path(tmp)), root / 'xgs').read()
        with reading():
            return game.read_files(b.platform, root)
