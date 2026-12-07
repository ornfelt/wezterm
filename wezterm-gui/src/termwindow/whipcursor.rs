//! OpenWhip style whip cursor.
//!
//! The whip is a Verlet rope: a chain of points that each keep the velocity
//! they had last step, pulled down by gravity and held together by distance
//! constraints that are relaxed a number of times per step. The first point is
//! pinned to the handle, which follows the mouse pointer, and the first couple
//! of links are posed along a handle angle that leans with the pointer's
//! movement. Bend limits keep the handle end stiff and leave the tip floppy.
//! All of that, and the tuning, follows OpenWhip (github.com/GitFrog1111/OpenWhip).
//!
//! OpenWhip only cracks when a flick of the mouse whips the tip fast enough.
//! That is kept, and a click adds a scripted strike on top: the handle winds
//! up and swings forward while the rope is unrolled from the handle towards the
//! target, so the tip arrives last and cracks on the spot the aim marker shows.
//! The physics keeps running underneath, so the loose end trails into the
//! rolling loop a real whip makes, and the rope falls back naturally afterwards.
//!
//! OpenWhip's numbers are per animation frame at 60 frames per second; they are
//! converted to a fixed physics rate here so the rope behaves the same whatever
//! frame rate the window is drawn at.

use config::{WhipCursor, WhipCursorSide};
use std::f32::consts::PI;
use std::time::Instant;

/// OpenWhip's tuning is per animation frame at this rate
const REFERENCE_HZ: f32 = 60.;
/// Fixed physics rate. It is well above the frame rate, so no two frames ever
/// draw the rope in the same state, and fast flicks stay well resolved.
const STEP_HZ: f32 = 240.;
const STEP_SECONDS: f32 = 1. / STEP_HZ;
/// The fraction of an OpenWhip frame that a single physics step covers
const STEP_FRAMES: f32 = REFERENCE_HZ / STEP_HZ;
/// Never simulate more than this many steps (100ms) in one go, so a frame
/// that comes late does not turn into a burst of catch-up work
const MAX_STEPS_PER_ADVANCE: u32 = 24;
/// Sizes in the config are in pixels at this dpi
const BASE_DPI: f32 = 96.;

/// The rope needs a few points to bend at all; past this it is just slower
const MIN_POINTS: usize = 4;
const MAX_POINTS: usize = 96;
/// The last link is this fraction of the first one's length
const TAPER: f32 = 0.6;
/// No link may stretch past this ratio of its rest length, whatever the speed
const MAX_STRETCH_RATIO: f32 = 1.2;
/// OpenWhip drops a despawned whip with slightly lighter gravity
const DROP_GRAVITY_RATIO: f32 = 0.95 / 1.2;
/// A dropped whip falls with at least this gravity, in OpenWhip's units, so
/// that it leaves even with no gravity configured, and is gone after this
/// long whatever happens
const MIN_DROP_GRAVITY: f32 = 0.5;
const DROP_SECONDS: f32 = 3.;
/// Once every point of a dropped whip is this far below the window it is gone
const DROP_MARGIN: f32 = 60.;

/// Resting direction of the handle, in radians: up and to the right
const BASE_TARGET_ANGLE: f32 = -1.12;
/// How much the pointer's movement, in pixels per 60 fps frame, leans the handle
const AIM_BY_MOUSE_X: f32 = 0.4;
const AIM_BY_MOUSE_Y: f32 = 0.2;
/// The handle never leans further than this from its resting direction
const AIM_CLAMP: f32 = 2.0;
/// OpenWhip's handle spring (0.7) times its angular damping (0.078): the
/// fraction of the way to its target the handle turns per 60 fps frame
const HANDLE_FOLLOW_PER_FRAME: f32 = 0.7 * 0.078;
/// How many links from the handle are posed along the handle direction; these
/// make up the handle itself and are drawn thicker
const BASE_POSE_LINKS: usize = 2;
const BASE_POSE_STIFF_START: f32 = 0.9;
const BASE_POSE_STIFF_END: f32 = 0.8;
/// Maximum angle between two links, near the handle and near the tip
const HANDLE_MAX_BEND_DEG: f32 = 16.;
const TIP_MAX_BEND_DEG: f32 = 130.;
/// How strongly a joint bent past its limit is pulled back
const BEND_RIGIDITY_START: f32 = 0.8;
const BEND_RIGIDITY_END: f32 = 0.12;
/// Velocity kept, and tangential velocity kept, when a point hits the window edge
const WALL_BOUNCE: f32 = 0.42;
const WALL_FRICTION: f32 = 0.86;

/// Minimum time between two cracks
const CRACK_COOLDOWN_SECONDS: f32 = 0.2;
/// A freshly spawned whip swings into shape fast enough to crack and to brush
/// the text; neither counts until the spawn arc has played out, so bringing
/// the whip out never hits anything by itself
const SPAWN_SETTLE_SECONDS: f32 = 0.6;
/// The spawn arc, as fractions of the whip length (OpenWhip: 260 and 185 px
/// for a whip of about 540 px)
const SPAWN_ARC_WIDTH: f32 = 0.48;
const SPAWN_ARC_HEIGHT: f32 = 0.34;
/// The spawn arc rises over the first three quarters of a half turn
const SPAWN_ARC_TURN: f32 = 0.75;

/// The wind up takes this fraction of a strike, the lash the rest
const WINDUP_FRACTION: f32 = 0.3;
/// Where the handle is drawn back to during the wind up: up and behind it
const WINDUP_ANGLE: f32 = -2.3;
/// The handle finishes swinging forward this far into the lash, so that it is
/// already pointing at the target while the rope unrolls along it
const SWING_FRACTION: f32 = 0.35;
/// The unrolling front accelerates as it travels: front = length * v^this
const FRONT_ACCELERATION: f32 = 1.6;
/// Guidance ramps up over this fraction of the whip length behind the front
const GUIDE_BAND: f32 = 0.25;
/// How far a guided point is pulled onto the strike line per step, at the
/// start of the lash and at its end
const GUIDE_STRENGTH_START: f32 = 0.35;
const GUIDE_STRENGTH_END: f32 = 0.9;
/// The whip is held straight for a moment after it cracks, so the extended
/// whip is actually seen before it falls back
const CRACK_HOLD_SECONDS: f32 = 0.03;
/// How long the popper glows after a crack
const CRACK_FLASH_SECONDS: f32 = 0.14;
/// Clicks made during a strike are queued, but only this many
const MAX_QUEUED_STRIKES: u8 = 2;
/// Strike directions to try, in the whip's own frame (radians, positive is
/// below the horizontal) in order of preference; the first that keeps the
/// target (or with `aim_at_pointer`, the handle) inside the window wins
const STRIKE_ANGLES: [f32; 8] = [0.42, 0.2, 0.65, 0.0, 0.9, -0.25, -0.55, 1.2];
/// Keep aim targets at least this far inside the window, in pixels at 96 dpi
const AIM_MARGIN: f32 = 8.;
/// Pushed over to the other side by the edge of the window, the whip goes back
/// to its own side once that has this much room to spare, as a fraction of the
/// whip length, so that it does not keep changing hands at the edge
const SIDE_RETURN_SLACK: f32 = 0.15;
/// How fast the aim turns towards a new direction, per second
const AIM_SMOOTHING_PER_SECOND: f32 = 14.;

/// Below this speed, in pixels per second at 96 dpi, a point counts as still
const REST_SPEED: f32 = 4.;
/// The rope has to be still for this long before animation frames stop
const REST_HOLD_SECONDS: f32 = 0.3;
/// A rope that never quite comes to rest (many segments jitter) stops being
/// animated this long after the pointer last moved or the whip last struck;
/// it carries on from where it was as soon as there is something to do
const QUIET_SECONDS: f32 = 4.;
/// A rope that drifts this many pixels (at 96 dpi) within the window below
/// is visibly moving, and keeps being animated however long nothing else
/// happens. Jitter goes back and forth, and drifts well under this (a rope of
/// the most segments about 1.5 px).
const VISIBLE_DRIFT_PIXELS: f32 = 4.;
const DRIFT_WINDOW_SECONDS: f32 = 0.25;
/// Coming back into the window within this many pixels (at 96 dpi) of where
/// the pointer left it, the whip carries on where it was instead of being
/// brought out afresh. Windows reports the pointer as leaving when it only
/// moves onto the window's own title bar buttons.
const REENTRY_KEEP_PIXELS: f32 = 48.;

/// A point moving faster than this, in pixels per second at 96 dpi, nudges the
/// text it passes over
const BRUSH_SPEED: f32 = 3200.;
/// The same point does not nudge the text again until this much later
const BRUSH_INTERVAL_SECONDS: f32 = 0.06;
/// Only the outer part of the lash, from this fraction of its points on,
/// brushes the text; the handle end never moves that fast on its own
const BRUSH_FROM_FRACTION: f32 = 0.4;

