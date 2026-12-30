local index = require('lua.data.asset_index')
local M = {}
function M.path(name)
	local key = name
	if key:sub(1, 15) == 'assets/private/' then key = key:sub(16) end
	local p = index[key]
	if not p then error('asset not found: ' .. tostring(name), 2) end
	return p
end
return M
