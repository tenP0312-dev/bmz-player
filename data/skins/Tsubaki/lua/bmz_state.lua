local host=require('main_state')
local INPUTS={'timer','number','option','judge','event_index','float_number','text','gauge','gauge_type'}
local NONE={}
local frame,active,now=0,false,nil
local current=nil
local settling=false
local inputs={}
local clocks,pending={},{}
local queue,spare={},{}
local every={}
local function depend(source)
	local reader=current
	if reader.seen[source]==reader.ran then return end
	reader.seen[source]=reader.ran
	reader.count=reader.count+1
	reader.sources[reader.count]=source
	if not source.readers[reader] then
		source.readers[reader]=true
		local list=reader.job and source.jobs or source.nodes
		list[#list+1]=reader
	end
end
local function new(fn)
	local node={fn=fn,ran=0,done=0,changed=0,count=0,sources={},seen={},readers={},jobs={},nodes={}}
	every[#every+1]=node
	return node
end
local function run(node)
	local before=current
	node.ran=frame;node.count=0;node.timed=false
	current=node
	local value=node.fn()
	current=before
	return value
end
local function look_again(source)
	for _,node in ipairs(source.nodes) do
		if not node.stale then
			node.stale=true;pending[#pending+1]=node
			look_again(node)
		end
	end
end
local function changed(source)
	source.changed=frame
	for _,job in ipairs(source.jobs) do
		if job.woken~=frame then job.woken=frame;queue[#queue+1]=job end
	end
	look_again(source)
end
local function fresh(node)
	if node.done==frame then node.stale=false;return node.value end
	if not (settling or node.stale or node.timed or node.ran==0) then return node.value end
	node.done=frame
	local need=node.ran==0 or node.timed
	if not need then
		for i=1,node.count do
			local source=node.sources[i]
			if source.fn then fresh(source) end
			if source.changed>node.ran then need=true;break end
		end
	end
	if need then
		local value=run(node)
		if node.timed and not node.clock then node.clock=true;clocks[#clocks+1]=node end
		if value~=node.value then node.value=value;changed(node) end
	end
	node.stale=false
	return node.value
end
local M=setmetatable({},{__index=function(_,name)
	local call=host[name]
	if type(call)~='function' then return call end
	return function(...)
		if current then current.timed=true end
		return call(...)
	end
end})
for _,name in ipairs(INPUTS) do
	local call=host[name]
	if call then
		local known={}
		M[name]=function(id)
			if not current then return call(id) end
			local key=id==nil and NONE or id
			local input=known[key]
			if not input then
				input={call=call,id=id,value=call(id),changed=frame,readers={},jobs={},nodes={}}
				known[key]=input;inputs[#inputs+1]=input
			end
			depend(input)
			return input.value
		end
	end
end
function M.time()
	if not active then return host.time() end
	if current then current.timed=true end
	if not now then now=host.time() end
	return now
end
function M.settled_time()
	if not active then return host.time() end
	if not now then now=host.time() end
	return now
end
M.set_timer=host.set_timer
function M.once(fn)
	local node=new(fn)
	return function()
		if not current then return fn() end
		fresh(node)
		depend(node)
		return node.value
	end
end
function M.job(fn)
	local job=new(fn)
	job.job=true;job.woken=1
	queue[#queue+1]=job
end
function M.touch()
	for _,node in ipairs(every) do
		node.timed=true
		if not node.job then
			if not node.clock then node.clock=true;clocks[#clocks+1]=node end
		elseif node.woken~=frame+1 then node.woken=frame+1;queue[#queue+1]=node end
	end
end
local function step()
	for i=1,#inputs do
		local input=inputs[i]
		local value=input.call(input.id)
		if value~=input.value then input.value=value;changed(input) end
	end
	settling=true
	local count,kept=#clocks,0
	for i=1,count do
		local node=clocks[i]
		if node.timed then fresh(node) end
	end
	settling=false
	local at=1
	while pending[at] do fresh(pending[at]);at=at+1 end
	for i=at-1,1,-1 do pending[i]=nil end
	for i=1,#clocks do
		local node=clocks[i]
		clocks[i]=nil
		if node.timed then kept=kept+1;clocks[kept]=node else node.clock=false end
	end
	local todo=queue
	queue,spare=spare,todo
	for i=1,#todo do
		local job=todo[i]
		todo[i]=nil
		run(job)
		if job.timed and job.woken~=frame+1 then job.woken=frame+1;queue[#queue+1]=job end
	end
end
function M.frame()
	frame=frame+1;now=nil;active=true
	local ok,problem=pcall(step)
	active=false;current=nil;settling=false
	if not ok then error(problem,0) end
	return M.timer_off_value
end
return M
