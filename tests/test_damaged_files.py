"""Files come from strangers, and some are damaged. Every game has to say so, and never fail in another way."""
import io
import random
import tempfile
import unittest
import zipfile
from contextlib import redirect_stderr, suppress
from functools import partial
from pathlib import Path
from unittest import mock

from savebridge import cli, core
from savebridge.diagnostics import inspect_saves
from savebridge.games import GAMES, Game, Save, SaveError
from savebridge.package import NOBODY
from savebridge.platforms import long_path
from tests.samples import SAMPLES

TRIES = 60   # with each game. It has to be the same files every time, so the random numbers are too.


def files_of(game: Game, save: Save) -> list[dict[str, bytes]]:
    """The save as on Steam, and as in the Xbox app. Left out is what can only be written next to
    the player's own saves, and the Xbox form of games that have the same files in both."""
    stores = []
    with tempfile.TemporaryDirectory(prefix='savebridge-') as tmp, suppress(SaveError):
        root = long_path(Path(tmp, str(NOBODY.steamid64), 'remote', 'win64_save'))
        root.mkdir(parents=True)
        game.write_files('steam', root, save)
        stores.append({str(p): p.read_bytes() for p in root.rglob('*') if p.is_file()})
    with suppress(SaveError, NotImplementedError):
        stores.append({f'store/{container}/{blob}': data
                       for container, blobs in game.encode_xbox_all(save, []).items() for blob, data in blobs.items()})
    return stores


def damaged(data: bytes, rnd: random.Random) -> bytes:
    """The file with something changed, missing, added or cut off, mostly near its start."""
    at = rnd.randrange(min(len(data), 300) if rnd.random() < .7 else len(data))
    size = rnd.choice((1, 2, 4, 100))
    return data[:at] + rnd.choice((rnd.randbytes(size) + data[at + size:], data[at + size:],
                                   rnd.randbytes(size) + data[at:], b'\xff' * 4 + data[at + 4:], b''))


class DamagedFilesTest(unittest.TestCase):
    def test_every_game_says_so(self):
        for id, samples in SAMPLES.items():
            game, rnd = GAMES[id].readonly(), random.Random(id)
            stores = [files for s in samples() for files in files_of(game, game.rebind(s, NOBODY))]
            for n in range(TRIES):
                files = dict(rnd.choice(stores))
                victim = rnd.choice(sorted(files))
                files[victim] = damaged(files[victim], rnd)
                found = [(name.rpartition('/')[0], name, data) for name, data in files.items()]
                with self.subTest(id, n=n), mock.patch.object(core, '_iter_files', lambda paths: found):
                    try:
                        saves = core.scan(game, []).saves.values()
                    except SaveError:
                        continue
                    for s in saves:
                        self.assertTrue(game.summary(s))

    def test_a_damaged_save_does_not_hide_the_others(self):
        game = GAMES['kcd2']
        save = SAMPLES['kcd2']()[0]
        broken = Save('playline1', {'manual1.whs': save.parts['manual1.whs'].replace(b'UIDescription', b'UI-escription')})
        self.assertEqual([game.summary(s)[:7] for s in (save, broken)], ['2 saves', 'damaged'])


class DamagedZipTest(unittest.TestCase):
    def test_what_is_wrong_with_a_zip(self):
        packed = io.BytesIO()
        with zipfile.ZipFile(packed, 'w', zipfile.ZIP_DEFLATED) as z:
            z.writestr('saves/slot.sav', bytes(range(256)) * 40)
        good = packed.getvalue()
        listing = good.index(b'PK\1\2')   # at the end, with the flags of each file again
        password = bytearray(good)
        password[6] |= 1
        password[listing + 8] |= 1
        files = {
            'a stopped download': (good[:len(good) // 2], 'is damaged or not complete'),
            'no longer a file where one was': (bytes(4) + good[4:], 'is damaged or not complete'),
            'other bytes in the middle': (good[:90] + bytes(30) + good[120:], 'is damaged or not complete'),
            'a wrong position': (good[:-6] + b'\xff\xff\xff\x7f' + good[-2:], 'is damaged or not complete'),
            'a password': (bytes(password), 'has to be unzipped first'),
        }
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, 'download.zip')
            for what, (data, why) in files.items():
                path.write_bytes(data)
                for read in (partial(core.scan, GAMES['cuphead']), inspect_saves):
                    with self.subTest(what), self.assertRaisesRegex(SaveError, f'^download.zip {why}'):
                        read([path])


class NoAccessTest(unittest.TestCase):
    def test_a_file_that_windows_does_not_open(self):
        hint = 'Another program may be using it, or Windows protects the folder.'
        for error, said in (
            (PermissionError(13, 'Permission denied', '\\\\?\\C:\\Saves\\1.sav'), f'C:\\Saves\\1.sav: Permission denied. {hint}'),
            (OSError(28, 'No space left on device', 'C:\\Saves\\1.sav'), 'C:\\Saves\\1.sav: No space left on device'),
            (OSError('no file'), 'no file'),
        ):
            out = io.StringIO()
            with self.subTest(said), mock.patch.object(cli, 'cmd_games', side_effect=error), redirect_stderr(out):
                self.assertEqual(cli.main(['games']), 2)
                self.assertEqual(out.getvalue(), f'error: {said}\n')


if __name__ == '__main__':
    unittest.main()
