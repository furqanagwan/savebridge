"""Files come from strangers, and some are damaged. Every game has to say so, and never fail in another way."""
import random
import tempfile
import unittest
from contextlib import suppress
from pathlib import Path
from unittest import mock

from savebridge import core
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


if __name__ == '__main__':
    unittest.main()
