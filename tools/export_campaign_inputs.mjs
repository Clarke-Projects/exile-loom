/** Extract the current offline 1.0 reward ledger's literal definitions, never saved choices. */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const input = new URL("../../My build/passive-tree/campaign.js", import.meta.url);
const file = readFileSync(input);
const text = file.toString("utf8");
const literal = text.slice(text.indexOf(" const fixed="), text.indexOf(" const extraLabels="));
const rows = vm.runInNewContext(literal + "\nrows;", Object.create(null), { timeout: 1000 });
assert.equal(rows.length, 33);
assert.equal(new Set(rows.map(r => r[0])).size, rows.length);
const sources = {
  weaponSet: "https://poe2db.tw/us/Weapon_Set_Passive_Skill_Points",
  questItems: "https://poe2db.tw/us/Quest_Items",
  quests: "https://poe2db.tw/us/Quest",
  pobBudget: "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/Build.lua#L970-L1029",
  officialSystem: "https://pathofexile2.com/en/community/post/683",
};
const mapped = rows.map(([id,chapter,name,location,opts]) => {
  const options = opts.map(([id,label,stats]) => {
    const { spirit=0,str=0,dex=0,int=0,fire=0,cold=0,lightning=0,chaos=0,weaponPoints=0,expeditionWeaponPoints=0,life=0,lifeInc=0,manaInc=0,manaRegenInc=0,...other } = stats;
    const modeled = !!(spirit||str||dex||int||fire||cold||lightning||chaos||weaponPoints||expeditionWeaponPoints||life||lifeInc||manaInc||manaRegenInc);
    const point = !!(weaponPoints||expeditionWeaponPoints);
    return {id,label:label.replace(/^Claimed · /,""),modeled,unmodeled:Object.keys(other).length>0,
      source: point ? sources.weaponSet : sources.questItems,
      spirit,attributes:[str,dex,int],resistances:[fire,cold,lightning,chaos],
      campaign_weapon_set_points:weaponPoints,expedition_weapon_set_points:expeditionWeaponPoints,
      ...(life ? {maximum_life_flat:life} : {}),
      ...(lifeInc ? {maximum_life_increased:lifeInc} : {}),
      ...(manaInc ? {maximum_mana_increased:manaInc} : {}),
      ...(manaRegenInc ? {mana_regeneration_increased:manaRegenInc} : {}),
      ...(Object.keys(other).length ? {record_only:other} : {})};
  });
  assert.equal(new Set(options.map(x=>x.id)).size, options.length);
  assert(options.every(x=>x.modeled||x.unmodeled), id);
  if(id==="vial") {
    assert.equal(options.length,1);
    options[0].label="5% increased maximum Life";
  }
  const verifiedLocation = id==="hinekora-book"
    ? "Trial of the Ancestors · claim from Navali after using Yama’s Silver Coin"
    : location;
  return {id,chapter,name,location:verifiedLocation,options};
});
assert.equal(mapped.flatMap(r=>r.options).reduce((a,r)=>a+r.campaign_weapon_set_points,0),24);
const data = {ruleset:"1.0.0.4",source_sha256:createHash("sha256").update(file).digest("hex"),sources,rows:mapped};
const dest = new URL("../assets/preview/campaign-inputs.json",import.meta.url);
const encoded=JSON.stringify(data,null,2)+"\n";
if(process.argv.includes("--check"))assert.equal(readFileSync(dest,"utf8"),encoded);
else writeFileSync(dest,encoded);
