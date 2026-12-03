//! Turns the whip, and the shapes its hits throw off, into solid coloured
//! quads in window pixels for the renderer to hand to the GPU.
//!
//! The rope is drawn the way OpenWhip draws it: a Catmull-Rom curve through
//! the rope's points, stroked twice - a wide light outline and then a narrower
//! dark core on top - so the whip reads as an outlined tube, with a thicker
//! handle and round ends.

use super::whipcursor::WhipGeometry;
use std::f32::consts::TAU;
use window::color::LinearRgba;

/// Curve samples per rope link; enough that the outline never shows corners
const SAMPLES_PER_LINK: usize = 4;
/// The handle's core is this much wider than the lash's start, as a fraction
/// of `thickness` (OpenWhip adds 5 px to a 7 px rope)
const HANDLE_EXTRA_RATIO: f32 = 0.75;
/// The handle's extra width tapers off over this fraction of a link
const HANDLE_TAPER_LINKS: f32 = 0.4;
/// Triangles making up a round end cap or a small disk
const CAP_SEGMENTS: usize = 12;
/// The popper at the tip, in pixels at 96 dpi
const POPPER_LENGTH: f32 = 7.;
const POPPER_WIDTH: f32 = 2.5;
/// How much longer the popper gets at the moment of a crack
const POPPER_CRACK_STRETCH: f32 = 1.5;
/// The glow round the tip when it cracks, in pixels at 96 dpi
const CRACK_GLOW_RADIUS: f32 = 9.;
const CRACK_GLOW_ALPHA: f32 = 0.7;
/// The aim marker, in pixels at 96 dpi
const AIM_RADIUS: f32 = 6.;
const AIM_LINE: f32 = 1.5;
const AIM_ALPHA: f32 = 0.6;
const AIM_SEGMENTS: usize = 24;
const AIM_DOT_RADIUS: f32 = 1.3;
/// The four ticks of the aim marker reach this far past its ring
const AIM_TICK: f32 = 4.;

/// A solid coloured quadrilateral with its corners in the order top-left,
/// top-right, bottom-right, bottom-left (the order `solid_color_poly` takes),
/// in window pixels. A triangle repeats its second corner.
#[derive(Clone, Copy, Debug)]
pub struct ColoredQuad {
    pub corners: [(f32, f32); 4],
    pub color: LinearRgba,
}

/// Everything about the rope's look, already scaled to window pixels
pub struct RopeStyle {
    pub thickness: f32,
    pub tip_thickness: f32,
    pub outline: f32,
    pub outline_color: LinearRgba,
    pub core_color: LinearRgba,
    pub handle_color: LinearRgba,
    pub tip_color: LinearRgba,
    pub aim_color: LinearRgba,
    /// Colour of the brightest part of a flash
    pub flash_color: LinearRgba,
}

/// Draw the whip. The opaque rope goes into `rope`; the translucent aim marker
/// and crack glow, which must not land in a sub-layer that ignores alpha, go
/// into `overlay`.
pub fn draw_whip(
    geometry: &WhipGeometry,
    style: &RopeStyle,
    rope: &mut Vec<ColoredQuad>,
    overlay: &mut Vec<ColoredQuad>,
) {
    let scale = geometry.scale;
    let samples = sample_curve(geometry.points);
    if samples.len() < 2 {
        return;
    }
    let links = (geometry.points.len() - 1) as f32;
    let handle_links = geometry.handle_links as f32;
    let handle_extra = style.thickness * HANDLE_EXTRA_RATIO;

    // Half the core width at each sample, and whether it is part of the handle
    let profile: Vec<(f32, bool)> = samples
        .iter()
        .map(|&(_, along)| {
            let u = along / links.max(1.);
            let on_handle = ((handle_links - along) / HANDLE_TAPER_LINKS).clamp(0., 1.);
            let core = lerp(style.thickness, style.tip_thickness, u) + handle_extra * on_handle;
            (core / 2., on_handle > 0.5)
        })
        .collect();
    let points: Vec<(f32, f32)> = samples.iter().map(|&(p, _)| p).collect();
    let normals = normals(&points);

    // Outline first, so the core lands on top of it
    let outline = |half: f32| half + style.outline;
    for i in 0..points.len() - 1 {
        let color = if profile[i].1 {
            style.handle_color
        } else {
            style.outline_color
        };
        rope.push(strip_quad(
            points[i],
            points[i + 1],
            normals[i],
            normals[i + 1],
            outline(profile[i].0),
            outline(profile[i + 1].0),
            color,
        ));
    }
    let first = 0;
    let last = points.len() - 1;
    disk(
        rope,
        points[first],
        outline(profile[first].0),
        style.handle_color,
    );
    disk(
        rope,
        points[last],
        outline(profile[last].0),
        style.outline_color,
    );

    for i in 0..points.len() - 1 {
        rope.push(strip_quad(
            points[i],
            points[i + 1],
            normals[i],
            normals[i + 1],
            profile[i].0,
            profile[i + 1].0,
            style.core_color,
        ));
    }
    disk(rope, points[first], profile[first].0, style.core_color);
    disk(rope, points[last], profile[last].0, style.core_color);

    // The popper: a little tuft off the end of the tip, which snaps longer
    // when the whip cracks
    let tip = points[last];
    let heading = normalize((tip.0 - points[last - 1].0, tip.1 - points[last - 1].1));
    let across = (-heading.1, heading.0);
    let length = POPPER_LENGTH * scale * (1. + POPPER_CRACK_STRETCH * geometry.tip_flash);
    let half = POPPER_WIDTH * scale / 2.;
    triangle(
        rope,
        (tip.0 + across.0 * half, tip.1 + across.1 * half),
        (tip.0 + heading.0 * length, tip.1 + heading.1 * length),
        (tip.0 - across.0 * half, tip.1 - across.1 * half),
        style.tip_color,
    );

    if geometry.tip_flash > 0. {
        let flash = geometry.tip_flash;
        disk(
            overlay,
            tip,
            CRACK_GLOW_RADIUS * scale * (0.5 + flash),
            mix(style.flash_color, style.tip_color, 1. - flash).mul_alpha(CRACK_GLOW_ALPHA * flash),
        );
    }

    if let Some(aim) = geometry.aim {
        let color = style.aim_color.mul_alpha(AIM_ALPHA);
        let radius = AIM_RADIUS * scale;
        let line = AIM_LINE * scale;
        ring(overlay, aim, radius, line, AIM_SEGMENTS, color);
        disk(overlay, aim, AIM_DOT_RADIUS * scale, color);
        let tick = AIM_TICK * scale;
        for (dx, dy) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
            let from = (aim.0 + dx * radius, aim.1 + dy * radius);
            let to = (aim.0 + dx * (radius + tick), aim.1 + dy * (radius + tick));
            streak(overlay, from, to, line, line, color);
        }
    }
}

