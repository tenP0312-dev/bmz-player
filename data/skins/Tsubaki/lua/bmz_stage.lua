local state=require('lua.bmz_state')
local asset=require('lua.bmz_asset')
local stage={}
local parts=require('lua.data.stage_parts')
local COUNT,WIDTH=199,320
local FINAL,EXTRA=COUNT,COUNT+1
local fixed={[981]=0,[982]=1,[983]=2,[984]=3,[985]=FINAL,[986]=EXTRA}
local function number(id)
	local n=tonumber(state.number(id)) or 0
	return n>=0 and n<2147483647 and math.floor(n) or 0
end
local function baseline(read)
	local now=os.date('*t')
	local date=now.year..''..now.month..now.day
	read=read or function(path)
		local f=io.open(path,'r'); if not f then return nil end
		local d,b=f:read('*l'),tonumber(f:read('*l')); f:close(); return d,b
	end
	for _,path in ipairs({}) do
		local d,b=read(path)
		if d==date and b and b>=0 then return math.floor(b) end
	end
end
function stage.index(read,counted)
	local mode=skin_config and skin_config.option and skin_config.option['Stage Display'] or 980
	if fixed[mode] then return function() return fixed[mode] end end
	local base=baseline(read)
	return function()
		if state.option(289) then return FINAL end
		for i=0,3 do if state.option(280+i) then return i end end
		local played=number(1930)
		if played==0 and base then played=number(30)-base end
		if counted then played=played-counted() end
		return math.max(0,math.min(played,COUNT-1))
	end
end
function stage.place(id,points)
	local slot,layout=id:match('%-(%a+)%-(%d+)$')
	if not slot or slot=='word' then return points end
	local at=parts.layouts[tonumber(layout)]
	local left=at[#at-({tail=0,ones=1,tens=2,hundreds=3})[slot]]
	local out={}
	for i,p in ipairs(points) do
		local q={}
		for k,v in pairs(p) do q[k]=v end
		local scale=p.w/WIDTH
		q.x,q.w=p.x+left*scale,(slot=='tail' and parts.tail or parts.digit)*scale
		out[i]=q
	end
	return out
end
function stage.add(skin,id,put,counted)
	table.insert(skin.source,{id='stage-parts',path=asset.path('stage-parts.png')})
	skin.imageset=skin.imageset or {}
	local index=state.once(stage.index(nil,counted))
	local digits,tails,words={},{},{}
	local function image(list,name,x,y,w)
		list[#list+1]=id..'-'..name
		table.insert(skin.image,{id=list[#list],src='stage-parts',x=x,y=y,w=w,h=30})
	end
	for i=0,9 do image(digits,'digit'..i,i*parts.digit,0,parts.digit) end
	for i=0,3 do image(tails,'end'..i,i%2*parts.tail,30+math.floor(i/2)*30,parts.tail) end
	image(words,'final',0,90,WIDTH);image(words,'extra',0,120,WIDTH)
	local function part(slot,layout,images,value,draw)
		local name=id..'-'..slot..'-'..layout
		table.insert(skin.imageset,{id=name,images=images,value=value})
		put(name,draw)
	end
	part('word',0,words,function() return index()-FINAL end,function() return index()>=FINAL end)
	local function place(unit) return function() return math.floor((index()+1)/unit)%10 end end
	local function ending()
		local n=index()+1
		local last=n%10
		return math.floor(n/10)%10~=1 and last>=1 and last<=3 and last-1 or 3
	end
	for layout,at in ipairs(parts.layouts) do
		local function draw() return parts.of[index()+1]==layout end
		part('tail',layout,tails,ending,draw)
		part('ones',layout,digits,place(1),draw)
		if #at>2 then part('tens',layout,digits,place(10),draw) end
		if #at>3 then part('hundreds',layout,digits,place(100),draw) end
	end
end
return stage
