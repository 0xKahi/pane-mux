-- run_capture is the production capture.lua wrapped in a function.
local results = {}
for _, blob in ipairs({false, true}) do
    local calls = {}
    local mock = {args = {session_id = "s", block_id = "b", budget = 100}}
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
            return {content = "screen 1\nscreen 2\n"}
        elseif method == "com.superlogical.terminal.size" then
            assert(blob, "visible-screen path must skip size")
            return {rows = 2}
        elseif method == "com.superlogical.terminal.blob_read" then
            assert(blob and args.id == "blob" and args.max_bytes == 100)
            if args.offset == 20 then return {data = "cut line\nscreen 1\n", eof = false} end
            assert(args.offset == 38)
            return {data = "screen 2\n", eof = true}
        end
        error("unexpected capture method " .. method)
    end
    results[#results + 1] = {capture = run_capture(mock), calls = calls}
end
return results
