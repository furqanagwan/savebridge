import os
import struct
import tempfile
import unittest
import zlib
from pathlib import Path
from unittest import mock

from savebridge import cli, community, core, locate, platforms, scan
from savebridge.games import Save, SaveError, get_game
from savebridge.games import bioshock_2 as b2
from savebridge.wgs import WgsStore
from tests.helpers import empty_wgs

GAME = get_game('bs2')
NAME, LABEL = '1_2_2020_3_4_5', 'Ghetto - 1/2/2020 3:04:05'
PC = 'SOMEONESPC'


def head(flags: int, names: int = 0, names_at: int = 64) -> bytes:
    return (struct.pack('<I2H7I', 0x9E2A83C1, 143, 59, flags, names, names_at, 0, 64, 0, 64)
            + bytes(16) + struct.pack('<3I', 1, 0, names))


def level(progress: bytes = b'', pc: str = PC) -> bytes:
    """An unpacked mainSave.bsg with the name of the PC in the first object, like the game's."""
    name = number(len(pc) + 1) + (pc + '\0').encode('utf-16-le')
    objects = b'\2\0\0\0\0' + bytes([0x5D, len(name)]) + name + bytes(5) + progress
    names = b''.join(words(n) + bytes(8) for n in ('None', 'LevelInfo', 'ComputerName'))
    return head(0x740001, 3, 64 + len(objects)) + objects + names


def packed(package: bytes) -> bytes:
    """The same as the game writes it."""
    blocks = [package[i:i + 32768] for i in range(64, len(package), 32768)]
    starts, data = [], b''
    for block in blocks:
        starts.append(64 + 4 + 4 * len(blocks) + len(data))
        stream = zlib.compress(block)
        data += struct.pack('<2I', len(stream), len(block)) + stream
    return package[:8] + struct.pack('<I', 0x760001) + package[12:64] + struct.pack(f'<{len(starts) + 1}I', len(starts), *starts) + data


def number(n: int) -> bytes:
    if n < 64:
        return bytes([n])
    return bytes([n & 63 | 64, n >> 6]) if n < 8192 else bytes([n & 63 | 64, n >> 6 & 127 | 128, n >> 13])


def words(s: str) -> bytes:
    return number(len(s) + 1) + (s + '\0').encode('utf-16-le')


DLC = head(0x400001) + b'which DLC it needs'


def parts(progress: bytes = b'', label: str = LABEL) -> dict[str, bytes]:
    return {'label.bsh': label.encode(), 'DLContentInfo.pkg': DLC, 'mainSave.bsg': packed(level(progress))}


def steam_file(name: str, progress: bytes = b'', label: str = LABEL) -> bytes:
    main = packed(level(progress))
    return (words(name) + words(label) + number(len(DLC)) + DLC + number(1) + words('mainSave.bsg')
            + number(len(main)) + main)


def xbox_files(name: str, progress: bytes = b'', label: str = LABEL) -> dict[str, dict[str, bytes]]:
    main = packed(level(progress))
    return {f'BIO2_SaveGames/{name}.bsh': {'data': label.encode()},
            f'BIO2_SaveGames/{name}/DLContentInfo.pkg': {'data': DLC},
            f'BIO2_SaveGames/{name}/mainSave.bsg': {'data': main}}


