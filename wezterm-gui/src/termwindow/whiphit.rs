//! What a crack of the whip does to the terminal.
//!
//! The text around the impact is knocked about: a shock wave runs outwards
//! from the impact and kicks each glyph as it passes, away from the impact
//! and off in a direction of its own, spinning it a little. Each glyph then
//! springs back with a damped wobble. Glyphs closest to the impact glow in a
//! heat colour that cools back to their own.
//!
//! Hits that land on or near a recent one stack onto it: each level hits
//! harder, wider and for longer, glows hotter (yellow, orange, then red with
//! the gruvbox defaults) and throws more sparks, and from the third level on
//! the whole neighbourhood shakes.
//!
//! None of this touches the terminal. Impacts are anchored to a pane's text
//! by column and stable row, so they follow the text when it scrolls, and the
//! renderer applies them to the glyph quads on their way to the GPU. Sparks,
//! rings and flashes are computed in closed form from their age, so drawing
//! them is a pure function of the time and can be repeated within a frame.

use super::whipdraw::{self, ColoredQuad};
use config::WhipCursor;
use mux::pane::PaneId;
use std::f32::consts::{PI, TAU};
use std::time::Instant;
use window::color::LinearRgba;

/// Speed of the shock wave through the text, in pixels per second at 96 dpi
const WAVE_SPEED: f32 = 1500.;
/// Glyphs wobble back at this rate
const WOBBLE_HZ: f32 = 3.4;
/// Bigger stacks wobble a little slower: this much per level
const WOBBLE_SLOWDOWN_PER_STACK: f32 = 0.08;
/// The wobble has decayed to e^-this, ie about 3%, by the end of the hit
const WOBBLE_DECAY_OVER_DURATION: f32 = 3.6;
/// The last part of a hit fades out completely, so nothing is left offset
const FADE_FROM: f32 = 0.7;
/// Glyphs closest to a hit are also thrown up a little
const UPWARD_BIAS: f32 = 0.25;
/// Glyphs closest to a hit grow by up to this fraction at the peak
const POP: f32 = 0.22;
/// Total displacement is softly limited to this many cell heights, however
/// many hits pile up
const MAX_OFFSET_CELL_HEIGHTS: f32 = 1.5;
/// And rotation to about this many radians
const MAX_ANGLE: f32 = 1.2;
/// A spinning glyph turns at least this fraction of the full spin, so that
/// every glyph visibly turns one way or the other
const MIN_SPIN_SHARE: f32 = 0.4;

/// Each stack level widens a hit by this fraction and makes it last longer by
/// this fraction
const RADIUS_GAIN_PER_STACK: f32 = 0.18;
const DURATION_GAIN_PER_STACK: f32 = 0.25;
/// A hit stacks onto an earlier one that landed within this fraction of the
/// earlier one's radius
const STACK_REACH: f32 = 1.0;
/// Peak heat tint of a first hit, the extra per level, and the ceiling
const HEAT_BASE: f32 = 0.7;
const HEAT_PER_STACK: f32 = 0.05;
const HEAT_MAX: f32 = 0.95;
/// Only glyphs within this fraction of the radius get tinted
const HEAT_REACH: f32 = 0.8;
/// The tint fades with a time constant of this fraction of the hit
const HEAT_FRACTION: f32 = 0.45;

/// From this stack level on, the area around a hit shakes
const SHAKE_FROM_STACK: u32 = 3;
/// Shake amplitude per level past that, in pixels at 96 dpi
const SHAKE_PIXELS: f32 = 1.2;
/// The shake reaches this many hit radii and dies down with this time constant
const SHAKE_REACH: f32 = 2.0;
const SHAKE_SECONDS: f32 = 0.25;
const SHAKE_HZ: f32 = 18.;
/// The vertical shake runs at a slightly different rate, so the text does not
/// just move along a diagonal
const SHAKE_Y_RATE: f32 = 1.31;

/// What a brush of the lash does, relative to a hit
const BRUSH_STRENGTH: f32 = 0.25;
const BRUSH_RADIUS: f32 = 0.4;
const BRUSH_DURATION: f32 = 0.6;
/// A brush mostly pushes along the lash's travel, partly away from it
const BRUSH_RADIAL_SHARE: f32 = 0.35;
/// A brush landing this close (as a fraction of its radius) to one that is
/// younger than this adds nothing; the whole lash sweeping over the same few
/// cells would otherwise pile dozens of brushes onto them
const BRUSH_MERGE_REACH: f32 = 0.5;
const BRUSH_MERGE_SECONDS: f32 = 0.1;

/// Never keep more than this many impacts alive; brushes go first
const MAX_IMPACTS: usize = 128;

