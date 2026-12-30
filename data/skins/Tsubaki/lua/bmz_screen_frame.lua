local asset=require('lua.bmz_asset')
local BORDER=6
local WIDTH,HEIGHT=14,834
local M={}
function M.parts(skin,prefix,x,y,w,h)
	local b,iw,ih=BORDER,WIDTH-2*BORDER,HEIGHT-2*BORDER
	local r,t=x+w,y+h
	local list={
		{'tl',x-b,t,b,b, 0,0,b,b},{'tr',r,t,b,b, b+iw,0,b,b},
		{'bl',x-b,y-b,b,b, 0,b+ih,b,b},{'br',r,y-b,b,b, b+iw,b+ih,b,b},
		{'t',x,t,w,b, b,0,iw,b},{'b',x,y-b,w,b, b,b+ih,iw,b},
		{'l',x-b,y,b,h, 0,b,b,ih},{'r',r,y,b,h, b+iw,b,b,ih},
	}
	local known={}
	for _,image in ipairs(skin.image) do known[image.id]=true end
	local has_source=false
	for _,source in ipairs(skin.source) do has_source=has_source or source.id=='screen-frame' end
	if not has_source then table.insert(skin.source,{id='screen-frame',path=asset.path('bga-frame.png')}) end
	local parts={}
	for i,p in ipairs(list) do
		local id=prefix..'-'..p[1]
		if not known[id] then
			table.insert(skin.image,{id=id,src='screen-frame',x=p[6],y=p[7],w=p[8],h=p[9]})
		end
		parts[i]={id=id,x=p[2],y=p[3],w=p[4],h=p[5]}
	end
	return parts
end
return M
