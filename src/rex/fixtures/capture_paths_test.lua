-- run_capture is the production capture.lua wrapped in a function.
local results = {}
for _, case in ipairs({
    {visible = true, blob = false},
    {visible = false, blob = true},
    {visible = false, blob = false},
    {blob = false}, -- Unknown revision must also use the safe path.
}) do
    local blob = case.blob
    local calls = {}
    local mock = {args = {session_id = "s", block_id = "b", budget = 100, visible = case.visible}}
    mock.call = function(method, params)
        calls[#calls + 1] = method
        if method == "session.attach" then return {} end
        assert(params.session_id == "s" and params.block_id == "b")
        local args = params.args
        if method == "com.superlogical.terminal.format" then
            assert(args.area.from.tag == "active")
            assert(args.area.from.x == 0 and args.area.from.y == 0)
            assert(args.format == "vt" and args.trim and args.max_bytes == 100)
            if blob then return {id = "blob", total = 120} end
            return {content = (case.visible and "" or "history\n") .. "screen 1\nscreen 2\n"}
        elseif method == "com.superlogical.terminal.size" then
            assert(blob or not case.visible, "visible-screen path must skip size")
            return {rows = 2}
        elseif method == "com.superlogical.terminal.blob_read" then
            assert(blob and args.id == "blob" and args.max_bytes == 100)
            if args.offset == 20 then return {data = "cut line\nscreen 1\n", eof = false} end
            assert(args.offset == 38)
            return {data = "screen 2\n", eof = true}
        end
        error("unexpected capture method " .. method)
    end
    local capture = run_capture(mock)
    assert(capture.rows == ((case.visible and not blob) and 0 or 2),
        "old/unknown server inline replies need row trimming")
    results[#results + 1] = {capture = capture, calls = calls}
end
return results
