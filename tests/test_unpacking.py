"""A small file can be made to unpack to gigabytes. Savebridge has to stop long before that."""
import hashlib
import struct
import unittest
import zlib

from savebridge import lz4
from savebridge.games import SaveError, get_game
from savebridge.games import bioshock_2, ff7_remake, kh1525, witcher3
from savebridge.games.base import MAX_UNPACKED, inflate


class InflateTest(unittest.TestCase):
    def test_whole_streams(self):
        for data in (b'', b'save' * 1000):
            self.assertEqual(inflate(zlib.compress(data)), data)

    def test_damaged_streams(self):
        stream = zlib.compress(b'save' * 1000)
        for bad in (b'', stream[:-1], stream[:-4] + bytes(4), b'not a stream'):
            with self.subTest(bad), self.assertRaisesRegex(SaveError, 'damaged'):
                inflate(bad)


class LimitTest(unittest.TestCase):
    def test_games(self):
        size = MAX_UNPACKED + 1
        stream = zlib.compress(bytes(size))
        kh1 = struct.pack('<I12x', len(stream)) + stream
        count = MAX_UNPACKED // bioshock_2.BLOCK + 1
        first = bioshock_2.HEAD + 4 + 4 * count
        files = {
            'FF7 Remake': (ff7_remake.unwrap, b'bilz' + struct.pack('<II8x', len(stream), size) + stream),
            'FF7 Rebirth': (lambda data: get_game('ff7-rebirth').to_raw('ff7rebirth000', data), stream),
            'Kingdom Hearts': (lambda data: kh1525.xbox_unpack(kh1525.TITLES['kh1'], data, 'x'),
                               hashlib.md5(kh1).digest() + kh1),
            'The Witcher 3': (witcher3.body, witcher3.MAGIC + struct.pack('<5I', 1, 28, 1, size, 0) + b'\0'),
            'BioShock 2': (bioshock_2.unpack, (bioshock_2.MAGIC + struct.pack('<I', bioshock_2.COMPRESSED)).ljust(
                bioshock_2.HEAD, b'\0') + struct.pack(f'<{1 + count}I', count, *[first] * count)),
        }
        for name, (read, data) in files.items():
            with self.subTest(name), self.assertRaisesRegex(SaveError, 'far more than a save has'):
                read(data)

    def test_lz4_stops_at_the_size_it_was_told(self):
        block = b'\x1fa' + struct.pack('<H', 1) + b'\xff' * 1000 + b'\0'   # an a, repeated 255,019 times
        self.assertEqual(lz4.decompress_block(block, 255_020), b'a' * 255_020)
        with self.assertRaisesRegex(lz4.Lz4Error, 'more than the expected 255019'):
            lz4.decompress_block(block, 255_019)


if __name__ == '__main__':
    unittest.main()
