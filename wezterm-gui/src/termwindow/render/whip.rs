//! Glue between the whip cursor and the rest of the window: input, the
//! per-frame update, drawing the whip and its sparks, and knocking the text
//! about while it is drawn.

use crate::quad::{
    solid_color_poly, HeapQuadAllocator, TripleLayerQuadAllocator, TripleLayerQuadAllocatorTrait,
    Vertex, IS_GLYPH, IS_MOVED_GLYPH, VERTICES_PER_CELL, V_BOT_LEFT, V_TOP_LEFT, V_TOP_RIGHT,
};
use crate::termwindow::whipcursor::{Bounds, CrackKind};
use crate::termwindow::whipdraw::{self, ColoredQuad, RopeStyle};
use crate::termwindow::whiphit::{HitStyle, PaneFx, RowFx, TextAnchor};
use ::window::{CursorIcon, MouseButtons, MouseEvent, MouseEventKind, MousePress, WindowOps};
use anyhow::Context;
use mux::pane::PaneId;
use std::time::{Duration, Instant};
use wezterm_term::StableRowIndex;
use window::color::LinearRgba;

/// Above everything else in the window, the command palette included
const WHIP_ZINDEX: i8 = 120;
/// The opaque rope can go anywhere; translucent shapes have to avoid sub-layer
/// 1, which ignores alpha when subpixel antialiasing is on
const ROPE_SUB_LAYER: usize = 0;
const EFFECT_SUB_LAYER: usize = 2;
/// The sub-layer that holds a line's glyphs
const GLYPH_SUB_LAYER: usize = 1;
/// Gruvbox's brightest foreground, for the hottest part of a flash
const FLASH_COLOR: (u8, u8, u8) = (0xfb, 0xf1, 0xc7);
const BASE_DPI: f32 = 96.;
/// Strips of one glyph meet edge to edge, in pixels and in texture coordinates
const STRIP_EDGE_PIXELS: f32 = 0.01;
const STRIP_EDGE_TEXTURE: f32 = 1e-5;

impl crate::TermWindow {
    fn whip_bounds(&self) -> Bounds {
        Bounds {
            width: self.dimensions.pixel_width as f32,
            height: self.dimensions.pixel_height as f32,
            dpi: self.dimensions.dpi as f32,
        }
    }

    fn whip_scale(&self) -> f32 {
        let dpi = self.dimensions.dpi as f32;
        if dpi > 0. {
            dpi / BASE_DPI
        } else {
            1.
        }
    }

    /// Whether a mouse event happened outside the window. While a button is
    /// held the window captures the mouse and is told about positions well
    /// outside it.
    fn whip_outside(&self, event: &MouseEvent) -> bool {
        let bounds = self.whip_bounds();
        let (x, y) = (event.coords.x as f32, event.coords.y as f32);
        x < 0. || y < 0. || x > bounds.width || y > bounds.height
    }

    /// The pointer position of a mouse event, kept inside the window
    fn whip_pointer(&self, event: &MouseEvent) -> (f32, f32) {
        let bounds = self.whip_bounds();
        (
            (event.coords.x as f32).clamp(0., bounds.width),
            (event.coords.y as f32).clamp(0., bounds.height),
        )
    }

