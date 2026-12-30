local M={}
M.properties={
 {name='Hand Camera',item={{name='Off',op=17000},{name='BGA + Camera (Original)',op=17001},{name='Camera Only (Original)',op=17002}}},
 {name='Hand Camera Aspect',item={{name='Original',op=17010},{name='Fit (Override)',op=17012},{name='Fill (Override)',op=17011}}}
}
M.offset={name='Hand Camera Offset',id=79,x=true,y=true,w=true,h=true,r=false,a=true}
M.crop_offset={name='Hand Camera Crop Offset',id=80,x=false,y=true,w=false,h=false,r=false,a=false}
local SPLIT=.6050000190734863
local STEP=.0024999999441206455
local CROP=.4000000059604645
local function copy(t)
 if type(t)~='table' then return t end
 local r={};for k,v in pairs(t)do r[k]=copy(v)end;return r
end
local function supported()
 if not luajava then return false end
 return pcall(luajava.bindClass,'bms.player.beatoraja.skin.SkinCamera')
end
local function trunc(x) return x<0 and math.ceil(x) or math.floor(x) end
local GAP=16
local function even(v) return 2*math.floor(v/2+.5) end
local function strip_height(h) return h-even(h*SPLIT)-GAP end
local function transform(points,kind)
 local result={};local rect={}
 for _,p in ipairs(points)do
  for _,k in ipairs({'x','y','w','h'})do if p[k]~=nil then rect[k]=p[k]end end
  assert(rect.x and rect.y and rect.w and rect.h,'Incomplete camera anchor')
  local x=trunc(rect.x+.5);local top=trunc(1080-rect.y-rect.h+.5)
  local w,h=trunc(rect.w),trunc(rect.h)
  local q=copy(p)
  if kind=='bga' then
   q.h=even(h*SPLIT)
   q.x=x;q.w=w
   q.y=1080-top-q.h
  elseif kind=='strip' then
   q.x=x;q.w=w;q.h=strip_height(h);q.y=1080-top-h
  else q.x=x;q.y=1080-top-h;q.w=w;q.h=h end
  result[#result+1]=q
 end
 return result
end
function M.split_bga(x,y,w,h)
 if (skin_config.option or {})['Hand Camera']~=17001 or not supported() then return end
 local p=transform({{x=x,y=y,w=w,h=h}},'bga')[1]
 return p.x,p.y,p.w,p.h
end
local function crop_for()
 local value=require('lua.bmz_settings').offset(80,'Hand Camera Crop Offset').y or 0
 if type(value)~='number' or value~=value or value==math.huge or value==-math.huge then value=0 end
 return math.max(0,math.min(1-CROP,.3+STEP*value)),CROP
end
function M.add(skin,clock,anchor,frame_ids,dp,anchors)
 local options=skin_config.option or {};local mode=options['Hand Camera']
 if (mode~=17001 and mode~=17002) or not supported() then return end
 local split=mode==17001
 local crop_y,crop_h=0,1
 if split and not dp then
  crop_y,crop_h=crop_for()
  local h=anchor.dst[1].h;local shorter=crop_h*strip_height(h)/(h*CROP)
  crop_y,crop_h=crop_y+(crop_h-shorter)/2,shorter
 end
 local destinations={}
 local function camera(a,kind)
  local base_draw=a.draw
  destinations[#destinations+1]={id='hand-camera',
   stretch=options['Hand Camera Aspect']==17011 and 3 or options['Hand Camera Aspect']==17012 and 1 or 0,
   timer=a.timer,loop=a.loop,offsets={79},dst=transform(a.dst,kind),
   draw=function()return not clock.ending() and (not base_draw or base_draw())end}
 end
 if dp then
  if type(anchors)=='function' then anchors=anchors() end
  assert(anchors,'Native DP camera needs all four movie anchors')
  for i,name in ipairs({'movie','movie2','movie3','movie4'})do
   if not split or i%2==0 then camera(assert(anchors[name]),'full') end
  end
 else camera(anchor,split and 'strip' or 'full') end
 local original_bga
 for _,d in ipairs(skin.destination)do if d.id=='bga' then original_bga=d;break end end
 local remaining={}
 for _,d in ipairs(skin.destination)do
  if d.id~='bga' then remaining[#remaining+1]=d
  elseif split and not dp then
   d.dst=transform(d.dst,'bga');remaining[#remaining+1]=d
  end
 end
 skin.destination=remaining
 local position
 for i,d in ipairs(skin.destination)do
  for _,id in ipairs(frame_ids)do if d.id==id then position=i;break end end
  if position then break end
 end
 assert(position,'Camera cabinet anchor missing')
 if split and dp and original_bga then
  for _,name in ipairs({'movie','movie2','movie3','movie4'})do
   local a=anchors[name];local d=copy(original_bga)
   d.timer=a.timer;d.loop=a.loop;d.dst=copy(a.dst)
   table.insert(skin.destination,position,d);position=position+1
  end
 end
 skin.camera={{id='hand-camera',cropX=0,cropY=crop_y,cropWidth=1,cropHeight=crop_h}}
 for _,d in ipairs(destinations)do
  local p=not dp and d.dst[1]
  if p then
   local o=require('lua.bmz_settings').offset(79,'Hand Camera Offset')
   local function moved(k) return tonumber(o[k]) or 0 end
   local x,y=p.x+moved('x')-moved('w')/2,p.y+moved('y')-moved('h')/2
   local w,h=p.w+moved('w'),p.h+moved('h')
   table.insert(skin.destination,position,{id='pixel',draw=anchor.draw,dst={{x=x,y=y,w=w,h=h,r=0,g=0,b=0}}})
   table.insert(skin.destination,position+1,d)
   position=position+2
   for _,part in ipairs(require('lua.bmz_screen_frame').parts(skin,'camera-frame',x,y,w,h)) do
    table.insert(skin.destination,position,{id=part.id,draw=anchor.draw,dst={part}})
    part.id=nil;position=position+1
   end
  else table.insert(skin.destination,position,d);position=position+1 end
 end
end
return M
