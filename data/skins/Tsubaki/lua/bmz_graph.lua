local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local runtime=require('lua.bmz_runtime')
local meta=require('lua.data.graph_metadata')
local detail=require('lua.data.graph_details_metadata')
local graph={}
local target_names={'TARGET','MY BEST','AAA','AA','A','MAX'}
local rank_names={[-1]='max',[0]='aaa','aa','a','b','c','d','e','f'}
local text_values,text_valid={},{},{}
local function number(id)
	local n=state.number(id)
	return type(n)=='number' and n>=0 and n<2147483647 and n or 0
end
local function text(id,fallback)
	local value=state.text and state.text(id)
	if value~=text_values[id] then
		text_values[id]=value
		text_valid[id]=type(value)=='string' and value:find('%S')~=nil
	end
	return text_valid[id] and value or fallback
end
local function f32(x)
	if x==0 then return 0 end
	local m,e=math.frexp(x)
	return math.ldexp(math.floor(m*16777216+.5)/16777216,e)
end
function graph.height(rate)
	if type(rate)~='number' or rate~=rate then return 0 end
	rate=runtime.clamp(rate,0,1)
	return runtime.clamp(690-math.ceil(f32(f32(1-f32(rate))*690)),0,690)
end
function graph.rank_score(rank)
	return math.floor((number(106)*2*(8-rank)+8)/9)
end
local rank_totals,rank_heights={},{}
function graph.rank_height(rank)
	local maximum=number(106)*2
	if rank_totals[rank]~=maximum then
		rank_totals[rank]=maximum
		rank_heights[rank]=maximum>0 and graph.height(math.floor((maximum*(8-rank)+8)/9)/maximum) or 0
	end
	return rank_heights[rank]
