local list=require('lua.data.hires')
local M={}
function M.apply(skin)
	local big={}
	for _,s in ipairs(skin.source or {}) do
		local kind=list.files[s.path]
		big[s.id]=kind and (kind==1 and 1 or list.scale) or nil
	end
	if not next(big) then return end
	local ids,done={},{}
	local function cut(t)
		if done[t] then return end
		done[t]=true
		if big[t.src] then
			for _,k in ipairs({'x','y','w','h'}) do
				if type(t[k])=='number' and t[k]>0 then t[k]=t[k]*big[t.src] end
			end
			if t.id then ids[t.id]=true end
		end
	end
	local function walk(t)
		if t.src then cut(t) end
		for _,v in pairs(t) do if type(v)=='table' and not done[v] then walk(v) end end
	end
	for key,part in pairs(skin) do
		if type(part)=='table' and key~='destination' and key~='source' then walk(part) end
	end
	for _,set in ipairs(skin.imageset or {}) do
		for _,id in ipairs(set.images or {}) do if ids[id] then ids[set.id]=true end end
	end
	local seen={}
	local function smooth(t)
		if seen[t] then return end
		seen[t]=true
		if t.dst and ids[t.id] then t.filter=1 end
		for _,v in pairs(t) do if type(v)=='table' then smooth(v) end end
	end
	smooth(skin.destination or {}); smooth(skin.judge or {})
end
return M
