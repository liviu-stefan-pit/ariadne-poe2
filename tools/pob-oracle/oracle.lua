-- Headless Path of Building (PoE2) oracle.
-- Run through pob-host (see README.md):
--   pob-host <pob-dir> oracle.lua spec <spec.json>...   build each spec, print one JSON line per spec
--   pob-host <pob-dir> oracle.lua code <file>...        load PoB XML or share code files, print JSON lines
--   pob-host <pob-dir> oracle.lua power <spec.json>     node power: for each unallocated passive node,
--                                                       PoB's outputs with that node added on its own
--   pob-host <pob-dir> oracle.lua find <Class> <text>   list passive nodes whose stats contain <text>,
--                                                       with path length from the class start
-- A spec is {name, class, level, nodes:[target node ids], items:[raw item text], skills:["Gem 20/0  1"],
-- mainSocketGroup}. Node targets are pathed from the class start the way the PoB UI does it.

local ffi = require("ffi")
ffi.cdef[[
unsigned long compressBound(unsigned long sourceLen);
int compress(uint8_t *dest, unsigned long *destLen, const uint8_t *source, unsigned long sourceLen);
int uncompress(uint8_t *dest, unsigned long *destLen, const uint8_t *source, unsigned long sourceLen);
]]
local zlib = ffi.load(POB_RUNTIME .. "/zlib1.dll")

local mode = arg[1]
local inputs = {}
for i = 2, #arg do inputs[#inputs + 1] = arg[i] end
local function readFile(p)
	if not p:match("^%a:[/\\]") and not p:match("^[/\\]") then p = POB_CALLER_CWD .. "/" .. p end
	local f = assert(io.open(p, "rb"), "cannot open " .. tostring(p))
	local t = f:read("*a")
	f:close()
	return t
end
local specTexts = {}
if mode ~= "find" then for i, p in ipairs(inputs) do specTexts[i] = readFile(p) end end

dofile("HeadlessWrapper.lua")
local dkjson = require("dkjson")