class FormatTest(unittest.TestCase):
    def test_numbers(self):
        for n, data in ((0, '00'), (63, '3f'), (64, '4001'), (8191, '7f7f'), (8192, '408001'), (2097152, '40808002')):
            self.assertEqual(b2.compact(n).hex(), data)
            self.assertEqual(b2.Reader(bytes.fromhex(data)).number(), n)

    def test_steam_files(self):
        data = steam_file(NAME, bytes(range(256)) * 300)
        self.assertEqual(b2.from_steam(data), (NAME, parts(bytes(range(256)) * 300)))
        self.assertEqual(b2.to_steam(NAME, parts(bytes(range(256)) * 300)), data)

    def test_compression(self):
        for size in (0, 32768, 100_000):
            package = level(bytes(size))
            self.assertEqual(b2.unpack(packed(package)), package)
            self.assertEqual(b2.unpack(b2.pack(package)), package)
            self.assertEqual(b2.pack(packed(package)), packed(package))  # nothing to do

    def test_damaged_saves_are_refused(self):
        good = steam_file(NAME, b'progress' * 9000)
        for bad in (b'', good[:-1], good + b'x', good[:-9] + bytes([good[-9] ^ 1]) + good[-8:],
                    good.replace(b'\xC1\x83\x2A\x9E', b'\xC1\x83\x2A\x9F'), steam_file(NAME, label='Ghetto - 13/2/2020 3:04:05')):
            with self.subTest(len(bad)):
                found = []
                try:
                    found.append(GAME.identify(bad, f'dl/{NAME}.bsb'))
                except SaveError:
                    continue
                self.assertEqual((GAME.collect(found).saves, len(GAME.collect(found).warnings)), ({}, 1))

    def test_xbox_files_belong_together(self):
        files = xbox_files(NAME)
        found = [GAME.identify(blobs['data'], f'dl/{name}/data') for name, blobs in files.items()]
        r = GAME.collect(found)
        self.assertEqual((r.saves[NAME].parts, GAME.describe(r.saves[NAME])), (parts(), "Pauper's Drop, 2020-01-02 03:04"))
        r = GAME.collect(found[1:])
        self.assertEqual((r.saves, r.warnings), ({}, [f'{NAME}: label.bsh missing']))
        self.assertIsNone(GAME.identify(b'settings', 'dl/Bio2UserSettings.xb1/data'))


def running(size: int, function: str = 'executeActions') -> bytes:
    """An unpacked mainSave.bsg with a call of Scripting.Script.<function> in its only object."""
    call = b'\x0a\1\0\0\0' + b'\x84' + number(700) + struct.pack('<I', size) + words('a text')
    words_in = ('Core', 'Package', 'Scripting', 'Class', 'Script', 'Function', function)
    names = b''.join(words(n) + bytes(8) for n in words_in)
    def item(package, kind, owner, name):
        return b''.join([number(package), bytes(4), number(kind), bytes(4), struct.pack('<i', owner), number(name), bytes(4)])
    imports = item(0, 1, 0, 2) + item(0, 3, -1, 4) + item(0, 1, 0, 0) + item(0, 5, -2, 6)
    at = 64 + len(call)
    return (struct.pack('<I2H7I', 0x9E2A83C1, 143, 59, 0x740001, len(words_in), at, 0, 64, 4, at + len(names))
            + bytes(16) + struct.pack('<3I', 1, 0, len(words_in)) + call + names + imports)


class RunningScriptsTest(unittest.TestCase):
    def test_sizes_for_64_bit(self):
        new = b2.for_64_bit(packed(running(12)))
        self.assertEqual(new, packed(running(16)))
        self.assertEqual(b2.for_64_bit(new), new)
        for other in (packed(running(13)), packed(running(12, 'somethingElse')), packed(level())):
            self.assertEqual(b2.for_64_bit(other), other)

    def test_a_wrong_reference(self):
        package = bytearray(running(12))
        package[28:32] = struct.pack('<I', 9)   # more imports than there are
        with self.assertRaises(SaveError):
            b2.for_64_bit(packed(bytes(package)))

    def test_only_saves_for_xbox_change(self):
        save = Save(NAME, parts() | {'mainSave.bsg': packed(running(12))})
        xbox = GAME.rebind(save, platforms.XboxAccount(1, Path('x')))
        self.assertEqual(xbox.parts, save.parts | {'mainSave.bsg': packed(running(16))})
        self.assertEqual(GAME.rebind(save, platforms.LocalAccount()), save)


class EndToEndTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.local = Path(tmp.name)
        sysapp = self.local / 'Packages' / f'{GAME.xbox_package_prefix}x' / 'SystemAppData'
        self.wgs = empty_wgs(sysapp / 'wgs')
        self.xgs = sysapp / 'xgs' / self.wgs.name
        self.steam = self.local / 'Documents' / 'BioshockHD' / 'Bioshock2' / 'SaveGames'
        # The newest save is not in wgs yet, which happens when Windows didn't get to it.
        self.synced = xbox_files('5_6_2020_7_8_9', b'mine') | {'Bio2UserSettings.xb1': {'data': b'settings'}}
        self.newest = xbox_files('AutoSave', b'newest', 'Minerva_A - 6/7/2020 8:09:10')
        store = WgsStore(self.wgs)
        store.write(self.synced, display_names=False)
        index = store.index()
        for e in index.entries:   # as Windows downloads them from the cloud
            e.etag, e.state, e.reserved = '"1"', 1, 1
        store.index_path.write_bytes(index.build())
        self.play(self.synced | self.newest)
        for p in (mock.patch.object(platforms, 'LOCALAPPDATA', self.local),
                  mock.patch.object(platforms, 'BACKUP_ROOT', self.local / 'backups'),
                  mock.patch.object(b2, 'documents_dir', lambda: self.local / 'Documents'),
                  mock.patch.object(core, 'running_processes', lambda: set()),
                  mock.patch.object(scan, 'ask_this_pc', lambda files: [])):
            p.start()
            self.addCleanup(p.stop)

    def play(self, files: dict[str, dict[str, bytes]]) -> None:
        for name, blobs in files.items():
            (self.xgs / name).mkdir(parents=True, exist_ok=True)
            (self.xgs / name / 'data').write_bytes(blobs['data'])

    def run_cli(self, *argv) -> int:
        with mock.patch('sys.stdout'), mock.patch('sys.stderr'):
            return cli.main(list(argv))

    def stores(self) -> tuple[dict, dict]:
        """What is in wgs, and in the xgs copy."""
        store = WgsStore(self.wgs)
        return ({e.name: store.read_blobs(e) for e in store.live_entries()},
                {p.parent.relative_to(self.xgs).as_posix(): {'data': p.read_bytes()} for p in self.xgs.rglob('data')})

    def mine(self) -> dict[str, Save]:
        return core.resolve(GAME, 'xbox', None, None).read().saves

    def test_saves_are_added_next_to_own_ones(self):
        dl = self.local / 'dl'
        for name, label, folders in ((NAME, LABEL, ('a', 'b/c')), ('AutoSave', 'Eden - 2/3/2020 4:05:06', ('a',)),
                                     ('AutoSave', 'Gulag - 3/4/2020 5:06:07', ('b',))):
            for folder in folders:
                (dl / folder).mkdir(parents=True, exist_ok=True)
                (dl / folder / f'{name}.bsb').write_bytes(steam_file(name, label.encode(), label))
        (dl / 'a' / 'Ach.cache').write_bytes(b'achievements')
        added = {}
        for name, label in ((NAME, LABEL), ('2_3_2020_4_5_6', 'Eden - 2/3/2020 4:05:06'),
                            ('3_4_2020_5_6_7', 'Gulag - 3/4/2020 5:06:07')):
            added |= xbox_files(name, label.encode(), label)
        for _ in range(2):   # a second time changes nothing
            self.assertEqual(self.run_cli('import', 'bs2', str(dl), '--to', 'xbox'), 0)
            wgs, xgs = self.stores()
            self.assertEqual(wgs, self.synced | self.newest | added)
            self.assertEqual(wgs, xgs)
        # The new ones are as Windows writes them, and the others stay as they were.
        self.assertEqual({e.name: (e.state, e.reserved, e.name2) for e in WgsStore(self.wgs).live_entries()},
                         dict.fromkeys(self.synced, (1, 1, '')) | dict.fromkeys(self.newest | added, (5, 0, '')))

    def test_an_autosave_does_not_replace_another(self):
        self.steam.mkdir(parents=True)
        (self.steam / 'AutoSave.bsb').write_bytes(steam_file('AutoSave', b'on Steam'))
        self.assertEqual(self.run_cli('convert', 'bs2', 'xbox-to-steam'), 0)
        self.assertEqual({f.name: f.read_bytes() for f in self.steam.iterdir()}, {
            'AutoSave.bsb': steam_file('AutoSave', b'on Steam'),
            '5_6_2020_7_8_9.bsb': steam_file('5_6_2020_7_8_9', b'mine'),
            '6_7_2020_8_9_10.bsb': steam_file('6_7_2020_8_9_10', b'newest', 'Minerva_A - 6/7/2020 8:09:10')})

    def test_an_old_copy_does_not_replace_what_the_cloud_brought(self):
        main = 'BIO2_SaveGames/5_6_2020_7_8_9/mainSave.bsg'
        self.play({main: xbox_files('5_6_2020_7_8_9', b'older')[main]})
        os.utime(self.xgs / main / 'data', (0, 0))
        core.resolve(GAME, 'xbox', None, None).write([Save(NAME, parts())])
        self.assertEqual(self.stores()[0], self.synced | self.newest | xbox_files(NAME))

    def test_deleted_in_the_game(self):
        for name in xbox_files('5_6_2020_7_8_9'):
            (self.xgs / name / 'data').unlink()
        self.assertEqual(list(self.mine()), ['AutoSave'])

    def test_saves_are_counted_not_containers(self):
        [save] = locate.locate(GAME, {})['xbox']['saves']
        self.assertEqual(save['containers'], 2)

    def test_restore_brings_back_what_was_not_synced(self):
        before = self.mine()
        target = core.resolve(GAME, 'xbox', None, None)
        core.backup_target(target)
        target.write([Save('AutoSave', parts(b'later'))])
        self.assertNotEqual(self.mine(), before)
        self.assertEqual(self.run_cli('restore', 'bs2'), 0)
        self.assertEqual({k: s.parts for k, s in self.mine().items()}, {k: s.parts for k, s in before.items()})

    def test_shared_saves_do_not_name_the_pc(self):
        meta = {'title': 'A save', 'author': 'tester', 'platform': 'steam', 'game_version': '1.0'}
        lib = self.local / 'saves'
        pc = PC.encode('utf-16-le')
        with mock.patch.object(community, 'local_ids', dict):
            folder = community.submit(GAME, [Save('AutoSave', parts(b'x' * 99))], meta, lib)
            main = folder / 'files' / NAME / 'mainSave.bsg.bin'
            self.assertEqual((main.read_bytes(), community.check_folder(lib, folder)),
                             (level(b'x' * 99, 'X' * len(PC)), community.Report()))
            # Packaged by hand, with the name still in there.
            with mock.patch.object(type(GAME), 'for_sharing', lambda self, save: save):
                folder = community.submit(GAME, [Save(NAME, parts())], meta | {'title': 'By hand'}, lib)
        self.assertEqual(community.check_folder(lib, folder).problems, [f'{NAME} is not in the form that Savebridge shares it in'])
        self.assertIn(pc, b2.unpack(parts()['mainSave.bsg']))
        with self.assertRaisesRegex(SaveError, 'name of the PC'):   # in a form that isn't known
            GAME.for_sharing(Save(NAME, parts() | {'mainSave.bsg': level().replace(pc, pc[:-2])}))
        # The game gets it the way it writes its own.
        self.assertEqual(self.run_cli('import', 'bs2', str(main.parents[2]), '--to', 'xbox'), 0)
        self.assertEqual(self.mine()[NAME].parts['mainSave.bsg'], packed(level(b'x' * 99, 'X' * len(PC))))


