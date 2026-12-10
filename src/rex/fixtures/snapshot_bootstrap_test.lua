-- Confirmed with rex api list --json: attached_sessions entries have
-- {session = {session_id, label}, view = {...}}, ordered as requested.
-- Unknown/destroying sessions are omitted. The mock also covers older APIs.
local results = {}
for _, mode in ipairs({"bootstrap", "error", "nil", "scalar", "empty"}) do
    local fallback = mode ~= "bootstrap"
    local calls = {}
    local listed = {
        {session_id = "second", label = "Second"},
        {session_id = "vanished", label = "Gone"},
        {session_id = "first", label = "First"},
    }
    if mode == "empty" then listed = {} end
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
            if mode == "error" then error("unknown method") end
            if mode == "nil" then return nil end
            if mode == "scalar" then return true end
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
    local snapshot = run_snapshot(mock)
    if mode == "empty" then
        assert(#calls == 1 and calls[1] == "session.list", "empty list must skip bootstrap")
        assert(#snapshot.sessions == 0)
    end
    results[#results + 1] = {snapshot = snapshot, calls = calls}
end
return results
