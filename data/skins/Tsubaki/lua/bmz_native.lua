local asset=require('lua.bmz_asset')
local meta=require('lua.data.live_metadata')
local native={metadata=meta}
function native.image(skin,name,id)
	id=id or 'live-'..name
	for _,v in ipairs(skin.image) do if v.id==id then return id end end
	local r=assert(meta.sprites[name],'Missing native sprite '..name)
	local registered=false
	for _,s in ipairs(skin.source) do if s.id=='live-hud' then registered=true end end
	if not registered then table.insert(skin.source,{id='live-hud',path=asset.path('live-hud.png')}) end
	table.insert(skin.image,{id=id,src='live-hud',x=r.x,y=r.y,w=r.w,h=r.h})
	return id,r
end
return native