end
function graph.new(clock)
	local self={}
	local mode=runtime.clamp((skin_config and skin_config.option['Graph Comparison'] or 970)-970,0,5)
	local epoch,last_time=nil,nil
	local events,passed_targets={},{}
	local function sync_epoch(now)
		now=now or state.time()
		local current_epoch=clock.timer(now)
		if current_epoch~=epoch or (last_time and now<last_time) then
			events={}; passed_targets={}; epoch=current_epoch
		end
		last_time=now
	end
	local restarts=0
	local epoch_kept=state.once(function()
		local before=events
		sync_epoch()
		if events~=before then restarts=restarts+1 end
		return restarts
	end)
	local function target_passed(score)
		local scores=passed_targets[mode]
		return scores and scores[score]
	end
	local function pass_target(score)
		local scores=passed_targets[mode]
		if not scores then scores={};passed_targets[mode]=scores end
		scores[score]=true
	end
	function self.mode() return mode end
	function self.cycle(direction)
		sync_epoch()
		mode=(mode+(direction or 1))%6
		events.target=nil
		local score=self.target_score()
		if score>0 and number(71)>score then pass_target(score) end
		state.touch()
	end
	function self.target_name()
		if mode~=0 then return target_names[mode+1] end
		local setting=text(3,'TARGET')
		local name=text(1,setting)
		return name=='NO DATA' and setting or name
	end
	function self.target_score()
		if mode==0 then return number(121) end
		if mode==1 then return number(150) end
		return mode==5 and number(106)*2 or graph.rank_score(mode-2)
	end
	function self.target_rate(final,notes)
		if mode==0 then return state.float_number(final and 115 or 114) end
		if mode==1 then return state.float_number(final and 113 or 112) end
		notes=notes or number(106)
		local maximum=2*notes
		if maximum==0 then return 0 end
		local target=mode==5 and maximum or math.floor((maximum*(10-mode)+8)/9)
		local rate=target/maximum
		if final then return rate end
		local past=0
		if state.judge then for j=0,4 do past=past+state.judge(j) end end
		return rate*runtime.clamp(past/notes,0,1)
	end
	local height_rates,height_values={},{}
	function self.height(id)
		local rate=(id==114 or id==115) and self.target_rate(id==115) or state.float_number(id)
		if height_values[id]==nil or rate~=height_rates[id] then
			height_rates[id]=rate; height_values[id]=graph.height(rate)
		end
		return height_values[id]
	end
	function self.difference()
		if mode<2 then
			local delta=state.number(mode==0 and 153 or 152)
			return type(delta)=='number' and delta>-2147483648 and delta<2147483647 and delta or 0
		end
		local score,notes=number(71),number(106)
		return score-math.floor(runtime.clamp(self.target_rate(false,notes),0,1)*2*notes+.0001)
	end
	function self.best_difference()
		local n=state.number(152)
		return type(n)=='number' and n>-2147483648 and n<2147483647 and n or 0
	end
	function self.header()
		return mode==1 and 'gr_gt_jiko' or (mode>=2 and 'gr_gt_pacemaker' or 'tx_target')
	end
	local dj_score,dj_maximum,dj_name,dj_delta
	local function update_dj_level()
		local score,maximum=number(71),2*number(106)
		if score==dj_score and maximum==dj_maximum then return end
		dj_score,dj_maximum=score,maximum
		if maximum==0 then dj_name,dj_delta='f',0;return end
		local rank=runtime.clamp(8-math.floor(score*9/maximum),0,7)
		local lo=rank==7 and 0 or math.ceil(maximum*(8-rank)/9)
		local hi=rank==0 and maximum or math.ceil(maximum*(9-rank)/9)
		if math.abs(score-hi)<math.abs(score-lo) then rank=rank-1;lo=hi end
		dj_name,dj_delta=rank_names[rank],score-lo
	end
	function self.dj_level() update_dj_level();return dj_name,dj_delta end
	function self.dj_name() update_dj_level();return dj_name end
	function self.dj_difference() update_dj_level();return dj_delta end
	function self.has_best() return number(150)>0 end
	function self.has_target() return mode~=1 and self.target_score()>0 end
	function self.row(name)
		if name=='mybest' then return self.has_best() and 0 or nil end
		local prior=self.has_best() and 1 or 0
		if name=='target' then return self.has_target() and prior or nil end
		return number(106)>0 and prior+(self.has_target() and 1 or 0) or nil
	end
	function self.event_timer(name)
		return function()
			epoch_kept()
			local now=state.settled_time()
			if state.timer(41)==state.timer_off_value or clock.ending() then return state.timer_off_value end
			local score=number(71)
			local best,target=number(150),self.target_score()
			if best>0 and score>best and not events.mybest then
				events.mybest=now;events.common=now
			end
			if target>0 and score>target and not target_passed(target) then
				pass_target(target)
				if mode~=1 then events.target=now;events.common=now end
			end
			return events[name] or state.timer_off_value
		end
	end
	function self.rank_timer(rank)
		return function()
			epoch_kept()
			local now=state.settled_time()
			if state.timer(41)==state.timer_off_value or clock.ending() then return state.timer_off_value end
			local threshold=graph.rank_score(rank)
			if threshold>0 and number(71)>=threshold and not events['rank'..rank] then
				events['rank'..rank]=now
			end
			return events['rank'..rank] or state.timer_off_value
		end
	end
	function self.value(id)
		return function()
			local h=self.height(id)
			return h==0 and 0 or math.min(1,(h+.0001)/690)
		end
	end
	function self.phase(id)
		return function()
			local now=state.time()
			local frame=math.floor(math.max(0,clock.elapsed(now))*60)%600
			local gap=690-self.height(id)
			local index=math.floor(frame*2.3-gap-2+.5)%1380
			return now-index*1000
		end
	end
	return self
