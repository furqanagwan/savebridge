"""Command line: savebridge <command> <game> ..."""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

from . import REPOSITORY, community, consoles, package
from .core import (Target, backup_owner, backup_target, backups, ensure_game_closed,
                   read_backup, resolve, scan, steam_candidates)
from .games import GAMES, Game, Save, SaveError, get_game
from .locate import locate_all
from .platforms import LocalAccount, active_steam_user, long_path, xbox_accounts
from .wgs import WgsError


def _other(platform: str) -> str:
    return 'xbox' if platform == 'steam' else 'steam'


def _key(game: Game, text: str, known) -> str:
    """Resolve what the user typed: a bare number is a slot, and case doesn't matter."""
    text = text.strip()
    if text.isdigit():
        return game.slot_key(int(text))
    return next((k for k in known if k.lower() == text.lower()), text)


def _select(game: Game, saves: dict[str, Save], args) -> list[Save]:
    if args.only:
        wanted = [_key(game, k, saves) for k in args.only.split(',') if k.strip()]
        missing = [k for k in wanted if k not in saves]
        if missing:
            have = ', '.join(sorted(saves, key=game.key_order)) or 'nothing'
            raise SaveError(f'not in source: {", ".join(missing)} (have: {have})')
    elif args.all:
        wanted = list(saves)
    else:
        wanted = game.default_keys(list(saves))
    return [saves[k] for k in sorted(set(wanted), key=game.key_order)]


def _pick_files(game: Game, saves: list[Save], args) -> list[Save]:
    return [game.pick_files(s, args.files) for s in saves] if args.files else saves


def _apply_slot_map(game: Game, saves: list[Save], spec: str | None) -> list[Save]:
    if not spec:
        return saves
    mapping = {}
    keys = [s.key for s in saves]
    for pair in spec.split(','):
        src, _, dst = pair.partition(':')
        mapping[_key(game, src, keys)] = _key(game, dst, [])
    out = [game.remap(s, mapping[s.key]) if s.key in mapping else s for s in saves]
    keys = [s.key for s in out]
    dupes = {k for k in keys if keys.count(k) > 1}
    if dupes:
        raise SaveError(f'slot map puts two saves in {", ".join(sorted(dupes))}')
    return out


def _emit(data) -> int:
    print(json.dumps(data, indent=1, default=str))
    return 0


class _Report:
    """What a command that writes is doing: told as it happens, or as JSON at the end (--json)."""

    def __init__(self, args):
        self.quiet = args.json
        self.data = {'source': None, 'target': None, 'warnings': [], 'saves': [],
                     'written': False, 'backup': None, 'next': []}

    def say(self, text: str) -> None:
        if not self.quiet:
            print(text)

    def warn(self, warnings: list[str]) -> None:
        self.data['warnings'] += warnings
        for w in warnings:
            self.say(f'warning: {w}')

    def store(self, end: str, target: Target) -> None:
        """Where the saves come from ('source') or go to ('target')."""
        self.data[end] = {'store': target.platform, 'account': str(target.account), 'path': str(target.path)}

    def next(self, text: str) -> None:
        """What the user should know or do afterwards."""
        self.data['next'].append(text)
        self.say(text)

    def nothing(self, why: str) -> int:
        """There is nothing to write. The reasons are in the warnings."""
        if self.quiet:
            raise SaveError('\n'.join([why, *self.data['warnings']]))
        print(why)
        return 1

    def done(self) -> int:
        return _emit(self.data) if self.quiet else 0


def _changes(game: Game, saves: list[Save], dest: Target | consoles.Export) -> list[dict]:
    """What writing ``saves`` does to each save that is there now."""
    try:
        existing = dest.read().saves
    except (SaveError, WgsError, OSError):
        existing = {}
    out = []
    for s in saves:
        old = existing.get(s.key)
        out.append({'key': s.key, 'text': game.summary(s), 'source': s.source.removeprefix('\\\\?\\'),
                    'replaces': game.summary(old) if old else None,
                    'same': bool(old and old.parts == s.parts),
                    # The mistake that hurts most: an old save over a newer one.
                    'older': bool(old and s.created and old.created and s.created < old.created)})
    return out


