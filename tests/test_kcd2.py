import hashlib
import struct
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from savebridge import cli, core, platforms
from savebridge.games import SaveError, get_game
from savebridge.wgs import WgsStore
from tests.helpers import empty_wgs, on_console

GAME = get_game('kcd2')


def whs(save_id: int, kind: str = 'ManualSave', hours: float = 1.0) -> bytes:
    desc = (f'<C_SaveGameDescription FormatVersion="0" SaveType="{kind}" SaveId="{save_id}" '
            f'SaveTime="{1740000000 + save_id}" LevelName="kutnohorsko" PlayerId="0" '
            f'UIDescription="2|{save_id}|@q||loc|0|date|{hours}|" BuildInfo="1.1.1-11377" '
            f'GameReleaseVersion="10101" GameMode="normal">\n</C_SaveGameDescription>\n').encode()
    return b'\xff\xff\xff\xff' + struct.pack('<I', len(desc)) + desc + b'\x78\x9c' + bytes([save_id % 256]) * 64


class FormatTest(unittest.TestCase):
    def test_identify_takes_playline_from_folder(self):
        s = GAME.identify(whs(5), 'dl/playline0_saves-779-1-9-6/save005.whs')
        self.assertEqual((s.key, list(s.parts)), ('playline0', ['save005.whs']))
        self.assertEqual(GAME.identify(whs(5), 'x/saves/playline3/exit.whs').key, 'playline3')
        self.assertIsNone(GAME.identify(whs(5), 'dl/readme.txt'))
        with self.assertRaises(SaveError):
            GAME.identify(b'GVAS', 'dl/save.whs')

    def test_pick_newest(self):
        s = GAME.collect([GAME.identify(whs(i), f'dl/playline0/save{i:03}.whs') for i in (3, 9, 7)]).saves['playline0']
        self.assertEqual(list(GAME.pick_files(s, 'newest').parts), ['save009.whs'])
        self.assertEqual(list(GAME.pick_files(s, 'newest:2').parts), ['save009.whs', 'save007.whs'])
        self.assertEqual(list(GAME.pick_files(s, 'save003.whs').parts), ['save003.whs'])
        with self.assertRaises(SaveError):
            GAME.pick_files(s, 'missing.whs')


class PlayStationTest(unittest.TestCase):
    def both(self, save_id: int, size: int = 64) -> tuple[bytes, bytes]:
        """The same save as PC and as PS5 write it."""
        body = whs(save_id) + bytes(size) + b'0XBP'
        return body + hashlib.md5(body + bytes(60)).digest() + bytes(44), body + bytes(44)

    def test_only_the_end_of_a_file_differs(self):
        pc, ps5 = self.both(5)
        console = on_console('PPSA21704', 'playline2', {'save005.whs': ps5, 'thumbs.bin': b'x'})
        [save] = GAME.decode_console(console)
        self.assertEqual((save.key, save.parts), ('playline2', {'save005.whs': pc}))
        self.assertEqual(GAME.encode_console(save, console), {'save005.whs': ps5})
        newer, theirs = self.both(6)
        self.assertEqual(GAME.encode_console(GAME._save('playline2', {'exit.whs': newer}, ''), console),
                         {'exit.whs': theirs, 'save005.whs': None})     # replaced as a whole
        self.assertEqual(GAME.made_with(save), (1, 1, 1))
        # Also when someone hands over the loose file.
        self.assertEqual(GAME.identify(ps5, 'dl/playline2/save005.whs').parts, {'save005.whs': pc})
        self.assertEqual(GAME.identify(pc, 'dl/playline2/save005.whs').parts, {'save005.whs': pc})

    def test_settings_are_left_alone(self):
        self.assertEqual(GAME.decode_console(on_console('PPSA21704', 'profiles', {'a.whs': self.both(1)[1]})), [])

    def test_the_newest_that_fit(self):
        block = 64 * 1024
        parts = {f'save{i:03}.whs': self.both(i, block)[0] for i in (3, 9, 7)}     # two blocks each
        save = GAME._save('playline0', parts, 'here')
        old = {'save003.whs': self.both(3)[1]}      # one block, which the new saves can have
        for blocks, names in ((5, ['save009.whs', 'save007.whs']), (4, ['save009.whs', 'save007.whs']),
                              (3, ['save009.whs']), (1, ['save009.whs']),
                              (6, ['save009.whs', 'save007.whs', 'save003.whs']), (None, list(parts))):
            console = on_console('PPSA21704', 'playline0', old, room=blocks and blocks * block)
            self.assertEqual(set(GAME.for_console(save, console).parts), set(names), blocks)
            self.assertEqual(bool(console.notes), len(names) < 3, blocks)

    def test_an_unknown_ending_does_not_go_to_a_console(self):
        with self.assertRaisesRegex(SaveError, 'ends in a way'):
            GAME.encode_console(GAME._save('playline0', {'a.whs': whs(1)}, ''), on_console('PPSA21704', 'playline0', {}))


class EndToEndTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.local = Path(self.tmp.name)
        self.wgs = empty_wgs(self.local / 'Packages' / 'DeepSilver.77536C3FE941_x' / 'SystemAppData' / 'wgs')
        WgsStore(self.wgs).write({'saves/playline0': {'exit.whs': whs(20, 'ExitSave')},
                                  'Profiles/me': {'profile.xml': b'<Profile/>'}})
        self.home = self.local / 'home'
        for p in (mock.patch.object(platforms, 'LOCALAPPDATA', self.local),
                  mock.patch.object(platforms, 'BACKUP_ROOT', self.local / 'backups'),
                  mock.patch.dict('os.environ', {'USERPROFILE': str(self.home)}),
                  mock.patch.object(core, 'running_processes', lambda: set())):
            p.start()
            self.addCleanup(p.stop)

    def run_cli(self, *argv):
        with mock.patch('sys.stdout'), mock.patch('sys.stderr'):
            return cli.main(list(argv))

    def xbox(self):
        store = WgsStore(self.wgs)
        return {e.name: (e, store.read_blobs(e)) for e in store.live_entries()}

    def test_newest_save_into_a_new_playline(self):
        d = self.local / 'playline0_saves-779'
        d.mkdir()
        for i in range(1, 6):
            (d / f'save{i:03}.whs').write_bytes(whs(i))
        (d / 'exit.whs').write_bytes(whs(6, 'ExitSave', 58.2))
        rc = self.run_cli('import', 'kcd2', str(d), '--to', 'xbox', '--files', 'newest', '--slot-map', '0:1')
        self.assertEqual(rc, 0)
        after = self.xbox()
        self.assertEqual(after['saves/playline1'][1], {'exit.whs': whs(6, 'ExitSave', 58.2)})
        self.assertEqual((after['saves/playline1'][0].state, after['saves/playline1'][0].reserved), (5, 0))
        self.assertEqual(after['saves/playline0'][1], {'exit.whs': whs(20, 'ExitSave')})
        self.assertEqual(after['Profiles/me'][1], {'profile.xml': b'<Profile/>'})

    def test_xbox_to_steam(self):
        self.assertEqual(self.run_cli('convert', 'kcd2', 'xbox-to-steam'), 0)
        p = self.home / 'Saved Games' / 'kingdomcome2' / 'saves' / 'playline0' / 'exit.whs'
        self.assertEqual(p.read_bytes(), whs(20, 'ExitSave'))

    def test_a_playthrough_on_steam_is_replaced_as_a_whole(self):
        d = self.home / 'Saved Games' / 'kingdomcome2' / 'saves' / 'playline0'
        d.mkdir(parents=True)
        (d / 'save001.whs').write_bytes(whs(1))
        self.assertEqual(self.run_cli('convert', 'kcd2', 'xbox-to-steam'), 0)
        self.assertEqual([p.name for p in d.iterdir()], ['exit.whs'])       # the other one is in the backup
        self.assertEqual(len(list((self.local / 'backups' / 'kcd2').iterdir())), 1)

    def test_files_option_rejected_for_games_without_it(self):
        s = GAME.collect([GAME.identify(whs(1), 'dl/playline0/save001.whs')]).saves['playline0']
        with self.assertRaisesRegex(SaveError, 'does not support --files'):
            get_game('samson').pick_files(s, 'newest')


if __name__ == '__main__':
    unittest.main()
