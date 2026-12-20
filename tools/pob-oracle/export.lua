-- Export the game data and parsed modifiers that crates/calc needs, from a local Path of Building (PoE2)
-- clone, into JSON files. The output is game-derived data: write it to a git-ignored folder.
--   pob-host <pob-dir> export.lua <out-dir> [spec.json...]
-- Files written:
--   enums.json      ModFlag, KeywordFlag, SkillType bit/ids
--   constants.json  characterConstants, gameConstants, misc, monster tables, unarmed weapon data
--   classes.json    class name -> base attributes
--   bases.json      item base name -> type, quality, weapon/armour stats, implicit
--   gems.json       gem name -> granted effect ids
--   skills.json     granted effect id -> skill data (levels, stat sets)
--   statmap.json    skill stat id -> modifiers (PoB's SkillStatMap, data entries only)
--   nodes.json      passive node id -> parsed modifiers
--   lines.json      item stat line -> parsed modifiers, for every item line in the given specs

local outDir = arg[1]
assert(outDir, "usage: export.lua <out-dir> [spec.json...]")
local function abs(p)
	if not p:match("^%a:[/\\]") and not p:match("^[/\\]") then return POB_CALLER_CWD .. "/" .. p end
	return p
end
outDir = abs(outDir)
local specTexts = {}
for i = 2, #arg do
	local f = assert(io.open(abs(arg[i]), "rb"))
	specTexts[#specTexts + 1] = f:read("*a")
	f:close()
end

dofile("HeadlessWrapper.lua")
local dkjson = require("dkjson")

local function isMod(t)
	return type(t.name) == "string" and type(t.type) == "string"
end

-- Turn a Lua table into plain JSON-able data. Functions are dropped. A pure sequence becomes an array.
-- A PoB modifier (name/type/value fields, tags in the array part) becomes an object with "tags".
-- Any other table becomes an object with stringified keys.
local function sanitize(v, depth, seen)
	local tv = type(v)
	if tv == "number" then
		if v ~= v or v == math.huge or v == -math.huge then return nil end
		return v
	elseif tv == "string" or tv == "boolean" then
		return v
	elseif tv ~= "table" then
		return nil
	end
	if depth > 14 or seen[v] then return nil end
	seen[v] = true
	local n = 0
	while v[n + 1] ~= nil do n = n + 1 end
	local hasHash = false
	for k in pairs(v) do
		if not (type(k) == "number" and k >= 1 and k <= n and k == math.floor(k)) then hasHash = true break end
	end
	local out = {}
	if not hasHash then
		for i = 1, n do out[i] = sanitize(v[i], depth + 1, seen) or dkjson.null end
		setmetatable(out, { __jsontype = n == 0 and "object" or "array" })
	elseif isMod(v) then
		for k, val in pairs(v) do
			if not (type(k) == "number" and k >= 1 and k <= n) then
				local s = sanitize(val, depth + 1, seen)
				if s ~= nil then out[tostring(k)] = s end
			end
		end
		local tags = setmetatable({}, { __jsontype = "array" })
		for i = 1, n do tags[i] = sanitize(v[i], depth + 1, seen) or dkjson.null end
		out.tags = tags
	else
		for k, val in pairs(v) do
			local s = sanitize(val, depth + 1, seen)
			if s ~= nil then out[tostring(k)] = s end
		end
	end
	seen[v] = nil
	return out
end

local function cleanMod(m)
	local s = sanitize(m, 0, {})
	if s then s.source = nil end
	if s and not s.tags then s.tags = setmetatable({}, { __jsontype = "array" }) end
	return s
end
local function cleanModList(list)
	local out = setmetatable({}, { __jsontype = "array" })
	for _, m in ipairs(list or {}) do
		if type(m) == "table" and isMod(m) then out[#out + 1] = cleanMod(m) end
	end
	return out
end

local function write(name, value)
	local f = assert(io.open(outDir .. "/" .. name, "wb"), "cannot write " .. outDir .. "/" .. name)
	f:write(dkjson.encode(value))
	f:close()
	print("wrote " .. name)
end

local data = build.data or data
local tree = build.spec.tree

write("enums.json", { ModFlag = sanitize(ModFlag, 0, {}), KeywordFlag = sanitize(KeywordFlag, 0, {}), SkillType = sanitize(SkillType, 0, {}) })

local constants = {
	characterConstants = sanitize(data.characterConstants, 0, {}),
	gameConstants = sanitize(data.gameConstants, 0, {}),
	misc = sanitize(data.misc, 0, {}),
	unarmedWeaponData = sanitize(data.unarmedWeaponData, 0, {}),
	bossStats = sanitize(data.bossStats, 0, {}),
	weaponTypeInfo = sanitize(data.weaponTypeInfo, 0, {}),
	monsterConstants = sanitize(data.monsterConstants, 0, {}),
}
for k, v in pairs(data) do
	if type(k) == "string" and k:match("^monster.*Table$") then constants[k] = sanitize(v, 0, {}) end
end
write("constants.json", constants)

local classes = {}
for id, class in pairs(tree.classes) do
	local stats = tree.characterData and tree.characterData[id] or class
	classes[class.name] = {
		id = id,
		base_str = stats.base_str, base_dex = stats.base_dex, base_int = stats.base_int,
		startNodeId = class.startNodeId,
	}
end
write("classes.json", classes)

local bases = {}
for name, base in pairs(data.itemBases) do
	bases[base.name] = sanitize({
		type = base.type, subType = base.subType, quality = base.quality, tags = base.tags,
		weapon = base.weapon, armour = base.armour, implicit = base.implicit, spirit = base.spirit,
	}, 0, {})
end
write("bases.json", bases)

-- Several gems can share a name (e.g. "Spark" is also a unique item's triggered Spark), so resolve
-- names the way PoB does, through data.gemForBaseName, instead of keying by whichever came last.
local gems = {}
for _, id in pairs(data.gemForBaseName) do
	local gem = data.gems[id]
	gems[gem.name] = sanitize({
		id = id, grantedEffectId = gem.grantedEffectId, additionalGrantedEffectId1 = gem.additionalGrantedEffectId1,
		tags = gem.tags, naturalMaxLevel = gem.naturalMaxLevel,
	}, 0, {})
end
write("gems.json", gems)

-- A stat map entry: its modifiers (directly, or in groups that share a scalar) and value transforms.
local function cleanStatMapEntry(entry)
	local mods = cleanModList(entry)
	for _, group in ipairs(entry) do
		if type(group) == "table" and not isMod(group) then
			for _, m in ipairs(cleanModList(group)) do mods[#mods + 1] = m end
		end
	end
	return { mods = mods, mult = entry.mult, div = entry.div, value = entry.value, base = entry.base, skillFlag = entry.skillFlag }
end
-- Only a table's own entries: a skill's statMap falls back to the global SkillStatMap through its metatable.
local function ownStatMap(map)
	local out = {}
	for stat, entry in pairs(map or {}) do
		if type(entry) == "table" then out[stat] = cleanStatMapEntry(entry) end
	end
	return out
end

local skills = {}
for id, skill in pairs(data.skills) do
	local s = sanitize({
		name = skill.name, castTime = skill.castTime, color = skill.color, support = skill.support,
		skillTypes = skill.skillTypes, weaponTypes = skill.weaponTypes, levels = skill.levels,
		qualityStats = skill.qualityStats, baseFlags = skill.baseFlags,
	}, 0, {})
	s.statSets = setmetatable({}, { __jsontype = "array" })
	for i, set in ipairs(skill.statSets or {}) do
		s.statSets[i] = sanitize({
			label = set.label, baseEffectiveness = set.baseEffectiveness,
			incrementalEffectiveness = set.incrementalEffectiveness,
			damageIncrementalEffectiveness = set.damageIncrementalEffectiveness,
			baseFlags = set.baseFlags, constantStats = set.constantStats, stats = set.stats, levels = set.levels,
			baseMods = cleanModList(set.baseMods),
		}, 0, {})
		s.statSets[i].baseMods = cleanModList(set.baseMods)
		s.statSets[i].statMap = ownStatMap(rawget(set, "statMap"))
	end
	s.baseMods = cleanModList(skill.baseMods)
	s.statMap = ownStatMap(rawget(skill, "statMap"))
	skills[id] = s
end
write("skills.json", skills)

local statmap = {}
for stat, entry in pairs(data.skillStatMap) do
	statmap[stat] = cleanStatMapEntry(entry)
end
write("statmap.json", statmap)

local nodes = {}
for id, node in pairs(tree.nodes) do
	if type(id) == "number" and node.modList and #node.modList > 0 then
		nodes[tostring(id)] = { name = node.dn, stats = sanitize(node.sd, 0, {}), mods = cleanModList(node.modList) }
	end
	if type(id) == "number" and node.isAttribute and node.options then
		-- Attribute nodes carry their stats in the chosen option; PoB defaults to the first (Strength).
		local options = {}
		for i, option in ipairs(node.options) do
			local mods = setmetatable({}, { __jsontype = "array" })
			for _, line in ipairs(option.sd or option.stats or {}) do
				for _, m in ipairs(cleanModList((modLib.parseMod(line)))) do mods[#mods + 1] = m end
			end
			options[i] = { name = option.dn or option.name, stats = sanitize(option.sd or option.stats, 0, {}), mods = mods }
		end
		nodes[tostring(id)] = nodes[tostring(id)] or { name = node.dn, stats = {}, mods = setmetatable({}, { __jsontype = "array" }) }
		nodes[tostring(id)].attributeOptions = options
	end
end
write("nodes.json", nodes)

-- Item lines: run every line of every spec item (and each base's implicit) through PoB's modifier parser.
local lines = {}
local function addLine(line)
	line = line:gsub("^%b{}", "")
	if line == "" or lines[line] then return end
	local modList, extra = modLib.parseMod(line)
	lines[line] = { mods = cleanModList(modList), unparsed = extra and tostring(extra) or nil }
end
for _, text in ipairs(specTexts) do
	local spec = assert(dkjson.decode(text))
	for _, raw in ipairs(spec.items or {}) do
		for line in raw:gmatch("[^\n]+") do addLine(line) end
		local item = new("Item"):Item(raw)
		if item.base and item.base.implicit then
			for line in item.base.implicit:gmatch("[^\n]+") do addLine(line) end
		end
	end
end
write("lines.json", lines)
