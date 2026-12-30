local asset=require('lua.bmz_asset')
local state = require('lua.bmz_state')
local effects = {}
local function timer(base,lane) return lane==8 and base or base+lane end
local function lanes(w,b,s) return {w,b,w,b,w,b,w,s} end
local group=state.once(function()
	local t=tonumber(state.gauge_type()) or 2
	if t==6 then return 6 elseif t==7 then return 6 elseif t==8 then return 5 end
	return math.max(0,math.min(5,t))
end)
function effects.add(skin,g,clock,side)
	local off=state.timer_off_value
	local entered=clock.visible_after(50/60)
	local options=skin_config.option or {}
	local k=g.k or 1
	local bomb={path='exp00',width=256,height=232,frames=10}
	local bomb_op=options['Bomb Size']
	local bomb_scale=(bomb_op and bomb_op>=11201 and bomb_op<=11220) and (bomb_op-11200)/10 or 1
	local beam_suffix={[11301]='_short',[11302]='_veryshort',[11303]='_long'}
	local bsuffix=beam_suffix[options['Key Beam Length']] or ''
	local function source(id,path) table.insert(skin.source,{id=id,path=asset.path(path)}) end
	source("hcn-native","hcn-native.png")
	source("hcn-pulse","hcn-pulse-native.png")
	source("cn-native","cn-native.png")
	source("cn-pulse","cn-pulse-native.png")
	source("pg","judge-pg-native.png")
	source("combo","judge-digits-native.png")
	source("gauge-bars","gauge-bars-native.png")
	source("keyflash","keybeam.png")
	table.insert(skin.image,{id="keyflash-w",src="keyflash",x=277,y=1,w=60,h=90})
	table.insert(skin.image,{id="keyflash-b",src="keyflash",x=369,y=1,w=48,h=74})
	for _, name in ipairs({"judge_great_yellow","judge_good","judge_bad","judge_poor"}) do source(name,name..".png") end
	table.insert(skin.source,{id="mine",path=asset.path("assets/base/mine.png")})
	table.insert(skin.image,{id="mine-w",src="mine",x=99,y=23,w=27,h=8})
	table.insert(skin.image,{id="mine-b",src="mine",x=127,y=23,w=21,h=8})
	table.insert(skin.image,{id="mine-s",src="mine",x=50,y=23,w=46,h=8})
	skin.note.mine=lanes("mine-w","mine-b","mine-s")
	for row,c in ipairs({{"w",52},{"b",40},{"s",90}}) do
		for index,name in ipairs({"idle","start","end"}) do
			table.insert(skin.image,{id="cn-"..name.."-"..c[1],src="cn-native",
				x=(index-1)*90,y=(row-1)*24,w=c[2],h=24})
		end
		table.insert(skin.image,{id="cn-active-"..c[1],src="cn-pulse",x=0,y=(row-1)*24,
			w=c[2]*2,h=24,divx=2,timer=clock.source_phase(8,2),cycle=2000})
		for index,name in ipairs({"idle","pulse1","pulse2","cut1","cut2","start","end"}) do
			table.insert(skin.image,{id="hcn-"..name.."-"..c[1],src="hcn-native",
				x=(index-1)*90,y=(row-1)*24,w=c[2],h=24})
		end
		for _, mode in ipairs({{"active",{"pulse1","pulse2"},8},{"cut",{"cut1","cut2"},2}}) do
			local phase_frames=mode[3]
			table.insert(skin.image,{id="hcn-"..mode[1].."-"..c[1],src="hcn-pulse",
				x=0,y=(row-1)*24+(mode[1]=="cut" and 72 or 0),w=c[2]*2,h=24,divx=2,
				timer=clock.source_phase(phase_frames,2),cycle=2000})
		end
	end
	skin.note.lnstart=lanes("cn-start-w","cn-start-b","cn-start-s")
	skin.note.lnend=lanes("cn-end-w","cn-end-b","cn-end-s")
	skin.note.lnbody=lanes("cn-idle-w","cn-idle-b","cn-idle-s")
	skin.note.lnbodyActive=lanes("cn-active-w","cn-active-b","cn-active-s")
	skin.note.lnactive=skin.note.lnbodyActive
	skin.note.hcnstart=lanes("hcn-start-w","hcn-start-b","hcn-start-s")
	skin.note.hcnend=lanes("hcn-end-w","hcn-end-b","hcn-end-s")
	skin.note.hcnbody=lanes("hcn-idle-w","hcn-idle-b","hcn-idle-s")
	skin.note.hcnbodyActive=lanes("hcn-active-w","hcn-active-b","hcn-active-s")
	skin.note.hcnbodyReactive=skin.note.hcnbodyActive
	skin.note.hcnbodyMiss=lanes("hcn-cut-w","hcn-cut-b","hcn-cut-s")
	skin.note.hcnactive=skin.note.hcnbodyActive
	skin.note.hcnreactive=skin.note.hcnbodyReactive
	skin.note.hcndamage=skin.note.hcnbodyMiss
	local function scene(destinations,id,path,scene_timer,w,h,x,y,offsets,draw)
		table.insert(skin.scenes,{id=id,path=asset.path(path..".scene.json"),
			timer=scene_timer,loop=false})
		table.insert(destinations,{id=id,offsets=offsets,draw=draw,
			dst={{x=x,y=y,w=w,h=h}}})
	end
	local colors={"siro","ao","siro","ao","siro","ao","siro","scr"}
	local exp_centers = side=="1p" and {195,243,291,339,387,433,484,120}
		or {1437,1488,1536,1584,1633,1680,1728,1801}
	for lane=1,8 do
		local key_on,key_off=timer(100,lane),timer(120,lane)
		local beam_timer=clock.beam_timer(key_on,key_off,lane==8)
		local name=lane==8 and "beam_turn" or (colors[lane]=="ao" and "beam_black" or "beam_white")
		scene(skin.destination,"beam-"..lane,bsuffix=='' and name or "live-custom-beam00"..bsuffix.."-"..name,beam_timer,
			g.notes_w[lane],724,g.notes_x[lane],g.lane_y-1,{3,40})
	end
	for lane=1,7 do
		local black=colors[lane]=="ao"
		local w,h=black and 48 or 60,black and 74 or 90
		local drop=black and 0 or 7
		local on_id,off_id=timer(100,lane),timer(120,lane)
		table.insert(skin.destination,{id=black and "keyflash-b" or "keyflash-w",blend=2,
			draw=function()
				local on,released=state.timer(on_id),state.timer(off_id)
				return on~=off and (released==off or on>released) and entered()
			end,dst={{x=g.notes_x[lane]+g.notes_w[lane]/2-w/2,y=g.lane_y-h-drop,w=w,h=h}}})
	end
	table.insert(skin.destination,{id="notes",offset=30,draw=clock.visible_after(50/60)})
	local hits,foreground={},{}
	for lane=1,8 do
		local center,y=exp_centers[lane],360
		local hold,active,damage=timer(70,lane),timer(250,lane),timer(270,lane)
		local function ordinary_hold() return state.timer(active)==off and state.timer(damage)==off end
		local bw,bh=bomb.width*bomb_scale,bomb.height*bomb_scale
		scene(hits,"exp-"..lane,bomb.path,clock.effect_timer(timer(50,lane),bomb.frames,false),
			bw,bh,center-bw/2,y-bh/2,{3,41})
		local idlew,idleh=(lane==8 and 100 or 144)*bomb_scale,(lane==8 and 84 or 150)*bomb_scale
		for _,event in ipairs({hold,active,damage}) do
			scene(hits,"idle-"..lane.."-"..event,"lnote00_lo_"..colors[lane],
				clock.effect_timer(event,27,false),idlew,idleh,center-idlew/2,y-idleh/2,{3,41},
				event==hold and ordinary_hold or nil)
		end
		local pw,ph=lane==8 and 100 or 190,lane==8 and 84 or 160
		scene(hits,"push-"..lane,"lnote00_lo_"..colors[lane].."_push",
			clock.effect_timer(hold,25,true),pw,ph,center-pw/2,y-ph/2,{3},ordinary_hold)
		local hw=lane==8 and 300 or 450
		scene(hits,"hcn-push-"..lane,"lnote00_lo_"..colors[lane].."2_push",
			clock.effect_timer(active,25,true),hw,hw,center-hw/2,y-hw/2,{3})
		scene(hits,"hcn-break-"..lane,"notes_break",clock.effect_timer(damage,26,true),
			300,300,center-150,y-150,{3})
	end
	local fc={frames={['1p']=150,['2p']=150},paths={['1p']='bloom-1p',['2p']='bloom-2p'}}
	if fc then
		local frames=fc.frames[side]
		scene(foreground,"fullcombo",fc.paths[side],clock.effect_timer(48,frames,false,true),
			1920,1080,0,0,{3,75})
	end
	local labels={"pg","judge_great_yellow","judge_good","judge_bad","judge_poor","judge_poor"}
	local widths={250,250,204,160,204,204}
	skin.judge={{id="judge",index=0,shift=true,images={},numbers={}}}
	local judge=skin.judge[1]
	for index,id in ipairs(labels) do
		table.insert(skin.image,{id="label-"..index,src=id,x=0,y=0,w=widths[index],
			h=index==1 and 300 or 100,divy=index==1 and 3 or 1,
			timer=index==1 and clock.judge_phase or nil,cycle=index==1 and 3000 or 0})
		table.insert(skin.value,{id="combo-"..index,src="combo",x=0,y=index==1 and 0 or 300,
			w=740,h=index==1 and 300 or 100,divx=10,divy=index==1 and 3 or 1,digit=6,
			space=-math.floor(19*k+.5),ref=75,timer=index==1 and clock.judge_phase or nil,cycle=index==1 and 3000 or 0})
		local function points(x,y,w,h)
			local result={{time=0,x=x,y=y,w=w,h=h,a=230}}
			if index~=1 then
				for tick=1,29 do
					local alpha=((30-tick)%5)<2 and 230 or 0
					local t=math.floor(tick*1000/60+.5)
					table.insert(result,{time=t-1,a=result[#result].a})
					table.insert(result,{time=t,a=alpha})
				end
			end
			table.insert(result,{time=499,a=result[#result].a})
			table.insert(result,{time=500,a=0})
			return result
		end
		table.insert(judge.images,{id="label-"..index,timer=46,loop=-1,offsets={3,32},
			dst=points(g.judge_center-widths[index]*k/2,357+108*k,widths[index]*k,100*k)})
		table.insert(judge.numbers,{id="combo-"..index,timer=46,loop=-1,offsets={3,32},
			dst=points((widths[index]+6*19/2)*k,0,74*k,100*k)})
	end
	local LN_PRESS,LN_ALPHA,LN_TIME,COMBO=20740,110,500,104
	local ln_enabled=SKINTYPE==0 and options["LN Press Judge"]~=11651
	local ln_label=options["Judge Label Display"]~=15041
	local ln_combo=options["Combo Display"]~=15043
	local ln_press_shown=state.once(function()
		if not ln_enabled then return false end
		local press,judged=state.timer(LN_PRESS),state.timer(46)
		if press==off or judged~=off and press<=judged+30000 then return false end
		if state.settled_time()-press>=LN_TIME*1000 then return false end
		return state.time()-press<LN_TIME*1000
	end)
	local function ln_digits(index)
		local combo=tonumber(state.number(COMBO)) or 0
		return index<=3 and combo>0 and #tostring(math.floor(combo)) or 0
	end
	if ln_enabled then
		for index=1,5 do
			local pg=index==1
			local phase=pg and clock.source_phase(2,3) or nil
			local label="ln-label-"..index
			table.insert(skin.image,{id=label,src=labels[index],x=0,y=0,w=widths[index],
				h=pg and 300 or 100,divy=pg and 3 or 1,timer=phase,cycle=pg and 3000 or 0})
			for digits=0,index<=3 and 6 or 0 do
				local function shown()
					return entered() and ln_press_shown() and state.number(LN_PRESS)==index
						and ln_digits(index)==digits
				end
				local x=g.judge_center-widths[index]*k/2-math.floor(55*k*digits/2)
				if ln_label then
					table.insert(foreground,{id=label,offsets={3,32},draw=shown,
						dst={{x=x,y=357+108*k,w=widths[index]*k,h=100*k,a=LN_ALPHA}}})
				end
				if ln_combo and digits>0 then
					local id="ln-combo-"..index.."-"..digits
					table.insert(skin.value,{id=id,src="combo",x=0,y=pg and 0 or 300,w=740,
						h=pg and 300 or 100,divx=10,divy=pg and 3 or 1,digit=digits,align=0,
						space=-math.floor(19*k+.5),ref=COMBO,timer=phase,cycle=pg and 3000 or 0})
					table.insert(foreground,{id=id,offsets={3,32},draw=shown,
						dst={{x=x+widths[index]*k,y=357+108*k,w=74*k,h=100*k,a=LN_ALPHA}}})
				end
			end
		end
	end
	table.insert(foreground,{id="judge",draw=function() return entered() and not ln_press_shown() end})
	for _,d in ipairs(hits) do table.insert(foreground,d) end
	require('lua.bmz_gauge').add(skin,clock,side,group)
	return foreground
end
return effects
