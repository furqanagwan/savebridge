"""The community save library: saves/<game>/<platform>/<save>/ in this repository.

Each save is a folder that ``savebridge.package`` describes. ``index`` writes three files next
to them: index.json lists the saves, for the app and for ``savebridge community list``;
games.json tells tools how each game keeps its saves; save.schema.json describes save.json.

Saves arrive as pull requests. A workflow looks at each with ``check``, and another one answers:
it closes those with malware, and accepts no report if anything but saves was changed.
"""

from __future__ import annotations

import inspect
import json
import os
import re
import shutil
import struct
import sys
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

from . import REPOSITORY, package, scan
from .games import GAMES, Game, Save, SaveError
from .platforms import long_path

RAW = REPOSITORY.replace('github.com', 'raw.githubusercontent.com') + '/main/saves/'
INDEX = 'index.json'
GENERATED = (INDEX, 'games.json', 'save.schema.json')
OURS = ('README.md', 'FORMAT.md', *GENERATED)
ID = re.compile(r'[a-z0-9-]+/[a-z0-9-]+/[a-z0-9-]+')


def repo_library() -> Path | None:
    p = Path(__file__).resolve().parents[1] / 'saves'
    return p if p.is_dir() else None


def slug(text: str) -> str:
    s = re.sub(r'[^a-z0-9]+', '-', text.lower().replace('+', ' plus ')).strip('-')
    return s[:60].strip('-') or 'save'


# ---- personal data ---------------------------------------------------------------

STEAM64_HIGH = b'\x01\x00\x10\x01'   # little-endian high dword of a SteamID64
# (A binary XUID's high dword, 00 00 09 00, is too common in ordinary data to scan
# for blindly; the exact XUIDs on the submitter's PC are checked at submit time.)
GENERIC = [
    ('a SteamID', re.compile(rb'7656119\d{10}')),
    ('an Xbox user ID', re.compile(rb'2533274\d{9}')),
    ('a Windows user folder', re.compile(rb'[A-Za-z]:[\\/]{1,2}Users[\\/]{1,2}[^\\/\x00]{2,}', re.I)),
    # Only with a usual ending: in the millions of bytes of a save, any ending turns up by chance.
    ('an email address', re.compile(rb'[A-Za-z0-9._%+-]{2,}@(?:[A-Za-z0-9-]{2,}\.)+(?:com|net|org|edu|gov|info|biz|dev'
                                    rb'|app|xyz|online|live|email|cloud|[a-z]{2})(?![A-Za-z0-9])')),
]
WIDE = re.compile(rb'(?:[ -~]\0){5,}')     # text with two bytes per letter


def possible_binary_ids(saves: list[Save]) -> list[str]:
    """Little-endian SteamID64-shaped values. Ordinary binary data produces these by
    coincidence, so they are warnings for a reviewer, never a reason to refuse."""
    out = []
    for s in saves:
        for part, data in s.parts.items():
            i = data.find(STEAM64_HIGH, 4)
            while i >= 0:
                if struct.unpack_from('<I', data, i - 4)[0] > 0xFFFF:
                    out.append(f'{s.key}/{part}: a value shaped like a SteamID (often a coincidence)')
                    break
                i = data.find(STEAM64_HIGH, i + 1)
    return out


def local_ids() -> dict[str, list[bytes]]:
    """This PC's account IDs and names, in the encodings saves tend to use."""
    from .platforms import STEAM_ID64_BASE, steam_users, xbox_accounts
    out: dict[str, list[bytes]] = {}
    for a in steam_users():
        acct = a.steamid64 - STEAM_ID64_BASE
        out.setdefault('your SteamID', []).extend(
            [str(a.steamid64).encode(), struct.pack('<Q', a.steamid64), str(acct).encode()])
    try:
        for a in xbox_accounts(''):
            out.setdefault('your Xbox user ID', []).extend(
                [str(a.xuid).encode(), f'{a.xuid:016X}'.encode(), struct.pack('<Q', a.xuid)])
    except OSError:
        pass
    for what, name in (('your Windows user name', os.environ.get('USERNAME', '')),
                       ("your PC's name", os.environ.get('COMPUTERNAME', ''))):
        for form in {name, re.sub(r'[\W_]', '', name)}:   # Unreal keeps only letters and digits
            if len(form) >= 4:
                out.setdefault(what, []).extend([form.encode(), form.encode('utf-16-le')])
    return out


def privacy_findings(saves: list[Save], personal: dict[str, list[bytes]] | None = None) -> list[str]:
    """Personal data in the saves' bytes: readable IDs, user folders, emails, and
    (given ``personal``) this PC's own IDs in any encoding. Described, never echoed."""
    findings = []
    for s in saves:
        for part, data in s.parts.items():
            texts = data, b'\0'.join(m.group()[::2] for m in WIDE.finditer(data))
            kinds = {label for label, rx in GENERIC if any(rx.search(t) for t in texts)}
            for label, needles in (personal or {}).items():
                if any(n and n in t for n in needles for t in texts):
                    kinds.add(label)
            findings += [f'{s.key}/{part}: contains {k}' for k in sorted(kinds)]
    return findings