/// Sparks: how many, how fast, how long, how heavy, how thick
const SPARKS_BASE: usize = 12;
const SPARKS_PER_STACK: usize = 6;
const MAX_SPARKS_PER_HIT: usize = 64;
const SPARK_SPEED_MIN: f32 = 220.;
const SPARK_SPEED_MAX: f32 = 620.;
const SPARK_SPEED_GAIN_PER_STACK: f32 = 0.15;
/// Sparks are thrown upwards on top of their own direction
const SPARK_LIFT: f32 = 250.;
/// The part of a spark's speed it gets from the whip's own travel
const SPARK_CARRY: f32 = 0.4;
const SPARK_LIFE_MIN: f32 = 0.28;
const SPARK_LIFE_MAX: f32 = 0.6;
const SPARK_GRAVITY: f32 = 1600.;
const SPARK_DRAG: f32 = 2.5;
const SPARK_WIDTH_MIN: f32 = 1.6;
const SPARK_WIDTH_MAX: f32 = 2.6;
/// A spark is drawn as the streak it covered over this many seconds
const SPARK_STREAK_SECONDS: f32 = 0.03;

/// The shock ring grows to this fraction of the hit radius
const RING_REACH: f32 = 1.05;
const RING_START: f32 = 0.15;
const RING_SECONDS: f32 = 0.32;
const RING_SECONDS_PER_STACK: f32 = 0.03;
const RING_WIDTH_START: f32 = 3.2;
const RING_WIDTH_END: f32 = 0.8;
const RING_ALPHA: f32 = 0.85;
const RING_SEGMENTS: usize = 40;
/// From this stack level on, a second, smaller ring follows the first
const SECOND_RING_FROM_STACK: u32 = 3;
const SECOND_RING_DELAY: f32 = 0.07;
const SECOND_RING_REACH: f32 = 0.7;

/// The star shaped flash right at the impact
const FLASH_RAYS: usize = 8;
const MAX_FLASH_RAYS: usize = 16;
const FLASH_LENGTH: f32 = 10.;
const FLASH_LENGTH_PER_STACK: f32 = 4.;
const FLASH_WIDTH: f32 = 2.6;
const FLASH_SECONDS: f32 = 0.12;
const FLASH_SECONDS_PER_STACK: f32 = 0.02;
const FLASH_CORE_RADIUS: f32 = 4.;
/// The rays shoot out over the first third of the flash
const FLASH_GROW_SHARE: f32 = 0.33;
/// The soft glow under the flash
const GLOW_REACH: f32 = 0.55;
const GLOW_ALPHA: f32 = 0.16;
const GLOW_SECONDS: f32 = 0.22;

