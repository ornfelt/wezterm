# `SwapWhipCursorSide`

!!! note
    This key assignment is **not** part of upstream wezterm; it only exists in
    this fork, and only in builds made after it was added there. Other builds
    reject it, so guard it with `wezterm.has_action('SwapWhipCursorSide')` in a
    config that they read too.

Swaps the lash of the [whip cursor](../config/whip_cursor.md) over to the other
side of its handle, so that it hangs and strikes to the right instead of the
left, or the other way round. A right click does the same while the whip is
out, unless `right_click_swaps_side` is turned off.

The whip stays on its new side: that is the side it comes out on from then on,
and the side it goes back to after the edge of the window pushed it over, until
wezterm is restarted or the `side` option is changed. Swapped near the edge of
the window, where there is no room for a strike on the other side, the whip
waits until there is. With the whip put away, it swaps the side it will come out
on.

```lua
local wezterm = require 'wezterm'

config.keys = {}
if wezterm.has_action 'SwapWhipCursorSide' then
  table.insert(config.keys, {
    key = 'q',
    mods = 'CTRL|SHIFT|ALT',
    action = wezterm.action.SwapWhipCursorSide,
  })
end
```

See also: [whip_cursor](../config/whip_cursor.md),
[ToggleWhipCursor](ToggleWhipCursor.md).
