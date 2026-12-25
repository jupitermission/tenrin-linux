-- Listens to tenrin-drives, which speaks only when a drive comes or goes.
-- Mounts what is new, and does what the panel asks. There is no timer here.

local seen = {}      -- volumes already mounted once, so an ejected one stays away
local busy = {}      -- drives being ejected
local before = {}    -- the drives there were last time
local asleep = false -- sleeping can make a drive vanish and come back

local function run(what, path, done)
  -- The path goes into a command line, so only a plain device name will do.
  if not path:match("^/dev/[%w/_-]+$") then
    return
  end
  -- A stream, as finishing a big copy can take longer than runAsync allows.
  noctalia.runStream(`tenrin-drives {what} {path}`, function(line)
    done(line == "ok", (line:gsub("^error ", "")))
  end)
end

local function publish(drives)
  for _, drive in drives do
    drive.busy = busy[drive.path] == true
  end
  noctalia.state.set("drives", drives)
end

local function mount(volume, drive)
  run("mount", volume.path, function(ok, why)
    if ok then
      noctalia.notify(`{volume.name} is ready`, "Click the drive on the top bar to open or eject it.")
    else
      noctalia.notifyError(`{volume.name} couldn't be opened`, why)
    end
  end)
end

local function changed(now)
  local there, volumes = {}, {}
  for _, drive in now.drives do
    there[drive.path] = true
    for _, volume in drive.volumes do
      volumes[volume.path] = true
      if not seen[volume.path] and not volume.locked then
        seen[volume.path] = true
        if volume.mount == "" then
          mount(volume, drive)
        end
      end
    end
  end
  for path in seen do
    if not volumes[path] then
      seen[path] = nil
    end
  end
  for _, drive in before do
    if not there[drive.path] then
      local open = false
      for _, volume in drive.volumes do
        open = open or volume.mount ~= ""
      end
      if open and not busy[drive.path] and not now.let_go and not asleep then
        noctalia.notifyError(`{drive.name} was unplugged without ejecting`,
          "Anything still being copied to it may be damaged. Eject it first next time.")
      end
      busy[drive.path] = nil
    end
  end
  before = now.drives
  publish(before)
end

noctalia.state.watch("eject", function(ask)
  for _, drive in before do
    if ask and drive.path == ask.path and not busy[drive.path] then
      busy[drive.path] = true
      publish(before)
      run("eject", drive.path, function(ok, why)
        busy[drive.path] = nil
        publish(before)
        if ok then
          noctalia.notify(`You can unplug {drive.name}`, "Everything is saved to it.")
        else
          noctalia.notifyError(`Don't unplug {drive.name} yet`, why)
        end
      end)
    end
  end
end)

function onSuspend()
  asleep = true
end

function onResume()
  -- Time for the drives to come back.
  noctalia.runAsync({ "sleep", "15" }, function()
    asleep = false
  end, 20000)
end

noctalia.runStream("tenrin-drives watch", function(line)
  local now = noctalia.json.decode(line)
  if now then
    changed(now)
  end
end)
