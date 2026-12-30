local M={}
M.property={name='Monitor Size',item={{name='43 inch',op=15060},{name='32 inch',op=15062},{name='27 inch',op=15061},{name='24.5 inch',op=15063}}}
local LANE_Y=357
local OLD_LEFT,OLD_RIGHT=75,1845
local function size(s)
	s.dir='images/monitor-'..s.name..'/'
	s.k=s.k or s.lanes_w/432
	s.lane_s,s.lane_w,s.lane_b=s.lane[1],s.lane[2],s.lane[3]
	local w=s.lanes_w+113
	s.width,s.grow=w,w-545
	s.keys=math.floor((75+s.lanes_w+4.6-346*s.k)*10+.5)/10
	s.center=w-961+math.floor((1920-w)/2)
	s.art_w=1506-w
	local half=math.floor(s.art_w/2)
	s.near={center=w+414+half-960,graph=w-4,art=w+414}
	s.outer={center=w-1+half-960,graph=1502,art=w-1}
	return s
end
M.sizes={
	[15062]=size{name='32',inch=31.5,lanes_w=589,lane={122,71,54},gap=3,note_h=20,
		bga={762,158,1096,822},tag=1,graph_bga={10,246,784,588},graph_tag=0,count=.85,
		gauge={1.307,4.9,1.307,-60},score={1.172,2.16,1.172,-32},hispeed={1.172,7.47,1.172,-32},
		disc={108.5,268,1.18},flower={640.5,43,.95},tips=1.18},
	[15061]=size{name='27',inch=27,k=1.593,lanes_w=688,lane={143,83,64},gap=3,note_h=24,
		bga={811,158,1096,822},tag=31,graph_bga={8,282,688,516},graph_tag=0,count=.68,
		gauge={1.5,8,1.5,-112},score={1.28,3.52,1.28,-66.4},hispeed={1.28,12.16,1.28,-66.4},
		disc={120,258,1.297},flower={739.5,43,.918},tips=1.3},
	[15063]=size{name='24',inch=24.5,lanes_w=759,lane={157,91,70},gap=4,note_h=26,
		bga={881,183,1028,772},tag=66,graph_bga={9,309,616,462},graph_tag=20,count=.55,
		gauge={1.64,4,1.64,-137},score={1.32,4.9,1.32,-74},hispeed={1.32,15,1.32,-74},
		disc={128,251,1.375},flower={810.5,43,.9},tips=1.38},
}
function M.size()
	if SKINTYPE~=0 or not skin_config then return nil end
	return M.sizes[(skin_config.option or {})['Monitor Size']]
end
function M.geometry(g,side)
	local s=M.size()
	if not s then return end
	g.k,g.note_h=s.k,s.note_h
	g.lanes_w,g.lane_w_width,g.lane_b_width,g.lane_s_width,g.lane_gap=s.lanes_w,s.lane_w,s.lane_b,s.lane_s,s.gap
	g.lanes_x=side=='1p' and OLD_LEFT or OLD_RIGHT-s.lanes_w
	g.bga_x,g.bga_y,g.bga_w,g.bga_h=s.bga[1],s.bga[2],s.bga[3],s.bga[4]
	if side=='2p' then g.bga_x=1920-g.bga_x-g.bga_w end
end
local function art_left(s,side,near)
	local a=near and s.near.art or s.outer.art
	return side=='1p' and a or 1920-a-s.art_w
end
function M.graph_geometry(g,side,near)
	local s=M.size()
	if not s then return end
	local b=s.graph_bga
	g.bga_x=art_left(s,side,near)+(side=='1p' and b[1] or s.art_w-b[1]-b[3])
	g.bga_y,g.bga_w,g.bga_h=b[2],b[3],b[4]
end
function M.layout(side,graph,near)
	local s=M.size()
	if not s then return nil end
	local at=graph and (near and s.near or s.outer)
	local center=at and at.center or s.center
	local x=at and at.graph
	return {center=side=='1p' and center or -center,graph=x and (side=='1p' and x or 1920-x-418)}
end
local marked=setmetatable({},{__mode='k'})
function M.mark(skin,from) for i=from+1,#skin.destination do marked[skin.destination[i]]=true end end
local function map(d,sx,ox,sy,oy)
	local x,y,w,h
	for _,p in ipairs(d.dst) do
		x,y,w,h=p.x or x,p.y or y,p.w or w,p.h or h
		p.x,p.y,p.w,p.h=x*sx+ox,y*sy+oy,w*sx,h*sy
	end