/// Window area the whip lives in, in window pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub width: f32,
    pub height: f32,
    pub dpi: f32,
}

impl Bounds {
    fn scale(&self) -> f32 {
        if self.dpi > 0. {
            self.dpi / BASE_DPI
        } else {
            1.
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrackKind {
    /// A click strike landing on its target
    Strike,
    /// A flick of the mouse whipping the tip past the crack speed
    Flick,
}

/// The whip cracked here, travelling in direction `dir`
#[derive(Clone, Copy, Debug)]
pub struct Crack {
    pub pos: (f32, f32),
    pub dir: (f32, f32),
    pub kind: CrackKind,
}

/// Part of the lash swept quickly across this point
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub pos: (f32, f32),
    pub dir: (f32, f32),
}

#[derive(Default, Debug)]
pub struct WhipEvents {
    pub cracks: Vec<Crack>,
    pub brushes: Vec<Brush>,
}

/// What there is to draw this frame
pub struct WhipGeometry<'a> {
    /// The rope's points, from the handle to the tip, in window pixels
    pub points: &'a [(f32, f32)],
    /// How many links from the handle make up the handle itself
    pub handle_links: usize,
    /// Where a click strike would land, if the marker should be shown
    pub aim: Option<(f32, f32)>,
    /// 1 right after a crack, fading to 0
    pub tip_flash: f32,
    /// Window dpi relative to 96 dpi
    pub scale: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Off,
    Out,
    /// Toggled off: falling out of the window, the way OpenWhip drops it
    Dropping,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    x: f32,
    y: f32,
    px: f32,
    py: f32,
    /// Simulation time this point last brushed the text
    last_brush: f32,
}

impl Node {
    fn at(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            px: x,
            py: y,
            last_brush: f32::NEG_INFINITY,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Strike {
    elapsed: f32,
    duration: f32,
    /// +1 strikes to the right of the handle, -1 to the left
    side: f32,
    /// Handle direction when the strike began
    start_angle: f32,
    /// Unit vector from the handle to the target
    dir: (f32, f32),
    cracked: bool,
}

impl Strike {
    fn crack_time(&self) -> f32 {
        self.duration
    }

    fn end_time(&self) -> f32 {
        self.duration + CRACK_HOLD_SECONDS
    }
}

pub struct WhipCursorState {
    phase: Phase,
    nodes: Vec<Node>,
    /// Rest length of each link, in window pixels
    rest: Vec<f32>,
    /// Distance along the rope at rest from the handle to each point
    arc: Vec<f32>,
    /// Rest length of the whole rope
    total: f32,
    /// What the rest lengths were computed from: points, length, scale, and
    /// whether the handle hangs back from the pointer
    layout: (usize, f32, f32, bool),
    /// Where the mouse pointer is, in window pixels
    pointer: Option<(f32, f32)>,
    /// Set while the pointer is outside the window; the whip is put away
    hidden: bool,
    pointer_moved: bool,
    /// Where the handle was pinned as of the last step
    pinned: (f32, f32),
    /// Direction the handle points in, radians
    handle_angle: f32,
    /// +1 when the whip strikes to the right of the handle, -1 to the left
    side: f32,
    /// The side the whip belongs on, and goes back to whenever the edge of
    /// the window pushed it over: the configured side, until it is swapped
    preferred_side: f32,
    /// The configured side as last seen, so that changing it in the config
    /// wins over an earlier swap
    configured_side: f32,
    /// Unit vector from the handle to where a strike would land, eased
    aim_dir: (f32, f32),
    strike: Option<Strike>,
    queued_strikes: u8,
    /// Seconds simulated since the whip was spawned
    sim_time: f32,
    last_crack: f32,
    /// Simulation time not yet covered by a whole step
    carry: f32,
    last_advance: Option<Instant>,
    flash: f32,
    still_for: f32,
    /// Seconds simulated since the pointer last moved or a strike ended
    quiet_for: f32,
    /// When the whip was dropped, in simulated seconds
    dropped_at: f32,
    /// Where every point was at the start of the current step
    before: Vec<(f32, f32)>,
    /// Where every point was at the start of the current drift window, and
    /// how far into that window the simulation is
    drift_mark: Vec<(f32, f32)>,
    drift_age: f32,
}

impl WhipCursorState {
    pub fn new() -> Self {
        let side = side_sign(WhipCursorSide::default());
        Self {
            phase: Phase::Off,
            nodes: Vec::new(),
            rest: Vec::new(),
            arc: Vec::new(),
            total: 0.,
            layout: (0, 0., 0., false),
            pointer: None,
            hidden: false,
            pointer_moved: false,
            pinned: (0., 0.),
            handle_angle: world_angle(BASE_TARGET_ANGLE, side),
            side,
            preferred_side: side,
            configured_side: side,
            aim_dir: world_dir(STRIKE_ANGLES[0], side),
            strike: None,
            queued_strikes: 0,
            sim_time: 0.,
            last_crack: f32::NEG_INFINITY,
            carry: 0.,
            last_advance: None,
            flash: 0.,
            still_for: 0.,
            quiet_for: 0.,
            dropped_at: 0.,
            before: Vec::new(),
            drift_mark: Vec::new(),
            drift_age: 0.,
        }
    }

    /// Whether the whip is out, ie toggled on; it may still be put away
    /// while the pointer is outside the window
    pub fn is_out(&self) -> bool {
        self.phase == Phase::Out
    }

    /// Whether clicks belong to the whip rather than the terminal
    pub fn takes_clicks(&self) -> bool {
        self.phase == Phase::Out
    }

    /// Whether the OS mouse pointer should be hidden in favour of the whip
    pub fn hides_pointer(&self, config: &WhipCursor) -> bool {
        self.phase == Phase::Out
            && !self.hidden
            && config.hide_mouse_pointer
            && !config.aim_at_pointer
    }

    /// Bring the whip out at the pointer, or drop it if it is already out
    pub fn toggle(&mut self, config: &WhipCursor, bounds: Bounds, now: Instant) {
        self.sync_side(config);
        match self.phase {
            Phase::Off | Phase::Dropping => {
                let at = self
                    .pointer
                    .unwrap_or((bounds.width / 2., bounds.height / 2.));
                self.pointer = Some(at);
                self.hidden = false;
                // Out on its own side, whichever side the edge of the window
                // pushed it to last time
                self.side = self.preferred_side;
                self.spawn(config, bounds, at);
                self.last_advance = Some(now);
            }
            Phase::Out => {
                self.strike = None;
                self.queued_strikes = 0;
                if self.hidden || self.nodes.is_empty() {
                    // Nothing on screen to drop
                    self.phase = Phase::Off;
                    self.nodes.clear();
                } else {
                    self.phase = Phase::Dropping;
                    self.dropped_at = self.sim_time;
                    self.last_advance = Some(now);
                }
            }
        }
    }

    /// Swap the whip over to the other side of the handle from where it is
    /// seen, and make that its own side: the side it comes out on, and goes
    /// back to after the edge of the window pushed it over. Put away, it is
    /// the side it will come out on that is swapped.
    pub fn swap_side(&mut self, config: &WhipCursor) {
        self.sync_side(config);
        let shown = self.phase == Phase::Out && !self.hidden && !self.nodes.is_empty();
        let from = if shown {
            self.side
        } else {
            self.preferred_side
        };
        self.preferred_side = -from;
        if shown {
            if !self.is_animating() {
                // Waking up from rest: do not replay the time spent resting
                self.restart_clock();
            }
            // The aim and the handle swing over on the next frames, unless
            // there is no room on that side; a strike under way finishes on
            // the side it began on
            self.side = -from;
            self.still_for = 0.;
            self.quiet_for = 0.;
        }
    }

    /// Pick up a change of the configured side, which wins over an earlier swap
    fn sync_side(&mut self, config: &WhipCursor) {
        let configured = side_sign(config.side);
        if configured != self.configured_side {
            self.configured_side = configured;
            self.preferred_side = configured;
            // A whip that is out swings over to it
            self.still_for = 0.;
            self.quiet_for = 0.;
        }
    }

    /// The mouse pointer moved to `pos`, in window pixels
    pub fn set_pointer(&mut self, config: &WhipCursor, bounds: Bounds, pos: (f32, f32)) {
        let moved = self.pointer != Some(pos);
        if moved && self.phase == Phase::Out && !self.hidden && !self.is_animating() {
            // Waking up from rest: do not replay the time spent resting
            self.restart_clock();
        }
        let left_at = self.pointer;
        if moved {
            self.pointer_moved = true;
        }
        self.pointer = Some(pos);
        if self.hidden {
            self.hidden = false;
            if self.phase == Phase::Out {
                let near = left_at.map_or(false, |at| {
                    (pos.0 - at.0).hypot(pos.1 - at.1) <= REENTRY_KEEP_PIXELS * bounds.scale()
                });
                if !near || self.nodes.is_empty() {
                    // Coming back into the window elsewhere: start afresh at
                    // the pointer rather than dragging the rope in from
                    // where it was left
                    self.spawn(config, bounds, pos);
                }
                // Either way, do not count the time spent outside
                self.restart_clock();
            }
        }
    }

    /// The mouse pointer left the window. The whip is put away as it is, and
    /// stands still (a strike too) until the pointer comes back: near where
    /// it left, the whip carries on, elsewhere it is brought out afresh.
    pub fn pointer_left(&mut self) {
        if self.phase == Phase::Out {
            self.hidden = true;
        }
    }

    /// Left click: crack the whip at the aim target
    pub fn strike(&mut self, config: &WhipCursor, bounds: Bounds) {
        if self.phase != Phase::Out || self.hidden || self.nodes.is_empty() {
            return;
        }
        if !self.is_animating() {
            // Waking up from rest: the strike starts now, with its wind up,
            // not as far into it as the whip has been resting
            self.restart_clock();
        }
        if self.strike.is_some() {
            self.queued_strikes = (self.queued_strikes + 1).min(MAX_QUEUED_STRIKES);
            return;
        }
        self.begin_strike(config, bounds);
    }

    /// Have the next advance start the clock rather than catch up with it
    fn restart_clock(&mut self) {
        self.last_advance = None;
        self.carry = 0.;
    }

    /// Whether the next frame will look any different from this one
    pub fn is_animating(&self) -> bool {
        match self.phase {
            Phase::Off => false,
            Phase::Dropping => true,
            Phase::Out => {
                !self.hidden
                    && (self.strike.is_some()
                        || self.queued_strikes > 0
                        || self.pointer_moved
                        || self.flash > 0.
                        || (self.still_for < REST_HOLD_SECONDS && self.quiet_for < QUIET_SECONDS))
            }
        }
    }

    /// What to draw, if anything
    pub fn geometry<'a>(
        &self,
        config: &WhipCursor,
        bounds: Bounds,
        scratch: &'a mut Vec<(f32, f32)>,
    ) -> Option<WhipGeometry<'a>> {
        let visible = match self.phase {
            Phase::Off => false,
            Phase::Out => !self.hidden,
            Phase::Dropping => true,
        };
        if !visible || self.nodes.len() < 2 {
            return None;
        }
        scratch.clear();
        scratch.extend(self.nodes.iter().map(|n| (n.x, n.y)));
        let aim = if self.phase == Phase::Out
            && config.show_aim
            && !config.aim_at_pointer
            && self.strike.is_none()
        {
            Some(self.aim_target())
        } else {
            None
        };
        Some(WhipGeometry {
            points: scratch.as_slice(),
            handle_links: BASE_POSE_LINKS.min(self.nodes.len() - 1),
            aim,
            tip_flash: (self.flash / CRACK_FLASH_SECONDS).clamp(0., 1.),
            scale: bounds.scale(),
        })
    }