/// Where on a pane's text an impact landed: columns from the pane's left
/// edge and stable rows, both fractional
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextAnchor {
    pub pane_id: PaneId,
    pub col: f32,
    pub row: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactKind {
    Hit,
    Brush,
}

/// The configured hit, in window pixels
pub struct HitStyle {
    scale: f32,
    radius: f32,
    strength: f32,
    duration: f32,
    scramble: f32,
    spin: f32,
    max_stack: u32,
    stack_gain: f32,
    stack_window: f32,
    heat_colors: Vec<LinearRgba>,
    flash_color: LinearRgba,
    sparks: bool,
}

impl HitStyle {
    pub fn new(config: &WhipCursor, cell_width: f32, scale: f32, flash_color: LinearRgba) -> Self {
        let mut heat_colors: Vec<LinearRgba> =
            config.heat_colors.iter().map(|c| c.to_linear()).collect();
        if heat_colors.is_empty() {
            heat_colors.push(flash_color);
        }
        Self {
            scale,
            radius: config.hit_radius_cells.max(0.) * cell_width,
            strength: config.hit_strength_cells.max(0.) * cell_width,
            duration: (config.hit_duration_ms as f32 / 1000.).max(0.05),
            scramble: config.scramble.clamp(0., 1.),
            spin: config.spin_degrees.to_radians(),
            max_stack: config.max_stack.max(1),
            stack_gain: config.stack_gain.max(0.),
            stack_window: config.stack_window_ms as f32 / 1000.,
            heat_colors,
            flash_color,
            sparks: config.sparks,
        }
    }

    /// How far a hit reaches into the text, at its widest stack level
    pub fn max_reach(&self) -> f32 {
        let widest = 1. + RADIUS_GAIN_PER_STACK * (self.max_stack - 1) as f32;
        self.radius * widest * SHAKE_REACH
    }
}

#[derive(Clone, Copy, Debug)]
struct Impact {
    kind: ImpactKind,
    /// Window pixels at the time of the impact
    pos: (f32, f32),
    /// Direction the whip was travelling in
    dir: (f32, f32),
    born: Instant,
    stack: u32,
    radius: f32,
    strength: f32,
    duration: f32,
    scramble: f32,
    spin: f32,
    heat: f32,
    heat_color: LinearRgba,
    wave_speed: f32,
    shake: f32,
    seed: u32,
}

impl Impact {
    /// Time for the wave to reach the edge of the hit, and the hit to play out
    fn lifetime(&self) -> f32 {
        self.duration + self.radius * SHAKE_REACH / self.wave_speed
    }
}

/// Where a hit landed, kept for as long as later hits can stack onto it,
/// which may be longer than the hit itself plays out
#[derive(Clone, Copy, Debug)]
struct RecentHit {
    pos: (f32, f32),
    radius: f32,
    stack: u32,
    born: Instant,
}

#[derive(Clone, Copy, Debug)]
struct Spark {
    origin: (f32, f32),
    velocity: (f32, f32),
    born: Instant,
    life: f32,
    width: f32,
    gravity: f32,
    color: LinearRgba,
}

#[derive(Clone, Copy, Debug)]
struct Ring {
    center: (f32, f32),
    born: Instant,
    delay: f32,
    life: f32,
    radius: f32,
    scale: f32,
    color: LinearRgba,
}

#[derive(Clone, Copy, Debug)]
struct Flash {
    center: (f32, f32),
    born: Instant,
    life: f32,
    rays: usize,
    length: f32,
    scale: f32,
    glow_radius: f32,
    color: LinearRgba,
    heat_color: LinearRgba,
    seed: u32,
}

/// Everything a hit sets in motion
pub struct HitField {
    impacts: Vec<(Impact, Vec<TextAnchor>)>,
    recent: Vec<RecentHit>,
    sparks: Vec<Spark>,
    rings: Vec<Ring>,
    flashes: Vec<Flash>,
    next_seed: u32,
}

/// How a single glyph is moved this frame
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphFx {
    /// Offset in pixels
    pub offset: (f32, f32),
    /// Rotation about the glyph's centre, in radians
    pub angle: f32,
    /// Scale about the glyph's centre
    pub scale: f32,
    /// How far to tint the glyph towards `heat_color`, 0..1
    pub heat: f32,
    pub heat_color: LinearRgba,
}

#[derive(Clone, Copy, Debug)]
struct FxEntry {
    impact: Impact,
    col: f32,
    row: f64,
    age: f32,
    /// How far from the impact, in pixels, anything moves at all
    reach: f32,
}

/// The impacts that touch one pane's text this frame
pub struct PaneFx {
    /// Cell width and height in pixels
    pub cell: (f32, f32),
    entries: Vec<FxEntry>,
    max_offset: f32,
}

/// The impacts that reach one line of a pane's text
pub struct RowFx<'a> {
    fx: &'a PaneFx,
    row: f64,
    entries: Vec<&'a FxEntry>,
}

