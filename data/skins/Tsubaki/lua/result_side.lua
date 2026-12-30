local M={}
local W,TOP,PITCH=436,98,72
local VIEWS={'rank','ir','graph'}
local function table_around(state,number,rows)
	local list,empty
	return function()
		if list then return list end
		local total=state.ir_ranking_count and state.ir_ranking_count() or 0
		local ex=number(71)
		if total<=0 or not ex or empty==total then return nil end
		local entry=state.ir_ranking_entry
		local function ahead(score)
			local lo,hi=0,total
			while lo<hi do
				local mid=math.floor((lo+hi+1)/2)
				if entry(mid).ex_score>score then lo=mid else hi=mid-1 end
			end
			return lo
		end
		local mine
		local best=number(150)
		if best then
			for i=ahead(best)+1,math.min(total,ahead(best-1)) do
				if entry(i).is_self then mine=i break end
			end
		end
		if not mine then
			for i=1,total do if entry(i).is_self then mine=i break end end
		end
		local above=ahead(ex)
		if mine and mine<=above then above=above-1 end
		local others=total-(mine and 1 or 0)
		if others<=0 then empty=total return nil end
		local rank=above+1
		local top=math.max(1,math.min(rank-math.floor(rows/2),others+1-rows+1))
		local out={rank=rank}
		for r=top,math.min(others+1,top+rows-1) do
			if r==rank then out[#out+1]={rank=r,name='YOU',ex=ex,me=true}
			else
				local k=r<rank and r or r-1
				local e=entry((mine and k>=mine) and k+1 or k)
				out[#out+1]={rank=r,name=e.name,ex=e.ex_score}
			end
		end
		list=out
		return list
	end
end
function M.add(skin,q)
	local state,number,image,parts,put,appear,digits,text=q.state,q.number,q.image,q.parts,q.put,q.appear,q.digits,q.text
	local x=q.right and 24 or 1460
	local from=q.right and -70 or 70
	local start=q.start
	local ROWS=7
	local near=table_around(state,number,ROWS)
	local chosen
	local first=({[930]=1,[931]=2,[932]=3})[q.option['Side Panel']] or 1
	local view=state.once(function()
		if chosen then return chosen end
		if first==1 and not near() then return 3 end
		if first==2 and not state.option(51) then return near() and 1 or 3 end
		return first
	end)
	local function is(n) return function() return view()==n end end
	local function pick(n) chosen=n; state.touch() end
	local held=false
	local found,gdx=pcall(function() return luajava.bindClass('com.badlogic.gdx.Gdx') end)
	local input=found and gdx and gdx.input
	table.insert(skin.customEvents,{id=1000,condition=function()
		local down=input and input:isKeyPressed(900001) or false
		local press=down and not held
		held=down
		return press
	end,action=function() pick((chosen or view())%3+1) end})
	local TABS={'side-rank','side-ir','side-graph'}
	for i,name in ipairs(TABS) do
		local tx=x+147*(i-1)
		q.slide(image(name..'-off'),tx,40,142,26,start,{draw=function() return view()~=i end,act=function() pick(i) end},from)
		q.slide(image(name..'-on'),tx,40,142,26,start,{draw=is(i)},from)
	end
	local function part(id,px,py,w,h,at,more) return q.slide(id,x+px,py,w,h,at,more,from) end
	local function both(n,f) return function() return view()==n and f() end end
	local has=function() return near()~=nil end
	part(image('head'),0,66,W,30,start+60,{draw=function() return view()~=3 end})
	text('最終順位',0,16,0,x+14,73,200,start+260,{draw=is(1),r=205,g=205,b=205})
	digits('head-digits',26,5,x+396,70,start+260,function() local t=near(); return t and t.rank end,{draw=both(1,has)})
	text('位',0,16,0,x+402,73,30,start+260,{draw=both(1,has)})
	table.insert(skin.image,{id='row-frame',src='battle',x=0,y=0,w=524,h=90})
	table.insert(skin.image,{id='row-flash',src='battle',x=0,y=96,w=554,h=176})
	table.insert(skin.image,{id='row-bartext',src='battle',x=0,y=352,w=410,h=16})
	local S=W/524
	for i=1,ROWS do
		local function row() local t=near(); return t and t[i] end
		local function here() return view()==1 and row()~=nil end
		local y,at=TOP+PITCH*(i-1),start+120+45*i
		local function place(id,px,py,w,h,more)
			more=more or {}; more.draw=more.draw or here
			part(id,px*S,y+(90-py-h)*S,w*S,h*S,at,more)
		end
		place('row-frame',0,0,524,90)
		local function rate() local r=row(); local n=number(106); return r and n and n>0 and r.ex/(2*n) or 0 end
		for tier,range in ipairs({{.8888,2},{.7777,.8888},{.6666,.7777},{0,.6666}}) do
			table.insert(skin.graph,{id='row-bar'..i..'-'..tier,src='battle',x=0,y=280+(tier-1)*16,w=410,h=16,angle=0,value=rate})
			place('row-bar'..i..'-'..tier,33,17,410,16,{blend=2,draw=function() local r=rate(); return here() and r>=range[1] and r<range[2] end})
		end
		place('row-bartext',33,17,410,16)
		local function val(id,sy,cell,h,count,space,signed,f)
			table.insert(skin.value,{id=id,src='battle',x=0,y=sy,w=cell*(signed and 12 or 11),h=h*(signed and 2 or 1),divx=signed and 12 or 11,divy=signed and 2 or 1,digit=count,space=space,value=f})
		end
		val('row-rank'..i,372,19,17,4,-1,false,function() local r=row(); return r and r.rank or 0 end)
		place('row-rank'..i,17,52,19,17,{draw=function() return here() and row().rank<10000 end})
		val('row-rank5'..i,372,19,17,5,-1,false,function() local r=row(); return r and r.rank or 0 end)
		place('row-rank5'..i,17,52,15.5,17,{draw=function() return here() and row().rank>=10000 end})
		val('row-ex'..i,392,25,17,4,1,false,function() local r=row(); return r and r.ex or 0 end)
		place('row-ex'..i,262,50,25,17)
		local function diff() local r=row(); return r and r.ex-(number(71) or 0) or 0 end
		val('row-diff'..i,412,16,14,5,nil,true,diff)
		place('row-diff'..i,374,52,16,14,{draw=function() return here() and diff()~=0 end})
		table.insert(skin.text,{id='row-name'..i,font=1,size=22,align=0,overflow=1,shrinkMode=1,outlineColor='000000ff',outlineWidth=1,value=function() local r=row(); return r and r.name or '' end})
		place('row-name'..i,100,50,156,20)
		local d=put('row-flash',554*S,176*S,{{at+500,x-15*S,y+(90+71-176)*S,0},{at+900,x-15*S,y+(90+71-176)*S,255},{at+1900,x-15*S,y+(90+71-176)*S,120},{at+2900,x-15*S,y+(90+71-176)*S,255}},
			{draw=function() return here() and row().me==true end})
		d.loop=at+900
	end
	text(function()
		if state.option(20703) then return 'IRは使っていません' end
		if state.option(20706) then return 'IRの一覧を取得できませんでした' end
		return 'ほかの記録はありません'
	end,0,17,1,x+W/2,150,400,start+260,{draw=both(1,function() return not has() end)})
	local online=function() return state.option(51) end
	text('IRランキング',0,16,0,x+14,73,200,start+260,{draw=is(2),r=205,g=205,b=205})
	digits('notes',22,5,x+306,71,start+260,179,{draw=both(2,function() return number(179)~=nil and number(179)>0 end)})
	text('/',0,16,1,x+316,73,20,start+260,{draw=both(2,function() return (number(180) or 0)>0 end)})
	digits('notes',22,5,x+430,71,start+260,180,{draw=both(2,function() return (number(180) or 0)>0 end)})
	for i=1,10 do
		local y,at=TOP+51*(i-1),start+120+30*i
		local function here() return view()==2 and (number(389+i) or 0)>0 end
		local function mine() return here() and number(389+i)==number(179) and number(379+i)~=nil end
		part(image('ir-line'),0,y,W,50,at,{draw=function() return here() and not mine() end})
		part(image('ir-me'),0,y,W,50,at,{draw=mine})
		digits('fast',18,5,x+100,y+17,at+160,389+i,{draw=here})
		text(119+i,1,21,0,x+116,y+14,190,at+160,{draw=here})
		digits('notes',22,4,x+418,y+15,at+160,379+i,{draw=here})
	end
	local dot=parts.dot
	table.insert(skin.slider,{id='ir-scroll',src='parts',x=dot[1]+2,y=dot[2]+2,w=4,h=4,angle=2,range=460,type=8})
	appear('ir-scroll',x+(q.right and W+5 or -9),TOP,4,48,start+500,{draw=both(2,function() return (number(180) or 0)>10 end),r=190,g=50,b=62})
	text(function()
		if not online() then return 'IRは使っていません' end
		if state.option(604) then return 'IRへ接続できませんでした' end
		if state.option(602) then return 'まだ記録がありません' end
		return '読み込み中…'
	end,0,17,1,x+W/2,150,400,start+260,{draw=both(2,function() return (number(390) or 0)<=0 end)})
	table.insert(skin.judgegraph,{id='g-notes',type=0,backTexOff=1,delay=0,noGap=0})
	table.insert(skin.judgegraph,{id='g-judge',type=1,backTexOff=1,delay=0,noGap=0})
	table.insert(skin.judgegraph,{id='g-fast',type=2,backTexOff=1,delay=0,noGap=0})
	table.insert(skin.timingdistributiongraph,{id='g-spread',width=422,lineWidth=2,graphColor='c8c4c0',averageColor='ff4a4aff',devColor='ffffff60'})
	for i,g in ipairs({'notes','judge','fast','spread'}) do
		local y,at=74+158*(i-1),start+60+60*i
		part(image('panel'),0,y,W,150,at,{draw=is(3)}); part(image('panel-'..g),0,y,W,30,at,{draw=is(3)})
		appear('g-'..g,x+8,y+28,W-16,102,at+260,{draw=is(3)})
	end
	if q.option['Lane Arrangement']==951 then return end
	local NAMES={[0]='正規','MIRROR','RANDOM','R-RANDOM','S-RANDOM','SPIRAL','H-RANDOM','ALL-SCR','RANDOM+','S-RAN+'}
	local kind=state.once(function() return state.event_index(42) or 0 end)
	local lx,ly=x+(q.right and 0 or 0),1004
	text(function() return NAMES[kind()] or '' end,0,17,0,lx+8,ly+22,130,start+500,{r=214,g=214,b=214})
	for k=1,7 do
		local dark=k%2==0
		local pics={}
		for n=0,9 do pics[n+1]=image('lane-keys',24*n,dark and 32 or 0,24,32) end
		table.insert(skin.imageset,{id='lane'..k,images=pics,value=function()
			local v=kind()
			if v==0 then return k elseif v==1 then return 8-k end
			local n=number((q.right and 459 or 449)+k) or number(449+k) or 0
			return n>=0 and n<=9 and n or 0
		end})
		appear('lane'..k,lx+130+25*(k-1),dark and ly or ly+34,24,32,start+500+30*k)
	end
end
return M
