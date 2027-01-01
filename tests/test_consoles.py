import contextlib
import hashlib
import io
import json
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from savebridge import cli, consoles, core, platforms
from savebridge.core import scan
from savebridge.diagnostics import inspect_saves, inspection_text
from savebridge.games import SaveError, get_game

ACCOUNT = bytes.fromhex('8877665544332211')
KCD2 = get_game('kcd2')
BLOCK = 64 * 1024


def sfo(entries: dict[str, object]) -> bytes:
    """A PARAM.SFO with the given entries (str = utf-8, int = 8 bytes as in *_BLOCKS, bytes = raw)."""
    keys, values, index = b'', b'', b''
    for k, v in entries.items():
        if isinstance(v, int):
            fmt, raw = 0x0004, struct.pack('<Q', v)
        elif isinstance(v, str):
            fmt, raw = 0x0204, v.encode() + b'\0'
        else:
            fmt, raw = 0x0004, v
        index += struct.pack('<HHIII', len(keys), fmt, len(raw), len(raw), len(values))
        keys += k.encode() + b'\0'
        values += raw
    keys_at = 20 + len(index)
    data_at = keys_at + len(keys)
    return b'\x00PSF' + struct.pack('<IIII', 0x101, keys_at, data_at, len(entries)) + index + keys + values


def folder(title_id: str, name: str, files: dict[str, bytes], account: bytes = ACCOUNT, blocks: int = 96) -> dict[str, bytes]:
    """The save folder that every save tool exports: the game's files and the console's own."""
    info = {'ACCOUNT_ID': account, 'MAINTITLE': 'The game', 'SAVEDATA_BLOCKS': blocks,
            'SAVEDATA_DIRECTORY': name, 'SUBTITLE': 'Chapter 1', 'TITLE_ID': title_id}
    return {'sce_sys/param.sfo': sfo(info), 'sce_sys/icon0.png': b'png'} | files


def under(place: str, files: dict[str, bytes]) -> dict[str, bytes]:
    return {f'{place}/{name}': data for name, data in files.items()}


def whs(save_id: int, pc: bool, size: int = 64, build: str = '1.5.2-20000') -> bytes:
    """A Kingdom Come save, as PC or as PS5 writes it."""
    text = (f'<C_SaveGameDescription SaveId="{save_id}" SaveTime="{1740000000 + save_id}" LevelName="trosecko" '
            f'UIDescription="2|1|1.0|" BuildInfo="{build}"></C_SaveGameDescription>').encode()
    body = b'\xff' * 4 + struct.pack('<I', len(text)) + text + bytes([save_id]) * size + b'0XBP'
    return body + (hashlib.md5(body + bytes(60)).digest() if pc else b'') + bytes(44)


