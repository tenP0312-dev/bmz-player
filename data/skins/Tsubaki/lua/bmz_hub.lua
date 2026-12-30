local state=require('lua.bmz_state')
local M={}
local FIRST,DRIVER,LAST=10000,19999,19998
function M.apply(skin)
	local off=state.timer_off_value
	local jobs,known,seen={},{},{}
	local function id_for(timer,draw)
		local a,b=timer or 0,draw or 0
		known[a]=known[a] or {}
		local job=known[a][b]
		if not job then
			job={timer=timer,draw=draw,id=FIRST+#jobs}
			assert(job.id<=LAST,'Too many timers')
			jobs[#jobs+1]=job;known[a][b]=job
		end
		return job.id
	end
	local shown={}
	for _,item in ipairs(skin.destination or {}) do
		local draw=type(item.draw)=='function' and item.draw or false
		local list=shown[item.id]
		if not list then list={};shown[item.id]=list end
		if draw and not list.always then list[#list+1]=draw else list.always=true end
	end
	local function scene_draw(id)
		local list=shown[id]
		if not list or list.always then return nil end
		if #list==1 then return list[1] end
		return function()
			for i=1,#list do if list[i]() then return true end end
			return false
		end
	end
	local function visit(item,hidden_with)
		if seen[item] then return end
		seen[item]=true
		local timer,draw=item.timer,item.draw
		if type(draw)~='function' then draw=nil end
		if hidden_with and type(timer)=='function' then item.timer=id_for(timer,scene_draw(item.id));return end
		if type(timer)=='function' then item.timer=id_for(timer,draw)
		elseif draw and (timer or 0)==0 then item.timer=id_for(nil,draw)
		else return end
		if draw then item.draw=nil end
	end
	for _,kind in ipairs({'destination','image','graph','slider','hiddenCover','scenes'}) do
		for _,item in ipairs(skin[kind] or {}) do visit(item,kind=='scenes') end
	end
	for _,judge in ipairs(skin.judge or {}) do
		for _,kind in ipairs({'images','numbers'}) do
			for _,item in ipairs(judge[kind] or {}) do visit(item) end
		end
	end
	local count=#jobs
	if count==0 then return skin end
	local set,sent,uses,shared=state.set_timer,{},{},{}
	for _,job in ipairs(jobs) do
		if job.timer then uses[job.timer]=(uses[job.timer] or 0)+1 end
		if job.draw then uses[job.draw]=(uses[job.draw] or 0)+1 end
	end
	local function share(fn)
		if not fn or uses[fn]==1 then return fn end
		shared[fn]=shared[fn] or state.once(fn)
		return shared[fn]
	end
	local function send(id,start)
		if start~=sent[id] then sent[id]=start;set(id,start) end
	end
	local groups={}
	for _,job in ipairs(jobs) do
		local id,draw=job.id,share(job.draw)
		if job.timer and uses[job.timer]>1 then
			local group=groups[job.timer]
			if not group then
				group={}
				groups[job.timer]=group
				local timer=job.timer
				state.job(function()
					local start=timer() or 0
					if start==group.start then return end
					group.start=start
					for i=1,#group do
						local part=group[i]
						if part.on then send(part.id,start) end
					end
				end)
			end
			local part={id=id,on=not draw}
			group[#group+1]=part
			if draw then
				state.job(function()
					part.on=draw() and true or false
					send(id,part.on and group.start or off)
				end)
			end
		else
			local timer=job.timer
			state.job(function() send(id,(not draw or draw()) and (timer and timer() or 0) or off) end)
		end
	end
	skin.customTimers=skin.customTimers or {}
	for _,job in ipairs(jobs) do skin.customTimers[#skin.customTimers+1]={id=job.id} end
	skin.customTimers[#skin.customTimers+1]={id=DRIVER,timer=state.frame}
	return skin
end
return M
