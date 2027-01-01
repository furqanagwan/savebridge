import hashlib
import struct
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from savebridge import cli, core, platforms
from savebridge.games import SaveError, get_game
from savebridge.games import bioshock_infinite as bi
from savebridge.platforms import STEAM_ID64_BASE, SteamAccount
from savebridge.wgs import WgsStore
from tests.helpers import empty_wgs

GAME = get_game('infinite')
MINE = 'CJEGCHR1410084000.bkm'  # CHU_Top, 2026-12-31 11:58:36, counter 136
CLINIC = 'Clinic_Suchongs-3_2_17_2023_13_39_35'
STORE = 'DEPT_STOREA_Arrived-2_2_15_2023_22_51_52'


def xbox_save(filler: bytes = b'x' * 40) -> bytes:
    """A minimal save in the Xbox layout: head, level name, body, table, footer."""
    level = b'Master_P\0'
    start = 24 + len(level)
    return (struct.pack('<IIIIII', bi.XBOX_MAGIC, 0x6A, 0xA13580C2, 1, start + len(filler), len(level))
            + level + filler + struct.pack('<II', 0, 0) + bi.FOOTER)


def steam_save(filler: bytes = b'x' * 40) -> bytes:
    """The same save as Steam writes it, built independently of the converter."""
    body = bytearray(xbox_save(filler))
    struct.pack_into('<I', body, 0, bi.STEAM_MAGIC)
    struct.pack_into('<I', body, 16, struct.unpack_from('<I', body, 16)[0] + 16)
    return hashlib.md5(body).digest() + bytes(body)


class FormatTest(unittest.TestCase):
    def test_heads(self):
        self.assertEqual(bi.from_steam(steam_save()), xbox_save())
        self.assertEqual(bi.to_steam(xbox_save()), steam_save())

    def test_damaged_saves_are_refused(self):
        good = steam_save()
        for bad in (good[:-1], good[:60] + b'?' + good[61:], b'', xbox_save()):
            with self.assertRaises(SaveError):
                bi.from_steam(bad)
        with self.assertRaises(SaveError):
            bi.check(xbox_save()[:-4])

    def test_xbox_names(self):
        key = 'CHU_Top-0_12_31_2026_11_58_36.bkm'
        self.assertEqual(GAME.xbox_key(MINE), key)
        self.assertEqual(GAME.xbox_container(key, [MINE]), MINE)  # reused
        self.assertEqual(GAME.xbox_container('DEPT_MAIN_Arrived-2_2_15_2023_21_57_51.bkm', []),
                         'V2JUNDR1700210000.bkm')
        self.assertIsNone(GAME.xbox_key('ProfileData'))

    def test_checkpoint_without_a_steam_name(self):
        name = 'DD9GCHR1D100B3000.sav'
        key = GAME.xbox_key(name)
        self.assertEqual(key, 'checkpoint45-0_12_31_2026_10_30_5.sav')
        self.assertEqual(GAME.xbox_container(key, [name]), name)
        self.assertEqual(GAME.default_keys([key]), [])
        with self.assertRaisesRegex(SaveError, "Steam name isn't known"):
            GAME.write_files('steam', Path('unused'), GAME.decode_xbox(name, {'data': xbox_save()}))
        with self.assertRaisesRegex(SaveError, "Xbox number isn't known"):
            GAME.xbox_container('TC_Rooftops-0_2_13_2023_17_0_0.sav', [])

    def test_table_has_no_duplicates(self):
        self.assertEqual(len(bi.NUMBERS), sum(len(v) for v in bi.CHECKPOINTS.values()))

    def test_steam_names_differ_only_in_capitals(self):
        self.assertEqual(bi.steam_key('EMP-0_2_14_2023_18_55_46_221.bkm'),
                         bi.steam_key('Emp-0_2_14_2023_18_55_46_221.bkm'))
        self.assertIsNone(bi.steam_key('profile.bin'))


class EndToEndTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.local = Path(self.tmp.name)
        self.steam = self.local / 'Steam'
        self.steam.mkdir()
        self.wgs = empty_wgs(self.local / 'Packages' / '79ACB67D.BioShockInfinite_x' / 'SystemAppData' / 'wgs')
        self.mine = {MINE: {'data': xbox_save(b'mine' * 10)}, 'ProfileData': {'data': b'profile'}}
        WgsStore(self.wgs).write(self.mine)
        self.account = SteamAccount(STEAM_ID64_BASE + 7)
        for p in (mock.patch.object(platforms, 'LOCALAPPDATA', self.local),
                  mock.patch.object(platforms, 'BACKUP_ROOT', self.local / 'backups'),
                  mock.patch.object(bi, 'steam_install', lambda: self.steam),
                  mock.patch.object(core, 'steam_users', lambda: [self.account]),
                  mock.patch.object(core, 'active_steam_user', lambda: None),
                  mock.patch.object(core, 'running_processes', lambda: set())):
            p.start()
            self.addCleanup(p.stop)
        self.dl = self.local / 'dl' / 'SaveData'
        self.dl.mkdir(parents=True)
        for name in (f'{CLINIC}_450.bkm', f'{STORE}_316.bkm', f'{STORE}_316.sav',
                     'DLCA_Save-1_2_23_2023_2_19_21_582.sav'):
            (self.dl / name).write_bytes(steam_save(name.encode()))
        (self.dl.parent / 'profile.bin').write_bytes(b'theirs')

    def run_cli(self, *argv):
        with mock.patch('sys.stdout'), mock.patch('sys.stderr'):
            return cli.main(list(argv))

    def xbox(self) -> dict[str, dict[str, bytes]]:
        store = WgsStore(self.wgs)
        return {e.name: store.read_blobs(e) for e in store.live_entries()}

    def test_download_is_added_next_to_own_saves(self):
        for _ in range(2):  # a second import changes nothing
            self.assertEqual(self.run_cli('import', 'bioshock-infinite', str(self.dl.parent), '--to', 'xbox'), 0)
            after = self.xbox()
            for name, blobs in self.mine.items():
                self.assertEqual(after.pop(name), blobs)
            keys = {GAME.xbox_key(n): n for n in after}
            self.assertEqual(set(keys), {f'{CLINIC}.bkm', f'{STORE}.bkm', f'{STORE}.sav'})
            self.assertEqual(after[keys[f'{CLINIC}.bkm']], {'data': xbox_save(f'{CLINIC}_450.bkm'.encode())})
            counters = {k: bi.unbase32(n[12:14]) for k, n in keys.items()}
            self.assertEqual(counters[f'{STORE}.bkm'], counters[f'{STORE}.sav'])
            self.assertNotEqual(counters[f'{STORE}.bkm'], counters[f'{CLINIC}.bkm'])
            self.assertLess(max(counters.values()), 136)

    def test_clash_is_imported_only_when_picked(self):
        self.assertEqual(self.run_cli('import', 'bioshock-infinite', str(self.dl), '--to', 'xbox',
                                      '--only', 'DLCA_Save-1_2_23_2023_2_19_21.sav'), 0)
        self.assertIn('DLCA_Save-1_2_23_2023_2_19_21.sav', [GAME.xbox_key(n) for n in self.xbox()])

    def test_xbox_to_steam(self):
        self.assertEqual(self.run_cli('convert', 'bioshock-infinite', 'xbox-to-steam'), 0)
        folder = self.steam / 'userdata' / '7' / '8870' / 'remote' / 'SaveData'
        self.assertEqual({f.name: f.read_bytes() for f in folder.iterdir()},
                         {'CHU_Top-0_12_31_2026_11_58_36_1.bkm': steam_save(b'mine' * 10)})


if __name__ == '__main__':
    unittest.main()
