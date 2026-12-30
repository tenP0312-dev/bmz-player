local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local ghost={}
local BATTLE_NEXT=11626
local BATTLE_RANK=11627
ghost.positions={['1p']={{240,490},{529,568},{529,700}},['2p']={{1573,490},{1290,568},{1290,700}}}
function ghost.on_graph(position)
	local opt=skin_config.option
	return position~=1 and (opt['Score Graph'] or 900)>=901 and opt['Graph Position']==996
end
function ghost.graph_shift(side,inset)
	local past=skin_config.option['Score Graph']==902 and 418 or 0
	return side=='1p' and inset+past or -inset-past
end
local function add_one(skin,clock,side,graph,mode,yoff,suffix,battle)
	local opt=skin_config.option
	local position=math.max(1,math.min(3,(opt['Ghost Position'] or 987)-986))
	local detail=opt['Judge Detail'] or 910
	local configured=skin_config.offset and skin_config.offset['Judge Detail offset']
	local compact_digits=not configured or (tonumber(configured.w) or 0)==0
	local combined=position==1 and (opt['Judge Detail Position'] or 990)==990 and (detail==911 or detail==912)
	local point=ghost.positions[side][position]
	local x,y=point[1]-(combined and 40 or 0),point[2]+yoff
	if (mode==979 or type(mode)=='string') and position==1 then x=math.max(x,(side=='1p' and 75 or 1413)+125) end
	if (mode==979 or type(mode)=='string') and position~=1 and side=='1p' then x=x+125 end
	local on_graph=ghost.on_graph(position)
	if on_graph then x=x+ghost.graph_shift(side,30) end
	local function valid(n)
		return type(n)=='number' and n==n and n>-2147483648 and n<2147483647
	end
	local delta=state.once(function()
		local n,available
		if mode==979 or type(mode)=='string' then
			local notes,score=state.number(106),state.number(71)
			if not valid(notes) or notes<=0 or not valid(score) or score<0 then return nil end
			if type(mode)=='string' then
				local rate=({aaa=8/9,aa=7/9,a=6/9,max=1,['max-']=17/18})[mode]
				local past=0
				if state.judge then for j=0,4 do past=past+state.judge(j) end end
				n=score-math.floor(rate*2*math.min(past,notes))
			else
				local _,difference=graph.dj_level()
				n=difference
			end
			available=true
		elseif mode==BATTLE_NEXT or mode==BATTLE_RANK then
			n=state.ir_ranking_count and battle.next_difference() or nil
			available=n~=nil
		elseif mode==978 then
			local best=graph.has_best()
			n=state.number(best and 152 or 153)
			local target=state.number(121)
			available=best or (valid(target) and target>0)
		else
			local ref=graph.mode()==0 and 153 or graph.mode()==1 and 152 or nil
			if ref then n=state.number(ref) else n=graph.difference() end
			available=graph.mode()==1 and graph.has_best() or (graph.mode()~=1 and graph.target_score()>0)
		end
		return available and valid(n) and n or nil
	end)
	local visible=state.once(function()
		local play=state.timer(41)
		if not clock.visible_after(50/60)() or play==state.timer_off_value or clock.ending() or delta()==nil then return false end
		if position==1 then
			local judge=state.timer(46)
			if judge==state.timer_off_value or judge<play or state.settled_time()-judge>=500000 then return false end
			return state.time()>=judge
		end
		return true
	end)
	local function plate(left,width,shown)
		if not on_graph then return end
		table.insert(skin.image,{id='ghost-plate'..suffix,src=0,x=0,y=0,w=8,h=8})
		table.insert(skin.destination,{id='ghost-plate'..suffix,offsets={3,33},draw=shown or visible,
			dst={{x=left-4,y=1080-y-7-23,w=width+8,h=26,r=0,g=0,b=0,a=175}}})
	end
	if mode==BATTLE_RANK then
		local gap,cell=3,22
		local rank=state.once(function() return math.min(99999,state.ir_ranking_count and battle.my_rank() or 0) end)
		local labels='ghost-battle-kanji'..suffix
		table.insert(skin.source,{id=labels,path=asset.path('ghost-rank-kanji.png')})
		local function label(name,x,w)
			local id='ghost-battle-'..name..suffix
			table.insert(skin.image,{id=id,src=labels,x=x,y=0,w=w,h=40})
			return id
		end
		local before,after=label('now',0,112),label('place',112,56)
		table.insert(skin.source,{id='ghost-battle-digits'..suffix,path=asset.path('live-ghost-digits.png')})
		for place=0,4 do
			table.insert(skin.value,{id='ghost-battle-digit-'..place..suffix,src='ghost-battle-digits'..suffix,
				x=0,y=0,w=220,h=20,divx=10,digit=1,padding=1,
				value=function() return math.floor(rank()/10^place)%10 end})
		end
		for count=1,5 do
			local function shown()
				local n=rank()
				return n>=(count==1 and 0 or 10^(count-1)) and n<10^count and visible()
			end
			local function add(id,px,y,w,h)
				table.insert(skin.destination,{id=id,offsets={3,33},draw=shown,dst={{x=px,y=y,w=w,h=h}}})
			end
			local width=28*3+gap+cell*count
			local px=x+48-width/2
			if combined and yoff==0 then px=math.min(px,point[1]+92-width) end
			if position~=1 then px=side=='1p' and x-7 or x+103-width end
			plate(px,width,shown)
			local row=1080-y-7-20
			add(before,px,row,56,20)
			px=px+56+gap
			for place=count-1,0,-1 do
				add('ghost-battle-digit-'..place..suffix,px,row,cell,20)
				px=px+cell
			end
			add(after,px,row,28,20)
		end
		return {combined=combined,visible=visible,delta=delta}
	end
	plate(mode==979 and x-125 or x-7,mode==979 and 236 or 110)
	if mode==979 then
		local meta=require('lua.data.graph_details_metadata').sprites
		table.insert(skin.source,{id='ghost-rank-labels'..suffix,path=asset.path('graph-details.png')})
		for _,rank in ipairs({'max','aaa','aa','a','b','c','d','e','f'}) do
			local r=meta['dj_level_'..rank]
			local id='ghost-rank-'..rank..suffix
			table.insert(skin.image,{id=id,src='ghost-rank-labels'..suffix,x=r.x+r.w-114,y=r.y,w=114,h=20})
			table.insert(skin.destination,{id=id,offsets={3,33},
				draw=function() return visible() and mode~='max-' and (type(mode)=='string' and mode or graph.dj_level())==rank end,
				dst={{x=x-125,y=1080-y-7-20,w=114,h=20}}})
		end
		table.insert(skin.source,{id='ghost-level-digits'..suffix,path=asset.path('live-graph-difference.png')})
		for _,sign in ipairs({'plus','minus','minus_m'}) do
			local r=meta['gr_sabun_'..sign]
			local id='ghost-level-sign-'..sign..suffix
			table.insert(skin.image,{id=id,src='ghost-rank-labels'..suffix,x=r.x,y=r.y,w=r.w,h=r.h})
			table.insert(skin.destination,{id=id,offsets={3,33},draw=function()
				local selected=(delta() or 0)>=0 and 'plus' or (opt['Ghost Color']==994 and 'minus' or 'minus_m')
				return visible() and selected==sign
			end,dst={{x=x-7,y=1080-y-7-19,w=18,h=18}}})
		end
		local function amount() return math.min(99999,math.abs(delta() or 0)) end
		if compact_digits then
			for row=0,1 do
				local id='ghost-level-digit-'..row..suffix
				table.insert(skin.value,{id=id,src='ghost-level-digits'..suffix,x=0,y=row*20,w=240,h=20,divx=10,
					digit=5,padding=0,align=0,space=0,value=function() return math.floor(amount()) end})
				table.insert(skin.destination,{id=id,offsets={3,33},draw=function()
					local red=(delta() or 0)<0 and opt['Ghost Color']~=994
					return visible() and (row==1)==red
				end,timer=function() return state.time()-(amount()>=10000 and 1000 or 0) end,loop=1,
					dst={{time=0,x=x+111-5*24,y=1080-y-27,w=24,h=20},
						{time=1,x=x+111-5*19.2,w=19.2}}})
			end
		else
			for digit=0,4 do for row=0,1 do
				local place=10^digit
				local id='ghost-level-digit-'..digit..'-'..row..suffix
				table.insert(skin.value,{id=id,src='ghost-level-digits'..suffix,x=0,y=row*20,w=240,h=20,divx=10,digit=1,
					value=function() return math.floor(amount()/place)%10 end})
				table.insert(skin.destination,{id=id,offsets={3,33},draw=function()
					local red=(delta() or 0)<0 and opt['Ghost Color']~=994
					return visible() and (row==1)==red and (digit==0 or amount()>=place)
				end,timer=function() return state.time()-(amount()>=10000 and 1000 or 0) end,loop=1,
					dst={{time=0,x=x+111-(digit+1)*24,y=1080-y-27,w=24,h=20},
						{time=1,x=x+111-(digit+1)*19.2,w=19.2}}})
			end end
		end
		return {combined=combined,visible=visible,delta=delta}
	end
	table.insert(skin.source,{id='live-ghost-digits'..suffix,path=asset.path('live-ghost-digits.png')})
	local function bank()
		return (delta() or 0)>=0 and 0 or (opt['Ghost Color']==994 and 1 or 2)
	end
	for row=0,2 do
		local id='ghost-sign-'..row..suffix
		table.insert(skin.image,{id=id,src='live-ghost-digits'..suffix,x=220,y=row*20,w=22,h=20})
		local function add(id,px)
			table.insert(skin.destination,{id=id,offsets={3,33},draw=function() return visible() and bank()==row end,
				dst={{x=px,y=1080-y-7-20,w=22,h=20}}})
		end
		add(id,x-7)
		if compact_digits then
			local id='ghost-digit-'..row..suffix
			table.insert(skin.value,{id=id,src='live-ghost-digits'..suffix,x=0,y=row*20,w=220,h=20,divx=10,
				digit=4,padding=1,align=0,space=0,
				value=function() return math.floor(math.min(9999,math.abs(delta() or 0))) end})
			add(id,x+15)
		else
			for digit=0,3 do
				local place=10^digit
				local id='ghost-digit-'..digit..'-'..row..suffix
				table.insert(skin.value,{id=id,src='live-ghost-digits'..suffix,x=0,y=row*20,w=220,h=20,divx=10,digit=1,
					value=function() return math.floor(math.min(9999,math.abs(delta() or 0))/place)%10 end})
				add(id,x+81-digit*22)
			end
		end
	end
	return {combined=combined,visible=visible,delta=delta}
