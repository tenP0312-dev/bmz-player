local state=require('lua.bmz_state')
local M={}
local WIDTH,HEIGHT=20730,20731
local SPAN=100000
local BGA_DISPLAY_OFF=15021
function M.add_empty(skin,position,bga,x,y,w,h,opening)
	local hidden=(skin_config.option or {})['BGA Display']==BGA_DISPLAY_OFF
	local function empty()
		if bga.draw and not bga.draw() then return false end
		if hidden or state.option(170) or state.option(40) then return true end
		return state.timer(41)~=state.timer_off_value and state.number(WIDTH)==0
	end
	local sw=2*math.floor(math.min(w,h*4/3)/2)
	local sh=2*math.floor(sw*3/8)
	local sx,sy=x+math.floor((w-sw)/2),y+math.floor((h-sh)/2)
	local function put(id,dst)
		table.insert(skin.destination,position,{id=id,draw=empty,dst={dst}})
		position=position+1
	end
	put('pixel',{x=sx,y=sy,w=sw,h=sh,r=0,g=0,b=0})
	table.insert(skin.source,{id='empty-screen-logo',path=require('lua.bmz_asset').path('bga-empty-logo.png')})
	table.insert(skin.image,{id='empty-screen-logo',src='empty-screen-logo',x=0,y=0,w=480,h=420})
	local scale=sw/1096
	local lw,lh=480*scale,420*scale
	put('empty-screen-logo',{x=sx+(sw-lw)/2,y=sy+(sh-lh)/2,w=lw,h=lh})
	local title=require('lua.bmz_title')
	if title.enabled() then
		local logo=skin.destination[position-1]
		local d=logo.dst[1]
		logo.timer,logo.loop=title.after(opening,skin.playstart),300
		logo.dst={{time=0,x=d.x,y=d.y,w=d.w,h=d.h,a=0},{time=300,a=255}}
	end
	for _,p in ipairs(require('lua.bmz_screen_frame').parts(skin,'empty-screen',sx,sy,sw,sh)) do
		put(p.id,{x=p.x,y=p.y,w=p.w,h=p.h})
	end
	if title.enabled() then position=title.add(skin,position,opening,skin.playstart,x,y,w,h) end
	return position
end
function M.add(skin,position,bga,x,y,w,h,opening)
	local option=skin_config and skin_config.option or {}
	if SKINTYPE~=0 or option['Hand Camera']==17002 then return position end
	local offset=require('lua.bmz_settings').offset(43,'BGA Offset')
	local function moved(key) return tonumber(offset[key]) or 0 end
	x,y=x+moved('x')-moved('w')/2,y+moved('y')-moved('h')/2
	w,h=w+moved('w'),h+moved('h')
	do
		local sx,sy,sw,sh=require('lua.bmz_camera').split_bga(x,y,w,h)
		if sx then x,y,w,h=sx,sy,sw,sh end
	end
	local function margins()
		local bw,bh=state.number(WIDTH),state.number(HEIGHT)
		if type(bw)~='number' or type(bh)~='number' or bw<=0 or bh<=0 or bw>65535 or bh>65535 then
			return nil
		end
		local scale=math.min(w/bw,h/bh)
		local function part(shown,all) return math.floor((all-shown)/2+.5)*2/all end
		return part(bh*scale,h),part(bw*scale,w)
	end
	do
		local full=bga.dst[1]
		local middle=full.y+full.h/2
		local _,_,_,sh=require('lua.bmz_camera').split_bga(full.x,full.y,full.w,full.h)
		if sh then middle=full.y+full.h-sh/2 end
		local function area(horizontal,to)
			local function value()
				local v,s=margins()
				if not v then v,s=0,0 end
				if horizontal then return s>0 and s or -1 end
				return s>0 and -1 or v
			end
			local d={}
			for k,v in pairs(bga) do d[k]=v end
			d.stretch=0
			d.loop=SPAN
			value=state.once(value)
			d.draw=function() return (not bga.draw or bga.draw()) and value()>=0 end
			d.timer=function() return state.time()-math.floor(math.max(0,value())*SPAN*1000) end
			d.dst={{time=0,x=full.x,y=full.y,w=full.w,h=full.h},to}
			return d
		end
		skin.destination[position-1]=area(false,{time=SPAN,x=full.x,y=middle,w=full.w,h=0})
		table.insert(skin.destination,position,area(true,{time=SPAN,x=full.x+full.w/2,y=full.y,w=0,h=full.h}))
		position=position+1
	end
	local frame=require('lua.bmz_screen_frame')
	local function border(horizontal,tx,ty,tw,th)
		local function value()
			if bga.draw and not bga.draw() then return -1 end
			local v,s=margins()
			if not v then return -1 end
			if horizontal then return s>0 and s or -1 end
			return s>0 and -1 or v
		end
		value=state.once(value)
		local function draw() return value()>=0 end
		local function timer() return state.time()-math.floor(math.max(0,value())*SPAN*1000) end
		local from=frame.parts(skin,'bga-fit',x,y,w,h)
		for i,to in ipairs(frame.parts(skin,'bga-fit',tx,ty,tw,th)) do
			local p=from[i]
			table.insert(skin.destination,position,{id=p.id,loop=SPAN,
				draw=draw,timer=timer,
				dst={{time=0,x=p.x,y=p.y,w=p.w,h=p.h},{time=SPAN,x=to.x,y=to.y,w=to.w,h=to.h}}})
			position=position+1
		end
	end
	border(false,x,y+h/2,w,0)
	border(true,x+w/2,y,0,h)
	return M.add_empty(skin,position,bga,x,y,w,h,opening)
end
return M
