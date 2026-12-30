local M={}
local FADE,HOLD=160,3600000
local MB=2
function M.add(t)
	local state,once,parts,image=t.state,t.once,t.parts,t.image
	local off=state.timer_off_value
	local function clock(open,close)
		local opened,closed,start
		return once(function()
			local a,b=state.timer(open),state.timer(close)
			if a and a~=off then
				if a~=opened then
					local gone=closed and (a-closed)/1000 or FADE
					opened,closed,start=a,nil,a-math.max(0,FADE-gone)*1000
				end
			elseif opened and b and b~=off then
				if b~=closed then
					local shown=math.min(FADE,(b-start)/1000)
					closed,start=b,b-(HOLD+FADE-shown)*1000
				end
			else opened,start=nil,nil end
			return start or off
		end)
	end
	local timer
	local function put(id,x,y,w,h,more)
		local d=t.put(id,x,y,w,h,more)
		local a,first=d.dst[1].a or 255,d.dst[1]
		first.time=0; first.a=0
		d.dst={first,{time=FADE,a=a},{time=HOLD,a=a},{time=HOLD+FADE,a=0}}
		d.timer=timer; d.loop=-1
		return d
	end
	local function part(name,x,y,more) return put(image(name),x,y,parts[name][3],parts[name][4],more) end
	local function word(name,x,y,more) return part(name,x-parts[name][3]/2,y-parts[name][4]/2,more) end
	local function text(value,font,size,align,x,y,w,more,line) return put(t.text_id(value,font,size,align,line),x,y,w,size,more) end
	local function fill(x,y,w,h,r,g,b,a) return put(image('dot'),x,y,w,h,{r=r,g=g,b=b,a=a}) end
	local function frame(x,y,w,title)
		part('opt-frame-l',x-20,y-20)
		put(image('opt-frame-m'),x+30,y-20,w-60,950)
		part('opt-frame-r',x+w-30,y-20)
		local pw=w<400 and 300 or 420
		part('opt-plate-'..pw,x+(w-pw)/2,y+4)
		word(title,x+w/2,y+20)
	end
	local function hair(cx,y,w) return part('opt-hair-'..w,cx-w/2,y-4) end
	local function card(x,y,w,color,titles)
		local c={r=color[1],g=color[2],b=color[3]}
		for _,k in ipairs({'edge','card'}) do
			part('opt-'..k..'-l',x,y,k=='edge' and c or nil)
			put(image('opt-'..k..'-m'),x+20,y,w-40,454,k=='edge' and c or nil)
			part('opt-'..k..'-r',x+w-20,y,k=='edge' and c or nil)
		end
		for i,v in ipairs(titles) do text(v,MB,20,1,x+w/2,y+(#titles==1 and 30 or -8+25*i),w-18,nil,0) end
	end
	local function item(x,y,w,name,on)
		part('opt-off-'..w,x,y)
		if name then word(name,x+w/2,y+17) end
		return function() part('opt-on-'..w,x-30,y-30,{draw=on}); if name then word(name,x+w/2,y+17,{draw=on}) end end
	end
	local function pad(cx,y,keys)
		local x=cx-70
		part('opt-pad',x,y)
		for _,n in ipairs(keys) do
			local kx=math.floor(14+(n-1)*15.2+.5)
			part('opt-lit',x+kx-4,y+(n%2==1 and 56 or 14)-4)
			part(n%2==1 and 'opt-down' or 'opt-up',x+kx+12-16,n%2==1 and y+106-11 or y-2-17)
		end
	end
	local function top(x,w,hint,view,label,name,lines,names,plain)
		local cx,left=x+w/2,x+math.floor((w-980)/2)
		text(hint,MB,20,1,cx,82,w-60,{r=226,g=244,b=214},0)
		hair(cx,113,w>1300 and 1440 or 1160)
		part('opt-lane',left,124)
		view(left+6,130)
		word('opt-h-preview',left+135,456)
		text(label,MB,24,0,left+340,166,640,{r=170,g=226,b=130},0)
		for _,v in ipairs(names or {}) do
			local p=parts['opt-w-'..v[1]]
			put(image('opt-w-'..v[1]),left+338-8,204+27-math.floor(p[4]*1.1),math.floor(p[3]*2.2),math.floor(p[4]*2.2),{draw=v[2]})
		end
		text(name,MB,50,0,left+338,204,640,plain and {draw=plain} or nil,0)
		fill(left+340,272,640,2,132,226,70,150)
		for i,v in ipairs(lines) do text(v,MB,25,0,left+340,254+40*i,640,{r=232,g=234,b=230},0) end
	end
	local function bottom(chip)
		fill(-200,1018,2320,162,6,5,7,255)
		word('opt-h-info',960,968,{r=190,g=190,b=196})
		fill(60,968,800,1,150,150,156,150); fill(1060,968,800,1,150,150,156,150)
		part('opt-chip-'..chip,790,986)
	end
	local LANES={[0]={0,51,'red'},{52,31,'white'},{84,25,'blue'},{110,31,'white'},{142,25,'blue'},{168,31,'white'},{200,25,'blue'},{226,31,'white'}}
	local DROP=254
	local flow,flow_start
	local function fall(id,x,y,w,h,at,whole,period,long,more)
		local size=math.max(h,long)
		local function state_at(p)
			local head,tail=math.min(DROP,p),math.max(0,p-size)
			return {x=x,y=1080-(y+head),w=w,h=math.max(0,head-math.min(DROP,tail)),a=p<DROP+size and 255 or 0}
		end
		local marks={at}
		for _,p in ipairs({size,DROP,DROP+size-.01,DROP+size,whole-.01,whole,whole+size,whole+DROP,whole+DROP+size-.01,whole+DROP+size,at+whole}) do if p>at and p<=at+whole then marks[#marks+1]=p end end
		table.sort(marks)
		local dst,last={},0
		for _,p in ipairs(marks) do
			local v=state_at(p==at+whole and at or p%whole)
			if p==at+whole and p%whole==0 then v=state_at(whole-.01) end
			v.time=math.max(last+1,FADE+math.floor((p-at)/whole*period+.5)); last=v.time
			for _,k in ipairs({'y','h'}) do v[k]=math.floor(v[k]+.5) end
			dst[#dst+1]=v
		end
		local first={}
		for k,v in pairs(dst[1]) do first[k]=v end
		first.time,first.a=0,0
		table.insert(dst,1,first)
		local d=put(id,x,y,w,h,more)
		for _,v in ipairs(dst) do v.r,v.g,v.b=d.dst[1].r,d.dst[1].g,d.dst[1].b end
		d.dst,d.timer,d.loop=dst,flow,FADE
		return d
	end
	local function shut(x,y,w,h)
		local d=fill(x,y,w,h,0,0,0,255)
		local v=d.dst[1]
		local function at(time,a) return {time=time,a=a,x=v.x,y=v.y,w=v.w,h=v.h,r=0,g=0,b=0} end
		d.dst={at(0,0),at(HOLD,0),at(HOLD+FADE/2,255),at(HOLD+FADE,0)}
	end
	local function flowing(open,close)
		return once(function()
			local a,b=state.timer(open),state.timer(close)
			if a and a~=off then flow_start=a; return a end
			if not b or b==off or timer()==off then return off end
			if state.time()-b>=FADE/2*1000 then return off end
			return flow_start or off
		end)
	end
	timer=clock(21,31); flow=flowing(21,31)
	fill(-200,-100,2320,1280,0,0,0,222)
	local function index(id) return once(function() return state.event_index(id) or 0 end) end
	local arrange,gauge,hsfix,double,mode,target=index(344),index(40),index(55),index(54),index(1970),index(41)
	local count=once(function() return math.max(0,tonumber(state.number(20760)) or 0) end)
	local profile=once(function() return math.max(0,tonumber(state.number(20761)) or 0)-1 end)
	local GROUPS={{1,'判定','判',{255,204,196}},{2,'ゲージとターゲット','ゲ',{206,250,150}},{4,'IR','IR',{180,220,255}}}
	local function groups(id) return once(function() return math.max(0,tonumber(state.number(id)) or 0) end) end
	local function has(sum,bit) return math.floor(sum/bit)%2==1 end
	local function listing(sum)
		local names={}
		for _,g in ipairs(GROUPS) do if has(sum,g[1]) then names[#names+1]=g[2] end end
		return table.concat(names,'・')
	end
	local inside,changed,ir=groups(20750),groups(20757),groups(20758)
	local function profile_note(v)
		if v<0 then return {'未選択','保存した設定に切り替えます'} end
		local more=changed()>0 and listing(changed())..' も変わりました' or inside()>0 and listing(inside())..' は同じです' or '保存した設定に切り替えました'
		return {state.text(20760) or '',more,ir()==2 and '保存した IR は使えず、前の IR のままです' or '見た目は次のプレイから変わります'}
	end
	local RANDOMS={{'NORMAL','譜面のとおりに降ります'},{'MIRROR','左右を反転します'},{'RANDOM','レーンの並びを、プレイごとに','ばらばらに入れ替えます'},{'R-RANDOM','レーンの並びを、順番を保ったまま','横にずらします'},
		{'S-RANDOM','ノーツを1つずつ、ばらばらの','レーンに振り分けます'},{'SPIRAL','レーンの並びを、少しずつ','回転するように変えていきます'},{'H-RANDOM','S-RANDOM と同じですが、同じレーンに','短い間隔で続かないようにします'},{'ALL-SCR','できるだけ多くのノーツを','スクラッチに集めます'},
		{'RANDOM-EX','スクラッチも含めて','レーンの並びを入れ替えます'},{'S-RANDOM-EX','スクラッチも含めて、ノーツを1つずつ','ばらばらに振り分けます'},{'F-RANDOM','左半分と右半分のそれぞれの中で','並びを入れ替えます。中央は動きません'},{'MF-RANDOM','F-RANDOM の配置を、','さらに左右反転します'}}
	local GAUGES={{'ASSIST EASY','60% 以上で終わればクリアです','EASY よりもクリアしやすいゲージです'},{'EASY','80% 以上で終わればクリアです','NORMAL よりも減りにくいゲージです'},{'NORMAL','80% 以上で終わればクリアです'},{'HARD','100% から始まり、0% になると','そこで曲が終わります'},{'EX-HARD','HARD よりも大きく減ります','0% になると、そこで曲が終わります'},{'HAZARD','コンボが切れるミスをすると、','そこで曲が終わります'}}
	local FIXES={{'OFF','基準の BPM を決めません'},{'START BPM','曲の始まりの BPM を基準に','ノーツの速さを決めます'},{'MAX BPM','いちばん速い BPM を基準に','ノーツの速さを決めます'},{'MAIN BPM','曲の中心になる BPM を基準に','ノーツの速さを決めます'},{'MIN BPM','いちばん遅い BPM を基準に','ノーツの速さを決めます'}}
	local DOUBLES={{'OFF','左右の入れ替えや、両側で遊ぶ','設定を使いません'},{'FLIP','左右の譜面を入れ替えます'},{'BATTLE','同じ譜面を両側に出して遊びます'},{'BATTLE AS','同じ譜面を両側に出して遊びます','スクラッチは自動で回ります'}}
	local MODES={{'NORMAL','ふつうに遊びます'},{'PRACTICE','範囲や条件を決めて練習します'},{'AUTOPLAY','自動演奏を見ます'},{'AUTO BATTLE','自動演奏と並んで遊びます'},{'G-BATTLE','前の記録と並んで遊びます'}}
	local WATCH={{'譜面の配置',arrange,RANDOMS},{'グルーヴゲージ',gauge,GAUGES},
		{'スキンプロファイル',profile,profile_note},
		{'ハイスピードの基準',hsfix,FIXES},{'DP オプション',double,DOUBLES},{'プレイモード',mode,MODES},
		{'ターゲット',target,function() return {state.text(3) or '','プレイ中のスコアグラフで、','この目標と比べます'} end}}
	local seen,last={},1
	local function latest(i)
		return function()
			for n,w in ipairs(WATCH) do
				local v=w[2]()
				if seen[n] and seen[n]~=v then last=n end
				seen[n]=v
			end
			local at=state.timer(20750)
			if at and at~=off and state.time()-at<300000 then last=3 end
			local w=WATCH[last]
			if i==0 then return w[1] end
			local v=w[2]()
			local o=type(w[3])=='function' and w[3](v) or w[3][v+1] or {}
			return o[i] or ''
		end
	end
	local BASE={{1},{3},{5},{7},{2,6},{4},{0,1},{5},{3,7},{2},{4},{6}}
	local function each(fn) return function(row,i,l) return l==0 and 0 or fn(l,row,i) end end
	local SHUFFLE,SPLIT={4,1,6,3,7,2,5},{3,1,2,4,6,7,5}
	local EX={[0]=3,6,0,2,7,4,1,5}
	local LOOSE={{4},{4},{1},{6},{7,3},{2},{0,5},{5},{1,2},{6},{3},{3}}
	local SPREAD={{4},{1},{6},{3},{7,2},{5},{0,1},{4},{6,2},{7},{3},{5}}
	local LOOSEX={{0},{5},{2},{0},{7,3},{1},{4,6},{0},{1,5},{2},{7},{3}}
	local MOVE={
		each(function(l) return l end),each(function(l) return 8-l end),each(function(l) return SHUFFLE[l] end),each(function(l) return (l+2)%7+1 end),
		function(row,i) return LOOSE[row][i] end,each(function(l,row) return (l+row-2)%7+1 end),function(row,i) return SPREAD[row][i] end,
		function(_,i,l) return i==1 and 0 or l end,function(_,_,l) return EX[l] end,function(row,i) return LOOSEX[row][i] end,
		each(function(l) return SPLIT[l] end),each(function(l) return 8-SPLIT[l] end)}
	local function notes(x,y)
		for row,list in ipairs(BASE) do
			local on={}
			for n,move in ipairs(MOVE) do
				for i,l in ipairs(list) do
					local to=move(row,i,l)
					on[to]=on[to] or {}; on[to][n-1]=true
				end
			end
			for l=0,7 do
				local set=on[l]
				if set then
					local v=LANES[l]
					fall(image('opt-note-'..v[3]),x+v[1],y,v[2]-1,8,(1-(row-1)/#BASE)*DROP%DROP,DROP,1900,0,{draw=function() return set[arrange()] end})
				end
			end
		end
		shut(x,y,258,DROP)
	end
	local LOOK={{4.8,90,{150,90,240}},{4.8,90,{70,214,90}},{6,90,{60,190,240}},{9,100,{236,44,52}},{18,100,{246,206,40}},{100,100,{150,150,160}}}
	local function meter(x,y)
		fill(x+6,y+6,258,16,18,18,20)
		for n,v in ipairs(LOOK) do
			local d=fill(x+6,y+6,258,16,v[3][1],v[3][2],v[3][3],255)
			local f,now,dst=d.dst[1],v[2],{}
			local function key(time,value,a) dst[#dst+1]={time=time,x=f.x,y=f.y,w=math.floor(258*value/100+.5),h=16,r=f.r,g=f.g,b=f.b,a=a or 255} end
			key(0,now,0); key(FADE,now)
			for i=1,4 do
				key(FADE+900*i,now); now=math.max(0,now-v[1]); key(FADE+900*i+50,now)
			end
			key(FADE+4500,now); key(FADE+4900,v[2]); key(FADE+5000,v[2])
			d.dst,d.timer,d.loop=dst,flow,FADE
			d.draw=function() return gauge()==n-1 end
		end
		shut(x+6,y+6,258,16)
		part('opt-gauge',x,y)
		local d=word('opt-poor',x+310,y+14,{r=255,g=120,b=110})
		local f,dst=d.dst[1],{}
		local function key(time,a) dst[#dst+1]={time=time,x=f.x,y=f.y,w=f.w,h=f.h,r=f.r,g=f.g,b=f.b,a=a} end
		key(0,0); key(FADE,0)
		for i=1,4 do key(FADE+900*i,0); key(FADE+900*i+20,255); key(FADE+900*i+260,255); key(FADE+900*i+420,0) end
		key(FADE+5000,0)
		d.dst,d.timer,d.loop=dst,flow,FADE
		text('見逃したときの減り方',MB,17,0,x+6,y+32,300,{r=170,g=190,b=160},0)
	end
	local X,Y,W=408,40,1488
	local first,names=latest(1),{}
	local lettered={}
	for _,w in ipairs(WATCH) do if type(w[3])=='table' then for _,o in ipairs(w[3]) do if not lettered[o[1]] then
		lettered[o[1]]=true; names[#names+1]={o[1],function() return first()==o[1] end}
	end end end end
	frame(24,Y,372,'opt-h-target'); frame(X,Y,W,'opt-h-game'); bottom('START')
	top(X,W,'白鍵盤と黒鍵盤でゲームオプションを設定します',function(x,y) notes(x,y); meter(x+334,394) end,latest(0),first,{latest(2),latest(3)},names,function() return not lettered[first()] end)
	put(image('opt-graph'),24+186-68,Y+50,136,360); part('opt-graph-frame',24+186-77,Y+41)
	text('表示したいスコアグラフを選択',MB,19,1,24+186,Y+429,330,nil,0)
	hair(24+186,Y+459,332)
	local TARGETS={'NO TARGET','RANK A','RANK AA-','RANK AA','RANK AAA-','RANK AAA','RANK MAX-','MAX','NEXT RANK','IR TOP','IR NEXT','RIVAL TOP','RIVAL NEXT'}
	for i=0,9 do
		local y=Y+478+i*42
		if i~=5 then part('opt-row-268',24+52,y) end
	end
	put(image('opt-on-310'),38-30,Y+478+5*42-2-30,370,96)
	local listed=once(function() return math.max(0,tonumber(state.number(20771)) or 0) end)
	local total=once(function() return math.max(#TARGETS,listed()) end)
	local current=once(function() return listed()>0 and tonumber(state.number(20770)) or target() end)
	local function shown(i) return (current()+i-5)%total() end
	for i=0,9 do
		local y=Y+478+i*42+16
		for n,name in ipairs(TARGETS) do
			local p=parts['opt-t-'..name]
			local k=i==5 and 1.12 or 1
			put(image('opt-t-'..name),(i==5 and 58 or 88)-4,y-p[4]*k/2,math.floor(p[3]*k+.5),math.floor(p[4]*k+.5),{r=i==5 and 255 or 196,g=i==5 and 255 or 226,b=i==5 and 255 or 176,
				draw=function() return shown(i)==n-1 end})
		end
		local on=i==5
		local size=on and 27 or 23
		text(on and 3 or i<5 and 205+i or 204+i,MB,size,0,on and 58 or 88,y-size/2,on and 262 or 226,
			{r=on and 255 or 196,g=on and 255 or 226,b=on and 255 or 176,draw=function() return shown(i)>=#TARGETS end})
	end
	part('opt-disc',24+372-62,Y+478+5*42+16-48)
	local x,gap,lifted=X+16,14,{}
	local function box(w,color,titles,list,value,keys)
		card(x,470,w,color,titles)
		for i,o in ipairs(list) do
			local two=#list>6
			local iw=two and 178 or 186
			lifted[#lifted+1]=item(x+8+(two and math.floor((i-1)/6)*182 or 0),544+(two and (i-1)%6 or i-1)*40,iw,'opt-w-'..o[1],function() return value()==i-1 end)
		end
		pad(x+w/2,802,keys)
		x=x+w+gap
	end
	box(376,{226,44,60},{'譜面の配置'},RANDOMS,arrange,{1,2})
	box(202,{214,216,224},{'グルーヴゲージ','減り幅'},GAUGES,gauge,{3})
	do
		card(x,470,202,{112,176,226},{'スキンプロファイル'})
		for i=1,6 do
			local y,there=544+(i-1)*40,function() return count()>=i end
			part('opt-off-186',x+8,y,{draw=there})
			part('opt-on-186',x+8-30,y-30,{draw=function() return there() and profile()==i-1 end})
			local with=groups(20750+i)
			text(20760+i,MB,19,1,x+101,y+8,168,{draw=function() return there() and with()==0 end},0)
			local function many() return (has(with(),1) and 1 or 0)+(has(with(),2) and 1 or 0)+(has(with(),4) and 1 or 0) end
			for k=1,3 do text(20760+i,MB,19,0,x+27,y+8,144-20*k,{draw=function() return there() and many()==k end},0) end
			for n,g in ipairs(GROUPS) do
				for k=0,3-n do
					text(g[3],MB,16,1,x+164-20*k,y+10,21,{draw=function()
						local after=0
						for j=n+1,3 do if has(with(),GROUPS[j][1]) then after=after+1 end end
						return there() and has(with(),g[1]) and after==k
					end,r=g[4][1],g=g[4][2],b=g[4][3]},0)
				end
			end
		end
		for i,v in ipairs({'BMZの設定の','「スキン」で','保存できます'}) do
			text(v,MB,17,1,x+101,560+26*i,180,{draw=function() return count()==0 end,r=190,g=190,b=196},0)
		end
		pad(x+101,802,{4})
		x=x+202+gap
	end
	box(202,{214,170,96},{'ハイスピードの基準'},FIXES,hsfix,{5})
	box(202,{240,140,146},{'DP オプション'},DOUBLES,double,{6})
	box(202,{126,130,144},{'プレイモード'},MODES,mode,{7})
	for _,f in ipairs(lifted) do f() end
	timer=clock(22,32); flow=flowing(22,32)
	require('lua.bmz_select_detail').add({state=state,once=once,parts=parts,image=image,off=off,DROP=DROP,LANES=LANES,FADE=FADE,
		timer=timer,flow=flow,put=put,part=part,word=word,text=text,fill=fill,frame=frame,hair=hair,digits=t.digits,card=card,item=item,pad=pad,top=top,bottom=bottom,fall=fall,shut=shut})
end
return M
