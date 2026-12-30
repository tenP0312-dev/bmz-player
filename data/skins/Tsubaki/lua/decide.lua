local DIR='images/end/close/'
local CLOSE,LAST=1860,640
local BOOM,CX,CY=420,960,540
local header={
	type=6,name="Tsubaki / decide",w=1920,h=1080,
	scene=CLOSE,fadeout=LAST,input=CLOSE,
	property={
		{name="Skip",item={{name="Off",op=900},{name="On",op=901}},def="Off"},
		{name="IR Rank",item={{name="On",op=910},{name="Off",op=911}},def="On"},
		{name="Stage Display",item={{name="Auto (Decide / course)",op=980},
			{name="1ST",op=981},{name="2ND",op=982},{name="3RD",op=983},{name="4TH",op=984},
			{name="FINAL",op=985},{name="EXTRA",op=986}},def="Auto (Decide / course)"},
	},
	filepath={},offset={},
}
do
	local settings=require('lua.bmz_settings')
	local labels={}
	settings.label(labels,"Skip","キーですぐ飛ばす",{Off="できない",On="できる"})
	settings.label(labels,"IR Rank","IR順位",{On="出す",Off="消す"})
	settings.label(labels,"Stage Display","STAGEの表示",settings.stage)
	header.propertyLabels=labels