/// Points along the Catmull-Rom curve through `points`, each with how far
/// along the rope it is, counted in links
fn sample_curve(points: &[(f32, f32)]) -> Vec<((f32, f32), f32)> {
    let count = points.len();
    if count < 2 {
        return Vec::new();
    }
    let mut samples = Vec::with_capacity((count - 1) * SAMPLES_PER_LINK + 1);
    // Reflect the end points, as OpenWhip does, so the curve does not bend
    // back at either end
    let at = |i: isize| -> (f32, f32) {
        if i < 0 {
            let (a, b) = (points[0], points[1]);
            (2. * a.0 - b.0, 2. * a.1 - b.1)
        } else if i as usize >= count {
            let (a, b) = (points[count - 2], points[count - 1]);
            (2. * b.0 - a.0, 2. * b.1 - a.1)
        } else {
            points[i as usize]
        }
    };
    for i in 0..count - 1 {
        let p0 = at(i as isize - 1);
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = at(i as isize + 2);
        // The cubic Bezier that matches the uniform Catmull-Rom segment
        let c1 = (p1.0 + (p2.0 - p0.0) / 6., p1.1 + (p2.1 - p0.1) / 6.);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6., p2.1 - (p3.1 - p1.1) / 6.);
        for s in 0..SAMPLES_PER_LINK {
            let t = s as f32 / SAMPLES_PER_LINK as f32;
            samples.push((bezier(p1, c1, c2, p2, t), i as f32 + t));
        }
    }
    samples.push((points[count - 1], (count - 1) as f32));
    samples
}

fn bezier(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1. - t;
    let (a, b, c, d) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
    (
        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
    )
}

/// A unit normal per point, from the direction of the curve through it
fn normals(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let last = points.len() - 1;
    let mut previous = (0., -1.);
    (0..points.len())
        .map(|i| {
            let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let tangent = normalize((b.0 - a.0, b.1 - a.1));
            // Two points on top of one another have no direction; keep the
            // last one rather than collapsing the stroke
            if tangent != (0., 0.) {
                previous = (-tangent.1, tangent.0);
            }
            previous
        })
        .collect()
}

fn strip_quad(
    a: (f32, f32),
    b: (f32, f32),
    na: (f32, f32),
    nb: (f32, f32),
    half_a: f32,
    half_b: f32,
    color: LinearRgba,
) -> ColoredQuad {
    ColoredQuad {
        corners: [
            (a.0 + na.0 * half_a, a.1 + na.1 * half_a),
            (b.0 + nb.0 * half_b, b.1 + nb.1 * half_b),
            (b.0 - nb.0 * half_b, b.1 - nb.1 * half_b),
            (a.0 - na.0 * half_a, a.1 - na.1 * half_a),
        ],
        color,
    }
}

pub fn triangle(
    out: &mut Vec<ColoredQuad>,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    color: LinearRgba,
) {
    out.push(ColoredQuad {
        corners: [a, b, b, c],
        color,
    });
}