class Files(unittest.TestCase):
    """Tests that work with exports on disk."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def put(self, files: dict[str, bytes], where: str = 'export') -> Path:
        for name, data in files.items():
            path = self.root / where / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        return self.root / where

    def pack(self, files: dict[str, bytes], name: str = 'export.zip') -> Path:
        with zipfile.ZipFile(self.root / name, 'w') as z:
            for path, data in files.items():
                z.writestr(path, data)
        return self.root / name

    @staticmethod
    def contents(path: Path) -> dict[str, bytes]:
        return {f.relative_to(path).as_posix(): f.read_bytes() for f in path.rglob('*') if f.is_file()}


class SfoTest(unittest.TestCase):
    def test_parse(self):
        info = consoles.parse_sfo(sfo({'TITLE_ID': 'CUSA12345', 'TITLE': 'Café', 'SAVEDATA_BLOCKS': 96,
                                       'ACCOUNT_ID': ACCOUNT}))
        self.assertEqual((info['TITLE_ID'], info['TITLE'], info['SAVEDATA_BLOCKS']), ('CUSA12345', 'Café', 96))
        self.assertEqual(info['ACCOUNT_ID'], ACCOUNT)  # kept raw, never shown
        with self.assertRaises(consoles.SfoError):
            consoles.parse_sfo(b'not an sfo file at all')


class FindTest(Files):
    def test_every_save_tool(self):
        ps5 = folder('PPSA21704', 'playline0', {'a.whs': b'save'})
        ps4 = folder('CUSA04018', 'WITCHER3', {'user.settings': b'x'})
        chives = {'chives.json': b'{"key": "secret"}'}
        cases = {
            'Garlic, one save': self.pack(under('sdimg_playline0', ps5) | chives, 'sdimg_playline0_dec.zip'),
            'Garlic, a whole game': self.pack(
                under('PPSA21704/sdimg_playline0', ps5) | under('PPSA21704/sdimg_sce_bu_playline0', ps5), 'all.zip'),
            'Garlic, USB': self.put(under('PS5/SAVEDATA/GARLIC/1a2b3c4d/PPSA21704/sdimg_playline0', ps5), 'usb1'),
            'Flan': self.put(under('PS5/FLAN-SAVES/PPSA21704_playline0_20261231/decrypted', ps5)
                             | {'PS5/FLAN-SAVES/PPSA21704_playline0_20261231/info.txt': b'about'}, 'usb2'),
            'The save folder': self.put(ps5, 'playline0'),
            'Apollo, USB': self.put(under('PS4/APOLLO/1a2b3c4d_CUSA04018_WITCHER3', ps4), 'usb3'),
            'Apollo, ZIP': self.pack(under('1a2b3c4d_CUSA04018_WITCHER3', ps4), 'CUSA04018-WITCHER3.zip'),
        }
        for tool, path in cases.items():
            with self.subTest(tool):
                [found] = consoles.find([path])
                files = {name: found.read(name) for name in found.files}
                if tool.startswith('Apollo'):
                    self.assertEqual((found.platform, found.title_id, found.name), ('ps4', 'CUSA04018', 'WITCHER3'))
                    self.assertEqual((files, found.room), ({'user.settings': b'x'}, None))
                else:
                    self.assertEqual((found.platform, found.title_id, found.name), ('ps5', 'PPSA21704', 'playline0'))
                    self.assertEqual((files, found.room), ({'a.whs': b'save'}, 96 * BLOCK))
                self.assertIn('save of The game (Chapter 1), ', found.label())
                self.assertNotIn('sce_sys', ''.join(found.files))

    def test_ps3(self):
        path = self.put({'PARAM.SFO': sfo({'TITLE_ID': 'BLES01234', 'TITLE': 'Some Game', 'PARAMS': bytes(32)}),
                         'PARAM.PFD': bytes(64), 'DATA.BIN': b'save'}, 'BLES01234-SAVE')
        [found] = consoles.find([path])
        self.assertEqual((found.platform, found.name, list(found.files)), ('ps3', 'BLES01234-SAVE', ['DATA.BIN']))

    def test_without_a_param_sfo_garlics_own_file_tells(self):
        files = folder('PPSA21704', 'playline3', {'a.whs': b'x'}) | {'sce_sys/param.sfo': b''}
        chives = {'title_id': 'PPSA21704', 'save_directory': 'playline3',
                  'sfo': {'savedata_blocks': 10, 'system_blocks': 2}}
        path = self.pack(under('sdimg_x', files) | {'chives.json': json.dumps(chives).encode()})
        [found] = consoles.find([path])
        self.assertEqual((found.title_id, found.name, found.room), ('PPSA21704', 'playline3', 12 * BLOCK))

    def test_names_that_lead_out_of_the_folder_are_ignored(self):
        path = self.pack(under('./s', folder('PPSA21704', 'playline0', {'a.whs': b'x', '../../evil.whs': b'x'}))
                         | {'../evil.txt': b'x', 'C:/evil.txt': b'x', '/s/b.whs': b'y'})
        [found] = consoles.find([path])
        self.assertEqual((found.place, sorted(found.files)), ('s', ['a.whs', 'b.whs']))

    def test_encrypted(self):
        image = bytes(8) + struct.pack('<Q', 20130315) + bytes(100)
        path = self.put({'SAVEDATA/1a2b/PPSA21704/sdimg_playline0': image}, 'usb')
        self.assertEqual(consoles.find([path]), [])
        self.assertTrue(consoles.encrypted([path]))
        for ask in (lambda: scan(KCD2, [path]), lambda: consoles.Export(KCD2, path)):
            with self.assertRaisesRegex(SaveError, 'still encrypted'):
                ask()
        self.assertFalse(consoles.encrypted([self.put({'save.whs': whs(1, pc=True)}, 'pc')]))


class ScanTest(Files):
    def scan(self, files: dict[str, bytes], game=KCD2):
        return scan(game, [self.pack(files)])

    def test_a_game_savebridge_cannot_convert(self):
        with self.assertRaisesRegex(SaveError, "can't convert PlayStation saves of Cuphead yet"):
            self.scan(under('a', folder('CUSA12345', 'SAVE', {'x.sav': b'{}'})), get_game('cuphead'))

    def test_another_game(self):
        with self.assertRaisesRegex(SaveError, r'no Kingdom Come.*\n  PlayStation 5 save of The game'):
            self.scan(under('a', folder('PPSA34547', 'slot-0', {'x': b'{}'})))

    def test_an_unknown_region_is_told_by_its_files(self):
        r = self.scan(under('a', folder('PPSA99999', 'playline4', {'s.whs': whs(1, pc=False)})))
        self.assertEqual({k: s.parts for k, s in r.saves.items()}, {'playline4': {'s.whs': whs(1, pc=True)}})

    def test_two_players_or_two_copies_are_not_mixed(self):
        mine = folder('PPSA21704', 'playline0', {'s.whs': whs(1, pc=False)})
        other = folder('PPSA21704', 'playline1', {'s.whs': whs(2, pc=False)}, account=bytes(range(8)))
        for files in (under('x/a', mine) | under('y/b', other), under('x/a', mine) | under('y/a', mine)):
            with self.assertRaisesRegex(SaveError, 'several sets of') as e:
                self.scan(files)
            self.assertNotIn(ACCOUNT.hex(), str(e.exception))

    def test_it_says_that_nobody_tried(self):
        files = under('a', folder('PPSA21704', 'playline0', {'s.whs': whs(1, pc=False)}))
        self.assertIn('Not tried in the game yet', self.scan(files).warnings[0])
        with mock.patch.object(type(KCD2), 'verified', ('ps5-to-pc',)):
            self.assertEqual(self.scan(files).warnings, [])

    def test_a_damaged_save_does_not_stop_the_others(self):
        r = self.scan(under('a', folder('PPSA21704', 'playline0', {'s.whs': whs(1, pc=False)}))
                      | under('b', folder('PPSA21704', 'playline1', {'s.whs': b'junk'})))
        self.assertEqual(list(r.saves), ['playline0'])
        self.assertIn('not a Kingdom Come', r.warnings[0])

    def test_the_report_has_nothing_personal(self):
        path = self.pack(under('1a2b3c4d/a', folder('PPSA21704', 'playline0', {'s.whs': whs(1, pc=False)}))
                         | under('1a2b3c4d/b', folder('PPSA00001', 'secret-name', {'x': b''})))
        report = inspect_saves([path])
        text = inspection_text(report)
        self.assertIn('PlayStation 5 export of Kingdom Come: Deliverance II (PPSA21704), console saves: 1', text)
        self.assertIn('a game Savebridge does not convert yet (PPSA00001)', text)
        self.assertEqual([(g['id'], [s['key'] for s in g['saves']]) for g in report['games']], [('kcd2', ['playline0'])])
        for secret in ('1a2b3c4d', ACCOUNT.hex(), 'secret-name', 'Chapter 1'):
            self.assertNotIn(secret, text + json.dumps(report))


class ExportTest(Files):
    """Saves from Steam, into the player's own PS5 export."""

    def setUp(self):
        super().setUp()
        saves = self.root / 'home' / 'Saved Games' / 'kingdomcome2' / 'saves'
        for name, ids in (('playline0', (7, 8)), ('playline5', (9,))):
            (saves / name).mkdir(parents=True)
            for i in ids:
                (saves / name / f'save{i}.whs').write_bytes(whs(i, pc=True))
        for p in (mock.patch.object(platforms, 'BACKUP_ROOT', self.root / 'backups'),
                  mock.patch.dict('os.environ', {'USERPROFILE': str(self.root / 'home')}),
                  mock.patch.object(core, 'running_processes', lambda: set())):
            p.start()
            self.addCleanup(p.stop)
        self.mine = (under('PPSA21704/sdimg_playline0', folder('PPSA21704', 'playline0', {'save1.whs': whs(1, pc=False)}))
                     | under('PPSA21704/sdimg_playline1', folder('PPSA21704', 'playline1', {'save2.whs': whs(2, pc=False)}))
                     | under('PPSA21704/sdimg_profiles', folder('PPSA21704', 'profiles', {'attributes.xml': b'<a/>'})))

    def run_cli(self, *argv) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main(['export', 'kcd2', '--from', 'steam', *map(str, argv)])
        return code, out.getvalue(), err.getvalue()

    def test_a_copy_of_what_changes(self):
        path = self.pack(self.mine, 'PPSA21704_dec.zip')
        before = path.read_bytes()
        code, out, _ = self.run_cli('--into', path, '--only', 'playline0', '--json')
        report = json.loads(out)
        self.assertEqual((code, report['written'], report['target']['store']), (0, True, 'ps5'))
        out = Path(report['target']['path'])
        self.assertEqual(out, self.root / 'PPSA21704_dec with PC saves')
        place = 'PPSA21704/sdimg_playline0'
        want = {k: v for k, v in self.mine.items() if k.startswith(place + '/')}       # and no other console save
        want |= under(place, {f'save{i}.whs': whs(i, pc=False) for i in (7, 8)})
        del want[f'{place}/save1.whs']
        self.assertEqual(self.contents(out), want)
        self.assertEqual(report['files'], [f'{place}/save7.whs', f'{place}/save8.whs'])
        self.assertEqual(report['removed'], [f'{place}/save1.whs'])
        self.assertEqual(path.read_bytes(), before)
        self.assertEqual([s['key'] for s in report['saves']], ['playline0'])
        self.assertIn('1 save', report['saves'][0]['replaces'])
        self.assertIn('Not tried in the game yet', report['warnings'][-1])
        # What came out can go in again, and a second time gets its own folder.
        self.assertEqual(set(scan(KCD2, [out]).saves['playline0'].parts), {'save7.whs', 'save8.whs'})
        self.assertEqual(self.run_cli('--into', path, '--only', 'playline0')[0], 0)
        self.assertTrue((self.root / 'PPSA21704_dec with PC saves 2').is_dir())

    def test_from_a_folder_with_a_slot_map(self):
        path = self.put(self.mine)
        out = self.root / 'mine'
        code, text, _ = self.run_cli('--into', path, '--only', 'playline5', '--slot-map', '5:1', '--out', out)
        self.assertEqual(code, 0)
        self.assertEqual((out / 'PPSA21704/sdimg_playline1/save9.whs').read_bytes(), whs(9, pc=False))
        self.assertIn('Garlic SaveMgr', text)
        self.assertEqual(self.contents(path), self.mine)

    def test_a_dry_run_only_tells(self):
        path = self.put(self.mine)
        code, text, _ = self.run_cli('--into', path, '--only', 'playline0', '--dry-run')
        self.assertEqual((code, 'Dry run: nothing written.' in text), (0, True))
        self.assertEqual([p.name for p in self.root.iterdir() if 'PC saves' in p.name], [])

    def test_only_into_a_save_that_the_console_made(self):
        code, _, err = self.run_cli('--into', self.put(self.mine))
        self.assertEqual(code, 2)
        self.assertIn('has no playline5 (it has: playline0, playline1)', err)

    def test_never_into_the_export_or_a_used_folder(self):
        path = self.put(self.mine)
        for out, why in ((path / 'new', 'outside your export'), (self.root / 'home', 'already something')):
            code, _, err = self.run_cli('--into', path, '--only', 'playline0', '--out', out)
            self.assertEqual((code, why in err), (2, True), err)
        self.assertEqual(self.contents(path), self.mine)

    def test_room(self):
        # The console's own files take three blocks: param.sfo, the icon and one save.
        for blocks, kept in ((4, 2), (3, 1)):
            files = under('a', folder('PPSA21704', 'playline0', {'save1.whs': whs(1, pc=False)}, blocks=blocks))
            code, out, _ = self.run_cli('--into', self.pack(files), '--only', 'playline0', '--dry-run', '--json')
            report = json.loads(out)
            self.assertEqual((code, len(report['files'])), (0, kept))
            self.assertEqual(any('room for the newest 1 of its 2' in w for w in report['warnings']), kept == 1)
        steam = self.root / 'home' / 'Saved Games' / 'kingdomcome2' / 'saves' / 'playline0' / 'save8.whs'
        steam.write_bytes(whs(8, pc=True, size=BLOCK))
        code, _, err = self.run_cli('--into', self.pack(files), '--only', 'playline0')
        self.assertEqual(code, 2)
        self.assertIn('needs 0.1 MB more', err)
        # Garlic writes a made-up size when it doesn't know the real one. This one can't be true.
        files = under('a', folder('PPSA21704', 'playline0', {'save1.whs': whs(1, pc=False)}, blocks=2))
        self.assertEqual(self.run_cli('--into', self.pack(files), '--only', 'playline0')[0], 0)

    def test_a_console_that_is_behind(self):
        old = under('a', folder('PPSA21704', 'playline0', {'save1.whs': whs(1, pc=False, build='1.2.4-1')}))
        _, out, _ = self.run_cli('--into', self.pack(old), '--only', 'playline0', '--dry-run', '--json')
        self.assertIn('newer version of the game', json.loads(out)['warnings'][0])

    def test_loose_files_as_before(self):
        out = self.root / 'loose'
        code, text, _ = self.run_cli('--out', out)
        self.assertEqual(code, 0)
        self.assertEqual(sorted(self.contents(out)), ['playline0/save7.whs', 'playline0/save8.whs', 'playline5/save9.whs'])
        self.assertIn('Exported 2 save(s)', text)
        self.assertIn('say where to', self.run_cli()[2])

    def test_and_back_to_steam(self):
        path = self.pack(self.mine)
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(cli.main(['import', 'kcd2', str(path), '--to', 'steam']), 0)
        saves = self.root / 'home' / 'Saved Games' / 'kingdomcome2' / 'saves'
        self.assertEqual((saves / 'playline1' / 'save2.whs').read_bytes(), whs(2, pc=True))


class PlatformsTest(unittest.TestCase):
    def test_which_consoles(self):
        self.assertEqual(consoles.platforms_of(get_game('witcher3')), ['ps4', 'ps5'])
        self.assertEqual(consoles.platforms_of(KCD2), ['ps5'])
        self.assertEqual(consoles.platforms_of(get_game('cuphead')), [])

    def test_a_title_id_belongs_to_one_game(self):
        from savebridge.games import GAMES
        every = [t for g in GAMES.values() for t in g.playstation]
        self.assertEqual(len(every), len(set(every)))
        self.assertTrue(all(consoles.TITLE_ID.fullmatch(t) for t in every))


if __name__ == '__main__':
    unittest.main()