end
function graph.add(skin,clock,side,controller,battle)
	controller=controller or graph.new(clock)
	local x=require('lua.bmz_layout').get(side,true,skin_config.option).graph
	local effect_x=side=='1p' and 1502 or 0
	local visible=clock.visible_after(1/60)
	local function panel_timer()
		local now=state.time()
		local elapsed=clock.elapsed(now)
		if elapsed<0 then return state.timer_off_value end
		return now-math.ceil(math.min(59,math.floor(elapsed*60))*1000000/60)
	end
	local function scene(id,path)
		table.insert(skin.scenes,{id=id,path=asset.path(path..'.scene.json'),timer=panel_timer,loop=false})
		table.insert(skin.destination,{id=id,draw=visible,dst={{x=x,y=0,w=418,h=1080}}})
	end
	table.insert(skin.source,{id='graph-digits',path=asset.path('graph-digits.png')})
	local function score_digits(name,y,getter,draw)
		for digit=0,4 do
			local place=10^digit
			local id='graph-score-'..name..'-'..digit
			table.insert(skin.value,{id=id,src='graph-digits',x=0,y=0,w=meta.digitWidth*10,h=meta.digitHeight,divx=10,digit=1,
				value=function() return math.floor(getter()/place)%10 end})
			table.insert(skin.destination,{id=id,
				draw=function() return visible() and (not draw or draw()) and (digit==0 or getter()>=place) end,
				dst={{x=x+365-digit*40,y=y,w=36,h=24}}})
		end
	end
	if skin_config.option['Score Graph']==902 then
		scene('graph-panel','graph-panel-battle')
		score_digits('you',1006,function() return number(71) end)
		local function shown() return battle.above_me()~=nil end
		score_digits('ahead',955,function() local a=battle.above_me() return a and a.pace or 0 end,shown)
		table.insert(skin.text,{id='graph-name-ahead',font=1,size=30,align=0,overflow=1,
			outlineColor='000000ff',outlineWidth=1,
			value=function() local a=battle.above_me() return a and 'ゴースト'..(a.top and 'TOP' or a.rank..'位') or '' end})
		table.insert(skin.destination,{id='graph-name-ahead',draw=function() return visible() and shown() end,
			dst={{x=x+10,y=953,w=188,h=26}}})
		scene('graph-entrance','graph-entrance')
		return
	end
	scene('graph-panel','graph-panel-clean')
	table.insert(skin.source,{id='graph-details',path=asset.path('graph-details.png')})
	local registered={}
	local function image(name)
		local id='graph-detail-'..name
		local r=assert(detail.sprites[name],'Missing graph sprite '..name)
		if not registered[id] then
			table.insert(skin.image,{id=id,src='graph-details',x=r.x,y=r.y,w=r.w,h=r.h})
			registered[id]=true
		end
		return id,r
	end
	local function sprite(name,px,top,draw)
		local id,r=image(name)
		table.insert(skin.destination,{id=id,draw=draw or visible,dst={{x=x+px,y=1080-top-r.h,w=r.w,h=r.h}}})
	end
	sprite('gr_p_nowsc',10,873)
	sprite('gr_p_bstsc',211,873)
	sprite('gr_score_tag_2',10,949)
	for _,spec in ipairs({{'player',110,912,function() return text(2,'YOU') end,24,32},
		{'target',110,956,controller.target_name,21,32}}) do
		local name={id='graph-name-'..spec[1],font=1,size=spec[6],align=1,overflow=1,value=spec[4]}
		if spec[1]=='target' then
			name.outlineColor,name.outlineWidth='000000ff',2
			name.shadowColor,name.shadowOffsetX,name.shadowOffsetY='00000080',3,4
		end
		table.insert(skin.text,name)
		table.insert(skin.destination,{id='graph-name-'..spec[1],draw=visible,
			dst={{x=x+spec[2],y=1080-spec[3]-spec[5]+4,w=184,h=spec[5]}}})
	end
	for _,name in ipairs({'gr_gt_jiko','gr_gt_pacemaker','tx_target'}) do
		sprite(name,8,113,function() return visible() and controller.header()==name end)
	end
	local columns=side=='1p' and {79,190,301} or {301,190,79}
	local function bar_detail(part,index,ref)
		local id='graph-'..part..'-'..index
		table.insert(skin.scenes,{id=id,path=asset.path('graph-bar-'..part..'.scene.json'),loop=false,
			timer=function() return state.time()-math.ceil(controller.height(ref)*1000000/60) end})
		table.insert(skin.destination,{id=id,draw=function() return visible() and controller.height(ref)>0 end,
			dst={{x=x+columns[index]-2,y=212,w=94,h=690}}})
	end
	for i,ref in ipairs({110,113,115}) do bar_detail('rog',i,ref) end
	for index,name in ipairs({'aaa','aa','a'}) do
		local rank=index-1
		local id='native-line-'..name
		table.insert(skin.source,{id=id,path=asset.path('graph-line-'..name..'.png')})
		table.insert(skin.image,{id=id,src=id,x=0,y=0,w=410,h=18})
		local points={{time=0,x=x+4,y=208,w=410,h=18},{time=690,y=898}}
		table.insert(skin.destination,{id=id,draw=function() return visible() and number(106)>0 end,
			timer=function() return state.time()-graph.rank_height(rank)*1000 end,loop=690,dst=points})
	end
	for i,spec in ipairs({{'YOU',110,'blue'},{'BEST',112,'green'},{'TARGET',114,'red'}}) do
		local label,ref,color=spec[1],spec[2],spec[3]
		local id='native-graph-'..color
		table.insert(skin.source,{id=id,path=asset.path('graph-bar-'..color..'.png')})
		table.insert(skin.graph,{id=id,src=id,x=0,y=0,w=345,h=690,divx=345,cycle=1380,
			angle=1,timer=controller.phase(ref),value=controller.value(ref)})
		table.insert(skin.destination,{id=id,draw=visible,filter=0,dst={{x=x+columns[i],y=212,w=90,h=690}}})
	end
	for i,ref in ipairs({110,113,115}) do bar_detail('frame',i,ref) end
	score_digits('you',1006,function() return number(71) end)
	score_digits('target',945,controller.target_score)
	skin.customEvents=skin.customEvents or {}
	table.insert(skin.customEvents,{id=1000,action=function(direction) controller.cycle(direction and direction<0 and -1 or 1) end})
	table.insert(skin.image,{id='graph-comparison-button',src=0,x=0,y=0,w=1,h=1,click=1000})
	table.insert(skin.destination,{id='graph-comparison-button',draw=visible,
		dst={{x=x+10,y=93,w=196,h=38,r=0,g=0,b=0,a=1}}})
	table.insert(skin.source,{id='graph-difference',path=asset.path('live-graph-difference.png')})
	for _,name in ipairs({'mybest','target','djlevel'}) do
		local getter=name=='mybest' and controller.best_difference or (name=='target' and controller.difference or
			controller.dj_difference)
		local function row_visible() return visible() and controller.row(name)~=nil end
		local function row_timer()
			return state.time()-((controller.row(name) or 0)*2+(math.abs(getter())>=10000 and 1 or 0))*1000
		end
		local function row_destination(id,px,py,w,h,draw,digits)
			local points={}
			for row=0,2 do for extended=0,1 do
				local dw=digits and (extended==1 and 19.2 or 24) or w
				points[#points+1]={time=row*2+extended,x=x+(digits and 380-digits*dw or px),
					y=215+row*22+py,w=dw,h=h}
			end end
			table.insert(skin.destination,{id=id,draw=function() return row_visible() and (not draw or draw()) end,
				timer=row_timer,loop=5,dst=points})
		end
		if name=='djlevel' then
			for _,rank in ipairs({'max','aaa','aa','a','b','c','d','e','f'}) do
				row_destination(image('dj_level_'..rank),66,0,200,20,function() return controller.dj_name()==rank end)
			end
		else row_destination(image('tx_'..name),150,0,116,20) end
		for _,sign in ipairs({'plus','minus_m'}) do
			row_destination(image('gr_sabun_'..sign),267,1,18,18,
				function() return (getter()<0)==(sign=='minus_m') end)
		end
		for bank=0,1 do
			local id='graph-delta-'..name..'-'..bank
			table.insert(skin.value,{id=id,src='graph-difference',x=0,y=bank*20,w=240,h=20,divx=10,
				digit=5,padding=0,align=0,space=0,value=function() return math.floor(math.abs(getter())) end})
			row_destination(id,0,0,24,20,function() return (getter()<0)==(bank==1) end,5)
		end
	end
	for _,name in ipairs({'common','mybest','target'}) do
		local id='graph-update-'..name
		table.insert(skin.scenes,{id=id,path=asset.path(id..'.scene.json'),timer=controller.event_timer(name),loop=false})
		table.insert(skin.destination,{id=id,draw=visible,dst={{x=x,y=0,w=418,h=1080,clip_x=x,clip_y=0,clip_w=418,clip_h=1080}}})
	end
	for i,rank in ipairs({'a','aa','aaa'}) do
		local id='graph-rank-'..rank
		table.insert(skin.scenes,{id=id,path=asset.path('live-rank-'..rank..'.scene.json'),timer=controller.rank_timer(3-i),loop=false})
		table.insert(skin.destination,{id=id,draw=visible,dst={{x=x,y=0,w=418,h=1080,clip_x=x,clip_y=0,clip_w=418,clip_h=1080}}})
	end
	scene('graph-entrance','graph-entrance')
end
return graph