end
local HIT={'exp-','idle-','push-','hcn-push-','hcn-break-'}
local TAGS={['hud-txt_lv_dot']=true,['hud-lvlnum']=true,['hud-bms-level']=true}
function M.apply(skin,g,side)
	local s=M.size()
	if not s then return end
	local options=skin_config.option
	local first=side=='1p'
	local graph=options['Score Graph']~=900
	local near=options['Graph Position']==996
	local k=s.k
	local function starts(id,p) return id:sub(1,#p)==p end
	local function part(d,v)
		map(d,v[1],first and v[2] or 1920-1920*v[1]-v[2],v[3],v[4])
	end
	local function lane(d)
		local x=d.dst[1].x or 0
		if first and marked[d] and x>=507 then return map(d,1,s.grow,1,0) end
		if not first and marked[d] and x<1410 then return map(d,1,-s.grow,1,0) end
		local edge=first and OLD_LEFT or OLD_RIGHT
		map(d,k,edge-edge*k,k,LANE_Y-LANE_Y*k)
	end
	skin.note.size={}
	for i=1,8 do skin.note.size[i]=s.note_h end
	local seen={}
	for _,d in ipairs(skin.destination) do
		local id=type(d.id)=='string' and d.id or ''
		if d.dst and #d.dst>0 and not seen[d.dst] then
			seen[d.dst]=true
			local hit=marked[d] or id=='ready'
			for _,p in ipairs(HIT) do hit=hit or starts(id,p) end
			if hit then
				if id:sub(1,6)~='judge-' then lane(d)
				elseif not graph then local x=s.width-277-s.center
					map(d,1,first and x or -x,1,0)
				else
					local x0=first and 531+s[near and 'near' or 'outer'].center or 1109-s[near and 'near' or 'outer'].center
					local left=art_left(s,side,near)
					local c=s.count
					map(d,c,(first and left+8 or left+s.art_w-8-280*c)-x0*c,c,math.floor((1-c)*56+.5))
				end
			elseif starts(id,'gauge-') then part(d,s.gauge)
			elseif starts(id,'main-score') then part(d,s.score)
			elseif starts(id,'main-hispeed') or id=='hispeed-dot' then part(d,s.hispeed)
			elseif id=='turn' then
				local e=s.disc
				local p=d.dst[#d.dst]
				local cx,cy=p.x+p.w/2,p.y+p.h/2
				map(d,e[3],(first and e[1] or 1920-e[1])-cx*e[3],e[3],e[2]-cy*e[3])
			elseif id=='flower' then
				local e=s.flower
				map(d,e[3],first and e[1]-468*e[3] or 1920-e[1]-1452*e[3],e[3],e[2]-46*e[3])
			elseif starts(id,'keyflash-') then
				local p=d.dst[1]
				for i=1,7 do
					if math.abs(g.notes_x[i]+g.notes_w[i]/2-p.x-p.w/2)<2 then
						local cx=(first and 193 or 1439)+48*(i-1)
						local drop=LANE_Y-p.y-p.h
						local w,h=p.w*k,p.h*k
						cx=first and s.keys+(cx-165)*k or 1920-s.keys-(1755-cx)*k
						p.x,p.y,p.w,p.h=cx-w/2,LANE_Y-drop*k-h,w,h
						break
					end
				end
			elseif starts(id,'beam-') or id=='judge-line' or id=='bpm-glow' then map(d,1,0,k,LANE_Y-LANE_Y*k)
			elseif starts(id,'options-tips') then
				local p=d.dst[1]
				map(d,s.tips,g.lanes_x+g.lanes_w/2-(p.x+p.w/2)*s.tips,s.tips,(p.y+p.h/2)*(1-s.tips))
			elseif starts(id,'options-') then map(d,1,first and s.grow or -s.grow,1,0)
			elseif TAGS[id] or (starts(id,'hud-playm_') and not starts(id,'hud-playm_st')) then
				local dx=graph and s.graph_tag or s.tag
				map(d,1,first and dx or -dx,1,0)
			end
		end
	end
	local function scene(name) return s.dir..name..'.scene.json' end
	local plain=options['Lane Divider Display']==15045
	for _,x in ipairs(skin.scenes) do
		if x.id=='frame-live' then x.path=scene((plain and 'frame-no-dividers-' or 'frame-')..side)
		elseif x.id=='frame-whole' then x.path=scene('center-'..side)
		elseif x.id=='fullcombo' then x.path='images/fullcombo/bloom/bloom-'..s.name..'-'..side..'.scene.json'
		elseif x.id=='graph-center' then x.path=scene('center-graph') end
	end
	for _,d in ipairs(skin.destination) do
		if d.id=='graph-center' then d.dst[1].x=art_left(s,side,near) end
	end
	local art={['gauge-frame']=true,['gauge-label']=true,['gauge-percent']=true,['main-score-frame']=true,
		['main-hispeed-frame']=true,['main-score-label']=true,['main-hispeed-label']=true}
	for _,x in ipairs(skin.source) do
		if art[(tostring(x.id):gsub('%-2p$',''))] then x.path=s.dir..x.id..'.png' end
	end
	for _,x in ipairs(skin.image) do if art[x.id] then x.w,x.h=-1,-1 end end
end
function M.add_white_number(skin,g,clock)
	local s=M.size()
	if not s then return end
	local state=require('lua.bmz_state')
	local off=state.timer_off_value
	local seen,bpm,changed,at
	local function shown()
		local now=state.time()
		if at~=now then
			local hs=state.number(310)*100+state.number(311)
			local b=state.number(160)
			if seen and seen~=hs and b==bpm and (not at or now>at) then changed=now end
			if at and now<at then changed=nil end
			seen,bpm,at=hs,b,now
		end
		return not clock.ending() and (state.option(270) or (changed~=nil and now-changed<500000))
	end
	table.insert(skin.source,{id='inch-label',path=s.dir..'inch-label.png'})
	table.insert(skin.image,{id='inch-label',src='inch-label',x=0,y=0,w=-1,h=-1})
	table.insert(skin.value,{id='white-43',src='cover-white',x=0,y=0,w=220,h=20,divx=10,digit=3,
		value=function()
			local cover=math.max(0,math.min(1000,tonumber(state.number(14)) or 0))
			return math.floor(1000-(1000-cover)*s.inch/43+.5)
		end})
	local x=g.lanes_x+g.lanes_w/3-33*g.k
	local function timer() return shown() and state.time() or off end
	local y=1080-24*g.k
	table.insert(skin.destination,{id='white-43',offset=4,timer=timer,dst={{x=x,y=y,w=22*g.k,h=20*g.k}}})
	table.insert(skin.destination,{id='inch-label',offset=4,timer=timer,dst={{x=x-100,y=y+7,w=90,h=18}}})
end
return M
