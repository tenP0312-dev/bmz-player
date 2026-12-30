local DIR='images/result/'
local OPEN,RANK=450,2150
local READY,LEAVE=1050,700
local COME,GO,SET=700,1640,2000
local BIG=.86
local header={
	type=7,name='Tsubaki / result',w=1920,h=1080,
	scene=3600000,input=READY,fadeout=LEAVE,
	resultPanel={default='ranking',toggle='none',arrows='none'},
	property={
		{name='Result Side',item={{name='1P',op=920},{name='2P',op=921}},def='1P'},
		{name='Side Panel',item={{name='Final Rank',op=930},{name='IR Ranking',op=931},{name='Graphs',op=932}},def='Final Rank'},
		{name='Update Light',item={{name='On',op=940},{name='Off',op=941}},def='On'},
		{name='Lane Arrangement',item={{name='On',op=950},{name='Off',op=951}},def='On'},
		{name='Stage Display',item={{name='Auto (Decide / course)',op=980},
			{name='1ST',op=981},{name='2ND',op=982},{name='3RD',op=983},{name='4TH',op=984},
			{name='FINAL',op=985},{name='EXTRA',op=986}},def='Auto (Decide / course)'},
	},
	filepath={},offset={},
}
do
	local settings=require('lua.bmz_settings')
	local labels={}
	local show={On='出す',Off='消す'}
	settings.label(labels,'Result Side','プレイサイド')
	settings.label(labels,'Side Panel','反対側に最初に出すもの',{['Final Rank']='最終順位',['IR Ranking']='IRランキング',Graphs='グラフ'})
	settings.label(labels,'Update Light','更新した段の光',show)
	settings.label(labels,'Lane Arrangement','譜面配置',show)
	settings.label(labels,'Stage Display','STAGEの表示',settings.stage)
	header.propertyLabels=labels