    /// Run the simulation up to `now`, reporting any cracks and brushes
    pub fn advance(&mut self, config: &WhipCursor, bounds: Bounds, now: Instant) -> WhipEvents {
        let mut events = WhipEvents::default();
        self.sync_side(config);

        let elapsed = self
            .last_advance
            .map(|last| now.saturating_duration_since(last).as_secs_f32())
            .unwrap_or(0.);
        self.last_advance = Some(now);

        if self.phase == Phase::Off || (self.phase == Phase::Out && self.hidden) {
            self.carry = 0.;
            self.pointer_moved = false;
            return events;
        }

        if self.layout != layout_key(config, bounds) {
            // The config or the dpi changed under us
            if self.phase == Phase::Dropping {
                // On its way out anyway
                self.phase = Phase::Off;
                self.nodes.clear();
                return events;
            }
            // Reshape the rope where the pointer is
            let at = self.pointer.unwrap_or(self.pinned);
            self.spawn(config, bounds, at);
        }

        self.carry += elapsed;
        let mut steps = (self.carry / STEP_SECONDS) as u32;
        if steps > MAX_STEPS_PER_ADVANCE {
            steps = MAX_STEPS_PER_ADVANCE;
            self.carry = 0.;
        } else {
            self.carry -= steps as f32 * STEP_SECONDS;
        }

        if self.phase == Phase::Out {
            self.update_aim(config, bounds, elapsed);
        }

        // The pointer only reports where it is now; spread the handle's
        // movement evenly over the steps, so that a fast flick is seen as one
        // rather than as a jump followed by standing still
        let from = self.pinned;
        let to = self.handle_target(config);
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let handle = (lerp(from.0, to.0, t), lerp(from.1, to.1, t));
            self.step(config, bounds, handle, &mut events);
            if self.phase == Phase::Off {
                break;
            }
        }

        if steps > 0 {
            // Only once the handle has been moved to the pointer; until then
            // there is still a frame to come
            self.pointer_moved = false;
        }
        events
    }

    fn spawn(&mut self, config: &WhipCursor, bounds: Bounds, at: (f32, f32)) {
        self.layout = layout_key(config, bounds);
        let points = self.layout.0;
        let links = points - 1;

        // Each link tapers from the first to TAPER times its length at the
        // tip; scale them all so that the whole rope has the configured length
        let shape: Vec<f32> = (0..links)
            .map(|i| 1. - (i as f32 / (points - 1) as f32) * (1. - TAPER))
            .collect();
        let shape_sum: f32 = shape.iter().sum();
        let length = config.length.max(1.) * bounds.scale();
        self.rest = shape.iter().map(|s| s * length / shape_sum).collect();
        self.arc = std::iter::once(0.)
            .chain(self.rest.iter().scan(0., |acc, len| {
                *acc += len;
                Some(*acc)
            }))
            .collect();
        self.total = length;

        self.phase = Phase::Out;
        self.strike = None;
        self.queued_strikes = 0;
        self.sim_time = 0.;
        self.last_crack = f32::NEG_INFINITY;
        self.carry = 0.;
        self.flash = 0.;
        self.still_for = 0.;
        self.quiet_for = 0.;
        self.drift_mark.clear();
        self.drift_age = 0.;
        self.handle_angle = world_angle(BASE_TARGET_ANGLE, self.side);

        let (side, angle) = self.choose_aim(config, bounds, at);
        self.side = side;
        self.aim_dir = world_dir(angle, side);
        let handle = if config.aim_at_pointer {
            (
                at.0 - self.aim_dir.0 * self.total,
                at.1 - self.aim_dir.1 * self.total,
            )
        } else {
            at
        };
        self.pinned = handle;
        self.handle_angle = world_angle(BASE_TARGET_ANGLE, self.side);

        // OpenWhip's spawn shape: a rising arc out to one side, which the
        // constraints then pull into a whip within the first few steps
        let arc_width = self.total * SPAWN_ARC_WIDTH;
        let arc_height = self.total * SPAWN_ARC_HEIGHT;
        self.nodes = (0..points)
            .map(|i| {
                let t = i as f32 / (points - 1) as f32;
                Node::at(
                    handle.0 + self.side * t * arc_width,
                    handle.1 - (t * PI * SPAWN_ARC_TURN).sin() * arc_height,
                )
            })
            .collect();
    }

    /// Where the handle should be pinned, given the pointer
    fn handle_target(&self, config: &WhipCursor) -> (f32, f32) {
        let pointer = self.pointer.unwrap_or(self.pinned);
        if config.aim_at_pointer {
            (
                pointer.0 - self.aim_dir.0 * self.total,
                pointer.1 - self.aim_dir.1 * self.total,
            )
        } else {
            pointer
        }
    }

    fn aim_target(&self) -> (f32, f32) {
        let handle = self.nodes.first().map_or(self.pinned, |n| (n.x, n.y));
        (
            handle.0 + self.aim_dir.0 * self.total,
            handle.1 + self.aim_dir.1 * self.total,
        )
    }