# ---- submitting --------------------------------------------------------------------

def submit(game: Game, saves: list[Save], meta: dict, library: Path, allow_personal: bool = False) -> Path:
    """Write a new save folder into the library; returns it. Warnings: possible_binary_ids()."""
    saves = [game.for_sharing(s) for s in saves]
    if not allow_personal:
        found = privacy_findings(saves, local_ids())
        if found:
            raise SaveError('the save seems to contain personal data, so it was not packaged:\n  '
                            + '\n  '.join(found))
    manifest, files = package.build(game, saves, meta)
    refuse_malware(files)
    for s in saves:
        if not package.belongs(game, s):
            raise SaveError(f'{s.key} does not look like a save of {game.name}')
    folder = library / game.id / manifest['platform'] / slug(f'{manifest["title"]}-{manifest["author"]}')
    if folder.exists():
        raise SaveError(f'{folder} already exists; choose another title')
    package.write(folder, manifest, files)
    return folder


def refuse_malware(files: dict[str, bytes]) -> None:
    found = scan.check(files)
    if found:
        raise SaveError('refused, because this can be malware:\n  ' + '\n  '.join(found))


# ---- checking ----------------------------------------------------------------------

@dataclass
class Report:
    malware: list[str] = field(default_factory=list)    # the save is refused
    problems: list[str] = field(default_factory=list)   # to be put right before it can be taken
    notes: list[str] = field(default_factory=list)      # for the person who reviews it


def save_folders(library: Path) -> list[Path]:
    return sorted(p.parent for p in library.glob(f'*/*/*/{package.MANIFEST}'))


def check_folder(library: Path, folder: Path) -> Report:
    game, platform = folder.relative_to(library).parts[:2]
    try:
        files = package.files_of(folder)
    except (OSError, SaveError) as e:
        return Report(problems=[str(e)])
    # Looked at before anything else, and whatever save.json says about them.
    report = Report(malware=[f'{name}: contains {what}' for name, data in files.items() if (what := scan.hidden(data))])
    try:
        manifest = package.parse((folder / package.MANIFEST).read_bytes())
    except OSError:
        report.problems.append(f'{package.MANIFEST} is missing')
        return report
    except SaveError as e:
        report.problems.append(str(e))
        return report
    report.problems += package.problems(manifest, files)
    if report.problems:
        return report
    if (manifest['game'], manifest['platform']) != (game, platform):
        report.problems.append(f'it has to be in saves/{manifest["game"]}/{manifest["platform"]}/<name>/')
    if not ID.fullmatch(folder.relative_to(library).as_posix()):
        report.problems.append('the name of its folder can only have a-z, 0-9 and -')
    saves = package.saves_in(manifest, files)
    plugin = GAMES.get(manifest['game'])
    if plugin is None:
        report.problems.append('this game is not one that Savebridge supports')
    else:
        for s in saves:
            try:
                if not package.belongs(plugin, s):
                    raise SaveError(f'does not look like a save of {plugin.name}')
                if plugin.for_sharing(s) != s:
                    raise SaveError('is not in the form that Savebridge shares it in')
            except SaveError as e:
                report.problems.append(f'{s.key} {e}')
    report.problems += privacy_findings(saves)
    report.notes += possible_binary_ids(saves)
    return report


def check(library: Path, only: list[str] | None = None, antivirus: bool = False) -> dict[str, Report]:
    """A report for every save, or for those with the ids in ``only``. With ``antivirus``, one
    has to look at all files as well."""
    folders = save_folders(library) if only is None else [library / i for i in only]
    reports = {f.relative_to(library).as_posix(): check_folder(library, f) for f in folders}
    if only is None:
        for p in library.rglob('*'):
            path = p.relative_to(library).as_posix()
            if not p.is_dir() and path not in OURS and '/'.join(path.split('/')[:3]) not in reports:
                reports[path] = Report(problems=['this file does not belong to any save'])
    for folder in ([library] if only is None else folders) if antivirus else []:
        try:
            found = scan.folder(folder)
        except OSError as e:
            raise SaveError(str(e)) from None
        for path, name in found.items():
            parts = path.relative_to(library).parts
            reports.setdefault('/'.join(parts[:3]), Report()).malware.append(f'{"/".join(parts[3:])}: {name}')
    return reports


def touched(paths: list[str]) -> tuple[list[str], list[str]]:
    """What a pull request changes: the ids of its saves, and the files that can't come with them."""
    saves, others = set(), []
    for path in paths:
        m = re.fullmatch(rf'saves/({ID.pattern})/(?:{re.escape(package.MANIFEST)}|files/.+)', path)
        if m:
            saves.add(m.group(1))
        else:
            others.append(path)
    if not saves:   # a change to Savebridge itself, which has other checks
        others = [p for p in others if p.startswith('saves/') and p.removeprefix('saves/') not in OURS]
    return sorted(saves), others