def _preview(report: _Report, changes: list[dict]) -> None:
    report.data['saves'] = changes
    width = max([len(c['key']) for c in changes] + [10])
    for c in changes:
        report.say(f'  {c["key"]:<{width}}  {c["text"]}')
        report.say(f'  {"":<{width}}  from {c["source"]}')
        if c['same']:
            report.say(f'  {"":<{width}}  the same save is already there')
        elif c['replaces']:
            newer = ' (which is NEWER)' if c['older'] else ''
            report.say(f'  {"":<{width}}  replaces {c["replaces"]}{newer}')


def _write(game: Game, saves: list[Save], dest: Target, args, report: _Report, merge: bool = True) -> int:
    if not saves:
        return report.nothing('Nothing to copy.')
    report.store('target', dest)
    report.say(f'\nInto {dest}\n  {dest.path}\n')
    saves = dest.prepare(saves) if merge else [game.rebind(s, dest.account) for s in saves]
    _preview(report, _changes(game, saves, dest))
    if args.dry_run:
        report.say('\nDry run: nothing written.')
        return report.done()
    if not args.force:
        ensure_game_closed(game)
    bak = backup_target(dest)
    if bak:
        report.data['backup'] = str(bak)
        report.say(f'\nBacked up {dest.platform} saves to {bak}')
    try:
        dest.write(saves)
        dest.verify(saves)
    except (SaveError, WgsError, OSError) as e:
        why = _no_access(e) if isinstance(e, OSError) else str(e)
        if bak:
            why += f'\nNot every save may be complete now. Put the backup from just before back: {bak}'
        raise SaveError(why) from None
    report.data['written'] = True
    report.say(f'Wrote and verified {len(saves)} save(s).')
    if dest.uses_wgs:
        report.next('Open the game (or the Xbox app) online so the changes upload to the cloud.')
    elif dest.platform == 'xbox':
        report.next("This game's Xbox saves are local to this PC; they don't sync to the cloud.")
    else:
        report.next('If Steam reports a cloud conflict on the next launch, keep the local files.')
    return report.done()


WAY_BACK = {
    'ps5': 'On the PS5, put the changed files into the save with your save tool: in Garlic SaveMgr, mount the save '
           'under Browse and drag them in; in Flan Saves, import the folder on its web page.',
    'ps4': 'Copy the folder to PS4/APOLLO on a USB drive, then copy the save to the console with Apollo Save Tool, '
           'which signs it for your account.',
    'ps3': 'Sign the save for your console again with your save tool before you copy it back.',
}


def _to_playstation(game: Game, saves: list[Save], args, report: _Report) -> int:
    """Puts saves into a copy of the player's own PlayStation export."""
    export = consoles.Export(game, long_path(Path(args.into)))
    if not saves:
        return report.nothing('Nothing to copy.')
    out = Path(args.out) if args.out else consoles.beside(Path(args.into))
    report.data['target'] = {'store': export.platform, 'account': 'a copy of your export', 'path': str(out)}
    report.say(f'\nInto a copy of your {export} export\n  {out}\n')
    saves, notes = export.prepare(saves)
    changes = export.changes(saves)
    report.warn(notes)
    _preview(report, _changes(game, saves, export))
    for what, gone in (('files', False), ('removed', True)):
        report.data[what] = sorted(f'{place}/{name}' for place, changed in changes.items()
                                   for name, data in changed.items() if (data is None) == gone)
    if args.dry_run:
        report.say('\nDry run: nothing written.')
        return report.done()
    export.write(saves, long_path(out))
    report.data['written'] = True
    report.say(f'\nWrote and verified {len(saves)} save(s). The files that changed:')
    for name in report.data['files']:
        report.say(f'  {name}')
    report.next(WAY_BACK[export.platform])
    if report.data['removed']:
        report.next('Delete these from the save on the console, they belong to what was there before:\n  '
                    + '\n  '.join(report.data['removed']))
    report.next('Keep your own export: it is the backup of what the console has now.')
    return report.done()


