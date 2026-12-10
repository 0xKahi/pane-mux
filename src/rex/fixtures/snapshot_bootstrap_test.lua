-- Confirmed with rex api list --json: attached_sessions entries have
-- {session = {session_id, label}, view = {...}}, ordered as requested.
-- Unknown/destroying sessions are omitted. The mock also covers older APIs.
local results = {}
for _, fallback in ipairs({false, true}) do
    local calls = {}
    local listed = {
        {session_id = "second", label = "Second"},
        {session_id = "vanished", label = "Gone"},
        {session_id = "first", label = "First"},
    }
    local function view(id)
        return {session_id = id, label = id, active_window_id = "w-" .. id, windows = {
            {window_id = "w-" .. id, layers = {{kind = "tiled", blocks = {
                {block_id = "b-" .. id, creator_name = "com.superlogical.terminal", label = "shell"},
                {block_id = "t-" .. id, creator_name = "com.superlogical.tunnel", label = "tunnel"},
            }}}},
        }}
    end
    local mock = {}
    mock.call = function(method, params)
        calls[#calls + 1] = method
        if method == "session.list" then return {sessions = listed} end
        if method == "session.bootstrap" then
            assert(params.event_scope == "session")
            assert(#params.attach_session_ids == 3)
            for i, session in ipairs(listed) do
                assert(params.attach_session_ids[i] == session.session_id)
            end
            if fallback then error("unknown method") end
            return {attached_sessions = {
                {session = listed[1], view = view("second")},
                {session = listed[3], view = view("first")},
            }}
        end
        if method == "session.attach" then
            assert(fallback, "bootstrap must avoid individual attaches")
            if params.session_id == "vanished" then error("session not found") end
            return {view = view(params.session_id)}
        end
        if method == "com.superlogical.terminal.process" then
            assert(params.block_id:sub(1, 2) == "b-")
            if params.session_id == "first" then error("block vanished") end
            return {foreground = {name = "vim"}}
        end
        error("unexpected snapshot method " .. method)
    end
    results[#results + 1] = {snapshot = run_snapshot(mock), calls = calls}
end
return results
