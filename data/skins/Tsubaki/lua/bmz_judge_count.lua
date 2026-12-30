local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local runtime=require('lua.bmz_runtime')
local count={}
local count_numbers={425,423,424}
local floor=math.floor
count.rows={'pg','gr','gd','bd','pr','cb','fs','sl'}
function count.total(row)
	local n
	if row<=4 then n=state.judge and state.judge(row-1) or 0
	elseif row==5 then n=state.judge and (state.judge(4)+state.judge(5)) or 0
	else n=state.number(count_numbers[row-5]) end
	n=tonumber(n) or 0
	if n<=0 then return 0 end
	if n>=9999 then return 9999 end
	return floor(n)
end
function count.origin(side,graph,options)
	local x=graph and (side=='1p' and 531 or 1109) or (side=='1p' and 291 or 1349)
	return x+require('lua.bmz_layout').get(side,graph,options).center,graph and 920 or 923
end
function count.slide(tick)
	return 300-math.floor(300*math.sin(math.pi*.5*runtime.clamp((tick-60)/30,0,1)))
end
function count.add(skin,clock,side)
	local fields=require('lua.data.judge_display_metadata').panels[side]
	local x,y=count.origin(side,(skin_config.option['Score Graph'] or 900)~=900,skin_config.option)
	local function timer()
		local now=state.time()
		local elapsed=clock.elapsed(now)
		if elapsed<1 or clock.ending() then return state.timer_off_value end
		local tick=elapsed>=1.5 and 90 or floor(elapsed*60+1e-6)
		return now-tick*1000
	end
	local function destination(id,r)
		local points={}
		for frame=60,90 do points[#points+1]={time=frame,x=x+r.x,y=1080-y-r.y-r.h-count.slide(frame),w=r.w,h=r.h} end
		table.insert(skin.destination,{id=id,timer=timer,loop=90,offset=42,dst=points})
	end
	table.insert(skin.source,{id='judge-display-panel',path=asset.path('judge-display-'..side..'.png')})
	table.insert(skin.image,{id='judge-display-panel',src='judge-display-panel',x=0,y=0,w=280,h=142})
	destination('judge-display-panel',{x=0,y=0,w=280,h=142})
	for row,prefix in ipairs(count.rows) do
		local id='judge-count-'..row
		local r=fields[prefix..'_1000']
		table.insert(skin.value,{id=id,src='live-judge-digits',x=0,y=0,w=140,h=14,divx=10,
			digit=4,padding=0,align=0,space=0,value=function() return count.total(row) end})
		destination(id,r)
	end
	local bx=fields.judge_bar.x
	local last_adjust,adjust_text
	table.insert(skin.text,{id='judge-adjust-ms',font=1,size=16,align=1,
		value=function()
			local n=state.number(12)
			if n~=last_adjust or not adjust_text then last_adjust=n;adjust_text=string.format('%+d ms',n) end
			return adjust_text
		end})
	destination('judge-adjust-ms',{x=bx+38,y=64,w=76,h=16})
end
return count
