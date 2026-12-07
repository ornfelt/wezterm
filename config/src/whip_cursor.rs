use crate::color::RgbaColor;
use wezterm_dynamic::{FromDynamic, ToDynamic};

// Sizes are given in pixels at 96 dpi and scaled with the window's dpi, so the
// whip is the same physical size on every monitor.

/// Rest length of the whole whip, handle included
const DEFAULT_LENGTH: f32 = 300.;
/// Number of points along the rope; OpenWhip uses 28 over a longer whip
const DEFAULT_SEGMENTS: usize = 24;
/// Width of the dark core at the handle end
const DEFAULT_THICKNESS: f32 = 5.;
/// Width of the dark core at the tip
const DEFAULT_TIP_THICKNESS: f32 = 2.5;
/// Width of the light outline on each side of the core
const DEFAULT_OUTLINE_THICKNESS: f32 = 1.75;

// Gruvbox dark palette entries used for the default colours
const GRUVBOX_FG: (u8, u8, u8) = (0xeb, 0xdb, 0xb2);
const GRUVBOX_BG0_HARD: (u8, u8, u8) = (0x1d, 0x20, 0x21);
const GRUVBOX_YELLOW_DIM: (u8, u8, u8) = (0xd7, 0x99, 0x21);
const GRUVBOX_YELLOW: (u8, u8, u8) = (0xfa, 0xbd, 0x2f);
const GRUVBOX_ORANGE: (u8, u8, u8) = (0xfe, 0x80, 0x19);
const GRUVBOX_RED: (u8, u8, u8) = (0xfb, 0x49, 0x34);
const GRUVBOX_AQUA: (u8, u8, u8) = (0x8e, 0xc0, 0x7c);

/// OpenWhip's gravity: pixels per frame squared at 60 frames per second
const DEFAULT_GRAVITY: f32 = 1.2;
/// OpenWhip's damping: velocity kept per frame at 60 frames per second
const DEFAULT_DAMPING: f32 = 0.96;
/// Constraint passes per physics step; more is a stiffer, less stretchy rope
const DEFAULT_STIFFNESS_ITERATIONS: u32 = 12;
/// Tip speed, in pixels per second, at which a flick of the mouse cracks
const DEFAULT_CRACK_SPEED: f32 = 6000.;
/// Wind up plus lash of a click strike
const DEFAULT_STRIKE_DURATION_MS: u64 = 240;

/// Radius of the text a hit shakes up, in cell widths
const DEFAULT_HIT_RADIUS_CELLS: f32 = 7.;
/// How far the glyphs closest to a single hit are knocked, in cell widths
const DEFAULT_HIT_STRENGTH_CELLS: f32 = 1.1;
/// How long the text keeps wobbling after a single hit
const DEFAULT_HIT_DURATION_MS: u64 = 1300;
/// 0 knocks every glyph straight away from the hit, 1 sends each its own way
const DEFAULT_SCRAMBLE: f32 = 0.45;
/// How far the glyphs closest to a single hit spin
const DEFAULT_SPIN_DEGREES: f32 = 45.;
/// Hits landing on top of one another escalate up to this many levels
const DEFAULT_MAX_STACK: u32 = 6;
/// Extra strength per stack level, as a fraction of a single hit
const DEFAULT_STACK_GAIN: f32 = 0.5;
/// How long after a hit another one nearby still stacks onto it
const DEFAULT_STACK_WINDOW_MS: u64 = 1500;

fn default_length() -> f32 {
    DEFAULT_LENGTH
}

fn default_segments() -> usize {
    DEFAULT_SEGMENTS
}

fn default_thickness() -> f32 {
    DEFAULT_THICKNESS
}

fn default_tip_thickness() -> f32 {
    DEFAULT_TIP_THICKNESS
}

fn default_outline_thickness() -> f32 {
    DEFAULT_OUTLINE_THICKNESS
}

fn default_outline_color() -> RgbaColor {
    GRUVBOX_FG.into()
}

fn default_core_color() -> RgbaColor {
    GRUVBOX_BG0_HARD.into()
}

fn default_handle_color() -> RgbaColor {
    GRUVBOX_YELLOW_DIM.into()
}

fn default_tip_color() -> RgbaColor {
    GRUVBOX_ORANGE.into()
}

fn default_aim_color() -> RgbaColor {
    GRUVBOX_AQUA.into()
}

fn default_heat_colors() -> Vec<RgbaColor> {
    vec![
        GRUVBOX_YELLOW.into(),
        GRUVBOX_ORANGE.into(),
        GRUVBOX_RED.into(),
    ]
}

