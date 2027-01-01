"""A made-up save for every supported game, in the platform-neutral form that plugins read."""

from __future__ import annotations

from savebridge.games import Save
from savebridge.games import bioshock_infinite as bioshock, kh1525 as k1525
from tests import (test_beast_of_reincarnation as beast, test_bioshock_2 as bioshock2, test_bioshock_infinite as infinite,
                   test_black_ops_2 as bo2, test_control_resonant as control, test_crimson_desert as crimson, test_cuphead as cuphead,
                   test_darksiders_genesis as darksiders, test_dawnwalker as dawnwalker, test_dispatch as dispatch,
                   test_ff7_remake as ff7, test_ghosts as ghosts, test_halo_campaign_evolved as halo,
                   test_kcd2 as kcd2, test_kh1525 as kh1525, test_kh3 as kh3, test_mouse_pi as mouse,
                   test_samson as samson, test_silent_hill_2 as sh2, test_witcher3 as witcher3)
from tests.helpers import dah_save, mgs_payload


def one(key: str, **parts: bytes) -> list[Save]:
    return [Save(key, parts)]


def _dawnwalker() -> list[Save]:
    files = dawnwalker.save_files('ManualSave3')
    return one('ManualSave3', Data=files['.sav'], Meta=files['.meta'], SaveIcon=files['.png'])


def _mouse() -> list[Save]:
    return [Save('game', {'save1.rsf': mouse.save(b'a'), 'checkpoint0.rsf': mouse.save(b'b')}),
            Save('profile', {'profile.rsf': mouse.profile('save1', 3)})]


SAMPLES = {
    'beast-of-reincarnation': lambda: one('borSaveDataNormal_0', Data=beast.sav(b'x')),
    'bioshock-2': lambda: [Save(bioshock2.NAME, bioshock2.parts())],
    'bioshock-infinite': lambda: one(bioshock.steam_key(infinite.STORE + '_10.bkm'), data=infinite.xbox_save()),
    'black-ops-2': lambda: [Save('campaign', {'savegame.svg': bo2.svg('angola'), 'savegame.foo': bo2.foo(12345)})],
    'control-resonant': lambda: [Save('slot-0', control.save_point('auto-1', 1790000000))],
    'crimson-desert': lambda: [Save('slot100', crimson.slot(b'a'))],
    'cuphead': lambda: one('cuphead_player_data_v1_slot_0', Data=cuphead.slot(30, 40)),
    'darksiders-genesis': lambda: one('slot1', Data=darksiders.save(5, 3)),
    'dawnwalker': _dawnwalker,
    'destroy-all-humans': lambda: one('DevAutoSave_0', Data=dah_save()),
    'dispatch': lambda: one('SaveSlot0', Data=dispatch.save(dispatch.SAVE, b'x')),
    'ff7-remake': lambda: one('ff7remake003', Data=ff7.raw_save(b'x')),
    'ff7-rebirth': lambda: one('ff7rebirth001', Data=ff7.raw_save(b'x')),
    'ghosts': lambda: [Save('campaign', {'savegame.svg': ghosts.svg('deer_hunt')})],
    'halo-campaign-evolved': lambda: one('CoreSave_0', Data=halo.checkpoint()),
    'kcd2': lambda: [Save('playline0', {'manual1.whs': kcd2.whs(1), 'auto 2.whs': kcd2.whs(2, 'AutoSave')})],
    'kh1525': lambda: one('kh1', Archive=kh1525.archive(k1525.TITLES['kh1'], ['BISLPM-66675KINGDOMSYS'])),
    'kh3': lambda: one('slot1', Data=kh3.plain(12)),
    'mgs-delta': lambda: one('slot1', Data=mgs_payload(1)),
    'mouse-pi': _mouse,
    'onimusha': lambda: one('001Slot', Data=b'my progress' * 10),
    'samson': lambda: one('SaveGame', Data=samson.save_set(3)['SaveGame']),
    'silent-hill-2': lambda: one('SaveGameData_0', Data=sh2.vasb('Hotel')),
    'witcher3': lambda: one(witcher3.THEIRS, sav=witcher3.sav_file(witcher3.raw_save([1])), png=witcher3.PNG),
}