impl HitField {
    pub fn new() -> Self {
        Self {
            impacts: Vec::new(),
            recent: Vec::new(),
            sparks: Vec::new(),
            rings: Vec::new(),
            flashes: Vec::new(),
            next_seed: 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.impacts.is_empty()
            && self.sparks.is_empty()
            && self.rings.is_empty()
            && self.flashes.is_empty()
    }

    /// The whip cracked on `pos`, travelling along `dir`. `anchors` are the
    /// panes whose text is within reach. Returns the stack level it reached.
    pub fn add_hit(
        &mut self,
        style: &HitStyle,
        pos: (f32, f32),
        dir: (f32, f32),
        anchors: Vec<TextAnchor>,
        now: Instant,
    ) -> u32 {
        // Stack onto the strongest recent hit that this one lands on
        self.recent
            .retain(|hit| age(hit.born, now) < style.stack_window);
        let stack = self
            .recent
            .iter()
            .filter(|hit| distance(hit.pos, pos) <= hit.radius * STACK_REACH)
            .map(|hit| hit.stack)
            .max()
            .map_or(1, |below| (below + 1).min(style.max_stack));
        let level = (stack - 1) as f32;
        let seed = self.seed();

        let impact = Impact {
            kind: ImpactKind::Hit,
            pos,
            dir,
            born: now,
            stack,
            radius: style.radius * (1. + RADIUS_GAIN_PER_STACK * level),
            strength: style.strength * (1. + style.stack_gain * level),
            duration: style.duration * (1. + DURATION_GAIN_PER_STACK * level),
            scramble: style.scramble,
            spin: style.spin * (1. + style.stack_gain * level),
            heat: (HEAT_BASE + HEAT_PER_STACK * level).min(HEAT_MAX),
            heat_color: heat_color(style, stack),
            wave_speed: WAVE_SPEED * style.scale,
            shake: if stack >= SHAKE_FROM_STACK {
                SHAKE_PIXELS * style.scale * (stack - SHAKE_FROM_STACK + 1) as f32
            } else {
                0.
            },
            seed,
        };
        self.push_impact(impact, anchors);
        if self.recent.len() >= MAX_IMPACTS {
            self.recent.remove(0);
        }
        self.recent.push(RecentHit {
            pos,
            radius: impact.radius,
            stack,
            born: now,
        });

        if style.sparks {
            self.throw_sparks(style, &impact, now);
        }
        stack
    }

    /// The lash swept quickly over `pos`, travelling along `dir`
    pub fn add_brush(
        &mut self,
        style: &HitStyle,
        pos: (f32, f32),
        dir: (f32, f32),
        anchors: Vec<TextAnchor>,
        now: Instant,
    ) {
        let radius = style.radius * BRUSH_RADIUS;
        let merged = self.impacts.iter().any(|(impact, _)| {
            impact.kind == ImpactKind::Brush
                && age(impact.born, now) < BRUSH_MERGE_SECONDS
                && distance(impact.pos, pos) < radius * BRUSH_MERGE_REACH
        });
        if anchors.is_empty() || merged {
            return;
        }
        let seed = self.seed();
        let impact = Impact {
            kind: ImpactKind::Brush,
            pos,
            dir,
            born: now,
            stack: 0,
            radius,
            strength: style.strength * BRUSH_STRENGTH,
            duration: style.duration * BRUSH_DURATION,
            scramble: style.scramble / 2.,
            spin: style.spin * BRUSH_STRENGTH,
            heat: 0.,
            heat_color: style.flash_color,
            wave_speed: WAVE_SPEED * style.scale,
            shake: 0.,
            seed,
        };
        self.push_impact(impact, anchors);
    }

    /// Forget everything that has played out
    pub fn expire(&mut self, now: Instant) {
        self.impacts
            .retain(|(impact, _)| age(impact.born, now) < impact.lifetime());
        self.sparks
            .retain(|spark| age(spark.born, now) < spark.life);
        self.rings
            .retain(|ring| age(ring.born, now) < ring.delay + ring.life);
        self.flashes
            .retain(|flash| age(flash.born, now) < flash.life.max(GLOW_SECONDS));
    }

    /// The impacts touching `pane_id`'s text, if any
    pub fn pane_fx(&self, pane_id: PaneId, cell: (f32, f32), now: Instant) -> Option<PaneFx> {
        if cell.0 <= 0. || cell.1 <= 0. {
            return None;
        }
        let mut entries = Vec::new();
        for (impact, anchors) in &self.impacts {
            for anchor in anchors.iter().filter(|a| a.pane_id == pane_id) {
                entries.push(FxEntry {
                    impact: *impact,
                    col: anchor.col,
                    row: anchor.row,
                    age: age(impact.born, now),
                    reach: impact.radius * if impact.shake > 0. { SHAKE_REACH } else { 1. },
                });
            }
        }
        if entries.is_empty() {
            return None;
        }
        Some(PaneFx {
            cell,
            entries,
            max_offset: MAX_OFFSET_CELL_HEIGHTS * cell.1,
        })
    }

    /// Draw the sparks, rings and flashes, in window pixels
    pub fn draw(&self, now: Instant, out: &mut Vec<ColoredQuad>) {
        for flash in &self.flashes {
            draw_flash(flash, age(flash.born, now), out);
        }
        for ring in &self.rings {
            draw_ring(ring, age(ring.born, now), out);
        }
        for spark in &self.sparks {
            draw_spark(spark, age(spark.born, now), out);
        }
    }

    fn seed(&mut self) -> u32 {
        self.next_seed = self.next_seed.wrapping_add(1);
        hash(self.next_seed, 0x9e37, 0x79b9)
    }

    fn push_impact(&mut self, impact: Impact, anchors: Vec<TextAnchor>) {
        if self.impacts.len() >= MAX_IMPACTS {
            let oldest_brush = self
                .impacts
                .iter()
                .position(|(i, _)| i.kind == ImpactKind::Brush);
            self.impacts.remove(oldest_brush.unwrap_or(0));
        }
        self.impacts.push((impact, anchors));
    }

    fn throw_sparks(&mut self, style: &HitStyle, impact: &Impact, now: Instant) {
        let scale = style.scale;
        let level = (impact.stack - 1) as f32;
        let mut palette = vec![style.flash_color];
        palette.extend(
            style
                .heat_colors
                .iter()
                .take(impact.stack as usize)
                .cloned(),
        );

        let count =
            (SPARKS_BASE + SPARKS_PER_STACK * (impact.stack - 1) as usize).min(MAX_SPARKS_PER_HIT);
        for i in 0..count {
            let r = |salt: u32| unit(hash(impact.seed, i as u32, salt));
            let angle = r(1) * TAU;
            let speed = lerp(SPARK_SPEED_MIN, SPARK_SPEED_MAX, r(2))
                * scale
                * (1. + SPARK_SPEED_GAIN_PER_STACK * level);
            let velocity = (
                angle.cos() * speed + impact.dir.0 * speed * SPARK_CARRY,
                angle.sin() * speed + impact.dir.1 * speed * SPARK_CARRY - SPARK_LIFT * scale,
            );
            let color = palette[(r(3) * palette.len() as f32) as usize % palette.len()];
            self.sparks.push(Spark {
                origin: impact.pos,
                velocity,
                born: now,
                life: lerp(SPARK_LIFE_MIN, SPARK_LIFE_MAX, r(4)) * (1. + 0.1 * level),
                width: lerp(SPARK_WIDTH_MIN, SPARK_WIDTH_MAX, r(5)) * scale,
                gravity: SPARK_GRAVITY * scale,
                color,
            });
        }

        let ring_life = RING_SECONDS + RING_SECONDS_PER_STACK * level;
        self.rings.push(Ring {
            center: impact.pos,
            born: now,
            delay: 0.,
            life: ring_life,
            radius: impact.radius * RING_REACH,
            scale,
            color: impact.heat_color,
        });
        if impact.stack >= SECOND_RING_FROM_STACK {
            self.rings.push(Ring {
                center: impact.pos,
                born: now,
                delay: SECOND_RING_DELAY,
                life: ring_life,
                radius: impact.radius * SECOND_RING_REACH,
                scale,
                color: style.flash_color,
            });
        }

        self.flashes.push(Flash {
            center: impact.pos,
            born: now,
            life: FLASH_SECONDS + FLASH_SECONDS_PER_STACK * level,
            rays: (FLASH_RAYS + impact.stack as usize).min(MAX_FLASH_RAYS),
            length: (FLASH_LENGTH + FLASH_LENGTH_PER_STACK * level) * scale,
            scale,
            glow_radius: impact.radius * GLOW_REACH,
            color: style.flash_color,
            heat_color: impact.heat_color,
            seed: impact.seed,
        });
    }
}

impl PaneFx {
    /// The impacts that reach the glyphs centred on (fractional) stable row
    /// `row`, if any. Most lines are out of reach of every impact, and the
    /// ones in reach of some are only in reach of a few, so this is worked
    /// out once per line rather than once per glyph.
    pub fn row(&self, row: f64) -> Option<RowFx<'_>> {
        let entries: Vec<&FxEntry> = self
            .entries
            .iter()
            .filter(|entry| ((row - entry.row).abs() as f32) * self.cell.1 < entry.reach)
            .collect();
        if entries.is_empty() {
            None
        } else {
            Some(RowFx {
                fx: self,
                row,
                entries,
            })
        }
    }