# ---- commands ----------------------------------------------------------------


def _status(g: Game) -> str:
    return 'verified in game: ' + ', '.join(g.verified) if g.verified else 'tested on synthetic saves only'


def cmd_games(args) -> int:
    on = {g.id: consoles.platforms_of(g) for g in GAMES.values()}
    if args.json:
        return _emit([{'id': g.id, 'name': g.name, 'steam_app_id': g.steam_app_id,
                       'xbox_package': g.xbox_package_prefix.rstrip('_'), 'store_id': g.store_id,
                       'playstation': on[g.id],
                       'verified': list(g.verified), 'note': g.note} for g in GAMES.values()])
    w = max(len(g.id) for g in GAMES.values())
    for g in GAMES.values():
        playstation = ''.join(f', {p.upper()}' for p in on[g.id])
        print(f'{g.id:<{w}}  {g.name}  (Steam app {g.steam_app_id}, Xbox {g.xbox_package_prefix}*{playstation})')
        print(f'{"":<{w}}  {_status(g)}' + (f' ({g.note})' if g.note else ''))
    return 0


def cmd_accounts(args) -> int:
    game = get_game(args.game)
    active = active_steam_user()
    if args.json:
        steam = [{'steamid64': a.steamid64, 'name': a.name, 'signed_in': a.steamid64 == active,
                  'has_saves': game.save_dir('steam', a).is_dir()}
                 for a in (steam_candidates(game) if game.steam_per_account else [])]
        xbox = [{'xuid': a.xuid, 'folder': str(a.folder)}
                for a in (xbox_accounts(game.xbox_package_prefix)
                          if game.xbox_uses_wgs and game.xbox_package_prefix else [])]
        return _emit({'steam_per_pc': not game.steam_per_account,
                      'xbox_per_pc': not game.xbox_uses_wgs, 'steam': steam, 'xbox': xbox})
    print('Steam accounts:')
    if not game.steam_per_account:
        print(f'  saves are per PC, in {game.save_dir("steam", LocalAccount())}')
    for a in steam_candidates(game) if game.steam_per_account else []:
        flags = []
        if a.steamid64 == active:
            flags.append('signed in now')
        if game.save_dir('steam', a).is_dir():
            flags.append('has saves')
        print(f'  {a}' + (f'  [{", ".join(flags)}]' if flags else ''))
    print('Xbox accounts:')
    if not game.xbox_uses_wgs:
        print(f'  saves are per PC, in {game.save_dir("xbox", LocalAccount())}')
        return 0
    found = xbox_accounts(game.xbox_package_prefix)
    for a in found:
        print(f'  {a}')
    if not found:
        print('  none (launch the Xbox version once while signed in)')
    return 0


def cmd_list(args) -> int:
    game = get_game(args.game)
    tables = {}
    out = {}
    for platform in ('steam', 'xbox'):
        try:
            t = resolve(game, platform, args.steam_account, args.xbox_account)
            r = t.read()
        except (SaveError, WgsError) as e:
            out[platform] = {'error': str(e), 'saves': {}}
            if not args.json:
                print(f'{platform.capitalize()}: {e}')
            tables[platform] = {}
            continue
        out[platform] = {'account': str(t.account), 'path': str(t.path), 'warnings': r.warnings,
                         'saves': {k: {'text': game.summary(v),
                                       'created': v.created.isoformat() if v.created else None}
                                   for k, v in r.saves.items()}}
        tables[platform] = r.saves
        if args.json:
            continue
        print(f'{t}\n  {t.path}')
        for w in r.warnings:
            print(f'  warning: {w}')
    keys = sorted(set(tables['steam']) | set(tables['xbox']), key=game.key_order)
    if args.json:
        return _emit({'order': keys, **out})
    rows = [(k, *[game.summary(tables[p][k]) if k in tables[p] else '-' for p in ('steam', 'xbox')])
            for k in keys]
    w = [max([len(r[i]) for r in rows] + [len(h)]) for i, h in enumerate(('save', 'Steam', 'Xbox'))]
    print(f'\n{"save":<{w[0]}}  {"Steam":<{w[1]}}  Xbox')
    for k, s, x in rows:
        print(f'{k:<{w[0]}}  {s:<{w[1]}}  {x}')
    return 0