end
local LEFT=2
local function main()
	local state=require('lua.bmz_state')
	local parts=require('lua.data.result_parts')
	local option=skin_config.option or {}
	local right=option['Result Side']==921
	local CX=right and 909 or 1011
	local skin={}
	for k,v in pairs(header) do skin[k]=v end
	for _,k in ipairs({'source','image','imageset','value','text','graph','slider','scenes','gaugegraph','judgegraph','timingdistributiongraph','destination','customEvents'}) do skin[k]={} end
	skin.font={{id=0,path='images/font/NotoSansCJKjp-Black.otf'},{id=1,path='images/font/MPLUSRounded1c-Medium.ttf'}}
	skin.source[1]={id='parts',path=DIR..'parts.webp'}
	skin.source[3]={id='graph',path=DIR..(right and 'graph-2.webp' or 'graph-1.webp')}
	skin.deferredSources={}
	local function later(path) table.insert(skin.deferredSources,'bmz:scene-texture:'..DIR..path) end
	for _,v in ipairs({{'b',1},{'a',1},{'aa',2},{'aaa',3}}) do
		local rank=v[1]
		later('paper-'..rank..'.webp')
		for i=0,v[2]-1 do later('flowers-'..rank..'-'..i..'.webp') end
	end
	skin.source[2]={id='battle',path='images/graph/battle-rank.png'}
	local function number(id)
		local n=tonumber(state.number(id))
		return n and n>=0 and n<2147483647 and math.floor(n) or nil
	end
	local function level_of(ex)
		local notes=number(106)
		if not ex or not notes or notes<=0 then return nil end
		return math.max(1,math.min(8,math.floor(ex*9/(notes*2))))
	end
	local function now_ex() return number(71) end
	local function best_ex() return number(150) end
	local function lamp() return number(370) or 0 end
	local function old_lamp() return number(371) or 0 end
	local function miss() return number(76) end
	local function old_miss() return number(176) end
	local function failed() return state.option(91) or lamp()==1 end
	local function difference(a,b) return function()
		local x,y=a(),b()
		return x and y and x-y or nil
	end end
	local images,trims={},{}
	local function image(name,x,y,w,h)
		local id=name..(x and (':'..x..':'..y) or '')
		if not images[id] then
			local p=parts[name]
			images[id]=true
			if p[5] and not x then trims[id]=p end
			table.insert(skin.image,{id=id,src='parts',x=p[1]+(x or 0),y=p[2]+(y or 0),w=w or trims[id] and p[7] or p[3],h=h or trims[id] and p[8] or p[4]})
		end
		return id
	end
	local function choose(id,names,index) table.insert(skin.imageset,{id=id,images=names,value=index}) end
	local function put(id,w,h,frames,more)
		local dst,t={},trims[id]
		for i,f in ipairs(frames) do
			local s=f[5] or 1
			dst[i]={time=f[1],x=f[2]+w*(1-s)/2,y=1080-f[3]-h+h*(1-s)/2,w=w*s,h=h*s,a=f[4] or 255,acc=f[6]}
			if t then
				local d,kx,ky=dst[i],w*s/t[3],h*s/t[4]
				local e=1e-6
				d.x=d.x+t[5]*kx+e; d.y=d.y+(t[4]-t[6]-t[8])*ky+e; d.w=t[7]*kx+e; d.h=t[8]*ky+e
			end
		end
		local d={id=id,dst=dst,loop=frames[#frames][1]}
		for k,v in pairs(more or {}) do
			if k=='r' or k=='g' or k=='b' then dst[1][k]=v else d[k]=v end
		end
		table.insert(skin.destination,d)
		return d
	end
	local SIDE=right and 70 or -70
	local function slide(id,x,y,w,h,at,more,from)
		return put(id,w,h,{{at,x+(from or SIDE),y,0,1,2},{at+320,x,y,255}},more)
	end
	local function appear(id,x,y,w,h,at,more) return put(id,w,h,{{at,x,y,0},{at+160,x,y,255}},more) end
	local function whole(name,x,y,at,more,from) return slide(image(name),x,y,parts[name][3],parts[name][4],at,more,from) end
	local values=0
	local function digits(part,cell,count,right_edge,y,at,value,more,signed,pad)
		local get=value
		if type(get)=='function' then value=function() return get() or 0 end end
		local p=parts[part]
		values=values+1
		local id='n'..values
		table.insert(skin.value,{id=id,src='parts',x=p[1],y=p[2],w=p[3],h=p[4],divx=signed and 12 or 10,divy=signed and 2 or 1,
			digit=count,align=pad and 1 or 0,ref=type(value)=='number' and value or nil,value=type(value)=='function' and value or nil})
		local x=pad and right_edge or right_edge-cell*count
		appear(id,x,y,cell,signed and p[4]/2 or p[4],at,more)
	end
	local texts=0
	local function text(value,font,size,align,x,y,w,at,more,line)
		texts=texts+1
		local id='t'..texts
		table.insert(skin.text,{id=id,font=font,size=size,align=align,overflow=1,shrinkMode=1,outlineColor='000000ff',outlineWidth=line or 1,
			ref=type(value)=='number' and value or nil,value=type(value)=='function' and value or nil,
			constantText=type(value)=='string' and value or nil})
		return appear(id,x,y,w,size,at,more)
	end
	local function scene(id,path,more)
		table.insert(skin.scenes,{id=id,path=path,timer=0,loop=false})
		local d={id=id,dst={{x=0,y=0,w=1920,h=1080}}}
		for k,v in pairs(more or {}) do d[k]=v end
		table.insert(skin.destination,d)
	end
	local once=state.once
	local function score_up() local a,b=now_ex(),best_ex(); return a~=nil and a>0 and a>(b or 0) end
	local function level_up() local a,b=level_of(now_ex()),level_of(best_ex()); return a~=nil and score_up() and a>(b or 0) end
	local function lamp_up() return lamp()>1 and lamp()>old_lamp() end
	local function miss_up() local a,b=miss(),old_miss(); return a~=nil and not failed() and (b==nil or a<b) end
	local UP={clear=once(lamp_up),level=once(level_up),score=once(score_up),miss=once(miss_up)}
	local grey=once(failed)
	local bloom=once(function()
		if grey() then return 0 end
		return math.max(1,(level_of(now_ex()) or 1)-4)
	end)
	local hidden={{time=0,x=0,y=0,w=1920,h=1080,a=1},{time=100,a=1},{time=101,a=255}}
	for i,name in ipairs({'failed','b','a','aa','aaa'}) do
		scene('bloom-'..name,DIR..'rank-'..name..(right and '-2P' or '-1P')..'.scene.json',{loop=101,dst=hidden,draw=function() return bloom()==i-1 end})
	end
	local RANKS={'AAA','AA','A','B','C','D','E','F'}
	local small,silver={},{}
	for i,r in ipairs(RANKS) do
		silver[i],small[i]=image('ranks',0,44*(i-1),150,44),image('ranks',150,44*(i-1),150,44)
	end
	local function rank_index(ex) return function() local l=level_of(ex()); return l and 8-l or 0 end end
	local function ranked(ex) return function() return level_of(ex())~=nil end end
	local stage=require('lua.bmz_stage')
	stage.add(skin,'stage',function(id,draw)
		local d=put(id,320,30,{{OPEN+300,CX-160,26,0,.6},{OPEN+460,CX-160,26,255,1}},{draw=draw})
		d.dst=stage.place(id,d.dst)
	end,function() return (state.option(33) or state.option(84)) and 0 or 1 end)
	local function title(name,draw)
		local p=parts[name]
		put(image(name),p[3],p[4],{{SET-120,CX-p[3]/2,76,0,1,2},{SET+140,CX-p[3]/2,76,255}},{draw=draw})
	end
	local words=require('lua.data.result_calls')
	local function call(name,draw)
		local slow=name=='failed'
		table.insert(skin.source,{id='call:'..name,path=DIR..'call-'..name..'.webp'})
		table.insert(skin.deferredSources,'call:'..name)
		local one=not words[name..'-2']
		local big=one and (name=='max' and 1.5 or 1.05) or 1
		for i=1,one and 1 or 2 do
			local p=words[name..'-'..i]
			local id='call-'..name..'-'..i
			table.insert(skin.image,{id=id,src='call:'..name,x=p[1],y=p[2],w=p[3],h=p[4]})
			if i==1 then put(id,p[3],p[4],{{110,0,0,1,.01},{COME-30,0,0,1,.01}},{draw=draw}).loop=-1 end
			local way=i==1 and -1 or 1
			local cx,cy=one and CX or CX+55*way,one and 544 or i==1 and 478 or 610
			local function at(t,x,y,alpha,size,acc) return {t,x-p[3]/2,y-p[4]/2,alpha,size,acc} end
			local hit=COME+130+50*(i-1)
			local go=GO+40*(i-1)
			local frames={}
			if slow then
				frames={at(COME+60+90*i,cx,cy+8,0,1.06,2),at(COME+430+90*i,cx,cy,255,1),at(go,cx,cy,255,1),at(go+300,cx,cy,0,1)}
			else
				local drift=30/(go-hit)
				for k=0,8 do local u=k/8 frames[#frames+1]=at(hit-150+150*u,cx+(16+1500*(1-u)^2)*way,cy,255,big) end
				for k=0,14 do local u=k/14 frames[#frames+1]=at(go+400*u,cx-(14+drift*400*u+1800*u^2.4)*way,cy,255,big) end
			end
			put(id,p[3],p[4],frames,{draw=draw})
			if not slow then put(id,p[3],p[4],{at(hit-10,cx+16*way,cy,0,big,2),at(hit,cx+16*way,cy,230,1.01*big,2),at(hit+420,cx,cy,0,1.06*big)},{draw=draw,blend=2}) end
		end
	end
	local kind=once(function() return grey() and 1 or lamp()<2 and 5 or math.min(10,lamp()) end)
	local CALLS={}
	for i,name in ipairs({'failed','assist','light','easy','clear','hard','exhard','combo','perfect','max'}) do CALLS[i]={name,function() return kind()==i end} end
	for _,v in ipairs(CALLS) do title('title-'..v[1],v[2]) end
	text(12,0,30,1,CX,972,900,OPEN+500,nil,1.5)
	text(14,0,17,1,CX,1009,900,OPEN+560,{r=214,g=214,b=214},1.2)
	local names={}
	for i=0,5 do names[i+1]=image('difficulty',0,28*i,190,28) end
	choose('difficulty',names,function()
		for i=1,5 do if state.option(150+i) then return i end end
		return 0
	end)
	appear('difficulty',CX-266,1033,190,28,OPEN+620)
	digits('head-digits',26,2,CX-20,1035,OPEN+620,96)
	text(1002,0,18,2,CX-270,1039,160,OPEN+620,{draw=function() return (state.text(1002) or '')~='' end})
	appear(image('notes-plate'),CX+18,1031,248,30,OPEN+620)
	digits('notes',22,4,CX+136,1037,OPEN+620,106)
	local function X(x) return right and x or x-1350 end
	local function G(x) return right and x or x-1344 end
	local gx=right and 1372 or 48
	table.insert(skin.image,{id='graph-frame',src='graph',x=0,y=0,w=550,h=320})
	slide('graph-frame',right and 1358 or 20,63,550,320,OPEN+250)
	table.insert(skin.gaugegraph,{id='gauge-history',assistClearBGColor='1c1024',assistAndEasyFailBGColor='0c1c14',grooveFailBGColor='0c1420',grooveClearAndHardBGColor='220c10',
		exHardBGColor='241c08',hazardBGColor='181818',borderColor='6a1a24'})
	appear('gauge-history',gx,71,500,256,OPEN+520)
	local rx,ry=gx+250,199
	local function big(name,offset,frames,more)
		local w,h=510*BIG,214*BIG
		local f={}
		for i,v in ipairs(frames) do f[i]={RANK+v[1],rx+offset*BIG-w/2,ry-h/2+(v[4] or 0),v[2],v[3],v[5]} end
		return put(image(name),w,h,f,more)
	end
	local rank=once(function() return level_of(now_ex()) or 0 end)
	put(image('dot'),500,256,{{RANK-300,gx,71,0},{RANK,gx,71,70}},{draw=function() return rank()>0 end,r=0,g=0,b=0})
	for n=1,3 do
		local function mine() return rank()==5+n and not grey() end
		put(image('dot'),500,256,{{-1+RANK,gx,71,0},{RANK,gx,71,12+12*n},{RANK+260+80*n,gx,71,0}},{draw=mine,blend=2})
		for i=1,n do
			local at,offset=-130*(n-i),141*(i-(n+1)/2)
			big('big-A',offset,{{at-110,0,2,0,2},{at,255,.94},{at+90,255,1}},{draw=mine})
			big('glow-A',offset,{{at-110,0,2,0,2},{at,255,1},{at+420,0,1.05}},{draw=mine,blend=2})
			if n==3 then big('glow-A',offset,{{900,0,1},{2100,90,1},{3300,0,1}},{draw=mine,blend=2}).loop=RANK+900 end
		end
	end
	local QUIET,SLOW={{-140,0,1.2,0,2},{120,255,1}},{{-140,0,1,14,2},{460,255,1}}
	for l,name in ipairs({'F','E','D','C','B'}) do
		if l>=4 then big('big-'..name,0,QUIET,{draw=function() return rank()==l and not grey() end}) end
		big('big-'..name,0,SLOW,{draw=function() return rank()==l and (l<4 or grey()) end})
	end
	for n=1,3 do for i=1,n do
		big('big-A',141*(i-(n+1)/2),SLOW,{draw=function() return rank()==5+n and grey() end})
	end end
	local top=OPEN+430
	whole('tab-best',X(1550),380,top); whole('tab-now',X(1712),380,top)
	local KINDS={'clear','level','score','miss'}
	for i,k in ipairs(KINDS) do whole('row',X(1358),401+68*(i-1),top+70*i); whole('label-'..k,X(1358),401+68*(i-1),top+70*i) end
	whole('row-target',X(1358),673,top+350)
	local function at(i) return top+70*i+240 end
	if option['Update Light']~=941 then
		for i,k in ipairs(KINDS) do
			local y,t=401+68*(i-1),RANK+350+110*i
			put(image('row-lit'),550,68,{{t,X(1358),y,0},{t+90,X(1358),y,255},{t+420,X(1358),y,120},{t+1500,X(1358),y,60},{t+2580,X(1358),y,120}},{draw=UP[k],blend=2}).loop=t+420
			put(image('arrow'),30,40,{{t,X(1872),y+18,0},{t+120,X(1872),y+4,255},{t+420,X(1872),y+8,255},{t+960,X(1872),y+4,255},{t+1500,X(1872),y+8,255}},{draw=UP[k]}).loop=t+420
		end
	end
	local lamps={}
	for i=0,10 do lamps[i+1]=image('lamps',0,26*i,162,26) end
	choose('lamp-best',lamps,function() return math.min(10,old_lamp()) end)
	choose('lamp-now',lamps,function() return math.min(10,lamp()) end)
	appear('lamp-best',X(1547),413,162,26,at(1)); appear('lamp-now',X(1709),413,162,26,at(1))
	choose('level-best',silver,rank_index(best_ex)); choose('level-now',small,rank_index(now_ex))
	appear('level-best',X(1553),471,150,44,at(2),{draw=ranked(best_ex)}); appear('level-now',X(1715),466,150,44,at(2),{draw=ranked(now_ex)})
	local border=once(function()
		local ex,notes=now_ex(),number(106)
		if not ex or not notes or notes<=0 then return nil end
		local near
		for k=2,9 do
			local d=ex-math.ceil(2*notes*k/9)
			if not near or math.abs(d)<=math.abs(near[2]) then near={k,d} end
		end
		return near[1]*100000+near[2]+50000
	end)
	local deltas={}
	for i=0,8 do deltas[i+1]=image('deltas',0,20*i,60,20) end
	choose('delta',deltas,function() local v=border(); return v and (math.floor(v/100000)==9 and 8 or 8-math.floor(v/100000)) or 0 end)
	appear('delta',X(1722),508,60,20,at(2),{draw=function() return border()~=nil end})
	digits('diff',18,5,X(1852),509,at(2),function() local v=border(); return v and v%100000-50000 end,{draw=function() return border()~=nil end},true)
	digits('score-white',36,4,X(1700),549,at(3),150,{draw=function() return best_ex()~=nil end})
	digits('score-cyan',36,4,X(1862),549,at(3),71)
	digits('score-white',36,4,X(1700),617,at(4),176,{draw=function() return old_miss()~=nil end})
	digits('score-cyan',36,4,X(1862),617,at(4),76)
	digits('score-white',36,4,X(1700),685,at(5),121,{draw=function() return number(121)~=nil end})
	digits('score-gold',36,4,X(1862),685,at(5),71)
	local function delta(y,i,a,b)
		local f=difference(a,b)
		digits('diff',18,5,X(1852),y,at(i),f,{draw=function() return f()~=nil end},true)
	end
	delta(578,3,now_ex,best_ex); delta(646,4,miss,old_miss); delta(714,5,now_ex,function() return number(121) end)
	text(function()
		local a=state.text(3) or ''
		return a~='' and a or state.text(1) or ''
	end,0,20,0,X(1391),689,176,at(5))
	local base=OPEN+900
	whole('judge-panel',G(1380),729,base)
	local function poor() local a,b=number(114),number(420); return a and a+(b or 0) or b or 0 end
	local counts={110,111,112,113,poor}
	local function count(i) local c=counts[i]; return type(c)=='number' and (number(c) or 0) or c() end
	local ends=once(function()
		local sum,all=0,{}
		for i=1,5 do sum=sum+count(i); all[i]=sum end
		local t={}
		for i=1,5 do t[i]=sum>0 and math.floor(360*all[i]/sum+.5) or 0 end
		return table.concat(t,',')
	end)
	local parsed,angles
	local function angle(i)
		local s=ends()
		if s~=parsed then parsed,angles={},{}; for v in s:gmatch('%d+') do angles[#angles+1]=tonumber(v) end; parsed=s end
		return angles[i]
	end
	local cx,cy=G(1496),845
	local ring=image('slice')
	local TINT={{94,232,255},{255,210,30},{255,154,0},{255,106,0},{255,42,16}}
	for i=5,1,-1 do
		local tint=TINT[i]
		local function timer()
			if angle(i)<=(i>1 and angle(i-1) or 0) then return state.timer_off_value end
			local u=(state.time()/1000-base-250)/900
			if u<=0 then return state.timer_off_value end
			u=1-(1-math.min(1,u))^3
			return state.time()-(math.floor(angle(i)*u)*10+5)*1000
		end
		for side=0,1 do
			table.insert(skin.destination,{id=ring,timer=timer,loop=3600,draw=side==1 and function() return angle(i)>180 and state.time()/1000-base-250>900*(1-(1-180/angle(i))^(1/3)) end or nil,dst={
				{time=0,x=cx-102,y=1080-cy-102,w=204,h=204,angle=180,clip_x=side==0 and cx or cx-104,clip_y=1080-cy-104,clip_w=104,clip_h=208,r=tint[1],g=tint[2],b=tint[3]},
				{time=side==0 and 1800 or 3600,angle=side==0 and 0 or -180}}})
			if side==0 then skin.destination[#skin.destination].loop=1800 end
		end
	end
	for i=1,5 do digits('judge',28,4,right and 1851 or 502,786+28*(i-1),base+200+40*i,counts[i]) end
	whole('timing',G(1373),958,base+120); whole('combo',X(1664),975,base+180)
	for i,ref in ipairs({423,424}) do
		digits('fast',18,4,G(1517),977+16*(i-1),base+420,ref)
		table.insert(skin.graph,{id='bar'..i,src='parts',x=parts.dot[1]+2,y=parts.dot[2]+2,w=4,h=4,angle=0,value=function()
			local a,b=number(423) or 0,number(424) or 0
			return a+b>0 and (i==1 and a or b)/(a+b) or 0
		end})
		put('bar'..i,100,12,{{base+420,G(1520),979+16*(i-1),0},{base+560,G(1520),979+16*(i-1),255}},i==1 and {r=47,g=134,b=255} or {r=255,g=58,b=58})
	end
	digits('judge',28,3,X(1884),979,base+420,425)
	require('lua.result_side').add(skin,{state=state,number=number,right=right,option=option,image=image,parts=parts,put=put,slide=slide,appear=appear,
		digits=digits,text=text,level_of=level_of,start=OPEN+700})
	scene('enter',DIR..'enter.scene.json',{draw=function() return state.settled_time()<1300000 end})
	for _,v in ipairs(CALLS) do call(v[1],v[2]) end
	table.insert(skin.scenes,{id='leave',path='images/end/close/result-close.scene.json',timer=LEFT,cycle=LEAVE,loop=false})
	table.insert(skin.destination,{id='leave',timer=LEFT,dst={{x=0,y=0,w=1920,h=1080}}})
	require('lua.bmz_hires').apply(skin)
	require('lua.bmz_atlas').apply(skin)
	require('lua.bmz_hub').apply(skin)
	return skin
end
return {header=header,main=main}
