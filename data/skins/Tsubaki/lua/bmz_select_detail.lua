local M={}
local MB=2
local A,B,C,D,E='判定・ゴースト','レーン・ハイスピ','グラフ・順位','ゲージ・LN','BGA・予告'
local ONOFF={'OFF','ON'}
local GHOST={'判定の近くに、選んだ相手との','スコアの差を出します'}
local LIST={
	{'skin:Ghost',A,'ゴースト1',GHOST},
	{'skin:Ghost 2',A,'ゴースト2',GHOST},
	{'skin:Ghost 3',A,'ゴースト3',GHOST},
	{'skin:Ghost Position',A,'ゴーストの位置',{'Aはレーンの中、BとCは','レーンの横に出します'}},
	{'skin:Ghost Color',A,'ゴーストの色',{'負けているときの数字を','赤くするかを選びます'}},
	{'skin:Judge Detail',A,'判定のずれ',{'早い・遅い、または','ずれた時間を出します'}},
	{'skin:Judge Detail Position',A,'判定のずれの位置',{'Aはレーンの中、BとCは','レーンの横に出します'}},
	{'skin:Judge Count',A,'判定数',{'PGREATからPOORまでの','数を出します'}},
	{'skin:LN Press Judge',A,'LNを押したときの判定',{'ロングノーツを押した瞬間の','判定を出します'}},
	{'play:visual-offset',A,'判定タイミング',{'FASTが多いときは減らし、','SLOWが多いときは増やします'}},
	{'play:judge-auto',A,'タイミング自動調整',{'プレイの結果に合わせて','判定タイミングを直します'},ONOFF},
	{'play:fast-slow-scope',A,'FAST/SLOWを出す範囲',{'自動か、ずれの大きさで','決めるかを選びます'},{'自動','ずれの大きさで決める'}},
	{'play:fast-slow-threshold',A,'FAST/SLOWを出すずれ',{'「出す範囲」を、ずれの大きさで','決めるにしたときに使います'}},
	{'play:lane-cover',B,'レーンカバー',{'使うカバーの組み合わせです','それぞれの量は次の項目で決めます'},{'なし','SUD+','HID+','SUD+ と HID+','LIFT','LIFT と SUD+','LIFT と HID+','すべて'}},
	{'play:sudden',B,'SUD+の量',{'レーンの上をかくす量です'}},
	{'play:lift',B,'LIFTの量',{'判定ラインを持ち上げる量です'}},
	{'play:hidden',B,'HID+の量',{'レーンの下をかくす量です'}},
	{'play:hs-config',B,'ハイスピの種類',{'ハイスピの決め方です','FLOATING は緑数字に合わせます'}},
	{'play:green-number',B,'緑数字',{'ノーツが見えている長さです','小さいほど速くなります'}},
	{'play:hs-auto',B,'ハイスピ自動調整',{'途中で速さが変わっても、','緑数字に合うように直します'},ONOFF},
	{'play:constant',B,'CONSTANT',{'ノーツが見えてから判定までの','時間を一定にします'},ONOFF},
	{'skin:Score Graph',C,'スコアグラフ',{'レーンの横に出すグラフです'}},
	{'skin:Graph Position',C,'グラフの位置',{'画面の外側か、レーンの横に','置きます'}},
	{'skin:Graph Comparison',C,'グラフの比較対象',{'右の棒に出す相手です'}},
	{'skin:Battle Royale Rank',C,'順位の表示',{'バトルロイヤルのときに、','いまの順位を出します'}},
	{'skin:Battle Royale Update',C,'順位の入れ替え',{'順位を並べ直す間隔です'}},
	{'play:gas-mode',D,'ゲージ自動切り替え',{'ゲージが足りなくなったときの','続け方です'},{'使わない','0%でも最後まで続ける','HARDからNORMALへ','いちばん良いクリアを残す','選んだゲージから下へ'}},
	{'play:gas-bottom',D,'切り替えの下限',{'自動切り替えで、ここまで','下がります'}},
	{'play:ln-mode',D,'LNの種類',{'LN・CN・HCNの','どれで遊ぶかを決めます'}},
	{'play:end-at-last-note',D,'最後のノーツで終了',{'最後のノーツが終わったら、','余韻を待たずにリザルトへ進みます'},ONOFF},
	{'play:replay-auto-save',D,'リプレイの自動保存',{'条件に合ったリプレイを','自動で残します'},ONOFF},
	{'play:bga',E,'BGA',{'AUTO は、自動演奏と','リプレイのときだけ出します'},{'出す','AUTO','出さない'}},
	{'play:bga-expand',E,'BGAの拡大',{'枠に対する広げ方です'},{'形を保って広げる','枠いっぱいに広げる','広げない'}},
	{'skin:Hand Camera',E,'手元カメラ',{'BGAの場所に、手元の映像を','出します'}},
	{'skin:Hand Camera Aspect',E,'手元カメラの比率',{'手元の映像の入れ方です'}},
	{'skin:BPM Change Notice',E,'BPM変化の予告',{'速さが変わる前に知らせます'}},
	{'skin:BPM Change Notice Time',E,'予告の時間',{'何秒前に知らせるかです'}},
}
M.ITEMS={}
for i,v in ipairs(LIST) do M.ITEMS[i]=v[1] end
local AT={}
for i,v in ipairs(LIST) do AT[v[1]]=i-1 end
function M.add(o)
	local state,once,parts,image,DROP=o.state,o.once,o.parts,o.image,o.DROP
	local text,fill,part=o.text,o.fill,o.part
	local N=#LIST
	local function number(id) return tonumber(state.number(id)) or 0 end
	local cursor=once(function() return math.max(0,math.min(N-1,number(20780))) end)
	local choice=once(function() return number(20782) end)
	local choices=once(function() return number(20783) end)
	local editable=once(function() return number(20784)>0 end)
	local function now() return LIST[cursor()+1] end
	local function row(key) local id=20800+AT[key]; return once(function() return number(id) end) end
	local function value_name(i)
		local names=LIST[i+1][5]
		return names and names[number(20800+i)+1] or state.text(20800+i) or ''
	end
	fill(-200,-100,2320,1280,0,0,0,222)
	local LW,X,W=640,688,1208
	o.frame(24,40,LW,'opt-h-detail'); o.frame(X,40,W,'opt-h-about')
	for i,name in ipairs({A,B,C,D,E}) do
		local x=48+(i-1)*118
		local here=function() return now()[2]==name end
		part('opt-tab',x,78)
		part('opt-tab-on',x,78,{draw=here})
		text(name,MB,14,1,x+57,84,108,{r=255,g=255,b=255,draw=here},0)
		text(name,MB,14,1,x+57,84,108,{r=150,g=190,b=130,draw=function() return not here() end},0)
	end
	o.hair(24+LW/2,113,592)
	local ROWS,MID,STEP=17,8,46
	for s=0,ROWS-1 do
		local y=126+s*STEP
		if s~=MID then part('opt-row-584',52,y) end
	end
	local my=126+MID*STEP
	o.put(image('opt-on-556'),44-30,my-30,616,96)
	for s=0,ROWS-1 do
		local on=s==MID
		local y=126+s*STEP
		local at=once(function() return (cursor()+s-MID)%N end)
		if not on then fill(52,y-6,584,2,132,226,70,200).draw=function() return LIST[at()+1][2]~=LIST[(at()-1)%N+1][2] end end
		local size=on and 24 or 21
		local c=on and {r=255,g=255,b=255} or {r=196,g=226,b=176}
		text(function() return LIST[at()+1][3] end,MB,size,0,66,y+18-size/2,300,c,0)
		text(function() return value_name(at()) end,MB,on and 20 or 18,2,math.abs(s-MID)<2 and 574 or 622,y+18-(on and 10 or 9),on and 214 or 240,on and {r=255,g=236,b=150} or {r=176,g=178,b=186},0)
	end
	part('opt-disc',24+LW-62,my+18-48)
	local function group(name) return function() return now()[2]==name end end
	local judging,laning,graphing=once(group(A)),once(group(B)),once(group(C))
	local cover,sudden,lift,hidden=row('play:lane-cover'),row('play:sudden'),row('play:lift'),row('play:hidden')
	local row_graph=row('skin:Score Graph')
	local function has(bit) return math.floor(cover()/bit)%2==1 end
	local shown=once(function() local t=o.flow(); return t~=o.off and state.time()-t>=o.FADE*1000 end)
	local function sample(x,y)
		local whole=DROP+60
		for i,l in ipairs({1,5,3,0,7,2,6,4,1,3,5}) do
			local v=o.LANES[l]
			o.fall(image('opt-note-'..v[3]),x+v[1],y,v[2]-1,8,(1-i/11)*whole%whole,whole,2100,0,{draw=function() return not graphing() end})
		end
		local function slide(amount,on,top,r,g,b)
			local d=fill(x,y,258,DROP,r,g,b,255)
			local f=d.dst[1]
			local function at(time,h) return {time=time,x=f.x,w=258,h=h,y=top and f.y+DROP-h or f.y,r=r,g=g,b=b,a=255} end
			d.dst,d.loop={at(0,0),at(1000,DROP)},1000
			d.timer=function() return state.time()-math.max(0,math.min(1000,amount()))*1000 end
			d.draw=function() return shown() and laning() and on() end
		end
		local function raised() return has(4) and lift() or 0 end
		slide(function() return raised()+hidden() end,function() return has(2) end,false,44,26,34)
		slide(raised,function() return has(4) end,false,96,98,106)
		slide(sudden,function() return has(1) end,true,122,18,34)
		local function judge(name,cx,cy,draw) o.word('opt-'..name,cx,cy,{draw=function() return judging() and (not draw or draw()) end}) end
		local cx=x+129
		judge('judge',cx,y+145)
		local detail,count,color=row('skin:Judge Detail'),row('skin:Judge Count'),row('skin:Ghost Color')
		judge('s-early',cx,y+110,function() return detail()==1 end)
		judge('s-ms',cx,y+110,function() return detail()==2 end)
		for i,v in ipairs({{'skin:Ghost','up'},{'skin:Ghost 2','down'},{'skin:Ghost 3','far'}}) do
			local ghost,gx=row(v[1]),cx+(i-2)*78
			local function on() return ghost()>0 end
			judge('s-'..v[2],gx,y+184,function() return on() and (i==1 or color()~=0) end)
			if i>1 then judge('s-'..v[2]..'-red',gx,y+184,function() return on() and color()==0 end) end
		end
		for i=1,5 do judge('s-c'..i,x+228,y+8+i*17,function() return count()==1 end) end
		o.put(image('opt-graph'),x+81,y,96,DROP,{draw=function() return graphing() and row_graph()>0 end})
		o.shut(x,y,258,DROP)
	end
	local function line(i) return function() return now()[4][i] or '' end end
	o.top(X,W,'皿で項目を選び、黒鍵盤で上、白鍵盤で下へ動かします。離すと保存します',sample,function() return now()[2] end,function() return now()[3] end,
		{line(1),line(2),function() return now()[1]:sub(1,5)=='skin:' and 'スキンの設定です' or '本体の設定です' end})
	local cy=470
	o.card(X+16,cy,W-32,{226,44,60},{function() return now()[3] end})
	local right=X+W-46
	o.digits('num-small',2,'r',right,cy+33,function() return N end,nil,{put=o.put})
	part('slash',right-24-parts.slash[3]-4,cy+33+math.floor((22-parts.slash[4])/2))
	o.digits('num-small',2,'r',right-24-parts.slash[3]-8,cy+33,function() return cursor()+1 end,nil,{put=o.put})
	local PER,lifted=6,{}
	for i=0,11 do
		local x,y=X+40+math.floor(i/PER)*456,cy+88+i%PER*54
		local there=function() return editable() and i<choices() and choices()<=12 end
		part('opt-off-436',x,y,{draw=there})
		local id=20870+i
		local name=function() local names=now()[5]; return names and names[i+1] or state.text(id) or '' end
		lifted[#lifted+1]=function()
			part('opt-on-436',x-30,y-30,{draw=function() return there() and choice()==i end})
			text(name,MB,20,1,x+218,y+7,420,{draw=there},0)
		end
	end
	for _,f in ipairs(lifted) do f() end
	local function numeric() return editable() and choices()==0 end
	local shape=once(function()
		if not numeric() then return false end
		local v=value_name(cursor()); local sign,digit,unit=v:match('^([-+]?)(%d+)%s*(%a*)$')
		if not digit or #digit>4 or sign=='+' or (unit~='' and unit~='ms') then return {text=v} end
		return {value=tonumber(digit),count=#digit,minus=sign=='-',ms=unit=='ms'}
	end)
	local mx,my=X+486,cy+178
	o.digits('opt-num',4,'m',mx,my,function() local s=shape(); return s and s.value end,{draw=function() local s=shape(); return s and s.value~=nil end},{put=o.put})
	for n=1,4 do
		local half=n*42
		part('opt-minus',mx-half-parts['opt-minus'][3]-6,my,{draw=function() local s=shape(); return s and s.count==n and s.minus end})
		part('opt-ms',mx+half+8,my,{draw=function() local s=shape(); return s and s.count==n and s.ms end})
	end
	text(function() local s=shape(); return s and s.text or '' end,MB,84,1,mx,cy+176,800,{draw=function() local s=shape(); return s and s.text~=nil end},2)
	text('押し続けると続けて変わり、途中から速くなります',MB,20,1,X+486,cy+308,800,{draw=numeric,r=170,g=190,b=160},0)
	text('今のプレイスキンにはない設定です',MB,26,1,X+486,cy+220,800,{draw=function() return not editable() end,r=190,g=190,b=196},0)
	local px=X+W-140
	o.pad(px,cy+160,{1,2,3,4,5,6,7})
	text('黒鍵盤：上',MB,20,1,px,cy+100,180,nil,0)
	text('白鍵盤：下',MB,20,1,px,cy+306,180,nil,0)
	text(function() return choices()==0 and '数値は黒で増えます' or '' end,MB,16,1,px,cy+346,190,{r=170,g=190,b=160},0)
	o.bottom('SELECT')
end
return M