def cmd_convert(args) -> int:
    game = get_game(args.game)
    src_platform = 'steam' if args.direction == 'steam-to-xbox' else 'xbox'
    src = resolve(game, src_platform, args.steam_account, args.xbox_account)
    dest = resolve(game, _other(src_platform), args.steam_account, args.xbox_account)
    report = _Report(args)
    report.store('source', src)
    if src.path == dest.path:
        report.store('target', dest)
        report.next(f'{game.name} keeps Steam and Xbox saves in the same folder in the same '
                    f'format:\n  {src.path}\nBoth versions already see the same saves. To bring in '
                    f'saves from elsewhere use: savebridge import {game.id} <path> --to {dest.platform}')
        return report.done()
    r = src.read()
    report.warn(r.warnings)
    report.say(f'From {src}\n  {src.path}')
    saves = _apply_slot_map(game, _pick_files(game, _select(game, r.saves, args), args), args.slot_map)
    return _write(game, saves, dest, args, report)


def cmd_import(args) -> int:
    game = get_game(args.game)
    dest = resolve(game, args.to, args.steam_account, args.xbox_account)
    report = _Report(args)
    r = scan(game, [long_path(Path(p)) for p in args.paths], strict=not args.ignore_checksum)
    report.warn(r.warnings)
    if not r.saves:
        return report.nothing(f'No {game.name} saves found in the given paths.')
    saves = _apply_slot_map(game, _pick_files(game, _select(game, r.saves, args), args), args.slot_map)
    community.refuse_malware({f'{s.key}/{part}': data for s in saves for part, data in s.parts.items()})
    return _write(game, saves, dest, args, report)


def cmd_export(args) -> int:
    if not (args.out or args.into):
        raise SaveError('say where to: --out <folder> for loose files, or --into <your PlayStation export>')
    game = get_game(args.game)
    src = resolve(game, args.source, args.steam_account, args.xbox_account)
    report = _Report(args)
    report.store('source', src)
    r = src.read()
    report.warn(r.warnings)
    saves = _apply_slot_map(game, _pick_files(game, _select(game, r.saves, args), args), args.slot_map)
    if args.into:
        report.say(f'From {src}\n  {src.path}')
        return _to_playstation(game, saves, args, report)
    out = Path(args.out)
    report.data['target'] = {'store': 'folder', 'account': 'loose files', 'path': str(out)}
    report.data['saves'] = [{'key': s.key, 'text': game.summary(s), 'source': s.source,
                             'replaces': None, 'same': False, 'older': False} for s in saves]
    for s in saves:
        if not args.dry_run:
            game.write_files('steam', long_path(out), s)  # Steam's loose-file layout travels well
        report.say(f'  {s.key:<14} {game.summary(s)}')
    if args.dry_run:
        report.say('\nDry run: nothing written.')
        return report.done()
    report.data['written'] = True
    report.next(f'Exported {len(saves)} save(s) to {out}. Anyone can bring them in with '
                f'"savebridge import {game.id} <folder> --to steam|xbox".')
    return report.done()


def cmd_check(args) -> int:
    from .diagnostics import readiness
    report = readiness(get_game(args.game), args.to, args.source,
                       args.steam_account, args.xbox_account)
    if args.json:
        # A failed check is a valid structured response, not a transport failure.
        return _emit(report)
    print(f'{report["game"]} -> {args.to}: ' + ('ready' if report['ready'] else 'needs attention'))
    for check in report['checks']:
        print(f'  {check["status"]}: {check["code"]} - '
              + (check['message'] if check['status'] == 'pass' else check['action']))
    print('Incoming saves and selections are checked again during conversion preview.')
    return 0 if report['ready'] else 1


