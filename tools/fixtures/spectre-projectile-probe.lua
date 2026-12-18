dofile("HeadlessWrapper.lua")
local function run(monster, rank, variant, playerMod)
 local sg = '<Spectre id="'..monster..'"/>'
 local row = '<Skill enabled="true" mainActiveSkill="1" mainActiveSkillCalcs="1"><Gem enabled="true" enableGlobal1="true" enableGlobal2="true" gemId="Metadata/Items/Gems/SkillGemSummonSpectre" level="'..rank..'" quality="0" skillMinion="'..monster..'" skillMinionCalcs="'..monster..'" skillMinionSkill="'..variant..'" skillMinionSkillCalcs="'..variant..'" /></Skill>'
 local xml = assert(io.open("blank.xml","r")):read("*a")
 xml = xml:gsub('(<Build [^>]+>)','%1'..sg,1):gsub('<SkillSet id="1"/>','<SkillSet id="1">'..row..'</SkillSet>')
 if playerMod then
  local line = playerMod == "minion" and "Minions deal 100% increased Damage" or "100% increased Spell Damage"
  xml=xml:gsub('(<ConfigSet id="1">)', function(prefix) return prefix .. '<CustomModifierBlock title="Proof" enabled="true">' .. line .. '</CustomModifierBlock>' end, 1)
 end
 loadBuildFromXML(xml,"Lost Men spell provenance")
 local e = build.calcsTab.mainEnv
 local player = e.player.mainSkill
 local output = build.calcsTab.mainOutput
 local a = e.minion
 local act = a and a.mainSkill
 local m = a and a.output
 local hit = m or output.Minion
 print("RECEIPT",monster,rank,variant,playerMod or "plain",player.activeEffect.grantedEffect.id,a and a.level,act and act.activeEffect.grantedEffect.id,hit and hit.FireStoredHitMin,hit and hit.FireStoredHitMax,hit and hit.LightningStoredHitMin,hit and hit.LightningStoredHitMax,hit and hit.CritChance,hit and hit.Speed,a and a.hiddenDamageFixup,hit and hit.TotalMin,hit and hit.TotalMax,e.player.modDB:Sum("INC", {flags = ModFlag.Spell}, "Damage"),a and a.modDB:Sum("INC", nil, "Damage"))
end
for _,suffix in ipairs({"01","02"}) do
 local id="Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot"..suffix
 for _,rank in ipairs({1,17,20}) do
  run(id,rank,1,false)
 end
 run(id,20,1,"wearer-spell")
 run(id,20,1,"minion")
end
