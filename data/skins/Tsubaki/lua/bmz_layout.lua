local layout={}
function layout.get(side, enabled, options)
	local near=enabled and options['Graph Position']==996
	local monitor=require('lua.bmz_monitor').layout(side,enabled,near)
	if monitor then return monitor end
	return {
		center=(enabled and (near and 480 or 63) or 271)*(side=='1p' and 1 or -1),
		graph=side=='1p' and (near and 541 or 1502) or (near and 961 or 0)
	}
end
return layout
