-- Read-only Rex agent snapshot for `rex do -e <code> --json`; unset REX_SESSION,
-- REX_BLOCK, and REX_CLIENT in the child.
-- Enumerates all sessions, windows (tabs), and tiled/floating layers (including
-- minimized floats) with terminal process trees and OSC 7501 program_status records.

local listed = rex.call("session.list").sessions or {}
local ids = {}
for _, session in ipairs(listed) do
    ids[#ids + 1] = session.session_id
end
if #ids == 0 then
    return {sessions = {}}
end

local ok, bootstrap = pcall(rex.call, "session.bootstrap", {
    event_scope = "session", attach_session_ids = ids,
})
local attached = {}
if ok and type(bootstrap) == "table" then
    attached = bootstrap.attached_sessions or {}
else
    for _, session in ipairs(listed) do
        local found, reply = pcall(rex.call, "session.attach", {session_id = session.session_id})
        if found and type(reply) == "table" and type(reply.view) == "table" then
            attached[#attached + 1] = {session = session, view = reply.view}
        end
    end
end

local function copy_proc(p)
    if type(p) ~= "table" then
        return nil
    end
    return {
        pid = p.pid,
        name = p.name,
        argv0 = p.argv0,
        path = p.path,
        invoked_path = p.invoked_path,
        script = p.script,
        cwd = p.cwd,
    }
end

local sessions = {}
for _, item in ipairs(attached) do
    local session = item.session
    local view = item.view
    local windows = {}
    for _, window in ipairs(view.windows or {}) do
        local layers = {}
        for _, layer in ipairs(window.layers or {}) do
            local blocks = {}
            for _, block in ipairs(layer.blocks or {}) do
                local entry = {
                    block_id = block.block_id,
                    label = block.label,
                    flavor = block.flavor,
                    creator_name = block.creator_name,
                    owner = block.owner,
                }
                if block.creator_name == "com.superlogical.terminal" then
                    local pok, proc = pcall(rex.call, "com.superlogical.terminal.process", {
                        session_id = session.session_id,
                        block_id = block.block_id,
                    })
                    if pok and type(proc) == "table" then
                        local ancestors = {}
                        for _, anc in ipairs(proc.ancestors or {}) do
                            local copied = copy_proc(anc)
                            if copied ~= nil then
                                ancestors[#ancestors + 1] = copied
                            end
                        end
                        entry.process = {
                            foreground = copy_proc(proc.foreground),
                            child = copy_proc(proc.child),
                            ancestors = ancestors,
                        }
                    end

                    local sok, status = pcall(rex.call, "com.superlogical.terminal.program_status", {
                        session_id = session.session_id,
                        block_id = block.block_id,
                    })
                    if sok and type(status) == "table" then
                        local records = {}
                        for _, rec in ipairs(status.records or {}) do
                            if type(rec) == "table" then
                                local owner = nil
                                if type(rec.owner) == "table" then
                                    owner = {
                                        pid = rec.owner.pid,
                                        name = rec.owner.name,
                                    }
                                end
                                records[#records + 1] = {
                                    id = rec.id,
                                    state = rec.state,
                                    app = rec.app,
                                    effective_app = rec.effective_app,
                                    kind = rec.kind,
                                    msg = rec.msg,
                                    title = rec.title,
                                    progress = rec.progress,
                                    updated_at = rec.updated_at,
                                    owner = owner,
                                }
                            end
                        end
                        entry.program_status = {records = records}
                    end
                end
                blocks[#blocks + 1] = entry
            end
            layers[#layers + 1] = {
                layer_id = layer.layer_id,
                kind = layer.kind,
                state = layer.state,
                blocks = blocks,
            }
        end
        windows[#windows + 1] = {
            window_id = window.window_id,
            label = window.label,
            focused_block_id = window.focused_block_id,
            layers = layers,
        }
    end
    sessions[#sessions + 1] = {
        session_id = session.session_id,
        label = view.label,
        active_window_id = view.active_window_id,
        windows = windows,
    }
end
return {sessions = sessions}