    /// The ToggleWhipCursor key assignment
    pub fn toggle_whip_cursor(&mut self) {
        let config = self.config.whip_cursor.clone();
        let bounds = self.whip_bounds();
        // Only a pointer over the window counts: after it left the window,
        // or before it ever came in, there is no knowing where it is
        let pointer = self
            .current_mouse_event
            .as_ref()
            .filter(|event| !self.whip_outside(event))
            .map(|event| self.whip_pointer(event));
        let out = {
            let mut whip = self.whip_cursor.borrow_mut();
            if let Some(pointer) = pointer {
                whip.set_pointer(&config, bounds, pointer);
            }
            whip.toggle(&config, bounds, Instant::now());
            if pointer.is_none() {
                // Nowhere to hang it yet: it stays put away until the pointer
                // comes into the window, and then comes out right there
                whip.pointer_left();
            }
            log::trace!("whip toggled at {:?}, out: {}", pointer, whip.is_out());
            whip.is_out()
        };

        let window = match self.window.clone() {
            Some(window) => window,
            None => return,
        };
        if out {
            // A click without a move on the spot where the pointer last
            // hovered over the tab bar would otherwise be taken by Windows as
            // the start of a window drag, never reaching the whip
            #[cfg(windows)]
            window.set_window_drag_position(::window::ScreenPoint::new(isize::MIN, isize::MIN));
        }
        if let Some((x, y)) = pointer {
            if self.whip_cursor.borrow().hides_pointer(&config) {
                window.set_cursor(None);
            } else if !out && config.hide_mouse_pointer {
                // The pointer comes back as whatever wezterm would show here
                let over_ui = self
                    .ui_items
                    .iter()
                    .any(|item| item.hit_test(x as isize, y as isize));
                window.set_cursor(Some(if over_ui {
                    CursorIcon::Default
                } else if self.current_highlight.is_some() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Text
                }));
            }
        }
        window.invalidate();
    }

    /// Feed a mouse event to the whip. Returns true when the whip took the
    /// event for itself and nothing else should see it.
    pub fn whip_mouse_event(&mut self, event: &mut MouseEvent, context: &dyn WindowOps) -> bool {
        let config = self.config.whip_cursor.clone();
        let bounds = self.whip_bounds();
        let pointer = self.whip_pointer(event);
        let outside = self.whip_outside(event);

        let takes_clicks = {
            let mut whip = self.whip_cursor.borrow_mut();
            if whip.is_out() {
                if outside {
                    // A drag that has left the window: the whip is put away
                    // as if the pointer had left, and the pointer is shown
                    // over the other windows
                    whip.pointer_left();
                } else {
                    whip.set_pointer(&config, bounds, pointer);
                }
                context.invalidate();
            }
            whip.takes_clicks()
        };

        match event.kind {
            MouseEventKind::Press(MousePress::Left) if takes_clicks => {
                self.whip_cursor.borrow_mut().strike(&config, bounds);
                self.whip_swallowed.insert(MouseButtons::LEFT);
                context.invalidate();
                return true;
            }
            MouseEventKind::Press(MousePress::Right)
                if takes_clicks && config.right_click_swaps_side =>
            {
                self.whip_cursor.borrow_mut().swap_side(&config);
                self.whip_swallowed.insert(MouseButtons::RIGHT);
                context.invalidate();
                return true;
            }
            MouseEventKind::Press(press) => {
                // A press the terminal gets: whatever release comes next is
                // the terminal's too
                self.whip_swallowed.remove(button_of(press));
            }
            MouseEventKind::Release(press) if self.whip_swallowed.contains(button_of(press)) => {
                self.whip_swallowed.remove(button_of(press));
                return true;
            }
            _ => {}
        }

        // Presses that never reached the terminal, so neither may their drags
        event.mouse_buttons.remove(self.whip_swallowed);
        false
    }

    /// The SwapWhipCursorSide key assignment
    pub fn swap_whip_cursor_side(&mut self) {
        let config = self.config.whip_cursor.clone();
        self.whip_cursor.borrow_mut().swap_side(&config);
        if let Some(window) = self.window.as_ref() {
            window.invalidate();
        }
    }

    /// Called after every mouse event: hide the pointer while the whip stands
    /// in for it
    pub fn whip_after_mouse_event(&self, context: &dyn WindowOps) {
        if self
            .whip_cursor
            .borrow()
            .hides_pointer(&self.config.whip_cursor)
        {
            context.set_cursor(None);
        }
    }

    /// Set the pointer shape for what is under it, unless the whip stands in
    /// for the pointer
    pub fn set_pointer_shape(&self, context: &dyn WindowOps, cursor: Option<CursorIcon>) {
        if !self
            .whip_cursor
            .borrow()
            .hides_pointer(&self.config.whip_cursor)
        {
            context.set_cursor(cursor);
        }
    }

    pub fn whip_mouse_left(&mut self) {
        self.whip_cursor.borrow_mut().pointer_left();
    }

    /// Advance the whip and its hits to `now`, once per frame and before
    /// anything is painted, so that every paint pass of the frame draws the
    /// same picture
    pub fn update_whip(&mut self, now: Instant) {
        self.whip_frame = Some(now);
        let idle = !self.whip_cursor.borrow().is_animating() && self.whip_hits.borrow().is_empty();
        if idle && !self.whip_cursor.borrow().is_out() {
            return;
        }

        let config = self.config.whip_cursor.clone();
        let bounds = self.whip_bounds();
        let events = self.whip_cursor.borrow_mut().advance(&config, bounds, now);

        self.whip_hits.borrow_mut().expire(now);
        if !events.cracks.is_empty() || !events.brushes.is_empty() {
            let style = HitStyle::new(
                &config,
                self.render_metrics.cell_size.width as f32,
                self.whip_scale(),
                LinearRgba::with_srgba(FLASH_COLOR.0, FLASH_COLOR.1, FLASH_COLOR.2, 0xff),
            );
            let reach = style.max_reach();
            for crack in events.cracks {
                let anchors = self.whip_text_anchors(crack.pos, reach);
                let stack = self
                    .whip_hits
                    .borrow_mut()
                    .add_hit(&style, crack.pos, crack.dir, anchors, now);
                log::trace!(
                    "whip {} crack at {:?}, stack {}",
                    match crack.kind {
                        CrackKind::Strike => "strike",
                        CrackKind::Flick => "flick",
                    },
                    crack.pos,
                    stack
                );
            }
            for brush in events.brushes {
                let anchors = self.whip_text_anchors(brush.pos, reach);
                self.whip_hits
                    .borrow_mut()
                    .add_brush(&style, brush.pos, brush.dir, anchors, now);
            }
        }
    }

    /// Whether the whip or anything it hit is still moving. These frames are
    /// wanted whether or not the window has the focus: the mouse can wave the
    /// whip about over an unfocused window.
    pub fn whip_wants_frames(&self) -> bool {
        self.whip_cursor.borrow().is_animating() || !self.whip_hits.borrow().is_empty()
    }

    /// The panes whose text lies within `reach` pixels of `pos`, with `pos`
    /// expressed as a position in each of their texts
    fn whip_text_anchors(&self, pos: (f32, f32), reach: f32) -> Vec<TextAnchor> {
        let cell_width = self.render_metrics.cell_size.width as f32;
        let cell_height = self.render_metrics.cell_size.height as f32;
        if cell_width <= 0. || cell_height <= 0. {
            return vec![];
        }
        let (padding_left, padding_top) = self.padding_left_top();
        let tab_bar_height = if self.show_tab_bar && !self.config.tab_bar_at_bottom {
            self.tab_bar_pixel_height().unwrap_or(0.)
        } else {
            0.
        };
        let border = self.get_os_border();
        let origin_x = padding_left + border.left.get() as f32;
        let origin_y = tab_bar_height + padding_top + border.top.get() as f32;

        self.get_panes_to_render()
            .iter()
            .filter_map(|pos_pane| {
                let left = origin_x + pos_pane.left as f32 * cell_width;
                let top = origin_y + pos_pane.top as f32 * cell_height;
                let right = left + pos_pane.width as f32 * cell_width;
                let bottom = top + pos_pane.height as f32 * cell_height;
                // How far the impact is from the pane's text area
                let dx = (left - pos.0).max(0.) + (pos.0 - right).max(0.);
                let dy = (top - pos.1).max(0.) + (pos.1 - bottom).max(0.);
                if dx.hypot(dy) > reach {
                    return None;
                }
                let pane_id = pos_pane.pane.pane_id();
                let dims = pos_pane.pane.get_dimensions();
                let viewport_top = self.get_viewport(pane_id).unwrap_or(dims.physical_top);
                Some(TextAnchor {
                    pane_id,
                    col: (pos.0 - left) / cell_width,
                    row: viewport_top as f64 + ((pos.1 - top) / cell_height) as f64,
                })
            })
            .collect()
    }

    /// What the whip's hits do to this pane's text this frame
    pub fn whip_pane_fx(&self, pane_id: PaneId) -> Option<PaneFx> {
        let now = self.whip_frame?;
        let cell = (
            self.render_metrics.cell_size.width as f32,
            self.render_metrics.cell_size.height as f32,
        );
        self.whip_hits.borrow().pane_fx(pane_id, cell, now)
    }

    /// Draw the whip and whatever its hits threw off, above everything else
    pub fn paint_whip(&mut self) -> anyhow::Result<()> {
        let now = match self.whip_frame {
            Some(now) => now,
            None => return Ok(()),
        };
        if self.whip_wants_frames() {
            // Asked for in every paint pass, since a pass that has to be
            // retried can lose what was asked for earlier in the frame.
            // Frames are paced like the smear cursor's.
            let interval = Duration::from_secs_f32(1. / self.config.max_fps.max(1) as f32);
            self.update_next_frame_time(Some(now + interval));
        }
        let config = &self.config.whip_cursor;
        let bounds = self.whip_bounds();
        let scale = self.whip_scale();

        let mut rope = Vec::new();
        let mut effects = Vec::new();
        {
            let whip = self.whip_cursor.borrow();
            let mut points = Vec::new();
            if let Some(geometry) = whip.geometry(config, bounds, &mut points) {
                let style = RopeStyle {
                    thickness: config.thickness.max(0.) * scale,
                    tip_thickness: config.tip_thickness.max(0.) * scale,
                    outline: config.outline_thickness.max(0.) * scale,
                    outline_color: config.outline_color.to_linear(),
                    core_color: config.core_color.to_linear(),
                    handle_color: config.handle_color.to_linear(),
                    tip_color: config.tip_color.to_linear(),
                    aim_color: config.aim_color.to_linear(),
                    flash_color: LinearRgba::with_srgba(
                        FLASH_COLOR.0,
                        FLASH_COLOR.1,
                        FLASH_COLOR.2,
                        0xff,
                    ),
                };
                whipdraw::draw_whip(&geometry, &style, &mut rope, &mut effects);
            }
        }
        self.whip_hits.borrow().draw(now, &mut effects);
        if rope.is_empty() && effects.is_empty() {
            return Ok(());
        }

        let gl_state = self.render_state.as_ref().unwrap();
        let layer = gl_state
            .layer_for_zindex(WHIP_ZINDEX)
            .context("layer_for_zindex(WHIP_ZINDEX)")?;
        let mut layers = layer.quad_allocator();
        // Looked up afresh every pass: running out of texture space rebuilds it
        let filled_box = gl_state.util_sprites.filled_box.texture_coords();
        let half = (bounds.width / 2., bounds.height / 2.);
        let mut push = |sub_layer: usize, quads: &[ColoredQuad]| {
            for quad in quads {
                let verts = solid_color_poly(
                    quad.corners.map(|(x, y)| [x - half.0, y - half.1]),
                    quad.color,
                    filled_box,
                );
                layers.extend_with(sub_layer, &verts);
            }
        };
        push(ROPE_SUB_LAYER, &rope);
        push(EFFECT_SUB_LAYER, &effects);
        Ok(())
    }
}

