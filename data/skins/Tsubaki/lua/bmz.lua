local asset=require('lua.bmz_asset')
local function append_all(target, source)
	for _, value in ipairs(source) do table.insert(target, value) end
end
local property = {
	{name = "Play Side", item = {{name = "1P", op = 920}, {name = "2P", op = 921}}},
	{name = "Bomb Size", item = {{name="10%",op=11201},{name="20%",op=11202},{name="30%",op=11203},{name="40%",op=11204},{name="50%",op=11205},{name="60%",op=11206},{name="70%",op=11207},{name="80%",op=11208},{name="90%",op=11209},{name="100%",op=11210},{name="110%",op=11211},{name="120%",op=11212},{name="130%",op=11213},{name="140%",op=11214},{name="150%",op=11215},{name="160%",op=11216},{name="170%",op=11217},{name="180%",op=11218},{name="190%",op=11219},{name="200%",op=11220}}, def = "100%"},
	{name = "Key Beam Length", item = {{name="デフォルト",op=11300},{name="ショート",op=11301},{name="ベリーショート",op=11302},{name="ロング",op=11303}}, def = "デフォルト"},
	{name = "Note Length", item = {{name="デフォルト",op=11500},{name="ショート",op=11501},{name="ベリーショート",op=11502},{name="ロング",op=11503}}, def = "デフォルト"},
	{name = "Start Instructions", item = {{name = "On", op = 950}, {name = "Off", op = 951}}},
	{name = "Speed Panel", item = {{name = "On", op = 960}, {name = "Off", op = 961}}},
	{name = "Score Graph", item = {{name = "Off", op = 900}, {name = "On", op = 901}, {name = "Battle Royale", op = 902}}},
	{name = "Graph Position", item = {{name="Outer",op=995},{name="Near Lane",op=996}}},
	{name = "Graph Comparison", item = {{name="Target",op=970},{name="MY BEST",op=971},
		{name="AAA",op=972},{name="AA",op=973},{name="A",op=974},{name="MAX",op=975}}},
	{name = "Ghost", item = {{name="Off",op=976},{name="Target",op=977},{name="MY BEST",op=978},{name="DJ LEVEL",op=979},{name="AAA",op=11621},{name="AA",op=11622},{name="A",op=11623},{name="MAX",op=11624},{name="MAX-",op=11625},{name="Battle Royale NEXT",op=11626},{name="Battle Royale Current Rank",op=11627}}},
	{name = "Ghost 2", item = {{name="Off",op=11601},{name="Target",op=11602},{name="MY BEST",op=11603},{name="DJ LEVEL",op=11604},{name="AAA",op=11605},{name="AA",op=11606},{name="A",op=11607},{name="MAX",op=11608},{name="MAX-",op=11609},{name="Battle Royale NEXT",op=11610},{name="Battle Royale Current Rank",op=11628}}, def = "MY BEST"},
	{name = "Ghost 3", item = {{name="Off",op=11611},{name="Target",op=11612},{name="MY BEST",op=11613},{name="DJ LEVEL",op=11614},{name="AAA",op=11615},{name="AA",op=11616},{name="A",op=11617},{name="MAX",op=11618},{name="MAX-",op=11619},{name="Battle Royale NEXT",op=11620},{name="Battle Royale Current Rank",op=11629}}, def = "DJ LEVEL"},
	{name = "Battle Royale Rank", item = {{name="Off",op=11640},{name="On",op=11641}}},
	{name = "Battle Royale Update", item = {{name="2 Seconds",op=11642},{name="Every Note",op=11643}}},
	{name = "LN Press Judge", item = {{name="On",op=11650},{name="Off",op=11651}}},
	{name = "Hexagon Direction", item = {{name="Center Up",op=11631},{name="Center Down",op=11632}}},
	{name = "Ghost Position", item = {{name="A",op=987},{name="B",op=988},{name="C",op=989}}},
	{name = "Ghost Color", item = {{name="Negative Red",op=993},{name="White",op=994}}},
	{name = "Stage Display", item = {{name="Auto (Decide / course)",op=980},
		{name="1ST",op=981},{name="2ND",op=982},{name="3RD",op=983},{name="4TH",op=984},
		{name="FINAL",op=985},{name="EXTRA",op=986}}},
	{name = "Judge Detail Position", item = {{name="A",op=990},{name="B",op=991},{name="C",op=992}}},
	{name = "Judge Count", item = {{name = "Off", op = 905}, {name = "On", op = 906}}},
	{name = "Judge Detail", item = {
		{name = "Off", op = 910}, {name = "EARLY/LATE", op = 911}, {name = "+-ms", op = 912}
	}}
}
local filepath = {}
local display=require('lua.bmz_display')
append_all(property,display.properties)
if SKINTYPE==0 then
	for i=#property,1,-1 do if property[i].name=="Hexagon Direction" then table.remove(property,i) end end
