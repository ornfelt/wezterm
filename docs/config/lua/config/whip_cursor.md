---
tags:
  - appearance
  - mouse
---
# `whip_cursor`

!!! note
    This option and the [ToggleWhipCursor](../keyassignment/ToggleWhipCursor.md)
    key assignment are **not** part of upstream wezterm; they only exist in this
    fork. See [Sharing a config with a stock wezterm](#sharing-a-config-with-a-stock-wezterm)
    below before you put them in a `wezterm.lua` that both builds read.

A whip that hangs from the mouse pointer, just for fun, with physics modelled
on [OpenWhip](https://github.com/GitFrog1111/OpenWhip): a verlet rope with a
stiff handle, a tapering lash and a popper at the tip, drawn as an outlined tube
in gruvbox dark colours by default.

The whip is never shown until you bring it out with the
[ToggleWhipCursor](../keyassignment/ToggleWhipCursor.md) key assignment, which
has no default binding. Press it again and the whip falls away. While it is out:

* it follows the mouse pointer, which it replaces. It is put away while the
  pointer is outside the window, and comes back out where the pointer comes
  in; that is also where it first appears when you bring it out with the
  pointer elsewhere;
* a left click cracks it: the whip winds up and lashes out, and the crack lands
  on the small aim marker a whip length away from the handle. The lash hangs
  and strikes to the left of the handle, or to the right with
  `side = 'Right'`. Near the edge of the window the whip switches hands so the
  strike stays on screen, and switches back once there is room again;
* a right click swaps the lash over to the other side of the handle, and keeps
  it there, as the [SwapWhipCursorSide](../keyassignment/SwapWhipCursorSide.md)
  key assignment does;
* flicking the mouse fast enough cracks it as well, wherever the tip is.

The whip is per window: bringing it out in one window leaves the others alone.

Where the whip cracks, the text is knocked about: a shock wave runs out from the
impact, sending each character off in a direction of its own and spinning it,
and they spring back with a wobble while the nearest ones glow and cool down.
Sparks fly, and a ring spreads out from the impact.

Hits stack. Crack the whip on, or near, the spot it just hit and the hit is
stronger, wider and lasts longer, the text glows hotter (yellow, orange, then
red) and from the third level on the whole area shakes.

All of this is drawn by wezterm alone. Nothing is sent to the pane: the program
running in it, be it a shell, tmux, vim or Claude Code, never sees the clicks
the whip takes or the text moving about, and works the same in every pane and
in the scrollback. The left and right clicks the whip takes are not passed on to
wezterm's own mouse handling either, so selecting text with the mouse waits
until the whip is put away; the middle button and the wheel work as usual, and
so does the right button with `right_click_swaps_side = false`.

## Options

The defaults suit a gruvbox dark color scheme; an empty table is enough:

```lua
config.whip_cursor = {}
```

Sizes are in pixels at 96 dpi and scale with the window's dpi.

* `length` - rest length of the whole whip, handle included. Defaults to `300`.
* `segments` - how many points make up the rope; more is smoother and floppier.
  Defaults to `24`.
* `thickness` - width of the rope's dark core at the handle end. Defaults to `5`.
* `tip_thickness` - width of the core at the tip. Defaults to `2.5`.
* `outline_thickness` - width of the light outline on either side of the core;
  `0` draws the core alone. Defaults to `1.75`.
* `outline_color` - colour of the outline along the lash. Defaults to `#ebdbb2`.
* `core_color` - colour of the rope's core. Defaults to `#1d2021`.
* `handle_color` - colour of the outline around the handle. Defaults to
  `#d79921`.
* `tip_color` - colour of the popper at the tip, which flashes when it cracks.
  Defaults to `#fe8019`.
* `aim_color` - colour of the marker showing where a click strike will land.
  Defaults to `#8ec07c`.
* `show_aim` - show that marker. Defaults to `true`.
* `aim_at_pointer` - land click strikes on the mouse pointer itself and hold the
  whip off to the side, rather than holding the handle at the pointer and
  landing the strike a whip length away. Defaults to `false`.
* `hide_mouse_pointer` - hide the mouse pointer while the whip is out, so that
  the handle takes its place. Ignored with `aim_at_pointer`, which needs the
  pointer to aim with. On macOS the pointer can only be hidden until the mouse
  next moves, so there it keeps showing up as you move the whip. Defaults to
  `true`.
* `side` - which side of the handle the lash hangs and strikes to, `'Right'` or
  `'Left'`. Near the edge of the window the whip still goes over to the other
  side for as long as the strike would not fit. A right click or
  [SwapWhipCursorSide](../keyassignment/SwapWhipCursorSide.md) swaps it until
  wezterm is restarted or this option is changed. Defaults to `'Left'`.
* `right_click_swaps_side` - a right click while the whip is out swaps it over
  to the other side of the handle, instead of being passed on as usual.
  Defaults to `true`.
* `gravity` - gravity in OpenWhip's units, pixels per frame squared at 60 frames
  per second. Defaults to `1.2`.
* `damping` - fraction of its velocity the rope keeps per 60 fps frame, `0` to
  `1`; lower settles sooner. Defaults to `0.96`.
* `stiffness_iterations` - constraint passes per physics step; more is a stiffer
  rope that stretches less on a fast flick. Defaults to `12`.
* `flick_cracks` - crack whenever a flick of the mouse whips the tip faster than
  `crack_speed`, the way OpenWhip does, not only on click. Defaults to `true`.
* `crack_speed` - tip speed, in pixels per second, of such a flick. Defaults to
  `6000`.
* `strike_duration_ms` - how long a click strike takes from wind up to crack.
  Defaults to `240`.
* `hit_radius_cells` - radius of the text a single hit shakes up, in cell widths.
  Defaults to `7`.
* `hit_strength_cells` - how far a single hit knocks the characters nearest to
  it, in cell widths. Defaults to `1.1`.
* `hit_duration_ms` - how long the text keeps wobbling after a single hit.
  Defaults to `1300`.
* `scramble` - `0` knocks every character straight away from the hit; towards
  `1` each one is sent its own way. Defaults to `0.45`.
* `spin_degrees` - how far the characters nearest to a single hit spin. Defaults
  to `45`.
* `max_stack` - how many levels hits can stack up to. Defaults to `6`.
* `stack_gain` - extra strength (and spin) each stack level adds, as a fraction
  of a single hit. Defaults to `0.5`.
* `stack_window_ms` - how long after a hit another one nearby still stacks onto
  it. Defaults to `1500`.
* `heat_colors` - colours the hit text glows in, from the first stack level on;
  the last one is used for every level beyond the list. Defaults to
  `{ '#fabd2f', '#fe8019', '#fb4934' }`.
* `sparks` - throw sparks, a flash and a shock ring from every hit. Defaults to
  `true`.
* `brush` - let the lash nudge the text it sweeps across quickly, as well as the
  text it cracks on. Defaults to `true`.

A longer, heavier whip that lands where you point, and hits hard:

```lua
config.whip_cursor = {
  length = 420,
  thickness = 5,
  aim_at_pointer = true,
  hit_strength_cells = 1.2,
  spin_degrees = 60,
}
```

The whip is animated at up to [max_fps](max_fps.md) frames per second while it,
or anything it hit, is moving, focused window or not, and costs nothing once it
has been put away and the text has settled.

## Sharing a config with a stock wezterm

An upstream wezterm rejects config keys and key assignments it doesn't know
about. This fork sets `wezterm.has_whip_cursor`, which is simply `nil` on a
stock build, so guard both with it:

```lua
local wezterm = require 'wezterm'

if wezterm.has_whip_cursor then
  config.whip_cursor = {}
  table.insert(config.keys, {
    key = 'w',
    mods = 'CTRL|SHIFT|ALT',
    action = wezterm.action.ToggleWhipCursor,
  })
end
-- Added later than the rest of the whip, so it has a guard of its own
if wezterm.has_action 'SwapWhipCursorSide' then
  table.insert(config.keys, {
    key = 'q',
    mods = 'CTRL|SHIFT|ALT',
    action = wezterm.action.SwapWhipCursorSide,
  })
end
```
