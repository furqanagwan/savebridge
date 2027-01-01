"""The machine-readable reports (--json) that the app shows before and after a write."""

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from savebridge import cli, core, platforms
from savebridge.games import destroy_all_humans as dah
from savebridge.games import mgs_delta
from savebridge.games.mgs_delta import wrap
from savebridge.platforms import SteamAccount
from tests.helpers import dah_save, empty_wgs, mgs_payload

ME = 76561198000000001
DAY = 24 * 60 * 60 * 10**7
OLD, NEW = 639_000_000_000_000_000, 639_000_000_000_000_000 + DAY


class ReportTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.local = Path(tmp.name)
        empty_wgs(self.local / 'Packages' / 'KonamiDigitalEntertainmen.RG5_168atcksx2mfc' / 'SystemAppData' / 'wgs')
        self.steam = self.local / 'MGSDelta' / 'Saved' / 'SaveGames' / str(ME)
        self.steam.mkdir(parents=True)
        for slot, ticks in ((1, OLD), (2, NEW), (10, NEW)):
            self.steam_save(slot, ticks)
        for p in (mock.patch.object(platforms, 'LOCALAPPDATA', self.local),
                  mock.patch.object(platforms, 'BACKUP_ROOT', self.local / 'backups'),
                  mock.patch.object(mgs_delta, 'LOCALAPPDATA', self.local),
                  mock.patch.object(dah, 'LOCALAPPDATA', self.local),
                  mock.patch.object(core, 'steam_users', lambda: [SteamAccount(ME, 'me')]),
                  mock.patch.object(core, 'active_steam_user', lambda: ME),
                  mock.patch.object(core, 'running_processes', lambda: set())):
            p.start()
            self.addCleanup(p.stop)

    def steam_save(self, slot: int, ticks: int) -> None:
        (self.steam / f'SaveGames{slot}_0.sav').write_bytes(wrap(mgs_payload(slot, ticks), 2))

    def run_cli(self, *argv) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main(list(argv))
        return code, out.getvalue(), err.getvalue()

    def report(self, *argv) -> dict:
        code, out, err = self.run_cli(*argv, '--json')
        self.assertEqual((code, err), (0, ''))
        return json.loads(out)

    def test_a_dry_run_says_what_would_change_and_writes_nothing(self):
        report = self.report('convert', 'mgs-delta', 'steam-to-xbox', '--dry-run')
        self.assertEqual([c['key'] for c in report['saves']], ['slot1', 'slot2', 'slot10'])
        self.assertEqual((report['source']['store'], report['target']['store']), ('steam', 'xbox'))
        self.assertEqual((report['written'], report['backup']), (False, None))
        self.assertEqual(self.report('list', 'mgs-delta')['xbox']['saves'], {})

    def test_a_write_names_its_backup_and_the_next_step(self):
        report = self.report('convert', 'mgs-delta', 'steam-to-xbox', '--only', '1')
        self.assertTrue(report['written'])
        self.assertTrue(Path(report['backup']).is_file())
        self.assertIn('online', ' '.join(report['next']))

    def test_an_old_save_over_a_newer_one_and_the_same_save_are_marked(self):
        self.report('convert', 'mgs-delta', 'steam-to-xbox')
        self.steam_save(2, OLD)
        changes = {c['key']: c for c in self.report('convert', 'mgs-delta', 'steam-to-xbox', '--dry-run')['saves']}
        self.assertEqual({k: c['older'] for k, c in changes.items()}, {'slot1': False, 'slot2': True, 'slot10': False})
        self.assertEqual({k: c['same'] for k, c in changes.items()}, {'slot1': True, 'slot2': False, 'slot10': True})
        self.assertIsNotNone(changes['slot1']['replaces'])
        _, text, _ = self.run_cli('convert', 'mgs-delta', 'steam-to-xbox', '--dry-run')
        self.assertEqual((text.count('which is NEWER'), text.count('the same save is already there')), (1, 2))

    def test_a_listing_has_the_order_and_the_dates(self):
        listing = self.report('list', 'mgs-delta')
        self.assertEqual(listing['order'], ['slot1', 'slot2', 'slot10'])
        self.assertLess(listing['steam']['saves']['slot1']['created'], listing['steam']['saves']['slot2']['created'])

    def test_a_restore_names_what_it_leaves(self):
        self.report('convert', 'mgs-delta', 'steam-to-xbox', '--only', '1')
        self.report('convert', 'mgs-delta', 'steam-to-xbox', '--only', '2')
        report = self.report('restore', 'mgs-delta', '--dry-run')
        self.assertEqual([c['key'] for c in report['saves']], ['slot1'])
        self.assertEqual(report['next'], ['Not in the backup, left as they are: slot2'])

    def test_when_nothing_is_found_the_reasons_are_in_the_error(self):
        newer = self.local / 'DevAutoSave_0.sav'
        newer.write_bytes(dah_save(world='Bay_City'))
        code, out, err = self.run_cli('import', 'dah', str(newer), '--to', 'xbox', '--json')
        self.assertEqual((code, out), (2, ''))
        self.assertIn('No Destroy All Humans! (2020) saves found', err)
        self.assertIn('Destroy All Humans! 2 worlds', err)

    def test_a_shared_folder_has_nothing_to_copy(self):
        (self.local / 'DH' / 'Saved' / 'SaveGames').mkdir(parents=True)
        report = self.report('convert', 'dah', 'steam-to-xbox')
        self.assertEqual((report['saves'], report['written']), ([], False))
        self.assertEqual(report['source']['path'], report['target']['path'])
        self.assertIn('same folder', report['next'][0])


if __name__ == '__main__':
    unittest.main()