end
local camera=require('lua.bmz_camera')
append_all(property,camera.properties)
if SKINTYPE==0 then append_all(property,require('lua.bmz_bpm_notice').properties) end
if SKINTYPE==0 then append_all(property,{require('lua.bmz_title').property}) end
local monitor=require('lua.bmz_monitor')
if SKINTYPE==0 then table.insert(property,2,monitor.property) end
local offset = {
	{name = "Laser Offset", id = 40, x = false, y = false, w = false, h = true, r = false, a = true},
	{name = "Bomb Offset", id = 41, x = true, y = true, w = true, h = true, r = false, a = true},
	{name = "Judge Count Offset", id = 42, x = true, y = true, w = false, h = false, r = false, a = true},
	{name = "BGA Offset", id = 43, x = true, y = true, w = true, h = true, r = false, a = true},
	{name = "Lane Background Offset", id = 44, x = false, y = false, w = false, h = false, r = false, a = true}
}
append_all(offset,display.offsets)
offset[#offset+1]=camera.offset
offset[#offset+1]=camera.crop_offset
local header = {
	type = 0,
	name = "Tsubaki / play7",
	w = 1920,
	h = 1080,
	playstart = 5000,
	scene = 3600000,
	input = 0,
	close = 2867,
	fadeout = 2867,
	finishmargin = 0,
	property = property,
	filepath = filepath,
	offset = offset
}
if SKINTYPE==0 then require('lua.bmz_settings').arrange(header) end
local key_colors = {0, 1, 0, 1, 0, 1, 0, 2}
local function key_color(index) return key_colors[(index - 1) % 8 + 1] end
local function key_bomb_timer(index) return index == 8 and 50 or 50 + index end
local function key_hold_timer(index) return index == 8 and 70 or 70 + index end
local function key_on_timer(index) return index == 8 and 100 or 100 + index end
local function key_off_timer(index) return index == 8 and 120 or 120 + index end
local function key_judge_value(index) return index == 8 and 500 or 500 + index end
local function is_left_side() return skin_config.option["Play Side"] == 920 end
local function is_right_side() return skin_config.option["Play Side"] == 921 end
local function is_score_graph_enabled() return skin_config.option["Score Graph"] >= 901 end
local function geometry_for_side()
	local geometry = {
		lane_y = 357, lane_h = 723, lane_gap = 2, lanes_w = 432,
		lane_w_width = 52, lane_b_width = 40, lane_s_width = 90,
		bga_y = 158, bga_w = 1096, bga_h = 822,
		judge_y = 445, gauge_y = 154, title_x = 960, title_y = 1010
	}
	if is_left_side() then
		geometry.lanes_x = 75
		geometry.bga_x = 683
		geometry.judge_x, geometry.judgedetail_x, geometry.judgedetail_y = 203, 268, 420
		geometry.judgecount_x, geometry.judgecount_y = 1450, 58
		geometry.ready_outer_x = 75
		geometry.gauge_x, geometry.gauge_w, geometry.gaugevalue_x = 53, 449, 386
		geometry.score_x, geometry.hispeed_int_x, geometry.hispeed_dec_x = 147, 377, 438
		geometry.hispeed_dot_x = 430
		geometry.gauge_up_x = 474
		geometry.progress_x = 45
	else
		geometry.lanes_x = 1413
		geometry.bga_x = 141
		geometry.judge_x, geometry.judgedetail_x, geometry.judgedetail_y = 1540, 1605, 420
		geometry.judgecount_x, geometry.judgecount_y = 350, 58
		geometry.ready_outer_x = 1413
		geometry.gauge_x, geometry.gauge_w, geometry.gaugevalue_x = 1867, -449, 1413
		geometry.score_x, geometry.hispeed_int_x, geometry.hispeed_dec_x = 1631, 1430, 1491
		geometry.hispeed_dot_x = 1483
		geometry.gauge_up_x = 1446
		geometry.progress_x = 1859
	end
	geometry.progress_y, geometry.progress_w, geometry.progress_h = geometry.lane_y, 16, geometry.lane_h
	geometry.gaugevalue_y = 187
	geometry.gauge_up_y, geometry.gauge_up_w, geometry.gauge_up_h = 116, 43, 49
	monitor.geometry(geometry,is_left_side() and '1p' or '2p')
	if is_score_graph_enabled() then
		local aperture=require('lua.data.graph_metadata').bga
		local layout=require('lua.bmz_layout').get(is_left_side() and '1p' or '2p',true,skin_config.option)
		geometry.bga_x=aperture.x+layout.center
		geometry.bga_y,geometry.bga_w,geometry.bga_h=math.floor(aperture.y),math.floor(aperture.w/2)*2,math.floor(aperture.h/2)*2
		monitor.graph_geometry(geometry,is_left_side() and '1p' or '2p',skin_config.option['Graph Position']==996)
		geometry.judgecount_x=is_left_side() and geometry.bga_x+geometry.bga_w-200 or geometry.bga_x+20
	end
	geometry.notes_x, geometry.notes_w, geometry.lanes_center_x = {}, {}, {}
	local x = geometry.lanes_x
	if is_left_side() then
		geometry.notes_x[8], geometry.notes_w[8] = x, geometry.lane_s_width
		x = x + geometry.lane_s_width + geometry.lane_gap
	end
	for index = 1, 7 do
		local width = key_color(index) == 0 and geometry.lane_w_width or geometry.lane_b_width
		geometry.notes_x[index], geometry.notes_w[index] = x, width
		x = x + width + geometry.lane_gap
	end
	if is_right_side() then geometry.notes_x[8], geometry.notes_w[8] = x, geometry.lane_s_width end
	for index = 1, 8 do
		geometry.lanes_center_x[index] = geometry.notes_x[index] + geometry.notes_w[index] / 2
	end
	return geometry
end
local function main()
	local state = require('lua.bmz_state')
	local parts = require("lua.bmz_parts")
	local effects = require("lua.bmz_effects")
	local runtime = require("lua.bmz_runtime")
	local opening = runtime.new()
	local clock = SKINTYPE==0 and runtime.new(1.1) or opening
	local g = geometry_for_side()
	local side = is_left_side() and "1p" or "2p"
	local motion = require("lua.data.live_host_motion_"..side)
	local ending = "close"
	local CLOSE_FADE = ending == "close" and {950,1450} or {2533,2867}
	local graph_enabled=is_score_graph_enabled()
	local layout=require('lua.bmz_layout').get(side,graph_enabled,skin_config.option)
	local center_shift = layout.center
	local center_motion=graph_enabled and require('lua.data.live_graph_motion_'..side) or motion
	g.k = g.k or 1
	g.judge_center = is_left_side() and 75+218*g.k or 1845-218*g.k
	g.title_x = 960 + center_shift
	local skin = {}
	for key, value in pairs(header) do skin[key] = value end
	if SKINTYPE==0 and skin_config.option["Start Instructions"]~=951 then skin.playstart=6000 end
	skin.close = CLOSE_FADE[2]
	skin.bmzReadyFirstNotes = true
	skin.source = {
		{id=0,path=asset.path("assets/base/system.png")}, {id=5,path=asset.path("assets/base/number.png")},
		{id=7,path=asset.path("notes.png")},
		{id=12,path=monitor.size() and monitor.size().dir.."lanecover.png" or asset.path("lanecover.png")}, {id=13,path=asset.path("assets/base/judgedetail.png")},
		{id=28,path=asset.path("score-digits.png")}, {id=29,path=asset.path("hispeed-digits.png")},
		{id=30,path=asset.path(SKINTYPE==0 and "score-dot.png" or "hispeed-dot.png")}, {id=31,path=asset.path("bpm-digits.png")},
		{id=32,path=asset.path("bpm-small-digits.png")}, {id=33,path=asset.path("gauge-digits.png")},
		{id="turn",path=asset.path("usr_turn00.png")},
		{id="progress",path=asset.path("playm_music_point.png")},
		{id="cover-white",path=asset.path("options-cover-white.png")},
		{id="cover-green",path=asset.path("options-cover-green.png")},
		{id="redline",path=asset.path("playm_red_line.png")},
		{id="bpm-glow",path=asset.path("playm_bpm_gra_bar.png")}
	}
	skin.font = {{id=0,path=asset.path("live-title.ttf")},
		{id=1,path=asset.path("live-artist.ttf")}}
	skin.scenes = {{
		id="frame-live",path=asset.path((graph_enabled and 'graph-player-' or 'frame-')..side..".scene.json"),
		timer=clock.frame_timer,cycle=7000,loop=false
	}}
	table.insert(skin.scenes,{id="force-end",path=asset.path(ending..".scene.json"),timer=clock.abort_timer,loop=false})
	skin.image = {
		{id="pixel",src=0,x=0,y=0,w=8,h=8},
		{id="hispeed-dot",src=30,x=0,y=0,w=8,h=SKINTYPE==0 and 24 or 6},
		{id="turn",src="turn",x=0,y=0,w=-1,h=-1},
		{id="judge-line",src="redline",x=0,y=0,w=-1,h=-1},
		{id="bpm-glow",src="bpm-glow",x=0,y=0,w=-1,h=-1},
		{id="section-line",src=0,x=0,y=0,w=1,h=1},
		{id="judge-early",src=13,x=0,y=0,w=50,h=20},
		{id="judge-late",src=13,x=50,y=0,w=50,h=20}
	}
	local note_regions = {
		{"note-w",1,1,52,15},{"note-b",95,1,40,15},{"note-s",189,1,90,15},
		{"lnb-w",283,1,52,24},{"lna-w",377,1,52,24},{"lnb-b",565,1,40,24},
		{"lna-b",1,41,40,24},{"lnb-s",189,41,90,24},{"lna-s",283,41,90,24},
		{"lns-w",471,41,52,24},{"lne-w",565,41,52,24},
		{"lns-b",1,81,40,24},{"lne-b",95,81,40,24},
		{"lns-s",189,81,90,24},{"lne-s",283,81,90,24},
		{"bss-start",377,81,90,24},{"bss-body",471,81,90,36},{"bss-end",565,81,90,24}
	}
	for _, r in ipairs(note_regions) do
		table.insert(skin.image,{id=r[1],src=7,x=r[2],y=r[3],w=r[4],h=r[5]})
	end
	local note_suffix={[11501]="_short",[11502]="_veryshort",[11503]="_long"}
	local nsuffix=note_suffix[(skin_config.option or {})["Note Length"]]
	if nsuffix then
		table.insert(skin.source,{id="custom-note",path=asset.path("live-custom-notes00"..nsuffix..".png")})
		for row,id in ipairs({"note-w","note-b","note-s"}) do
			for _,image in ipairs(skin.image) do
				if image.id==id then image.src="custom-note";image.x=(row-1)*90;image.y=0;image.h=15 end
			end
		end
	end
	skin.imageset = {}
	skin.value = {
		{id="main-score",src=28,x=0,y=0,w=340,h=24,divx=10,digit=4,space=2,ref=71},
		{id="main-hispeed-one",src=28,x=0,y=0,w=340,h=24,divx=10,digit=1,ref=310},
		{id="main-hispeed-hundredths",src=28,x=0,y=0,w=340,h=24,divx=10,digit=2,space=2,padding=1,ref=311},
		{id="main-hispeed-narrow-int",src=28,x=0,y=0,w=340,h=24,divx=10,digit=2,space=1,ref=310},
		{id="main-hispeed-narrow-dec",src=28,x=0,y=0,w=340,h=24,divx=10,digit=2,space=1,padding=1,ref=311},
		{id="main-hispeed-int",src=29,x=0,y=0,w=260,h=18,divx=10,digit=2,space=1,ref=310},
		{id="main-hispeed-dec",src=29,x=0,y=0,w=260,h=18,divx=10,digit=2,space=1,padding=1,ref=311},
		{id="main-bpm",src=31,x=0,y=0,w=400,h=28,divx=10,digit=3,space=-4,ref=160},
		{id="main-bpm-min",src=32,x=0,y=0,w=300,h=20,divx=10,digit=3,space=-5,ref=91},
		{id="main-bpm-max",src=32,x=0,y=0,w=300,h=20,divx=10,digit=3,space=-5,ref=90},
		{id="lanecover-value",src="cover-white",x=0,y=0,w=220,h=20,divx=10,digit=3,ref=14},
		{id="lanecover-duration",src="cover-green",x=0,y=0,w=220,h=20,divx=10,digit=4,ref=313},
		{id="judgems-1pp",src=13,x=0,y=20,w=120,h=40,divx=12,divy=2,digit=4,ref=525},
		{id="judgems-1pg",src=13,x=0,y=60,w=120,h=40,divx=12,divy=2,digit=4,ref=525}
	}
	skin.text = {
		{id="song-title",font=0,size=44,align=1,ref=12,overflow=1},
		{id="song-artist",font=1,size=27,align=1,ref=14,overflow=1}
	}
	skin.slider = {
		{id="musicprogress",src="progress",x=0,y=0,w=-1,h=-1,angle=2,range=607,type=6},
		{id="lanecover",src=12,x=0,y=0,w=g.lanes_w,h=724,angle=2,range=g.lane_h,type=4}
	}
	skin.hiddenCover = {{id="hidden-cover",src=12,x=0,y=0,w=g.lanes_w,h=724,
		disapearLine=g.lane_y,isDisapearLineLinkLift=true}}
	skin.graph = {}
	local function lanes(w,b,s) return {w,b,w,b,w,b,w,s} end
	skin.note = {
		id="notes",note=lanes("note-w","note-b","note-s"),
		lnend=lanes("lne-w","lne-b","bss-end"),lnstart=lanes("lns-w","lns-b","bss-start"),
		lnbody=lanes("lnb-w","lnb-b","bss-body"),lnactive=lanes("lna-w","lna-b","bss-body"),
		hidden={},processed={},dst={},
		group={{id="section-line",offset=3,dst={{x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=1,r=128,g=128,b=128}}}},
		time={{id="section-line",offset=3,dst={{x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=1,r=64,g=192,b=192}}}},
		bpm={{id="section-line",offset=3,dst={{x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=2,r=0,g=192,b=0}}}},
		stop={{id="section-line",offset=3,dst={{x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=2,r=192,g=192,b=0}}}}
	}
	for lane=1,8 do
		skin.note.dst[lane] = {x=g.notes_x[lane],y=g.lane_y,w=g.notes_w[lane],h=g.lane_h}
	end
	skin.bga = {id="bga"}
	skin.destination = {
		{id="pixel",dst={{x=0,y=0,w=1920,h=1080,r=0,g=0,b=0}}},
		{id="bga",offset=43,draw=clock.visible_after(1/60),dst={{x=g.bga_x,y=g.bga_y,w=g.bga_w,h=g.bga_h}}},
		{id="frame-live",dst={{x=0,y=0,w=1920,h=1080}}}
	}
	local camera_anchor=skin.destination[2]
	local bga_fit=require('lua.bmz_bga_fit')
	if graph_enabled then
		table.insert(skin.scenes,{id='graph-center',path=asset.path('graph-center-base.scene.json'),timer=clock.frame_timer,loop=false})
		table.insert(skin.destination,2,{id='graph-center',dst={{x=center_shift,y=0,w=1920,h=1080}}})
		bga_fit.add(skin,4,camera_anchor,g.bga_x,g.bga_y,g.bga_w,g.bga_h,opening)
	else
		table.insert(skin.scenes,{id='frame-whole',path=asset.path('frame-whole-'..side..'.scene.json'),timer=clock.frame_timer,cycle=7000,loop=false})
		table.insert(skin.destination,2,{id='frame-whole',dst={{x=0,y=0,w=1920,h=1080}}})
		local after_bga=bga_fit.add(skin,4,camera_anchor,g.bga_x,g.bga_y,g.bga_w,g.bga_h,opening)
		if SKINTYPE~=0 then
			table.insert(skin.scenes,{id='hexagon',path=asset.path('hexagon-'..side..'.scene.json'),timer=clock.frame_timer,cycle=7000,loop=false})
			table.insert(skin.destination,after_bga,{id='hexagon',dst={{x=0,y=0,w=1920,h=1080}}})
		end
	end
	if SKINTYPE==0 then
		table.insert(skin.scenes,{id='flower',path=asset.path('flower.scene.json'),timer=clock.looping_timer(2,4.8),loop=false})
		table.insert(skin.destination,{id='flower',dst={{x=(side=='2p' and 1920-468 or 468)-60,y=1080-1034-60,w=120,h=120}}})
	end
	require('lua.bmz_frame_parts').add(skin,clock,side)
	table.insert(skin.destination,{id="pixel",draw=clock.visible_after(3),
		timer=function()
			local a=state.offset(44).a or 0
			return state.time()-math.floor(runtime.clamp(-a,0,255))*1000
		end,loop=255,dst={{time=0,x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=g.lane_h,r=0,g=0,b=0,a=0},
			{time=255,a=255}}})
	local function destination(id,points,extra)
		local d = {id=id,timer=clock.timer,loop=points[#points].time or 0,dst=points}
		for k,v in pairs(extra or {}) do d[k]=v end
		table.insert(skin.destination,d)
		return d
	end
	destination("bpm-glow",{{time=0,x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=39,a=128}},
		{offset=3,draw=clock.beat_visible,blend=2})
	destination("bpm-glow",{{time=0,x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=39,a=191},
		{time=1000,h=0,a=0}},{timer=clock.beat_timer,loop=1000,offset=3,draw=clock.beat_visible,blend=2})
	destination("judge-line",{{time=0,x=g.lanes_x,y=g.lane_y,w=g.lanes_w,h=7,a=0},
		{time=1499,a=0},{time=1500,a=255}},{offset=3})
	local foreground=effects.add(skin,g,clock,side)
	local function host_number(id,name,shift)
		return destination(id,runtime.motion(name:find('^bpm') and center_motion or motion,name,shift))
	end
	host_number("main-score","score_"..side.."_1000")
	if SKINTYPE==0 then
		local base=motion["hs_"..side.."_3"]
		local left=base[#base].x
		local line=motion["score_"..side.."_1000"]
		local bottom=line[#line].y
		local function wide() return state.number(310)<10 end
		local function narrow() return not wide() end
		for _,d in ipairs({{"one",0,34,wide},{"hundredths",43,34,wide},{"narrow-int",0,26,narrow},{"narrow-dec",61,26,narrow}}) do
			local points=runtime.motion(motion,"hs_"..side.."_3")
			for _,p in ipairs(points) do p.x,p.y,p.w,p.h=left+d[2],bottom,d[3],24 end
			destination("main-hispeed-"..d[1],points,{draw=d[4]})
		end
		for _,d in ipairs({{34.5,wide},{52.5,narrow}}) do
			local points=runtime.motion(motion,"hispeed_dot")
			for _,p in ipairs(points) do p.x,p.y,p.w,p.h=left+d[1],bottom,8,24 end
			destination("hispeed-dot",points,{draw=d[2]})
		end
	else
		host_number("main-hispeed-int","hs_"..side.."_3")
		host_number("main-hispeed-dec","hs_"..side.."_1")
		destination("hispeed-dot",runtime.motion(motion,"hispeed_dot"))
	end
	host_number("main-bpm","bpm_100",center_shift)
	host_number("main-bpm-min","bpm_min_100",center_shift)
	host_number("main-bpm-max","bpm_max_100",center_shift)
	require("lua.bmz_hud").add(skin,clock,side,center_shift,motion,graph_enabled and center_motion or nil)
	for _, data in ipairs({{"song-title","title",590,33,10},{"song-artist","artist",600,20.15,2}}) do
		local points = runtime.motion(center_motion,data[2],center_shift)
		for _, p in ipairs(points) do
			p.x=p.x+p.w/2; p.y=p.y+p.h-data[4]+data[5]; p.w=data[3]; p.h=data[4]
		end
		destination(data[1],points)
	end
	local cover = runtime.alpha_points(g.lanes_x,1080,g.lanes_w,g.lane_h,1,1/6,false)
	destination("lanecover",cover,{filter=1})
	destination("hidden-cover",runtime.alpha_points(g.lanes_x,g.lane_y-g.lane_h,g.lanes_w,g.lane_h,1,1/6,false))
	for _, data in ipairs({{"lanecover-value",g.lanes_x+g.lanes_w/3-33*g.k,22*g.k,20*g.k},
		{"lanecover-duration",g.lanes_x+g.lanes_w*2/3-44*g.k,22*g.k,20*g.k}}) do
		if data[1]~="lanecover-value" or not monitor.size() then
			destination(data[1],runtime.alpha_points(data[2],1080-24*g.k,data[3],data[4],1,1/6,false),{offset=4,op={270}})
		end
	end
	monitor.add_white_number(skin,g,clock)
	local progress = runtime.motion(motion,"music_point_"..side)
	destination("musicprogress",progress,{draw=function() return not clock.visible_after(3)() end})
	local p=progress[#progress]
	destination("musicprogress",{{time=0,x=p.x,y=p.y,w=p.w,h=p.h,a=255},{time=1000,a=128}},
		{timer=clock.progress_timer,loop=1000})
	local turn = runtime.motion(motion,"turn_"..side)
	destination("turn",turn,{offset=1})
	local fullcombo={}
	for i=#foreground,1,-1 do
		if foreground[i].id=="fullcombo" then table.insert(fullcombo,1,table.remove(foreground,i)) end
	end
	append_all(skin.destination,foreground)
	local graph_controller=require('lua.bmz_graph').new(clock)
	local battle=require('lua.bmz_battle_rank')
	local battle_model=battle.new_model()
	local lane_parts=#skin.destination
	local ghost=require('lua.bmz_ghost').add(skin,clock,side,graph_controller,battle_model)
	require('lua.bmz_judge_detail').add(skin,clock,side,g.judgecount_x,g.judgecount_y,ghost)
	monitor.mark(skin,lane_parts)
	local above={}
	if graph_enabled and skin_config.option['Graph Position']==996 then
		for i=#skin.destination,lane_parts+1,-1 do table.insert(above,1,table.remove(skin.destination,i)) end
	end
	if graph_enabled then require('lua.bmz_graph').add(skin,clock,side,graph_controller,battle_model) end
	battle.add(skin,clock,side,battle_model)
	append_all(skin.destination,above)
	if SKINTYPE==0 then
		lane_parts=#skin.destination
		require('lua.bmz_bpm_notice').add(skin,clock,side,side=='1p' and 291 or 1629)
		monitor.mark(skin,lane_parts)
	end
	require("lua.bmz_options").add(skin,opening,side,skin.playstart)
	table.insert(skin.scenes,{id='ready',path=asset.path('ready-'..side..'.scene.json'),
		timer=opening.ready_timer(skin.playstart),loop=false})
	table.insert(skin.destination,{id='ready',dst={{x=0,y=0,w=1920,h=1080}}})
	append_all(skin.destination,fullcombo)
	table.insert(skin.destination,{id="pixel",draw=function() return not clock.visible_after(1/60)() end,
		dst={{x=0,y=0,w=1920,h=1080,r=0,g=0,b=0}}})
	if SKINTYPE==0 then
		table.insert(skin.scenes,{id='open-doors',path=asset.path('open.scene.json'),loop=false,
			timer=function() return not opening.visible_after(1/60)() and state.time() or opening.frame_timer() end})
		table.insert(skin.destination,{id='open-doors',dst={{x=0,y=0,w=1920,h=1080}}})
	end
	table.insert(skin.destination,{id="force-end",dst={{x=0,y=0,w=1920,h=1080}}})
	table.insert(skin.destination,{id="pixel",timer=clock.normal_end_timer,loop=334,dst={
		{time=0,x=0,y=0,w=1920,h=1080,r=0,g=0,b=0,a=0},{time=334,a=255}}})
	table.insert(skin.destination,{id="pixel",timer=clock.abort_timer,loop=CLOSE_FADE[2],dst={
		{time=0,x=0,y=0,w=1920,h=1080,r=0,g=0,b=0,a=0},
		{time=CLOSE_FADE[1],a=0},{time=CLOSE_FADE[2],a=255}}})
	local packed=require('lua.data.live_compact_scenes')
	for _,scene in ipairs(skin.scenes) do scene.path=packed[scene.path] or scene.path end
	require('lua.bmz_frame_parts').sync(skin,clock,side)
	display.apply(skin)
	camera.add(skin,clock,camera_anchor,{'hexagon','frame-live'},false)
	local phases=require('lua.data.live_phase_scenes')
	for _,scene in ipairs(skin.scenes) do scene.path=phases[scene.path] or scene.path end
	monitor.apply(skin,g,side)
	if SKINTYPE==0 then
		local lights,rest,at={},{},0
		for _,d in ipairs(skin.destination) do
			if d.id=='keyflash-w' or d.id=='keyflash-b' then lights[#lights+1]=d
			else
				rest[#rest+1]=d
				if d.id=='frame-live' or d.id=='flower' then at=#rest end
			end
		end
		for i,d in ipairs(lights) do table.insert(rest,at+i,d) end
		skin.destination=rest
	end
	require('lua.bmz_hires').apply(skin)
	require('lua.bmz_atlas').apply(skin)
	if SKINTYPE==0 then require('lua.bmz_hub').apply(skin) end
	return skin
end
return {header=header,main=main}
