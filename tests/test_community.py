import contextlib
import io
import json
import os
import re
import shutil
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from savebridge import cli, community, core, package, platforms, scan
from savebridge.games import GAMES, Save, SaveError, get_game
from savebridge.wgs import WgsStore
from tests.helpers import empty_wgs
from tests.samples import SAMPLES
from tests.test_scan import program

GAME = get_game('cuphead')
META = {'title': 'All bosses, before King Dice', 'author': 'tester', 'platform': 'steam',
        'game_version': '1.3.4', 'description': 'Every level done\nexcept the casino.'}


def slot(coins: int) -> bytes:
    return json.dumps({'levelDataManager': {'levelObjects': [{'completed': True}] * 30},
                       'coinManager': {'coins': [{}] * coins}}).encode()


def saves(*parts: bytes) -> list[Save]:
    return [Save(f'cuphead_player_data_v1_slot_{i}', {'Data': p}) for i, p in enumerate(parts)]


class PackageTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / 'a save'

    def shared(self, *args, **meta) -> dict:
        manifest, files = package.build(*(args or (GAME, saves(slot(40)))), {**META, **meta})
        package.write(self.folder, manifest, files)
        return manifest

    def test_round_trip(self):
        m = self.shared()
        self.assertEqual((m['game'], m['platform'], m['saves'][0]['summary'], m['description']),
                         ('cuphead', 'steam', '30/30 levels, 40 coins', 'Every level done except the casino.'))
        # Names and endings show what a file is, without any tool.
        self.assertEqual((self.folder / 'files/cuphead_player_data_v1_slot_0/Data.json').read_bytes(), slot(40))
        self.assertTrue(package.is_package(self.folder))
        self.assertEqual(package.saves_of(GAME, self.folder)[1].saves['cuphead_player_data_v1_slot_0'].parts,
                         {'Data': slot(40)})
        with self.assertRaisesRegex(SaveError, 'not witcher3'):
            package.saves_of(get_game('witcher3'), self.folder)

    def test_a_zip_of_the_folder_works_too(self):
        self.shared()
        for name, root in (('only its files', [self.folder]), ('the folder', [self.folder.parent, self.folder.name])):
            z = Path(shutil.make_archive(str(self.folder.parent / name), 'zip', *root))
            with self.subTest(name):
                self.assertTrue(package.is_package(z))
                self.assertEqual(len(package.saves_of(GAME, z)[1].saves), 1)

    def test_changes_are_noticed(self):
        self.shared()
        data = self.folder / 'files/cuphead_player_data_v1_slot_0/Data.json'
        data.write_bytes(slot(41))
        with self.assertRaisesRegex(SaveError, 'not the file that save.json describes'):
            package.read(self.folder)
        data.write_bytes(slot(40))
        (self.folder / 'readme.txt').write_text('hi')
        with self.assertRaisesRegex(SaveError, 'files that save.json does not list'):
            package.read(self.folder)

    def test_every_game_knows_its_own_saves_from_others(self):
        self.assertEqual(SAMPLES.keys(), GAMES.keys())
        for name, make in SAMPLES.items():
            game = GAMES[name]
            for s in make():
                with self.subTest(game=name, save=s.key):
                    self.assertTrue(package.belongs(game, s))
                    self.assertFalse(package.belongs(game, Save(s.key, {**s.parts, 'start.bat': b'@echo off'})))
                    self.assertFalse(package.belongs(GAMES['witcher3' if name == 'cuphead' else 'cuphead'], s))
                    # Onimusha encrypts what it writes, so there is no telling from its content.
                    self.assertEqual(package.belongs(game, Save(s.key, {p: b'no save' for p in s.parts})),
                                     name == 'onimusha')

    def test_names_cannot_lead_to_another_folder(self):
        for bad in ('../x', '..\\..\\Startup\\x', 'C:x', '/x', '.x', 'x.', 'x ', 'a\0b', ''):
            for s in (Save(bad, {'Data': b'x'}), Save('slot1', {bad: b'x'})):
                with self.subTest(bad), self.assertRaises(SaveError):
                    package.build(GAMES['witcher3'], [s], META)

    def test_file_names_are_plain_and_differ(self):
        both = [('Größe/1', {}), ('a', {'Permanent save.whs': b'x', 'permanent_save.whs': b'x', 'p': b'\x89PNG\r\n\x1a\n'}),
                ('A', {'aux': b'{"a": 1}', '...': b'{broken'})]
        self.assertEqual([list(paths.values()) for paths in package.layout(both)], [
            [], ['files/a/Permanent_save.whs.bin', 'files/a/permanent_save.whs-2.bin', 'files/a/p.png'],
            ['files/A-2/_aux.json', 'files/A-2/save.bin']])

    def test_what_save_json_may_say(self):
        good, files = package.build(GAME, saves(slot(1)), META)
        self.assertEqual(package.problems(good, files), [])
        for change, why in (({'author': ''}, 'author must be 1 to 60'), ({'platform': 'dreamcast'}, 'platform must be one of'),
                            ({'title': 'See www.example.com'}, 'web address'), ({'title': 'a\u202eb'}, 'not allowed'),
                            ({'title': 'ends here\n'}, 'not allowed'), ({'title': 7}, 'type string'),
                            ({'version': 1}, 'version must be 2'), ({'more': 1}, 'unknown field'), ({'saves': []}, '1 to 100'),
                            ({'saves': good['saves'] * 2}, 'listed twice')):
            with self.subTest(change):
                self.assertRegex('; '.join(package.problems({**good, **change}, files)), why)
        self.assertEqual(package.problems([]), ['save.json must be of type object'])
        file = good['saves'][0]['files'][0]
        for change, why in (({'path': 'files/../../x'}, 'not allowed'), ({'path': 'files/a/b.exe'}, 'is missing'),
                            ({'size': True}, 'type integer'), ({'size': -1}, 'between'), ({'sha256': 'x'}, 'not allowed')):
            with self.subTest(change):
                bad = json.loads(json.dumps(good))
                bad['saves'][0]['files'] = [{**file, **change}]
                self.assertRegex('; '.join(package.problems(bad, files)), why)

    def test_an_earlier_version_says_so(self):
        self.folder.mkdir()
        (self.folder / 'save.json').write_text('{"format": "savebridge-save", "version": 1}')
        self.assertTrue(package.is_package(self.folder))
        with self.assertRaisesRegex(SaveError, 'another version of Savebridge'):
            package.read(self.folder)


class LibraryTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.lib = Path(self.tmp.name) / 'saves'
        self.lib.mkdir()
        for p in (mock.patch.object(community, 'local_ids', lambda: {'your SteamID': [b'76561190000000001']}),
                  mock.patch.object(scan, 'ask_this_pc', lambda files: [])):
            p.start()
            self.addCleanup(p.stop)

    def submit(self, *data: bytes) -> Path:
        return community.submit(GAME, saves(*(data or (slot(40),))), META, self.lib)

    def report(self, folder: Path) -> community.Report:
        return community.check_folder(self.lib, folder)

    def run_cli(self, *argv) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), mock.patch('sys.stderr'):
            return cli.main([*argv, '--library', str(self.lib)]), out.getvalue()

    def test_submit_check_index(self):
        folder = self.submit()
        save_id = 'cuphead/steam/all-bosses-before-king-dice-tester'
        self.assertEqual(folder.relative_to(self.lib).as_posix(), save_id)
        self.assertEqual(community.check(self.lib), {save_id: community.Report()})
        [entry] = community.build_index(self.lib)
        self.assertEqual((entry['game_name'], entry['author'], entry['game_version'], entry['size']),
                         ('Cuphead', 'tester', '1.3.4', len(slot(40))))
        with self.assertRaisesRegex(SaveError, 'already exists'):
            self.submit()

    def test_every_game_can_be_shared(self):
        for name, make in SAMPLES.items():
            with self.subTest(name):
                folder = community.submit(GAMES[name], make(), META, self.lib)
                self.assertEqual((self.report(folder).malware, self.report(folder).problems), ([], []))

    def test_personal_data_is_refused(self):
        for data, why in ((b'{"levelDataManager": 1, "owner": "76561190000000001"}', 'your SteamID'),
                          (b'{"levelDataManager": 1, "by": "someone@example.com"}', 'email'),
                          (b'{"levelDataManager": 1, "p": "D:/Users/alice/x"}', 'user folder')):
            with self.subTest(why), self.assertRaisesRegex(SaveError, why):
                self.submit(data)
        self.assertEqual(list(self.lib.iterdir()), [])

    def test_binary_steamid_shape_only_notes(self):
        folder = community.submit(get_game('ghosts'), [Save('campaign', {
            'savegame.svg': SAMPLES['ghosts']()[0].parts['savegame.svg'] + b'\x00\x5c\x03\x96\x01\x00\x10\x01'})], META, self.lib)
        report = self.report(folder)
        self.assertEqual((report.problems, len(report.notes)), ([], 1))

    def test_malware_is_refused(self):
        bad = slot(1) + b' ' * 9 + program()
        with self.assertRaisesRegex(SaveError, 'can be malware:\n  files/cuphead_player_data_v1_slot_0/Data.bin: contains a hidden'):
            self.submit(bad)
        self.assertEqual(list(self.lib.iterdir()), [])
        # Someone who packages it by hand gets no further, whatever save.json says.
        folder = self.submit()
        (folder / 'files' / 'extra.bin').write_bytes(program())
        self.assertEqual(self.report(folder).malware, ['files/extra.bin: contains a Windows program'])
        code, out = self.run_cli('community', 'check')
        self.assertEqual((code, 'MALWARE  cuphead/steam/' in out), (3, True))

    def test_what_the_antivirus_finds(self):
        folder = self.submit()
        save_id = folder.relative_to(self.lib).as_posix()
        file = next(p for p in folder.rglob('Data.json'))
        with mock.patch.object(scan, 'folder', lambda path: {file: 'Trojan:Win32/Test'}):
            for only in (None, [save_id]):
                self.assertEqual(community.check(self.lib, only, antivirus=True)[save_id].malware,
                                 ['files/cuphead_player_data_v1_slot_0/Data.json: Trojan:Win32/Test'])
        # Without an antivirus there is no answer, rather than a good one.
        with mock.patch.object(scan, 'folder', side_effect=OSError('no antivirus')), self.assertRaisesRegex(SaveError, 'no antivirus'):
            community.check(self.lib, antivirus=True)

    def test_check_catches_what_is_out_of_place(self):
        folder = self.submit()
        moved = self.lib / 'cuphead' / 'ps5' / folder.name
        moved.parent.mkdir()
        shutil.move(folder, moved)
        self.assertEqual(self.report(moved).problems, ['it has to be in saves/cuphead/steam/<name>/'])
        odd = moved.with_name('All bosses')
        shutil.move(moved, odd)
        self.assertIn('the name of its folder can only have a-z, 0-9 and -', self.report(odd).problems)
        (self.lib / 'cuphead' / 'run me.exe').write_bytes(b'x')
        self.assertEqual(community.check(self.lib)['cuphead/run me.exe'].problems, ['this file does not belong to any save'])
        # Right in form, but nothing the game would read.
        manifest, files = package.build(GAME, saves(b'hello'), META)
        package.write(folder, manifest, files)
        self.assertEqual(self.report(folder).problems, ['cuphead_player_data_v1_slot_0 does not look like a save of Cuphead'])

    def test_a_pull_request(self):
        folder = self.submit()
        save_id = folder.relative_to(self.lib).as_posix()
        other = community.submit(GAME, saves(slot(2)), {**META, 'title': 'Not part of it'}, self.lib)
        (other / 'save.json').write_text('broken')
        changed, report = self.lib.parent / 'changed.txt', self.lib.parent / 'report.md'
        args = ('community', 'check', '--changed', str(changed), '--report', str(report))
        changed.write_text(f'saves/{save_id}/save.json\nsaves/{save_id}/files/x/Data.json\n')
        self.assertEqual(self.run_cli(*args)[0], 0)
        self.assertEqual(report.read_text(), f'**{save_id}**: looks good\n')
        # A save can't bring its own rules along.
        changed.write_text(f'saves/{save_id}/save.json\nsavebridge/scan.py\n.github/workflows/@me`x`.yml\nsaves/index.json\n')
        self.assertEqual(self.run_cli(*args)[0], 1)
        self.assertIn('- .github/workflows/?me?x?.yml is not part of a save', report.read_text())
        # Savebridge's own changes are not its business, but what lies between the saves is.
        changed.write_text('savebridge/scan.py\nsaves/README.md\nsaves/index.json\n')
        self.assertEqual((self.run_cli(*args)[0], report.read_text()), (0, ''))
        changed.write_text('savebridge/scan.py\nsaves/setup.exe\n')
        self.assertEqual(self.run_cli(*args)[0], 1)
        # Git's way to point to another repository leaves an empty folder.
        (folder / 'files' / 'elsewhere').mkdir()
        changed.write_text(f'saves/{save_id}/files/elsewhere\n')
        self.assertEqual(self.run_cli(*args)[0], 1)
        changed.write_text('saves/cuphead/steam/gone/save.json\n')
        self.assertEqual(self.run_cli(*args)[0], 0)
        self.assertIn('this removes the save', report.read_text())

    def test_get_from_a_local_clone(self):
        save_id = self.submit(slot(3)).relative_to(self.lib).as_posix()
        to = self.lib.parent / 'dl'
        out = community.download(save_id, to, self.lib)
        self.assertEqual(package.saves_of(GAME, out)[1].saves['cuphead_player_data_v1_slot_0'].parts['Data'], slot(3))
        self.assertEqual(community.download(save_id, to, self.lib), out)   # again, over the earlier copy
        with self.assertRaises(SaveError):
            community.download('../../etc', to, self.lib)
        shutil.rmtree(out)
        out.mkdir()
        (out / 'mine.txt').write_text('keep')
        with self.assertRaisesRegex(SaveError, 'other files'):
            community.download(save_id, to, self.lib)

    def test_nothing_wrong_reaches_the_disk(self):
        folder = self.submit()
        save_id, to = folder.relative_to(self.lib).as_posix(), self.lib.parent / 'dl'

        def get(url: str, most: int = 0) -> bytes:
            return (self.lib / url.removeprefix(community.RAW)).read_bytes()
        with mock.patch.object(community, '_get', get):
            with mock.patch.object(scan, 'ask_this_pc', lambda files: list(files)), \
                    self.assertRaisesRegex(SaveError, 'can be malware'):
                community.download(save_id, to)
            next(folder.rglob('Data.json')).write_bytes(slot(4))
            with self.assertRaisesRegex(SaveError, 'did not arrive as it should'):
                community.download(save_id, to)
        self.assertFalse(to.exists())

    def test_the_generated_files_are_current(self):
        """After adding a game or a field, run: python -m savebridge community index"""
        library = community.repo_library()
        for name, now in (('games.json', community.games()), ('save.schema.json', package.SCHEMA)):
            with self.subTest(name):
                self.assertEqual(json.loads((library / name).read_text(encoding='utf-8')), json.loads(json.dumps(now)))


    def test_the_guide_for_tools_is_right(self):
        guide = (community.repo_library() / 'FORMAT.md').read_text(encoding='utf-8')
        [example] = re.findall(r'^```json\n(.+?)^```', guide, re.S | re.M)
        example = json.loads(example)
        self.assertEqual(package.problems(example), [])
        community.submit(GAMES[example['game']], SAMPLES[example['game']](), example, self.lib)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(self.lib.parent)
        scripts, out = re.findall(r'^```python\n(.+?)^```', guide, re.S | re.M), io.StringIO()
        with contextlib.redirect_stdout(out):
            for script in scripts:
                exec(script, {})  # noqa: S102 - our own documentation
        self.assertEqual(len(scripts), 2)
        self.assertIn('ManualSave3 Data 122 bytes', out.getvalue())
        self.assertTrue(list(Path('for-steam').rglob('ManualSave3*')))


class ImportTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.local = Path(self.tmp.name)
        self.wgs = empty_wgs(self.local / 'Packages' / 'StudioMDHR.20872A364DAA1_x' / 'SystemAppData' / 'wgs')
        WgsStore(self.wgs).write({'GameSaveContainer': {'cuphead_player_data_v1_slot_0': slot(0)}})
        for p in (mock.patch.object(platforms, 'LOCALAPPDATA', self.local),
                  mock.patch.object(platforms, 'BACKUP_ROOT', self.local / 'backups'),
                  mock.patch.object(core, 'running_processes', lambda: set())):
            p.start()
            self.addCleanup(p.stop)

    def run_import(self, path: Path) -> bytes:
        err = io.StringIO()
        with mock.patch('sys.stdout'), contextlib.redirect_stderr(err):
            self.code = cli.main(['import', 'cuphead', str(path), '--to', 'xbox'])
        self.said = err.getvalue()
        store = WgsStore(self.wgs)
        return store.read_blobs(store.live_entries()[0])['cuphead_player_data_v1_slot_0']

    def test_a_shared_save_imports_like_any_other(self):
        manifest, files = package.build(GAME, saves(slot(55)), META)
        package.write(self.local / 'shared', manifest, files)
        self.assertEqual((self.run_import(self.local / 'shared'), self.code), (slot(55), 0))

    def test_malware_from_anywhere_is_not_written(self):
        file = self.local / 'cuphead_player_data_v1_slot_0.sav'
        file.write_bytes(slot(9))
        with mock.patch.object(scan, 'ask_this_pc', lambda files: list(files)):
            self.assertEqual(self.run_import(file), slot(0))
        self.assertNotEqual(self.code, 0)
        self.assertIn('can be malware', self.said)
        with zipfile.ZipFile(self.local / 'dl.zip', 'w') as z:
            z.writestr('a/cuphead_player_data_v1_slot_0.sav', slot(9))
        self.assertEqual(self.run_import(self.local / 'dl.zip'), slot(9))


if __name__ == '__main__':
    unittest.main()