    /// Pick the side and direction to strike in for the pointer at `pointer`.
    /// The current side is kept while it has room, so the whip only swaps
    /// hands once it runs out of room, not as soon as the other side has more.
    /// Pushed off its own side, it goes back once there is room to spare there.
    fn choose_aim(&self, config: &WhipCursor, bounds: Bounds, pointer: (f32, f32)) -> (f32, f32) {
        let margin = AIM_MARGIN * bounds.scale();
        // How far `p` is outside the window, less `margin` all round and
        // `slack` more on the left and right
        let overshoot_by = |p: (f32, f32), slack: f32| -> f32 {
            let (left, right) = (margin + slack, bounds.width - margin - slack);
            let dx = (left - p.0).max(0.) + (p.0 - right).max(0.);
            let dy = (margin - p.1).max(0.) + (p.1 - (bounds.height - margin)).max(0.);
            dx + dy
        };
        let overshoot = |p: (f32, f32)| overshoot_by(p, 0.);
        // With aim_at_pointer the target is the pointer and it is the handle
        // that has to fit; otherwise the handle is the pointer and the target
        // has to fit
        let probe = |side: f32, angle: f32| -> (f32, f32) {
            let dir = world_dir(angle, side);
            if config.aim_at_pointer {
                (
                    pointer.0 - dir.0 * self.total,
                    pointer.1 - dir.1 * self.total,
                )
            } else {
                (
                    pointer.0 + dir.0 * self.total,
                    pointer.1 + dir.1 * self.total,
                )
            }
        };

        let slack = SIDE_RETURN_SLACK * self.total;
        let back = self.side != self.preferred_side
            && STRIKE_ANGLES
                .iter()
                .any(|&angle| overshoot_by(probe(self.preferred_side, angle), slack) <= 0.);
        let first = if back { self.preferred_side } else { self.side };

        let mut best = (first, STRIKE_ANGLES[0]);
        let mut best_overshoot = f32::INFINITY;
        for side in [first, -first] {
            for &angle in STRIKE_ANGLES.iter() {
                let miss = overshoot(probe(side, angle));
                if miss <= 0. {
                    return (side, angle);
                }
                if miss < best_overshoot {
                    best_overshoot = miss;
                    best = (side, angle);
                }
            }
        }
        best
    }

    fn update_aim(&mut self, config: &WhipCursor, bounds: Bounds, elapsed: f32) {
        if self.strike.is_some() {
            // The target is fixed for the duration of a strike
            return;
        }
        let pointer = match self.pointer {
            Some(pointer) => pointer,
            None => return,
        };
        let (side, angle) = self.choose_aim(config, bounds, pointer);
        self.side = side;
        let wanted = world_dir(angle, side);
        let ease = 1. - (-AIM_SMOOTHING_PER_SECOND * elapsed).exp();
        let mixed = (
            lerp(self.aim_dir.0, wanted.0, ease),
            lerp(self.aim_dir.1, wanted.1, ease),
        );
        let mixed = normalize(mixed);
        self.aim_dir = if mixed == (0., 0.) { wanted } else { mixed };
    }

    fn begin_strike(&mut self, config: &WhipCursor, bounds: Bounds) {
        if !config.aim_at_pointer {
            if let Some(pointer) = self.pointer {
                // Aim where the marker is heading, not where it is on its way
                // there, which may still be off the window. (Holding the whip
                // off to the side, the eased aim is what keeps the handle
                // from jumping, and the pointer it aims at is in the window.)
                let (side, angle) = self.choose_aim(config, bounds, pointer);
                self.side = side;
                self.aim_dir = world_dir(angle, side);
            }
        } else if self.aim_dir.0 * self.side < 0. {
            // The whip just changed hands and the eased aim still points the
            // old way: strike from the hand it points away from, or the swing
            // would go the long way round
            self.side = -self.side;
        }
        let duration = (config.strike_duration_ms as f32 / 1000.).max(STEP_SECONDS * 4.);
        self.strike = Some(Strike {
            elapsed: 0.,
            duration,
            side: self.side,
            start_angle: self.handle_angle,
            dir: self.aim_dir,
            cracked: false,
        });
        self.still_for = 0.;
    }

    fn step(
        &mut self,
        config: &WhipCursor,
        bounds: Bounds,
        handle: (f32, f32),
        events: &mut WhipEvents,
    ) {
        let scale = bounds.scale();
        let out = self.phase == Phase::Out;
        self.sim_time += STEP_SECONDS;

        if out {
            // The handle leans with the pointer's movement and springs back
            // to its resting direction; a strike drives it instead
            self.handle_angle = match &self.strike {
                Some(strike) => strike_handle_angle(strike),
                None => {
                    let moved = (
                        (handle.0 - self.pinned.0) / STEP_FRAMES,
                        (handle.1 - self.pinned.1) / STEP_FRAMES,
                    );
                    let lean = (moved.0 * self.side * AIM_BY_MOUSE_X + moved.1 * AIM_BY_MOUSE_Y)
                        .clamp(-AIM_CLAMP, AIM_CLAMP);
                    let target = world_angle(BASE_TARGET_ANGLE + lean, self.side);
                    let follow = 1. - (1. - HANDLE_FOLLOW_PER_FRAME).powf(STEP_FRAMES);
                    wrap_pi(self.handle_angle + wrap_pi(target - self.handle_angle) * follow)
                }
            };
            self.pinned = handle;
        }

        let gravity = if out {
            config.gravity
        } else {
            config.gravity.max(MIN_DROP_GRAVITY) * DROP_GRAVITY_RATIO
        } * scale
            * STEP_FRAMES
            * STEP_FRAMES;
        let damping = config.damping.clamp(0., 1.).powf(STEP_FRAMES);

        let tip_before = self.nodes.last().map(|n| (n.x, n.y));
        self.before.clear();
        self.before.extend(self.nodes.iter().map(|n| (n.x, n.y)));

        // Verlet integration; the handle is pinned unless the whip is dropping
        let first_free = if out { 1 } else { 0 };
        for node in self.nodes.iter_mut().skip(first_free) {
            let vx = (node.x - node.px) * damping;
            let vy = (node.y - node.py) * damping;
            node.px = node.x;
            node.py = node.y;
            node.x += vx;
            node.y += vy + gravity;
        }
        if out {
            self.nodes[0] = Node {
                last_brush: self.nodes[0].last_brush,
                ..Node::at(handle.0, handle.1)
            };
        }

        self.cap_stretch();
        if out {
            self.collide_walls(bounds);
            self.pose_handle();
            if let Some(strike) = self.strike {
                self.guide(&strike);
            }
        }

        for _ in 0..config.stiffness_iterations.max(1) {
            self.relax_links(out);
            self.limit_bends();
            if out {
                self.pose_handle();
            }
            self.cap_stretch();
            if out {
                self.collide_walls(bounds);
            }
        }

        if out {
            self.advance_strike(config, bounds, events);
            self.check_flick(config, scale, tip_before, events);
            if config.brush {
                self.check_brushes(scale, events);
            }
        }

        // How far the points really moved this step. Not x - px: the walls
        // write a bounced velocity into px, which a point resting against
        // one would keep reporting as movement forever.
        let fastest = self
            .nodes
            .iter()
            .zip(self.before.iter())
            .map(|(n, b)| (n.x - b.0).hypot(n.y - b.1))
            .fold(0., f32::max)
            * STEP_HZ;
        if fastest < REST_SPEED * scale && self.strike.is_none() {
            self.still_for += STEP_SECONDS;
        } else {
            self.still_for = 0.;
        }
        if self.pointer_moved || self.strike.is_some() {
            self.quiet_for = 0.;
        } else {
            self.quiet_for += STEP_SECONDS;
        }
        self.drift_age += STEP_SECONDS;
        if self.drift_age >= DRIFT_WINDOW_SECONDS || self.drift_mark.len() != self.nodes.len() {
            let drift = self
                .nodes
                .iter()
                .zip(self.drift_mark.iter())
                .map(|(n, m)| (n.x - m.0).hypot(n.y - m.1))
                .fold(0., f32::max);
            if drift >= VISIBLE_DRIFT_PIXELS * scale {
                // Still swinging, however long ago anything happened
                self.quiet_for = 0.;
            }
            self.drift_mark.clear();
            self.drift_mark
                .extend(self.nodes.iter().map(|n| (n.x, n.y)));
            self.drift_age = 0.;
        }
        self.flash = (self.flash - STEP_SECONDS).max(0.);

        if self.phase == Phase::Dropping {
            let floor = bounds.height + DROP_MARGIN * scale;
            if self.nodes.iter().all(|n| n.y > floor)
                || self.sim_time - self.dropped_at > DROP_SECONDS
            {
                self.phase = Phase::Off;
                self.nodes.clear();
            }
        }
    }