    #[cfg(test)]
    fn glyph(&self, col: f32, row: f64) -> Option<GlyphFx> {
        self.row(row).and_then(|row| row.glyph(col))
    }
}

impl RowFx<'_> {
    /// Cell width and height in pixels
    pub fn cell(&self) -> (f32, f32) {
        self.fx.cell
    }

    /// How to move the glyph whose centre is `col` columns from the pane's
    /// left edge on this row
    pub fn glyph(&self, col: f32) -> Option<GlyphFx> {
        let cell = self.fx.cell;
        let row = self.row;
        let cell_x = col.floor() as i64 as u32;
        let cell_y = row.floor() as i64 as u32;

        let mut offset = (0f32, 0f32);
        let mut angle = 0f32;
        let mut grow = 0f32;
        let mut heat = 0f32;
        let mut heat_color = None;

        for entry in &self.entries {
            let impact = &entry.impact;
            let dx = (col - entry.col) * cell.0;
            if dx.abs() >= entry.reach {
                continue;
            }
            let dy = (row - entry.row) as f32 * cell.1;
            let d = dx.hypot(dy);
            let r = |salt: u32| {
                unit(hash(
                    impact.seed ^ cell_x.wrapping_mul(0x85eb),
                    cell_y,
                    salt,
                ))
            };

            if impact.shake > 0. && d < impact.radius * SHAKE_REACH {
                let falloff = 1. - d / (impact.radius * SHAKE_REACH);
                let amount = impact.shake * falloff * (-entry.age / SHAKE_SECONDS).exp();
                let phase = unit(impact.seed) * TAU;
                let w = TAU * SHAKE_HZ * entry.age;
                offset.0 += amount * (w + phase).sin();
                offset.1 += amount * (w * SHAKE_Y_RATE + phase).cos();
            }

            if d >= impact.radius {
                continue;
            }
            // The wave reaches this glyph a moment after the impact
            let tau = entry.age - d / impact.wave_speed;
            if tau < 0. || tau > impact.duration {
                continue;
            }
            let spatial = {
                let x = d / impact.radius;
                (1. - x * x).powi(2)
            };
            let hz = WOBBLE_HZ / (1. + WOBBLE_SLOWDOWN_PER_STACK * impact.stack as f32);
            let spring = wobble(tau, impact.duration, hz);
            let fade = 1. - smoothstep((tau / impact.duration - FADE_FROM) / (1. - FADE_FROM));
            let amount = spatial * spring * fade;

            let radial = if d > f32::EPSILON {
                (dx / d, dy / d)
            } else {
                let a = r(1) * TAU;
                (a.cos(), a.sin())
            };
            let own = {
                let a = r(2) * TAU;
                (a.cos(), a.sin())
            };
            let away = match impact.kind {
                ImpactKind::Hit => (radial.0, radial.1 - UPWARD_BIAS * spatial),
                ImpactKind::Brush => (
                    lerp(impact.dir.0, radial.0, BRUSH_RADIAL_SHARE),
                    lerp(impact.dir.1, radial.1, BRUSH_RADIAL_SHARE),
                ),
            };
            let dir = normalize((
                lerp(away.0, own.0, impact.scramble),
                lerp(away.1, own.1, impact.scramble),
            ));
            offset.0 += dir.0 * impact.strength * amount;
            offset.1 += dir.1 * impact.strength * amount;

            let turn = r(3) * 2. - 1.;
            let turn = turn.signum() * turn.abs().max(MIN_SPIN_SHARE);
            angle += impact.spin * amount * turn;
            grow += POP * spatial * spring.max(0.) * fade;

            if impact.heat > 0. && d < impact.radius * HEAT_REACH {
                let near = 1. - d / (impact.radius * HEAT_REACH);
                let glow = impact.heat
                    * near
                    * (-entry.age / (impact.duration * HEAT_FRACTION)).exp()
                    * fade;
                if glow > heat {
                    heat = glow;
                    heat_color = Some(impact.heat_color);
                }
            }
        }

        let length = offset.0.hypot(offset.1);
        if length > f32::EPSILON {
            // Softly limit how far a pile of hits can throw a glyph
            let max_offset = self.fx.max_offset;
            let limited = max_offset * (length / max_offset).tanh();
            offset = (offset.0 * limited / length, offset.1 * limited / length);
        }
        let angle = MAX_ANGLE * (angle / MAX_ANGLE).tanh();

        if length < 0.01 && angle.abs() < 0.001 && grow < 0.001 && heat < 0.001 {
            return None;
        }
        Some(GlyphFx {
            offset,
            angle,
            scale: 1. + grow,
            heat,
            heat_color: heat_color.unwrap_or(LinearRgba::with_components(1., 1., 1., 1.)),
        })
    }
}