-- The SimpleGraphic stubs return ""; give PoB real zlib so share codes work both ways.
function Inflate(data)
	local cap = #data * 32 + 4096
	while cap < 64 * 1024 * 1024 do
		local out = ffi.new("uint8_t[?]", cap)
		local len = ffi.new("unsigned long[1]", cap)
		local rc = zlib.uncompress(out, len, data, #data)
		if rc == 0 then return ffi.string(out, len[0]) end
		if rc ~= -5 then return nil, "zlib error " .. rc end -- -5 = Z_BUF_ERROR: grow and retry
		cap = cap * 4
	end
	return nil, "too large"
end
function Deflate(data)
	local cap = zlib.compressBound(#data)
	local out = ffi.new("uint8_t[?]", cap)
	local len = ffi.new("unsigned long[1]", cap)
	assert(zlib.compress(out, len, data, #data) == 0, "zlib compress failed")
	return ffi.string(out, len[0])
end

local function num(v) return type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge end

local KEYS = {
	"TotalDPS", "CombinedDPS", "AverageHit", "AverageDamage", "Speed", "HitChance",
	"CritChance", "CritMultiplier", "PhysicalMin", "PhysicalMax", "LightningMin", "LightningMax",
	"FireMin", "FireMax", "ColdMin", "ColdMax", "ChaosMin", "ChaosMax",
	"Life", "EnergyShield", "Mana", "Spirit", "Armour", "Evasion",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist", "TotalEHP", "Str", "Dex", "Int",
}

local function report(name, extra)
	local out = build.calcsTab.mainOutput
	local skill = build.calcsTab.mainEnv.player.mainSkill
	local res = { name = name, outputs = {} }
	local src = out.MainHand and out.MainHand.PhysicalMin and out.MainHand or out
	for _, k in ipairs(KEYS) do
		local v = out[k]
		if v == nil and src ~= out then v = src[k] end
		if num(v) then res.outputs[k] = v end
	end
	res.skill = skill and skill.activeEffect and skill.activeEffect.grantedEffect.name or ""
	if os.getenv("ORACLE_ALL") then
		-- Every numeric output, for debugging a mismatch (MainHand fields prefixed "MainHand.").
		res.all = {}
		for k, v in pairs(out) do if type(k) == "string" and num(v) then res.all[k] = v end end
		for k, v in pairs(out.MainHand or {}) do if type(k) == "string" and num(v) then res.all["MainHand." .. k] = v end end
		local enemy = build.calcsTab.mainEnv.enemyDB
		for _, k in ipairs({ "Evasion", "Armour", "FireResist", "ColdResist", "LightningResist", "ChaosResist" }) do
			res.all["Enemy." .. k] = enemy:Sum("BASE", nil, k)
		end
		res.all["EnemyLevel"] = build.calcsTab.mainEnv.enemyLevel
	end
	for k, v in pairs(extra or {}) do res[k] = v end
	print(dkjson.encode(res, { keyorder = { "name", "skill", "outputs" } }))
end

local function shareCode()
	local xml = build:SaveDB("oracle")
	return (common.base64.encode(Deflate(xml)):gsub("+", "-"):gsub("/", "_"))
end

local function buildFromSpec(spec)
	newBuild()
	build.characterLevel = spec.level or 1
	build.characterLevelAutoMode = false
	local tree = build.spec.tree
	local classId = assert(tree.classNameMap[spec.class], "unknown class " .. tostring(spec.class))
	build.spec:SelectClass(classId)
	for _, id in ipairs(spec.nodes or {}) do
		local node = assert(build.spec.nodes[id], "unknown node " .. id)
		build.spec:AllocNode(node)
		assert(node.alloc, "could not allocate node " .. id)
	end
	build.spec:BuildAllDependsAndPaths()
	for _, text in ipairs(spec.items or {}) do
		build.itemsTab:CreateDisplayItemFromRaw(text)
		build.itemsTab:AddDisplayItem()
	end
	for _, text in ipairs(spec.skills or {}) do
		build.skillsTab:PasteSocketGroup(text)
	end
	build.mainSocketGroup = spec.mainSocketGroup or 1
	build.buildFlag = true
	runCallback("OnFrame")
	runCallback("OnFrame")
	local alloc = {}
	for id, node in pairs(build.spec.allocNodes) do
		if type(id) == "number" then alloc[#alloc + 1] = id end
	end
	table.sort(alloc)
	return alloc
end

if mode == "spec" then
	for i, text in ipairs(specTexts) do
		local spec = assert(dkjson.decode(text), "bad JSON in " .. inputs[i])
		local alloc = buildFromSpec(spec)
		report(spec.name or inputs[i], { allocated = alloc, level = build.characterLevel, code = shareCode() })
	end
elseif mode == "power" then
	-- Node power: PoB's calculator with each unallocated passive node added on its own (as its power
	-- report does). One JSON line per node: {node, type, outputs}.
	local spec = assert(dkjson.decode(specTexts[1]), "bad JSON in " .. inputs[1])
	buildFromSpec(spec)
	local calcFunc, base = build.calcsTab:GetMiscCalculator()
	local function pick(out)
		local r = {}
		for _, k in ipairs({ "TotalDPS", "CombinedDPS", "AverageHit", "Speed", "CritChance", "HitChance", "Life", "Mana", "EnergyShield", "Evasion", "Armour", "FireResist", "ColdResist", "LightningResist", "ChaosResist" }) do
			if num(out[k]) then r[k] = out[k] end
		end
		return r
	end
	print(dkjson.encode({ node = 0, type = "base", outputs = pick(base) }))
	local ids = {}
	for id, node in pairs(build.spec.nodes) do
		if type(id) == "number" and not node.alloc and node.modList and #node.modList > 0 and node.type ~= "ClassStart" and node.type ~= "AscendClassStart" then
			ids[#ids + 1] = id
		end
	end
	table.sort(ids)
	for _, id in ipairs(ids) do
		local node = build.spec.nodes[id]
		local ok, out = pcall(calcFunc, { addNodes = { [node] = true } })
		local kind = node.ascendancyName and "Ascendancy" or node.type
		if ok then
			print(dkjson.encode({ node = id, type = kind, outputs = pick(out) }))
		else
			print(dkjson.encode({ node = id, type = kind, error = tostring(out) }))
		end
	end
elseif mode == "code" then
	for i, text in ipairs(specTexts) do
		local xmlText = text
		if not text:match("^%s*<") then
			local code = text:gsub("%s", ""):gsub("-", "+"):gsub("_", "/")
			xmlText = assert(Inflate(common.base64.decode(code)), "cannot inflate build code")
		end
		loadBuildFromXML(xmlText, "oracle")
		runCallback("OnFrame")
		report(inputs[i], { level = build.characterLevel })
	end
elseif mode == "find" then
	local className, needle = inputs[1], inputs[2]:lower()
	newBuild()
	build.spec:SelectClass(build.spec.tree.classNameMap[className])
	local rows = {}
	for id, node in pairs(build.spec.nodes) do
		if node.path and node.sd and not node.ascendancyName then
			local text = table.concat(node.sd, " / ")
			if text:lower():find(needle, 1, true) then
				rows[#rows + 1] = { #node.path, id, node.dn or "", text }
			end
		end
	end
	table.sort(rows, function(a, b) return a[1] < b[1] end)
	for i = 1, math.min(#rows, 25) do
		print(string.format("%3d  %6d  %-28s %s", rows[i][1], rows[i][2], rows[i][3], rows[i][4]))
	end
else
	error("mode must be spec, code or find")
end
