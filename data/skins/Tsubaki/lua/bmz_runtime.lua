local state = require('lua.bmz_state')
local runtime = {}
function runtime.clamp(x, lo, hi) return math.max(lo, math.min(hi, x)) end
function runtime.new(delay)
	delay=math.floor((delay or 0)*1000000)
	local self = {}
	local off = state.timer_off_value
	local start, previous_now, ready_start = off, nil, off
	local function sample(now)
		local ready = state.timer(40)
		local ready_ms = ready ~= off and math.floor(ready / 1000) or off
		if ready == off then
			start = off
		elseif start == off or ready_ms ~= ready_start or (previous_now and now < previous_now) then
			start = now + delay
		end
		previous_now, ready_start = now, ready_ms
		return start ~= off and now < start and off or start
	end
	self.timer = state.once(function() return sample(state.time()) end)
	self.elapsed = state.once(function()
		local now=state.time()
		local anchor=self.timer()
		return anchor == off and -1 or math.max(0, (now - anchor) / 1000000)
	end)
	local checks={}
	function self.visible_after(seconds)
		if not checks[seconds] then
			checks[seconds]=state.once(function()
				local anchor=self.timer()
				if anchor==off then return seconds<=-1 end
				if math.max(0,(state.settled_time()-anchor)/1000000)>=seconds then return true end
				state.time()
				return false
			end)
		end
		return checks[seconds]
	end
	local entered=self.visible_after(50/60)
	self.ending = state.once(function()
		return state.timer(2) ~= off or state.timer(3) ~= off or state.timer(908) ~= off
	end)
	function self.ready_timer(playstart)
		local duration=1500000
		local finish=(playstart or 5000)*1000
		local delay=math.max(0,finish-duration)
		return function()
			local anchor=self.timer()
			if anchor==off or self.ending() or state.timer(41)~=off then return off end
			local elapsed=state.time()-anchor
			if elapsed<delay or elapsed>=finish then return off end
			return anchor+delay
		end
	end
	function self.abort_timer()
		if state.timer(3) ~= off then return state.timer(3) end
		if state.timer(2) ~= off and state.timer(908) == off and state.timer(143) == off then
			return state.timer(2)
		end
		return off
	end
	function self.normal_end_timer()
		return self.abort_timer() == off and state.timer(2) or off
	end
	local function rhythm()
		if not self.visible_after(1.5)() or state.timer(41)==off then return off end
		local beat=state.timer(140)
		return beat~=off and not self.ending() and beat or off
	end
	function self.progress_timer()
		if not self.visible_after(3)() then return off end
		local beat=rhythm()
		local now=state.time()
		return beat==off and now or now-(now-beat)%1000000
	end
	function self.beat_visible()
		return rhythm()~=off
	end
	function self.beat_timer()
		local beat=rhythm()
		if beat==off then return off end
		local now=state.time()
		return now - (now - beat) % 1000000
	end
	function self.beam_timer(key_on, key_off, scratch)
		local last_on, epoch = off, off
		return function()
			local current_epoch=self.timer()
			if epoch ~= current_epoch then last_on=off; epoch=current_epoch end
			if not entered() or self.ending() then return off end
			local now=state.settled_time()
			local on, released = state.timer(key_on), state.timer(key_off)
			local frame
			if on ~= off and (released == off or on > released) then
				last_on = on
				local age = math.floor((now-on)*60/1000000)
				frame = scratch and 1+age or (age<1 and 1 or 3)
			elseif released ~= off then
				if scratch then
					if last_on == off then return off end
					frame = 1+math.floor((now-last_on)*60/1000000)
				else
					local short = last_on ~= off and (released-last_on)*60<1000000
					frame = (short and 2 or 4)+math.floor((now-released)*60/1000000)
				end
			else return off end
			if frame >= 11 then return off end
			return state.time()-math.ceil(frame*1000000/60)
		end
	end
	function self.frame_timer()
		local anchor=self.timer()
		if anchor==off then return off end
		if not self.visible_after(7)() then return anchor end
		return anchor+math.floor((state.time()-anchor-3000000)/4000000)*4000000
	end
	function self.looping_timer(opened,loop)
		return function()
			local anchor=self.timer()
			if anchor==off then return off end
			if not self.visible_after(opened+loop)() then return anchor end
			local span=loop*1000000
			return anchor+math.floor((state.time()-anchor-opened*1000000)/span)*span
		end
	end
	function self.reveal()
		if self.visible_after(1.75)() then return 100 end
		local u = runtime.clamp((self.elapsed() - .5) / 1.2, 0, 1)
		return math.floor(100 * (1 - (1 - u) * (1 - u)) + 1e-6)
	end
	local phases={}
	function self.source_phase(frames_per_state, states)
		local key=frames_per_state..'/'..states
		phases[key]=phases[key] or function()
			local now=state.time()
			local phase = math.floor(now * 60 / (frames_per_state * 1000000)) % states
			return now - phase * 1000000
		end
		return phases[key]
	end
	function self.judge_phase()
		local t = state.timer(46)
		if t == off then return off end
		local now=state.time()
		local n = math.floor((now - t) * 60 / 1000000)
		local remaining = math.max(0, 30 - n)
		return now - math.floor((remaining % 6) / 2) * 1000000
	end
	function self.effect_timer(event, frames, repeat_clip, immediate)
		return function()
			local anchor = state.timer(event)
			if anchor == off then return off end
			if not entered() then return off end
			local now=state.settled_time()
			local frame = math.max(0, math.floor((now-anchor)*60/1000000)-(immediate and 0 or 1))
			if repeat_clip then frame = frame % frames
			elseif frame >= frames then return off end
			return state.time() - math.ceil(frame*1000000/60)
		end
	end
	return self
end
function runtime.alpha_points(x, y, w, h, delay, duration, sine)
	local points = {{time=0,x=x,y=y,w=w,h=h,a=0}}
	if delay > 0 then table.insert(points,{time=math.floor(delay*1000+.5),a=0}) end
	for n=1,20 do
		local u = n/20
		table.insert(points,{time=math.floor((delay+duration*u)*1000+.5),
			a=math.floor(255*(sine and math.sin(math.pi*.5*u) or u)+.5)})
	end
	return points
end
function runtime.motion(motions, name, x_shift, alpha_for)
	local source = assert(motions[name], "Missing audited motion: " .. name)
	local last = source[#source]
	local points = {}
	for _, point in ipairs(source) do
		local p = {time=point.time,x=(point.x or last.x)+(x_shift or 0),y=point.y or last.y,
			w=point.w or last.w,h=point.h or last.h,a=point.a}
		if alpha_for then p.a = math.floor(p.a * alpha_for(point.time/1000)+.5) end
		table.insert(points,p)
	end
	return points
end
return runtime
