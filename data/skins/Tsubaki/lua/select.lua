local DIR='images/select/'
local header={
	type=5,name='Tsubaki / select',w=1920,h=1080,
	scene=3600000,input=1580,fadeout=0,
	keysfilter='owned',
	bmzSettingMenu=require('lua.bmz_select_detail').ITEMS,
	bmzTargetRivals=true,
	bmzSkinProfiles=true,
	selectIrScopeBinding='active',selectIrScopeToggle='e3_press',
	property={
		{name='Stage Display',item={{name='Auto (Decide / course)',op=980},
			{name='1ST',op=981},{name='2ND',op=982},{name='3RD',op=983},{name='4TH',op=984},
			{name='FINAL',op=985},{name='EXTRA',op=986}},def='Auto (Decide / course)'},
	},
	filepath={},offset={},
}
do
	local settings=require('lua.bmz_settings')
	local labels={}
	settings.label(labels,'Stage Display','STAGEの表示',settings.stage)
	header.propertyLabels=labels
end
local function main()
	local state=require('lua.bmz_state')
	local parts=require('lua.data.select_parts')
	local skin={}
	for k,v in pairs(header) do skin[k]=v end
	for _,k in ipairs({'source','image','imageset','value','text','graph','slider','judgegraph','destination'}) do skin[k]={} end
	local NOTO='images/font/NotoSansCJKjp-Black.otf'
	skin.font={{id=1,path='images/font/MPLUSRounded1c-Medium.ttf',fallback={NOTO}},{id=2,path=NOTO}}
	skin.source={{id='parts',path=DIR..'parts.webp'},{id='head',path=DIR..'headbar.webp'},{id='foot',path=DIR..'footbar.webp'},{id='back',path=DIR..'back.webp'}}
	local once=state.once
	local function number(id)
		local n=tonumber(state.number(id))
		return n and n>=0 and n<2147483647 and math.floor(n) or nil
	end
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
	local function put(id,x,y,w,h,more)
		local t=trims[id]
		if t then x,y,w,h=x+t[5],y+t[6],t[7],t[8] end
		local dst={x=math.floor(x),y=math.floor(1080-y-h),w=w,h=h}
		local d={id=id,dst={dst}}
		for k,v in pairs(more or {}) do
			if k=='r' or k=='g' or k=='b' or k=='a' then dst[k]=v else d[k]=v end
		end
		table.insert(skin.destination,d)
		return d
	end
	local function part(name,x,y,more) return put(image(name),x,y,parts[name][3],parts[name][4],more) end
	local function choose(id,names,value) table.insert(skin.imageset,{id=id,images=names,value=value}) return id end
	local values=0
	local SPARE={num=4,['num-clock']=12,['num-gold']=4,['num-small']=4,['num-bpm']=8,['flower-level']=4}
	local function digits(name,count,how,x,y,value,more,set)
		local p=parts[name]
		set=set or {}
		local cells=set.cells or 10
		local cw,ch=p[3]/cells,p[4]/(set.rows or 1)
		local get=value
		if type(get)=='function' then value=function() return get() or 0 end end
		values=values+1
		local id='n'..values
		local spare=SPARE[name] or 0
		local space=(set.space or 0)-spare
		local step=cw+space
		table.insert(skin.value,{id=id,src='parts',x=p[1],y=p[2],w=set.plain and cw*10 or p[3],h=p[4],divx=set.plain and 10 or cells,divy=set.rows or 1,digit=count,space=space,
			align=how=='r' and 0 or how=='l' and 1 or 2,zeropadding=set.zero,
			ref=type(value)=='number' and value or nil,value=type(value)=='function' and value or nil})
		local left=how=='r' and x+spare/2-step*(count-1)-cw or how=='l' and x-spare/2 or x-(step*(count-1)+cw)/2
		return (set.put or put)(id,left,y,cw,ch,more)
	end
	local texts=0
	local function text_id(value,font,size,align,line)
		texts=texts+1
		local id='t'..texts
		table.insert(skin.text,{id=id,font=font,size=size,align=align,overflow=1,shrinkMode=1,outlineColor='0c080aff',outlineWidth=line or 1,
			ref=type(value)=='number' and value or nil,value=type(value)=='function' and value or nil,
			constantText=type(value)=='string' and value or nil})
		return id
	end
	local function text(value,font,size,align,x,y,w,more,line) return put(text_id(value,font,size,align,line),x,y,w,size,more) end
	local function both(a,b) return function() return a() and b() end end
	local entered=0
	local function enter(dx,dy,at,long,solid)
		for i=entered+1,#skin.destination do
			local d=skin.destination[i]
			d.dst[1].a=d.dst[1].a or 255
			local last=d.dst[1]
			local function key(time,ox,oy,a)
				local k={}
				for n,v in pairs(last) do k[n]=v end
				k.time,k.x,k.y,k.a=time,last.x+ox,last.y-oy,a
				return k
			end
			local a=solid and last.a or 0
			d.dst={key(0,dx,dy,a),key(at,dx,dy,a),key(at+long,0,0,last.a)}
			d.dst[1].acc=2; d.loop=at+long
		end
		entered=#skin.destination
	end
	local song=once(function() return state.option(2) and true or false end)
	local notes=once(function() return number(74) or 0 end)
	local ex=once(function() return number(71) or 0 end)
	local lamp=once(function() return number(370) or 0 end)
	local played=once(function() return song() and lamp()>0 and ex()>0 and notes()>0 end)
	local function level_of(score,total)
		if not score or score<=0 or total<=0 then return nil end
		return math.max(1,math.min(8,math.floor(score*9/(total*2))))
	end
	local RANKS={'F','E','D','C','B','A','AA','AAA'}
	local tour=require('lua.data.select_back')
	local from,last
	skin.scenes={{id='deep',path=DIR..'deep.scene.json',loop=true,timer=function()
		local now=state.time()
		if not last or now<last then
			local n=#tour.order
			local at=((number(24) or 0)*3600+(number(25) or 0)*60+(number(26) or 0))*7%n+1
			while from and tour.order[at]==tour.order[from] do at=at%n+1 end
			from=at
		end
		last=now
		return -(from-1)*tour.hold*1000
	end}}
	table.insert(skin.destination,{id='deep',dst={{x=0,y=0,w=1920,h=1080}}})
	table.insert(skin.image,{id='back',src='back',x=0,y=0,w=480,h=270})
	put('back',0,0,1920,1080,{filter=1})
	entered=#skin.destination
	local PAD,ROW=14,50
	local HIGH=ROW+2*PAD
	local OVER=3
	local KINDS={'song','red','red','gold','missing','silver','silver','missing','silver','silver','silver'}
	local off,on={},{}
	for i,k in ipairs(KINDS) do off[i],on[i]=image('bar-'..k),image('bar-'..k..'-on') end
	table.insert(skin.imageset,{id='row',images=off}); table.insert(skin.imageset,{id='row-on',images=on})
	local list={id='songlist',center=9+OVER,clickable={},listoff={},liston={},text={},level={},lamp={},label={},scorerank={}}
	for i=-OVER,20 do
		local n=i+OVER+1
		list.clickable[n]=n-1
		local far=math.abs(i-9)
		local top=75+ROW*i+(i<9 and -6 or i>9 and 6 or 0)
		local a=math.floor(255*math.max(.8,1-far^3/5000)+.5)
		list.listoff[n]={id='row',dst={{x=1220-PAD,y=1080-top+PAD-HIGH,w=744,h=HIGH,a=a}}}
		list.liston[n]={id='row-on',dst={{x=1190-PAD,y=1080-top+PAD-HIGH,w=744,h=HIGH}}}
		for _,d in ipairs({list.listoff[n],list.liston[n]}) do
			local k,at=d.dst[1],740+24*i
			local function key(time,ox) return {time=time,x=k.x+ox,y=k.y,w=k.w,h=k.h,a=k.a or 255,acc=2} end
			d.dst={key(0,820),key(at,820),key(at+320,0)}; d.loop=at+320
		end
	end
	local function inside(id,x,y,w,h,more)
		local d={x=PAD+x,y=HIGH-PAD-y-h,w=w,h=h}
		for k,v in pairs(more or {}) do d[k]=v end
		return {id=id,dst={d}}
	end
	table.insert(skin.text,{id='row-text',font=1,size=27,align=0,overflow=1,shrinkMode=1,outlineColor='08060aff',outlineWidth=1})
	for i=0,13 do
		local folder=i>=4 and i<=7 or i>=9
		list.text[i+1]=inside('row-text',folder and 40 or 110,8,folder and 480 or 390,31)
	end
	for i,name in ipairs({'none','beginner','normal','hyper','another','insane','none'}) do
		local p=parts['level-'..name]
		table.insert(skin.value,{id='row-level-'..i,src='parts',x=p[1],y=p[2],w=p[3],h=p[4],divx=10,digit=3,align=2,space=-3})
		list.level[i]=inside('row-level-'..i,58-42,7,30,36)
	end
	local BLINK={[1]=50,[7]=133,[8]=100,[9]=133,[10]=133}
	list.lamp[1]=inside(image('dot'),-10,-6,46,62,{a=0})
	for i=1,10 do
		local p=parts['lamp-'..i]; local n=p[3]/46
		table.insert(skin.image,{id='row-lamp-'..i,src='parts',x=p[1],y=p[2],w=p[3],h=p[4],divx=n,cycle=BLINK[i]})
		list.lamp[i+1]=inside('row-lamp-'..i,-10,-6,46,62)
	end
	for i,t in ipairs({'LN','','','CN','HCN','HLN','BGA'}) do
		list.label[i]=inside(image(t=='' and 'dot' or 'tag-'..t),t=='BGA' and 507 or 563,8,57,34,{a=t=='' and 0 or 255})
	end
	local plates={}
	for i,r in ipairs(RANKS) do plates[i]=image('plate-'..r) end
	plates[9]=plates[8]
	local place=inside(nil,-62,-1,76,60)
	list.scorerank={mode='image',images=plates,dst=place.dst}
	skin.songlist=list
	table.insert(skin.destination,{id='songlist'})
	entered=#skin.destination
	part('bar-glow',1190-PAD,75+ROW*9-PAD)
	part('arrows',1810,525)
	enter(0,0,740+24*9+300,160)
	local RX,RY,TOP,LONG=1838,214,214+38,722
	part('rail',RX-12,RY-12)
	local function strip(name,cells,kind,x)
		local function band(id,source,segments,outset,more)
			local p=parts[source]
			table.insert(skin.graph,{id=name..id,src='parts',x=p[1],y=p[2],w=20*cells,h=p[4],divx=cells,distribution=kind,angle=1,
				segments=segments,outset=outset})
			put(name..id,x,TOP+LONG,19,-LONG,more)
		end
		local quiet=function() return not song() end
		band('',name,'all',0,{draw=quiet})
		band('-others',name,'others',0,{draw=song,r=135,g=135,b=140})
		for i,glow in ipairs({7,5,3}) do band('-glow'..i,'cells-white','selected',glow,{r=255,g=50,b=70,a=50+30*i}) end
		band('-edge','cells-white','selected',2)
		band('-now',name,'selected',0)
	end
	strip('cells-lamp',11,'currentFolderLamp',RX+7)
	strip('cells-rank',9,'currentFolderScoreRank',RX+30)
	part('groove',1900,RY)
	do
		local p=parts.knob
		table.insert(skin.slider,{id='position',src='parts',x=p[1],y=p[2],w=p[3],h=p[4],type=1,angle=2,range=776-32-8})
		put('position',1892,RY+4-8,28,48)
	end
	enter(130,0,1020,300)
	table.insert(skin.image,{id='head',src='head',x=0,y=0,w=1920,h=72}); put('head',0,0,1920,72); enter(0,-100,680,300,true)
	table.insert(skin.image,{id='foot',src='foot',x=0,y=0,w=1920,h=86}); put('foot',0,994,1920,86); enter(0,110,740,300,true)
	local stage=require('lua.bmz_stage')
	stage.add(skin,'stage',function(id,draw)
		local d=put(id,800,13,320,30,{draw=draw})
		d.dst=stage.place(id,d.dst)
	end)
	enter(0,-100,680,300)
	text('曲を選んでください',2,19,2,1890,1038,400,{draw=song,r=255,g=206,b=200},0)
	text('フォルダを選んでください',2,19,2,1890,1038,400,{draw=function() return not song() end,r=255,g=206,b=200},0)
	enter(0,110,740,300)
	part('clock',1680,-2)
	digits('num-clock',2,'m',1718,62,24,nil,{zero=1})
	part('colon',1773,66)
	digits('num-clock',2,'m',1853,62,25,nil,{zero=1})
	enter(0,-220,760,320)
	do
		local NAMES={'ALL','4','5','6','7','8','9','10','14','24','48'}
		local at={}
		for i,n in ipairs(NAMES) do at[tonumber(n) or 0]=i-1 end
		local FILTER={[0]=0,5,7,10,14,9,24,48,0,0,4,6,8}
		local mode=once(function()
			local n=song() and state.event_index(19180) or FILTER[state.event_index(11) or 0]
			return at[n or 0] or 0
		end)
		local X,Y=40-16,82-16
		part('keys-ALL',X,Y)
		for _,b in ipairs({{28,32,'num'},{120,52,'board'}}) do
			local id=b[3]
			local pics={}
			for i,n in ipairs(NAMES) do pics[i]=n~='ALL' and image('keys-'..n..'-'..id) or nil end
			pics[1]=pics[2]
			choose('keys-'..id,pics,mode)
			local p=parts['keys-4-'..id]
			put('keys-'..id,X+b[1],Y+b[2],p[3],p[4],{draw=function() return mode()>0 end})
		end
	end
	enter(-380,0,820,300)
	local C=490
	text(13,1,30,1,C,232,820,{r=255,g=214,b=208},1.5); enter(-160,0,880,300)
	text(12,2,72,1,C,290,840,nil,2.5); enter(-220,0,920,320)
	text(14,1,34,1,C,402,820,nil,1.5); enter(-160,0,960,300)
	do
		local low=once(function() return number(91) or 0 end)
		local high=once(function() return number(90) or 0 end)
		local flat=function() return song() and high()>0 and low()==high() end
		local soft=function() return song() and high()>0 and low()~=high() end
		local function wide(n) return n>=1000 and 4 or n>=100 and 3 or 2 end
		local CELL,WORD,DASH=32,88,30
		for a=2,4 do
			local w=WORD+CELL*a
			local draw=function() return flat() and wide(high())==a end
			part('bpm',C-w/2-8,461,{draw=draw})
			digits('num-bpm',a,'l',C-w/2+WORD,461,high,{draw=draw},{space=CELL-32})
			for b=a,4 do
				local w=WORD+CELL*(a+b)+DASH
				local draw=function() return soft() and wide(low())==a and wide(high())==b end
				part('bpm',C-w/2-8,461,{draw=draw})
				digits('num-bpm',a,'l',C-w/2+WORD,461,low,{draw=draw},{space=CELL-32})
				part('bpm-dash',C-w/2+WORD+CELL*a-3,461,{draw=draw})
				digits('num-bpm',b,'l',C-w/2+WORD+CELL*a+DASH,461,high,{draw=draw},{space=CELL-32})
			end
		end
	end
	enter(-160,0,990,300)
	local now=once(function()
		if not song() then return 0 end
		for i=1,5 do if state.option(150+i) then return i end end
		return 0
	end)
	for i,name in ipairs({'beginner','normal','hyper','another','insane'}) do
		local cx,cy=174+158*(i-1),602
		local level=once(function() return i==now() and number(96) or number(44+i) end)
		local mode=once(function() return i==now() and 1 or (level() or 0)>0 and 2 or 3 end)
		local jump={act=91+i}
		for m,s in ipairs({'on','off','none'}) do
			local draw=function() return song() and mode()==m end
			part('flower-'..name..'-'..s,cx-110,cy-110,{draw=draw,act=m==2 and jump.act or nil})
			local p=parts['name-'..name..'-'..s]
			part('name-'..name..'-'..s,cx-p[3]/2,m==1 and 676 or 660,{draw=draw})
		end
		digits('flower-level-on',2,'m',cx,cy-27,level,{draw=function() return mode()==1 and song() and (level() or 0)>0 end},{space=-3})
		digits('flower-level',2,'m',cx,cy-21,level,{draw=function() return mode()==2 and song() end},{space=-3})
		enter(0,70,980+45*i,280)
	end
	local SX,SY=56,752
	part('score-board',SX-8,SY-8)
	local function row(i) return SY+35+22*i-7 end
	local function pale(i,value,draw)
		digits('num',4,'r',SX+262,row(i),value,{draw=draw},{cells=11,zero=2})
	end
	pale(0,71,played); pale(1,76,played); pale(2,427,played)
	local ranked=function() return song() and (number(179) or 0)>0 end
	digits('num-gold',6,'r',SX+192,row(3),179,{draw=ranked})
	part('slash',SX+189,row(3)+3,{draw=function() return song() and (number(180) or 0)>0 end})
	digits('num-small',6,'l',SX+211,row(3)+2,180,{draw=function() return song() and (number(180) or 0)>0 end,r=206,g=200,b=198})
	local grade=once(function() return played() and level_of(ex(),notes()) or 0 end)
	local big,little={},{}
	for i,r in ipairs(RANKS) do
		big[i],little[i]=image('rank-'..r),image('small-'..r)
		part('rank-'..r,SX+276,SY+24,{draw=function() return grade()==i end})
	end
	local clears,near={},{}
	for i=0,10 do clears[i+1]=image('clears',0,24*i,130,24) end
	for i=0,8 do near[i+1]=image('nearest',0,24*i,70,24) end
	choose('clear',clears,lamp)
	put('clear',SX+262,SY+91,130,24,{draw=song})
	local edge=once(function() return played() and math.max(2,math.min(9,math.floor(ex()*9/(notes()*2)+.5))) or 2 end)
	choose('near',near,function() return edge()-1 end)
	put('near',SX+368,SY+91,70,24,{draw=played})
	digits('signed',4,'l',SX+430,SY+91,function() return ex()-math.ceil(edge()*notes()*2/9) end,{draw=played},{cells=12,rows=2})
	local fill=parts['rate-fill']
	table.insert(skin.graph,{id='rate',src='parts',x=fill[1],y=fill[2],w=fill[3],h=fill[4],angle=0,value=function()
		return notes()>0 and math.min(1,ex()/(notes()*2)) or 0
	end})
	put('rate',SX+20,SY+128,450,20,{draw=played})
	part('rate-marks',SX+20,SY+128)
	table.insert(skin.judgegraph,{id='density',type=0,backTexOff=1,delay=0,noGap=0})
	put('density',SX+20,SY+184,450,40,{draw=song})
	text('ノーツの分布',2,12,0,SX+26,SY+168,160,{r=255,g=206,b=204},1)
	part('notes',SX+472-80,SY+161,{draw=song}); digits('num-small',6,'r',SX+392,SY+162,notes,{draw=song})
	enter(0,330,940,340,true)
	local BX,BY,SHOWN=572,752,6
	local world=function() return state.option(1965) end
	part('board-ir',BX-8,BY-8); part('board-rival-title',BX-8+16,BY-8+6,{draw=function() return not world() end})
	local mine=once(function()
		local rank=number(179)
		if not song() or not rank or rank<=0 then return 0 end
		for i=1,SHOWN do if number(389+i)==rank and number(379+i)==ex() then return i end end
		return rank>SHOWN and SHOWN or 0
	end)
	local outside=once(function() return mine()==SHOWN and number(389+SHOWN)~=number(179) end)
	local COLORS={{255,214,90},{222,226,236},{240,170,120}}
	for i=1,SHOWN do
		local y=BY+28+34*(i-1)
		local own=function() return i==SHOWN and outside() end
		local place=function() return own() and number(179) or number(389+i) end
		local score=function() return own() and ex() or number(379+i) end
		local shown=once(function() return song() and (place() or 0)>0 end)
		part('rival-me',BX+4,y,{draw=function() return mine()==i end})
		local c=COLORS[i] or {190,192,198}
		digits('num-small',4,'r',BX+54,y+5,place,{draw=shown,r=c[1],g=c[2],b=c[3]},{space=-1}); part('place',BX+54,y+8,{draw=shown,r=c[1],g=c[2],b=c[3]})
		text(function() return own() and state.text(2) or state.text(119+i) end,1,21,0,BX+76,y+5,150,{draw=shown},1)
		choose('rival-rank-'..i,little,function() return (level_of(score(),notes()) or 1)-1 end)
		put('rival-rank-'..i,BX+224,y+1,80,30,{draw=function() return shown() and level_of(score(),notes())~=nil end})
		digits('num',5,'r',BX+413,y+3,score,{draw=shown},{cells=11,plain=true})
		choose('rival-clear-'..i,clears,function() return own() and lamp() or math.max(0,math.min(10,state.event_index(389+i) or 0)) end)
		put('rival-clear-'..i,BX+423,y+4,130,24,{draw=shown})
	end
	text(function()
		if not song() then return '' end
		if not state.option(51) then return 'IRは使っていません' end
		if state.option(604) then return 'IRへ接続できませんでした' end
		if state.option(602) then return 'まだ記録がありません' end
		return '読み込み中…'
	end,2,18,1,BX+280,BY+118,500,{draw=function() return song() and (number(390) or 0)<=0 end,r=205,g=205,b=205},1)
	enter(0,330,1000,340,true)
	require('lua.bmz_select_option').add({state=state,once=once,parts=parts,image=image,put=put,text_id=text_id,digits=digits})
	table.insert(skin.scenes,{id='doors',path='images/end/close/select-open.scene.json',timer=0,loop=false})
	table.insert(skin.destination,{id='doors',draw=function() return state.time()<1300000 end,dst={{x=0,y=0,w=1920,h=1080}}})
	require('lua.bmz_hires').apply(skin)
	require('lua.bmz_atlas').apply(skin)
	return require('lua.bmz_hub').apply(skin)
end
return {header=header,main=main}
