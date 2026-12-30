local state=require('lua.bmz_state')
local battle={}
local ROWS=13
local PITCH=71
local TOP=150
local SCALE=414/524
local SLIDE_US=250000
local LO,HI=-14,27
function battle.new_model()
	return require('lua.bmz_battle_model').new(ROWS,LO,HI,SLIDE_US)
end
function battle.add(skin,clock,side,model)
	if not skin_config or skin_config.option['Score Graph']~=902 then return end
	local function number(id)
		local n=state.number(id)
		return type(n)=='number' and n>=0 and n<2147483647 and n or 0
	end
	local rows,me,RIVALS,update=model.rows,model.me,model.rivals,model.update
	local x=require('lua.bmz_layout').get(side,true,skin_config.option).graph
	local left=x+2
	table.insert(skin.source,{id='battle-rank-art',path='images/graph/battle-rank.png'})
	table.insert(skin.image,{id='battle-rank-frame',src='battle-rank-art',x=0,y=0,w=524,h=90})
	table.insert(skin.image,{id='battle-rank-flash',src='battle-rank-art',x=0,y=96,w=554,h=176})
	table.insert(skin.image,{id='battle-rank-bartext',src='battle-rank-art',x=0,y=352,w=410,h=16})
	local span=(HI-LO)*100
	local function place(row,id,px,py,w,h,extra)
		local function y(slot) return 1080-TOP-slot*PITCH-90*SCALE+py*SCALE end
		local function frame(time,slot)
			return {time=time,x=left+px*SCALE,y=y(slot),w=w*SCALE,h=h*SCALE,
				a=extra and extra.a or 255,clip_x=x,clip_y=0,clip_w=418,clip_h=1080-TOP+3}
		end
		table.insert(skin.destination,{id=id,loop=span,blend=extra and extra.blend or nil,
			draw=extra and extra.draw,timer=row.timer,
			dst={frame(0,LO),frame(span,HI)}})
	end
	for i=1,RIVALS+1 do
		local row=rows[i]
		local function data() model.tick() return row.data end
		row.timer=function()
			model.tick()
			return row.used and state.time()-math.floor((row.pos-LO)*100000) or state.timer_off_value
		end
		local function rate() local d,notes=data(),number(106) return notes>0 and (d.pace or 0)/(2*notes) or 0 end
		local id=function(part) return 'battle-rank-'..part..i end
		place(row,'battle-rank-frame',0,0,524,90)
		table.insert(skin.value,{id=id('rank'),src='battle-rank-art',x=0,y=372,w=209,h=17,divx=11,
			digit=4,space=-1,value=function() return data().rank or 0 end})
		place(row,id('rank'),17,52,19,17,{draw=function() return (data().rank or 0)<10000 end})
		table.insert(skin.value,{id=id('rank5-'),src='battle-rank-art',x=0,y=372,w=209,h=17,divx=11,
			digit=5,space=-1,value=function() return data().rank or 0 end})
		place(row,id('rank5-'),17,52,15.5,17,{draw=function() return (data().rank or 0)>=10000 end})
		table.insert(skin.value,{id=id('ex'),src='battle-rank-art',x=0,y=392,w=275,h=17,divx=11,
			digit=4,space=1,value=function() return data().pace or 0 end})
		place(row,id('ex'),262,50,25,17)
		table.insert(skin.text,{id=id('name'),font=1,size=22,align=0,overflow=1,
			outlineColor='000000ff',outlineWidth=1,value=function() return data().name or '' end})
		place(row,id('name'),100,50,156,20)
		if row~=me then
			table.insert(skin.value,{id=id('diff'),src='battle-rank-art',x=0,y=412,w=192,h=28,divx=12,divy=2,
				digit=5,value=function() return data().diff or 0 end})
			place(row,id('diff'),374,52,16,14,{draw=function() return (data().diff or 0)~=0 end})
		end
		for tier,range in ipairs({{0.8888,2},{0.7777,0.8888},{0.6666,0.7777},{0,0.6666}}) do
			table.insert(skin.graph,{id=id('bar'..tier..'-'),src='battle-rank-art',
				x=0,y=280+(tier-1)*16,w=410,h=16,angle=0,value=rate})
			place(row,id('bar'..tier..'-'),33,17,410,16,{blend=2,a=204,
				draw=function() local r=rate() return r>=range[1] and r<range[2] end})
		end
		place(row,'battle-rank-bartext',33,17,410,16)
		if row==me then place(row,'battle-rank-flash',-15,-71,554,176) end
	end
	table.insert(skin.text,{id='battle-rank-message',font=1,size=21,align=1,overflow=1,
		outlineColor='000000ff',outlineWidth=1,
		value=function() update() local message=model.status() return message end})
	table.insert(skin.destination,{id='battle-rank-message',
		dst={{x=x+209,y=1080-TOP-2*PITCH+1.5,w=390,h=16}}})
	table.insert(skin.text,{id='battle-rank-badge',font=1,size=17,align=2,overflow=1,
		outlineColor='000000ff',outlineWidth=1,
		value=function() update() local _,badge=model.status() return badge end})
	table.insert(skin.destination,{id='battle-rank-badge',
		dst={{x=x+410,y=1080-TOP+4,w=200,h=13}}})
end
return battle