def cmd_inspect(args) -> int:
    from .diagnostics import inspect_saves, inspection_text
    paths = [long_path(Path(p)) for p in args.paths]
    if any(not p.exists() for p in paths):
        raise SaveError('an inspection input does not exist')
    try:
        report = inspect_saves(paths, get_game(args.game) if args.game else None)
    except (OSError, ValueError, WgsError):
        raise SaveError('could not read an inspection input') from None
    if args.json:
        return _emit(report)
    print(inspection_text(report))
    return 0


def _pick_backup(game: Game, name: str | None):
    found = backups(game.id)
    if not found:
        raise SaveError(f'no Savebridge backups for {game.name}')
    if not name or name == 'latest':
        return found[0]
    hit = [b for b in found if name in (b.path.name, b.path.stem, str(b.path))]
    if not hit:
        raise SaveError(f'no backup named {name}; see: savebridge backups {game.id}')
    return hit[0]


def cmd_locate(args) -> int:
    games = [get_game(args.game)] if args.game else list(GAMES.values())
    found = locate_all(games)
    if args.json:
        return _emit(found)
    for g in found:
        print(g['name'])
        for store in ('steam', 'xbox'):
            info = g[store]
            label = 'Steam' if store == 'steam' else 'Xbox '
            installed = info['install_dir'] if info['installed'] else 'not installed'
            print(f'  {label} game:  {installed}')
            for s in info['saves']:
                count = (f"{s['containers']} save container(s)" if 'containers' in s
                         else f"{s['files']} file(s)" if s['exists'] else 'no saves yet')
                print(f"  {label} saves: {s['path']}  [{s['account']}; {count}]")
                for x in s.get('extra', []):
                    print(f"               + {x['kind']}: {x['path']}")
            if info['error']:
                print(f'  {label} saves: {info["error"]}')
    return 0


def _library(args) -> Path:
    if args.library:
        return Path(args.library)
    lib = community.repo_library()
    if lib is None:
        raise SaveError('no saves/ folder here; run this in a clone of the Savebridge repository '
                        'or pass --library')
    return lib


def cmd_submit(args) -> int:
    game = get_game(args.game)
    if args.paths:
        r = scan(game, [long_path(Path(p)) for p in args.paths])
    elif args.source:
        r = resolve(game, args.source, args.steam_account, args.xbox_account).read()
    else:
        raise SaveError('give the save files, or --from steam|xbox for your own saves')
    for w in r.warnings:
        print(f'warning: {w}')
    saves = _pick_files(game, _select(game, r.saves, args), args)
    meta = {'title': args.title, 'author': args.author, 'platform': args.platform,
            'game_version': args.game_version, 'description': args.description or '',
            'tested': [{'platform': t, 'by': args.author, 'game_version': args.game_version}
                       for t in args.tested_on or []]}
    # Without a clone of the repository, the folder to upload is made right here.
    library = Path(args.library) if args.library else community.repo_library() or Path('saves')
    folder = community.submit(game, saves, meta, library, args.allow_personal_data)
    print(f'Checked and packaged {len(saves)} save(s) for {game.name}:')
    for w in community.possible_binary_ids(saves):
        print(f'  note: {w}')
    for s in saves:
        print(f'  {s.key:<20} {game.summary(s)}')
    print(f'\n  {folder.absolute()}\n\nAdd this folder to the repository with a pull request: '
          f'{REPOSITORY}/tree/main/saves#sharing-a-save')
    return 0