end
function ghost.add(skin,clock,side,graph,battle)
	local opt=skin_config.option
	local mode=({[11621]='aaa',[11622]='aa',[11623]='a',[11624]='max',[11625]='max-'})[opt.Ghost] or opt.Ghost or 976
	local mode2=({[11602]=977,[11603]=978,[11604]=979,[11605]='aaa',[11606]='aa',[11607]='a',[11608]='max',[11609]='max-',[11610]=BATTLE_NEXT,[11628]=BATTLE_RANK})[opt['Ghost 2'] or 11603]
	local mode3=({[11612]=977,[11613]=978,[11614]=979,[11615]='aaa',[11616]='aa',[11617]='a',[11618]='max',[11619]='max-',[11620]=BATTLE_NEXT,[11629]=BATTLE_RANK})[opt['Ghost 3'] or 11614]
	local main=nil
	if mode==977 or mode==978 or mode==979 or mode==BATTLE_NEXT or mode==BATTLE_RANK or type(mode)=='string' then main=add_one(skin,clock,side,graph,mode,0,'',battle) end
	local function scaled(mode,yoff,suffix)
		local before=#skin.destination
		local r=add_one(skin,clock,side,graph,mode,yoff,suffix,battle)
		local point=ghost.positions[side][math.max(1,math.min(3,(opt['Ghost Position'] or 987)-986))]
		local at=math.max(1,math.min(3,(opt['Ghost Position'] or 987)-986))
		local ax,ay=point[1]+(ghost.on_graph(at) and ghost.graph_shift(side,30) or 0),1080-(point[2]+yoff)-27
		for i=before+1,#skin.destination do
			for _,d in ipairs(skin.destination[i].dst) do
				if d.x then d.x=ax+(d.x-ax)*2/3 end
				if d.y then d.y=ay+(d.y-ay)*2/3 end
				if d.w then d.w=d.w*2/3 end
				if d.h then d.h=d.h*2/3 end
			end
		end
		return r
	end
	ghost.stacked=mode2~=nil or mode3~=nil
	if mode2 then local r=scaled(mode2,-28,'-b'); main=main or r end
	if mode3 then local r=scaled(mode3,-50,'-c'); main=main or r end
	return main
end
return ghost
