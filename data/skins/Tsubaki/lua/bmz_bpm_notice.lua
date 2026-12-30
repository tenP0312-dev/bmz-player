local asset=require('lua.bmz_asset')
local state=require('lua.bmz_state')
local M={}
local CELL,H,GAP=22,20,6
local DIGITS=4
M.properties={
	{name='BPM Change Notice',item={{name='Off',op=11660},{name='TYPE A',op=11661},{name='TYPE B',op=11662},{name='TYPE C',op=11663},{name='TYPE D',op=11664}},def='Off'},
	{name='BPM Change Notice Time',item={{name='1 Second',op=11670},{name='1.5 Seconds',op=11671},{name='2 Seconds',op=11672},{name='3 Seconds',op=11673}},def='2 Seconds'},
}
local function occupied(place)
	local opt=skin_config.option
	local rows={}
	local function add(top,bottom) rows[#rows+1]={top,bottom} end
	local ghost=({[1]=490,[2]=568,[3]=700})
	local detail=({[1]=496,[2]=536,[3]=668})
	local at=math.max(1,math.min(3,(opt['Ghost Position'] or 987)-986))
	if (at==1)==(place==1) then
		local y=ghost[at]
		if (opt.Ghost or 976)~=976 then add(y+7,y+27) end
		if (opt['Ghost 2'] or 11603)~=11601 then add(y-15,y-1) end
		if (opt['Ghost 3'] or 11614)~=11611 then add(y-37,y-23) end
	end
	at=math.max(1,math.min(3,(opt['Judge Detail Position'] or 990)-989))
	if (at==1)==(place==1) and (opt['Judge Detail'] or 910)~=910 then add(detail[at],detail[at]+22) end
	return rows
end
function M.add(skin,clock,side,center)
	local kind=(skin_config.option['BPM Change Notice'] or 11660)-11660
	if kind<1 or kind>4 then return end
	skin.bmzBpmChangePreview={leadMs=({[11670]=1000,[11671]=1500,[11673]=3000})[skin_config.option['BPM Change Notice Time']] or 2000}
	local top=({486,626,568,700})[kind]
	if kind~=2 then
		local rows,moved=occupied(kind==1 and 1 or 2),true
		while moved do
			moved=false
			for _,r in ipairs(rows) do
				if top<r[2]+4 and r[1]<top+H+4 then top=r[1]-4-H;moved=true end
			end
		end
	end
	if kind>=3 then
		local half=CELL/2+GAP+3*CELL
		center=side=='1p' and 546+half or 1374-half
	end
	local y=1080-top-H
	local function visible(up)
		return state.option(19064) and state.option(up and 19065 or 19066) and clock.visible_after(50/60)() and not clock.ending()
	end
	table.insert(skin.source,{id='bpm-notice-digits',path=asset.path('bpm-notice-digits.png')})
	local function put(id,x,draw)
		table.insert(skin.destination,{id=id,offsets={3,33},draw=draw,dst={{x=x,y=y,w=CELL,h=H}}})
	end
	for row,up in ipairs({true,false}) do
		local sy=(row-1)*H
		local minus='bpm-notice-minus-'..row
		table.insert(skin.image,{id=minus,src='bpm-notice-digits',x=10*CELL,y=sy,w=CELL,h=H})
		local arrow='bpm-notice-arrow-'..row
		table.insert(skin.image,{id=arrow,src='bpm-notice-digits',x=11*CELL,y=sy,w=CELL,h=H})
		put(arrow,center-CELL/2,function() return visible(up) end)
		local left,right='bpm-notice-from-'..row,'bpm-notice-to-'..row
		table.insert(skin.value,{id=left,src='bpm-notice-digits',x=0,y=sy,w=10*CELL,h=H,divx=10,digit=DIGITS,align=0,ref=19062})
		table.insert(skin.value,{id=right,src='bpm-notice-digits',x=0,y=sy,w=10*CELL,h=H,divx=10,digit=DIGITS,align=1,ref=19061})
		local from,to=center-CELL/2-GAP,center+CELL/2+GAP
		put(left,from-DIGITS*CELL,function() return visible(up) end)
		put(right,to,function() return visible(up) and state.number(19061)>=0 end)
		put(right,to+CELL,function() return visible(up) and state.number(19061)<0 end)
		put(minus,to,function() return visible(up) and state.number(19061)<0 end)
		for n=1,DIGITS do
			put(minus,from-(n+1)*CELL,function()
				local v=-state.number(19062)
				return visible(up) and v>=10^(n-1) and v<10^n
			end)
		end
	end
end
return M
