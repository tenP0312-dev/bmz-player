local state=require('lua.bmz_state')
local model={}
local HOLD_US=2000000
local EVERY_NOTE=11643
local IR_OFF,IR_LOADING,IR_READY,IR_FAILED=20703,20704,20705,20706
local IR_PROVISIONAL,IR_TRUNCATED,IR_EMPTY=20707,20708,20709
local IR_MESSAGE=20702
function model.new(ROWS,LO,HI,SLIDE_US)
	local function number(id)
		local n=state.number(id)
		return type(n)=='number' and n>=0 and n<2147483647 and n or 0
	end
	local me_index,scanned=nil,0
	local function find_self(total)
		if me_index then return end
		local stop=math.min(total,scanned+500)
		while scanned<stop do
			scanned=scanned+1
			local e=state.ir_ranking_entry(scanned)
			if e and e.is_self then me_index=scanned return end
		end
	end
	local function ahead_of(total,ex,ratio)
		local lo,hi=0,total
		while lo<hi do
			local mid=math.floor((lo+hi+1)/2)
			if math.floor(state.ir_ranking_entry(mid).ex_score*ratio)>ex then lo=mid else hi=mid-1 end
		end
		return lo
	end
	local RIVALS=2*ROWS+2
	local rows={}
	for i=1,RIVALS do rows[i]={used=false,pos=0,from=0,to=0,start=0,data={}} end
	local me={used=true,pos=0,from=0,to=0,start=0,data={name='YOU',rank=1,pace=0,diff=0}}
	rows[RIVALS+1]=me
	local now,last_key,last_score,first=nil,nil,nil,true
	local counted,last_list=0,nil
	local option=skin_config and skin_config.option or {}
	local hold=option['Battle Royale Update']==EVERY_NOTE and 0 or HOLD_US
	local last_above,last_start=0,1
	local list_key=nil
	local next_score,live_rank=nil,nil
	local ahead={}
	local version=0
	local function check_list(total)
		local key=total..':'..tostring(state.option(IR_READY))..':'..tostring(state.option(IR_PROVISIONAL))
		local moved=false
		if me_index then
			local e=state.ir_ranking_entry(me_index)
			moved=not (e and e.is_self)
		end
		if key==list_key and not moved then return end
		list_key=key
		me_index,scanned=nil,0
		version=version+1
		for i=1,RIVALS do rows[i].used=false end
		last_key,last_score,first=nil,nil,true
		last_above,last_start=0,1
	end
	local function retarget(row,to,t)
		if row.to~=to then row.from,row.to,row.start=row.pos,to,t end
	end
	local function free_row()
		local best=nil
		for i=1,RIVALS do
			local r=rows[i]
			if not r.used then return r end
			if r.leaving and (not best or r.start<best.start) then best=r end
		end
		return best
	end
	local function recount(total,ex,ratio,t)
		local above=ahead_of(total,ex,ratio)
		local rivals=total
		if me_index then
			rivals=total-1
			if me_index<=above then above=above-1 end
		end
		local myrank=above+1
		local top=math.max(1,math.min(myrank-math.floor(ROWS/2),rivals+1-ROWS+1))
		local scroll=first and 0 or math.max(-ROWS,math.min(ROWS,last_start-top))
		local function rank_of(k,ahead) return k<=ahead and k or k+1 end
		local function fill(r,k,final)
			local pace=math.floor(final*ratio)
			r.data.rank,r.data.pace,r.data.diff=rank_of(k,above),pace,pace-ex
		end
		me.data.rank,me.data.pace=myrank,ex
		if first then me.pos,me.from,me.to=myrank-top,myrank-top,myrank-top
		else retarget(me,myrank-top,t) end
		local wanted={}
		for rank=top,math.min(rivals+1,top+ROWS-1) do
			if rank~=myrank then
				local k=rank<myrank and rank or rank-1
				wanted[(me_index and k>=me_index) and k+1 or k]={k=k,slot=rank-top}
			end
		end
		for i=1,RIVALS do
			local r=rows[i]
			if r.used then
				local w=wanted[r.index]
				local k=(me_index and r.index>me_index) and r.index-1 or r.index
				fill(r,k,r.final)
				if w then
					r.leaving=false
					retarget(r,w.slot,t)
					wanted[r.index]=nil
				else
					local out=r.to+scroll+rank_of(k,above)-rank_of(k,last_above)
					if out>=0 and out<ROWS then out=rank_of(k,above)<top and -1 or ROWS end
					r.leaving=true
					retarget(r,math.max(LO,math.min(HI,out)),t)
				end
			end
		end
		for index,w in pairs(wanted) do
			local r=free_row()
			if not r then break end
			local e=state.ir_ranking_entry(index)
			local enter=w.slot
			if not first then
				enter=w.slot-scroll-(rank_of(w.k,above)-rank_of(w.k,last_above))
				if scroll==0 and enter==w.slot then enter=w.slot<ROWS/2 and -1 or ROWS end
				enter=math.max(LO,math.min(HI,enter))
			end
			r.used,r.leaving,r.index,r.final=true,false,index,e.ex_score
			r.pos,r.from,r.to,r.start=enter,enter,w.slot,t
			r.data={name=e.name}
			fill(r,w.k,e.ex_score)
		end
		last_above,last_start=above,top
	end
	local function live(total,ex,ratio)
		local above,rivals=ahead_of(total,ex,ratio),total
		if me_index then
			rivals=total-1
			if me_index<=above then above=above-1 end
		end
		me.data.rank=above+1
		for i=1,RIVALS do
			local r=rows[i]
			if r.used then
				local k=(me_index and r.index>me_index) and r.index-1 or r.index
				r.data.rank=k<=above and k or k+1
				r.data.pace=math.floor(r.final*ratio)
				r.data.diff=r.data.pace-ex
			end
		end
		next_score,live_rank,ahead.rank=nil,nil,nil
		if rivals>0 then
			live_rank=above+1
			local function rival(k)
				if k<1 or k>rivals then return end
				local e=state.ir_ranking_entry((me_index and k>=me_index) and k+1 or k)
				if e then return ex-math.floor(e.ex_score*ratio),e.name end
			end
			local up,up_name=rival(above)
			local down,down_name=rival(above+1)
			next_score=(up and not (down and down<-up)) and up or down
			if up then ahead.rank,ahead.name,ahead.pace,ahead.top=above,up_name,ex-up,above==1
			elseif down then ahead.rank,ahead.name,ahead.pace,ahead.top=2,down_name,ex-down,true end
		end
	end
	local function update()
		local t=state.time()
		if t==now then return end
		now=t
		local total=state.ir_ranking_count()
		check_list(total)
		find_self(total)
		if me_index then
			for i=1,RIVALS do
				if rows[i].used and rows[i].index==me_index then rows[i].used=false;version=version+1 end
			end
		end
		local notes=number(106)
		local past=0
		for j=0,4 do past=past+state.judge(j) end
		past=math.min(past,notes)
		local ex=number(71)
		local key=ex..':'..past..':'..total..':'..tostring(me_index)
		me.data.pace=ex
		local list=total..':'..tostring(me_index)
		local due=last_key==nil or list~=last_list or t<counted or t-counted>=hold or (notes>0 and past>=notes)
		local ratio=notes>0 and past/notes or 0
		if key~=last_key and due then
			last_key,last_list,counted=key,list,t
			recount(total,ex,ratio,t)
			first=total==0
			version=version+1
		end
		if key~=last_score then live(total,ex,ratio);version=version+1 end
		last_score=key
		for i=1,RIVALS+1 do
			local r=rows[i]
			if r.used then
				local u=math.min(1,(t-r.start)/SLIDE_US)
				r.pos=r.from+(r.to-r.from)*(1-(1-u)^3)
				if r.leaving and u>=1 then r.used=false;version=version+1 end
			end
		end
	end
	local tick=state.once(function() update() return version end)
	local function status()
		local total=state.ir_ranking_count()
		local rivals=total>(me_index and 1 or 0)
		local message,badge='',''
		if state.option(IR_OFF) then
			message='IRは使っていません'
		elseif rivals then
			if state.option(IR_PROVISIONAL) then
				badge=state.option(IR_FAILED) and '仮の一覧（取得失敗）' or '仮の一覧（取得中）'
			elseif state.option(IR_TRUNCATED) then
				badge='一覧は一部のみ'
			end
		elseif state.option(IR_EMPTY) then
			message='記録はまだありません'
		elseif state.option(IR_LOADING) or state.option(IR_FAILED) then
			message=state.text(IR_MESSAGE) or ''
		elseif state.option(IR_READY) then
			message='ほかの記録はありません'
		end
		return message,badge
	end
	local function next_difference()
		tick()
		return next_score
	end
	local function my_rank()
		tick()
		return live_rank
	end
	local function above_me()
		tick()
		return ahead.rank and ahead or nil
	end
	return {above_me=above_me,next_difference=next_difference,my_rank=my_rank,rows=rows,me=me,rivals=RIVALS,update=update,tick=tick,status=status}
end
return model
