import struct
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from savebridge import scan
from tests.samples import SAMPLES


def program() -> bytes:
    """Only the two signatures of a Windows program. There is nothing in it to run."""
    return b'MZ' + bytes(58) + struct.pack('<I', 128) + bytes(64) + b'PE\0\0' + bytes(20)


# A class that known attacks use, as .NET writes it. Put together here, so that no antivirus minds this file.
ATTACK = '.'.join(['System', 'Windows', 'Data', 'ObjectDataProvider'])


class HiddenTest(unittest.TestCase):
    def test_saves_of_every_game_pass(self):
        for game, make in SAMPLES.items():
            for save in make():
                for part, data in save.parts.items():
                    with self.subTest(game=game, part=part):
                        self.assertIsNone(scan.hidden(data))

    def test_files_that_are_no_saves(self):
        for start, kind in scan.KINDS:
            self.assertEqual(scan.hidden(start + b'rest'), kind)

    def test_a_program_inside_a_save(self):
        self.assertEqual(scan.hidden(b'GVAS' + bytes(1001) + program() + b'end'), 'a hidden Windows program')
        # The letters alone are common in ordinary data.
        self.assertIsNone(scan.hidden(b'GVAS' + b'MZ' * 500 + b'PE\0\0'))
        self.assertIsNone(scan.hidden(b'GVAS MZ'))

    def test_names_that_make_a_game_run_something(self):
        for encoding in ('utf-8', 'utf-16-le'):
            self.assertEqual(scan.hidden(b'\0\1\0\0\0' + ATTACK.encode(encoding)), 'code that runs when a game loads it')
        self.assertIsNone(scan.hidden(b'SaveSystem.Data.Slots, System.Collections.Generic.List`1[[System.String]]'))


class AntivirusTest(unittest.TestCase):
    def test_what_this_pc_says(self):
        class Fake:
            def __enter__(self):
                return self

            def __exit__(self, *_):
                pass

            def is_malware(self, name, data):
                if data == b'off':
                    raise OSError('no antivirus answered')
                return data == b'bad'
        with mock.patch.object(scan, 'Amsi', Fake), mock.patch.object(scan.sys, 'platform', 'win32'):
            self.assertEqual(scan.ask_this_pc({'a': b'good', 'b': b'bad'}), ['b'])
            self.assertIsNone(scan.ask_this_pc({'a': b'off'}))
        with mock.patch.object(scan.sys, 'platform', 'linux'):
            self.assertIsNone(scan.ask_this_pc({'a': b'good'}))

    def test_check_names_the_file(self):
        with mock.patch.object(scan, 'ask_this_pc', lambda files: ['slot1']), \
                mock.patch.object(scan.Amsi, 'name', 'the antivirus'):
            self.assertEqual(scan.check({'slot1': b'x', 'slot2': program()}),
                             ['slot2: contains a Windows program', 'slot1: the antivirus says it is malware'])

    def defender(self, code: int, out: str):
        done = subprocess.CompletedProcess([], code, out, '')
        with mock.patch.object(scan.subprocess, 'run', lambda *a, **k: done):
            return scan.defender(Path('saves'))

    def test_microsoft_defender(self):
        self.assertEqual(self.defender(0, 'Scan starting...\nScan finished.\nScanning D:\\a found no threats.\n'), {})
        self.assertEqual(self.defender(2, FOUND), {
            Path('D:/a/saves/x/y/z/files/slot 1/Data.bin'): 'Virus:DOS/EICAR_Test_File',
            Path('D:/a/saves/x/y/z/files/slot 2/Data.bin'): 'Trojan:Win32/Test'})
        # Whatever goes wrong must not look as if nothing was found.
        self.assertIsNone(self.defender(2, 'CmdTool: Failed with hr = 0x800106ba. Check C:\\MpCmdRun.log'))
        with mock.patch.object(scan.subprocess, 'run', side_effect=FileNotFoundError):
            self.assertIsNone(scan.defender(Path('saves')))

    def test_a_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'a').mkdir()
            bad = Path(tmp) / 'a' / 'bad'
            bad.write_bytes(b'bad')
            (Path(tmp) / 'good').write_bytes(b'good')
            with mock.patch.object(scan, 'defender', lambda folder: {bad: 'its name'}):
                self.assertEqual(scan.folder(Path(tmp)), {bad: 'its name'})
            with mock.patch.object(scan, 'defender', lambda folder: None):
                with mock.patch.object(scan, 'ask_this_pc', lambda files: [n for n, d in files.items() if d == b'bad']):
                    self.assertEqual(scan.folder(Path(tmp)), {bad: 'malware'})
                with mock.patch.object(scan, 'ask_this_pc', lambda files: None), self.assertRaises(OSError):
                    scan.folder(Path(tmp))


# What it prints.
FOUND = r"""Scan starting...
Scan finished.
Scanning D:\a\saves found 2 threats.

<===========================LIST OF DETECTED THREATS==========================>
----------------------------- Threat information ------------------------------
Threat                  : Virus:DOS/EICAR_Test_File
Resources               : 1 total
    file                : D:\a\saves\x\y\z\files\slot 1\Data.bin
-------------------------------------------------------------------------------
Threat                  : Trojan:Win32/Test
Resources               : 2 total
    containerfile       : D:\a\saves\x\y\z\files\slot 2\Data.bin
    file                : D:\a\saves\x\y\z\files\slot 2\Data.bin->inside
-------------------------------------------------------------------------------
"""


if __name__ == '__main__':
    unittest.main()