fn heat_color(style: &HitStyle, stack: u32) -> LinearRgba {
    let index = (stack as usize)
        .saturating_sub(1)
        .min(style.heat_colors.len() - 1);
    style.heat_colors[index]
}

/// An impulse driven, damped spring: starts at rest, kicks out to 1 at its
/// peak, swings back through zero and dies away by the end of `duration`
fn wobble(t: f32, duration: f32, hz: f32) -> f32 {
    let decay = WOBBLE_DECAY_OVER_DURATION / duration;
    let omega = TAU * hz;
    let peak_t = (omega / decay).atan() / omega;
    let peak = (-decay * peak_t).exp() * (omega * peak_t).sin();
    (-decay * t).exp() * (omega * t).sin() / peak
}

fn draw_spark(spark: &Spark, t: f32, out: &mut Vec<ColoredQuad>) {
    if t < 0. || t >= spark.life {
        return;
    }
    // Linear drag and gravity have a closed form solution
    let k = SPARK_DRAG;
    let e = (-k * t).exp();
    let travelled = (1. - e) / k;
    let fall = spark.gravity * (t - travelled) / k;
    let pos = (
        spark.origin.0 + spark.velocity.0 * travelled,
        spark.origin.1 + spark.velocity.1 * travelled + fall,
    );
    let velocity = (
        spark.velocity.0 * e,
        spark.velocity.1 * e + spark.gravity * travelled,
    );
    let tail = (
        pos.0 - velocity.0 * SPARK_STREAK_SECONDS,
        pos.1 - velocity.1 * SPARK_STREAK_SECONDS,
    );
    let f = t / spark.life;
    let color = spark.color.mul_alpha(1. - f * f);
    whipdraw::streak(
        out,
        tail,
        pos,
        spark.width * 0.3,
        spark.width * (1. - 0.5 * f),
        color,
    );
}

