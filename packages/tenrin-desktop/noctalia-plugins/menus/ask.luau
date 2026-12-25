-- Runs tenrin-controls for the pages. `read` gives back what it says as a
-- table; `change` gives back whether it worked, and why not.

local ask = {}

function ask.read(words, got)
  local command = { "tenrin-controls" }
  for _, word in words do
    table.insert(command, word)
  end
  noctalia.runAsync(command, function(said)
    local answer = if said.exitCode == 0 then noctalia.json.decode(said.stdout) else nil
    if answer then
      got(answer)
    end
  end, 20000)
end

function ask.change(words, done)
  local command = { "tenrin-controls" }
  for _, word in words do
    table.insert(command, word)
  end
  noctalia.runAsync(command, function(said)
    local line = noctalia.string.trim(said.stdout or "")
    if line == "ok" then
      done(true)
    else
      done(false, if said.timedOut then "It took too long to answer." else (line:gsub("^error ", "")))
    end
  end, 60000)
end

return ask
