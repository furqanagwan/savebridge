"""The form in which a save is shared: a folder that people, tools and antivirus programs can read.

    save.json                    what it is, where it is from, and a list of the files
    files/<save>/<part>.<type>   the files of every save, neither packed nor encrypted

The files hold the platform-neutral form that every plugin reads into ``Save.parts``, so
importing them goes through the game's normal write path, for Steam as for Xbox. SCHEMA
describes save.json; ``savebridge community index`` writes it to saves/save.schema.json.

There is exactly one right folder for a set of saves: every file name follows from the save
it belongs to, and nothing else may be in there. That is what makes a shared save checkable.
"""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import re
import tempfile
import zipfile
from pathlib import Path

from .games import Game, ReadResult, Save, SaveError
from .platforms import STEAM_ID64_BASE, SteamAccount, long_path

FORMAT = 'savebridge-save'
VERSION = 2
MANIFEST = 'save.json'
MAX_MB = 50                         # all files of one shared save; GitHub refuses files over 100 MB
MAX_SIZE = MAX_MB * 1024 * 1024
MAX_MANIFEST = 1024 * 1024
SCHEMA_PATH = '../../../save.schema.json'      # from saves/<game>/<platform>/<name>/
PLATFORMS = {
    'steam': 'Steam (PC)',
    'xbox-pc': 'Xbox app (PC)',
    'xbox-series': 'Xbox Series X|S / Xbox One',
    'ps3': 'PlayStation 3',
    'ps4': 'PlayStation 4',
    'ps5': 'PlayStation 5',
}


# ---- what save.json may say ----------------------------------------------------------

def _object(required: dict, optional: dict | None = None) -> dict:
    return {'type': 'object', 'properties': required | (optional or {}), 'required': list(required),
            'additionalProperties': False}


def _text(longest: int, about: str) -> dict:
    """Plain text on one line: no control characters, nothing that reverses it, no web addresses."""
    return {'type': 'string', 'minLength': 1, 'maxLength': longest, 'description': about,
            'pattern': r'^[^\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]*$',
            'not': {'pattern': r'[a-zA-Z]:\/\/|[wW][wW][wW]\.'}}


def _name(about: str) -> dict:
    """Plugins use these as file names, so they can't lead to another folder."""
    return {'type': 'string', 'minLength': 1, 'maxLength': 120, 'description': about,
            'pattern': r'^(?![. ])[^\u0000-\u001f\u007f<>:"\/\\|?*]+(?<![. ])$'}


_PLATFORM = {'type': 'string', 'enum': list(PLATFORMS)}
_DATE = {'type': 'string', 'pattern': r'^[0-9]{4}-[0-9]{2}-[0-9]{2}$'}
_FILE = _object({
    'part': _name('Which part of the save this is. The format of the game in games.json explains its parts.'),
    'path': {'type': 'string', 'pattern': r'^files\/[A-Za-z0-9._-]{1,50}\/[A-Za-z0-9._-]{1,60}$',
             'description': 'Where the file is, from save.json. It follows from key, part and content.'},
    'size': {'type': 'integer', 'minimum': 0, 'maximum': MAX_SIZE},
    'sha256': {'type': 'string', 'pattern': r'^[0-9a-f]{64}$'},
})
_SUMMARY = _text(300, 'What Savebridge reads from the save: level, play time and so on.')
_SAVE = _object({
    'key': _name('Which save of the game this is, for example its slot.'),
    'files': {'type': 'array', 'items': _FILE, 'minItems': 1, 'maxItems': 500},
}, {'summary': _SUMMARY})
SCHEMA = {
    '$schema': 'https://json-schema.org/draft/2020-12/schema',
    'title': 'A game save in the community library of Savebridge',
} | _object({
    'format': {'const': FORMAT},
    'version': {'const': VERSION},
    'game': {'type': 'string', 'pattern': r'^[a-z0-9-]+$',
             'description': 'The id of the game in games.json, which says more about it.'},
    'game_version': _text(40, 'The version of the game that made the save.'),
    'platform': _PLATFORM | {'description': 'Where the save was made.'},
    'title': _text(100, 'What makes this save worth having.'),
    'author': _text(60, 'The player who shared it.'),
    'saves': {'type': 'array', 'items': _SAVE, 'minItems': 1, 'maxItems': 100},
}, {
    '$schema': {'const': SCHEMA_PATH},
    'description': _text(2000, 'What is finished, what is left to do, and which achievements it can still give.'),
    'tested': {'type': 'array', 'maxItems': 20, 'description': 'Where the save was seen to load.',
               'items': _object({'platform': _PLATFORM}, {'by': _text(60, 'Who tried it.'), 'date': _DATE,
                                                          'game_version': _text(40, 'In which version.')})},
    'created': _DATE | {'description': 'When it was shared.'},
})


