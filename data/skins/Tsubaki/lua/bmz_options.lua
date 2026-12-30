local asset=require('lua.bmz_asset')
local state = require('lua.bmz_state')
local runtime = require("lua.bmz_runtime")
local options = {}
local off = state.timer_off_value
local TIPS_FRAMES=270
function options.instruction_kind()
	if not state.option(173) or not state.event_index then return 'speed' end
	local mode=state.event_index(308)
	return mode==2 and 'hcn' or (mode==1 and 'cn' or 'speed')
end
local function number(id)
	local n = state.number(id)
	return type(n)=="number" and n>=0 and n<2147483647 and n or 0
end
function options.new(clock,frames,playstart)
	local self = {}
	local epoch, previous, evaluated = off, nil, nil
	local frame, pressed = 0, false
	self.update = state.once(function()
		local now = state.time()
		local current_epoch = clock.timer(now)
		if epoch~=current_epoch or (evaluated and now<evaluated) then
			epoch,previous,evaluated=current_epoch,nil,nil
			frame,pressed=0,false
		end
		if now==evaluated then return frame end
		evaluated=now
		if current_epoch==off or clock.elapsed(now)<1 or clock.ending() then
			frame,pressed,previous=0,false,now
			return frame
		end
		local held=state.option(270)
		if held~=pressed then
			pressed,previous=held,now
			frame=runtime.clamp(frame+(held and 2 or -2),0,15)
		elseif previous then
			local steps=math.floor((now-previous)*60/1000000+1e-7)
			if steps>0 then
				frame=runtime.clamp(frame+(held and 2 or -2)*steps,0,15)
				previous=previous+steps*1000000/60
			end
		else previous=now end
		return frame
	end)
	function self.held() self.update(); return pressed end
	self.panel_visible=state.once(function() return self.update()>0 end)
	function self.index_timer(index)
		return state.time()-math.ceil(index*1000000/60)
	end
	function self.panel_timer() return self.index_timer(self.update()) end
	self.tips_running=state.once(function()
		return clock.visible_after(0)() and not clock.visible_after((frames or 480)/60)()
			and not clock.ending() and state.timer(41)==off
	end)
	function self.tips_timer()
		local total=frames or 480
		if not self.tips_running() then return off end
		if total==TIPS_FRAMES then return clock.timer() end
		local elapsed=clock.elapsed()
		local index=math.floor(elapsed*60+1e-7)
		local ready_at=math.max(0,(playstart or 5000)/1000-1.5)
		if elapsed>=ready_at then index=math.max(index,total-5+math.floor((elapsed-ready_at)*60+1e-7)) end
		return index<total and self.index_timer(index) or off
	end
	local seen,changed_at,level,level_at
	function self.opacity_timer()
		local now=state.time()
		if level_at==now then return now-level end
		local values=number(14)..'/'..number(314)..'/'..number(315)..'/'..number(310)..'/'..number(311)
		if seen and seen~=values then changed_at=now end
		seen=values
		local adjusting=self.held() or (changed_at and now>=changed_at and now-changed_at<500000)
		if not level or now<level_at then level=150000 end
		local step=level_at and now>level_at and now-level_at or 0
		level=runtime.clamp(level+(adjusting and -step or step),0,150000)
		level_at=now
		return now-level
	end
	function self.hs100() return runtime.clamp(number(310)*100+number(311),0,9999) end
	function self.green() return runtime.clamp(number(313),0,9999) end
	function self.minimum() return runtime.clamp(number(1325),0,9999) end
	function self.maximum() return runtime.clamp(number(1321),0,9999) end
	function self.range_visible()
		local minimum=self.minimum()
		if minimum<=0 then return false end
		local maximum=self.maximum()
		return maximum>0 and minimum~=maximum
	end
	function self.digit_timer(getter,place)
		return function()
			return self.index_timer(math.floor(getter()/place)%10*16+self.update())
		end
	end
	function self.slider_timer()
		local hs=self.hs100()/100
		local pixel=math.floor(runtime.clamp((hs-.5)/(10-.5)*264,0,264))
		return self.index_timer(pixel*16+self.update())
	end
	return self
end
function options.tip()
	if state.option(173) and skin_config.option['LN Press Judge']~=11651 then return 'ln' end
	return ({'battle','ghost','onebass'})[number(1930)%3+1]
end
function options.add(skin,clock,side,playstart)
	local controller=options.new(clock,TIPS_FRAMES,playstart)
	local meta=require("lua.data.options_metadata")[side]
	local function scene(id,stem,timer,visible,destination)
		table.insert(skin.scenes,{id=id,path=asset.path(stem..".scene.json"),timer=timer,loop=false})
		local d={id=id,draw=visible,dst={{x=0,y=0,w=1920,h=1080}}}
		for k,v in pairs(destination or {}) do d[k]=v end
		table.insert(skin.destination,d)
	end
	if skin_config.option["Start Instructions"]~=951 then
		local x=side=='2p' and 1399 or 61
		for _,name in ipairs({'ln','battle','ghost','onebass'}) do
			table.insert(skin.scenes,{id='options-tips-'..name,path=asset.path('tips-'..name..'.scene.json'),
				timer=controller.tips_timer,loop=false})
			table.insert(skin.destination,{id='options-tips-'..name,timer=controller.opacity_timer,loop=150,
				draw=function() return controller.tips_running() and options.tip()==name end,
				dst={{time=0,x=x,y=449,w=460,h=368,a=128},{time=150,a=255}}})
		end
	end
	if skin_config.option["Speed Panel"]==961 then return end
	scene("options-panel","options-panel-"..side,controller.panel_timer,controller.panel_visible)
	local fields={}
	for name in pairs(meta.fields) do table.insert(fields,name) end
	table.sort(fields)
	local hsplace={spd_10_00=1000,spd_01_00=100,spd_00_10=10,spd_00_01=1}
	for _,name in ipairs(fields) do
		local getter,place,visible
		if hsplace[name] then
			getter,place=controller.hs100,hsplace[name]
			visible=function() return controller.panel_visible() and (place~=1000 or getter()>=1000) end
		else
			getter=name:find("hidsud_min_") and controller.minimum or
				(name:find("hidsud_max_") and controller.maximum or controller.green)
			place=tonumber(name:match("_(%d+)$"))
			local four=name:find("_0%d%d%d$") or name:find("_1000$")
			local range=name:find("hidsud_min_") or name:find("hidsud_max_")
			visible=function()
				if not controller.panel_visible() then return false end
				local value=getter()
				if value<=0 then return false end
				if range then return controller.range_visible() and (place==1 or value>=place) end
				return ((value>=1000)==(not not four)) and (place==1 or value>=place)
			end
		end
		scene("options-"..name,"options-"..side.."-"..name,controller.digit_timer(getter,place),visible)
	end
	scene("options-time-label","options-"..side.."-tx_notes_time",controller.panel_timer,
		function() return controller.panel_visible() and controller.green()>0 end)
	scene("options-range-separator","options-"..side.."-hidsud_of",controller.panel_timer,
		function() return controller.panel_visible() and controller.range_visible() end)
	scene("options-slider","options-slider-"..side,controller.slider_timer,
		function()
			if not controller.panel_visible() then return false end
			local hs=controller.hs100()
			return hs>=50 and hs<=1000
		end)
end
return options
