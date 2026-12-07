# `ToggleWhipCursor`

!!! note
    This key assignment is **not** part of upstream wezterm; it only exists in
    this fork. A stock build rejects it, so guard it with
    `wezterm.has_whip_cursor` in a config that both builds read.

Brings out the [whip cursor](../config/whip_cursor.md): a whip that follows the
mouse pointer and cracks on left click, knocking the text it hits about. Toggling
it again puts the whip away. It is purely visual: nothing is sent to the pane.

```lua
local wezterm = require 'wezterm'

config.keys = {}
if wezterm.has_whip_cursor then
  table.insert(config.keys, {
    key = 'w',
    mods = 'CTRL|SHIFT|ALT',
    action = wezterm.action.ToggleWhipCursor,
  })
end
```

See also: [whip_cursor](../config/whip_cursor.md),
[SwapWhipCursorSide](SwapWhipCursorSide.md).