fn button_of(press: MousePress) -> MouseButtons {
    match press {
        MousePress::Left => MouseButtons::LEFT,
        MousePress::Right => MouseButtons::RIGHT,
        MousePress::Middle => MouseButtons::MIDDLE,
    }
}

/// Where a line sits, for working out where its glyphs are
pub struct WhipLine {
    pub row: StableRowIndex,
    /// Left edge of the pane, in window pixels
    pub left_pixel_x: f32,
    /// Half the window size; vertices are relative to the window's centre
    pub half_window: (f32, f32),
}

/// Hand a line's quads to the GPU, knocking its glyphs about if a whip hit is
/// playing out nearby. The quads themselves, which may be the line cache's,
/// are never changed.
pub fn apply_line_quads(
    quads: &HeapQuadAllocator,
    layers: &mut TripleLayerQuadAllocator,
    fx: Option<&PaneFx>,
    line: &WhipLine,
) -> anyhow::Result<()> {
    // Glyphs sit on the middle of their row
    let row = match fx.and_then(|fx| fx.row(line.row as f64 + 0.5)) {
        Some(row) => row,
        None => return quads.apply_to(layers),
    };
    quads.apply_to_with(layers, |sub_layer, quads| {
        if sub_layer == GLYPH_SUB_LAYER {
            knock_glyphs(quads, &row, line);
        }
    })
}

