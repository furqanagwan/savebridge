"""Functions of BioShock 2 that can be running in a save, if their variables take more room
with 64 bit (Legacy Edition on Xbox) than with 32 bit (Remastered on Steam).

An object takes 8 bytes instead of 4 and a text 16 instead of 12, and nothing is padded.
Worked out from the functions' variables in the script packages of the Xbox version.
"""

# {(bytes with 32 bit, bytes with 64 bit): functions}
SIZES = {
    (4, 8): '''
        scripting.action.latentexecute scripting.actionfor.latentexecute scripting.actionloop.latentexecute
        scripting.actionsequence.latentexecute scripting.actionwaitforcriticalmessage.latentexecute
        scripting.actionwaitforcriticalmessagestart.latentexecute
        shockai.actionbigsistercreatemagmavents.latentexecute
        shockai.actionbigsistercreatemagmavents.waitforgoal shockai.actiongatherercrawlthroughdoor.latentexecute
        shockai.actiongatherercrawlthroughdoor.waitforgoal shockai.assassinattackaction.attacktarget
        shockai.atlasattackaction.attacktarget shockai.atlasattackaction.notifyattackcompleted
        shockai.atlascommanderaction.teleportin shockai.bigsisterlandattackaction.attackwithscream
        shockai.bigsisterlandattackaction.notifyfinishedattackingtarget
        shockai.bigsisterlandattackaction.usecurrentweaponwithproceduralrotation
        shockai.botbefriendlyaction.reenablebot shockai.botfrozenaction.reenablebot
        shockai.bruteattackaction.attacktarget shockai.bruteattackaction.swatobjectattarget
        shockai.bruteattackaction.throwobjectattack shockai.ceilingcrawlerattackaction.attackwithmeleeweapon
        shockai.ceilingcrawlerattackaction.attackwithslashweapon
        shockai.characterattackactionbase.usecurrentweapon shockai.drainadamfromaiaction.movetopositiontodraw
        shockai.drainadamfromaiaction.screamattarget shockai.edendaddyattackaction.attacktarget
        shockai.edendaddyattackaction.usegrenadeweapon shockai.edendaddyattackaction.usesecuritybotattack
        shockai.escortaction.spawngatherer shockai.gathererlookattargetaction.face
        shockai.gatherresourceaction.bemenaced shockai.grenadierattackaction.droplivegrenadewhilefleeing
        shockai.grenadierattackaction.dropsmokegrenadebeforefleeing
        shockai.humanaggressorattackaction.attacktarget shockai.humanaggressorattackaction.usegrenadeweapon
        shockai.humanaggressorcoveraction.equipanduseweapon
        shockai.insectswarmcommanderaction.attackspecifiedtarget
        shockai.insectswarmcommanderaction.presenttoplayer shockai.investigateaction.searcharound
        shockai.maddaddyattackaction.attacktargetwithweapon
        shockai.maddaddyfrenzyattackaction.deflectfrenzyattack
        shockai.maddaddyplasmidburstaction.useplasmidburstweapon shockai.meleethugattackaction.attacktarget
        shockai.mimicaction.movetousablemimicspot shockai.movetoaction.handlespecialanimpath
        shockai.movetoaction.prepareformove shockai.movetoaction.traversespecialanimconnection
        shockai.rangedaggressorattackaction.attacktarget shockai.rangedaggressorcoveraction.attacktarget
        shockai.reacttotiredgathereraction.waitforgatherertorotate shockai.rosieattackaction.attacktarget
        shockai.rosieattackaction.usegrenadeweapon shockai.scoopupgathereraction.waittoscoopupgatherer
        shockai.searchaction.movetonavigationpointnearlastknownlocation shockai.shockedaction.fall
        shockgame.actionautosave.latentexecute shockgame.actionchangeanimationrate.latentexecute
        shockgame.actiondebugplaysoundfile.latentexecute shockgame.righthand.drilldash.playdrillanimations
        shockgame.righthand.drilldashfinisher.playdrillanimations
        shockgame.righthand.drilldashrecover.playdrillanimations
        shockgame.securitystation.interacting.begininteracting shockgame.trainingconcept.triggermessage
        vengeanceshared.ai_action.waitforgoal_ai_goal''',
    (8, 12): '''
        scripting.actionif.latentexecute scripting.actionwait.latentexecute
        scripting.script.executescriptfromscriptaction shockai.botbemeanaction.attacking.waitforattackgoal
        shockai.camerafrozenaction.runfrozenbehavior shockai.drainadamfromaiaction.drainadamfromtarget
        shockai.falldownreactionaction.falldown shockai.maddaddyattackaction.switchammo
        shockai.searchaction.searchbestplaces shockai.spfattackaction.attacktarget
        shockgame.actionunloadanimgroups.latentexecute shockgame.actionwaitforanimgroups.latentexecute
        shockgame.drill.playandfinishdashposthitanimations shockgame.trainingconcept.latentexecute
        vengeanceshared.ai_action.waitforgoal_ai_goalbool''',
    (8, 16): '''
        scripting.actionexecutescript.latentexecute scripting.actionresumemover.latentexecute
        scripting.actionstopmover.latentexecute shockai.actionforcegathererinteractable.latentexecute
        shockai.actionforcegatherernoninteractable.latentexecute shockai.actionprotectorheal.latentexecute
        shockai.actionremovegoal.latentexecute shockai.actionsetaistate.latentexecute
        shockai.actionwaitforgoal.latentexecute shockai.edendaddyattackaction.decoyattack
        shockai.insectswarmcommanderaction.attackavailabletargets shockai.spfattackaction.tossdeployableturret
        shockgame.actionplayscriptedgathereranimation.latentexecute
        shockgame.actionplayscriptedhandanimation.latentexecute
        shockgame.actionstopscriptedhandanimationsequence.latentexecute
        shockgame.actionwaitforeffecteventtobegin.latentexecute
        shockgame.actionwaitforeffecteventtofinish.latentexecute
        shockgame.actionwaituntilactorhaslanded.latentexecute vengeanceshared.ai_action.interruptgoalif''',
    (12, 16): '''
        scripting.script.executeactions shockai.bouncerattackaction.attacktarget
        shockai.brutethrowobjectaction.pickupandthrowphysicalobject
        shockai.ceilingcrawlerattackaction.attackwithrangedweapon shockai.humanaggressorattackaction.reload
        shockai.humanaggressorcoveraction.reload shockai.pickupgathereraction.helpgathererontoback''',
    (12, 20): '''
        scripting.actionplayeffectandwaitforstart.latentexecute shockai.actiondestroyais.latentexecute
        shockai.actionwaitforaitotakecover.latentexecute shockai.bigsisterlandattackaction.attackwith
        shockai.turretshockedaction.performshockedbehavior
        shockgame.actionstartscriptedhandanimationsequence.latentexecute''',
    (12, 24): '''
        scripting.actiontranslatemover.latentexecute shockgame.actionwaitforquestlogtofinish.latentexecute''',
    (16, 20): '''
        shockai.ceilingcrawlerattackaction.attackwithkickweapon
        shockai.characterattackactionbase.playinitialreaction shockai.grenadierattackaction.attacktarget
        shockai.reacttotiredgathereraction.playsynchedanimation
        shockgame.lasergun.playchargedweaponfiringanimations shockgame.trainingcondition.executeactions
        shockgame.trainingmessagetrigger.executenotshownactions
        shockgame.trainingmessagetrigger.executeshownactions''',
    (16, 24): '''
        scripting.actionif.latenttestoractions shockai.actionpostplayanimationgoal.latentexecute
        shockgame.trainingcondition.conditionsmet shockgame.trainingmessagetrigger.conditionsmet
        shockgame.trainingmessagetrigger.latentexecute''',
    (16, 32): '''
        shockai.actionpostgathergoal.latentexecute shockai.actionpostmovementgoal.latentexecute
        shockai.movetoaction.handleceilingpath''',
    (20, 24): '''
        engine.controller.moveto''',
    (20, 28): '''
        engine.controller.movetoward shockai.movetoaction.perchjump shockai.movetoaction.prepareformoveto
        shockgame.trainingcondition.latentexecute''',
    (20, 32): '''
        scripting.actionchangelevel.latentexecute shockai.bigsisterlandattackaction.attackwithplasmidfireweapon''',
    (24, 28): '''
        shockai.bruteattackaction.startmobileswatanimations
        shockai.brutethrowobjectaction.pickupandthrowsummonedobject shockai.eventreactionaction.searchreaction''',
    (24, 32): '''
        scripting.actioncinematicfadeview.latentexecute shockai.edendaddyattackaction.useplasmidventattack
        shockai.gatherresourceaction.gatherresource shockgame.actioncontrolplant.latentexecute
        shockgame.actionfadevolumeoverride.latentexecute shockgame.actionplayanimation.latentexecute''',
    (28, 32): '''
        shockgame.hands.harvestadam''',
    (28, 36): '''
        shockai.movetoaction.handleperchpath''',
    (28, 56): '''
        vengeanceshared.ai_action.waitforallgoalsconsidered vengeanceshared.ai_action.waitforanygoal''',
    (32, 36): '''
        shockai.perchjumpaction.jump''',
    (32, 40): '''
        shockgame.actionchangeanimationrate.setanimstotargetrategradually''',
    (32, 56): '''
        shockai.actionspawnplayerescortedgatherer.latentexecute''',
    (36, 72): '''
        vengeanceshared.ai_action.waitforallgoals''',
    (40, 44): '''
        shockai.jumptoflooraction.dropdown''',
    (40, 56): '''
        shockai.actionspawnlinkedgathererandprotector.latentexecute''',
    (60, 64): '''
        shockai.dodgeaction.playdodgeanimation''',
    (64, 68): '''
        shockai.patrolaction.playanimationatpatrolpoint''',
    (68, 72): '''
        shockai.patrolaction.pauseatpatrolpoint''',
    (72, 76): '''
        shockai.bigsisterlandattackaction.movetoperch''',
    (80, 88): '''
        shockgame.actionforceplayermove.latentexecute''',
    (92, 96): '''
        shockai.bigsisterlandattackaction.chargeattack shockai.bruteattackaction.chargeattack''',
    (100, 104): '''
        shockgame.shockplayer.teleporting.teleportplayer''',
}

CALLS = {name: sizes for sizes, names in SIZES.items() for name in names.split()}