def markdown(reports: dict[str, Report]) -> str:
    """The reports as a comment for a pull request. What came with a save may not format it."""
    def plain(text: str) -> str:
        return re.sub(r"[^A-Za-z0-9 .,:;/()+=%'_-]", '?', text)[:300]
    out = []
    for save, r in reports.items():
        verdict = 'malware found' if r.malware else 'needs a change' if r.problems else 'looks good'
        out.append(f'**{plain(save)}**: {verdict}')
        out += [f'- {plain(line)}' for line in [*r.malware, *r.problems][:20]]
        out += [f'- Note: {plain(line)}' for line in r.notes[:5]]
        out.append('')
    return '\n'.join(out)


# ---- the files next to the saves -----------------------------------------------------

def build_index(library: Path) -> list[dict]:
    entries = []
    for folder in save_folders(library):
        m = package.parse((folder / package.MANIFEST).read_bytes())
        game = GAMES.get(m['game'])
        entries.append({
            'id': folder.relative_to(library).as_posix(),
            'game': m['game'], 'game_name': game.name if game else m['game'],
            'title': m['title'], 'description': m.get('description', ''), 'author': m['author'],
            'platform': m['platform'], 'platform_name': package.PLATFORMS.get(m['platform'], m['platform']),
            'game_version': m['game_version'], 'tested': m.get('tested', []),
            'saves': [{'key': s['key'], 'summary': s.get('summary', '')} for s in m['saves']],
            'size': sum(f['size'] for s in m['saves'] for f in s['files']), 'created': m.get('created'),
        })
    return sorted(entries, key=lambda e: (e['game_name'].lower(), e['platform'], e['title'].lower()))


def games() -> list[dict]:
    """What a tool has to know about each game: its ids in the stores, and how it keeps its saves."""
    out = []
    for g in sorted(GAMES.values(), key=lambda g: g.name.lower()):
        module = sys.modules[type(g).__module__]
        out.append({
            'id': g.id, 'name': g.name, 'steam_app_id': g.steam_app_id,
            'xbox_package': g.xbox_package_prefix.rstrip('_'), 'store_id': g.store_id,
            'playstation': list(g.playstation), 'loaded_in_game': list(g.verified),
            'code': f'{type(g).__module__.replace(".", "/")}.py',
            'format': '\n\n'.join(inspect.cleandoc(about) for about in (module.__doc__, type(g).__doc__) if about),
        })
    return out


def write_index(library: Path) -> list[Path]:
    contents = {INDEX: (build_index(library), 1), 'games.json': (games(), 2),
                'save.schema.json': (package.SCHEMA, 2)}
    assert contents.keys() == set(GENERATED)
    for name, (data, indent) in contents.items():
        (library / name).write_text(json.dumps(data, indent=indent, ensure_ascii=False) + '\n',
                                    encoding='utf-8', newline='\n')
    return [library / name for name in contents]


# ---- browsing and downloading ------------------------------------------------------

def _get(url: str, most: int = 20 * 1024 * 1024) -> bytes:
    req = urllib.request.Request(url, headers={'User-Agent': 'savebridge'})
    with urllib.request.urlopen(req, timeout=60) as r:
        data = r.read(most + 1)
    if len(data) > most:
        raise OSError('the answer is longer than it should be')
    return data


def load_index(library: Path | None = None) -> list[dict]:
    """The library index: from a local clone when there is one, otherwise from GitHub."""
    if library is not None:
        return build_index(library)
    try:
        return json.loads(_get(RAW + INDEX))
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return []  # no saves published yet
        raise SaveError(f'could not load the community library ({e})') from None
    except Exception as e:  # noqa: BLE001 - network errors come in many types
        raise SaveError(f'could not load the community library ({e})') from None


def download(save_id: str, dest_root: Path, library: Path | None = None) -> Path:
    """Fetch one save, check it, and only then put it on the disk. Returns its folder."""
    if not ID.fullmatch(save_id):
        raise SaveError(f'not a community save id: {save_id}')

    def get(path: str, most: int) -> bytes:
        if library is not None:
            return (library / save_id / path).read_bytes()
        return _get(f'{RAW}{save_id}/{path}', most)

    try:
        manifest = package.parse(get(package.MANIFEST, package.MAX_MANIFEST))
        package.check_version(manifest)
        wrong = package.problems(manifest)
        files = {}
        if not wrong:
            listed = [f for s in manifest['saves'] for f in s['files']]
            with ThreadPoolExecutor(8) as pool:
                found = pool.map(lambda f: get(f['path'], f['size']), listed)
                files = {f['path']: data for f, data in zip(listed, found)}
            wrong = package.problems(manifest, files)
    except SaveError:
        raise
    except Exception as e:  # noqa: BLE001
        raise SaveError(f'could not download {save_id} ({e})') from None
    if wrong:
        raise SaveError(f'{save_id} did not arrive as it should: ' + '; '.join(wrong[:5]))
    refuse_malware(files)
    dest = dest_root / Path(save_id)
    if dest.exists():
        if any(dest.iterdir()) and not package.is_package(dest):
            raise SaveError(f'{dest} has other files in it')
        shutil.rmtree(long_path(dest))
    package.write(dest, manifest, files)
    return dest
