-- The symbol on the bar, there only while a drive is plugged in.

local function show(drives)
  local names = {}
  for _, drive in drives or {} do
    table.insert(names, drive.name)
  end
  barWidget.setVisible(#names > 0)
  barWidget.setGlyph("usb")
  barWidget.setTooltip(table.concat(names, ", "))
end

noctalia.state.watch("drives", show)
show(noctalia.state.get("drives"))

function onClick()
  noctalia.togglePanel("tenrin/drives:drives")
end