/// Move each glyph of a line. A glyph under the cursor or at the edge of the
/// selection is drawn as several vertical strips, cut at the cell edges; the
/// strips of one glyph come one after the other, meet edge to edge and carry
/// on each other's piece of the glyph texture, and are moved as one.
fn knock_glyphs(quads: &mut [[Vertex; VERTICES_PER_CELL]], row: &RowFx, line: &WhipLine) {
    let mut start = 0;
    while start < quads.len() {
        let mut end = start + 1;
        while end < quads.len() && continues(&quads[end - 1], &quads[end]) {
            end += 1;
        }
        knock_glyph(&mut quads[start..end], row, line);
        start = end;
    }
}

/// Whether `next` is the next strip of the glyph that `strip` is part of
fn continues(strip: &[Vertex; VERTICES_PER_CELL], next: &[Vertex; VERTICES_PER_CELL]) -> bool {
    let near = |a: f32, b: f32, within: f32| (a - b).abs() <= within;
    let (a, b) = (&strip[V_TOP_LEFT], &next[V_TOP_LEFT]);
    near(
        strip[V_TOP_RIGHT].position[0],
        b.position[0],
        STRIP_EDGE_PIXELS,
    ) && near(a.position[1], b.position[1], STRIP_EDGE_PIXELS)
        && near(
            strip[V_BOT_LEFT].position[1],
            next[V_BOT_LEFT].position[1],
            STRIP_EDGE_PIXELS,
        )
        && near(strip[V_TOP_RIGHT].tex[0], b.tex[0], STRIP_EDGE_TEXTURE)
        && near(a.tex[1], b.tex[1], STRIP_EDGE_TEXTURE)
}