fn default_gravity() -> f32 {
    DEFAULT_GRAVITY
}

fn default_damping() -> f32 {
    DEFAULT_DAMPING
}

fn default_stiffness_iterations() -> u32 {
    DEFAULT_STIFFNESS_ITERATIONS
}

fn default_crack_speed() -> f32 {
    DEFAULT_CRACK_SPEED
}

fn default_strike_duration_ms() -> u64 {
    DEFAULT_STRIKE_DURATION_MS
}

fn default_hit_radius_cells() -> f32 {
    DEFAULT_HIT_RADIUS_CELLS
}

fn default_hit_strength_cells() -> f32 {
    DEFAULT_HIT_STRENGTH_CELLS
}

fn default_hit_duration_ms() -> u64 {
    DEFAULT_HIT_DURATION_MS
}

fn default_scramble() -> f32 {
    DEFAULT_SCRAMBLE
}

fn default_spin_degrees() -> f32 {
    DEFAULT_SPIN_DEGREES
}

fn default_max_stack() -> u32 {
    DEFAULT_MAX_STACK
}

fn default_stack_gain() -> f32 {
    DEFAULT_STACK_GAIN
}

fn default_stack_window_ms() -> u64 {
    DEFAULT_STACK_WINDOW_MS
}

/// Which side of the handle the lash hangs and strikes to
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, FromDynamic, ToDynamic)]
pub enum WhipCursorSide {
    #[default]
    Left,
    Right,
}

/// An OpenWhip style whip that hangs from the mouse pointer. It is toggled on
/// and off with the `ToggleWhipCursor` key assignment and is never shown until
/// then; these options only shape how it looks and behaves once it is out.
///
/// Everything it does is drawn by the renderer: the text it hits wobbles on
/// screen only, and the clicks it takes are never passed on to the pane.
#[derive(Debug, Clone, FromDynamic, ToDynamic)]
pub struct WhipCursor {
    /// Rest length of the whole whip, handle included, in pixels at 96 dpi
    #[dynamic(default = "default_length")]
    pub length: f32,

    /// How many points make up the rope. More is smoother and floppier.
    #[dynamic(default = "default_segments")]
    pub segments: usize,

    /// Width of the dark core at the handle end, in pixels at 96 dpi
    #[dynamic(default = "default_thickness")]
    pub thickness: f32,

    /// Width of the dark core at the tip, in pixels at 96 dpi
    #[dynamic(default = "default_tip_thickness")]
    pub tip_thickness: f32,

    /// Width of the light outline on either side of the core, in pixels at
    /// 96 dpi. 0 draws the core only.
    #[dynamic(default = "default_outline_thickness")]
    pub outline_thickness: f32,

    /// Colour of the outline along the lash
    #[dynamic(default = "default_outline_color")]
    pub outline_color: RgbaColor,

    /// Colour of the rope's core
    #[dynamic(default = "default_core_color")]
    pub core_color: RgbaColor,

    /// Colour of the outline around the handle
    #[dynamic(default = "default_handle_color")]
    pub handle_color: RgbaColor,

    /// Colour of the popper at the very tip, which also flashes when it cracks
    #[dynamic(default = "default_tip_color")]
    pub tip_color: RgbaColor,

    /// Colour of the marker showing where a click strike will land
    #[dynamic(default = "default_aim_color")]
    pub aim_color: RgbaColor,

    /// Show a small marker where a click strike will land
    #[dynamic(default = "crate::default_true")]
    pub show_aim: bool,

    /// Land click strikes on the mouse pointer itself and hold the whip off to
    /// the side, instead of holding the handle at the pointer and landing the
    /// strike a whip length away
    #[dynamic(default)]
    pub aim_at_pointer: bool,

    /// Hide the mouse pointer while the whip is out, so that the handle takes
    /// its place. Ignored with `aim_at_pointer`, which needs the pointer to aim.
    #[dynamic(default = "crate::default_true")]
    pub hide_mouse_pointer: bool,

    /// Which side of the handle the lash hangs and strikes to. Near the edge
    /// of the window the whip still goes over to the other side, so that a
    /// strike stays on screen, and comes back once there is room again.
    #[dynamic(default)]
    pub side: WhipCursorSide,

    /// While the whip is out, a right click swaps it over to the other side of
    /// the handle, as the SwapWhipCursorSide key assignment does, instead of
    /// being passed on
    #[dynamic(default = "crate::default_true")]
    pub right_click_swaps_side: bool,