fn draw_ring(ring: &Ring, age: f32, out: &mut Vec<ColoredQuad>) {
    let t = age - ring.delay;
    if t < 0. || t >= ring.life {
        return;
    }
    let f = t / ring.life;
    let grow = 1. - (1. - f).powi(3);
    let radius = ring.radius * lerp(RING_START, 1., grow);
    let width = lerp(RING_WIDTH_START, RING_WIDTH_END, f) * ring.scale;
    let color = ring.color.mul_alpha(RING_ALPHA * (1. - f).powf(1.5));
    whipdraw::ring(out, ring.center, radius, width, RING_SEGMENTS, color);
}

fn draw_flash(flash: &Flash, t: f32, out: &mut Vec<ColoredQuad>) {
    if t < 0. {
        return;
    }
    if t < GLOW_SECONDS {
        let f = t / GLOW_SECONDS;
        let color = flash.heat_color.mul_alpha(GLOW_ALPHA * (1. - f) * (1. - f));
        whipdraw::disk(
            out,
            flash.center,
            flash.glow_radius * (0.6 + 0.4 * f),
            color,
        );
    }
    if t >= flash.life {
        return;
    }
    let f = t / flash.life;
    let color = whipdraw::mix(flash.color, flash.heat_color, f).mul_alpha(1. - f);
    let reach = smoothstep(f / FLASH_GROW_SHARE);
    let base = FLASH_WIDTH * flash.scale * (1. - f);
    for i in 0..flash.rays {
        let r = |salt: u32| unit(hash(flash.seed, i as u32, salt));
        let angle = TAU * i as f32 / flash.rays as f32 + (r(1) - 0.5) * PI / flash.rays as f32;
        let length = flash.length * (0.55 + 0.45 * r(2)) * reach;
        let dir = (angle.cos(), angle.sin());
        let side = (-dir.1 * base / 2., dir.0 * base / 2.);
        whipdraw::triangle(
            out,
            (flash.center.0 + side.0, flash.center.1 + side.1),
            (
                flash.center.0 + dir.0 * length,
                flash.center.1 + dir.1 * length,
            ),
            (flash.center.0 - side.0, flash.center.1 - side.1),
            color,
        );
    }
    whipdraw::disk(
        out,
        flash.center,
        FLASH_CORE_RADIUS * flash.scale * (1. - f),
        color,
    );
}