def _check_library(args) -> int:
    """0: all is well, 1: something has to be put right, 3: malware."""
    lib = _library(args).absolute()
    others = []
    if args.changed:
        changed = Path(args.changed).read_text(encoding='utf-8').splitlines()
        ids, others = community.touched(changed)
        # Git can also point to another repository from here. That shows up as an empty folder.
        others += [p for p in changed if p not in others and (lib.parent / p).is_dir()]
        gone = [i for i in ids if not (lib / i).is_dir()]
        reports = community.check(lib, [i for i in ids if i not in gone], args.antivirus)
        reports |= {i: community.Report(notes=['this removes the save']) for i in gone}
    else:
        reports = community.check(lib, [args.id] if args.id else None, args.antivirus)
    if others:
        reports['Other files'] = community.Report(problems=[
            'a save can\'t come together with other changes', *(f'{path} is not part of a save' for path in others)])
    malware = [k for k, r in reports.items() if r.malware]
    bad = [k for k, r in reports.items() if r.malware or r.problems]
    if args.json:
        _emit({k: vars(r) for k, r in reports.items()})
    else:
        for k, r in reports.items():
            print(f'{"MALWARE" if r.malware else "FAIL" if r.problems else "ok"}  {k}')
            for line in [*r.malware, *r.problems, *(f'note: {n}' for n in r.notes)]:
                print(f'        {line}')
        print(f'\n{len(reports)} checked, {len(bad)} with problems, {len(malware)} of them with malware.')
    if args.report:
        shown = reports if args.changed else {k: reports[k] for k in bad}
        Path(args.report).write_text(community.markdown(shown), encoding='utf-8')
    return 3 if malware else 1 if bad else 0


def cmd_community(args) -> int:
    if args.action == 'check':
        return _check_library(args)
    if args.action == 'index':
        for path in community.write_index(_library(args)):
            print(f'wrote {path}')
        return 0
    if args.action == 'get':
        if not args.id:
            raise SaveError('community get needs a save id (see: savebridge community list)')
        out = Path(args.out) if args.out else Path(os.environ.get('LOCALAPPDATA', Path.home())) / 'savebridge' / 'community'
        path = community.download(args.id, out, community.repo_library() if args.local else None)
        if args.json:
            return _emit({'path': str(path)})
        game = args.id.split('/')[0]
        print(f'{path}\nImport it with: savebridge import {game} "{path}" --to steam|xbox')
        return 0
    lib = community.repo_library() if args.local else None
    entries = community.load_index(lib)
    if args.id:
        entries = [e for e in entries if e['game'] == get_game(args.id).id]
    if args.platform:
        entries = [e for e in entries if e['platform'] == args.platform]
    if args.json:
        return _emit(entries)
    if not entries:
        print('No community saves yet.')
    for e in entries:
        tested = ', '.join(sorted({t['platform'] for t in e['tested']})) or 'not yet'
        print(f"{e['game_name']}: {e['title']}  by {e['author']}")
        print(f"  from {e['platform_name']}, game version {e['game_version']}, tested on: {tested}")
        print(f"  savebridge community get {e['id']}")
    return 0


def cmd_backups(args) -> int:
    found = backups(get_game(args.game).id if args.game else None)
    if args.json:
        return _emit([{'game': b.game_id, 'name': b.path.name, 'path': str(b.path),
                       'time': b.when.isoformat(), 'platform': b.platform, 'account': b.who,
                       'size': long_path(b.path).stat().st_size} for b in found])
    if not found:
        print('No backups yet. Savebridge makes one before every write.')
        return 0
    for b in found:
        print(f'{b.when:%Y-%m-%d %H:%M:%S}  {b.game_id:<22} {b.platform:<5} {b.who:<18} {b.path.name}')
    print('\nRestore with: savebridge restore <game> [name]   (default: the newest)')
    return 0


def cmd_restore(args) -> int:
    game = get_game(args.game)
    b = _pick_backup(game, args.backup)
    dest = backup_owner(game, b)
    r = read_backup(game, b)
    report = _Report(args)
    report.warn(r.warnings)
    report.say(f'Restoring the backup from {b.when:%Y-%m-%d %H:%M:%S}\n  {b.path}')
    saves = [r.saves[k] for k in sorted(r.saves, key=game.key_order)]
    try:
        extra = sorted(set(dest.read().saves) - set(r.saves), key=game.key_order)
    except (SaveError, WgsError, OSError):
        extra = []
    if extra:
        report.next(f'Not in the backup, left as they are: {", ".join(extra)}')
    return _write(game, saves, dest, args, report, merge=False)