    /// Move the strike along, cracking when it reaches its target
    fn advance_strike(&mut self, config: &WhipCursor, bounds: Bounds, events: &mut WhipEvents) {
        let mut strike = match self.strike {
            Some(strike) => strike,
            None => return,
        };
        strike.elapsed += STEP_SECONDS;

        if !strike.cracked && strike.elapsed >= strike.crack_time() {
            strike.cracked = true;
            // The guidance has all but straightened the rope by now; put the
            // tip exactly on target so the hit lands where the marker was
            // The handle may have been carried off since the strike began,
            // taking the target with it; it still lands in the window
            let handle = (self.nodes[0].x, self.nodes[0].y);
            let margin = AIM_MARGIN * bounds.scale();
            let target = (
                (handle.0 + strike.dir.0 * self.total)
                    .clamp(margin, (bounds.width - margin).max(margin)),
                (handle.1 + strike.dir.1 * self.total)
                    .clamp(margin, (bounds.height - margin).max(margin)),
            );
            if let Some(tip) = self.nodes.last_mut() {
                tip.x = target.0;
                tip.y = target.1;
            }
            events.cracks.push(Crack {
                pos: target,
                dir: strike.dir,
                kind: CrackKind::Strike,
            });
            self.last_crack = self.sim_time;
            self.flash = CRACK_FLASH_SECONDS;
        }

        if strike.elapsed >= strike.end_time() {
            self.strike = None;
            if self.queued_strikes > 0 {
                self.queued_strikes -= 1;
                self.begin_strike(config, bounds);
            }
        } else {
            self.strike = Some(strike);
        }
    }

    fn check_flick(
        &mut self,
        config: &WhipCursor,
        scale: f32,
        tip_before: Option<(f32, f32)>,
        events: &mut WhipEvents,
    ) {
        if !config.flick_cracks || self.strike.is_some() {
            return;
        }
        let (tip, before) = match (self.nodes.last(), tip_before) {
            (Some(tip), Some(before)) => ((tip.x, tip.y), before),
            _ => return,
        };
        let travel = (tip.0 - before.0, tip.1 - before.1);
        let speed = travel.0.hypot(travel.1) * STEP_HZ;
        if speed > config.crack_speed * scale
            && self.sim_time >= SPAWN_SETTLE_SECONDS
            && self.sim_time - self.last_crack > CRACK_COOLDOWN_SECONDS
        {
            events.cracks.push(Crack {
                pos: tip,
                dir: normalize(travel),
                kind: CrackKind::Flick,
            });
            self.last_crack = self.sim_time;
            self.flash = CRACK_FLASH_SECONDS;
        }
    }

    fn check_brushes(&mut self, scale: f32, events: &mut WhipEvents) {
        if self.sim_time < SPAWN_SETTLE_SECONDS {
            return;
        }
        let threshold = BRUSH_SPEED * scale / STEP_HZ;
        let first = ((self.nodes.len() as f32 * BRUSH_FROM_FRACTION) as usize).max(1);
        let now = self.sim_time;
        for (node, before) in self.nodes.iter_mut().zip(self.before.iter()).skip(first) {
            let moved = (node.x - before.0, node.y - before.1);
            if moved.0.hypot(moved.1) > threshold && now - node.last_brush > BRUSH_INTERVAL_SECONDS
            {
                node.last_brush = now;
                events.brushes.push(Brush {
                    pos: (node.x, node.y),
                    dir: normalize(moved),
                });
            }
        }
    }

    /// Unroll the rope along the strike line, from the handle outwards. Points
    /// behind the unrolling front are pulled onto the line, the ones ahead of
    /// it are left to the physics, which drags them along behind the front.
    fn guide(&mut self, strike: &Strike) {
        let windup = strike.duration * WINDUP_FRACTION;
        if strike.elapsed < windup {
            return;
        }
        let lash = ((strike.elapsed - windup) / (strike.duration - windup)).clamp(0., 1.);
        let band = self.total * GUIDE_BAND;
        let front = (self.total + band) * lash.powf(FRONT_ACCELERATION);
        let strength = lerp(GUIDE_STRENGTH_START, GUIDE_STRENGTH_END, lash * lash);
        let handle = (self.nodes[0].x, self.nodes[0].y);

        // The handle links are posed by the handle angle instead
        for (node, arc) in self
            .nodes
            .iter_mut()
            .zip(self.arc.iter())
            .skip(BASE_POSE_LINKS + 1)
        {
            let behind = ((front - arc) / band).clamp(0., 1.);
            if behind <= 0. {
                continue;
            }
            let weight = strength * smoothstep(behind);
            let target = (handle.0 + strike.dir.0 * arc, handle.1 + strike.dir.1 * arc);
            node.x = lerp(node.x, target.0, weight);
            node.y = lerp(node.y, target.1, weight);
        }
    }

    /// OpenWhip's distance constraints; the pinned handle never moves
    fn relax_links(&mut self, pinned: bool) {
        for i in 0..self.nodes.len() - 1 {
            let (a, b) = (self.nodes[i], self.nodes[i + 1]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let dist = dx.hypot(dy).max(f32::EPSILON);
            let diff = (dist - self.rest[i]) / dist * 0.5;
            let (ox, oy) = (dx * diff, dy * diff);
            if i == 0 && pinned {
                self.nodes[1].x -= ox * 2.;
                self.nodes[1].y -= oy * 2.;
            } else {
                self.nodes[i].x += ox;
                self.nodes[i].y += oy;
                self.nodes[i + 1].x -= ox;
                self.nodes[i + 1].y -= oy;
            }
        }
    }

    /// Joints near the handle may only bend a little, joints near the tip a lot
    fn limit_bends(&mut self) {
        let count = self.nodes.len();
        if count < 3 {
            return;
        }
        for i in 1..count - 1 {
            let (a, b, c) = (self.nodes[i - 1], self.nodes[i], self.nodes[i + 1]);
            let v1 = (a.x - b.x, a.y - b.y);
            let v2 = (c.x - b.x, c.y - b.y);
            let l1 = v1.0.hypot(v1.1).max(f32::EPSILON);
            let l2 = v2.0.hypot(v2.1).max(f32::EPSILON);
            let n1 = (v1.0 / l1, v1.1 / l1);
            let n2 = (v2.0 / l2, v2.1 / l2);
            let angle = (n1.0 * n2.0 + n1.1 * n2.1).clamp(-1., 1.).acos();
            let t = i as f32 / (count - 2) as f32;
            let max_bend = lerp(HANDLE_MAX_BEND_DEG, TIP_MAX_BEND_DEG, t).to_radians();
            let bend = PI - angle;
            if bend <= max_bend {
                continue;
            }
            // Clamp to the maximum bend, keeping the side it bends to
            let cross = n1.0 * n2.1 - n1.1 * n2.0;
            let sign = if cross >= 0. { 1. } else { -1. };
            let target_angle = n1.1.atan2(n1.0) + sign * (PI - max_bend);
            let tx = b.x + target_angle.cos() * l2;
            let ty = b.y + target_angle.sin() * l2;
            let rigidity = lerp(BEND_RIGIDITY_START, BEND_RIGIDITY_END, t);
            let node = &mut self.nodes[i + 1];
            node.x = lerp(node.x, tx, rigidity);
            node.y = lerp(node.y, ty, rigidity);
        }
    }

    /// Hard cap on how far any link may stretch, so a fast whip does not
    /// rubber band
    fn cap_stretch(&mut self) {
        for i in 0..self.nodes.len() - 1 {
            let a = self.nodes[i];
            let b = &mut self.nodes[i + 1];
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let dist = dx.hypot(dy).max(f32::EPSILON);
            let max_len = self.rest[i] * MAX_STRETCH_RATIO;
            if dist > max_len {
                let k = max_len / dist;
                b.x = a.x + dx * k;
                b.y = a.y + dy * k;
            }
        }
    }

    /// Pose the handle links along the handle direction
    fn pose_handle(&mut self) {
        let dir = (self.handle_angle.cos(), self.handle_angle.sin());
        let guided = BASE_POSE_LINKS.min(self.nodes.len() - 1);
        for i in 1..=guided {
            let t = (i - 1) as f32 / (guided.max(2) - 1) as f32;
            let stiffness = lerp(BASE_POSE_STIFF_START, BASE_POSE_STIFF_END, t);
            let prev = self.nodes[i - 1];
            let len = self.rest[i - 1];
            let node = &mut self.nodes[i];
            node.x = lerp(node.x, prev.x + dir.0 * len, stiffness);
            node.y = lerp(node.y, prev.y + dir.1 * len, stiffness);
        }
    }

    /// The window edges slap the rope back, as the screen edges do in OpenWhip
    fn collide_walls(&mut self, bounds: Bounds) {
        for node in self.nodes.iter_mut().skip(1) {
            let mut vx = node.x - node.px;
            let mut vy = node.y - node.py;
            let mut hit = false;
            if node.x < 0. {
                node.x = 0.;
                if vx < 0. {
                    vx = -vx * WALL_BOUNCE;
                }
                vy *= WALL_FRICTION;
                hit = true;
            } else if node.x > bounds.width {
                node.x = bounds.width;
                if vx > 0. {
                    vx = -vx * WALL_BOUNCE;
                }
                vy *= WALL_FRICTION;
                hit = true;
            }
            if node.y < 0. {
                node.y = 0.;
                if vy < 0. {
                    vy = -vy * WALL_BOUNCE;
                }
                vx *= WALL_FRICTION;
                hit = true;
            } else if node.y > bounds.height {
                node.y = bounds.height;
                if vy > 0. {
                    vy = -vy * WALL_BOUNCE;
                }
                vx *= WALL_FRICTION;
                hit = true;
            }
            if hit {
                node.px = node.x - vx;
                node.py = node.y - vy;
            }
        }
    }
}

/// The handle direction over the course of a strike: drawn back during the
/// wind up, then swung forward onto the strike line early in the lash
fn strike_handle_angle(strike: &Strike) -> f32 {
    let u = strike.elapsed / strike.duration;
    if u < WINDUP_FRACTION {
        lerp_angle(
            strike.start_angle,
            world_angle(WINDUP_ANGLE, strike.side),
            ease_out(u / WINDUP_FRACTION),
        )
    } else {
        // Swing forward over the top: in the whip's own frame that is always
        // an increasing angle, from the wind up (behind and above) to the
        // strike line, which the short way round would not be for a strike
        // aimed steeply down
        let lash = (u - WINDUP_FRACTION) / (1. - WINDUP_FRACTION);
        let forward = strike.dir.1.atan2(strike.dir.0 * strike.side);
        let local = lerp(
            WINDUP_ANGLE,
            forward,
            ease_in_out((lash / SWING_FRACTION).min(1.)),
        );
        world_angle(local, strike.side)
    }
}

/// What the rope's shape and the handle's place depend on; when it changes
/// the whip is brought out afresh
fn layout_key(config: &WhipCursor, bounds: Bounds) -> (usize, f32, f32, bool) {
    (
        config.segments.clamp(MIN_POINTS, MAX_POINTS),
        config.length,
        bounds.scale(),
        config.aim_at_pointer,
    )
}

/// A side of the handle as +1 for the right, -1 for the left
fn side_sign(side: WhipCursorSide) -> f32 {
    match side {
        WhipCursorSide::Right => 1.,
        WhipCursorSide::Left => -1.,
    }
}

/// An angle in the whip's own frame, where positive x points away from the
/// hand it is held in, as an angle on screen
fn world_angle(local: f32, side: f32) -> f32 {
    if side >= 0. {
        local
    } else {
        wrap_pi(PI - local)
    }
}

fn world_dir(local: f32, side: f32) -> (f32, f32) {
    (local.cos() * side.signum(), local.sin())
}

fn wrap_pi(mut angle: f32) -> f32 {
    while angle > PI {
        angle -= 2. * PI;
    }
    while angle < -PI {
        angle += 2. * PI;
    }
    angle
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Turn from `a` to `b` the short way round
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap_pi(a + wrap_pi(b - a) * t)
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t) * (1. - t)
}

