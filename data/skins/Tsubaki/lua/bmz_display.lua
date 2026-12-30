local asset=require('lua.bmz_asset')
local M={}
local groups={
 {'Title Display','Title Offset',60,{'song-title'}},
 {'Artist Display','Artist Offset',61,{'song-artist'}},
 {'BPM Display','BPM Offset',62,{'main-bpm'}},
 {'Difficulty Display','Difficulty Offset',63,{'hud-playm_beginner','hud-playm_normal','hud-playm_hyper','hud-playm_another','hud-playm_leggendaria','hud-txt_lv','hud-lvlnum','hud-bms-level'}},
 {'Stage Label Display','Stage Label Offset',64,{'hud-playm_st_','live-playm_st_extra','hud-stage-extended'}},
 {'Gauge Display','Gauge Offset',65,{'gauge-'}},
 {'Score Display','Score Offset',66,{'main-score'}},
 {'Hi-Speed Display','Hi-Speed Offset',67,{'main-hispeed','hispeed-dot'}},
 {'Progress Display','Progress Offset',68,{'musicprogress'}},
 {'Ready Display','Ready Offset',69,{'ready'}},
 {'BGA Display',nil,nil,{'bga'}},
 {'Turntable Display','Turntable Offset',70,{'turn'}},
 {'Beat Flash Display',nil,nil,{'bpm-glow'}},
 {'End Effect Display',nil,nil,{'force-end'}},
}
M.properties={};M.offsets={}
local function toggle(name,id)
 M.properties[#M.properties+1]={name=name,item={{name='On',op=id},{name='Off',op=id+1}}}
end
for i,g in ipairs(groups) do
 g.off=15001+(i-1)*2;toggle(g[1],g.off-1)
 if g[2] then M.offsets[#M.offsets+1]={name=g[2],id=g[3],x=true,y=true,w=false,h=false,r=false,a=true} end
end
toggle('Judge Label Display',15040);toggle('Combo Display',15042);toggle('Lane Divider Display',15044)
for _,g in ipairs({{'Judge / Combo Offset',71},{'Ghost Offset',72},{'Judge Detail Offset',73},{'Score Graph Offset',74},{'Full Combo Offset',75},
 {'Start Instructions Offset',77},{'Speed Panel Offset',78},{'Gauge Number Offset',81},{'Battle Rank Offset',82},{'BPM Change Notice Offset',83}}) do
 M.offsets[#M.offsets+1]={name=g[1],id=g[2],x=true,y=true,w=false,h=false,r=false,a=false}
end
local function offset(d,id)
 local offsets=d.offsets or {}
 if d.offset then offsets[#offsets+1]=d.offset;d.offset=nil end
 offsets[#offsets+1]=id;d.offsets=offsets
end
local function starts(id,p) return id:sub(1,#p)==p end
function M.apply(skin)
 local options=skin_config.option or {};local keep={};local used={}
 for _,d in ipairs(skin.destination) do
  local id=tostring(d.id);local show=true
  for _,g in ipairs(groups) do
   for _,p in ipairs(g[4]) do if starts(id,p) then
    if options[g[1]]==g.off then show=false end
    if g[3] then offset(d,g[3]) end
    break
   end end
  end
  if starts(id,'gauge-digit-') then offset(d,81) end
  if starts(id,'battle-rank-') then offset(d,82) end
  if starts(id,'bpm-notice-') then offset(d,83) end
  if starts(id,'ghost-') then offset(d,72) end
  if starts(id,'ln-label-') or starts(id,'ln-combo-') then offset(d,71) end
  if starts(id,'live-judge-') or id=='live-fast' or id=='live-slow' then offset(d,73) end
  if starts(id,'options-tips') then offset(d,77)
  elseif starts(id,'options-') then offset(d,78) end
  if (starts(id,'graph-') and id~='graph-center') or starts(id,'native-graph-') or starts(id,'native-line-') or starts(id,'custom-graph-') then offset(d,74) end
  if show then keep[#keep+1]=d;used[d.id]=true end
 end
 skin.destination=keep
 local scenes={}
 for _,s in ipairs(skin.scenes) do if used[s.id] then scenes[#scenes+1]=s end end
 skin.scenes=scenes
 if options['Hexagon Direction']==11632 then
  local side=options['Play Side']==921 and '2p' or '1p'
  local nodiv=options['Lane Divider Display']==15045
  for _,s in ipairs(skin.scenes) do
   if s.id=='hexagon' and options['Score Graph']>=901 then s.path=asset.path('graph-hexagon-alt.scene.json')
   elseif s.id=='hexagon' then s.path=asset.path('hexagon-'..(nodiv and 'no-dividers-' or '')..side..'-alt.scene.json') end
  end
 end
 if options['Lane Divider Display']==15045 then
  local side=options['Play Side']==921 and '2p' or '1p'
  local kind=options['Score Graph']>=901 and 'graph-player' or 'frame'
  for _,s in ipairs(skin.scenes) do if s.id=='frame-live' then
   s.path=asset.path(kind..'-no-dividers-'..side..'.scene.json')
   elseif s.id=='frame-whole' then s.path=asset.path('frame-whole-no-dividers-'..side..'.scene.json')
   elseif s.id=='hexagon' and options['Score Graph']<901 and options['Hexagon Direction']~=11632 then s.path=asset.path('hexagon-no-dividers-'..side..'.scene.json')
  end end
 end
 local hideLabel=options['Judge Label Display']==15041
 local hideCombo=options['Combo Display']==15043
 if hideLabel or hideCombo then
  skin.source[#skin.source+1]={id='display-transparent',path=asset.path('display-transparent.png')}
  for _,image in ipairs(skin.image) do if starts(tostring(image.id),'label-') and hideLabel then
   image.src='display-transparent';image.x=0;image.y=0;image.w=1;image.h=1;image.divx=1;image.divy=1
  end end
  if hideCombo then
   skin.source[#skin.source+1]={id='combo-transparent',path=asset.path('combo-transparent.png')}
   for _,v in ipairs(skin.value) do if starts(tostring(v.id),'combo-') then
    v.src='combo-transparent';v.x=0;v.y=0;v.w=10;v.h=1;v.divx=10;v.divy=1
   end end
  end
 end
 for _,judge in ipairs(skin.judge) do
  for _,d in ipairs(judge.images) do offset(d,71) end
 end
end
return M
