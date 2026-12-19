local p=assert(io.open(arg[1]))
local orig=p:read("*a")
p:close()
local start=assert(orig:find("\t%-%- Calculate costs"))
local finish=assert(orig:find("\t%-%- Eldritch Battery adds",start))
local code=orig:sub(start,finish-1)
local run=assert(loadstring([[
local options={}
local SkillType={ReservationBecomesCost="ReservationBecomesCost",Spell="Spell"}
local function m_floor(x) return math.floor(x) end
local function m_ceil(x) return math.ceil(x) end
local m_max,m_min=math.max,math.min
local function floor(x,n) local f=10^(n or 0) return math.floor(x*f)/f end
local function round(x,n) local f=10^(n or 0) return math.floor(x*f+0.5)/f end
local function run(base, mods)
	local output={}
	local data={costs=setmetatable({}, {__index=function() return {Divisor=1} end})}
	local activeSkill={skillTypes={}, activeEffect={grantedEffectLevel={cost=base}}}
	local skillModList={
		Flag=function(_,_,flag) return mods[flag]==true end,
		Sum=function(_,kind,_,...) local n=0 for _,k in ipairs({...}) do n=n+(mods[kind..':'..k] or 0) end return n end,
		More=function(_,_,stat) return mods['MORE:'..stat] or 1 end,
		Override=function() end,
	}
	local calcLib={mod=function(_,_,...) local m=1 for _,k in ipairs({...}) do m=m+(mods['INC:'..k] or 0)/100 end return m end}
	]]..code..[[
	return output
end
return run
]]))()
local function check(label, base, mods, mana, ward, rate)
	local r=run(base,mods)
	assert(r.WardCost==ward,label..": "..tostring(r.WardCost).." != "..tostring(ward))
	assert(r.ManaCost==mana,label..": "..tostring(r.ManaCost).." != "..tostring(mana))
	assert(r.WardPerSecondCost==rate,label..": "..tostring(r.WardPerSecondCost))
	print(label, mana, ward, rate)
end
check("rank20 Fireball base", {Mana=104},{},104,0,0)
check("rank20 Fireball + isolated Runic Extraction (20%)", {Mana=104},{["BASE:WardCostAsPercentOfManaCost"]=20,["BASE:WardCostAsPercentOfLifeCost"]=20},104,21,0)
check("rank20 Fireball + isolated Scouring Flame (25%)", {Mana=104},{["BASE:WardCostAsPercentOfManaCost"]=25,["BASE:WardCostAsPercentOfLifeCost"]=25},104,26,0)
check("zero direct cost provides no extra", {Mana=0},{["BASE:WardCostAsPercentOfManaCost"]=25,["BASE:WardCostAsPercentOfLifeCost"]=25},0,0,0)
check("two separately rounded inputs: 7 Life and 7 Mana", {Mana=7,Life=7},{["BASE:WardCostAsPercentOfManaCost"]=20,["BASE:WardCostAsPercentOfLifeCost"]=20},7,2,0)
check("multipliers affect source base before less and efficiency", {Mana=104},{["BASE:WardCostAsPercentOfManaCost"]=20,["BASE:WardCostAsPercentOfLifeCost"]=20,["MORE:SupportManaMultiplier"]=1.2,["MORE:Cost"]=0.6,["INC:WardCostEfficiency"]=50},75,10,0)
check("unmapped flat constant is not a PoB Ward modifier", {Ward=155},{["BASE:base_ward_cost_+"]=500},0,155,0)
check("hypothetical WardCostBase placement", {Ward=155},{["BASE:WardCostBase"]=500,["MORE:Cost"]=0.6},0,393,0)
check("hypothetical final WardCost placement", {Ward=155},{["BASE:WardCost"]=500,["MORE:Cost"]=0.6},0,593,0)