def _mismatches(value, schema: dict, where: str) -> list[str]:
    """Where ``value`` breaks ``schema``. Knows the part of JSON Schema that SCHEMA uses."""
    if 'const' in schema:
        return [] if value == schema['const'] else [f'{where} must be {json.dumps(schema["const"])}']
    kind = {'object': dict, 'array': list, 'string': str, 'integer': int}[schema['type']]
    if not isinstance(value, kind) or isinstance(value, bool):
        return [f'{where} must be of type {schema["type"]}']
    if 'enum' in schema:
        return [] if value in schema['enum'] else [f'{where} must be one of: {", ".join(schema["enum"])}']
    out = []
    if kind is dict:
        known = schema['properties']
        out += [f'{where} needs {name}' for name in schema['required'] if name not in value]
        out += [f'{where} has an unknown field: {json.dumps(name)[:40]}' for name in value if name not in known]
        for name in value:
            if name in known:
                out += _mismatches(value[name], known[name], name if where == MANIFEST else f'{where}.{name}')
    elif kind is list:
        least, most = schema.get('minItems', 0), schema['maxItems']
        if not least <= len(value) <= most:
            return [f'{where} must have {least} to {most} entries']
        for n, item in enumerate(value):
            out += _mismatches(item, schema['items'], f'{where}[{n}]')
    elif kind is str:
        if not schema.get('minLength', 0) <= len(value) <= schema.get('maxLength', len(value)):
            out.append(f'{where} must be {schema["minLength"]} to {schema["maxLength"]} characters long')
        # Python's $ also matches before a line break at the end.
        elif 'pattern' in schema and not re.search(re.sub(r'\$$', r'\\Z', schema['pattern']), value):
            out.append(f'{where} has characters that are not allowed there')
        elif 'not' in schema and re.search(schema['not']['pattern'], value):
            out.append(f'{where} must not have a web address')
    elif not schema['minimum'] <= value <= schema['maximum']:
        out.append(f'{where} must be between {schema["minimum"]} and {schema["maximum"]}')
    return out


# ---- the files -------------------------------------------------------------------------

def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _type(data: bytes) -> str:
    """The ending for a file's name: one that nothing runs, and that shows what people can look at."""
    if data.startswith(b'\x89PNG\r\n\x1a\n'):
        return 'png'
    if data.startswith(b'\xff\xd8\xff'):
        return 'jpg'
    if data.lstrip(b'\xef\xbb\xbf \t\r\n')[:1] in (b'{', b'['):
        try:
            json.loads(data)
            return 'json'
        except (ValueError, RecursionError):
            pass
    return 'bin'


def _plain(name: str) -> str:
    """``name`` with only the characters that are fine in every file system and web address."""
    plain = re.sub(r'[^A-Za-z0-9._-]+', '_', name)[:40].strip('._') or 'save'
    # Windows keeps these names for devices, whatever follows the first dot.
    return f'_{plain}' if re.fullmatch(r'(?i)(con|prn|aux|nul|com\d|lpt\d)(\..*)?', plain) else plain


def _free(name: str, ending: str, taken: set[str]) -> str:
    """``name`` + ``ending``, with a number if that is taken. On Windows, capitals make no difference."""
    number, free = 1, name + ending
    while free.lower() in taken:
        number += 1
        free = f'{name}-{number}{ending}'
    taken.add(free.lower())
    return free


def layout(saves: list[tuple[str, dict[str, bytes]]]) -> list[dict[str, str]]:
    """The path of every part of every (key, parts). Whoever works it out gets the same."""
    folders, out = set(), []
    for key, parts in saves:
        folder, taken = _free(_plain(key), '', folders), set()
        out.append({part: f'files/{folder}/{_free(_plain(part), "." + _type(data), taken)}'
                    for part, data in parts.items()})
    return out