def _no_access(e: OSError) -> str:
    """What to say about a file that can't be read or written."""
    path = str(e.filename2 or e.filename or '').removeprefix('\\\\?\\')
    if not path:
        return str(e)
    hint = '. Another program may be using it, or Windows protects the folder.' if isinstance(e, PermissionError) else ''
    return f'{path}: {e.strerror}{hint}'


def main(argv: list[str] | None = None) -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, 'reconfigure'):
            stream.reconfigure(errors='replace')
    ap = argparse.ArgumentParser(
        prog='savebridge',
        description='Move PC game saves between Steam and Xbox (Game Pass / Microsoft Store), '
                    'and between accounts.')
    sub = ap.add_subparsers(dest='cmd', required=True)

    accounts = argparse.ArgumentParser(add_help=False)
    accounts.add_argument('--steam-account', metavar='ID',
                          help='SteamID64 (or account ID) to read from / write to')
    accounts.add_argument('--xbox-account', metavar='XUID',
                          help='Xbox XUID (decimal, or the hex at the start of the wgs folder name)')

    choose = argparse.ArgumentParser(add_help=False)
    choose.add_argument('--only', metavar='KEYS', help='comma-separated saves, e.g. slot1,slot3,autosave')
    choose.add_argument('--all', action='store_true',
                        help='include optional saves too (e.g. profile/settings)')
    choose.add_argument('--files', metavar='SPEC',
                        help="only some files of a save, for games with many per save: "
                             "'newest', 'newest:N' or comma-separated names")

    writing = argparse.ArgumentParser(add_help=False)
    writing.add_argument('--slot-map', metavar='MAP',
                         help='move slots while copying, e.g. 1:5,2:6')
    writing.add_argument('--dry-run', action='store_true', help='show the plan, write nothing')

    into_game = argparse.ArgumentParser(add_help=False)
    into_game.add_argument('--force', action='store_true', help='skip the game-running check')

    as_json = argparse.ArgumentParser(add_help=False)
    as_json.add_argument('--json', action='store_true', help='machine-readable output (for the app)')

    sub.add_parser('games', parents=[as_json], help='list supported games and how well each is tested')

    p = sub.add_parser('accounts', parents=[as_json], help='list Steam and Xbox accounts found for a game')
    p.add_argument('game')

    p = sub.add_parser('list', parents=[accounts, as_json], help="show a game's saves on both platforms")
    p.add_argument('game')

    p = sub.add_parser('check', parents=[accounts, as_json], help='check conversion prerequisites without writing')
    p.add_argument('game')
    p.add_argument('--to', required=True, choices=['steam', 'xbox'])
    p.add_argument('--from', dest='source', choices=['steam', 'xbox'],
                   help='also check a local source store; omit for downloaded-save import')

    p = sub.add_parser('inspect', parents=[as_json], help='inspect saves and produce a report safe to share')
    p.add_argument('paths', nargs='+', help='files, folders, ZIP archives or WGS stores')
    p.add_argument('--game', help='restrict recognition to one game (default: auto-detect)')

    p = sub.add_parser('convert', parents=[accounts, choose, writing, into_game, as_json],
                       help="copy saves between this PC's Steam and Xbox accounts")
    p.add_argument('game')
    p.add_argument('direction', choices=['steam-to-xbox', 'xbox-to-steam'])

    p = sub.add_parser('import', parents=[accounts, choose, writing, into_game, as_json],
                       help='bring in save files from anywhere (another account, a download, a PlayStation export)')
    p.add_argument('game')
    p.add_argument('paths', nargs='+', help='files, folders or .zip archives')
    p.add_argument('--to', required=True, choices=['steam', 'xbox'])
    p.add_argument('--ignore-checksum', action='store_true',
                   help='accept saves whose checksum is wrong (it is rewritten)')

    p = sub.add_parser('export', parents=[accounts, choose, writing, as_json],
                       help='copy saves to a folder to share or keep, or into a PlayStation export')
    p.add_argument('game')
    p.add_argument('--from', dest='source', required=True, choices=['steam', 'xbox'])
    p.add_argument('--into', metavar='EXPORT',
                   help='your decrypted PlayStation export of the game (a folder or ZIP): the saves go into a copy of it')
    p.add_argument('--out', metavar='FOLDER', help='where to put the files (with --into: a new folder next to it)')

    p = sub.add_parser('locate', parents=[as_json],
                       help='show where each game is installed and where its saves are, on both stores')
    p.add_argument('game', nargs='?')

    p = sub.add_parser('submit', parents=[accounts, choose],
                       help='package a save for the community library (saves/ in this repository)')
    p.add_argument('game')
    p.add_argument('paths', nargs='*', help='save files, folders or zips (or use --from)')
    p.add_argument('--from', dest='source', choices=['steam', 'xbox'], help="package this PC's own saves")
    p.add_argument('--title', required=True, help='short description, e.g. "100%%, before the final boss"')
    p.add_argument('--author', required=True, help='your name or GitHub username, shown with the save')
    p.add_argument('--platform', required=True, choices=list(package.PLATFORMS),
                   help='where the save came from')
    p.add_argument('--game-version', required=True, help='the game version the save was made on')
    p.add_argument('--description', help='what is unlocked, what is left to do, achievements left')
    p.add_argument('--tested-on', action='append', choices=list(package.PLATFORMS),
                   help='platforms you loaded it on (repeatable)')
    p.add_argument('--library', help='saves/ folder (default: the one in this repository, or a new one here)')
    p.add_argument('--allow-personal-data', action='store_true',
                   help='package even if the privacy scan finds something (not recommended)')

    p = sub.add_parser('community', parents=[as_json], help='browse and download community saves')
    p.add_argument('action', choices=['list', 'get', 'check', 'index'])
    p.add_argument('id', nargs='?', help='list: a game; get and check: a save id from the list')
    p.add_argument('--platform', choices=list(package.PLATFORMS), help='list: only saves from this platform')
    p.add_argument('--out', help='get: where to download (default %%LOCALAPPDATA%%\\savebridge\\community)')
    p.add_argument('--local', action='store_true', help='use the saves/ folder of this clone, not GitHub')
    p.add_argument('--library', help='check/index: saves/ folder (default: the one in this repository)')
    p.add_argument('--antivirus', action='store_true', help='check: fail unless an antivirus looked at the files')
    p.add_argument('--changed', metavar='FILE', help='check: only the saves that a pull request changes; FILE lists '
                                                     'the changed files, one per line')
    p.add_argument('--report', metavar='FILE', help='check: write the result as Markdown')

    p = sub.add_parser('backups', parents=[as_json], help='list the backups made before each write')
    p.add_argument('game', nargs='?')

    p = sub.add_parser('restore', parents=[as_json],
                       help='put a backup back (the current saves are backed up first)')
    p.add_argument('game')
    p.add_argument('backup', nargs='?', help='backup file name (default: the newest)')
    p.add_argument('--dry-run', action='store_true', help='show the plan, write nothing')
    p.add_argument('--force', action='store_true', help='skip the game-running check')

    args = ap.parse_args(argv)
    handler = {'games': cmd_games, 'accounts': cmd_accounts, 'list': cmd_list,
               'convert': cmd_convert, 'import': cmd_import, 'export': cmd_export,
               'backups': cmd_backups, 'locate': cmd_locate,
               'submit': cmd_submit, 'community': cmd_community, 'restore': cmd_restore,
               'check': cmd_check, 'inspect': cmd_inspect}[args.cmd]
    try:
        return handler(args)
    except (SaveError, WgsError) as e:
        print(f'error: {e}', file=sys.stderr)
        return 2
    except OSError as e:
        print(f'error: {_no_access(e)}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