fn ease_in_out(t: f32) -> f32 {
    smoothstep(t)
}

fn normalize(v: (f32, f32)) -> (f32, f32) {
    let length = v.0.hypot(v.1);
    if length > f32::EPSILON {
        (v.0 / length, v.1 / length)
    } else {
        (0., 0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const BOUNDS: Bounds = Bounds {
        width: 1600.,
        height: 1000.,
        dpi: 96.,
    };
    const FRAME: Duration = Duration::from_micros(16_667);

    fn run(
        state: &mut WhipCursorState,
        config: &WhipCursor,
        now: &mut Instant,
        frames: usize,
    ) -> WhipEvents {
        let mut all = WhipEvents::default();
        for _ in 0..frames {
            *now += FRAME;
            let events = state.advance(config, BOUNDS, *now);
            all.cracks.extend(events.cracks);
            all.brushes.extend(events.brushes);
        }
        all
    }

    fn spawned(config: &WhipCursor, at: (f32, f32)) -> (WhipCursorState, Instant) {
        let mut state = WhipCursorState::new();
        let mut now = Instant::now();
        state.set_pointer(config, BOUNDS, at);
        state.toggle(config, BOUNDS, now);
        // Let it settle into its hanging pose
        run(&mut state, config, &mut now, 120);
        (state, now)
    }

    fn link_lengths(state: &WhipCursorState) -> Vec<f32> {
        state
            .nodes
            .windows(2)
            .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
            .collect()
    }

    #[test]
    fn bringing_the_whip_out_hits_nothing_by_itself() {
        let config = WhipCursor::default();
        let mut state = WhipCursorState::new();
        let mut now = Instant::now();
        state.set_pointer(&config, BOUNDS, (240., 140.));
        state.toggle(&config, BOUNDS, now);
        let mut events = run(&mut state, &config, &mut now, 15);
        // A small nudge while it is still swinging into shape
        state.set_pointer(&config, BOUNDS, (250., 150.));
        let more = run(&mut state, &config, &mut now, 165);
        events.cracks.extend(more.cracks);
        events.brushes.extend(more.brushes);
        assert!(events.cracks.is_empty(), "{:?}", events.cracks);
        assert!(events.brushes.is_empty(), "{:?}", events.brushes);
    }

    #[test]
    fn rest_lengths_add_up_to_the_configured_length() {
        let config = WhipCursor::default();
        let (state, _) = spawned(&config, (400., 300.));
        let sum: f32 = state.rest.iter().sum();
        assert!((sum - config.length).abs() < 0.01, "{}", sum);
        assert_eq!(state.nodes.len(), config.segments);
    }

    #[test]
    fn a_hanging_whip_settles_without_stretching() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        run(&mut state, &config, &mut now, 240);
        assert!(!state.is_animating(), "still moving after four seconds");
        for (len, rest) in link_lengths(&state).iter().zip(state.rest.iter()) {
            assert!((len / rest - 1.).abs() < 0.05, "{} vs {}", len, rest);
        }
        assert_eq!((state.nodes[0].x, state.nodes[0].y), (400., 300.));
    }

    #[test]
    fn a_click_strike_cracks_once_on_the_aim_marker() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        let mut scratch = vec![];
        let aim = state
            .geometry(&config, BOUNDS, &mut scratch)
            .and_then(|g| g.aim)
            .expect("aim marker shown");
        state.strike(&config, BOUNDS);
        let events = run(&mut state, &config, &mut now, 30);
        let strikes: Vec<_> = events
            .cracks
            .iter()
            .filter(|c| c.kind == CrackKind::Strike)
            .collect();
        assert_eq!(strikes.len(), 1, "{:?}", events.cracks);
        let hit = strikes[0].pos;
        assert!(
            (hit.0 - aim.0).hypot(hit.1 - aim.1) < 1.,
            "{:?} vs {:?}",
            hit,
            aim
        );
        // To the left of (the default side) and below the handle, a whip
        // length away
        assert!(hit.0 < 400. && hit.1 > 300.);
        let reach = (hit.0 - 400.).hypot(hit.1 - 300.);
        assert!((reach - config.length).abs() < 1., "{}", reach);
    }

    #[test]
    fn the_rope_is_nearly_straight_when_a_strike_cracks() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.strike(&config, BOUNDS);
        let mut straightness = None;
        for _ in 0..30 {
            now += FRAME;
            let events = state.advance(&config, BOUNDS, now);
            if !events.cracks.is_empty() {
                // Distance from the handle to the point halfway along the
                // rope, against half the rope's length
                let mid = state.nodes.len() / 2;
                let (h, m) = (state.nodes[0], state.nodes[mid]);
                straightness = Some((m.x - h.x).hypot(m.y - h.y) / state.arc[mid]);
                break;
            }
        }
        let straightness = straightness.expect("cracked");
        assert!(straightness > 0.9, "{}", straightness);
    }

    #[test]
    fn clicks_during_a_strike_are_queued() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.strike(&config, BOUNDS);
        state.strike(&config, BOUNDS);
        state.strike(&config, BOUNDS);
        state.strike(&config, BOUNDS);
        let events = run(&mut state, &config, &mut now, 60);
        let strikes = events
            .cracks
            .iter()
            .filter(|c| c.kind == CrackKind::Strike)
            .count();
        assert_eq!(strikes, 1 + MAX_QUEUED_STRIKES as usize);
    }

    #[test]
    fn the_whip_swaps_hands_near_the_left_edge() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (60., 300.));
        state.strike(&config, BOUNDS);
        let events = run(&mut state, &config, &mut now, 30);
        let hit = events.cracks.first().expect("cracked").pos;
        assert!(hit.0 > 60., "{:?}", hit);
        assert!(hit.0 >= 0. && hit.0 <= BOUNDS.width && hit.1 >= 0. && hit.1 <= BOUNDS.height);
    }

    #[test]
    fn aim_at_pointer_lands_the_strike_on_the_pointer() {
        let config = WhipCursor {
            aim_at_pointer: true,
            ..WhipCursor::default()
        };
        let (mut state, mut now) = spawned(&config, (800., 500.));
        state.strike(&config, BOUNDS);
        let events = run(&mut state, &config, &mut now, 30);
        let hit = events.cracks.first().expect("cracked").pos;
        assert!((hit.0 - 800.).hypot(hit.1 - 500.) < 2., "{:?}", hit);
    }

    #[test]
    fn a_fast_flick_cracks_and_a_slow_drag_does_not() {
        let config = WhipCursor::default();

        // Dragging the whip along at a walking pace
        let (mut state, mut now) = spawned(&config, (300., 500.));
        let mut cracks = 0;
        for i in 0..120 {
            now += FRAME;
            state.set_pointer(&config, BOUNDS, (300. + i as f32 * 5., 500.));
            cracks += state.advance(&config, BOUNDS, now).cracks.len();
        }
        assert_eq!(cracks, 0, "a slow drag cracked");

        // Whipping the handle back and forth hard
        let (mut state, mut now) = spawned(&config, (800., 500.));
        let mut cracks = 0;
        for i in 0..60 {
            now += FRAME;
            let x = if (i / 4) % 2 == 0 { 600. } else { 1000. };
            let y = if (i / 4) % 2 == 0 { 600. } else { 400. };
            state.set_pointer(&config, BOUNDS, (x, y));
            cracks += state.advance(&config, BOUNDS, now).cracks.len();
        }
        assert!(cracks > 0, "a hard flick did not crack");

        // ... unless flick cracks are turned off
        let quiet = WhipCursor {
            flick_cracks: false,
            ..WhipCursor::default()
        };
        let (mut state, mut now) = spawned(&quiet, (800., 500.));
        let mut cracks = 0;
        for i in 0..60 {
            now += FRAME;
            let x = if (i / 4) % 2 == 0 { 600. } else { 1000. };
            state.set_pointer(&quiet, BOUNDS, (x, 500.));
            cracks += state.advance(&quiet, BOUNDS, now).cracks.len();
        }
        assert_eq!(cracks, 0);
    }

    #[test]
    fn toggling_off_drops_the_whip_out_of_the_window() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        assert!(state.takes_clicks());
        state.toggle(&config, BOUNDS, now);
        assert!(!state.takes_clicks());
        assert!(state.is_animating());
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_animating());
        let mut scratch = vec![];
        assert!(state.geometry(&config, BOUNDS, &mut scratch).is_none());
    }

    #[test]
    fn leaving_the_window_puts_the_whip_away_and_coming_back_respawns_it() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.pointer_left();
        let mut scratch = vec![];
        assert!(state.geometry(&config, BOUNDS, &mut scratch).is_none());
        assert!(!state.is_animating());
        state.strike(&config, BOUNDS);
        assert!(run(&mut state, &config, &mut now, 30).cracks.is_empty());
        state.set_pointer(&config, BOUNDS, (900., 600.));
        assert_eq!((state.nodes[0].x, state.nodes[0].y), (900., 600.));
        assert!(state.is_animating());
    }

    #[test]
    fn nothing_goes_non_finite_in_a_tiny_window() {
        let config = WhipCursor::default();
        let tiny = Bounds {
            width: 4.,
            height: 4.,
            dpi: 0.,
        };
        let mut state = WhipCursorState::new();
        let mut now = Instant::now();
        state.set_pointer(&config, tiny, (2., 2.));
        state.toggle(&config, tiny, now);
        state.strike(&config, BOUNDS);
        for _ in 0..60 {
            now += FRAME;
            state.advance(&config, tiny, now);
        }
        assert!(state
            .nodes
            .iter()
            .all(|n| n.x.is_finite() && n.y.is_finite()));
    }
    #[test]
    fn a_whip_resting_against_the_window_edge_comes_to_rest() {
        let config = WhipCursor::default();
        for y in [BOUNDS.height - 120., BOUNDS.height - 50., 50., 10.] {
            let (mut state, mut now) = spawned(&config, (400., y));
            run(&mut state, &config, &mut now, 480);
            assert!(
                state.still_for >= REST_HOLD_SECONDS,
                "pointer at y={}: still for {}",
                y,
                state.still_for
            );
            assert!(!state.is_animating());
        }
    }

    #[test]
    fn a_rope_that_never_settles_stops_animating_once_nothing_happens() {
        let mut config = WhipCursor::default();
        config.segments = MAX_POINTS;
        let (mut state, mut now) = spawned(&config, (400., 300.));
        run(&mut state, &config, &mut now, 600);
        assert!(!state.is_animating());
        // and wakes up again as soon as the pointer moves
        state.set_pointer(&config, BOUNDS, (420., 300.));
        assert!(state.is_animating());
    }

    #[test]
    fn strikes_land_in_the_window_however_the_pointer_moves() {
        let config = WhipCursor::default();
        let inside = |c: &Crack| {
            c.pos.0 >= 0. && c.pos.0 <= BOUNDS.width && c.pos.1 >= 0. && c.pos.1 <= BOUNDS.height
        };

        // Clicking right after a move to the edge, before the aim caught up
        let (mut state, mut now) = spawned(&config, (600., 300.));
        state.set_pointer(&config, BOUNDS, (40., 300.));
        run(&mut state, &config, &mut now, 1);
        state.strike(&config, BOUNDS);
        let events = run(&mut state, &config, &mut now, 30);
        assert_eq!(events.cracks.len(), 1);
        assert!(inside(&events.cracks[0]), "{:?}", events.cracks[0]);

        // Moving towards a corner during the strike, and queued strikes
        let (mut state, mut now) = spawned(&config, (600., 300.));
        state.strike(&config, BOUNDS);
        state.strike(&config, BOUNDS);
        run(&mut state, &config, &mut now, 2);
        state.set_pointer(&config, BOUNDS, (40., 900.));
        let events = run(&mut state, &config, &mut now, 60);
        assert_eq!(events.cracks.len(), 2);
        for crack in &events.cracks {
            assert!(inside(crack), "{:?}", crack);
        }
    }

    #[test]
    fn the_handle_swings_forward_over_the_top_even_for_steep_strikes() {
        for side in [1., -1.] {
            for &angle in STRIKE_ANGLES.iter() {
                let strike = Strike {
                    elapsed: 0.,
                    duration: 0.24,
                    side,
                    start_angle: world_angle(BASE_TARGET_ANGLE, side),
                    dir: world_dir(angle, side),
                    cracked: false,
                };
                // In the whip's own frame the swing only ever turns one way,
                // and it passes straight up (-pi/2) on the way
                let local = |elapsed: f32| {
                    let world = strike_handle_angle(&Strike { elapsed, ..strike });
                    world_angle(world, side)
                };
                let windup_end = strike.duration * WINDUP_FRACTION;
                let samples: Vec<f32> = (0..=40)
                    .map(|i| local(windup_end + (strike.duration - windup_end) * i as f32 / 40.))
                    .collect();
                for pair in samples.windows(2) {
                    assert!(
                        wrap_pi(pair[1] - pair[0]) >= -1e-4,
                        "side {} angle {}: {:?}",
                        side,
                        angle,
                        samples
                    );
                }
                assert!(samples.iter().any(|a| (a + PI / 2.).abs() < 0.2));
            }
        }
    }

    #[test]
    fn a_dropped_whip_leaves_even_without_gravity() {
        let mut config = WhipCursor::default();
        config.gravity = 0.;
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.toggle(&config, BOUNDS, now);
        run(
            &mut state,
            &config,
            &mut now,
            ((DROP_SECONDS + 0.5) * 60.) as usize,
        );
        assert!(!state.is_animating());
        let mut scratch = vec![];
        assert!(state.geometry(&config, BOUNDS, &mut scratch).is_none());
    }

    #[test]
    fn a_config_change_while_dropping_does_not_bring_the_whip_back() {
        let mut config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.toggle(&config, BOUNDS, now);
        run(&mut state, &config, &mut now, 2);
        config.length = 200.;
        run(&mut state, &config, &mut now, 2);
        assert!(!state.takes_clicks());
        assert!(!state.is_animating());
    }

    #[test]
    fn a_whip_brought_out_without_a_pointer_waits_for_one() {
        let config = WhipCursor::default();
        let mut state = WhipCursorState::new();
        let mut now = Instant::now();
        // Toggled from the keyboard while the pointer is elsewhere
        state.toggle(&config, BOUNDS, now);
        state.pointer_left();
        let mut scratch = vec![];
        assert!(state.geometry(&config, BOUNDS, &mut scratch).is_none());
        assert!(!state.hides_pointer(&config));
        run(&mut state, &config, &mut now, 60);
        // The pointer comes in at the far edge: the whip comes out there,
        // instead of being dragged across the window
        state.set_pointer(&config, BOUNDS, (5., 500.));
        let events = run(&mut state, &config, &mut now, 60);
        assert!(events.cracks.is_empty() && events.brushes.is_empty());
        assert_eq!((state.nodes[0].x, state.nodes[0].y), (5., 500.));
    }
    #[test]
    fn a_click_after_a_rest_starts_the_strike_with_its_wind_up() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_animating());
        // No frames while resting, then a click
        now += Duration::from_secs(3);
        state.set_pointer(&config, BOUNDS, (400., 300.));
        state.strike(&config, BOUNDS);
        run(&mut state, &config, &mut now, 1);
        let elapsed = state.strike.as_ref().expect("striking").elapsed;
        assert!(elapsed <= 2. * FRAME.as_secs_f32(), "{}", elapsed);
    }

    #[test]
    fn a_move_after_a_rest_does_not_replay_the_rest() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_animating());
        now += Duration::from_secs(3);
        state.set_pointer(&config, BOUNDS, (700., 300.));
        let before = state.sim_time;
        run(&mut state, &config, &mut now, 1);
        assert!(state.sim_time - before <= 2. * FRAME.as_secs_f32());
    }

    #[test]
    fn coming_back_where_the_pointer_left_carries_on_with_the_strike() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.strike(&config, BOUNDS);
        run(&mut state, &config, &mut now, 3);
        let tip = state.nodes.last().map(|n| (n.x, n.y));
        // Over a title bar button, which Windows reports as leaving
        state.pointer_left();
        assert!(run(&mut state, &config, &mut now, 10).cracks.is_empty());
        assert_eq!(state.nodes.last().map(|n| (n.x, n.y)), tip);
        state.set_pointer(&config, BOUNDS, (404., 298.));
        assert!(state.strike.is_some());
        assert_eq!(state.nodes.last().map(|n| (n.x, n.y)), tip);
        assert_eq!(run(&mut state, &config, &mut now, 30).cracks.len(), 1);
    }

    #[test]
    fn a_rope_that_keeps_swinging_keeps_being_animated() {
        let mut config = WhipCursor::default();
        config.damping = 1.;
        let (mut state, mut now) = spawned(&config, (400., 300.));
        state.strike(&config, BOUNDS);
        run(
            &mut state,
            &config,
            &mut now,
            ((QUIET_SECONDS + 2.) * 60.) as usize,
        );
        let animating = state.is_animating();
        let before: Vec<(f32, f32)> = state.nodes.iter().map(|n| (n.x, n.y)).collect();
        run(
            &mut state,
            &config,
            &mut now,
            (DRIFT_WINDOW_SECONDS * 60.) as usize,
        );
        let drift = state
            .nodes
            .iter()
            .zip(before.iter())
            .map(|(n, b)| (n.x - b.0).hypot(n.y - b.1))
            .fold(0., f32::max);
        assert!(
            drift >= 4. * VISIBLE_DRIFT_PIXELS,
            "settled after all: {} px",
            drift
        );
        assert!(animating, "frozen while drifting {} px", drift);
    }

    #[test]
    fn striking_right_after_changing_hands_swings_over_the_top() {
        let mut config = WhipCursor::default();
        config.aim_at_pointer = true;
        let (mut state, mut now) = spawned(&config, (1200., 300.));
        let side = state.side;
        // To the far edge, where the whip has to change hands
        let far = if side > 0. { 60. } else { BOUNDS.width - 60. };
        state.set_pointer(&config, BOUNDS, (far, 300.));
        run(&mut state, &config, &mut now, 1);
        assert_ne!(state.side, side, "the whip did not change hands");
        state.strike(&config, BOUNDS);
        let strike = *state.strike.as_ref().expect("striking");
        assert!(strike.dir.0 * strike.side >= 0., "{:?}", strike);
    }

    /// Click, and where the strike landed
    fn strike_hit(
        state: &mut WhipCursorState,
        config: &WhipCursor,
        now: &mut Instant,
    ) -> (f32, f32) {
        state.strike(config, BOUNDS);
        let events = run(state, config, now, 30);
        events
            .cracks
            .iter()
            .find(|c| c.kind == CrackKind::Strike)
            .expect("cracked")
            .pos
    }

    /// Whether the handle leans to the left of where it is held
    fn handle_leans_left(state: &WhipCursorState) -> bool {
        state.nodes[BASE_POSE_LINKS].x < state.nodes[0].x
    }

    #[test]
    fn the_lash_is_on_the_left_by_default_and_on_the_right_if_configured() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (800., 300.));
        assert!(handle_leans_left(&state));
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 < 800. && hit.1 > 300., "{:?}", hit);

        let config = WhipCursor {
            side: WhipCursorSide::Right,
            ..WhipCursor::default()
        };
        let (mut state, mut now) = spawned(&config, (800., 300.));
        assert!(!handle_leans_left(&state));
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 > 800. && hit.1 > 300., "{:?}", hit);
    }

    #[test]
    fn a_swap_strikes_the_other_way_and_is_kept() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (800., 400.));
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_animating());
        assert!(handle_leans_left(&state));

        state.swap_side(&config);
        assert!(state.is_animating(), "a swap at rest is not shown");
        run(&mut state, &config, &mut now, 60);
        assert!(!handle_leans_left(&state));
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 > 800., "{:?}", hit);

        // Put away and brought out again, it is still on the right
        state.toggle(&config, BOUNDS, now);
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_out());
        state.toggle(&config, BOUNDS, now);
        run(&mut state, &config, &mut now, 120);
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 > 800., "{:?}", hit);

        // Swapped again, it is back on the left
        state.swap_side(&config);
        run(&mut state, &config, &mut now, 60);
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 < 800., "{:?}", hit);
    }

    #[test]
    fn a_swap_while_the_whip_is_put_away_is_the_side_it_comes_out_on() {
        let config = WhipCursor::default();
        let mut state = WhipCursorState::new();
        let mut now = Instant::now();
        state.swap_side(&config);
        state.set_pointer(&config, BOUNDS, (800., 400.));
        state.toggle(&config, BOUNDS, now);
        run(&mut state, &config, &mut now, 120);
        assert!(!handle_leans_left(&state));
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 > 800., "{:?}", hit);
    }

    #[test]
    fn pushed_over_by_the_window_edge_the_whip_goes_back_once_there_is_room() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (60., 300.));
        assert_eq!(state.side, 1.);
        // Its own side has room again here, but none to spare, so it stays
        // put rather than changing hands back and forth at the edge
        state.set_pointer(&config, BOUNDS, (130., 300.));
        run(&mut state, &config, &mut now, 30);
        assert_eq!(state.side, 1.);
        state.set_pointer(&config, BOUNDS, (600., 300.));
        run(&mut state, &config, &mut now, 30);
        assert_eq!(state.side, -1.);
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 < 600., "{:?}", hit);
    }

    #[test]
    fn a_swap_with_no_room_on_the_other_side_waits_for_some() {
        let config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (BOUNDS.width - 60., 300.));
        assert_eq!(state.side, -1.);
        state.swap_side(&config);
        run(&mut state, &config, &mut now, 30);
        assert_eq!(state.side, -1., "the strike would leave the window");
        state.set_pointer(&config, BOUNDS, (800., 300.));
        run(&mut state, &config, &mut now, 30);
        assert_eq!(state.side, 1.);
    }

    #[test]
    fn changing_the_configured_side_moves_a_whip_that_is_out() {
        let mut config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (800., 400.));
        run(&mut state, &config, &mut now, 300);
        assert!(!state.is_animating());
        config.side = WhipCursorSide::Right;
        // A config reload repaints the window
        run(&mut state, &config, &mut now, 1);
        assert!(state.is_animating());
        run(&mut state, &config, &mut now, 60);
        assert!(!handle_leans_left(&state));
        let hit = strike_hit(&mut state, &config, &mut now);
        assert!(hit.0 > 800., "{:?}", hit);
    }

    #[test]
    fn switching_the_aim_mode_brings_the_whip_out_afresh() {
        let mut config = WhipCursor::default();
        let (mut state, mut now) = spawned(&config, (800., 400.));
        run(&mut state, &config, &mut now, 300);
        for aim_at_pointer in [true, false] {
            config.aim_at_pointer = aim_at_pointer;
            now += Duration::from_millis(500);
            let events = run(&mut state, &config, &mut now, 120);
            assert!(events.cracks.is_empty() && events.brushes.is_empty());
        }
    }
}
