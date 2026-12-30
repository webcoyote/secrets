-- is-remote.lua: a Rex script that tells direnv whether you're working from a
-- remote device where Touch ID can't reach you. The .envrc block that
-- `secrets envrc` prints reloads when it changes, with SECRETS_CACHE=remote:
-- see "Working from a phone or another device" in README.md.
--
-- It keeps ${XDG_CONFIG_HOME:-.config}/direnv/lib/is-remote.sh up to
-- date and exports OP_BIOMETRIC_UNLOCK_ENABLED=0 when the client that last
-- took over the terminal is a phone or tablet, else 1.
-- direnv sources that file before every .envrc, and 1Password's op reads the
-- variable. An .envrc that watches the file reloads when it changes, which is
-- only when the value does.
--

local clients = {}
local last_active_client = nil

-- direnv sources $XDG_CONFIG_HOME/direnv/lib/*.sh (default ~/.config) before
-- every .envrc, so this sets OP_BIOMETRIC_UNLOCK_ENABLED for 1Password's op:
-- 0 when the active client is a phone or tablet, where Touch ID can't reach
-- the user, else 1.
local config_home = os.getenv("XDG_CONFIG_HOME")
if not config_home or config_home == "" then
  config_home = os.getenv("HOME") .. "/.config"
end
local lib_dir = config_home .. "/direnv/lib"
local state_file = lib_dir .. "/is-remote.sh"
-- Not *.sh, so direnv never sources a half-written file
local temp_file = state_file .. ".tmp"
-- What was last written to state_file: nil until the first write
local written = nil

-- Why the file isn't written: to Rex's log, and appended to ~/is-remote.log
-- (in ~, which always exists: Rex's log can be hard to find)
local log_file = os.getenv("HOME") .. "/is-remote.log"
local function log(msg)
  msg = os.date("%Y-%m-%d %H:%M:%S ") .. "is-remote.lua: " .. msg
  print(msg)
  local f = io.open(log_file, "a")
  if f then
    f:write(msg, "\n")
    f:close()
  end
end

-- Whether DIR is a directory. Not os.rename(dir, dir): Rex's Lua runs on Go,
-- whose rename refuses an existing directory.
local function is_dir(dir)
  local f = io.open(dir .. "/.", "r")
  if f then f:close() end
  return f ~= nil
end

-- Create DIR and its parents. Plain Lua can't, so this runs mkdir with Rex's
-- rex.exec.start, which returns a handle; wait() gives {ok, code, stdout, stderr}.
local function mkdir_p(dir)
  if is_dir(dir) then return end
  local ok, result = pcall(function()
    return rex.exec.start({ "mkdir", "-p", dir }):wait()
  end)
  if not ok then
    log("can't run mkdir -p " .. dir .. ": " .. tostring(result))
  elseif type(result) ~= "table" or not result.ok then
    log("mkdir -p " .. dir .. " failed: " .. tostring(type(result) == "table" and result.stderr or result))
  end
end

mkdir_p(lib_dir)

local function is_remote(c)
  if not c then return false end
  -- In your logs, iPhone connects via tailscale (node=iphone-13-pro) while Mac is kind=peer (unix)
  local haystack = string.lower(table.concat({
    tostring(c.kind or ""),
    tostring(c.listener or ""),
    tostring(c.node or ""),
    tostring(c.client or ""),
    tostring(c.label or ""),
    tostring(c.platform or ""),
    tostring(c.info and c.info.platform or ""),
  }, " "))
  return haystack:find("tailscale", 1, true) ~= nil
      or haystack:find("iphone", 1, true) ~= nil
      or haystack:find("ipad", 1, true) ~= nil
      or haystack:find("ios", 1, true) ~= nil
      or haystack:find("android", 1, true) ~= nil
end

local json_escapes = {
  ['"'] = '\\"', ["\\"] = "\\\\", ["\b"] = "\\b", ["\f"] = "\\f",
  ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t",
}

local function write_state()
  local enabled = is_remote(clients[last_active_client]) and "0" or "1"
  local text = "# Written by rex's is-remote.lua: 0 when on a phone or tablet\n"
    .. "export OP_BIOMETRIC_UNLOCK_ENABLED=" .. enabled .. "\n"
  -- Only when it changes: .envrc files watch it, and direnv reloads on writes
  if text == written then return end
  -- Again if it failed before (it may have finished in the background since)
  mkdir_p(lib_dir)
  -- Write a temporary file, then rename it: direnv sees the old file or the new
  local f, open_err = io.open(temp_file, "w")
  if not f then
    log("can't write " .. temp_file .. ": " .. tostring(open_err))
    return
  end
  f:write(text)
  f:close()
  local renamed, rename_err = os.rename(temp_file, state_file)
  if renamed then
    written = text
  else
    log("can't rename " .. temp_file .. " to " .. state_file .. ": " .. tostring(rename_err))
  end
end

local function refresh_clients()
  local res = rex.call("client.list")
  if res and res.clients then
    clients = {}
    for _, c in ipairs(res.clients) do
      local cid = c.id or c.client_id
      if cid then
        clients[cid] = c
      end
    end
    write_state()
  end
end

refresh_clients()

rex.on("client_joined", function(ctx, ev)
  refresh_clients()
end)

rex.on("client_left", function(ctx, ev)
  local cid = ev.client_id or ev.id
  if cid then
    clients[cid] = nil
    if last_active_client == cid then
      last_active_client = nil
    end
  end
  write_state()
end)

-- Fires whenever terminal ownership changes (take / disown)
rex.on("terminal.size_changed", function(ctx, ev)
  if type(ev.owner) == "string" then
    if not clients[ev.owner] then refresh_clients() end
    last_active_client = ev.owner
    write_state()
  end
end)
