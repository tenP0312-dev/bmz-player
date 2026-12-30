local asset=require('lua.bmz_asset')
local state = require('lua.bmz_state')
local runtime = require("lua.bmz_runtime")
local native = require("lua.data.hud_metadata")
local hud = {}
function hud.add(skin, clock, side, center_shift, host_motion, center_motion)
	center_motion=center_motion or require("lua.data.hud_motion")
	table.insert(skin.source, {id="hud-native",path=asset.path("hud-native.png")})
	local function image(name, motion_name, visible, op)
		local r = assert(native.sprites[name], name)
		local id = "hud-"..name
		table.insert(skin.image, {id=id,src="hud-native",x=r.x,y=r.y,w=r.w,h=r.h})
		local points = runtime.motion(center_motion,motion_name,center_shift)
		table.insert(skin.destination, {id=id,timer=clock.timer,loop=points[#points].time,
			draw=visible,op=op,dst=points})
	end
	for i, name in ipairs({"beginner","normal","hyper","another","leggendaria"}) do
		local option = 150+i
		image("playm_"..name,"diff_"..side,nil,{option})
	end
	image("txt_lv_dot","lv_"..side,function() return state.number(96)>0 end)
	table.insert(skin.source,{id='hud-level-transparent',path=asset.path('display-transparent.png')})
	table.insert(skin.image,{id='hud-level-transparent',src='hud-level-transparent',x=0,y=0,w=1,h=1})
	local levels={'hud-level-transparent'}
	for i=1,12 do
		local name=string.format('lvlnum_%02d',i)
		local r=assert(native.sprites[name],name)
		local id='hud-'..name
		table.insert(skin.image,{id=id,src='hud-native',x=r.x,y=r.y,w=r.w,h=r.h})
		levels[#levels+1]=id
	end
	skin.imageset=skin.imageset or {}
	table.insert(skin.imageset,{id='hud-lvlnum',value=96,images=levels})
	local original_level_points=runtime.motion(center_motion,'lvlnum_'..side,center_shift)
	table.insert(skin.destination,{id='hud-lvlnum',timer=clock.timer,
		loop=original_level_points[#original_level_points].time,dst=original_level_points})
	table.insert(skin.value,{id="hud-bms-level",src=32,x=0,y=0,w=300,h=20,divx=10,digit=3,ref=96})
	local level_points=runtime.motion(center_motion,"lvlnum_"..side,center_shift)
	for _,p in ipairs(level_points) do p.w=18 end
	table.insert(skin.destination,{id="hud-bms-level",timer=clock.timer,loop=level_points[#level_points].time,
		draw=function() return state.number(96)>12 end,dst=level_points})
	local stage=require('lua.bmz_stage')
	local stage_points=runtime.motion(center_motion,'stage',center_shift)
	stage.add(skin,'hud-playm_st_label',function(id,draw)
		table.insert(skin.destination,{id=id,timer=clock.timer,draw=draw,
			loop=stage_points[#stage_points].time,dst=stage.place(id,stage_points)})
	end)
	for digit=0,2 do
		local place=10^digit
		local id="gauge-digit-"..digit
		table.insert(skin.value,{id=id,src=33,x=0,y=0,w=420,h=28,divx=10,digit=1,
			value=function() return math.floor(runtime.clamp(state.number(107),0,100)/place)%10 end})
		local points=runtime.motion(host_motion,"percent_"..side.."_"..digit)
		table.insert(skin.destination,{id=id,timer=clock.timer,loop=points[#points].time,
			draw=place~=1 and function() return state.number(107)>=place end or nil,dst=points})
	end
end
return hud