fn age(born: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(born).as_secs_f32()
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn normalize(v: (f32, f32)) -> (f32, f32) {
    let length = v.0.hypot(v.1);
    if length > f32::EPSILON {
        (v.0 / length, v.1 / length)
    } else {
        (0., 0.)
    }
}

/// A well mixed 32 bit hash of three values
fn hash(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a
        .wrapping_mul(0x27d4_eb2d)
        .wrapping_add(b.wrapping_mul(0x1656_67b1))
        .wrapping_add(c.wrapping_mul(0x9e37_79b9));
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

/// A hash mapped onto 0..1
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const CELL: (f32, f32) = (9., 19.);
    const PANE: PaneId = 7;

    fn style() -> HitStyle {
        HitStyle::new(
            &WhipCursor::default(),
            CELL.0,
            1.,
            LinearRgba::with_components(1., 1., 0.9, 1.),
        )
    }

    fn anchor(col: f32, row: f64) -> Vec<TextAnchor> {
        vec![TextAnchor {
            pane_id: PANE,
            col,
            row,
        }]
    }

    fn after(now: Instant, seconds: f32) -> Instant {
        now + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn hits_on_the_same_spot_stack_up_to_the_limit() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        let levels: Vec<u32> = (0..8)
            .map(|i| {
                field.add_hit(
                    &style,
                    (100., 100.),
                    (1., 0.),
                    anchor(10., 20.),
                    after(now, i as f32 * 0.1),
                )
            })
            .collect();
        assert_eq!(levels, vec![1, 2, 3, 4, 5, 6, 6, 6]);
    }

    #[test]
    fn a_hit_that_played_out_still_stacks_within_the_window() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        field.add_hit(&style, (100., 100.), (1., 0.), anchor(10., 20.), now);
        let later = after(now, style.stack_window * 0.95);
        field.expire(later);
        assert_eq!(
            field.add_hit(&style, (100., 100.), (1., 0.), anchor(10., 20.), later),
            2
        );
    }

    #[test]
    fn far_apart_or_late_hits_do_not_stack() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        assert_eq!(
            field.add_hit(&style, (100., 100.), (1., 0.), anchor(10., 20.), now),
            1
        );
        // Well outside the first hit's radius
        assert_eq!(
            field.add_hit(
                &style,
                (100. + style.radius * 3., 100.),
                (1., 0.),
                anchor(40., 20.),
                now
            ),
            1
        );
        // On the same spot, but after the stack window
        let late = after(now, style.stack_window + 0.1);
        assert_eq!(
            field.add_hit(&style, (100., 100.), (1., 0.), anchor(10., 20.), late),
            1
        );
    }

    #[test]
    fn a_hit_knocks_glyphs_away_and_lets_them_settle() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        field.add_hit(&style, (0., 0.), (1., 0.), anchor(10., 20.), now);

        // A glyph two cells to the right of the impact, at the wobble's peak
        let peak = after(now, 0.04);
        let fx = field.pane_fx(PANE, CELL, peak).expect("pane affected");
        let glyph = fx.glyph(12., 20.).expect("glyph moved");
        assert!(glyph.offset.0.hypot(glyph.offset.1) > 1., "{:?}", glyph);
        assert!(glyph.heat > 0.);

        // Other panes are untouched
        assert!(field.pane_fx(PANE + 1, CELL, peak).is_none());

        // Far from the impact nothing moves
        assert!(fx.glyph(80., 20.).is_none());

        // Once the hit has played out, nothing is left offset
        let later = after(now, style.duration * 2.);
        field.expire(later);
        assert!(field.is_empty());
        assert!(field.pane_fx(PANE, CELL, later).is_none());
    }

    #[test]
    fn stacked_hits_hit_harder_but_stay_bounded() {
        let style = style();
        let now = Instant::now();
        let peak = after(now, 0.04);
        let offset_after = |hits: usize| {
            let mut field = HitField::new();
            for _ in 0..hits {
                field.add_hit(&style, (0., 0.), (1., 0.), anchor(10., 20.), now);
            }
            let fx = field.pane_fx(PANE, CELL, peak).unwrap();
            let glyph = fx.glyph(13., 20.).unwrap();
            (glyph.offset.0.hypot(glyph.offset.1), fx.max_offset)
        };
        let (one, _) = offset_after(1);
        let (three, max) = offset_after(3);
        let (lots, _) = offset_after(40);
        assert!(three > one, "{} vs {}", three, one);
        assert!(lots <= max + 0.001, "{} vs {}", lots, max);
    }

    #[test]
    fn the_wave_reaches_distant_glyphs_later() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        field.add_hit(&style, (0., 0.), (1., 0.), anchor(10., 20.), now);
        let early = field.pane_fx(PANE, CELL, after(now, 0.005)).unwrap();
        // Close to the impact the glyph is already moving, near the edge of
        // the hit the wave has not arrived yet
        assert!(early.glyph(10.5, 20.).is_some());
        let edge = 10. + (style.radius * 0.9) / CELL.0;
        let moved = early.glyph(edge, 20.);
        assert!(
            moved.map_or(true, |g| g.offset.0.hypot(g.offset.1) < 0.01),
            "{:?}",
            moved
        );
    }

    #[test]
    fn the_wobble_kicks_out_swings_back_and_dies_down() {
        let duration = 1.1;
        assert_eq!(wobble(0., duration, WOBBLE_HZ), 0.);
        let samples: Vec<f32> = (0..200)
            .map(|i| wobble(i as f32 * 0.005, duration, WOBBLE_HZ))
            .collect();
        let max = samples.iter().cloned().fold(f32::MIN, f32::max);
        let min = samples.iter().cloned().fold(f32::MAX, f32::min);
        assert!((max - 1.).abs() < 0.02, "{}", max);
        assert!(min < -0.2, "{}", min);
        assert!(wobble(duration, duration, WOBBLE_HZ).abs() < 0.05);
    }

    #[test]
    fn brushes_need_text_and_never_stack() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        field.add_brush(&style, (0., 0.), (1., 0.), vec![], now);
        assert!(field.is_empty());
        field.add_brush(&style, (0., 0.), (1., 0.), anchor(10., 20.), now);
        assert_eq!(field.impacts.len(), 1);
        // A second brush on the same spot straight away adds nothing
        field.add_brush(&style, (1., 0.), (1., 0.), anchor(10.1, 20.), now);
        assert_eq!(field.impacts.len(), 1);
        assert_eq!(
            field.add_hit(&style, (0., 0.), (1., 0.), anchor(10., 20.), now),
            1
        );
    }

    #[test]
    fn sparks_rings_and_flashes_are_drawn_and_then_expire() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        field.add_hit(&style, (50., 50.), (1., 0.), vec![], now);
        let mut quads = vec![];
        field.draw(after(now, 0.05), &mut quads);
        assert!(!quads.is_empty());
        assert!(quads.iter().all(|q| q
            .corners
            .iter()
            .all(|(x, y)| x.is_finite() && y.is_finite())));
        field.expire(after(now, 5.));
        assert!(field.is_empty());
    }

    #[test]
    fn many_brushes_do_not_grow_without_bound() {
        let style = style();
        let mut field = HitField::new();
        let now = Instant::now();
        for i in 0..1000 {
            field.add_brush(&style, (i as f32, 0.), (1., 0.), anchor(i as f32, 20.), now);
        }
        assert!(field.impacts.len() <= MAX_IMPACTS);
    }
}