def build(game: Game, saves: list[Save], meta: dict) -> tuple[dict, dict[str, bytes]]:
    """What goes into the folder: save.json with what ``meta`` says, and path -> bytes."""
    words = {k: ' '.join(str(meta.get(k) or '').split())
             for k in ('title', 'description', 'author', 'platform', 'game_version')}
    manifest = {'$schema': SCHEMA_PATH, 'format': FORMAT, 'version': VERSION, 'game': game.id,
                **{k: text for k, text in words.items() if text},
                **({'tested': meta['tested']} if meta.get('tested') else {}),
                'created': dt.date.today().isoformat(), 'saves': []}
    saves, files = sorted(saves, key=lambda s: game.key_order(s.key)), {}
    for s, paths in zip(saves, layout([(s.key, s.parts) for s in saves])):
        summary = _describe(game, s)
        entry = {'key': s.key, **({'summary': summary} if summary else {}), 'files': []}
        for part, path in paths.items():
            files[path] = s.parts[part]
            entry['files'].append({'part': part, 'path': path, 'size': len(files[path]),
                                   'sha256': sha256(files[path])})
        manifest['saves'].append(entry)
    wrong = problems(manifest, files)
    if wrong:
        raise SaveError('this can\'t be shared yet: ' + '; '.join(wrong))
    return manifest, files


def _describe(game: Game, s: Save) -> str:
    try:
        text = game.describe(s)
    except Exception:  # noqa: BLE001 - a summary is optional
        return ''
    return '' if _mismatches(text, _SUMMARY, '') else text


def write(folder: Path, manifest: dict, files: dict[str, bytes]) -> None:
    folder = long_path(folder)
    for path, data in files.items():
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).write_bytes(data)
    text = json.dumps(manifest, indent=2, ensure_ascii=False) + '\n'
    (folder / MANIFEST).write_text(text, encoding='utf-8', newline='\n')


def problems(manifest, files: dict[str, bytes] | None = None) -> list[str]:
    """What is wrong with a save.json and, if given, with the files that came with it."""
    out = _mismatches(manifest, SCHEMA, MANIFEST)
    if out:
        return out
    listed = [(s['key'], {f['part']: f for f in s['files']}) for s in manifest['saves']]
    everything = [f for s in manifest['saves'] for f in s['files']]
    if len({key for key, _ in listed}) < len(listed) or sum(len(parts) for _, parts in listed) < len(everything):
        return ['a save or a part is listed twice']
    if sum(f['size'] for f in everything) > MAX_SIZE:
        return [f'the files are over {MAX_MB} MB together; share fewer saves']
    if files is None:
        return []
    for f in everything:
        data = files.get(f['path'])
        if data is None:
            out.append(f'{f["path"]} is missing')
        elif len(data) != f['size'] or sha256(data) != f['sha256']:
            out.append(f'{f["path"]} is not the file that {MANIFEST} describes')
    if out:
        return out
    right = layout([(key, {part: files[f['path']] for part, f in parts.items()}) for key, parts in listed])
    for (_, parts), paths in zip(listed, right):
        out += [f'{f["path"]} must be called {paths[part]}' for part, f in parts.items() if f['path'] != paths[part]]
    if len(files) > len(everything):
        out.append(f'there are files that {MANIFEST} does not list')
    return out


# ---- reading -----------------------------------------------------------------------------

def parse(data: bytes):
    """save.json, before any check of what it says."""
    try:
        if len(data) > MAX_MANIFEST:
            raise ValueError('it is too long')
        return json.loads(data)
    except (ValueError, RecursionError) as e:
        raise SaveError(f'{MANIFEST} can\'t be read: {e}') from None


def check_version(manifest) -> None:
    if isinstance(manifest, dict) and manifest.get('format') == FORMAT and manifest.get('version') != VERSION:
        raise SaveError('this save was shared with another version of Savebridge')


def _top(z: zipfile.ZipFile) -> str | None:
    """Where a shared save starts in a ZIP: '', or 'folder/' if all of it is in one."""
    names = [i.filename for i in z.infolist() if not i.is_dir()]
    found = [n for n in names if n.count('/') <= 1 and n.rpartition('/')[2] == MANIFEST]
    top = found[0].removesuffix(MANIFEST) if len(found) == 1 else None
    return top if top is not None and all(n.startswith(top) for n in names) else None


def _manifest_of(path: Path):
    """save.json of the folder or ZIP at ``path``, or None if it has none."""
    if path.is_dir():
        if not (path / MANIFEST).is_file():
            return None
        with (path / MANIFEST).open('rb') as f:
            return parse(f.read(MAX_MANIFEST + 1))
    if not zipfile.is_zipfile(path):
        return None
    with zipfile.ZipFile(path) as z:
        top = _top(z)
        if top is None:
            return None
        with z.open(top + MANIFEST) as f:
            return parse(f.read(MAX_MANIFEST + 1))


