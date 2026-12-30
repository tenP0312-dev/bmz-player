local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local runtime=require('lua.bmz_runtime')
local gauge={styles={'aeasy','easy','normal','hard','exhard'}}
function gauge.new(clock)
	local self={}
	self.amount = state.once(function()
		return runtime.clamp(math.floor((tonumber(state.gauge()) or 0)/2)*2,0,100)
	end)
	function self.filled(elapsed)
		local tick=math.floor(math.max(0,elapsed or clock.elapsed())*60+1e-6)
		local n=(tick*16807+104729)%2147483647
		n=(n*16807)%2147483647
		return math.max(0,self.amount()-2*(math.floor(n/65536)%4))
	end
	self.revealed=state.once(function() return math.floor(clock.reveal()/2)*2 end)
	function self.timer(background)
		return function()
			if not clock.visible_after(0.3)() then return state.timer_off_value end
			local percent=math.min(background and 100 or self.filled(),self.revealed())
			return state.time()-math.floor((percent+0.5)*1000000/60)
		end
	end
	function self.pulse_timer()
		if not clock.visible_after(0.3)() or clock.ending() then return state.timer_off_value end
		local now=state.time()
		return now-math.floor(now*60/1000000)%90*1000
	end
	return self
end
function gauge.add(skin,clock,side,group)
	local c=gauge.new(clock)
	local right=side=='2p'
	local shown,full=clock.visible_after(0.3),clock.visible_after(1)
	local function edge_timer() return state.time()-c.amount()*1000 end
	local x=right and 1427 or 43
	local native=require('lua.bmz_native')
	for typ,style in ipairs(gauge.styles) do
		for _,background in ipairs({true,false}) do
			local id='gauge-'..(typ-1)..'-'..(background and 1 or 0)
			table.insert(skin.scenes,{id=id,path=asset.path('gauge-'..style..'-'..side..'.scene.json'),
				timer=c.timer(background),loop=false})
			table.insert(skin.destination,{id=id,draw=function() return group()==typ-1 and shown() end,
				dst={{x=x,y=155,w=450,h=30,a=background and 51 or 255}}})
		end
	end
	for typ=5,6 do for inactive=1,0,-1 do
		local id='gauge-'..typ..'-'..inactive
		table.insert(skin.graph,{id=id,src='gauge-bars',x=0,y=typ*64+inactive*32,w=450,h=32,angle=0,
			value=function() return math.floor(4.5*math.min(inactive==1 and 100 or c.filled(),c.revealed()))/450 end})
		table.insert(skin.destination,{id=id,draw=function() return group()==typ and shown() end,
			dst={{x=right and 1877 or 43,y=154,w=right and -450 or 450,h=32}}})
	end
		local id='gauge-edge-host-'..typ
		table.insert(skin.image,{id=id,src='gauge-bars',x=0,y=typ*64,w=9,h=32})
		local tip={}
		for value=2,100,2 do
			local before=(value-2)/2*9
			tip[#tip+1]={time=value,x=right and 1877-before or 43+before,y=154,w=right and -9 or 9,h=32}
		end
		table.insert(skin.destination,{id=id,loop=100,
			timer=edge_timer,
			draw=function()
				local value=c.amount()
				return group()==typ and full() and value>=2 and value<=c.revealed()
			end,dst=tip})
	end
	table.insert(skin.scenes,{id='gauge-special-pulse',path=asset.path('gauge-exhard-'..side..'.scene.json'),timer=c.timer(false),loop=false})
	local points={}
	for tick=0,90 do points[#points+1]={time=tick,x=x,y=155,w=450,h=30,
		a=math.floor(255*math.abs(math.sin(tick*4*math.pi/180))+.5)} end
	table.insert(skin.destination,{id='gauge-special-pulse',timer=c.pulse_timer,loop=90,blend=2,
		draw=function() return group()==4 and shown() and not clock.ending() end,dst=points})
	table.insert(skin.source,{id='gauge-easy-dot',path=asset.path('gauge-easy-dot.png')})
	local tint=state.once(function()
		local kind=group()
		if kind==4 then return 2 end
		if kind>=3 or c.amount()>=(kind==0 and 60 or 80) then return 1 end
		return kind<=1 and 3 or 0
	end)
	for column=0,7 do
		local ids={}
		for index,style in ipairs({'normal','hard','exhard'}) do
			local name='playm_gauge_'..style..'_dot'
			native.image(skin,name)
			local r=native.metadata.sprites[name]
			ids[index]='gauge-edge-'..style..'-'..column
			table.insert(skin.image,{id=ids[index],src='live-hud',x=r.x+column,y=r.y,w=1,h=30})
		end
		ids[4]='gauge-edge-easy-'..column
		table.insert(skin.image,{id=ids[4],src='gauge-easy-dot',x=column,y=0,w=1,h=30})
		local function pixel(value)
			return (right and math.floor(4.5*(100-value)) or math.floor(4.5*(value-2)))+column
		end
		local edge={}
		for value=2,100,2 do edge[#edge+1]={time=value,x=x+pixel(value),y=155,w=1,h=30} end
		for index,id in ipairs(ids) do
		local shifted={}
		for i,pt in ipairs(edge) do shifted[i]={time=pt.time,x=pt.x,y=pt.y,w=pt.w,h=pt.h} end
		table.insert(skin.destination,{id=id,loop=100,
			timer=edge_timer,
			draw=function()
				if tint()~=index-1 then return false end
				local value=c.amount()
				if group()>4 or not full() or value<2 then return false end
				local p=pixel(value)
				return right and p>=math.floor(4.5*(100-c.revealed())) or
					(not right and p<math.floor(4.5*c.revealed()))
			end,dst=shifted})
		end
	end
end
return gauge