/// Move one glyph, made of one or more strips, about its middle
fn knock_glyph(strips: &mut [[Vertex; VERTICES_PER_CELL]], row: &RowFx, line: &WhipLine) {
    let (first, last) = (&strips[0], &strips[strips.len() - 1]);
    let pivot = (
        (first[V_TOP_LEFT].position[0] + last[V_TOP_RIGHT].position[0]) / 2.,
        (first[V_TOP_LEFT].position[1] + first[V_BOT_LEFT].position[1]) / 2.,
    );
    let col = (pivot.0 + line.half_window.0 - line.left_pixel_x) / row.cell().0;
    let glyph = match row.glyph(col) {
        Some(glyph) => glyph,
        None => return,
    };
    let (sin, cos) = glyph.angle.sin_cos();
    for vert in strips.iter_mut().flat_map(|strip| strip.iter_mut()) {
        let dx = (vert.position[0] - pivot.0) * glyph.scale;
        let dy = (vert.position[1] - pivot.1) * glyph.scale;
        vert.position = [
            pivot.0 + dx * cos - dy * sin + glyph.offset.0,
            pivot.1 + dx * sin + dy * cos + glyph.offset.1,
        ];
        // A plain glyph takes its colour from the vertex; colour emoji and
        // images take theirs from the texture and are only moved
        if vert.has_color == IS_GLYPH {
            if glyph.heat > 0. {
                let tint = |c: &mut [f32; 4]| {
                    c[0] += (glyph.heat_color.0 - c[0]) * glyph.heat;
                    c[1] += (glyph.heat_color.1 - c[1]) * glyph.heat;
                    c[2] += (glyph.heat_color.2 - c[2]) * glyph.heat;
                };
                tint(&mut vert.fg_color);
                tint(&mut vert.alt_color);
            }
            // Off the pixel grid, sample it smoothly
            vert.has_color = IS_MOVED_GLYPH;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::termwindow::whiphit::HitField;
    use config::WhipCursor;

    const CELL: (f32, f32) = (9., 19.);
    const PANE: PaneId = 1;

    /// A glyph quad spanning `left..right` in vertex space, showing the part
    /// `tex_left..tex_right` of the atlas
    fn quad(left: f32, right: f32, tex_left: f32, tex_right: f32) -> [Vertex; VERTICES_PER_CELL] {
        let (top, bottom) = (-10., 9.);
        let mut quad = [Vertex::default(); VERTICES_PER_CELL];
        quad[V_TOP_LEFT].position = [left, top];
        quad[V_TOP_RIGHT].position = [right, top];
        quad[V_BOT_LEFT].position = [left, bottom];
        quad[crate::quad::V_BOT_RIGHT].position = [right, bottom];
        quad[V_TOP_LEFT].tex = [tex_left, 0.1];
        quad[V_TOP_RIGHT].tex = [tex_right, 0.1];
        quad[V_BOT_LEFT].tex = [tex_left, 0.2];
        quad[crate::quad::V_BOT_RIGHT].tex = [tex_right, 0.2];
        quad
    }

    #[test]
    fn the_strips_of_a_glyph_move_as_one_and_its_neighbour_on_its_own() {
        let style = HitStyle::new(
            &WhipCursor::default(),
            CELL.0,
            1.,
            LinearRgba::with_components(1., 1., 1., 1.),
        );
        let mut field = HitField::new();
        let now = Instant::now();
        let anchor = TextAnchor {
            pane_id: PANE,
            col: 10.,
            row: 5.,
        };
        field.add_hit(&style, (90., 105.), (1., 0.), vec![anchor], now);
        let fx = field
            .pane_fx(PANE, CELL, now + Duration::from_millis(60))
            .expect("pane hit");
        let row = fx.row(5.5).expect("row hit");
        // A 200 x 100 window with the pane at its left edge: cell 10 spans
        // -10..-1 in vertex space. The glyph there is cut at the cell edge
        // under the cursor; the glyph in cell 11 is a different one.
        let line = WhipLine {
            row: 5,
            left_pixel_x: 0.,
            half_window: (100., 50.),
        };
        let original = vec![
            quad(-10.5, -1., 0.300, 0.310),
            quad(-1., 0.5, 0.310, 0.312),
            quad(0.5, 7.5, 0.500, 0.510),
        ];
        let mut quads = original.clone();
        knock_glyphs(&mut quads, &row, &line);

        let near =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        // The strips still meet: they were moved by the same transform
        assert!(near(
            quads[0][V_TOP_RIGHT].position,
            quads[1][V_TOP_LEFT].position
        ));
        assert!(near(
            quads[0][crate::quad::V_BOT_RIGHT].position,
            quads[1][V_BOT_LEFT].position
        ));
        // They did move, and so did the neighbour, but not along with them
        assert!(!near(
            quads[0][V_TOP_LEFT].position,
            original[0][V_TOP_LEFT].position
        ));
        assert!(!near(
            quads[1][V_TOP_RIGHT].position,
            quads[2][V_TOP_LEFT].position
        ));
        for quad in &quads {
            assert!(quad.iter().all(|v| v.has_color == IS_MOVED_GLYPH));
        }
    }

    #[test]
    fn lines_out_of_reach_are_left_alone() {
        let style = HitStyle::new(
            &WhipCursor::default(),
            CELL.0,
            1.,
            LinearRgba::with_components(1., 1., 1., 1.),
        );
        let mut field = HitField::new();
        let now = Instant::now();
        let anchor = TextAnchor {
            pane_id: PANE,
            col: 10.,
            row: 5.,
        };
        field.add_hit(&style, (90., 105.), (1., 0.), vec![anchor], now);
        let fx = field.pane_fx(PANE, CELL, now).expect("pane hit");
        assert!(fx.row(5.5).is_some());
        assert!(fx.row(5.5 + 40.).is_none());
        assert!(fx.row(5.5 - 40.).is_none());
    }
}