def files_of(path: Path) -> dict[str, bytes]:
    """Everything beside save.json, by its path from there."""
    def check_size(size: int) -> None:
        if size > MAX_SIZE:
            raise SaveError(f'the files are over {MAX_MB} MB together')
    path = long_path(path)
    if path.is_dir():
        found = {p.relative_to(path).as_posix(): p for p in path.rglob('*') if p.is_symlink() or not p.is_dir()}
        if any(p.is_symlink() for p in found.values()):
            raise SaveError('it has a link to another file')
        found.pop(MANIFEST, None)
        check_size(sum(p.stat().st_size for p in found.values()))
        return {name: p.read_bytes() for name, p in found.items()}
    with zipfile.ZipFile(path) as z:
        top = _top(z) or ''
        found = [i for i in z.infolist() if not i.is_dir() and i.filename != top + MANIFEST]
        check_size(sum(i.file_size for i in found))
        return {i.filename[len(top):]: z.read(i) for i in found}


def is_package(path: Path) -> bool:
    """A shared save: its folder, or a ZIP of that."""
    try:
        manifest = _manifest_of(path)
    except (SaveError, OSError, zipfile.BadZipFile, RuntimeError):
        return False
    return isinstance(manifest, dict) and manifest.get('format') == FORMAT


def read(path: Path) -> tuple[dict, dict[str, bytes]]:
    """(save.json, path -> bytes) of a shared save, after checking both."""
    try:
        manifest = _manifest_of(path)
        check_version(manifest)
        files = files_of(path)
    except (OSError, zipfile.BadZipFile, RuntimeError) as e:
        raise SaveError(f'not a readable shared save ({e})') from None
    wrong = problems(manifest, files)
    if wrong:
        raise SaveError('this shared save is damaged or was changed: ' + '; '.join(wrong[:5]))
    return manifest, files


def saves_in(manifest: dict, files: dict[str, bytes]) -> list[Save]:
    source = f'{manifest["title"]} by {manifest["author"]}'
    return [Save(s['key'], {f['part']: files[f['path']] for f in s['files']}, source) for s in manifest['saves']]


def saves_of(game: Game, path: Path) -> tuple[dict, ReadResult]:
    """The saves inside a shared save, as if read from a store."""
    manifest, files = read(path)
    if manifest['game'] != game.id:
        raise SaveError(f'this is a {manifest["game"]} save, not {game.id}')
    saves = saves_in(manifest, files)
    for s in saves:
        if not belongs(game, s):
            raise SaveError(f'{s.key} is not a save of {game.name}')
    return manifest, ReadResult({s.key: s for s in saves})


# ---- is it a save at all? ------------------------------------------------------------------

NOBODY = SteamAccount(STEAM_ID64_BASE + 1000)


def belongs(game: Game, save: Save) -> bool:
    """Whether Savebridge finds the same save again after writing it the way Steam or the Xbox app
    keeps it. To find a save among a stranger's files, a plugin knows how its game names them
    and how they begin, so anything else doesn't come back."""
    def steam(save: Save) -> dict[str, bytes]:
        with tempfile.TemporaryDirectory(prefix='savebridge-') as tmp:
            # Like a real folder: plugins that decrypt look for the owner's ID in the path.
            owner = NOBODY.steamid64
            root = long_path(Path(tmp, str(owner), 'userdata', str(owner - STEAM_ID64_BASE), '1', 'remote', 'win64_save'))
            root.mkdir(parents=True)
            game.write_files('steam', root, save)
            return {str(p): p.read_bytes() for p in root.rglob('*') if p.is_file()}

    def xbox(save: Save) -> dict[str, bytes]:
        return {f'store/{container}/{blob}': data
                for container, blobs in game.encode_xbox_all(save, []).items() for blob, data in blobs.items()}

    game = game.readonly()
    for store in (steam, xbox):
        try:
            files = store(game.rebind(save, NOBODY))
            found = [s for name, data in files.items() if (s := game.identify(data, name)) is not None]
            back = game.collect(found).saves.get(save.key)
        except Exception:  # noqa: BLE001 - plugins fail in many ways on what isn't a save
            continue
        if back is not None and back.parts == save.parts:
            return True
    return False