class PrivacyTest(unittest.TestCase):
    def test_names_of_this_pc(self):
        with mock.patch.dict(os.environ, {'COMPUTERNAME': 'SOME-PC_1', 'USERNAME': ''}), \
                mock.patch.object(platforms, 'steam_users', list), mock.patch.object(platforms, 'xbox_accounts', lambda prefix: []):
            ids = community.local_ids()
        for form in ('SOME-PC_1', 'SOMEPC1'):
            save = Save('a', {'b': b'\1' + form.encode('utf-16-le')})
            self.assertEqual(community.privacy_findings([save], ids), ["a/b: contains your PC's name"])

    def test_text_with_two_bytes_per_letter(self):
        for text, what in (('someone@example.com', 'an email address'), ('76561190000000001', 'a SteamID'),
                           (r'C:\Users\someone', 'a Windows user folder')):
            for data in (text.encode(), text.encode('utf-16-le')):
                self.assertEqual(community.privacy_findings([Save('a', {'b': b'\2' + data + b'\0\0'})]), [f'a/b: contains {what}'])

    def test_data_that_only_looks_like_an_address(self):
        for data in (b'f}f}k3nd8sl2@Qz.tVw=V,', b'(i8ab@9a.b.cQx4'):
            self.assertEqual(community.privacy_findings([Save('a', {'b': data})]), [])


if __name__ == '__main__':
    unittest.main()
