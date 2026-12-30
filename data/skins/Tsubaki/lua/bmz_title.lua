local state=require('lua.bmz_state')
local M={}
M.property={name='Start Title',item={{name='On',op=15070},{name='Off',op=15071}}}
local IN,FADE,OUT=1700,450,500
function M.enabled() return SKINTYPE==0 and (skin_config.option or {})['Start Title']~=15071 end
local GROUPS={{'[',']'},{'(',')'},{'<','>'},{'［','］'},{'（','）'},{'【','】'},{'-','-'},{'~','~'},{'～','～'},{'〜','〜'}}
local function trim(s)
	s=s:gsub('^%s+',''):gsub('%s+$','')
	while s:sub(-3)=='　' do s=s:sub(1,-4):gsub('%s+$','') end
	return s
end
local function cut(title)
	for _,g in ipairs(GROUPS) do
		local open,close=g[1],g[2]
		if #title>#open+#close and title:sub(-#close)==close then
			local at,depth=nil,1
			for i=#title-#close-#open+1,2,-1 do
				local part=title:sub(i,i+#open-1)
				if part==open then
					if open~='-' or (title:sub(i-1,i-1)==' ' or title:sub(i-3,i-1)=='　') and title:sub(i+1,i+1)~=' ' then depth=depth-1 end
				elseif open~=close and title:sub(i,i+#close-1)==close then depth=depth+1 end
				if depth==0 then at=i break end
			end
			if at then
				local head,tail=trim(title:sub(1,at-1)),title:sub(at)
				if head~='' and #trim(tail:sub(#open+1,-#close-1))>0 then return head,tail end
			end
		end
	end
end
function M.split(title,subtitle)
	title,subtitle=trim(title or ''),trim(subtitle or '')
	while true do
		local head,tail=cut(title)
		if not head then return title,subtitle end
		title=head
		if not subtitle:find(tail,1,true) then subtitle=trim(tail..' '..subtitle) end
	end
end
local last,title,subtitle
local function names()
	local t,s=state.text(10) or '',state.text(11) or ''
	local key=t..'\0'..s
	if key~=last then last=key title,subtitle=M.split(t,s) end
	return title,subtitle
end
function M.after(clock,playstart)
	return function()
		if state.timer(41)~=state.timer_off_value then return state.timer(41)-200000 end
		local at=clock.timer()
		if at==state.timer_off_value then return at end
		at=at+(playstart-200)*1000
		return state.time()>=at and at or state.timer_off_value
	end
end
function M.add(skin,position,clock,playstart,x,y,w,h)
	local s=math.min(w,h*4/3)/1096
	local cx,cy=x+w/2,y+h/2
	local gone=playstart-OUT
	table.insert(skin.source,{id='title-line',path='images/frame/title-line.png'})
	table.insert(skin.image,{id='title-line',src='title-line',x=0,y=0,w=1000,h=40})
	table.insert(skin.font,{id='start-title',path='images/font/NotoSansCJKjp-Black.otf'})
	table.insert(skin.font,{id='start-info',path='images/font/MPLUSRounded1c-Medium.ttf'})
	local function text(id,font,what)
		what.id,what.font,what.size,what.align,what.overflow=id,font,1,1,1
		table.insert(skin.text,what)
	end
	text('start-genre','start-info',{ref=13})
	text('start-title','start-title',{value=function() local t=names() return t end})
	text('start-subtitle','start-info',{value=function() local _,t=names() return t end})
	text('start-artist','start-info',{ref=14})
	local function put(id,middle,width,height,color,picture,timer)
		local kw,kh=width*s,height*s
		local d={x=math.floor((picture and cx-kw/2 or cx)+.5),y=math.floor(cy+middle*s-kh/2+.5),
			w=math.floor(kw+.5),h=math.floor(kh+.5)}
		table.insert(skin.destination,position,{id=id,loop=-1,
			dst={{time=IN,x=d.x,y=d.y,w=d.w,h=d.h,a=0,r=color[1],g=color[2],b=color[3]},
				{time=IN+FADE,a=255},{time=gone,a=255},{time=gone+300,a=0}},
			timer=timer})
		position=position+1
	end
	local gray,white,soft={184,184,184},{248,245,242},{218,218,218}
	for _,narrow in ipairs({false,true}) do
		local m=narrow and .74 or 1
		for _,sub in ipairs({false,true}) do
			local function timer()
				local bw,bh=state.number(20730),state.number(20731)
				if (bw>0 and bh>0 and bw<bh*1.2)~=narrow then return state.timer_off_value end
				local _,t=names()
				if (t~='')~=sub then return state.timer_off_value end
				return clock.timer()
			end
			local up=sub and 32 or 0
			put('start-genre',116+up,960*m,42,gray,false,timer)
			put('start-title',up,1030*m,126,white,false,timer)
			if sub then put('start-subtitle',-54,960*m,52,soft,false,timer) end
			local down=sub and -114 or -94
			put('title-line',down,1000*m,30,{255,255,255},true,timer)
			put('start-artist',down-56,960*m,50,soft,false,timer)
		end
	end
	return position
end
return M
