local M={}
local SHOW={On='出す',Off='消す'}
local COMPARE={Off='なし',Target='ターゲット',['MY BEST']='自己ベスト',['Battle Royale NEXT']='バトルロイヤル：次の順位まで',['Battle Royale Current Rank']='バトルロイヤル：現在の順位'}
local STAGE={['Auto (Decide / course)']='自動'}
M.stage=STAGE
local GROUPS={
	{'BASIC','基本',{
		{'Play Side','プレイサイド'},
		{'Monitor Size','モニターサイズ',{['43 inch']='43インチ（標準）',['32 inch']='32インチ',['27 inch']='27インチ',['24.5 inch']='24.5インチ'}},
		{'Score Graph','スコアグラフ',{Off='なし',On='あり',['Battle Royale']='バトルロイヤル'}},
		{'Graph Position','グラフの位置',{Outer='外側',['Near Lane']='レーンの横'}},
		{'Graph Comparison','グラフの比較対象',COMPARE},
	}},
	{'LANE','レーン',{
		{'Note Length','ノーツの長さ'},
		{'Key Beam Length','キービームの長さ'},
		{'Bomb Size','ボムの大きさ'},
		{'Lane Divider Display','レーンの区切り線',SHOW},
		{'LN Press Judge','LNを押したときの判定',SHOW},
	}},
	{'JUDGE / GHOST','判定・ゴースト',{
		{'Judge Detail','判定のずれ',{Off='なし',['+-ms']='±ミリ秒'}},
		{'Judge Detail Position','判定のずれの位置'},
		{'Judge Count','判定数',{Off='なし',On='あり'}},
		{'Ghost','ゴースト1',COMPARE},
		{'Ghost 2','ゴースト2',COMPARE},
		{'Ghost 3','ゴースト3',COMPARE},
		{'Ghost Position','ゴーストの位置'},
		{'Ghost Color','ゴーストの色',{['Negative Red']='マイナスは赤',White='白'}},
	}},
	{'BATTLE ROYALE','バトルロイヤル',{
		{'Battle Royale Rank','順位の表示',{Off='なし',On='あり'}},
		{'Battle Royale Update','順位の入れ替え',{['2 Seconds']='2秒ごと',['Every Note']='1ノーツごと'}},
	}},
	{'BPM CHANGE','BPM変化の予告',{
		{'BPM Change Notice','予告の種類',{Off='なし',['TYPE A']='タイプA',['TYPE B']='タイプB',['TYPE C']='タイプC',['TYPE D']='タイプD'}},
		{'BPM Change Notice Time','予告を出す時間',{['1 Second']='1秒前',['1.5 Seconds']='1.5秒前',['2 Seconds']='2秒前',['3 Seconds']='3秒前'}},
	}},
	{'BGA / CAMERA','BGA・カメラ',{
		{'BGA Display','BGA',SHOW},
		{'Hand Camera','手元カメラ',{Off='なし',['BGA + Camera (Original)']='BGAとカメラ',['Camera Only (Original)']='カメラだけ'}},
		{'Hand Camera Aspect','手元カメラの比率',{Original='そのまま',['Fit (Override)']='全体を入れる',['Fill (Override)']='枠いっぱい'}},
	}},
	{'SONG START','曲の始まり',{
		{'Start Title','BGA枠の曲名',SHOW},
		{'Start Instructions','Tips',SHOW},
		{'Speed Panel','ハイスピのパネル',SHOW},
		{'Stage Display','STAGEの表示',STAGE},
	}},
	{'HIDE PARTS','パーツを消す',{
		{'Title Display','曲名',SHOW},
		{'Artist Display','アーティスト',SHOW},
		{'BPM Display','BPM',SHOW},
		{'Difficulty Display','難易度',SHOW},
		{'Stage Label Display','STAGE',SHOW},
		{'Gauge Display','ゲージ',SHOW},
		{'Score Display','スコア',SHOW},
		{'Hi-Speed Display','ハイスピ',SHOW},
		{'Progress Display','進行バー',SHOW},
		{'Ready Display','GET READY',SHOW},
		{'Turntable Display','皿',SHOW},
		{'Beat Flash Display','拍の光',SHOW},
		{'Judge Label Display','判定文字',SHOW},
		{'Combo Display','コンボ',SHOW},
		{'End Effect Display','閉店の演出',SHOW},
	}},
}
local REMOVED={['End Animation']=true}
local OFFSETS={
	{71,'判定文字・コンボ'},{73,'判定のずれ'},{72,'ゴースト'},{42,'判定数'},{41,'ボム'},{40,'キービーム'},{44,'レーンの背景の濃さ'},
	{65,'ゲージ'},{81,'ゲージの数字'},{66,'スコア'},{67,'ハイスピ'},{70,'皿'},{68,'進行バー'},
	{74,'スコアグラフ'},{82,'バトルロイヤルの順位'},{83,'BPM変化の予告'},
	{43,'BGA'},{79,'手元カメラ'},{80,'手元カメラの切り抜き'},
	{60,'曲名'},{61,'アーティスト'},{62,'BPM'},{63,'難易度'},{64,'STAGE'},
	{77,'Tips'},{78,'ハイスピのパネル'},{69,'GET READY'},{75,'フルコンボの演出'},
}
local HEADING=15100
local function ja(items)
	local t={}
	for k,v in pairs(items) do t[k]={ja=v} end
	return t
end
function M.label(labels,name,text,items) labels[name]={name={ja=text},items=items and ja(items) or nil} end
function M.arrange(header)
	local by,property,labels={},{},{}
	for _,p in ipairs(header.property) do by[p.name]=p end
	for i,g in ipairs(GROUPS) do
		local rows={}
		for _,x in ipairs(g[3]) do
			if by[x[1]] then
				rows[#rows+1]=by[x[1]]; by[x[1]]=nil
				M.label(labels,x[1],x[2],x[3])
			end
		end
		if #rows>0 then
			local name='――― '..g[1]..' ―――'
			property[#property+1]={name=name,item={{name='―',op=HEADING+i}}}
			M.label(labels,name,'――― '..g[2]..' ―――')
			for _,p in ipairs(rows) do property[#property+1]=p end
		end
	end
	for _,p in ipairs(header.property) do
		if by[p.name] and not REMOVED[p.name] then property[#property+1]=p end
	end
	header.property,header.propertyLabels=property,labels
	local ids,offset={},{}
	for _,o in ipairs(header.offset) do ids[o.id]=o end
	for _,x in ipairs(OFFSETS) do
		local o=ids[x[1]]
		if o then
			local copy={}
			for k,v in pairs(o) do copy[k]=v end
			copy.name=x[2]; ids[x[1]]=nil
			offset[#offset+1]=copy
		end
	end
	for _,o in ipairs(header.offset) do if ids[o.id] then offset[#offset+1]=o end end
	header.offset=offset
end
function M.offset(id,name)
	local all=skin_config.offset or {}
	for _,x in ipairs(OFFSETS) do if x[1]==id and all[x[2]] then return all[x[2]] end end
	return all[name] or {}
end
return M