/// A filled circle, as a fan of triangles
pub fn disk(out: &mut Vec<ColoredQuad>, center: (f32, f32), radius: f32, color: LinearRgba) {
    if radius <= 0. {
        return;
    }
    let point = |i: usize| {
        let angle = TAU * i as f32 / CAP_SEGMENTS as f32;
        (
            center.0 + angle.cos() * radius,
            center.1 + angle.sin() * radius,
        )
    };
    for i in 0..CAP_SEGMENTS {
        triangle(out, center, point(i), point(i + 1), color);
    }
}

/// A circle outline `width` wide, centred on `radius`
pub fn ring(
    out: &mut Vec<ColoredQuad>,
    center: (f32, f32),
    radius: f32,
    width: f32,
    segments: usize,
    color: LinearRgba,
) {
    if radius <= 0. || width <= 0. {
        return;
    }
    let inner = (radius - width / 2.).max(0.);
    let outer = radius + width / 2.;
    let at = |i: usize, r: f32| {
        let angle = TAU * i as f32 / segments as f32;
        (center.0 + angle.cos() * r, center.1 + angle.sin() * r)
    };
    for i in 0..segments {
        out.push(ColoredQuad {
            corners: [
                at(i, outer),
                at(i + 1, outer),
                at(i + 1, inner),
                at(i, inner),
            ],
            color,
        });
    }
}

/// A straight line from `from` to `to`, tapering from one width to the other
pub fn streak(
    out: &mut Vec<ColoredQuad>,
    from: (f32, f32),
    to: (f32, f32),
    width_from: f32,
    width_to: f32,
    color: LinearRgba,
) {
    let dir = normalize((to.0 - from.0, to.1 - from.1));
    if dir == (0., 0.) {
        return;
    }
    let normal = (-dir.1, dir.0);
    out.push(strip_quad(
        from,
        to,
        normal,
        normal,
        width_from / 2.,
        width_to / 2.,
        color,
    ));
}

pub fn mix(a: LinearRgba, b: LinearRgba, t: f32) -> LinearRgba {
    LinearRgba::with_components(
        lerp(a.0, b.0, t),
        lerp(a.1, b.1, t),
        lerp(a.2, b.2, t),
        lerp(a.3, b.3, t),
    )
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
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

    fn style() -> RopeStyle {
        let c = LinearRgba::with_components(1., 1., 1., 1.);
        RopeStyle {
            thickness: 4.,
            tip_thickness: 2.,
            outline: 1.5,
            outline_color: c,
            core_color: c,
            handle_color: c,
            tip_color: c,
            aim_color: c,
            flash_color: c,
        }
    }

    #[test]
    fn too_few_points_make_no_curve() {
        assert!(sample_curve(&[]).is_empty());
        assert!(sample_curve(&[(1., 2.)]).is_empty());
    }

    #[test]
    fn the_curve_passes_through_every_rope_point() {
        let points = [(0., 0.), (10., 5.), (20., 0.), (30., 8.)];
        let samples = sample_curve(&points);
        assert_eq!(samples.len(), 3 * SAMPLES_PER_LINK + 1);
        for (i, point) in points.iter().enumerate() {
            let (sample, along) = samples[i * SAMPLES_PER_LINK];
            assert_eq!(sample, *point);
            assert_eq!(along, i as f32);
        }
    }

    #[test]
    fn a_whip_draws_finite_quads_even_when_points_coincide() {
        let points = [(5., 5.), (5., 5.), (5., 5.), (6., 9.)];
        let geometry = WhipGeometry {
            points: &points,
            handle_links: 2,
            aim: Some((50., 50.)),
            tip_flash: 1.,
            scale: 1.,
        };
        let (mut rope, mut overlay) = (vec![], vec![]);
        draw_whip(&geometry, &style(), &mut rope, &mut overlay);
        assert!(!rope.is_empty() && !overlay.is_empty());
        for quad in rope.iter().chain(overlay.iter()) {
            for (x, y) in quad.corners {
                assert!(x.is_finite() && y.is_finite());
            }
        }
    }

    #[test]
    fn the_handle_is_wider_than_the_tip() {
        let points: Vec<(f32, f32)> = (0..10).map(|i| (i as f32 * 10., 0.)).collect();
        let geometry = WhipGeometry {
            points: &points,
            handle_links: 2,
            aim: None,
            tip_flash: 0.,
            scale: 1.,
        };
        let (mut rope, mut overlay) = (vec![], vec![]);
        draw_whip(&geometry, &style(), &mut rope, &mut overlay);
        let height = |q: &ColoredQuad| (q.corners[0].1 - q.corners[3].1).abs();
        let segments = (points.len() - 1) * SAMPLES_PER_LINK;
        // The first outline quad is on the handle, the last one at the tip
        assert!(height(&rope[0]) > height(&rope[segments - 1]) + 2.);
        assert!(overlay.is_empty());
    }
}
