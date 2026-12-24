-- 根据未闭合层级输出中文直角引号。
-- 仅接管中文标点、半角状态下的 { 和 }；其余情况交还后续 processor。

-- librime/rime/processor.h: kAccepted = 1, kNoop = 2.
-- Standalone Rabbit module; no Wanxiang runtime dependency.
local ACCEPTED = 1
local NOOP = 2
local M = {}

local OPEN_KEY = 0x7B  -- {
local CLOSE_KEY = 0x7D -- }

local OPEN_TO_CLOSE = {
    ["「"] = "」",
    ["『"] = "』",
}

local NAVIGATION_KEYS = {
    [0xFF50] = true, -- Home
    [0xFF51] = true, -- Left
    [0xFF52] = true, -- Up
    [0xFF53] = true, -- Right
    [0xFF54] = true, -- Down
    [0xFF55] = true, -- Page Up
    [0xFF56] = true, -- Page Down
    [0xFF57] = true, -- End
    [0xFF58] = true, -- Begin
}

local TOKENS = { "「", "」", "『", "』" }

local function clear_state(env)
    env.quote_stack = {}
    env.quote_last_action = nil
end

local function apply_text(env, text)
    if not text or text == "" then return end

    local pos = 1
    while pos <= #text do
        local next_pos, next_token
        for _, token in ipairs(TOKENS) do
            local found = string.find(text, token, pos, true)
            if found and (not next_pos or found < next_pos) then
                next_pos = found
                next_token = token
            end
        end
        if not next_token then break end

        local close = OPEN_TO_CLOSE[next_token]
        if close then
            env.quote_stack[#env.quote_stack + 1] = close
        elseif env.quote_stack[#env.quote_stack] == next_token then
            env.quote_stack[#env.quote_stack] = nil
        end
        pos = next_pos + #next_token
    end
end

local function undo_last_action(env, ctx)
    local action = env.quote_last_action
    if not action or ctx:is_composing() then return end

    local history = ctx.commit_history
    local latest = history and history:latest_text() or ""
    if latest ~= action.symbol then return end

    if action.kind == "open" then
        if env.quote_stack[#env.quote_stack] == action.close then
            env.quote_stack[#env.quote_stack] = nil
        end
    elseif action.kind == "close" then
        env.quote_stack[#env.quote_stack + 1] = action.close
    end
    env.quote_last_action = nil
end

function M.init(env)
    clear_state(env)
    env.quote_was_composing = env.engine.context:is_composing()
    env.quote_commit_pending = false
    env.quote_commit_connection = env.engine.context.commit_notifier:connect(function(ctx)
        apply_text(env, ctx:get_commit_text())
        env.quote_last_action = nil
        -- Context:Commit() 会在通知提交后调用 Clear()；标记这次空状态
        -- 属于正常提交，而不是宿主切换到了新的输入上下文。
        env.quote_commit_pending = true
    end)
    env.quote_update_connection = env.engine.context.update_notifier:connect(function(ctx)
        local composing = ctx:is_composing()
        if not composing then
            if env.quote_commit_pending then
                env.quote_commit_pending = false
            elseif not env.quote_was_composing then
                -- 小狼毫会在输入上下文切换时清空 composition。若清空前后
                -- 都没有组合输入，这是 Lua 能观察到的“新输入框”信号。
                clear_state(env)
            end
        end
        env.quote_was_composing = composing
    end)
end

function M.fini(env)
    if env.quote_commit_connection then
        env.quote_commit_connection:disconnect()
        env.quote_commit_connection = nil
    end
    if env.quote_update_connection then
        env.quote_update_connection:disconnect()
        env.quote_update_connection = nil
    end
    env.quote_stack = nil
    env.quote_last_action = nil
    env.quote_was_composing = nil
    env.quote_commit_pending = nil
end

function M.func(key, env)
    if key:release() then return NOOP end

    local ctx = env.engine.context
    local keycode = key.keycode

    if keycode == 0xFF08 then -- BackSpace
        undo_last_action(env, ctx)
        return NOOP
    end

    -- 移动宿主光标后，Rime 无法读取新位置之前的文本，旧栈不再可信。
    if NAVIGATION_KEYS[keycode] and not ctx:is_composing() then
        clear_state(env)
        return NOOP
    end

    -- 无组合时按 Escape，可手动清除因鼠标移动等原因失真的状态。
    if keycode == 0xFF1B and not ctx:is_composing() then
        clear_state(env)
        return NOOP
    end

    if keycode ~= OPEN_KEY and keycode ~= CLOSE_KEY then
        return NOOP
    end
    if key:ctrl() or key:alt() or key:super() then
        return NOOP
    end
    if ctx:get_option("ascii_mode")
        or ctx:get_option("ascii_punct")
        or ctx:get_option("full_shape") then
        return NOOP
    end

    -- 与原生 punctuator 一致：有组合时先提交当前候选，再输出标点。
    if ctx:is_composing() then ctx:commit() end

    local symbol
    if keycode == OPEN_KEY then
        local depth = #env.quote_stack
        symbol = depth % 2 == 0 and "「" or "『"
        local close = OPEN_TO_CLOSE[symbol]
        env.quote_stack[#env.quote_stack + 1] = close
        env.quote_last_action = { kind = "open", symbol = symbol, close = close }
    else
        local close = env.quote_stack[#env.quote_stack]
        if close then
            env.quote_stack[#env.quote_stack] = nil
            symbol = close
            env.quote_last_action = { kind = "close", symbol = symbol, close = close }
        else
            symbol = "」"
            env.quote_last_action = { kind = "none", symbol = symbol }
        end
    end

    env.engine:commit_text(symbol)
    return ACCEPTED
end

return M
