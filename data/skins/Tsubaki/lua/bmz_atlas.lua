local list=require('lua.data.atlas')
local M={}
function M.apply(skin)
	local at,kept,added={},{},{}
	for _,s in ipairs(skin.source) do
		local cuts=list.files[s.path]
		if cuts then at[tostring(s.id)]=cuts else kept[#kept+1]=s end
	end
	local seen={}
	local function walk(t)
		if seen[t] then return end
		seen[t]=true
		local cuts=t.src and at[tostring(t.src)]
		if cuts then
			local x,y,w,h=t.x or 0,t.y or 0,t.w or -1,t.h or -1
			for _,c in ipairs(cuts) do
				if x>=c[1] and y>=c[2] and x+math.max(w,0)<=c[1]+c[3] and y+math.max(h,0)<=c[2]+c[4] then
					t.src='a'..c[5];t.x,t.y=x-c[1]+c[6],y-c[2]+c[7]
					t.w,t.h=w<0 and c[3] or w,h<0 and c[4] or h
					added[c[5]]=true
					break
				end
			end
		end
		for _,v in pairs(t) do if type(v)=='table' then walk(v) end end
	end
	for key,part in pairs(skin) do
		if type(part)=='table' and key~='destination' and key~='source' then walk(part) end
	end
	for n in pairs(added) do kept[#kept+1]={id='a'..n,path=list.path:format(n)} end
	skin.source=kept
	for _,s in ipairs(skin.scenes) do s.path=list.scenes[s.path] or s.path end
end
return M
