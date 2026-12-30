local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local native=require('lua.bmz_native')
local detail={}
detail.positions={['1p']={{246,496},{532,536},{532,668}},['2p']={{1579,496},{1325,536},{1325,668}}}
function detail.add(skin,clock,side,count_x,count_y,ghost)
	local mode=skin_config.option['Judge Detail'] or 910
	local position=math.max(1,math.min(3,(skin_config.option['Judge Detail Position'] or 990)-989))
	local original=detail.positions[side][position]
	local p={original[1],original[2]}
	if ghost and ghost.combined then p[1]=p[1]+90 end
	local ghosts=require('lua.bmz_ghost')
	local on_graph=ghosts.on_graph(position)
	if on_graph then p[1]=p[1]+ghosts.graph_shift(side,20) end
	if position~=1 and ghosts.stacked and (skin_config.option['Ghost Position'] or 987)-986==position then p[2]=p[2]+66 end
	if mode==912 or skin_config.option['Judge Count']==906 then
		table.insert(skin.source,{id='live-judge-digits',path=asset.path('live-judge-digits.png')})
	end
	local function judge_timer()
		if not clock.visible_after(50/60)() or clock.ending() then return state.timer_off_value end
		return state.timer(46)
	end
	local function plate(op)
		if not on_graph then return end
		local id='live-judge-plate'
		if not op or op[1]==1242 then table.insert(skin.image,{id=id,src=0,x=0,y=0,w=8,h=8}) end
		table.insert(skin.destination,{id=id,timer=judge_timer,loop=-1,offsets={3,33},op=op,
			dst={{time=0,x=p[1]-4,y=1080-p[2]-25,w=72,h=28,r=0,g=0,b=0,a=175},{time=499},{time=500,a=0}}})
	end
	if mode==911 then
		for _,spec in ipairs({{'fast',1242},{'slow',1243}}) do
			local id=native.image(skin,spec[1])
			plate({spec[2]})
			table.insert(skin.destination,{id=id,timer=judge_timer,loop=-1,offsets={3,33},op={spec[2]},
				dst={{time=0,x=p[1],y=1080-p[2]-22,w=64,h=22},{time=499},{time=500,a=0}}})
		end
	elseif mode==912 then
		plate()
		table.insert(skin.value,{id='live-judge-ms',src='live-judge-digits',x=0,y=0,w=168,h=28,divx=12,divy=2,
			digit=4,ref=525,space=0})
		table.insert(skin.destination,{id='live-judge-ms',timer=judge_timer,loop=-1,offsets={3,33},
			dst={{time=0,x=p[1]+4,y=1080-p[2]-18,w=14,h=14},{time=499},{time=500,a=0}}})
	end
	if skin_config.option['Judge Count']==906 then
		require('lua.bmz_judge_count').add(skin,clock,side)
	end
end
return detail
