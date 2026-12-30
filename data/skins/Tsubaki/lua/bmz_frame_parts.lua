local asset=require('lua.bmz_asset')
local entrance=require('lua.data.entrance')
local M={}
local places={
 ['1p']={['gauge-label']={x=50,y=191},['gauge-percent']={x=481,y=189},['main-score-label']={x=151,y=122},['main-hispeed-label']={x=380,y=122},['gauge-frame']={x=-2,y=129},['main-score-frame']={x=125,y=70},['main-hispeed-frame']={x=354,y=68}},
 ['2p']={['gauge-label']={x=1754,y=191},['gauge-percent']={x=1524,y=189},['main-score-label']={x=1719,y=122},['main-hispeed-label']={x=1469,y=122},['gauge-frame']={x=1402,y=129},['main-score-frame']={x=1609,y=70},['main-hispeed-frame']={x=1406,y=68}},
}
local STEPS=8
local function arrive(p,group,side)
 local from,to=entrance[group][1],entrance[group][2]
 local outer=(side=='2p' and 1 or -1)*entrance.slide
 local alpha=p.a or 255
 local points={}
 local function add(time,u)
  points[#points+1]={time=time,x=p.x+outer*(1-u)^3,y=p.y,w=p.w,h=p.h,a=math.floor(alpha*math.min(1,u*1.6)+.5)}
 end
 if from>0 then add(0,0) end
 for i=0,STEPS do add(math.floor(from+(to-from)*i/STEPS+.5),i/STEPS) end
 add(2983,1)
 return points
end
local sizes={['gauge-frame']={520,110},['main-score-frame']={186,68},['main-hispeed-frame']={160,72},['gauge-label']={116,12},['gauge-percent']={12,12},['main-score-label']={50,12},['main-hispeed-label']={71,12}}
local shifts={
 gauge={x=9,y=0},score={x=110,y=-10},hispeed={x=154,y=-10},
}
local function group_of(id)
 if id:sub(1,6)=='gauge-' then return 'gauge' end
 if id:sub(1,10)=='main-score' then return 'score' end
 if id:sub(1,12)=='main-hispeed' or id=='hispeed-dot' then return 'hispeed' end
 return nil
end
local function shift_for(id,side)
 local g=group_of(id)
 if not g then return 0,0 end
 local sh=shifts[g]
 return (side=='2p' and sh.x or -sh.x),sh.y
end
function M.add(skin,clock,side)
 for _,id in ipairs({'gauge-frame','main-score-frame','main-hispeed-frame','gauge-label','gauge-percent','main-score-label','main-hispeed-label'}) do
  local src=id..(sizes[id] and id:match('frame$') and side=='2p' and '-2p' or '')
  table.insert(skin.source,{id=src,path=asset.path(src..'.png')})
  table.insert(skin.image,{id=id,src=src,x=0,y=0,w=sizes[id][1],h=sizes[id][2]})
  local dx,dy=shift_for(id,side)
  local p=places[side][id]
  local dst=arrive({x=p.x+dx,y=p.y+dy,w=sizes[id][1],h=sizes[id][2]},group_of(id),side)
  table.insert(skin.destination,{id=id,timer=clock.timer,loop=2983,dst=dst})
 end
end
local function window_of(id)
 if type(id)~='string' then return nil end
 if id:sub(1,12)=='gauge-digit-' then return 'gauge' end
 if id=='main-score' then return 'score' end
 if (id:sub(1,13)=='main-hispeed-' and id~='main-hispeed-frame' and id~='main-hispeed-label') or id=='hispeed-dot' then return 'hispeed' end
 if id:sub(1,6)=='gauge-' and id~='gauge-frame' and id~='gauge-label' and id~='gauge-percent' then return 'gauge' end
 return nil
end
function M.sync(skin,clock,side)
 for _,d in ipairs(skin.destination) do
  if d.dst and (d.id:match('^gauge%-edge') or d.id=='gauge-special-pulse') then
   local dx=shift_for(d.id,side)
   for _,pt in ipairs(d.dst) do if pt.x then pt.x=pt.x+dx end end
  end
  if d.id=='turn' and d.dst then
   local dx=side=='2p' and 4 or 0
   for _,pt in ipairs(d.dst) do if pt.x then pt.x=pt.x+dx end end
  end
  local win=window_of(d.id)
  if win and d.dst and #d.dst>0 and not d.id:match('^gauge%-edge') and d.id~='gauge-special-pulse' then
   local last=d.dst[#d.dst]
   local dx,dy=shift_for(d.id,side)
   if d.id:sub(1,12)=='gauge-digit-' then dx=dx+(side=='2p' and 10 or -10) end
   d.timer=d.timer or clock.timer
   d.loop=2983
   d.dst=arrive({x=last.x+dx,y=last.y+dy,w=last.w,h=last.h,a=last.a},win,side)
  end
 end
end
return M