    /// Gravity in OpenWhip's units: pixels per frame squared at 60 frames per
    /// second and 96 dpi
    #[dynamic(default = "default_gravity")]
    pub gravity: f32,

    /// Fraction of its velocity a point keeps per 60 fps frame, in the range
    /// 0..1. Lower values make the rope settle sooner.
    #[dynamic(default = "default_damping")]
    pub damping: f32,

    /// Constraint passes per physics step. More makes a stiffer rope that
    /// stretches less on a fast flick.
    #[dynamic(default = "default_stiffness_iterations")]
    pub stiffness_iterations: u32,

    /// Tip speed, in pixels per second at 96 dpi, at which a flick of the mouse
    /// cracks the whip
    #[dynamic(default = "default_crack_speed")]
    pub crack_speed: f32,

    /// Crack (and hit the text under the tip) when a flick of the mouse whips
    /// the tip past `crack_speed`, the way OpenWhip does, as well as on click
    #[dynamic(default = "crate::default_true")]
    pub flick_cracks: bool,

    /// How long a click strike takes from wind up to crack
    #[dynamic(default = "default_strike_duration_ms")]
    pub strike_duration_ms: u64,

    /// Radius of the text a single hit shakes up, in cell widths
    #[dynamic(default = "default_hit_radius_cells")]
    pub hit_radius_cells: f32,

    /// How far a single hit knocks the glyphs closest to it, in cell widths
    #[dynamic(default = "default_hit_strength_cells")]
    pub hit_strength_cells: f32,

    /// How long the text keeps wobbling after a single hit
    #[dynamic(default = "default_hit_duration_ms")]
    pub hit_duration_ms: u64,

    /// 0 knocks every glyph straight away from the hit; towards 1 each glyph is
    /// sent its own way, scrambling the text
    #[dynamic(default = "default_scramble")]
    pub scramble: f32,

    /// How far the glyphs closest to a single hit spin, in degrees
    #[dynamic(default = "default_spin_degrees")]
    pub spin_degrees: f32,

    /// Hits landing on or near a recent one stack onto it, getting stronger,
    /// wider, longer lived and hotter in colour, up to this many levels
    #[dynamic(default = "default_max_stack")]
    pub max_stack: u32,

    /// Extra strength each stack level adds, as a fraction of a single hit
    #[dynamic(default = "default_stack_gain")]
    pub stack_gain: f32,

    /// How long after a hit another one nearby still stacks onto it
    #[dynamic(default = "default_stack_window_ms")]
    pub stack_window_ms: u64,

    /// Colours the hit text glows in, from the first stack level to the last.
    /// The last colour is used for every level beyond the list.
    #[dynamic(default = "default_heat_colors")]
    pub heat_colors: Vec<RgbaColor>,

    /// Throw sparks and a shock ring from every hit
    #[dynamic(default = "crate::default_true")]
    pub sparks: bool,

    /// Let the lash nudge the text it sweeps across quickly, not just the text
    /// it cracks on
    #[dynamic(default = "crate::default_true")]
    pub brush: bool,
}

impl Default for WhipCursor {
    fn default() -> Self {
        Self {
            length: default_length(),
            segments: default_segments(),
            thickness: default_thickness(),
            tip_thickness: default_tip_thickness(),
            outline_thickness: default_outline_thickness(),
            outline_color: default_outline_color(),
            core_color: default_core_color(),
            handle_color: default_handle_color(),
            tip_color: default_tip_color(),
            aim_color: default_aim_color(),
            show_aim: true,
            aim_at_pointer: false,
            hide_mouse_pointer: true,
            side: WhipCursorSide::default(),
            right_click_swaps_side: true,
            gravity: default_gravity(),
            damping: default_damping(),
            stiffness_iterations: default_stiffness_iterations(),
            crack_speed: default_crack_speed(),
            flick_cracks: true,
            strike_duration_ms: default_strike_duration_ms(),
            hit_radius_cells: default_hit_radius_cells(),
            hit_strength_cells: default_hit_strength_cells(),
            hit_duration_ms: default_hit_duration_ms(),
            scramble: default_scramble(),
            spin_degrees: default_spin_degrees(),
            max_stack: default_max_stack(),
            stack_gain: default_stack_gain(),
            stack_window_ms: default_stack_window_ms(),
            heat_colors: default_heat_colors(),
            sparks: true,
            brush: true,
        }
    }
}