end
local function main()
	local state=require('lua.bmz_state')
	local option=skin_config.option or {}
	local skin={}
	for k,v in pairs(header) do skin[k]=v end
	if option["Skip"]==901 then skin.input=300 end
	skin.font={{id=0,path="images/font/NotoSansCJKjp-Black.otf"},{id=1,path="images/font/MPLUSRounded1c-Medium.ttf"}}
	skin.source,skin.image,skin.imageset,skin.value,skin.text,skin.scenes,skin.destination={},{},{},{},{},{},{}
	local function number(id)
		local n=tonumber(state.number(id))
		return n and n>0 and n<2147483647 and math.floor(n) or 0
	end
	local function put(d) table.insert(skin.destination,d) end
	local function full(id) put({id=id,dst={{x=0,y=0,w=1920,h=1080}}}) end
	local function frames(keys,wide)
		local dst={}
		for i,k in ipairs(keys) do
			local x=wide and k[2] or k[2]-k[4]/2
			dst[i]={time=k[1],x=math.floor(x+.5),y=math.floor(1080-k[3]-k[5]/2+.5),w=math.floor(k[4]+.5),h=math.floor(k[5]+.5),
				a=k[6],r=k[7] or 255,g=k[8] or 255,b=k[9] or 255}
		end
		return dst
	end
	local function closing() return state.timer(2)~=state.timer_off_value end
	local function show(id,keys,out,wide,draw,blend)
		local last=keys[#keys]
		put({id=id,loop=last[1],blend=blend,draw=function() return not closing() and (not draw or draw()) end,dst=frames(keys,wide)})
		out=out or {{0},{140}}
		local gone={}
		for i,o in ipairs(out) do
			local k={}
			for j=1,9 do k[j]=last[j] end
			k[1]=o[1]
			if o[2] then k[2],k[4],k[5]=k[2]+(last[4]*(1-o[2])/2)*(wide or 0),k[4]*o[2],k[5]*o[2] end
			k[6]=math.floor(last[6]*(o[3] or (i==#out and 0 or 1))+.5)
			gone[i]=k
		end
		put({id=id,timer=2,loop=-1,blend=blend,draw=draw,dst=frames(gone,wide)})
	end
	table.insert(skin.scenes,{id="bloom",path=DIR.."decide.scene.json",timer=0,loop=false})
	table.insert(skin.scenes,{id="doors",path=DIR.."decide-close.scene.json",timer=2,loop=false})
	full("bloom")
	put({id="doors",timer=2,dst={{x=0,y=0,w=1920,h=1080}}})
	table.insert(skin.source,{id="level",path=DIR.."decide/level.png"})
	table.insert(skin.value,{id="level",src="level",x=0,y=0,w=1240,h=144,divx=10,digit=2,align=2,ref=96})
	local function core(t,s) return {t,CX-3-51*s,CY+1,51*s,59.2*s,255} end
	local keys={core(40,.01),core(220,1.12),core(300,1.02)}
	for _,t in ipairs({BOOM,440,460,480,500,530,560,600,650,700,800,1000}) do
		local e=(t-BOOM)/1000
		table.insert(keys,core(t,(1+.34*math.exp(-11*e))*(1+.035*math.exp(-9*e))))
	end
	show("level",keys,{{0,1,1},{70,.82,1},{140,.72,1},{200,.67,1},{270,.63,0}},2,
		function() local n=number(96); return n>0 and n<100 end)
	local stage=require('lua.bmz_stage')
	stage.add(skin,"stage",function(id,draw)
		local first=#skin.destination+1
		show(id,{{500,CX,84,60,32,0},{640,CX,84,341,32,255}},nil,nil,draw)
		for i=first,#skin.destination do
			local d=skin.destination[i]
			d.dst=stage.place(id,d.dst)
		end
	end)
	local function text(id,ref,font,align)
		table.insert(skin.text,{id=id,font=font,size=1,align=align or 1,ref=ref,overflow=1,shrinkMode=1})
	end
	text("genre",13,1); text("title",12,0); text("artist",14,1)
	show("genre",{{480,CX,148,1500,27,0,176,176,176},{620,CX,148,1500,27,255,176,176,176}},nil,1)
	show("title",{{500,CX,215,2100,160,0,150,20,30},{600,CX,215,1700,90,190,150,20,30},{660,CX,215,1700,78,150,150,20,30},{1000,CX,215,1700,78,0,150,20,30}},nil,1,nil,2)
	show("title",{{500,CX,215,2100,160,0,248,245,242},{560,CX,215,1900,112,170,248,245,242},{660,CX,215,1700,76,255,248,245,242}},nil,1)
	show("artist",{{640,CX,287,1500,34,0,214,214,214},{780,CX,287,1500,34,255,214,214,214}},nil,1)
	table.insert(skin.source,{id="difficulty",path=DIR.."decide/difficulty.png"})
	local plates={}
	for i=0,11 do
		plates[i+1]="difficulty"..i
		table.insert(skin.image,{id=plates[i+1],src="difficulty",x=0,y=i*128,w=940,h=128})
	end
	local function listed() return (state.text(1002) or '')~='' end
	table.insert(skin.imageset,{id="difficulty",images=plates,value=function()
		local kind=0
		for i=1,5 do if state.option(150+i) then kind=i end end
		return kind+(listed() and 0 or 6)
	end})
	show("difficulty",{{620,CX,840,560,76,0},{760,CX,840,470,64,255}})
	text("table",1002,0)
	show("table",{{660,1103,840,140,29,0,228,228,228},{780,1103,840,140,29,255,228,228,228}},nil,1,listed)
	if option["IR Rank"]~=911 then
		local function known() return number(180)>0 end
		local function ranked() return known() and number(179)>0 end
		for _,n in ipairs({"panel","none","rank","small"}) do table.insert(skin.source,{id=n,path=DIR.."decide/"..n..".png"}) end
		table.insert(skin.image,{id="panel",src="panel",x=0,y=0,w=1240,h=184})
		table.insert(skin.image,{id="none",src="none",x=0,y=0,w=68,h=96})
		table.insert(skin.value,{id="ir-rank",src="rank",x=0,y=0,w=680,h=96,divx=10,digit=4,align=0,ref=179})
		table.insert(skin.value,{id="ir-total",src="small",x=0,y=0,w=420,h=96,divx=10,digit=5,align=1,ref=180})
		table.insert(skin.value,{id="ir-top",src="small",x=0,y=0,w=420,h=96,divx=10,digit=5,align=0,ref=380})
		local function slide(id,x,w,h,wide,draw)
			show(id,{{770,x+700,960,w,h,255},{850,x+190,960,w,h,255},{930,x+34,960,w,h,255},{1020,x,960,w,h,255}},nil,wide,draw)
		end
		local left=1300
		slide("panel",left+310,620,92,nil,known)
		slide("ir-rank",left+290-4*34,34,48,1,ranked)
		slide("none",left+273,34,48,nil,function() return known() and not ranked() end)
		slide("ir-total",left+322,21,48,1,known)
		slide("ir-top",left+600-5*21,21,48,1,function() return known() and number(380)>0 end)
	end
	require('lua.bmz_hires').apply(skin)
	require('lua.bmz_atlas').apply(skin)
	require('lua.bmz_hub').apply(skin)
	return skin
end
return {header=header,main=main}
